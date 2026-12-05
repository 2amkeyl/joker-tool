use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::mixer::{Mixer, MixerSource};
use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player};

use crate::destination::Destination;
use crate::stream::{self, Shared};

pub use crate::stream::TrackDecoder;

pub mod eq;
pub mod limiter;
pub mod spectrum;
pub mod stereo;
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

    Volume(f32),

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
    },

    Out {
        from: f32,
        at: u32,
        len: u32,
        hold: u32,
    },
}

impl Ramp {
    fn gain(self) -> f32 {
        match self {
            Ramp::In { at, len } => at as f32 / len as f32,
            Ramp::Out {
                from,
                at,
                len,
                hold,
            } => from * (1.0 - at.saturating_sub(hold) as f32 / (len - hold) as f32),
        }
    }
}

const HOLD: u32 = 1 << 31;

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
                Ramp::In { at, len } => {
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
        self.send(AudioCmd::Volume(v));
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
    match instant {
        true => pause_at.map(|at| at.min(now + INSTANT_PAUSE_AFTER)),
        false => pause_at,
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
            .map(|list| list.filter_map(Pcm::new).collect())
            .unwrap_or_default();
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
        .map(|d| d.name.to_lowercase())
        .unwrap_or_default();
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

        if !is_seekable && !s.opus && s.segments.is_none() && s.duration_ms >= 20 * 60 * 1000 {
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
                    for f in fading.iter_mut() {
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
                                match next {
                                    Some(j) => build_seek(j, &job, &tx, &events),
                                    None => {
                                        busy.store(false, Ordering::Release);

                                        if job.lock().unwrap().is_none()
                                            || busy.swap(true, Ordering::AcqRel)
                                        {
                                            break;
                                        }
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
            Ok(AudioCmd::Volume(_) | AudioCmd::Refresh) => {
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
                Duration::from_millis(status.crossfade_ms.load(Ordering::Relaxed) as u64)
                    .mul_f32(status.speed());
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
mod tests {
    use super::*;

    #[test]
    fn lyric_latency_uses_the_local_output_buffer_latency() {
        let status = AudioStatus {
            latency_ms: AtomicU32::new(84),
            ..AudioStatus::default()
        };
        assert_eq!(status.lyric_latency(), Duration::from_millis(84));
    }

    fn alsa_listing() -> Vec<OutputDevice> {
        let generic = "HD-Audio Generic, ALC897 Analog";
        [
            (
                "null",
                "Discard all samples (playback) or generate zero samples (capture)",
            ),
            (
                "samplerate",
                "Rate Converter Plugin Using Samplerate Library",
            ),
            ("jack", "JACK Audio Connection Kit"),
            ("pipewire", "PipeWire Sound Server"),
            ("pulse", "PulseAudio Sound Server"),
            (
                "default",
                "Default ALSA Output (currently PipeWire Media Server)",
            ),
            ("hdmi:CARD=HDMI,DEV=0", "HDA ATI HDMI, DELL S2421HGF"),
            ("hdmi:CARD=HDMI,DEV=1", "HDA ATI HDMI, BenQ GW2490E"),
            ("usbstream:CARD=HDMI", "HDA ATI HDMI"),
            ("sysdefault:CARD=Generic", generic),
            ("front:CARD=Generic,DEV=0", generic),
            ("surround51:CARD=Generic,DEV=0", generic),
            (
                "iec958:CARD=Generic,DEV=0",
                "HD-Audio Generic, ALC897 Digital",
            ),
            ("hw:CARD=1,DEV=3", "HDA ATI HDMI, DELL S2421HGF"),
            ("plughw:CARD=1,DEV=3", "HDA ATI HDMI, DELL S2421HGF"),
            ("hw:CARD=2,DEV=0", generic),
            ("plughw:CARD=2,DEV=0", generic),
            ("hw:CARD=2,DEV=1", "HD-Audio Generic, ALC897 Digital"),
            ("plughw:CARD=2,DEV=1", "HD-Audio Generic, ALC897 Digital"),
        ]
        .into_iter()
        .map(|(pcm, name)| OutputDevice {
            id: format!("alsa:{pcm}"),
            name: name.into(),
        })
        .collect()
    }

    fn ids(list: &[OutputDevice]) -> Vec<&str> {
        list.iter().map(|d| d.id.as_str()).collect()
    }

    #[test]
    fn alsa_offers_each_output_once() {
        let offered = offered(alsa_listing(), None);

        assert_eq!(
            ids(&offered),
            [
                "alsa:sysdefault:CARD=Generic",
                "alsa:iec958:CARD=Generic,DEV=0",
                "alsa:hdmi:CARD=HDMI,DEV=1",
                "alsa:hdmi:CARD=HDMI,DEV=0"
            ]
        );
        assert_eq!(offered[0].name, "HD-Audio Generic, ALC897 Analog");
    }

    #[test]
    fn a_picked_output_stays_listed_as_it_was_picked() {
        for picked in ["alsa:hw:CARD=2,DEV=0", "alsa:pipewire"] {
            let offered = offered(alsa_listing(), Some(picked));
            assert!(ids(&offered).contains(&picked), "{picked}");
            assert_eq!(
                offered.len(),
                if picked.contains("pipewire") { 5 } else { 4 },
                "{picked}"
            );
        }
    }

    #[test]
    fn a_sound_server_is_offered_where_alsas_default_isnt_it() {
        let on_card = |list: Vec<OutputDevice>| {
            list.into_iter()
                .filter(|d| d.id != "alsa:default")
                .collect::<Vec<_>>()
        };
        let offered_ids = |list| {
            ids(&offered(list, None))
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
        };
        let listed = offered_ids(on_card(alsa_listing()));
        assert!(
            listed.contains(&"alsa:pipewire".to_owned())
                && !listed.contains(&"alsa:pulse".to_owned()),
            "{listed:?}"
        );
        assert_eq!(listed.len(), 5);

        let no_pipewire = |list: Vec<OutputDevice>| {
            list.into_iter()
                .filter(|d| d.id != "alsa:pipewire")
                .collect::<Vec<_>>()
        };
        assert!(
            offered_ids(on_card(no_pipewire(alsa_listing()))).contains(&"alsa:pulse".to_owned())
        );

        let pulse_default = no_pipewire(alsa_listing())
            .into_iter()
            .map(|d| {
                if d.id == "alsa:default" {
                    OutputDevice {
                        name: "Default ALSA Output (currently PulseAudio Sound Server)".into(),
                        ..d
                    }
                } else {
                    d
                }
            })
            .collect();
        assert!(!offered_ids(pulse_default).contains(&"alsa:pulse".to_owned()));
    }

    fn resolve_with(
        state: &mut StandIn<&'static str>,
        now: Instant,
        up: &[&str],
    ) -> (Option<&'static str>, Vec<&'static str>) {
        let tried = std::cell::RefCell::new(Vec::new());
        let plays = |d: &&'static str| {
            tried.borrow_mut().push(*d);
            up.contains(d)
        };
        let picked = resolve(state, now, "alsa:default", plays, || {
            vec!["alsa:pipewire", "alsa:sysdefault:CARD=Generic"]
        });
        (picked, tried.into_inner())
    }

    fn stand_in() -> StandIn<&'static str> {
        StandIn {
            resolved: None,
            failed: Vec::new(),
        }
    }

    #[test]
    fn a_default_that_cant_play_is_tried_again_while_nothing_plays() {
        let (mut state, now) = (stand_in(), Instant::now());

        assert_eq!(resolve_with(&mut state, now, &[]).0, None);
        assert!(state.resolved.is_none());
        assert_eq!(
            resolve_with(&mut state, now, &["alsa:pipewire"]),
            (Some("alsa:pipewire"), vec!["alsa:default", "alsa:pipewire"])
        );
    }

    #[test]
    fn a_stand_in_gives_way_to_the_default_once_it_plays_again() {
        let (mut state, now) = (stand_in(), Instant::now());
        assert_eq!(
            resolve_with(&mut state, now, &["alsa:pipewire"]).0,
            Some("alsa:pipewire")
        );

        assert_eq!(
            resolve_with(
                &mut state,
                now + STAND_IN_FOR / 2,
                &["alsa:default", "alsa:pipewire"]
            ),
            (Some("alsa:pipewire"), vec![])
        );

        let later = now + STAND_IN_FOR;
        assert_eq!(
            resolve_with(&mut state, later, &["alsa:pipewire"]),
            (Some("alsa:pipewire"), vec!["alsa:default"])
        );
        assert_eq!(
            resolve_with(&mut state, later + STAND_IN_FOR / 2, &["alsa:default"]),
            (Some("alsa:pipewire"), vec![])
        );
        assert_eq!(
            resolve_with(&mut state, later + STAND_IN_FOR, &["alsa:default"]),
            (Some("alsa:default"), vec!["alsa:default"])
        );
    }

    #[test]
    fn a_card_gives_way_to_the_sound_server_come_up() {
        let (mut state, now) = (stand_in(), Instant::now());
        let card = "alsa:sysdefault:CARD=Generic";
        assert_eq!(resolve_with(&mut state, now, &[card]).0, Some(card));

        assert_eq!(
            resolve_with(&mut state, now + STAND_IN_FOR, &[card]),
            (Some(card), vec!["alsa:default", "alsa:pipewire"])
        );
        assert_eq!(
            resolve_with(&mut state, now + STAND_IN_FOR * 2, &["alsa:pipewire"]),
            (Some("alsa:pipewire"), vec!["alsa:default", "alsa:pipewire"])
        );
    }

    #[test]
    fn a_card_isnt_swapped_for_another_as_good() {
        let mut state = stand_in();
        let (now, first, kept) = (
            Instant::now(),
            "alsa:sysdefault:CARD=USB",
            "alsa:sysdefault:CARD=Generic",
        );
        state.resolved = Some(Resolved {
            stand_in: Some(kept),
            since: now,
        });
        let tried = std::cell::RefCell::new(Vec::new());
        let plays = |d: &&'static str| {
            tried.borrow_mut().push(*d);
            true
        };
        let later = now + STAND_IN_FOR;
        assert_eq!(
            resolve(
                &mut state,
                later,
                "alsa:default",
                |d| *d != "alsa:default" && plays(d),
                || vec![first, kept]
            ),
            Some(kept)
        );
        assert!(tried.borrow().is_empty());
    }

    #[test]
    fn a_default_that_plays_is_kept_till_forgotten() {
        let (mut state, now) = (stand_in(), Instant::now());
        assert_eq!(
            resolve_with(&mut state, now, &["alsa:default"]).0,
            Some("alsa:default")
        );

        assert_eq!(
            resolve_with(&mut state, now + STAND_IN_FOR * 10, &[]),
            (Some("alsa:default"), vec![])
        );

        forget(&mut state, None, now);
        assert_eq!(
            resolve_with(&mut state, now, &["alsa:sysdefault:CARD=Generic"]).0,
            Some("alsa:sysdefault:CARD=Generic")
        );
    }

    #[test]
    fn an_output_that_passed_the_try_but_couldnt_play_is_passed_over_for_a_while() {
        let (mut state, now) = (stand_in(), Instant::now());
        let up = ["alsa:default", "alsa:pipewire"];
        assert_eq!(resolve_with(&mut state, now, &up).0, Some("alsa:default"));

        forget(&mut state, Some("alsa:default"), now);
        assert_eq!(
            resolve_with(&mut state, now, &up),
            (Some("alsa:pipewire"), vec!["alsa:pipewire"])
        );
        assert_eq!(
            resolve_with(&mut state, now + FAILED_FOR, &up),
            (Some("alsa:default"), vec!["alsa:default"])
        );
    }

    #[test]
    fn a_default_that_cant_play_gives_way_to_the_sound_server_then_a_card() {
        let ids = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let listed = ids(&[
            "alsa:default",
            "alsa:hdmi:CARD=NVidia,DEV=1",
            "alsa:pulse",
            "alsa:pipewire",
            "alsa:hw:CARD=Generic,DEV=0",
            "alsa:sysdefault:CARD=Generic",
            "alsa:null",
        ]);
        assert_eq!(
            fallbacks(listed),
            [
                "alsa:pipewire",
                "alsa:pulse",
                "alsa:sysdefault:CARD=Generic",
                "alsa:hdmi:CARD=NVidia,DEV=1"
            ]
        );
        assert_eq!(
            fallbacks(ids(&["wasapi:{b}", "wasapi:{a}"])),
            ["wasapi:{b}", "wasapi:{a}"]
        );
    }

    #[test]
    fn other_systems_outputs_are_offered_as_they_are() {
        let wasapi = |id: &str, name: &str| OutputDevice {
            id: id.into(),
            name: name.into(),
        };

        let all = vec![
            wasapi("wasapi:{b}", "Speakers (Realtek(R) Audio)"),
            wasapi("wasapi:{a}", "Headphones (WH-1000XM4)"),
            wasapi("wasapi:{c}", "Speakers (Realtek(R) Audio)"),
        ];
        assert_eq!(
            ids(&offered(all, None)),
            ["wasapi:{a}", "wasapi:{b}", "wasapi:{c}"]
        );
    }

    #[test]
    fn a_song_counts_as_started_only_once_the_engine_starts_it() {
        let status = AudioStatus::default();
        status.started_gen.store(1, Ordering::Release);
        status.playing.store(true, Ordering::Relaxed);

        assert!(!status.started(2));
        status.started_gen.store(2, Ordering::Release);
        assert!(status.started(2));
        status.playing.store(false, Ordering::Relaxed);
        assert!(!status.started(2));
    }

    #[test]
    fn the_sleep_timer_pauses_when_it_runs_out_and_not_once_called_off() {
        let (events, _rx) = unbounded();
        let audio = spawn(1.0, false, Destination::default(), events, || {});

        audio.send(AudioCmd::SleepAt(None));
        let up = Instant::now();
        while !audio.tx.is_empty() {
            assert!(
                up.elapsed() < Duration::from_secs(30),
                "the engine never started"
            );
            std::thread::sleep(Duration::from_millis(5));
        }

        audio.send(AudioCmd::SleepAt(Some(
            Instant::now() + Duration::from_millis(500),
        )));
        audio.send(AudioCmd::SleepAt(None));
        std::thread::sleep(Duration::from_millis(800));
        assert!(!audio.status.hushed.load(Ordering::Relaxed));

        audio.send(AudioCmd::SleepAt(Some(
            Instant::now() + Duration::from_millis(30),
        )));
        std::thread::sleep(Duration::from_millis(300));
        assert!(audio.status.hushed.load(Ordering::Relaxed));
    }

    #[test]
    fn the_sleep_timer_fades_out_over_its_last_minute() {
        let now = Instant::now();
        let t = SleepTimer::new(now + Duration::from_secs(15 * 60), now);

        assert_eq!(t.gain(now), 1.0);
        assert_eq!(t.gain(t.at - SLEEP_FADE), 1.0);

        let half = t.gain(t.at - SLEEP_FADE / 2);
        assert!((half - 0.125).abs() < 1e-3, "{half}");
        assert!(t.gain(t.at - SLEEP_FADE / 4) < half);
        assert_eq!(t.gain(t.at), 0.0);
        assert_eq!(t.gain(t.at + Duration::from_secs(1)), 0.0);

        let short = SleepTimer::new(now + Duration::from_secs(10), now);
        assert_eq!(short.gain(now), 1.0);
        let half = short.gain(now + Duration::from_secs(5));
        assert!((half - 0.125).abs() < 1e-3, "{half}");
    }

    #[test]
    fn after_the_sleep_timer_the_volume_comes_back_once_paused() {
        let now = Instant::now();

        assert_eq!(sleep_gain(None, true, false, now), 0.0);

        assert_eq!(sleep_gain(None, true, true, now), 1.0);
        assert_eq!(sleep_gain(None, false, false, now), 1.0);

        let t = SleepTimer::new(now + SLEEP_FADE, now);
        assert!(sleep_gain(Some(t), false, true, now + SLEEP_FADE / 2) < 0.2);
    }

    #[test]
    fn only_silence_lasting_to_the_end_of_the_second_half_skips() {
        let s = Duration::from_secs;
        let len = Some(s(200));
        let mut from = None;

        assert!(!silent_tail(&mut from, 0.0, s(10), len));
        assert!(!silent_tail(&mut from, 0.0, s(50), len));

        assert!(!silent_tail(&mut from, 0.0, s(120), len));
        assert!(!silent_tail(&mut from, 0.2, s(122), len));
        assert!(!silent_tail(&mut from, 0.0, s(124), len));
        assert!(!silent_tail(&mut from, 0.0, s(126), len));
        assert!(silent_tail(&mut from, 0.0, s(127), len));

        let mut from = None;
        assert!(!silent_tail(&mut from, 0.0, s(190), None));
        assert!(!silent_tail(&mut from, 0.0, s(195), None));
    }

    #[test]
    fn only_a_length_the_stream_gave_counts_as_its_own() {
        let status = AudioStatus::default();

        status.duration_ms.store(300_000, Ordering::Relaxed);
        status.started_gen.store(2, Ordering::Release);
        status.playing.store(true, Ordering::Relaxed);
        assert_eq!(status.stream_duration(2), None);
        status.stream_ms.store(181_000, Ordering::Relaxed);
        assert_eq!(status.stream_duration(2), Some(Duration::from_secs(181)));

        assert_eq!(status.stream_duration(3), None);
        status.stream_ms.store(0, Ordering::Relaxed);
        status.started_gen.store(3, Ordering::Release);
        assert_eq!(status.stream_duration(3), None);
    }

    #[test]
    fn crossfade_ramps_mirror_each_other_and_end_the_fading_song() {
        use std::num::NonZero;

        let ones = || {
            rodio::buffer::SamplesBuffer::new(
                NonZero::new(1).unwrap(),
                NonZero::new(1000).unwrap(),
                vec![1.0; 1000],
            )
        };
        let status = Arc::new(AudioStatus::default());
        let out = Arc::new(AtomicU32::new(0));
        let mut incoming = Meter::new(ones(), status.clone(), 100, Arc::new(AtomicU32::new(0)));
        let mut outgoing = Meter::new(ones(), status, 0, out.clone());
        assert_eq!(outgoing.next(), Some(1.0));
        out.store(100, Ordering::Relaxed);
        let (a, b): (Vec<f32>, Vec<f32>) = (0..100)
            .map(|_| (incoming.next().unwrap(), outgoing.next().unwrap()))
            .unzip();
        assert_eq!(a[0], 0.0);
        assert_eq!(b[0], 1.0);

        for (x, y) in a.iter().zip(&b) {
            assert!((x + y - 1.0).abs() < 1e-4);
        }
        assert!((b[50] - 0.5).abs() < 1e-4);
        assert_eq!(incoming.next(), Some(1.0));
        assert_eq!(outgoing.next(), None);
    }

    #[test]
    fn pausing_fades_out_and_playing_again_fades_back_from_there() {
        use std::num::NonZero;

        let ones = || {
            rodio::buffer::SamplesBuffer::new(
                NonZero::new(1).unwrap(),
                NonZero::new(1000).unwrap(),
                vec![1.0; 1000],
            )
        };
        let fade = PAUSE_FADE_MS as usize;
        let status = Arc::new(AudioStatus::default());
        let mut m = Meter::new(ones(), status.clone(), 0, Arc::new(AtomicU32::new(0)));
        assert_eq!(m.next(), Some(1.0));
        status.hushed.store(true, Ordering::Relaxed);
        let down: Vec<f32> = m.by_ref().take(fade / 2).collect();
        assert!(down.windows(2).all(|w| w[1] < w[0]));
        assert!((down[fade / 2 - 1] - 0.5).abs() < 0.01);

        assert!(
            (Meter::new(ones(), status.clone(), 0, Arc::new(AtomicU32::new(0))).pause - 0.5).abs()
                < 0.01
        );

        status.hushed.store(false, Ordering::Relaxed);
        let up: Vec<f32> = m.by_ref().take(fade / 2).collect();
        assert!((up[0] - 0.5).abs() < 0.01);
        assert!((up[fade / 2 - 1] - 1.0).abs() < 1e-4);
        status.hushed.store(true, Ordering::Relaxed);

        assert!(m.by_ref().skip(fade).take(10).all(|s| s == 0.0));

        let mut seeked = Meter::new(ones(), status.clone(), 0, Arc::new(AtomicU32::new(0)));
        assert_eq!(seeked.next(), Some(0.0));
        status.hushed.store(false, Ordering::Relaxed);
        assert!(seeked.next().unwrap() < 0.01);
        assert_eq!(seeked.nth(fade), Some(1.0));

        let mut cut = Meter::new(ones(), status.clone(), 0, Arc::new(AtomicU32::new(0)));
        assert_eq!(cut.next(), Some(1.0));
        status.silence();
        assert!(cut.next().unwrap() < 0.01);
    }

    #[test]
    fn with_the_fade_off_pausing_and_playing_again_take_a_few_ms() {
        use std::num::NonZero;

        let ones = || {
            rodio::buffer::SamplesBuffer::new(
                NonZero::new(1).unwrap(),
                NonZero::new(1000).unwrap(),
                vec![1.0; 1000],
            )
        };
        let quick = INSTANT_FADE_MS as usize;
        let status = Arc::new(AudioStatus::default());
        status.instant_pause.store(true, Ordering::Relaxed);
        let mut m = Meter::new(ones(), status.clone(), 0, Arc::new(AtomicU32::new(0)));
        assert_eq!(m.next(), Some(1.0));

        status.hushed.store(true, Ordering::Relaxed);
        let down: Vec<f32> = m.by_ref().take(quick).collect();
        assert!(down[0] < 1.0 && down[0] > 0.5);
        assert!(down.windows(2).all(|w| w[1] < w[0]));
        assert!(down[quick - 1] < 1e-4);

        status.silence();
        assert_eq!(m.next(), Some(0.0));

        let mut seeked = Meter::new(ones(), status.clone(), 0, Arc::new(AtomicU32::new(0)));
        status.hushed.store(false, Ordering::Relaxed);
        let up: Vec<f32> = m.by_ref().take(quick).collect();
        assert!(up[0] > 0.0 && up[0] < 0.5);
        assert!(up.windows(2).all(|w| w[1] > w[0]));
        assert!((up[quick - 1] - 1.0).abs() < 1e-4);
        assert!(seeked.next().unwrap() < 0.5);
        assert!((seeked.nth(quick - 2).unwrap() - 1.0).abs() < 1e-4);
    }

    #[test]
    fn turning_the_fade_off_mid_pause_finishes_it_the_quick_way() {
        use std::num::NonZero;
        let ones = || {
            rodio::buffer::SamplesBuffer::new(
                NonZero::new(1).unwrap(),
                NonZero::new(1000).unwrap(),
                vec![1.0; 1000],
            )
        };
        let status = Arc::new(AudioStatus::default());
        let mut m = Meter::new(ones(), status.clone(), 0, Arc::new(AtomicU32::new(0)));
        status.hushed.store(true, Ordering::Relaxed);
        let half = m.by_ref().take(PAUSE_FADE_MS as usize / 2).last().unwrap();
        assert!((half - 0.5).abs() < 0.01);

        status.instant_pause.store(true, Ordering::Relaxed);
        let rest: Vec<f32> = m.by_ref().take(INSTANT_FADE_MS as usize).collect();
        assert!(rest[0] < half && rest[0] > 0.0);
        assert!(rest.last().unwrap() < &1e-4);

        let now = Instant::now();
        let long = Some(now + PAUSE_AFTER);
        assert_eq!(pause_due(long, false, now), long);
        assert_eq!(pause_due(long, true, now), Some(now + INSTANT_PAUSE_AFTER));

        let soon = Some(now + Duration::from_millis(1));
        assert_eq!(pause_due(soon, true, now), soon);
        assert_eq!(pause_due(None, true, now), None);
    }

    #[test]
    fn a_pause_in_a_crossfade_fades_both_songs_and_keeps_the_crossfade() {
        use std::num::NonZero;
        let ones = || {
            rodio::buffer::SamplesBuffer::new(
                NonZero::new(1).unwrap(),
                NonZero::new(1000).unwrap(),
                vec![1.0; 2000],
            )
        };
        let fade = PAUSE_FADE_MS as usize;
        let status = Arc::new(AudioStatus::default());
        let out = Arc::new(AtomicU32::new(0));
        let mut incoming = Meter::new(ones(), status.clone(), 1000, Arc::new(AtomicU32::new(0)));
        let mut outgoing = Meter::new(ones(), status.clone(), 0, out.clone());
        out.store(1000, Ordering::Relaxed);
        let mut both = |n: usize| {
            (0..n)
                .map(|_| (incoming.next().unwrap(), outgoing.next().unwrap()))
                .last()
        };
        both(100);
        status.hushed.store(true, Ordering::Relaxed);
        assert_eq!(both(fade + 1), Some((0.0, 0.0)));
        status.hushed.store(false, Ordering::Relaxed);
        both(fade);

        let (a, b) = both(1).unwrap();
        assert!((a + b - 1.0).abs() < 1e-4);
        assert!((a - 0.501).abs() < 1e-3);
    }

    #[test]
    fn a_held_fade_out_keeps_full_volume_until_its_last_moment() {
        use std::num::NonZero;
        let ones = rodio::buffer::SamplesBuffer::new(
            NonZero::new(1).unwrap(),
            NonZero::new(1000).unwrap(),
            vec![1.0; 1000],
        );
        let out = Arc::new(AtomicU32::new(100 | HOLD));
        let gains: Vec<f32> = Meter::new(ones, Arc::new(AudioStatus::default()), 0, out).collect();
        assert_eq!(gains.len(), 100);
        assert!(gains[..60].iter().all(|g| *g == 1.0));
        assert!((gains[80] - 0.5).abs() < 1e-4);
    }

    #[test]
    fn a_song_in_its_outro_isnt_faded_again() {
        use std::num::NonZero;
        let (mixer, _source) =
            rodio::mixer::mixer(NonZero::new(2).unwrap(), NonZero::new(48_000).unwrap());
        let fading = |left: u64, outro| Fading {
            player: Player::connect_new(&mixer),
            shared: None,
            norm: Arc::new(AtomicU32::new(1f32.to_bits())),
            out: Arc::new(AtomicU32::new(0)),
            waiting: Some((Instant::now(), Some(Duration::from_secs(left)))),
            outro,
        };

        let about = |ms: u32| ms - 100..=ms;
        let mut f = fading(3, true);
        assert!(about(3000).contains(&f.start(5000)));
        let out = f.out.load(Ordering::Relaxed);
        assert!(out & HOLD != 0 && about(3000).contains(&(out & !HOLD)));

        let mut f = fading(10, true);
        assert_eq!(f.start(5000), 5000);
        assert_eq!(f.out.load(Ordering::Relaxed), 5000);
        let mut f = fading(3, false);
        f.start(5000);
        assert!(about(3000).contains(&f.out.load(Ordering::Relaxed)));
    }

    fn flat(db: f32, secs: f32) -> Vec<f32> {
        vec![db; (secs / TAIL_WINDOW.as_secs_f32()).round() as usize]
    }

    fn close(a: Duration, secs: f32) -> bool {
        (a.as_secs_f32() - secs).abs() <= 2.0 * TAIL_WINDOW.as_secs_f32()
    }

    #[test]
    fn the_silence_after_a_songs_music_is_found() {
        let levels = [
            flat(-12.0, 20.0),
            flat(f32::NEG_INFINITY, 4.0),
            flat(-75.0, 1.0),
        ]
        .concat();
        assert_eq!(
            Tail::measure(&levels, TAIL_WINDOW),
            Tail {
                silence: Duration::from_secs(5),
                fade: Duration::ZERO
            }
        );

        assert_eq!(
            Tail::measure(&flat(-12.0, 30.0), TAIL_WINDOW),
            Tail::default()
        );

        let levels = [flat(-30.0, 20.0), flat(-55.0, 5.0), flat(-80.0, 5.0)].concat();
        let t = Tail::measure(&levels, TAIL_WINDOW);
        assert!(close(t.silence, 5.0) && close(t.fade, 5.0), "{t:?}");

        assert_eq!(
            Tail::measure(&flat(f32::NEG_INFINITY, 30.0), TAIL_WINDOW).silence,
            TAIL
        );
        assert_eq!(Tail::measure(&[], TAIL_WINDOW), Tail::default());
    }

    #[test]
    fn a_songs_own_fade_out_is_found() {
        let fade: Vec<f32> = (0..200).map(|i| -10.0 - 60.0 * i as f32 / 200.0).collect();
        let mut levels = [flat(-10.0, 15.0), fade, flat(f32::NEG_INFINITY, 2.0)].concat();
        levels[50] = 0.0;
        let t = Tail::measure(&levels, TAIL_WINDOW);

        assert!(close(t.silence, 10.0 / 6.0 + 2.0), "{t:?}");
        assert!(close(t.fade, 10.0 * 44.0 / 60.0), "{t:?}");
    }

    #[test]
    fn a_fade_out_is_an_outro_and_a_hard_ending_isnt() {
        let db = |a: f32| 20.0 * a.log10();

        let linear: Vec<f32> = (0..200).map(|i| db(1.0 - i as f32 / 200.0)).collect();
        let t = Tail::measure(
            &[flat(0.0, 15.0), linear, flat(f32::NEG_INFINITY, 2.0)].concat(),
            TAIL_WINDOW,
        );
        assert!(
            t.outro(Duration::from_secs(5)) && t.outro(Duration::from_secs(8)),
            "{t:?}"
        );

        let reverb: Vec<f32> = (0..20).map(|i| -2.0 * i as f32).collect();
        let t = Tail::measure(
            &[flat(0.0, 25.0), reverb, flat(f32::NEG_INFINITY, 4.0)].concat(),
            TAIL_WINDOW,
        );
        assert!(!t.outro(Duration::from_secs(2)), "{t:?}");
    }

    #[test]
    fn levels_come_from_the_samples() {
        let music = (0..1000).flat_map(|i| {
            let s = 0.5 * (i as f32 * 0.3).sin();
            [s, -s]
        });
        let samples: Vec<f32> = music.chain(std::iter::repeat_n(0.0, 1000)).collect();
        let levels = levels(&mut samples.into_iter(), 2, 1000);
        assert_eq!(levels.len(), 30);
        assert!((levels[0] + 9.0).abs() < 0.5, "{}", levels[0]);
        assert_eq!(
            Tail::measure(&levels, TAIL_WINDOW).silence,
            Duration::from_millis(500)
        );
    }

    #[test]
    fn leading_silence_is_skipped_in_whole_frames() {
        let song = |quiet: usize| {
            std::iter::repeat_n(1e-4, quiet * 2).chain([0.5, 0.25].into_iter().cycle().take(2000))
        };
        let mut s = song(1500);
        assert_eq!(
            skip_lead(&mut s, 2, 1000, MAX_LEAD),
            Duration::from_millis(1510)
        );
        assert_eq!(s.next(), Some(0.5));

        let mut s = song(10_000);
        assert_eq!(skip_lead(&mut s, 2, 1000, MAX_LEAD), MAX_LEAD);

        let mut s = song(0);
        assert_eq!(
            skip_lead(&mut s, 2, 1000, MAX_LEAD),
            Duration::from_millis(10)
        );
        assert_eq!(s.next(), Some(0.5));
    }

    #[test]
    fn emptying_the_player_doesnt_wait_on_a_device_let_go() {
        use std::num::NonZero;
        let (mixer, source) =
            rodio::mixer::mixer(NonZero::new(2).unwrap(), NonZero::new(48_000).unwrap());

        let output = Output {
            mixer,
            slot: Arc::new(std::sync::Mutex::new(Some(source))),
            sink: None,
            device: None,
            destination: Destination::default(),
            lost: Default::default(),
            checked: Instant::now(),
        };
        let mut player = Player::connect_new(&output.mixer);
        player.set_volume(0.5);
        player.append(rodio::buffer::SamplesBuffer::new(
            NonZero::new(2).unwrap(),
            NonZero::new(48_000).unwrap(),
            vec![0.0; 96_000],
        ));
        player.pause();
        let (done, finished) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || {
            clear(&mut player, &output);
            let _ = done.send((player.empty(), player.is_paused(), player.volume()));
        });
        assert_eq!(
            finished.recv_timeout(Duration::from_secs(2)).ok(),
            Some((true, true, 0.5))
        );
    }

    #[test]
    fn emptying_the_player_doesnt_wait_on_a_stalled_device() {
        use std::num::NonZero;
        let (mixer, source) =
            rodio::mixer::mixer(NonZero::new(2).unwrap(), NonZero::new(48_000).unwrap());

        let output = Output {
            mixer,
            slot: Arc::new(std::sync::Mutex::new(None)),
            sink: None,
            device: None,
            destination: Destination::default(),
            lost: Default::default(),
            checked: Instant::now(),
        };
        let mut player = Player::connect_new(&output.mixer);
        player.set_volume(0.25);
        player.append(rodio::buffer::SamplesBuffer::new(
            NonZero::new(2).unwrap(),
            NonZero::new(48_000).unwrap(),
            vec![0.5; 96_000],
        ));
        player.play();
        let (done, finished) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || {
            clear(&mut player, &output);
            let _ = done.send((player.empty(), player.is_paused(), player.volume()));
        });
        assert_eq!(
            finished.recv_timeout(Duration::from_secs(2)).ok(),
            Some((true, true, 0.25))
        );

        let mut source = source;
        let tail: Vec<f32> = source.by_ref().take(9_600).skip(4_800).collect();
        assert!(tail.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn neutral_stereo_leaves_the_chain_as_it_was() {
        use std::num::NonZero;
        let status = AudioStatus::default();
        status.eq.set(true, &eq::PRESETS[1].1, true);
        status.limit.store(true, Ordering::Relaxed);
        let samples: Vec<f32> = (0..9_600)
            .map(|k| (k as f32 * 0.03).sin() * if k % 2 == 0 { 1.2 } else { 0.4 })
            .collect();
        let (mixer, source) =
            rodio::mixer::mixer(NonZero::new(2).unwrap(), NonZero::new(48_000).unwrap());
        mixer.add(rodio::buffer::SamplesBuffer::new(
            NonZero::new(2).unwrap(),
            NonZero::new(48_000).unwrap(),
            samples.clone(),
        ));
        let slot = Arc::new(std::sync::Mutex::new(None));
        let (eq, stereo, limiter) = (
            eq::Eq::new(status.eq.clone(), 48_000, 2),
            Some(stereo::Stereo::new(status.stereo.clone(), 48_000)),
            limiter::Limiter::new(status.limit.clone(), 48_000, 2),
        );
        let bridge = Bridge {
            inner: Some(source),
            slot: slot.clone(),
            frame: vec![0.0; 2],
            at: 0,
            eq,
            stereo,
            limiter,
        };
        let (mut eq, mut limiter) = (
            eq::Eq::new(status.eq.clone(), 48_000, 2),
            limiter::Limiter::new(status.limit.clone(), 48_000, 2),
        );
        let want = samples
            .iter()
            .enumerate()
            .map(|(n, s)| limiter.process(eq.process(*s, n % 2), n % 2));
        assert!(
            bridge
                .take(samples.len())
                .map(f32::to_bits)
                .eq(want.map(f32::to_bits))
        );

        assert!(slot.lock().unwrap().is_some());
    }

    #[test]
    fn normalization_brings_loud_and_quiet_songs_to_the_level() {
        let (tx, _rx) = crossbeam_channel::unbounded();
        let audio = AudioHandle {
            tx,
            status: Arc::new(AudioStatus::default()),
        };
        let status = &audio.status;
        let loud = Shared::new(1, 0, Some(7.29), false, false);
        let quiet = Shared::new(1, 0, Some(-4.0), false, false);
        let very_quiet = Shared::new(1, 0, Some(-15.0), false, false);
        let unknown = Shared::new(1, 0, None, false, false);
        audio.set_normalize(Normalize::Normal);
        assert!(status.limit.load(Ordering::Relaxed));
        assert!((norm_gain(status, Some(&loud)) - 0.432).abs() < 0.001);
        assert!((norm_gain(status, Some(&quiet)) - 1.585).abs() < 0.001);

        assert_eq!(norm_db(status, Some(&very_quiet)), Some(MAX_BOOST_DB));
        assert_eq!(norm_gain(status, Some(&unknown)), 1.0);
        assert_eq!(norm_gain(status, None), 1.0);

        audio.set_normalize(Normalize::Quiet);
        assert_eq!(norm_db(status, Some(&quiet)), Some(-1.0));
        assert!((norm_db(status, Some(&loud)).unwrap() + 12.29).abs() < 1e-4);
        audio.set_normalize(Normalize::Off);
        assert!(!status.limit.load(Ordering::Relaxed));
        assert_eq!(norm_gain(status, Some(&loud)), 1.0);
        assert_eq!(norm_gain(status, Some(&quiet)), 1.0);
        show_norm(status, Some(&loud));
        assert_eq!(audio.normalization(), None);
    }

    #[test]
    fn the_old_switch_keeps_its_meaning() {
        assert_eq!(Normalize::from_key("1"), Normalize::Normal);
        assert_eq!(Normalize::from_key("0"), Normalize::Off);
        assert_eq!(Normalize::from_key("quiet"), Normalize::Quiet);
        assert_eq!(Normalize::from_key(""), Normalize::Normal);
        for l in Normalize::ALL {
            assert_eq!(Normalize::from_u8(l as u8), l);
        }
    }

    #[test]
    fn own_volume_is_the_app_volume_for_local_output() {
        let (tx, _rx) = crossbeam_channel::unbounded();
        let audio = AudioHandle {
            tx,
            status: Arc::new(AudioStatus::default()),
        };
        audio.set_volume(0.125);
        assert_eq!(audio.own_volume(), 0.125);
        audio.set_volume(0.9);
        assert_eq!(audio.own_volume(), 0.9);
    }

    #[test]
    fn log_volume_keeps_loudness_when_switched() {
        let (tx, _rx) = crossbeam_channel::unbounded();
        let audio = AudioHandle {
            tx,
            status: Arc::new(AudioStatus::default()),
        };
        audio.set_volume(0.125);
        audio.set_log_volume(true);
        assert!((audio.volume() - 0.5).abs() < 1e-6);
        assert!((slider_gain(&audio.status, audio.volume()) - 0.125).abs() < 1e-6);
        audio.set_log_volume(true);
        assert!((audio.volume() - 0.5).abs() < 1e-6);
        audio.set_log_volume(false);
        assert!((audio.volume() - 0.125).abs() < 1e-6);
    }

    #[test]
    fn gapless_chains_without_a_silent_sample_and_glides_normalization_smoothly() {
        use std::num::NonZero;
        let (mixer, mut source) =
            rodio::mixer::mixer(NonZero::new(1).unwrap(), NonZero::new(48_000).unwrap());
        let player = Player::connect_new(&mixer);
        player.set_volume(1.0);
        let status = Arc::new(AudioStatus::default());
        let (tx, rx) = unbounded();
        let started = Arc::new(AtomicBool::new(false));
        let first = rodio::buffer::SamplesBuffer::new(
            NonZero::new(1).unwrap(),
            NonZero::new(48_000).unwrap(),
            vec![1.0; 128],
        );
        let second = rodio::buffer::SamplesBuffer::new(
            NonZero::new(1).unwrap(),
            NonZero::new(48_000).unwrap(),
            vec![1.0; 2400],
        );
        player.append(
            Meter::new(first, status.clone(), 0, Arc::new(AtomicU32::new(0)))
                .with_norm(Arc::new(AtomicU32::new(0.5f32.to_bits()))),
        );
        player.append(
            Meter::new(second, status.clone(), 0, Arc::new(AtomicU32::new(0)))
                .with_norm(Arc::new(AtomicU32::new(0.25f32.to_bits())))
                .with_gate(GaplessGate {
                    generation: 2,
                    cancelled: Arc::new(AtomicBool::new(false)),
                    prev_failed: Arc::new(AtomicBool::new(false)),
                    started: started.clone(),
                    tx,
                }),
        );
        player.play();

        let out: Vec<f32> = source.by_ref().take(128 + 2400).collect();

        assert!(out[..128].iter().all(|&s| (s - 0.5).abs() < 1e-5));
        assert!(
            (out[128] - out[127]).abs() < 0.005,
            "step click at boundary: {} -> {}",
            out[127],
            out[128]
        );
        assert!(out[128..].iter().all(|s| (0.249..=0.501).contains(s)));
        assert!((out.last().copied().unwrap() - 0.25).abs() < 1e-4);
        assert!(started.load(Ordering::Acquire));
        assert!(matches!(rx.try_recv(), Ok(AudioCmd::GaplessStarted(2))));
    }

    #[test]
    fn cancelled_or_failed_gapless_track_plays_nothing() {
        use std::num::NonZero;
        for (cancel, fail) in [(true, false), (false, true)] {
            let (mixer, mut source) =
                rodio::mixer::mixer(NonZero::new(1).unwrap(), NonZero::new(48_000).unwrap());
            let player = Player::connect_new(&mixer);
            player.set_volume(1.0);
            let status = Arc::new(AudioStatus::default());
            let (tx, rx) = unbounded();
            let started = Arc::new(AtomicBool::new(false));
            let first = rodio::buffer::SamplesBuffer::new(
                NonZero::new(1).unwrap(),
                NonZero::new(48_000).unwrap(),
                vec![0.8; 64],
            );
            let second = rodio::buffer::SamplesBuffer::new(
                NonZero::new(1).unwrap(),
                NonZero::new(48_000).unwrap(),
                vec![0.4; 64],
            );
            player.append(Meter::new(
                first,
                status.clone(),
                0,
                Arc::new(AtomicU32::new(0)),
            ));
            player.append(
                Meter::new(second, status.clone(), 0, Arc::new(AtomicU32::new(0))).with_gate(
                    GaplessGate {
                        generation: 2,
                        cancelled: Arc::new(AtomicBool::new(cancel)),
                        prev_failed: Arc::new(AtomicBool::new(fail)),
                        started: started.clone(),
                        tx,
                    },
                ),
            );
            player.play();
            let out: Vec<f32> = source.by_ref().take(128).collect();
            assert!(out[..64].iter().all(|&s| (s - 0.8).abs() < 1e-5));
            assert!(out[64..].iter().all(|&s| s == 0.0));
            assert!(!started.load(Ordering::Acquire));
            assert!(rx.try_recv().is_err());
            assert!(player.empty());
        }
    }

    fn sine() -> rodio::buffer::SamplesBuffer {
        use std::num::NonZero;
        let wave = (0..96_000)
            .flat_map(|i| [(i as f32 * 173.3 * std::f32::consts::TAU / 48_000.0).sin() * 0.5; 2])
            .collect::<Vec<f32>>();
        rodio::buffer::SamplesBuffer::new(
            NonZero::new(2).unwrap(),
            NonZero::new(48_000).unwrap(),
            wave,
        )
    }

    fn largest_step(out: &[f32]) -> f32 {
        out.windows(3)
            .map(|w| (w[2] - w[0]).abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn a_seek_in_place_crossfades_instead_of_jumping() {
        let mut m = Meter::new(
            sine(),
            Arc::new(AudioStatus::default()),
            0,
            Arc::new(AtomicU32::new(0)),
        );
        let mut out: Vec<f32> = m.by_ref().take(48_000).collect();
        rodio::Source::try_seek(&mut m, Duration::from_millis(213)).unwrap();
        out.extend(m.by_ref().take(4_800));
        assert!(largest_step(&out) < 0.03, "{}", largest_step(&out));

        assert_eq!(out.len(), 52_800);
    }

    #[test]
    fn a_seek_between_left_and_right_keeps_them_apart() {
        use std::num::NonZero;
        let wave = (0..88_200).flat_map(|_| [0.5, -0.5]).collect::<Vec<f32>>();
        let buf = rodio::buffer::SamplesBuffer::new(
            NonZero::new(2).unwrap(),
            NonZero::new(44_100).unwrap(),
            wave,
        );

        let t = tempo::Tempo::new(
            buf,
            Arc::new(tempo::Speed::default()),
            Duration::ZERO,
            Arc::new(AtomicU64::new(0)),
        );
        let mut m = Meter::new(
            t,
            Arc::new(AudioStatus::default()),
            0,
            Arc::new(AtomicU32::new(0)),
        );
        let mut out: Vec<f32> = m.by_ref().take(441).collect();
        rodio::Source::try_seek(&mut m, Duration::from_millis(500)).unwrap();
        out.extend(m.by_ref().take(4_410));
        for (i, s) in out.iter().enumerate() {
            assert!(
                (s - if i % 2 == 0 { 0.5 } else { -0.5 }).abs() < 1e-5,
                "sample {i}: {s}"
            );
        }
    }

    #[test]
    fn a_failed_seek_in_place_plays_what_it_read_ahead() {
        use std::num::NonZero;
        let samples: Vec<f32> = (0..2000)
            .map(|i| if i < 1000 { 1.0 } else { 2.0 })
            .collect();
        let buf = rodio::buffer::SamplesBuffer::new(
            NonZero::new(1).unwrap(),
            NonZero::new(1000).unwrap(),
            samples.clone(),
        );
        let mut m = Meter::new(
            rodio::Source::buffered(buf),
            Arc::new(AudioStatus::default()),
            0,
            Arc::new(AtomicU32::new(0)),
        );
        let mut out: Vec<f32> = m.by_ref().take(995).collect();

        assert!(rodio::Source::try_seek(&mut m, Duration::from_millis(10)).is_err());
        out.extend(m.by_ref());
        assert_eq!(out, samples);
    }

    #[test]
    fn a_seek_to_a_new_decoder_crossfades_instead_of_jumping() {
        use std::num::NonZero;
        let (mixer, mut source) =
            rodio::mixer::mixer(NonZero::new(2).unwrap(), NonZero::new(48_000).unwrap());
        let status = Arc::new(AudioStatus::default());
        let norm = Arc::new(AtomicU32::new(1f32.to_bits()));
        let mut fade_out = Arc::new(AtomicU32::new(0));
        let mut fading = Vec::new();
        let mut player = Player::connect_new(&mixer);
        player.append(
            Meter::new(sine(), status.clone(), 0, fade_out.clone()).with_norm(norm.clone()),
        );
        player.play();
        let mut out: Vec<f32> = source.by_ref().take(48_000).collect();
        let mut later = sine();
        rodio::Source::try_seek(&mut later, Duration::from_millis(213)).unwrap();
        put_in(
            &mut player,
            &mixer,
            &mut fading,
            &mut fade_out,
            &norm,
            &status,
            later,
            true,
        );
        out.extend(source.by_ref().take(9_600));
        assert!(largest_step(&out) < 0.03, "{}", largest_step(&out));

        assert!(fading.iter().all(|f| f.player.empty()));
    }
}
