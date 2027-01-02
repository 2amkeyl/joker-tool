use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

pub const MIN_SPEED: f32 = 0.5;
pub const MAX_SPEED: f32 = 2.0;

pub const MAX_SEMITONES: i32 = 12;

const MAX_RATIO: f32 = MAX_SPEED * 2.0;

pub struct Speed {
    bits: AtomicU32,
    keep_pitch: AtomicBool,
    pitch: AtomicU32,
}

impl Default for Speed {
    fn default() -> Self {
        Self {
            bits: AtomicU32::new(1f32.to_bits()),
            keep_pitch: AtomicBool::new(true),
            pitch: AtomicU32::new(1f32.to_bits()),
        }
    }
}

pub fn pitch_ratio(semitones: i32) -> f32 {
    2f64.powf(semitones.clamp(-MAX_SEMITONES, MAX_SEMITONES) as f64 / 12.0) as f32
}

pub fn lowest_semitones(speed: f32, keep_pitch: bool) -> i32 {
    if !keep_pitch {
        return -MAX_SEMITONES;
    }
    let lowest = (12.0 * (speed / MAX_SPEED).log2() - 0.05).ceil() as i32;
    lowest.clamp(-MAX_SEMITONES, 0)
}

impl Speed {
    pub fn set(&self, speed: f32) {
        let speed = (speed.clamp(MIN_SPEED, MAX_SPEED) * 1000.0).round() / 1000.0;
        self.bits.store(speed.to_bits(), Ordering::Relaxed);
    }

    pub fn get(&self) -> f32 {
        f32::from_bits(self.bits.load(Ordering::Relaxed))
    }

    pub fn set_keep_pitch(&self, on: bool) {
        self.keep_pitch.store(on, Ordering::Relaxed);
    }

    pub fn keeps_pitch(&self) -> bool {
        self.keep_pitch.load(Ordering::Relaxed)
    }

    pub fn set_pitch(&self, semitones: i32) {
        self.pitch
            .store(pitch_ratio(semitones).to_bits(), Ordering::Relaxed);
    }

    pub fn pitch(&self) -> f32 {
        f32::from_bits(self.pitch.load(Ordering::Relaxed))
    }

    fn stages(&self) -> (f32, f32) {
        let speed = self.get();
        let resample = if self.keeps_pitch() { 1.0 } else { speed } * self.pitch();

        let resample = resample.max(speed / MAX_SPEED);
        (speed / resample, resample)
    }
}

const STRETCH_WINDOW: f64 = 0.02;

const STRETCH_SEARCH: f64 = 0.015;

const COARSE: usize = 4;

struct Stretch {
    n: usize,
    h: usize,
    s: usize,
    hann: Vec<f32>,
    tail: Vec<f32>,
    natural: usize,
    on: bool,
}

impl Stretch {
    fn new(rate: u32, ch: usize) -> Self {
        let n = ((rate as f64 * STRETCH_WINDOW) as usize).max(64) & !1;
        let s = (rate as f64 * STRETCH_SEARCH) as usize;
        let hann = (0..n)
            .map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos()) as f32)
            .collect();
        Self {
            n,
            h: n / 2,
            s,
            hann,
            tail: vec![0.0; n / 2 * ch],
            natural: 0,
            on: false,
        }
    }

    fn pad(&self) -> usize {
        2 * (self.n + self.s)
    }
}

const ZEROS: f64 = 8.0;

const RES: usize = 64;

struct Kernel {
    ratio: f32,
    half: usize,
    table: Vec<f32>,
}

impl Kernel {
    fn new() -> Self {
        let widest = ZEROS / (0.95 / MAX_RATIO as f64);
        let mut k = Self {
            ratio: 0.0,
            half: 0,
            table: Vec::with_capacity((widest * RES as f64).ceil() as usize + 2),
        };
        k.set(1.0);
        k
    }

    fn set(&mut self, ratio: f32) {
        let cutoff = (1.0 / ratio as f64).min(1.0) * 0.95;
        let width = ZEROS / cutoff;
        let sinc = |x: f64| {
            if x == 0.0 {
                1.0
            } else {
                (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x)
            }
        };

        let window = |x: f64| {
            let u = std::f64::consts::PI * x / width;
            0.42 + 0.5 * u.cos() + 0.08 * (2.0 * u).cos()
        };
        self.table.clear();
        self.table.extend(
            (0..=(width * RES as f64).ceil() as usize + 1)
                .map(|i| i as f64 / RES as f64)
                .map(|x| if x < width { cutoff * sinc(cutoff * x) * window(x) } else { 0.0 } as f32),
        );
        self.ratio = ratio;
        self.half = width.ceil() as usize;
    }

    fn at(&self, x: f64) -> f32 {
        let p = x.abs() * RES as f64;
        let i = p as usize;
        match (self.table.get(i), self.table.get(i + 1)) {
            (Some(a), Some(b)) => a + (b - a) * (p - i as f64) as f32,
            _ => 0.0,
        }
    }
}

const HISTORY: usize = 48;
const _: () = assert!(
    HISTORY as f64 > ZEROS / (0.95 / MAX_RATIO as f64) + 1.0,
    "HISTORY must cover the filter at MAX_RATIO"
);

const CHUNK: usize = 256;

const DRAIN: usize = 8192;

const BLOCK: usize = 1024;

pub struct Tempo<S> {
    inner: S,
    speed: Arc<Speed>,
    channels: rodio::ChannelCount,
    rate: rodio::SampleRate,
    pos: Arc<AtomicU64>,
    buf: Vec<f32>,
    first: i64,
    t: f64,
    end: Option<usize>,
    stretch: Stretch,
    mid: Vec<f32>,
    mid_ms: Vec<f64>,
    mid_t: f64,
    mid_end: Option<usize>,
    kernel: Kernel,
    out: Vec<f32>,
    out_ms: Vec<u64>,
    out_pos: usize,
}

impl<S: rodio::Source> Tempo<S> {
    pub fn new(inner: S, speed: Arc<Speed>, at: Duration, pos: Arc<AtomicU64>) -> Self {
        let (channels, rate) = (inner.channels(), inner.sample_rate());
        let ch = channels.get() as usize;
        let stretch = Stretch::new(rate.get(), ch);

        let reach = 4 * (stretch.n + stretch.s) + stretch.pad();
        let mut t = Self {
            inner,
            speed,
            channels,
            rate,
            pos,

            buf: Vec::with_capacity((DRAIN + CHUNK + 4 * HISTORY + reach) * ch),
            first: 0,
            t: 0.0,
            end: None,

            mid: Vec::with_capacity((DRAIN + CHUNK + 4 * HISTORY + stretch.n) * ch),
            mid_ms: Vec::with_capacity(DRAIN + CHUNK + 4 * HISTORY + stretch.n),
            mid_t: 0.0,
            mid_end: None,
            kernel: Kernel::new(),
            out: Vec::with_capacity(BLOCK * ch),
            stretch,
            out_ms: Vec::with_capacity(BLOCK),
            out_pos: 0,
        };
        t.reset(at);
        t
    }

    fn ch(&self) -> usize {
        self.channels.get() as usize
    }

    fn reset(&mut self, at: Duration) {
        let ch = self.ch();
        self.buf.clear();
        self.buf.resize(HISTORY * ch, 0.0);
        self.first = (at.as_secs_f64() * self.rate.get() as f64).round() as i64 - HISTORY as i64;
        self.t = HISTORY as f64;
        self.end = None;
        self.stretch.on = false;

        self.mid.clear();
        self.mid.resize(HISTORY * ch, 0.0);
        self.mid_ms.clear();
        self.mid_ms.resize(HISTORY, at.as_secs_f64() * 1000.0);
        self.mid_t = HISTORY as f64;
        self.mid_end = None;
        self.pos.store(at.as_millis() as u64, Ordering::Relaxed);
        self.fill();
    }

    fn frames(&self) -> usize {
        self.buf.len() / self.ch()
    }

    fn mid_frames(&self) -> usize {
        self.mid.len() / self.ch()
    }

    fn read(&mut self) -> bool {
        let (before, ch) = (self.buf.len(), self.ch());
        self.buf.extend(self.inner.by_ref().take(CHUNK * ch));

        self.buf.resize(self.buf.len().next_multiple_of(ch), 0.0);
        self.buf.len() > before
    }

    fn fill(&mut self) {
        self.out.clear();
        self.out_ms.clear();
        self.out_pos = 0;
        while self.out_ms.len() < BLOCK && self.next_frame() {}
    }

    fn stretched(&mut self) -> bool {
        let (stretch, _) = self.speed.stages();
        if stretch != 1.0 {
            return self.stretch_hop(stretch);
        }

        if std::mem::take(&mut self.stretch.on) {
            self.t = self.stretch.natural as f64;
        }
        self.pass_frames()
    }

    fn pass_frames(&mut self) -> bool {
        self.t = self.t.round();
        let from = self.t as usize;
        self.read_to(from + 1);
        let have = self.end.unwrap_or_else(|| self.frames());
        if from >= have {
            return false;
        }
        let (ch, to) = (self.ch(), have.min(from + CHUNK));
        self.mid.extend_from_slice(&self.buf[from * ch..to * ch]);
        let (first, rate) = (self.first as f64, self.rate.get() as f64);
        self.mid_ms
            .extend((from..to).map(|f| (first + f as f64) * 1000.0 / rate));
        self.t = to as f64;

        let done = to.saturating_sub(HISTORY);
        if done >= DRAIN {
            self.buf.drain(..done * ch);
            self.t -= done as f64;
            self.first += done as i64;
            self.end = self.end.map(|e| e - done);
        }
        true
    }

    fn mid_to(&mut self, need: usize) {
        while self.mid_frames() < need && self.mid_end.is_none() {
            if !self.stretched() {
                let n = self.mid_frames();
                self.mid_end = Some(n);
                let last = self.mid_ms.last().copied().unwrap_or(0.0);
                self.mid.resize(self.mid.len() + HISTORY * self.ch(), 0.0);
                self.mid_ms.resize(n + HISTORY, last);
            }
        }
    }

    fn read_to(&mut self, need: usize) {
        while self.frames() < need && self.end.is_none() {
            if !self.read() {
                self.end = Some(self.frames());
                let pad = HISTORY.max(self.stretch.pad());
                self.buf.resize(self.buf.len() + pad * self.ch(), 0.0);
            }
        }
    }

    fn stretch_hop(&mut self, speed: f32) -> bool {
        let (ch, n, h, s) = (self.ch(), self.stretch.n, self.stretch.h, self.stretch.s);
        let target = self.t.round() as usize;
        if !self.stretch.on {
            self.read_to(target + n + 1);
            self.stretch.natural = target;
            for j in 0..h {
                for c in 0..ch {
                    self.stretch.tail[j * ch + c] =
                        self.buf.get((target + j) * ch + c).copied().unwrap_or(0.0)
                            * self.stretch.hann[h + j];
                }
            }
            self.stretch.on = true;
        }
        let natural = self.stretch.natural;
        self.read_to(target.max(natural) + s + n + 1);
        if self.end.is_some_and(|end| target >= end) {
            return false;
        }
        let best = self.line_up(target, natural);

        let st = &mut self.stretch;
        for j in 0..h {
            for c in 0..ch {
                let k = j * ch + c;
                self.mid
                    .push(st.tail[k] + self.buf[(best + j) * ch + c] * st.hann[j]);
                st.tail[k] = self.buf[(best + h + j) * ch + c] * st.hann[h + j];
            }
        }

        let rate = self.rate.get() as f64;
        let (first, t) = (self.first as f64, self.t);
        self.mid_ms
            .extend((0..h).map(|j| (first + t + j as f64 * speed as f64) * 1000.0 / rate));
        self.t += h as f64 * speed as f64;
        self.stretch.natural = best + h;

        let done = (self.t as usize)
            .min(self.stretch.natural)
            .saturating_sub(s + HISTORY);
        if done >= DRAIN {
            self.buf.drain(..done * ch);
            self.t -= done as f64;
            self.first += done as i64;
            self.end = self.end.map(|e| e - done);
            self.stretch.natural -= done;
        }
        true
    }

    fn line_up(&self, target: usize, natural: usize) -> usize {
        let (ch, n, s) = (self.ch(), self.stretch.n, self.stretch.s);
        let mono = |f: usize| -> f32 { self.buf[f * ch..(f + 1) * ch].iter().sum() };
        let score = |c: usize, step: usize| -> f32 {
            let (mut xc, mut e) = (0.0f32, 0.0f32);
            for i in (0..n).step_by(step) {
                let a = mono(c + i);
                xc += a * mono(natural + i);
                e += a * a;
            }
            if e > 1e-9 { xc / e.sqrt() } else { f32::MIN }
        };
        let (lo, hi) = (target.saturating_sub(s), target + s);
        let best_of = |from: usize, to: usize, by: usize, step: usize| {
            (from..=to)
                .step_by(by)
                .map(|c| (c, score(c, step)))
                .fold((target, f32::MIN), |b, x| if x.1 > b.1 { x } else { b })
        };
        let (rough, sc) = best_of(lo, hi, COARSE, COARSE);
        if sc == f32::MIN {
            return target;
        }
        best_of(
            rough.saturating_sub(COARSE - 1).max(lo),
            (rough + COARSE - 1).min(hi),
            1,
            1,
        )
        .0
    }

    fn next_frame(&mut self) -> bool {
        let (_, ratio) = self.speed.stages();
        if ratio == 1.0 {
            self.mid_t = self.mid_t.round();
        } else if self.kernel.ratio != ratio {
            self.kernel.set(ratio);
        }
        let half = if ratio == 1.0 { 0 } else { self.kernel.half };

        self.mid_to(self.mid_t as usize + half + 1);
        if self.mid_end.is_some_and(|end| self.mid_t >= end as f64) {
            return false;
        }
        let (ch, start, base) = (self.ch(), self.out.len(), self.mid_t as usize);
        if ratio == 1.0 {
            self.out
                .extend_from_slice(&self.mid[base * ch..(base + 1) * ch]);
        } else {
            self.out.resize(start + ch, 0.0);
            let frame = &mut self.out[start..];
            let mut sum = 0.0;
            for k in base + 1 - half..=base + half {
                let w = self.kernel.at(k as f64 - self.mid_t);
                sum += w;
                for (o, s) in frame.iter_mut().zip(&self.mid[k * ch..(k + 1) * ch]) {
                    *o += w * s;
                }
            }

            if sum != 0.0 {
                frame.iter_mut().for_each(|s| *s /= sum);
            }
        }

        let a = self.mid_ms[base];
        let b = self.mid_ms.get(base + 1).copied().unwrap_or(a);
        let ms = a + (b - a) * (self.mid_t - base as f64);
        self.out_ms.push(ms.max(0.0) as u64);
        self.mid_t += ratio as f64;

        let done = (self.mid_t as usize).saturating_sub(HISTORY);
        if done >= DRAIN {
            self.mid.drain(..done * ch);
            self.mid_ms.drain(..done);
            self.mid_t -= done as f64;
            self.mid_end = self.mid_end.map(|e| e - done);
        }
        true
    }
}

impl<S: rodio::Source> Iterator for Tempo<S> {
    type Item = rodio::Sample;
    fn next(&mut self) -> Option<Self::Item> {
        let sample = *self.out.get(self.out_pos)?;
        let ch = self.ch();
        if self.out_pos.is_multiple_of(ch) {
            self.pos
                .store(self.out_ms[self.out_pos / ch], Ordering::Relaxed);
        }
        self.out_pos += 1;

        if self.out_pos == self.out.len() {
            self.fill();
        }
        Some(sample)
    }
}

impl<S: rodio::Source> rodio::Source for Tempo<S> {
    fn current_span_len(&self) -> Option<usize> {
        Some(self.out.len() - self.out_pos)
    }
    fn channels(&self) -> rodio::ChannelCount {
        self.channels
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        self.inner.try_seek(pos)?;
        self.reset(pos);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
