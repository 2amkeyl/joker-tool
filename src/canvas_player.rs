use std::collections::{BinaryHeap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openh264::formats::YUVSource;

use crate::h264::{Colors, annex_b, new_decoder, parse_fragment, parse_track};
use crate::mp4::find;
use crate::video_frame::Frame;

const LOOP_READY: usize = 3;

#[derive(Default)]
struct CanvasShared {
    frames: Mutex<VecDeque<Frame>>,
    stop: AtomicBool,
    failed: AtomicBool,
}

#[derive(PartialEq)]
struct Pts(f64);
impl Eq for Pts {}
impl PartialOrd for Pts {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Pts {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other.0.total_cmp(&self.0)
    }
}

pub(crate) fn scaled_image(
    yuv: &openh264::decoder::DecodedYUV,
    step: usize,
    colors: Colors,
) -> egui::ColorImage {
    let (w, h) = yuv.dimensions();
    let step = step.max(1);
    let m = colors.to_rgb();
    let (ow, oh) = (w / step, h / step);
    let (ys, us, vs) = yuv.strides();
    let (y, u, v) = (yuv.y(), yuv.u(), yuv.v());
    let mut pixels = Vec::with_capacity(ow * oh);
    for oy in 0..oh {
        let sy = oy * step;
        let (row, below) = (&y[sy * ys..], &y[(sy + (step > 1) as usize) * ys..]);
        let (ur, vr) = (&u[sy / 2 * us..], &v[sy / 2 * vs..]);
        for ox in 0..ow {
            let sx = ox * step;
            let l = if step > 1 {
                (row[sx] as i32 + row[sx + 1] as i32 + below[sx] as i32 + below[sx + 1] as i32 + 2)
                    >> 2
            } else {
                row[sx] as i32
            };
            pixels.push(m.rgb(l, ur[sx / 2], vr[sx / 2]));
        }
    }
    egui::ColorImage {
        size: [ow, oh],
        source_size: egui::vec2(ow as f32, oh as f32),
        pixels,
    }
}

pub struct Loop {
    shared: Arc<CanvasShared>,

    clock: f64,
    last: Option<f64>,
    started: bool,
}

impl Loop {
    pub fn start(url: String, http: reqwest::Client, side: u32) -> Self {
        let shared = Arc::new(CanvasShared::default());
        let s = shared.clone();
        std::thread::Builder::new()
            .name("cover clip".into())
            .spawn(move || {
                if let Err(e) = run_loop(&url, &http, side.max(64), &s) {
                    log::warn!("animated cover: {e:#}");
                    s.failed.store(true, Ordering::Relaxed);
                }
            })
            .expect("a thread for the cover clip");
        Self {
            shared,
            clock: 0.0,
            last: None,
            started: false,
        }
    }

    pub fn take_due(&mut self, now: f64, playing: bool) -> Option<Frame> {
        let dt = self.last.map_or(0.0, |l| (now - l).clamp(0.0, 0.1));
        self.last = Some(now);
        let mut frames = self.shared.frames.lock().unwrap();

        if playing && self.started {
            self.clock += dt;
        }
        let mut due = None;
        while frames
            .front()
            .is_some_and(|f| f.pts <= self.clock || !self.started)
        {
            due = frames.pop_front();
            self.started = true;
        }

        if let Some(f) = frames.front().filter(|f| self.clock - f.pts > 0.25) {
            self.clock = f.pts;
        }
        due
    }

    pub fn failed(&self) -> bool {
        self.shared.failed.load(Ordering::Relaxed)
    }
}

impl Drop for Loop {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

pub(crate) fn loop_times(pts: &[f64]) -> (Vec<f64>, f64) {
    let mut sorted = pts.to_vec();
    sorted.sort_by(f64::total_cmp);
    let (Some(first), Some(last)) = (sorted.first().copied(), sorted.last().copied()) else {
        return (Vec::new(), 0.0);
    };

    let mut counts: std::collections::HashMap<i64, (usize, f64)> = std::collections::HashMap::new();
    for w in sorted.windows(2) {
        let d = w[1] - w[0];
        let ms = (d * 1000.0).round() as i64;
        if ms > 0 {
            let c = counts.entry(ms).or_default();
            *c = (c.0 + 1, c.1 + d);
        }
    }
    let step = counts
        .into_values()
        .max_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)))
        .map_or(1.0 / 30.0, |(n, sum)| sum / n as f64);
    (pts.iter().map(|p| p - first).collect(), last - first + step)
}

fn run_loop(
    url: &str,
    http: &reqwest::Client,
    side: u32,
    shared: &CanvasShared,
) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let clip = rt.block_on(crate::canvas::load(http, url, side))?;
    let track = parse_track(find(&clip.init, &["moov"]).ok_or_else(|| anyhow::anyhow!("no moov"))?)
        .ok_or_else(|| anyhow::anyhow!("not H.264 in MP4"))?;

    let samples: Vec<(Vec<u8>, f64)> = clip
        .segments
        .iter()
        .flat_map(|seg| {
            parse_fragment(seg, &track)
                .into_iter()
                .filter_map(move |s| {
                    Some((annex_b(seg.get(s.at..s.at + s.size)?, track.nal_len), s.pts))
                })
        })
        .collect();
    if samples.is_empty() {
        anyhow::bail!("no frames");
    }
    let (times, length) = loop_times(&samples.iter().map(|s| s.1).collect::<Vec<_>>());
    let samples: Vec<(Vec<u8>, f64)> = samples
        .into_iter()
        .zip(times)
        .map(|((data, _), t)| (data, t))
        .collect();
    log::info!("animated cover: {} frames, {length:.1} s", samples.len());

    let room = || loop {
        if shared.stop.load(Ordering::Relaxed) {
            return false;
        }
        if shared.frames.lock().unwrap().len() < LOOP_READY {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    for lap in 0u64.. {
        let mut decoder = new_decoder(&track)?;
        let mut pending: BinaryHeap<Pts> = BinaryHeap::new();
        let at = |pts: f64| lap as f64 * length + pts;
        for (data, pts) in &samples {
            pending.push(Pts(*pts));
            let Ok(Some(yuv)) = decoder.decode(data) else {
                continue;
            };
            let Some(Pts(pts)) = pending.pop() else {
                continue;
            };
            let image = scaled_image(
                &yuv,
                (yuv.dimensions().0 / side as usize).max(1),
                track.colors,
            );
            if !room() {
                return Ok(());
            }
            shared.frames.lock().unwrap().push_back(Frame {
                pts: at(pts),
                image,
            });
        }

        let rest: Vec<egui::ColorImage> = decoder
            .flush_remaining()
            .unwrap_or_default()
            .iter()
            .map(|yuv| {
                scaled_image(
                    yuv,
                    (yuv.dimensions().0 / side as usize).max(1),
                    track.colors,
                )
            })
            .collect();
        for image in rest {
            let Some(Pts(pts)) = pending.pop() else { break };
            if !room() {
                return Ok(());
            }
            shared.frames.lock().unwrap().push_back(Frame {
                pts: at(pts),
                image,
            });
        }
    }
    Ok(())
}
