use super::*;

fn limiter(on: bool) -> Limiter {
    Limiter::new(Arc::new(AtomicBool::new(on)), 48_000, 2)
}

fn run(l: &mut Limiter, frames: usize, f: impl Fn(usize) -> f32) -> Vec<f32> {
    (0..frames)
        .flat_map(|i| [f(i), f(i)])
        .enumerate()
        .map(|(n, s)| l.process(s, n % 2))
        .collect()
}

fn sine(i: usize, amp: f32) -> f32 {
    amp * (i as f32 * 2.0 * std::f32::consts::PI * 440.0 / 48_000.0).sin()
}

#[test]
fn below_the_ceiling_it_only_delays() {
    let mut l = limiter(true);
    let out = run(&mut l, 4_800, |i| sine(i, 0.8));
    let lag = 96;
    for i in 0..4_800 - lag {
        assert_eq!(out[(i + lag) * 2], sine(i, 0.8));
    }
}

#[test]
fn a_song_turned_up_twice_keeps_its_peaks_under_the_ceiling() {
    let mut l = limiter(true);

    let out = run(&mut l, 48_000, |i| {
        if i < 24_000 {
            sine(i, 2.0)
        } else if i == 30_000 {
            2.0
        } else {
            0.0
        }
    });
    let max = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    assert!(max <= CEILING * 1.01, "peak {max}");

    assert!(
        out[20_000 * 2..21_000 * 2]
            .iter()
            .any(|s| s.abs() > CEILING * 0.95)
    );
}

#[test]
fn it_lets_go_after_the_peaks() {
    let mut l = limiter(true);
    run(&mut l, 4_800, |i| sine(i, 2.0));

    let out = run(&mut l, 48_000, |i| sine(i, 0.5));
    assert!((out[47_000 * 2..].iter().fold(0.0f32, |m, s| m.max(s.abs())) - 0.5).abs() < 0.01);
}

#[test]
fn a_boost_covers_its_peaks_until_theyre_out() {
    let mut l = limiter(false);

    let out: Vec<f32> = (0..4_800)
        .flat_map(|i| {
            if i <= 1_000 {
                l.boost();
            }
            let s = if i == 1_000 { 2.0 } else { 0.0 };
            [l.process(s, 0), l.process(s, 1)]
        })
        .collect();
    let max = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    assert!(max <= CEILING * 1.01, "peak {max}");
}

#[test]
fn off_it_changes_nothing_but_clipping() {
    let mut l = limiter(false);
    let out = run(&mut l, 4_800, |i| sine(i, 0.95));
    assert_eq!(out[1_000 * 2], sine(1_000 - 96, 0.95));
    assert!(out.iter().all(|s| s.abs() <= 0.95));
}
