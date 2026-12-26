use std::f32::consts::FRAC_PI_2;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::mixer::{Mixer, MixerSource};
use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player};

use crate::destination::Destination;
use crate::stream::Shared;

pub use crate::stream::TrackDecoder;

pub mod eq;
pub mod limiter;
pub(crate) mod mp4;
pub(crate) mod opus;
pub mod spectrum;
pub mod stereo;
pub(crate) mod stream;
pub mod tempo;

pub enum AudioCmd {
    Start {
        generation: u64,
        decoder: TrackDecoder,
        shared: Arc<Shared>,
        at: Duration,
    },

    QueueNext {
        after: u64,
        generation: u64,
        tempo: Box<tempo::Tempo<TrackDecoder>>,
        song_ms: Arc<AtomicU64>,
        shared: Arc<Shared>,
        fallback_duration_ms: u64,
    },

    ClearNext,
    GaplessStarted(u64),

    Replace {
        generation: u64,
        seek: u64,
        decoder: TrackDecoder,
        at: Duration,
        seekable: bool,
    },
    Pause,
    Resume,
    Stop,
    Handoff,
    Seek(Duration),
    Warm,
    DeviceLost,
    SetDestination(Destination),
    SleepAt(Option<Instant>),
    Refresh,
}

pub enum AudioEvent {
    Finished {
        generation: u64,
    },

    Ending {
        generation: u64,
    },

    PrepareNext {
        generation: u64,
    },

    GaplessAdvanced {
        generation: u64,
    },

    Interrupted {
        generation: u64,
        at: Duration,
        failure: stream::DownloadFailure,
    },
    Error(String),
}

static EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);

fn now_ms() -> u64 {
    EPOCH.elapsed().as_millis() as u64
}

#[derive(Default)]
pub struct AudioStatus {
    pub position_ms: AtomicU64,
    sampled_at: AtomicU64,
    pub duration_ms: AtomicU64,
    pub playing: AtomicBool,
    pub wanted_gen: AtomicU64,
    pub staged_gen: AtomicU64,
    started_gen: AtomicU64,
    stream_ms: AtomicU64,
    volume: AtomicU32,
    normalize: AtomicU8,
    limit: Arc<AtomicBool>,
    norm_db: AtomicU32,
    active_norm: AtomicU32,
    log_volume: AtomicBool,
    level: AtomicU32,
    spectrum: spectrum::Bars,
    spectrum_on: AtomicBool,
    latency_ms: AtomicU32,
    crossfade_ms: AtomicU32,
    pub stop_at_end: AtomicBool,
    gapless: AtomicBool,
    pub join_next: AtomicBool,
    hushed: AtomicBool,
    faded: AtomicU32,
    silenced: AtomicU32,
    instant_pause: AtomicBool,
    skip_silence: AtomicBool,
    eq: Arc<eq::EqParams>,
    stereo: Arc<stereo::StereoParams>,
    speed: Arc<tempo::Speed>,
}

impl AudioStatus {
    pub fn speed(&self) -> f32 {
        self.speed.get()
    }

    pub fn speed_arc(&self) -> Arc<tempo::Speed> {
        self.speed.clone()
    }

    pub fn position(&self) -> Duration {
        Duration::from_millis(self.position_ms.load(Ordering::Relaxed))
    }

    pub fn position_smooth(&self) -> Duration {
        let pos = self.position_ms.load(Ordering::Relaxed);
        if !self.playing.load(Ordering::Relaxed) {
            return Duration::from_millis(pos);
        }
        let age = now_ms()
            .saturating_sub(self.sampled_at.load(Ordering::Relaxed))
            .min(250);
        Duration::from_millis(pos + (age as f32 * self.speed()) as u64)
    }

    pub fn duration(&self) -> Option<Duration> {
        let d = self.duration_ms.load(Ordering::Relaxed);
        (d > 0).then(|| Duration::from_millis(d))
    }

    pub fn started(&self, generation: u64) -> bool {
        self.started_gen.load(Ordering::Acquire) == generation
            && self.playing.load(Ordering::Relaxed)
    }

    pub fn stream_duration(&self, generation: u64) -> Option<Duration> {
        if !self.started(generation) {
            return None;
        }
        let d = self.stream_ms.load(Ordering::Relaxed);
        (d > 0).then(|| Duration::from_millis(d))
    }

    fn output_latency(&self) -> Duration {
        Duration::from_millis(self.latency_ms.load(Ordering::Relaxed) as u64).mul_f32(self.speed())
    }

    pub fn lyric_latency(&self) -> Duration {
        self.output_latency()
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    pub fn spectrum(&self) -> [f32; spectrum::BARS] {
        std::array::from_fn(|i| f32::from_bits(self.spectrum[i].load(Ordering::Relaxed)))
    }

    fn set_position(&self, ms: u64) {
        self.position_ms.store(ms, Ordering::Relaxed);
        self.sampled_at.store(now_ms(), Ordering::Relaxed);
    }

    fn auto_crossfade_ms(&self) -> u32 {
        if self.gapless.load(Ordering::Relaxed) && self.join_next.load(Ordering::Relaxed) {
            0
        } else {
            self.crossfade_ms.load(Ordering::Relaxed)
        }
    }

    fn silence(&self) {
        self.faded.store(1f32.to_bits(), Ordering::Relaxed);
        self.silenced.fetch_add(1, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy)]
enum Ramp {
    In {
        at: u32,
        len: u32,
        equal: bool,
    },

    Out {
        from: f32,
        at: u32,
        len: u32,
        hold: u32,
        equal: bool,
    },
}

impl Ramp {
    fn gain(self) -> f32 {
        match self {
            Ramp::In { at, len, equal } => {
                let t = at as f32 / len as f32;
                if equal { (t * FRAC_PI_2).sin() } else { t }
            }
            Ramp::Out {
                from,
                at,
                len,
                hold,
                equal,
            } => {
                let t = at.saturating_sub(hold) as f32 / (len - hold) as f32;
                from * if equal {
                    (t * FRAC_PI_2).cos()
                } else {
                    1.0 - t
                }
            }
        }
    }
}

const HOLD: u32 = 1 << 31;

const EQUAL_POWER_FROM_MS: u32 = 500;

const PAUSE_FADE_MS: u32 = 200;

const INSTANT_FADE_MS: u32 = 5;

const NORM_GLIDE_TAU_MS: u32 = 5;

const SEEK_FADE_MS: u32 = 10;

struct SeekTail {
    old: Vec<f32>,
    at: usize,
    from: usize,
}

struct GaplessGate {
    generation: u64,
    cancelled: Arc<AtomicBool>,
    prev_failed: Arc<AtomicBool>,
    started: Arc<AtomicBool>,
    tx: Sender<AudioCmd>,
}

struct Meter<S> {
    inner: S,
    status: Arc<AudioStatus>,
    norm: Arc<AtomicU32>,
    cur_norm: f32,
    norm_alpha: f32,
    fade_out: Arc<AtomicU32>,
    seen_out: u32,
    ramp: Option<Ramp>,
    gate: Option<GaplessGate>,
    aborted: bool,
    pause: f32,
    pause_step: f32,
    instant_step: f32,
    seen_silenced: u32,
    acc: f32,
    n: u32,
    smooth: f32,
    spectrum: Option<spectrum::Spectrum>,
    tail: Option<SeekTail>,
    phase: usize,
}

impl<S: rodio::Source> Meter<S> {
    fn new(inner: S, status: Arc<AudioStatus>, fade_in_ms: u32, fade_out: Arc<AtomicU32>) -> Self {
        let pause = 1.0 - f32::from_bits(status.faded.load(Ordering::Relaxed));
        let seen_silenced = status.silenced.load(Ordering::Relaxed);
        let mut m = Self {
            inner,
            status,
            norm: Arc::new(AtomicU32::new(1f32.to_bits())),
            cur_norm: 1.0,
            norm_alpha: 1.0,
            fade_out,
            seen_out: 0,
            ramp: None,
            gate: None,
            aborted: false,
            pause,
            pause_step: 0.0,
            instant_step: 0.0,
            seen_silenced,
            acc: 0.0,
            n: 0,
            smooth: 0.0,
            spectrum: None,
            tail: None,
            phase: 0,
        };
        m.pause_step = 1.0 / m.samples(PAUSE_FADE_MS) as f32;
        m.instant_step = 1.0 / m.samples(INSTANT_FADE_MS) as f32;
        m.norm_alpha = 1.0 - (-1.0 / m.samples(NORM_GLIDE_TAU_MS) as f32).exp();
        if fade_in_ms > 0 {
            m.ramp = Some(Ramp::In {
                at: 0,
                len: m.samples(fade_in_ms),
                equal: fade_in_ms >= EQUAL_POWER_FROM_MS,
            });
        }
        m
    }

    fn with_norm(mut self, norm: Arc<AtomicU32>) -> Self {
        self.cur_norm = f32::from_bits(norm.load(Ordering::Relaxed));
        self.norm = norm;
        self
    }

    fn with_gate(mut self, gate: GaplessGate) -> Self {
        self.gate = Some(gate);
        self
    }

    fn samples(&self, ms: u32) -> u32 {
        let per_sec = self.inner.sample_rate().get() as u64 * self.inner.channels().get() as u64;
        (per_sec * ms as u64 / 1000).max(1) as u32
    }

    fn raw(&mut self) -> Option<f32> {
        let Some(t) = &mut self.tail else {
            return self.inner.next();
        };
        let old = t.old[t.at];
        t.at += 1;
        let s = if t.at > t.from {
            let g = (t.at - t.from) as f32 / (t.old.len() - t.from + 1) as f32;

            self.inner.next().unwrap_or(0.0) * g + old * (1.0 - g)
        } else {
            old
        };
        if t.at == t.old.len() {
            self.tail = None;
        }
        Some(s)
    }
}

impl<S: rodio::Source> Iterator for Meter<S> {
    type Item = rodio::Sample;
    fn next(&mut self) -> Option<Self::Item> {
        if let Some(gate) = self.gate.take() {
            if gate.cancelled.load(Ordering::Acquire)
                || gate.prev_failed.load(Ordering::Acquire)
                || self.status.hushed.load(Ordering::Acquire)
                || self.status.stop_at_end.load(Ordering::Relaxed)
            {
                self.aborted = true;
                return None;
            }
            gate.started.store(true, Ordering::Release);
            let _ = gate.tx.send(AudioCmd::GaplessStarted(gate.generation));

            self.pause = 1.0 - f32::from_bits(self.status.faded.load(Ordering::Relaxed));
            self.seen_silenced = self.status.silenced.load(Ordering::Relaxed);
            let prev = self.status.active_norm.load(Ordering::Relaxed);
            if prev != 0 {
                self.cur_norm = f32::from_bits(prev);
            }
        }
        if self.aborted {
            return None;
        }
        let out = self.fade_out.load(Ordering::Relaxed);
        if out != self.seen_out {
            self.seen_out = out;
            let from = self.ramp.map_or(1.0, Ramp::gain);
            let len = self.samples(out & !HOLD);
            let hold = if out & HOLD != 0 {
                len.saturating_sub(self.samples(QUICK_FADE_MS))
            } else {
                0
            };
            self.ramp = Some(Ramp::Out {
                from,
                at: 0,
                len,
                hold,
                equal: (out & !HOLD) >= EQUAL_POWER_FROM_MS,
            });
        }
        if let Some(Ramp::Out { at, len, .. }) = self.ramp
            && at >= len
        {
            return None;
        }
        let target_norm = f32::from_bits(self.norm.load(Ordering::Relaxed));
        if self.cur_norm != target_norm {
            let diff = target_norm - self.cur_norm;
            self.cur_norm = if diff.abs() < 1e-5 {
                target_norm
            } else {
                self.cur_norm + diff * self.norm_alpha
            };
        }
        if self.seen_out == 0 {
            self.status
                .active_norm
                .store(self.cur_norm.to_bits(), Ordering::Relaxed);
        }
        let mut s = self.raw()? * self.cur_norm;
        if let Some(ramp) = &mut self.ramp {
            s *= ramp.gain();
            match ramp {
                Ramp::In { at, len, .. } => {
                    *at += 1;
                    if *at >= *len {
                        self.ramp = None;
                    }
                }
                Ramp::Out { at, .. } => *at += 1,
            }
        }
        let silenced = self.status.silenced.load(Ordering::Relaxed);
        if silenced != self.seen_silenced {
            self.seen_silenced = silenced;
            self.pause = 0.0;
        }
        let target = if self.status.hushed.load(Ordering::Relaxed) {
            0.0
        } else {
            1.0
        };
        if self.pause != target {
            let step = if self.status.instant_pause.load(Ordering::Relaxed) {
                self.instant_step
            } else {
                self.pause_step
            };
            self.pause = if target > self.pause {
                (self.pause + step).min(1.0)
            } else {
                (self.pause - step).max(0.0)
            };

            if self.seen_out == 0 {
                self.status
                    .faded
                    .store((1.0 - self.pause).to_bits(), Ordering::Relaxed);
            }
        }
        s *= self.pause;

        if self.seen_out == 0 && self.status.spectrum_on.load(Ordering::Relaxed) {
            let inner = &self.inner;
            self.spectrum
                .get_or_insert_with(|| {
                    spectrum::Spectrum::new(inner.sample_rate().get(), inner.channels().get())
                })
                .push(s, &self.status.spectrum);
        }
        self.acc += s * s;
        self.n += 1;
        if self.n == 2048 {
            let rms = (self.acc / 2048.0).sqrt();

            let k = if rms > self.smooth { 0.6 } else { 0.08 };
            self.smooth += (rms - self.smooth) * k;

            if self.seen_out == 0 {
                self.status
                    .level
                    .store(self.smooth.min(1.0).to_bits(), Ordering::Relaxed);
            }
            self.acc = 0.0;
            self.n = 0;
        }
        self.phase = (self.phase + 1) % self.inner.channels().get() as usize;
        Some(s)
    }
}

impl<S: rodio::Source> rodio::Source for Meter<S> {
    fn current_span_len(&self) -> Option<usize> {
        match &self.tail {
            Some(t) if t.at < t.from => Some(t.from - t.at),
            _ => self.inner.current_span_len(),
        }
    }
    fn channels(&self) -> rodio::ChannelCount {
        self.inner.channels()
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.inner.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        let ch = self.inner.channels().get() as usize;
        let pad = (ch - self.phase) % ch;
        let n = pad
            + if self.pause > 0.0 {
                self.samples(SEEK_FADE_MS) as usize / ch * ch
            } else {
                0
            };
        let old: Vec<f32> = std::iter::from_fn(|| self.raw()).take(n).collect();
        let done = self.inner.try_seek(pos);
        let from = if done.is_ok() {
            pad.min(old.len())
        } else {
            old.len()
        };
        self.tail = (!old.is_empty()).then_some(SeekTail { old, at: 0, from });
        done
    }
}

#[derive(Clone)]
pub struct AudioHandle {
    tx: Sender<AudioCmd>,
    pub status: Arc<AudioStatus>,
}

impl AudioHandle {
    pub fn send(&self, cmd: AudioCmd) {
        let _ = self.tx.send(cmd);
    }

    pub fn volume(&self) -> f32 {
        f32::from_bits(self.status.volume.load(Ordering::Relaxed))
    }

    pub fn own_volume(&self) -> f32 {
        self.volume()
    }

    pub fn set_normalize(&self, level: Normalize) {
        self.status.normalize.store(level as u8, Ordering::Relaxed);
        self.status
            .limit
            .store(level != Normalize::Off, Ordering::Relaxed);
        self.send(AudioCmd::Refresh);
    }

    pub fn normalization(&self) -> Option<f32> {
        Some(f32::from_bits(self.status.norm_db.load(Ordering::Relaxed))).filter(|d| !d.is_nan())
    }

    pub fn set_log_volume(&self, on: bool) {
        if self.status.log_volume.swap(on, Ordering::Relaxed) != on {
            let moved = |v: f32| if on { v.cbrt() } else { v.powi(3) };
            self.status
                .volume
                .store(moved(self.volume()).to_bits(), Ordering::Relaxed);
        }
        self.send(AudioCmd::Refresh);
    }

    pub fn set_crossfade(&self, secs: u32) {
        self.status
            .crossfade_ms
            .store(secs * 1000, Ordering::Relaxed);
        if secs > 0 {
            self.send(AudioCmd::ClearNext);
        }
    }

    pub fn set_gapless(&self, on: bool) {
        self.status.gapless.store(on, Ordering::Relaxed);
        if !on {
            self.send(AudioCmd::ClearNext);
        }
    }

    pub fn set_spectrum(&self, on: bool) {
        self.status.spectrum_on.store(on, Ordering::Relaxed);
    }

    pub fn set_pause_fade(&self, on: bool) {
        self.status.instant_pause.store(!on, Ordering::Relaxed);

        self.send(AudioCmd::Refresh);
    }

    pub fn set_skip_silence(&self, on: bool) {
        self.status.skip_silence.store(on, Ordering::Relaxed);
    }

    pub fn set_volume(&self, v: f32) {
        self.status.volume.store(v.to_bits(), Ordering::Relaxed);
        self.send(AudioCmd::Refresh);
    }

    pub fn set_eq(&self, on: bool, gains: &eq::Gains, no_clip: bool) {
        self.status.eq.set(on, gains, no_clip);
    }

    pub fn set_stereo(&self, s: stereo::Settings) {
        self.status.stereo.set(s);
    }

    pub fn set_speed(&self, speed: f32) {
        self.status.speed.set(speed);
    }

    pub fn set_keep_pitch(&self, on: bool) {
        self.status.speed.set_keep_pitch(on);
    }

    pub fn set_pitch(&self, semitones: i32) {
        self.status.speed.set_pitch(semitones);
    }
}

struct SeekJob {
    shared: Arc<Shared>,
    prepared: Prepared,
    pos: Duration,
    live: Option<(Duration, std::time::Instant)>,
    generation: u64,
    seek: u64,
}

type Prepared = Arc<std::sync::Mutex<Option<Receiver<anyhow::Result<TrackDecoder>>>>>;

fn build_seek(
    mut j: SeekJob,
    pending: &std::sync::Mutex<Option<SeekJob>>,
    tx: &Sender<AudioCmd>,
    events: &Sender<AudioEvent>,
) {
    let seekable = !j.pos.is_zero();
    let prepared = if seekable {
        j.prepared.lock().unwrap().take()
    } else {
        None
    };
    let decoder = prepared
        .and_then(|rx| rx.recv().ok())
        .unwrap_or_else(|| stream::decoder(j.shared.clone(), seekable));

    if seekable && decoder.is_ok() {
        let mut next = pending.lock().unwrap();
        if next
            .as_ref()
            .is_some_and(|n| n.generation == j.generation && !n.pos.is_zero())
        {
            j = next.take().unwrap();
        }
    }
    let SeekJob {
        shared,
        pos,
        live,
        generation,
        seek,
        ..
    } = j;
    let res = decoder.map_err(|e| e.to_string()).and_then(|mut d| {
        let pos = live.map_or(pos, |(p, at)| p + at.elapsed());
        if seekable {
            rodio::Source::try_seek(&mut d, pos).map_err(|e| e.to_string())?;
        }
        Ok((d, pos))
    });
    match res {
        Ok((decoder, pos)) => {
            let _ = tx.send(AudioCmd::Replace {
                generation,
                seek,
                decoder,
                at: pos,
                seekable,
            });
        }
        Err(e) => match shared.failure() {
            Some(failure) => {
                let _ = events.send(AudioEvent::Interrupted {
                    generation,
                    at: pos,
                    failure,
                });
            }
            None => {
                let _ = events.send(AudioEvent::Error(crate::tr!(
                    "audio-seek-failed",
                    error = e
                )));
            }
        },
    }
}

struct Fading {
    player: Player,
    shared: Option<Arc<Shared>>,
    norm: Arc<AtomicU32>,
    out: Arc<AtomicU32>,
    waiting: Option<(Instant, Option<Duration>)>,
    outro: bool,
}

struct Queued {
    generation: u64,
    shared: Arc<Shared>,
    fallback_duration_ms: u64,
    fade_out: Arc<AtomicU32>,
    song_ms: Arc<AtomicU64>,
    norm: Arc<AtomicU32>,
    cancelled: Arc<AtomicBool>,
    started: Arc<AtomicBool>,
}

const GAPLESS_STAGE_BEFORE: Duration = Duration::from_secs(10);

impl Fading {
    fn start(&mut self, crossfade: u32) -> u32 {
        let left = self
            .waiting
            .take()
            .and_then(|(at, left)| Some(left?.saturating_sub(at.elapsed())));
        let left = left.map_or(u32::MAX, |l| l.as_millis() as u32);
        let len = crossfade.min(left).max(QUICK_FADE_MS);
        self.out.store(
            if self.outro && left <= crossfade {
                len | HOLD
            } else {
                len
            },
            Ordering::Relaxed,
        );
        len
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Tail {
    silence: Duration,
    fade: Duration,
}

const TAIL: Duration = Duration::from_secs(30);
const TAIL_WINDOW: Duration = Duration::from_millis(50);

const SILENT_DB: f32 = -60.0;

const MAX_LEAD: Duration = Duration::from_secs(8);

const LEAD_MARGIN: Duration = Duration::from_secs(2);

impl Tail {
    fn measure(levels: &[f32], window: Duration) -> Self {
        let mut sorted = levels.to_vec();
        sorted.sort_by(f32::total_cmp);
        let Some(&loud) = sorted.get(sorted.len() * 95 / 100) else {
            return Self::default();
        };
        let quiet = (loud - 50.0).min(SILENT_DB);
        let end = levels.iter().rposition(|&l| l > quiet).map_or(0, |i| i + 1);
        let fade_from = levels[..end]
            .iter()
            .rposition(|&l| l >= loud - 6.0)
            .map_or(0, |i| i + 1);
        Self {
            silence: window * (levels.len() - end) as u32,
            fade: window * (end - fade_from) as u32,
        }
    }

    fn scan(shared: Arc<Shared>, length: Duration) -> Option<Self> {
        let mut d = stream::decoder(shared, true).ok()?;
        let from = length.saturating_sub(TAIL);
        if !from.is_zero() {
            rodio::Source::try_seek(&mut d, from).ok()?;
        }
        let (ch, rate) = (
            rodio::Source::channels(&d).get() as usize,
            rodio::Source::sample_rate(&d).get(),
        );
        Some(Self::measure(&levels(&mut d, ch, rate), TAIL_WINDOW))
    }

    fn outro(self, left: Duration) -> bool {
        self.fade * 2 >= left
    }
}

fn music_end(length: Option<Duration>, tail: Option<Tail>) -> Option<Duration> {
    Some(length?.saturating_sub(tail.map_or(Duration::ZERO, |t| t.silence)))
}

fn levels(src: &mut impl Iterator<Item = f32>, channels: usize, rate: u32) -> Vec<f32> {
    let n = ((TAIL_WINDOW.as_secs_f64() * rate as f64) as usize).max(1) * channels;
    std::iter::from_fn(|| window_db(src, n)).collect()
}

fn window_db(src: &mut impl Iterator<Item = f32>, n: usize) -> Option<f32> {
    let (sum, count) = src
        .take(n)
        .fold((0.0, 0), |(sum, count), s| (sum + s * s, count + 1));
    (count > 0).then(|| 10.0 * (sum / count as f32).log10())
}

fn skip_lead(
    src: &mut impl Iterator<Item = f32>,
    channels: usize,
    rate: u32,
    max: Duration,
) -> Duration {
    let frames = (rate as usize / 100).max(1);
    let most = (max.as_secs_f64() * rate as f64) as usize;
    let mut skipped = 0;
    while skipped < most
        && let Some(db) = window_db(src, frames * channels)
    {
        skipped += frames;
        if db > SILENT_DB {
            break;
        }
    }
    Duration::from_secs(1) * skipped as u32 / rate
}

impl Drop for Fading {
    fn drop(&mut self) {
        if let Some(s) = &self.shared {
            s.cancel();
        }
    }
}

const QUICK_FADE_MS: u32 = 40;

const PAUSE_AFTER: Duration = Duration::from_millis(PAUSE_FADE_MS as u64 + 60);

const INSTANT_PAUSE_AFTER: Duration = Duration::from_millis(INSTANT_FADE_MS as u64 + 60);

fn pause_due(pause_at: Option<Instant>, instant: bool, now: Instant) -> Option<Instant> {
    if instant {
        pause_at.map(|at| at.min(now + INSTANT_PAUSE_AFTER))
    } else {
        pause_at
    }
}

const SLEEP_FADE: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug)]
struct SleepTimer {
    at: Instant,
    fade: Duration,
}

impl SleepTimer {
    fn new(at: Instant, now: Instant) -> Self {
        Self {
            at,
            fade: SLEEP_FADE.min(at.saturating_duration_since(now)),
        }
    }

    fn gain(&self, now: Instant) -> f32 {
        let left = self.at.saturating_duration_since(now);
        if left >= self.fade {
            return 1.0;
        }
        (left.as_secs_f32() / self.fade.as_secs_f32()).powi(3)
    }
}

fn sleep_gain(sleep: Option<SleepTimer>, hush: bool, paused: bool, now: Instant) -> f32 {
    match sleep {
        Some(t) => t.gain(now),
        None if hush && !paused => 0.0,
        None => 1.0,
    }
}

const SLEEP_RISE: Duration = Duration::from_millis(300);

const HANDOFF_WAIT: Duration = Duration::from_secs(3);

fn slider_gain(status: &AudioStatus, v: f32) -> f32 {
    if status.log_volume.load(Ordering::Relaxed) {
        v.powi(3)
    } else {
        v
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Normalize {
    Off,

    #[default]
    Normal,
    Quiet,
}

impl Normalize {
    pub const ALL: [Self; 3] = [Self::Off, Self::Normal, Self::Quiet];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => crate::tr!("ui-off"),
            Self::Normal => crate::tr!("ui-normal"),
            Self::Quiet => crate::tr!("ui-quiet"),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Off => "0",
            Self::Normal => "1",
            Self::Quiet => "quiet",
        }
    }

    pub fn from_key(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|l| l.key() == key)
            .unwrap_or_default()
    }

    fn from_u8(v: u8) -> Self {
        Self::ALL.get(v as usize).copied().unwrap_or(Self::Off)
    }

    fn offset_db(self) -> f32 {
        if self == Self::Quiet { -5.0 } else { 0.0 }
    }
}

const MAX_BOOST_DB: f32 = 6.0;

fn norm_db(status: &AudioStatus, shared: Option<&Shared>) -> Option<f32> {
    let level = Normalize::from_u8(status.normalize.load(Ordering::Relaxed));
    if level == Normalize::Off {
        return None;
    }
    Some((level.offset_db() - shared?.loudness_db?).min(MAX_BOOST_DB))
}

fn norm_gain(status: &AudioStatus, shared: Option<&Shared>) -> f32 {
    norm_db(status, shared).map_or(1.0, |db| 10f32.powf(db / 20.0))
}

fn show_norm(status: &AudioStatus, shared: Option<&Shared>) {
    status.norm_db.store(
        norm_db(status, shared).unwrap_or(f32::NAN).to_bits(),
        Ordering::Relaxed,
    );
}

struct Output {
    mixer: Mixer,
    slot: Arc<std::sync::Mutex<Option<MixerSource>>>,
    sink: Option<MixerDeviceSink>,
    device: Option<String>,
    destination: Destination,
    lost: Arc<AtomicBool>,
    checked: Instant,
}

impl Output {
    fn new(destination: Destination) -> (Self, bool) {
        let device = target(destination.device_id());
        let found = device.is_some();
        let config = device.and_then(|d| d.default_output_config().ok());
        let channels = config
            .as_ref()
            .and_then(|c| std::num::NonZero::new(c.channels()))
            .unwrap_or(std::num::NonZero::new(2).unwrap());
        let rate = config
            .as_ref()
            .and_then(|c| std::num::NonZero::new(c.sample_rate()))
            .unwrap_or(std::num::NonZero::new(48_000).unwrap());
        let (mixer, source) = rodio::mixer::mixer(channels, rate);
        let output = Self {
            mixer,
            slot: Arc::new(std::sync::Mutex::new(Some(source))),
            sink: None,
            device: None,
            destination,
            lost: Arc::new(AtomicBool::new(false)),
            checked: Instant::now(),
        };
        (output, found)
    }

    fn is_open(&self) -> bool {
        self.sink.is_some()
    }

    fn close(&mut self) {
        self.sink = None;
    }

    fn take_source(&self) -> Option<MixerSource> {
        let waited = Instant::now();
        loop {
            if let Some(source) = self.slot.lock().unwrap().take() {
                return Some(source);
            }
            if waited.elapsed() > Duration::from_secs(1) {
                log::warn!("audio: mixer still held by the old device");
                return None;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn reporter(&self, tx: Sender<AudioCmd>) -> impl Fn() + Clone + Send + 'static {
        let lost = self.lost.clone();
        lost.store(false, Ordering::Relaxed);
        move || {
            if !lost.swap(true, Ordering::Relaxed) {
                let _ = tx.send(AudioCmd::DeviceLost);
            }
        }
    }

    fn open(&mut self, tx: Sender<AudioCmd>, status: &AudioStatus) -> bool {
        self.checked = Instant::now();
        self.close();
        self.device = None;
        let report = self.reporter(tx);
        let Some(device) = target(self.destination.device_id()) else {
            return false;
        };
        let id = device_id(&device);
        let on_error = move |e: rodio::cpal::StreamError| {
            log::warn!("audio: output device error: {e}");
            report();
        };
        let sink = match DeviceSinkBuilder::from_device(device)
            .and_then(|b| b.with_error_callback(on_error).open_sink_or_fallback())
        {
            Ok(s) => s,
            Err(e) => {
                log::warn!("audio: couldn't open the output device: {e}");
                forget_stand_in(
                    id.as_deref()
                        .filter(|&i| self.destination.device_id() != Some(i)),
                );
                return false;
            }
        };
        let Some(source) = self.take_source() else {
            return false;
        };
        let mut sink = sink;
        sink.log_on_drop(false);

        let stereo = sink.config().channel_count().get() >= 2;
        sink.mixer()
            .add(Bridge::new(source, self.slot.clone(), status, stereo));

        let rate = sink.config().sample_rate().get().max(1);
        let buffer_ms = match sink.config().buffer_size() {
            rodio::cpal::BufferSize::Fixed(n) => *n as u64 * 1000 / rate as u64,
            rodio::cpal::BufferSize::Default => 0,
        };
        status.latency_ms.store(
            (buffer_ms + 10) as u32 + limiter::LOOKAHEAD_MS,
            Ordering::Relaxed,
        );
        log::info!("audio: output device {:?} at {} Hz", id, rate);
        self.sink = Some(sink);
        self.device = id;
        true
    }

    fn default_changed(&mut self) -> bool {
        self.checked = Instant::now();
        let want = target(self.destination.device_id()).and_then(|d| device_id(&d));
        want.is_some() && want != self.device
    }
}

const SILENT_LEVEL: f32 = 0.001;

const SILENT_FOR: Duration = Duration::from_secs(3);

fn silent_tail(
    quiet_from: &mut Option<Duration>,
    level: f32,
    pos: Duration,
    length: Option<Duration>,
) -> bool {
    if level >= SILENT_LEVEL || length.is_none_or(|d| pos * 2 < d) {
        *quiet_from = None;
        return false;
    }
    pos.saturating_sub(*quiet_from.get_or_insert(pos)) >= SILENT_FOR
}

fn clear(player: &mut Player, output: &Output) {
    let fresh = Player::connect_new(&output.mixer);
    fresh.set_volume(player.volume());
    fresh.pause();
    *player = fresh;
}

#[allow(clippy::too_many_arguments)]
fn put_in<S: rodio::Source + Send + 'static>(
    player: &mut Player,
    mixer: &Mixer,
    fading: &mut Vec<Fading>,
    fade_out: &mut Arc<AtomicU32>,
    norm: &Arc<AtomicU32>,
    status: &Arc<AudioStatus>,
    song: S,
    heard: bool,
) {
    let paused = player.is_paused();
    let fade = heard && !paused;

    let (fresh, out) = Player::new();
    fresh.set_volume(player.volume());
    if paused {
        fresh.pause();
    }
    let old_out = std::mem::replace(fade_out, Arc::new(AtomicU32::new(0)));
    fresh.append(
        Meter::new(
            song,
            status.clone(),
            if fade { SEEK_FADE_MS } else { 0 },
            fade_out.clone(),
        )
        .with_norm(norm.clone()),
    );
    let old = std::mem::replace(player, fresh);
    mixer.add(out);
    if fade {
        old_out.store(SEEK_FADE_MS, Ordering::Relaxed);

        let norm = Arc::new(AtomicU32::new(norm.load(Ordering::Relaxed)));
        fading.push(Fading {
            player: old,
            shared: None,
            norm,
            out: old_out,
            waiting: None,
            outro: false,
        });
    }
}

fn target(preferred: Option<&str>) -> Option<rodio::cpal::Device> {
    let host = rodio::cpal::default_host();
    if let Some(want) = preferred
        && let Some(d) = host
            .output_devices()
            .ok()
            .and_then(|mut all| all.find(|d| device_id(d).is_some_and(|i| i == want)))
    {
        return Some(d);
    }

    if host.id().name() != "Alsa" {
        return host.default_output_device();
    }
    let default = Pcm::new(host.default_output_device()?)?;
    let stand_ins = || {
        let mut all: Vec<Pcm> = host
            .output_devices()
            .map_or_default(|list| list.filter_map(Pcm::new).collect());
        let ids = all.iter().map(|p| p.id.clone()).collect();
        fallbacks(ids)
            .into_iter()
            .filter_map(|id| {
                let at = all.iter().position(|p| p.id == id)?;
                Some(all.swap_remove(at))
            })
            .collect()
    };
    let mut state = STAND_IN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let plays = |p: &Pcm| p.device.default_output_config().is_ok();
    resolve(&mut state, Instant::now(), default, plays, stand_ins).map(|p| p.device)
}

fn device_id(d: &rodio::cpal::Device) -> Option<String> {
    {
        use rodio::cpal::platform::DeviceInner;
        static KNOWN: std::sync::Mutex<Vec<(rodio::cpal::Device, String)>> =
            std::sync::Mutex::new(Vec::new());
        let same =
            |a: &rodio::cpal::Device, b: &rodio::cpal::Device| match (a.as_inner(), b.as_inner()) {
                (DeviceInner::Wasapi(a), DeviceInner::Wasapi(b)) => a == b,

                #[allow(unreachable_patterns)]
                _ => false,
            };
        let mut known = KNOWN
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, id)) = known.iter().find(|(k, _)| same(k, d)) {
            return Some(id.clone());
        }
        let id = d.id().ok()?.to_string();
        if matches!(d.as_inner(), DeviceInner::Wasapi(_)) {
            known.push((d.clone(), id.clone()));
        }
        Some(id)
    }
}

#[derive(Clone)]
struct Pcm {
    id: String,
    device: rodio::cpal::Device,
}

impl Pcm {
    fn new(device: rodio::cpal::Device) -> Option<Self> {
        Some(Self {
            id: device.id().ok()?.to_string(),
            device,
        })
    }
}

impl PartialEq for Pcm {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl AsRef<str> for Pcm {
    fn as_ref(&self) -> &str {
        &self.id
    }
}

static STAND_IN: std::sync::Mutex<StandIn<Pcm>> = std::sync::Mutex::new(StandIn {
    resolved: None,
    failed: Vec::new(),
});

const STAND_IN_FOR: Duration = Duration::from_secs(30);

const FAILED_FOR: Duration = Duration::from_secs(300);

struct StandIn<D> {
    resolved: Option<Resolved<D>>,
    failed: Vec<(String, Instant)>,
}

struct Resolved<D> {
    stand_in: Option<D>,
    since: Instant,
}

fn forget_stand_in(id: Option<&str>) {
    forget(
        &mut STAND_IN
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
        id,
        Instant::now(),
    );
}

fn forget<D>(state: &mut StandIn<D>, id: Option<&str>, now: Instant) {
    state.resolved = None;
    state
        .failed
        .retain(|(_, at)| now.duration_since(*at) < FAILED_FOR);
    if let Some(id) = id {
        state.failed.push((id.to_owned(), now));
    }
}

fn resolve<D: Clone + PartialEq + AsRef<str>>(
    state: &mut StandIn<D>,
    now: Instant,
    default: D,
    plays: impl Fn(&D) -> bool,
    stand_ins: impl FnOnce() -> Vec<D>,
) -> Option<D> {
    let kept = match &state.resolved {
        Some(Resolved { stand_in: None, .. }) => return Some(default),
        Some(Resolved {
            stand_in: Some(d),
            since,
        }) if now.duration_since(*since) < STAND_IN_FOR => return Some(d.clone()),
        Some(Resolved { stand_in, .. }) => stand_in.clone(),
        None => None,
    };
    state
        .failed
        .retain(|(_, at)| now.duration_since(*at) < FAILED_FOR);
    let failed = |d: &D| state.failed.iter().any(|(id, _)| id == d.as_ref());
    if !failed(&default) && plays(&default) {
        state.resolved = Some(Resolved {
            stand_in: None,
            since: now,
        });
        return Some(default);
    }
    let found = stand_ins().into_iter().find(|d| match &kept {
        Some(k) if k == d => true,

        Some(k) if stand_in_rank(d.as_ref()) >= stand_in_rank(k.as_ref()) => false,
        _ => !failed(d) && plays(d),
    });
    state.resolved = found.clone().map(|d| Resolved {
        stand_in: Some(d),
        since: now,
    });
    found
}

fn fallbacks(ids: Vec<String>) -> Vec<String> {
    let mut ranked: Vec<(u8, String)> = ids
        .into_iter()
        .filter_map(|id| Some((stand_in_rank(&id)?, id)))
        .collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().map(|(_, id)| id).collect()
}

fn stand_in_rank(id: &str) -> Option<u8> {
    match id {
        "alsa:pipewire" => Some(0),
        "alsa:pulse" => Some(1),
        _ => Some(alsa_rank(id)? + 2),
    }
}

#[derive(Clone, PartialEq)]
pub struct OutputDevice {
    pub id: String,
    pub name: String,
}

pub fn output_devices(picked: Option<&str>) -> Vec<OutputDevice> {
    let Ok(all) = rodio::cpal::default_host().output_devices() else {
        return Vec::new();
    };
    let all = all
        .filter_map(|d| {
            let id = device_id(&d)?;
            let desc = d.description().ok()?;

            let name = desc
                .extended()
                .first()
                .cloned()
                .unwrap_or_else(|| desc.name().to_owned());
            Some(OutputDevice { id, name })
        })
        .collect();
    offered(all, picked)
}

fn offered(all: Vec<OutputDevice>, picked: Option<&str>) -> Vec<OutputDevice> {
    let server = sound_server(&all);

    let mut out: Vec<(u8, OutputDevice)> = Vec::new();
    for d in all {
        let rank = match alsa_rank(&d.id) {
            _ if picked == Some(d.id.as_str()) => 0,
            _ if server == Some(d.id.as_str()) => 1,
            Some(rank) => rank + 1,
            None => continue,
        };

        let alsa = d.id.starts_with("alsa:");
        match out.iter_mut().find(|(_, o)| alsa && o.name == d.name) {
            Some(best) if rank < best.0 => *best = (rank, d),
            Some(_) => {}
            None => out.push((rank, d)),
        }
    }
    let mut out: Vec<OutputDevice> = out.into_iter().map(|(_, d)| d).collect();
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

fn sound_server(all: &[OutputDevice]) -> Option<&'static str> {
    let default = all
        .iter()
        .find(|d| d.id == "alsa:default")
        .map_or_default(|d| d.name.to_lowercase());
    [("alsa:pipewire", "pipewire"), ("alsa:pulse", "pulse")]
        .into_iter()
        .find(|(id, _)| all.iter().any(|d| d.id == *id))
        .filter(|(_, named)| !default.contains(named))
        .map(|(id, _)| id)
}

fn alsa_rank(id: &str) -> Option<u8> {
    let Some(pcm) = id.strip_prefix("alsa:") else {
        return Some(0);
    };

    if !pcm.contains("CARD=") {
        return None;
    }
    match pcm.split_once(':').map_or(pcm, |(kind, _)| kind) {
        "sysdefault" => Some(0),
        "front" | "hdmi" => Some(1),
        "iec958" => Some(2),
        "plughw" => Some(3),

        "hw" | "usbstream" => None,
        kind if kind.starts_with("surround") => None,
        _ => Some(4),
    }
}

struct Bridge {
    inner: Option<MixerSource>,
    slot: Arc<std::sync::Mutex<Option<MixerSource>>>,
    frame: Vec<f32>,
    at: usize,
    eq: eq::Eq,
    stereo: Option<stereo::Stereo>,
    limiter: limiter::Limiter,
}

impl Bridge {
    fn new(
        source: MixerSource,
        slot: Arc<std::sync::Mutex<Option<MixerSource>>>,
        status: &AudioStatus,
        stereo: bool,
    ) -> Self {
        let channels = rodio::Source::channels(&source).get();
        let rate = rodio::Source::sample_rate(&source).get();
        let eq = eq::Eq::new(status.eq.clone(), rate, channels);
        let stereo = stereo.then(|| stereo::Stereo::new(status.stereo.clone(), rate));
        let limiter = limiter::Limiter::new(status.limit.clone(), rate, channels);
        Self {
            inner: Some(source),
            slot,
            frame: vec![0.0; channels.max(1) as usize],
            at: 0,
            eq,
            stereo,
            limiter,
        }
    }
}

impl Iterator for Bridge {
    type Item = rodio::Sample;
    fn next(&mut self) -> Option<Self::Item> {
        let channel = self.at;
        self.at = (self.at + 1) % self.frame.len();
        if channel == 0 {
            for (c, s) in self.frame.iter_mut().enumerate() {
                *s = self.eq.process(
                    self.inner.as_mut().and_then(Iterator::next).unwrap_or(0.0),
                    c,
                );
            }
            if let Some(st) = &mut self.stereo {
                st.process(&mut self.frame);
                if st.boosts() {
                    self.limiter.boost();
                }
            }
        }
        Some(self.limiter.process(self.frame[channel], channel))
    }
}

impl rodio::Source for Bridge {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> rodio::ChannelCount {
        self.inner.as_ref().map_or(
            std::num::NonZero::new(self.frame.len() as u16).unwrap(),
            |s| s.channels(),
        )
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.inner
            .as_ref()
            .map_or(std::num::NonZero::new(48_000).unwrap(), |s| s.sample_rate())
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        if let Some(source) = self.inner.take() {
            *self.slot.lock().unwrap() = Some(source);
        }
    }
}

const DEVICE_CHECK: Duration = Duration::from_secs(1);

const IDLE_CLOSE: Duration = Duration::from_secs(30);

pub fn spawn(
    volume: f32,
    log_volume: bool,
    device: Destination,
    events: Sender<AudioEvent>,
    wake: impl Fn() + Send + 'static,
) -> AudioHandle {
    let (tx, rx) = unbounded();
    let status = Arc::new(AudioStatus::default());
    status.volume.store(volume.to_bits(), Ordering::Relaxed);
    status.log_volume.store(log_volume, Ordering::Relaxed);
    let st = status.clone();
    std::thread::Builder::new()
        .name("audio".into())
        .spawn({
            let tx = tx.clone();
            move || run(rx, tx, st, volume, device, events, wake)
        })
        .expect("spawn audio thread");
    AudioHandle { tx, status }
}

fn run(
    rx: Receiver<AudioCmd>,
    tx: Sender<AudioCmd>,
    status: Arc<AudioStatus>,
    volume: f32,
    device: Destination,
    events: Sender<AudioEvent>,
    wake: impl Fn(),
) {
    let (mut output, found) = Output::new(device);
    if !found {
        let _ = events.send(AudioEvent::Error(crate::tr!("audio-no-device").to_owned()));
        wake();
    }
    let mut player = Player::connect_new(&output.mixer);
    player.set_volume(slider_gain(&status, volume));

    let mut fade_out = Arc::new(AtomicU32::new(0));
    let mut norm = Arc::new(AtomicU32::new(1f32.to_bits()));

    let mut fading: Vec<Fading> = Vec::new();

    let mut queued: Option<Queued> = None;

    let mut ending_sent = false;
    let mut prepare_sent = false;

    let mut length: Option<Duration> = None;

    let mut tail: Option<Arc<std::sync::OnceLock<Tail>>> = None;
    let tail_known =
        |t: &Option<Arc<std::sync::OnceLock<Tail>>>| t.as_ref().and_then(|t| t.get().copied());

    let mut current: u64 = 0;
    let mut shared: Option<Arc<Shared>> = None;

    let mut song_ms = Arc::new(AtomicU64::new(0));

    let song_pos = |ms: &AtomicU64| Duration::from_millis(ms.load(Ordering::Relaxed));
    let tempo = |decoder, from, ms: &Arc<AtomicU64>| {
        tempo::Tempo::new(decoder, status.speed.clone(), from, ms.clone())
    };

    let clear_queued =
        |queued: &mut Option<Queued>, prepare_sent: &mut bool, discard: bool| -> bool {
            status.staged_gen.store(0, Ordering::Release);
            *prepare_sent = false;
            let Some(q) = queued.as_ref() else {
                return false;
            };
            if !discard && q.started.load(Ordering::Acquire) {
                return false;
            }
            q.cancelled.store(true, Ordering::Release);
            queued.take();
            true
        };
    let start_prepared_seek = |s: &Arc<Shared>, is_seekable: bool| -> Prepared {
        let prepared = Prepared::default();

        if !is_seekable && !s.opus && s.duration_ms >= 20 * 60 * 1000 {
            let (sender, receiver) = crossbeam_channel::bounded(1);
            let shared = s.clone();
            std::thread::spawn(move || {
                let _ = sender.send(stream::decoder(shared, true));
            });
            *prepared.lock().unwrap() = Some(receiver);
        }
        prepared
    };

    let mut seekable = false;

    let mut prepared_seek = Prepared::default();

    let mut seek_seq: u64 = 0;
    let seek_job: Arc<std::sync::Mutex<Option<SeekJob>>> = Default::default();
    let seek_busy = Arc::new(std::sync::atomic::AtomicBool::new(false));

    let mut dev_lost = std::env::var("YTM_DEVICE_LOST")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .map(Duration::from_secs_f32);

    let mut idle_since: Option<Instant> = Some(Instant::now());

    let mut pause_at: Option<Instant> = None;

    let mut sleep: Option<SleepTimer> = None;
    let mut sleep_hush = false;
    let mut sleep_vol = 1.0f32;
    let mut sleep_rise = None;

    let mut quiet_from: Option<Duration> = None;

    loop {
        let timeout = match idle_since {
            _ if sleep_rise.is_some() => Duration::from_millis(10),
            None => Duration::from_millis(100),
            Some(since) if output.is_open() => IDLE_CLOSE
                .saturating_sub(since.elapsed())
                .max(Duration::from_millis(10)),
            Some(_) => Duration::from_secs(3600),
        };
        let timeout = [pause_at, sleep.map(|t| t.at)]
            .into_iter()
            .flatten()
            .fold(timeout, |t, at| {
                t.min(at.saturating_duration_since(Instant::now()))
            });
        match rx.recv_timeout(timeout) {
            Ok(AudioCmd::Start {
                generation,
                mut decoder,
                shared: s,
                at,
            }) => {
                if generation != status.wanted_gen.load(Ordering::Relaxed) {
                    log::debug!("audio: dropping stale generation {generation}");
                    continue;
                }
                log::debug!("audio: start generation {generation}");

                if (!output.is_open() || output.default_changed())
                    && !output.open(tx.clone(), &status)
                {
                    let _ =
                        events.send(AudioEvent::Error(crate::tr!("audio-no-device").to_owned()));
                    wake();
                }
                clear_queued(&mut queued, &mut prepare_sent, true);
                clear(&mut player, &output);

                pause_at = None;
                if status.hushed.swap(false, Ordering::Relaxed) {
                    fading.clear();
                }
                let gain = norm_gain(&status, Some(&s));
                show_norm(&status, Some(&s));
                log::info!(
                    "audio: loudness {:?} dB, normalization gain {gain:.3}",
                    s.loudness_db
                );

                if sleep_hush && sleep.is_none() {
                    sleep_vol = 1.0;
                } else if fading.iter().all(|f| f.player.empty())
                    && let Some(timer) = sleep
                {
                    sleep_vol = sleep_vol.min(timer.gain(Instant::now()));
                }
                sleep_hush = false;
                player.set_volume(
                    slider_gain(
                        &status,
                        f32::from_bits(status.volume.load(Ordering::Relaxed)),
                    ) * sleep_vol,
                );

                fading.retain(|f| !f.player.empty());

                let lead = if at.is_zero() && !s.feed && fading.iter().any(|f| f.waiting.is_some())
                {
                    let (ch, rate) = (
                        rodio::Source::channels(&decoder).get() as usize,
                        rodio::Source::sample_rate(&decoder).get(),
                    );
                    skip_lead(
                        &mut decoder,
                        ch,
                        rate,
                        s.head_in_memory().saturating_sub(LEAD_MARGIN).min(MAX_LEAD),
                    )
                } else {
                    Duration::ZERO
                };
                let crossfade = status.crossfade_ms.load(Ordering::Relaxed);
                let mut fade_in = 0;
                for f in fading.iter_mut().filter(|f| f.waiting.is_some()) {
                    fade_in = f.start(crossfade);
                    log::debug!(
                        "audio: crossfade into generation {generation} over {fade_in} ms, {lead:?} of silence skipped"
                    );
                }
                fade_out = Arc::new(AtomicU32::new(0));
                norm = Arc::new(AtomicU32::new(gain.to_bits()));
                song_ms = Arc::new(AtomicU64::new(0));
                let position_start = at + lead;
                player.append(
                    Meter::new(
                        tempo(decoder, position_start, &song_ms),
                        status.clone(),
                        fade_in,
                        fade_out.clone(),
                    )
                    .with_norm(norm.clone()),
                );
                player.play();

                if s.duration_ms > 0 {
                    status.duration_ms.store(s.duration_ms, Ordering::Relaxed);
                }
                length = status.duration();
                quiet_from = None;
                tail = None;
                if let Some(old) = shared.replace(s.clone())
                    && !Arc::ptr_eq(&old, &s)
                {
                    old.cancel();
                }
                current = generation;
                seekable = !at.is_zero();

                prepared_seek = start_prepared_seek(&s, seekable);
                ending_sent = false;
                status.stream_ms.store(s.duration_ms, Ordering::Relaxed);
                status.started_gen.store(generation, Ordering::Release);
                status.playing.store(true, Ordering::Relaxed);
            }
            Ok(AudioCmd::QueueNext {
                after,
                generation,
                tempo: next_tempo,
                song_ms: next_song_ms,
                shared: s,
                fallback_duration_ms,
            }) => {
                let prev_failed = (after == current
                    && current != 0
                    && status.staged_gen.load(Ordering::Acquire) == generation
                    && !player.empty()
                    && status.gapless.load(Ordering::Relaxed)
                    && !status.hushed.load(Ordering::Relaxed)
                    && queued.is_none())
                .then(|| shared.as_ref().map(|c| c.failed_flag()))
                .flatten();
                let Some(prev_failed) = prev_failed else {
                    if shared.as_ref().is_none_or(|c| !Arc::ptr_eq(c, &s)) {
                        s.cancel();
                    }
                    continue;
                };
                let gain = norm_gain(&status, Some(&s));
                let (next_fade_out, next_norm) = (
                    Arc::new(AtomicU32::new(0)),
                    Arc::new(AtomicU32::new(gain.to_bits())),
                );
                let (cancelled, started) = (
                    Arc::new(AtomicBool::new(false)),
                    Arc::new(AtomicBool::new(false)),
                );
                let gate = GaplessGate {
                    generation,
                    cancelled: cancelled.clone(),
                    prev_failed,
                    started: started.clone(),
                    tx: tx.clone(),
                };
                player.append(
                    Meter::new(*next_tempo, status.clone(), 0, next_fade_out.clone())
                        .with_norm(next_norm.clone())
                        .with_gate(gate),
                );
                log::debug!(
                    "audio: queued gapless generation {generation} behind {after} (norm {gain:.3})"
                );
                queued = Some(Queued {
                    generation,
                    shared: s,
                    fallback_duration_ms,
                    fade_out: next_fade_out,
                    song_ms: next_song_ms,
                    norm: next_norm,
                    cancelled,
                    started,
                });
            }
            Ok(AudioCmd::ClearNext) => {
                if clear_queued(&mut queued, &mut prepare_sent, false) {
                    log::debug!("audio: cleared queued gapless track");
                }
            }
            Ok(AudioCmd::GaplessStarted(generation)) => {
                if !queued.as_ref().is_some_and(|q| q.generation == generation) {
                    continue;
                }
                let q = queued.take().unwrap();

                if status
                    .wanted_gen
                    .compare_exchange(current, q.generation, Ordering::AcqRel, Ordering::Relaxed)
                    .is_err()
                {
                    log::debug!(
                        "audio: dropping gapless generation {generation}, wanted_gen moved on"
                    );
                    clear(&mut player, &output);
                    if shared.as_ref().is_none_or(|c| !Arc::ptr_eq(c, &q.shared)) {
                        q.shared.cancel();
                    }
                    current = 0;
                    continue;
                }
                let _ = status.staged_gen.compare_exchange(
                    q.generation,
                    0,
                    Ordering::AcqRel,
                    Ordering::Relaxed,
                );
                log::debug!("audio: gapless switched {current} -> {generation}");
                if let Some(old) = shared.replace(q.shared.clone())
                    && !Arc::ptr_eq(&old, &q.shared)
                {
                    old.cancel();
                }
                current = q.generation;
                fade_out = q.fade_out;
                song_ms = q.song_ms;
                norm = q.norm;
                seekable = false;
                prepared_seek = start_prepared_seek(&q.shared, false);
                quiet_from = None;
                tail = None;
                ending_sent = false;
                prepare_sent = false;
                let dur_ms = if q.shared.duration_ms > 0 {
                    q.shared.duration_ms
                } else {
                    q.fallback_duration_ms
                };
                status.duration_ms.store(dur_ms, Ordering::Relaxed);
                length = status.duration();
                show_norm(&status, Some(&q.shared));
                status
                    .stream_ms
                    .store(q.shared.duration_ms, Ordering::Relaxed);
                status.started_gen.store(q.generation, Ordering::Release);
                status.set_position(song_pos(&song_ms).as_millis() as u64);
                status.playing.store(true, Ordering::Relaxed);
                let _ = events.send(AudioEvent::GaplessAdvanced {
                    generation: q.generation,
                });
                wake();
            }
            Ok(AudioCmd::Replace {
                generation,
                seek,
                decoder,
                at,
                seekable: s,
            }) => {
                if generation != current || seek != seek_seq {
                    continue;
                }
                log::debug!("audio: seek to {at:?} via new decoder (seekable: {s})");
                seekable = s;

                if let Some(q) = &queued {
                    q.fade_out.store(SEEK_FADE_MS, Ordering::Relaxed);
                }
                clear_queued(&mut queued, &mut prepare_sent, true);

                song_ms = Arc::new(AtomicU64::new(0));
                let song = tempo(decoder, at, &song_ms);
                let heard = output.is_open();
                put_in(
                    &mut player,
                    &output.mixer,
                    &mut fading,
                    &mut fade_out,
                    &norm,
                    &status,
                    song,
                    heard,
                );

                status.set_position(at.as_millis() as u64);
                wake();
            }
            Ok(AudioCmd::SleepAt(at)) => sleep = at.map(|at| SleepTimer::new(at, Instant::now())),
            Ok(AudioCmd::Pause) => {
                log::debug!("audio: pause at {:?}", song_pos(&song_ms));

                clear_queued(&mut queued, &mut prepare_sent, false);

                status.hushed.store(true, Ordering::Relaxed);
                if !player.is_paused() && pause_at.is_none() {
                    let after = if status.instant_pause.load(Ordering::Relaxed) {
                        INSTANT_PAUSE_AFTER
                    } else {
                        PAUSE_AFTER
                    };
                    pause_at = Some(Instant::now() + after);
                }
                status.playing.store(false, Ordering::Relaxed);

                wake();
            }
            Ok(AudioCmd::Resume) => {
                log::debug!("audio: resume (generation {current})");
                if current != 0 {
                    if !output.is_open() || output.default_changed() {
                        output.open(tx.clone(), &status);
                    }
                    if sleep_hush && sleep.is_none() {
                        sleep_vol = 1.0;
                        let v = slider_gain(
                            &status,
                            f32::from_bits(status.volume.load(Ordering::Relaxed)),
                        );
                        player.set_volume(v);
                        fading.iter().for_each(|f| f.player.set_volume(v));
                    }

                    status.hushed.store(false, Ordering::Relaxed);
                    sleep_hush = false;
                    pause_at = None;
                    player.play();
                    fading.iter().for_each(|f| f.player.play());
                    status.playing.store(true, Ordering::Relaxed);
                    wake();
                }
            }

            Ok(AudioCmd::Handoff)
                if status.crossfade_ms.load(Ordering::Relaxed) > 0
                    && current != 0
                    && !player.is_paused()
                    && !player.empty()
                    && fading.iter().all(|f| f.player.empty()) =>
            {
                clear_queued(&mut queued, &mut prepare_sent, true);

                let (pos, known) = (song_pos(&song_ms), tail_known(&tail));
                let end = music_end(length, known);
                let left = end.map(|e| e.saturating_sub(pos).div_f32(status.speed()));
                let outro = known
                    .zip(end)
                    .is_some_and(|(t, e)| t.outro(e.saturating_sub(pos)));
                log::debug!(
                    "audio: handing off from generation {current}, {left:?} left (ends {known:?}, in its outro: {outro})"
                );
                let old = std::mem::replace(&mut player, Player::connect_new(&output.mixer));
                fading.push(Fading {
                    player: old,
                    shared: shared.take(),
                    norm: norm.clone(),
                    out: fade_out.clone(),
                    waiting: Some((Instant::now(), left)),
                    outro,
                });
                current = 0;
                prepared_seek = Prepared::default();
                status.playing.store(false, Ordering::Relaxed);
                status.set_position(0);
            }
            Ok(cmd @ (AudioCmd::Stop | AudioCmd::Handoff)) => {
                clear_queued(&mut queued, &mut prepare_sent, true);
                if matches!(cmd, AudioCmd::Handoff) {
                    for f in &mut fading {
                        f.waiting = None;
                        f.out.store(QUICK_FADE_MS, Ordering::Relaxed);
                    }
                    log::debug!("audio: skipped mid-crossfade, cutting over");
                    if current != 0 && !player.is_paused() && !player.empty() {
                        fade_out.store(QUICK_FADE_MS, Ordering::Relaxed);
                        let old =
                            std::mem::replace(&mut player, Player::connect_new(&output.mixer));
                        fading.push(Fading {
                            player: old,
                            shared: shared.take(),
                            norm: norm.clone(),
                            out: fade_out.clone(),
                            waiting: None,
                            outro: false,
                        });
                    } else {
                        clear(&mut player, &output);
                    }
                } else {
                    clear(&mut player, &output);
                    fading.clear();
                }
                current = 0;
                prepared_seek = Prepared::default();

                if let Some(old) = shared.take() {
                    old.cancel();
                }
                status.playing.store(false, Ordering::Relaxed);
                status.set_position(0);
            }
            Ok(AudioCmd::Seek(pos)) => {
                let live: Option<(Duration, std::time::Instant)> = None;
                seek_seq += 1;
                if current == 0 {
                    continue;
                }

                quiet_from = None;
                clear_queued(&mut queued, &mut prepare_sent, false);

                ending_sent = false;

                for f in &fading {
                    f.out.store(QUICK_FADE_MS, Ordering::Relaxed);
                }

                if !output.is_open() && output.open(tx.clone(), &status) {
                    idle_since = Some(Instant::now());
                }

                let in_place =
                    seekable && shared.as_ref().is_none_or(|s| !s.feed || s.is_complete());
                if in_place && output.is_open() && player.try_seek(pos).is_ok() {
                    log::debug!("audio: seek to {pos:?} in place");
                    status.set_position(pos.as_millis() as u64);
                    wake();
                    continue;
                }

                if let Some(s) = shared.clone() {
                    *seek_job.lock().unwrap() = Some(SeekJob {
                        shared: s,
                        prepared: prepared_seek.clone(),
                        pos,
                        live,
                        generation: current,
                        seek: seek_seq,
                    });
                    if !seek_busy.swap(true, Ordering::AcqRel) {
                        let (job, busy, tx, events) = (
                            seek_job.clone(),
                            seek_busy.clone(),
                            tx.clone(),
                            events.clone(),
                        );
                        std::thread::spawn(move || {
                            loop {
                                let next = job.lock().unwrap().take();
                                if let Some(j) = next {
                                    build_seek(j, &job, &tx, &events)
                                } else {
                                    busy.store(false, Ordering::Release);

                                    if job.lock().unwrap().is_none()
                                        || busy.swap(true, Ordering::AcqRel)
                                    {
                                        break;
                                    }
                                }
                            }
                        });
                    }
                }
            }

            Ok(AudioCmd::Warm) => {
                if !output.is_open() && output.open(tx.clone(), &status) {
                    idle_since = idle_since.map(|_| Instant::now());
                }
            }
            Ok(AudioCmd::DeviceLost) => {
                let was = output.device.clone();

                output.open(tx.clone(), &status);

                if output.device != was
                    && !player.is_paused()
                    && (current != 0 || !fading.is_empty())
                {
                    log::info!("audio: output device gone, pausing");
                    clear_queued(&mut queued, &mut prepare_sent, false);
                    status.hushed.store(true, Ordering::Relaxed);
                    status.silence();
                    pause_at = None;
                    player.pause();
                    fading.iter().for_each(|f| f.player.pause());
                    status.playing.store(false, Ordering::Relaxed);
                    wake();
                }
            }
            Ok(AudioCmd::SetDestination(to)) => {
                log::info!("audio: playing on {to:?}");
                output.destination = to;
                if (output.is_open() || idle_since.is_none())
                    && (!output.is_open() || output.default_changed())
                {
                    output.open(tx.clone(), &status);
                }
            }
            Ok(AudioCmd::Refresh) => {
                let v = f32::from_bits(status.volume.load(Ordering::Relaxed));
                let v = slider_gain(&status, v) * sleep_vol;
                player.set_volume(v);
                norm.store(
                    norm_gain(&status, shared.as_deref()).to_bits(),
                    Ordering::Relaxed,
                );

                if shared.is_some() {
                    show_norm(&status, shared.as_deref());
                }
                if let Some(q) = &queued {
                    q.norm.store(
                        norm_gain(&status, Some(&q.shared)).to_bits(),
                        Ordering::Relaxed,
                    );
                }
                for f in &fading {
                    f.player.set_volume(v);
                    f.norm.store(
                        norm_gain(&status, f.shared.as_deref()).to_bits(),
                        Ordering::Relaxed,
                    );
                }
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return,
        }

        if sleep.is_some_and(|t| t.at <= Instant::now()) {
            sleep = None;
            sleep_hush = true;
            log::info!("audio: sleep timer, pausing");
            let _ = tx.send(AudioCmd::Pause);
        }
        if current != 0 && dev_lost.is_some_and(|lost| song_pos(&song_ms) >= lost) {
            dev_lost = None;
            log::info!("audio: dev hook: output device lost");
            output.close();
            output.device = Some("dev-hook-gone".into());
            output.lost.store(true, Ordering::Relaxed);
            let _ = tx.send(AudioCmd::DeviceLost);
        }

        pause_at = pause_due(
            pause_at,
            status.instant_pause.load(Ordering::Relaxed),
            Instant::now(),
        );
        if pause_at.is_some_and(|at| at <= Instant::now()) {
            pause_at = None;
            status.silence();
            player.pause();
            fading.iter().for_each(|f| f.player.pause());
        }

        let paused = player.is_paused();
        sleep_hush &= !paused;
        let now = Instant::now();
        let target = sleep_gain(sleep, sleep_hush, paused, now);
        let next = if target > sleep_vol && !paused {
            let last = sleep_rise.replace(now).unwrap_or(now);
            (sleep_vol + (now - last).as_secs_f32() / SLEEP_RISE.as_secs_f32()).min(target)
        } else {
            target
        };
        if next == target {
            sleep_rise = None;
        }
        if next != sleep_vol {
            sleep_vol = next;
            let v = slider_gain(
                &status,
                f32::from_bits(status.volume.load(Ordering::Relaxed)),
            ) * sleep_vol;
            player.set_volume(v);
            for f in &fading {
                f.player.set_volume(v);
            }
        }
        if (current != 0 || !fading.is_empty())
            && !player.is_paused()
            && output.checked.elapsed() >= DEVICE_CHECK
            && !output.lost.load(Ordering::Relaxed)
            && (!output.is_open() || output.default_changed())
        {
            output.open(tx.clone(), &status);
        }

        if (current != 0 || !fading.is_empty()) && !player.is_paused() {
            idle_since = None;
        } else if idle_since.get_or_insert_with(Instant::now).elapsed() >= IDLE_CLOSE
            && output.is_open()
        {
            log::info!("audio: nothing playing, letting go of the output device");
            output.close();
            output.device = None;
        }
        if !fading.is_empty() {
            for f in fading
                .iter_mut()
                .filter(|f| f.waiting.is_some_and(|(at, _)| at.elapsed() > HANDOFF_WAIT))
            {
                log::debug!(
                    "audio: next song not ready, fading out over {} ms",
                    f.start(status.crossfade_ms.load(Ordering::Relaxed))
                );
            }
            fading.retain(|f| !f.player.empty());
            if fading.is_empty() {
                log::debug!("audio: crossfade done");
            }
        }
        if current != 0 {
            let pos = song_pos(&song_ms);
            status.set_position(pos.as_millis() as u64);

            let crossfade =
                Duration::from_millis(status.auto_crossfade_ms() as u64).mul_f32(status.speed());
            let fades = !crossfade.is_zero()
                && shared
                    .as_ref()
                    .is_some_and(|s| s.error().is_none() && !s.feed);

            if fades
                && tail.is_none()
                && let (Some(d), Some(s)) = (length, &shared)
                && pos + TAIL * 2 >= d
                && s.is_complete()
            {
                let (slot, s) = (Arc::new(std::sync::OnceLock::new()), s.clone());
                tail = Some(slot.clone());
                std::thread::spawn(move || {
                    let found = Tail::scan(s, d);
                    log::debug!("audio: song ends {found:?}");
                    if let Some(t) = found {
                        let _ = slot.set(t);
                    }
                });
            }
            if !ending_sent
                && fades
                && !status.hushed.load(Ordering::Relaxed)
                && !status.stop_at_end.load(Ordering::Relaxed)
                && let Some(end) = music_end(length, tail_known(&tail))
                    .filter(|e| *e > crossfade * 2)
                    .or(length)
                && end > crossfade * 2
                && pos + crossfade >= end
            {
                ending_sent = true;
                let _ = events.send(AudioEvent::Ending {
                    generation: current,
                });
                wake();
            }

            let stage_before = GAPLESS_STAGE_BEFORE.mul_f32(status.speed());
            if !prepare_sent
                && queued.is_none()
                && crossfade.is_zero()
                && status.gapless.load(Ordering::Relaxed)
                && !status.stop_at_end.load(Ordering::Relaxed)
                && !status.hushed.load(Ordering::Relaxed)
                && let Some(d) = length
                && pos + stage_before >= d
                && shared
                    .as_ref()
                    .is_some_and(|s| s.error().is_none() && !s.feed)
            {
                prepare_sent = true;
                let _ = events.send(AudioEvent::PrepareNext {
                    generation: current,
                });
                wake();
            }

            let next_started = queued
                .as_ref()
                .is_some_and(|q| q.started.load(Ordering::Acquire));
            if status.skip_silence.load(Ordering::Relaxed)
                && !status.hushed.load(Ordering::Relaxed)
                && !next_started
                && !seek_busy.load(Ordering::Acquire)
                && silent_tail(&mut quiet_from, status.level(), pos, length)
            {
                if queued.is_some() {
                    if fade_out.load(Ordering::Relaxed) != QUICK_FADE_MS {
                        log::info!(
                            "audio: silent from {:?} on, going on to the next song",
                            quiet_from
                        );
                        fade_out.store(QUICK_FADE_MS, Ordering::Relaxed);
                    }
                } else {
                    log::info!(
                        "audio: silent from {:?} on, ending the song there",
                        quiet_from
                    );
                    clear(&mut player, &output);
                }
            }

            if player.empty() && !status.hushed.load(Ordering::Relaxed) {
                clear_queued(&mut queued, &mut prepare_sent, true);

                let event = match shared.as_ref().and_then(|s| s.failure()) {
                    Some(failure) => AudioEvent::Interrupted {
                        generation: current,
                        at: song_pos(&song_ms),
                        failure,
                    },
                    None => AudioEvent::Finished {
                        generation: current,
                    },
                };
                let _ = events.send(event);
                current = 0;
                shared = None;
                status.playing.store(false, Ordering::Relaxed);
                wake();
            }
        }
    }
}

#[cfg(test)]
mod tests;
