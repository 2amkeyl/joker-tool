use super::*;
use std::num::NonZero;

const RATE: u32 = 48_000;

fn sine(hz: f32, secs: f32) -> rodio::buffer::SamplesBuffer {
    let n = (secs * RATE as f32) as usize;
    let samples = (0..n).flat_map(|i| {
        let s = (std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin() * 0.5;
        [s, s]
    });
    rodio::buffer::SamplesBuffer::new(
        NonZero::new(2).unwrap(),
        NonZero::new(RATE).unwrap(),
        samples.collect::<Vec<_>>(),
    )
}

fn tempo(
    src: rodio::buffer::SamplesBuffer,
    at: f32,
) -> (
    Tempo<rodio::buffer::SamplesBuffer>,
    Arc<Speed>,
    Arc<AtomicU64>,
) {
    tempo_with(src, at, false)
}

fn tempo_with(
    src: rodio::buffer::SamplesBuffer,
    at: f32,
    keep_pitch: bool,
) -> (
    Tempo<rodio::buffer::SamplesBuffer>,
    Arc<Speed>,
    Arc<AtomicU64>,
) {
    let speed = Arc::new(Speed::default());
    speed.set(at);
    speed.set_keep_pitch(keep_pitch);
    let pos = Arc::new(AtomicU64::new(0));
    (
        Tempo::new(src, speed.clone(), Duration::ZERO, pos.clone()),
        speed,
        pos,
    )
}

fn hz(left: &[f32]) -> f32 {
    let ups = left
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count();
    ups as f32 * RATE as f32 / left.len() as f32
}

fn left(samples: &[f32]) -> Vec<f32> {
    samples.iter().step_by(2).copied().collect()
}

#[test]
fn at_normal_speed_the_song_passes_through_untouched() {
    let (t, _, pos) = tempo(sine(440.0, 1.0), 1.0);
    let want: Vec<f32> = sine(440.0, 1.0).collect();
    assert_eq!(t.collect::<Vec<_>>(), want);
    assert!(pos.load(Ordering::Relaxed) >= 999);
}

#[test]
fn faster_plays_faster_and_higher_on_the_songs_clock() {
    let (t, _, pos) = tempo(sine(440.0, 2.0), 1.5);
    let out: Vec<f32> = t.collect();

    assert!(
        (out.len() as f32 / 2.0 / RATE as f32 - 2.0 / 1.5).abs() < 0.01,
        "{}",
        out.len()
    );
    let left = left(&out);
    assert!(
        (hz(&left[4800..60000]) - 660.0).abs() < 3.0,
        "{}",
        hz(&left[4800..60000])
    );
    assert!(
        pos.load(Ordering::Relaxed) >= 1990,
        "{}",
        pos.load(Ordering::Relaxed)
    );

    assert!(out.iter().all(|s| s.abs() < 0.51));
}

#[test]
fn slower_plays_lower() {
    let (t, _, _) = tempo(sine(440.0, 1.0), 0.5);
    let out: Vec<f32> = t.collect();
    assert!((out.len() as f32 / 2.0 / RATE as f32 - 2.0).abs() < 0.01);
    assert!((hz(&left(&out)[4800..90000]) - 220.0).abs() < 2.0);
}

#[test]
fn changing_speed_keeps_the_clock_running_on() {
    let (mut t, speed, pos) = tempo(sine(440.0, 3.0), 1.0);
    let _: Vec<f32> = t.by_ref().take(RATE as usize * 2).collect();
    assert_eq!(pos.load(Ordering::Relaxed), 999);
    speed.set(2.0);

    let _: Vec<f32> = t.by_ref().take(RATE as usize).collect();
    let lag = (BLOCK * 1000 / RATE as usize) as u64;
    let at = pos.load(Ordering::Relaxed);
    assert!((1999 - lag - 2..=2001).contains(&at), "{at}");
}

#[test]
fn spans_end_with_the_song_so_rodio_sees_the_next_ones_format() {
    use rodio::Source;
    let (mut t, _, _) = tempo(sine(440.0, 1.0), 1.5);
    let mut n = 0;
    while let Some(len) = t.current_span_len().filter(|&l| l > 0) {
        assert_eq!(len % 2, 0, "whole frames");
        assert_eq!(t.by_ref().take(len).count(), len);
        n += len;
    }
    assert!(t.is_exhausted() && t.next().is_none());
    assert!(
        (n as f32 / 2.0 / RATE as f32 - 1.0 / 1.5).abs() < 0.01,
        "{n}"
    );
}

#[test]
fn changing_speed_mid_song_doesnt_click() {
    let (mut t, speed, _) = tempo(sine(440.0, 2.0), 1.0);
    let mut out: Vec<f32> = t.by_ref().take(RATE as usize).collect();
    speed.set(1.25);
    out.extend(t.by_ref().take(RATE as usize));
    speed.set(1.0);
    out.extend(t);

    let step = std::f32::consts::TAU * 440.0 * 1.25 / RATE as f32 * 0.5;
    let worst = left(&out)
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max);
    assert!(worst < step * 1.2, "{worst} vs {step}");
}

#[test]
fn a_seek_moves_the_clock_there() {
    use rodio::Source;
    let (mut t, _, pos) = tempo(sine(440.0, 3.0), 1.25);
    let _: Vec<f32> = t.by_ref().take(1000).collect();
    t.try_seek(Duration::from_secs(2)).unwrap();
    assert_eq!(pos.load(Ordering::Relaxed), 2000);
    t.next();
    assert!(pos.load(Ordering::Relaxed) >= 2000);

    let rest = t.count() as f32 / 2.0 / RATE as f32;
    assert!((rest - 0.8).abs() < 0.01, "{rest}");
}

#[test]
fn keeping_the_pitch_plays_faster_or_slower_at_the_same_pitch() {
    for (at, secs) in [(1.5, 3.0), (0.75, 2.0), (2.0, 4.0), (0.5, 1.5)] {
        let (t, _, pos) = tempo_with(sine(440.0, secs), at, true);
        let out: Vec<f32> = t.collect();
        let played = out.len() as f32 / 2.0 / RATE as f32;
        assert!((played - secs / at).abs() < 0.03, "{at}x: {played} s");
        let left = left(&out);
        let mid = &left[left.len() / 4..left.len() * 3 / 4];
        assert!((hz(mid) - 440.0).abs() < 3.0, "{at}x: {} Hz", hz(mid));
        assert!(
            pos.load(Ordering::Relaxed) as f32 >= secs * 1000.0 - 30.0,
            "{at}x: {}",
            pos.load(Ordering::Relaxed)
        );

        assert!(mid.iter().all(|s| s.abs() < 0.52), "{at}x: louder");
        let step = std::f32::consts::TAU * 440.0 / RATE as f32 * 0.5;
        let worst = mid
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(worst < step * 1.3, "{at}x: {worst} vs {step}");
    }
}

#[test]
fn keeping_the_pitch_at_normal_speed_passes_through_untouched() {
    let (t, _, _) = tempo_with(sine(440.0, 1.0), 1.0, true);
    let want: Vec<f32> = sine(440.0, 1.0).collect();
    assert_eq!(t.collect::<Vec<_>>(), want);
}

#[test]
fn switching_pitch_keeping_mid_song_doesnt_click() {
    let (mut t, speed, _) = tempo_with(sine(440.0, 3.0), 1.0, true);
    let mut out: Vec<f32> = t.by_ref().take(RATE as usize).collect();
    speed.set(1.25);
    out.extend(t.by_ref().take(RATE as usize));
    speed.set_keep_pitch(false);
    out.extend(t.by_ref().take(RATE as usize / 2));
    speed.set_keep_pitch(true);
    out.extend(t.by_ref().take(RATE as usize / 2));
    speed.set(1.0);
    out.extend(t);
    let step = std::f32::consts::TAU * 440.0 * 1.25 / RATE as f32 * 0.5;
    let worst = left(&out)
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max);
    assert!(worst < step * 1.5, "{worst} vs {step}");
}

fn shifted(
    src: rodio::buffer::SamplesBuffer,
    at: f32,
    keep_pitch: bool,
    semitones: i32,
) -> (
    Tempo<rodio::buffer::SamplesBuffer>,
    Arc<Speed>,
    Arc<AtomicU64>,
) {
    let speed = Arc::new(Speed::default());
    speed.set(at);
    speed.set_keep_pitch(keep_pitch);
    speed.set_pitch(semitones);
    let pos = Arc::new(AtomicU64::new(0));
    (
        Tempo::new(src, speed.clone(), Duration::ZERO, pos.clone()),
        speed,
        pos,
    )
}

#[test]
fn pitch_ratio_is_exactly_one_untouched_and_an_octave_doubles() {
    assert_eq!(pitch_ratio(0), 1.0);
    assert_eq!(pitch_ratio(12), 2.0);
    assert_eq!(pitch_ratio(-12), 0.5);
    assert!((pitch_ratio(7) - 1.498_307).abs() < 1e-5);

    assert_eq!(pitch_ratio(40), 2.0);
}

#[test]
fn the_stretch_never_goes_past_the_top_speed_and_the_tempo_holds() {
    for keep in [true, false] {
        for at in [0.5, 1.0, 1.5, 2.0] {
            for semitones in -12..=12 {
                let speed = Speed::default();
                speed.set(at);
                speed.set_keep_pitch(keep);
                speed.set_pitch(semitones);
                let (stretch, resample) = speed.stages();
                assert!(
                    stretch <= MAX_SPEED + 1e-6,
                    "{at}x {keep} {semitones:+}: {stretch}"
                );
                assert!(
                    (stretch * resample - at).abs() < 1e-5,
                    "{at}x {keep} {semitones:+}"
                );
            }
        }
    }

    let speed = Speed::default();
    speed.set(2.0);
    speed.set_pitch(-12);
    assert_eq!(speed.stages(), (2.0, 1.0));
}

#[test]
fn the_lowest_transpose_offered_is_one_that_is_heard() {
    assert_eq!(lowest_semitones(2.0, true), 0);
    assert_eq!(lowest_semitones(1.5, true), -5);
    assert_eq!(lowest_semitones(1.0, true), -12);
    assert_eq!(lowest_semitones(2.0, false), -12);
    for step in 0..=30 {
        let at = MIN_SPEED + step as f32 * 0.05;
        let lowest = lowest_semitones(at, true);
        let speed = Speed::default();
        speed.set(at);
        speed.set_pitch(lowest);

        let cents = |s: &Speed, semitones| 1200.0 * (s.stages().1 / pitch_ratio(semitones)).log2();
        assert!(
            cents(&speed, lowest).abs() < 5.0,
            "{at}x {lowest}: {} cents",
            cents(&speed, lowest)
        );
        if lowest > -MAX_SEMITONES {
            speed.set_pitch(lowest - 1);
            assert!(cents(&speed, lowest - 1) > 5.0, "{at}x {}", lowest - 1);
        }
    }
}

#[test]
fn transposing_moves_the_pitch_and_keeps_the_tempo() {
    for semitones in [12, -12, 7, -5, 1, -1] {
        let secs = 2.0;
        let (t, _, pos) = shifted(sine(440.0, secs), 1.0, true, semitones);
        let out: Vec<f32> = t.collect();
        let played = out.len() as f32 / 2.0 / RATE as f32;
        assert!((played - secs).abs() < 0.03, "{semitones:+}: {played} s");
        let want = 440.0 * 2f32.powf(semitones as f32 / 12.0);
        let left = left(&out);
        let mid = &left[left.len() / 4..left.len() * 3 / 4];
        assert!(
            (hz(mid) - want).abs() < want * 0.01,
            "{semitones:+}: {} Hz, want {want}",
            hz(mid)
        );
        assert!(
            pos.load(Ordering::Relaxed) as f32 >= secs * 1000.0 - 30.0,
            "{semitones:+}: {}",
            pos.load(Ordering::Relaxed)
        );
        assert!(mid.iter().all(|s| s.abs() < 0.55), "{semitones:+}: louder");
    }
}

#[test]
fn speed_and_transpose_together() {
    let cases = [
        (1.5, true, 3, 440.0 * 2f32.powf(3.0 / 12.0)),
        (0.75, true, -2, 440.0 * 2f32.powf(-2.0 / 12.0)),
        (2.0, true, 12, 880.0),
        (0.5, true, -12, 220.0),
        (1.25, false, 2, 440.0 * 1.25 * 2f32.powf(2.0 / 12.0)),
        (0.5, false, 12, 440.0),
    ];
    for (at, keep, semitones, want) in cases {
        let secs = 3.0;
        let (t, _, pos) = shifted(sine(440.0, secs), at, keep, semitones);
        let out: Vec<f32> = t.collect();
        let played = out.len() as f32 / 2.0 / RATE as f32;
        assert!(
            (played - secs / at).abs() < 0.04,
            "{at}x {semitones:+}: {played} s"
        );
        let left = left(&out);
        let mid = &left[left.len() / 4..left.len() * 3 / 4];
        assert!(
            (hz(mid) - want).abs() < want * 0.01,
            "{at}x {semitones:+}: {} Hz, want {want}",
            hz(mid)
        );
        assert!(
            pos.load(Ordering::Relaxed) as f32 >= secs * 1000.0 - 40.0,
            "{at}x {semitones:+}: {}",
            pos.load(Ordering::Relaxed)
        );
    }
}

#[test]
fn transposing_mid_song_keeps_the_clock_and_doesnt_click() {
    let (mut t, speed, pos) = shifted(sine(440.0, 4.0), 1.0, true, 0);
    let mut out: Vec<f32> = t.by_ref().take(RATE as usize).collect();
    speed.set_pitch(4);
    out.extend(t.by_ref().take(RATE as usize));
    speed.set_pitch(-3);
    out.extend(t.by_ref().take(RATE as usize));

    let at = pos.load(Ordering::Relaxed);
    assert!((1480..=1510).contains(&at), "{at}");
    speed.set_pitch(0);
    out.extend(t);
    let played = out.len() as f32 / 2.0 / RATE as f32;
    assert!((played - 4.0).abs() < 0.04, "{played} s");
    let step = std::f32::consts::TAU * 440.0 * 2f32.powf(4.0 / 12.0) / RATE as f32 * 0.5;
    let worst = left(&out)
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max);
    assert!(worst < step * 1.5, "{worst} vs {step}");
}

#[test]
fn a_seek_while_transposed_moves_the_clock_there() {
    use rodio::Source;
    let (mut t, _, pos) = shifted(sine(440.0, 3.0), 1.0, true, 5);
    let _: Vec<f32> = t.by_ref().take(20_000).collect();
    t.try_seek(Duration::from_secs(2)).unwrap();
    assert_eq!(pos.load(Ordering::Relaxed), 2000);
    let rest = t.count() as f32 / 2.0 / RATE as f32;
    assert!((rest - 1.0).abs() < 0.03, "{rest}");
}

#[test]
fn a_seek_while_keeping_the_pitch_moves_the_clock_there() {
    use rodio::Source;
    let (mut t, _, pos) = tempo_with(sine(440.0, 3.0), 1.25, true);
    let _: Vec<f32> = t.by_ref().take(20_000).collect();
    t.try_seek(Duration::from_secs(2)).unwrap();
    assert_eq!(pos.load(Ordering::Relaxed), 2000);
    let rest = t.count() as f32 / 2.0 / RATE as f32;
    assert!((rest - 0.8).abs() < 0.03, "{rest}");
}
