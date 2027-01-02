use super::*;
use std::sync::Arc;

fn eq(on: bool, gains: Gains, no_clip: bool, rate: u32) -> (Eq, Arc<EqParams>) {
    let p = Arc::new(EqParams::default());
    p.set(on, &gains, no_clip);
    (Eq::new(p.clone(), rate, 1), p)
}

fn gain_at(eq: &mut Eq, f: f64, rate: f64) -> f64 {
    let n = rate as usize;
    let mut peak = 0f64;
    for k in 0..n {
        let y = eq.process((2.0 * PI * f * k as f64 / rate).sin() as f32 * 0.25, 0) as f64;
        if k > n / 2 {
            peak = peak.max(y.abs());
        }
    }
    20.0 * (peak / 0.25).log10()
}

#[test]
fn a_band_boosts_its_own_frequency() {
    let mut g = [0.0; 10];
    g[5] = 6.0;
    let (mut e, _) = eq(true, g, false, 48_000);
    assert!((gain_at(&mut e, 1000.0, 48_000.0) - 6.0).abs() < 0.3);
    assert!(gain_at(&mut e, 100.0, 48_000.0).abs() < 0.3);
}

#[test]
fn the_curve_meets_the_sliders() {
    let mut cases: Vec<Gains> = PRESETS.iter().map(|(_, g)| *g).collect();
    cases.extend(
        (0..1024u32)
            .map(|m| std::array::from_fn(|i| if m >> i & 1 == 1 { MAX_DB } else { -MAX_DB })),
    );
    cases.push([0.0, 0.0, 0.0, 0.0, 0.0, MAX_DB, -MAX_DB, MAX_DB, 5.0, 6.0]);
    let mut seed = 1u32;
    cases.extend((0..200).map(|_| {
        std::array::from_fn(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((seed >> 8) % 49) as f32 / 2.0 - MAX_DB
        })
    }));
    for rate in [8_000.0, 22_050.0, 44_100.0, 48_000.0, 96_000.0] {
        let mut worst = 0f64;
        for s in &cases {
            let coefs = design_all(&fit(s, rate), rate);
            for i in 0..bands_at(rate) {
                worst = worst.max((curve_db(&coefs, BANDS[i] as f64, rate) - s[i] as f64).abs());
            }
        }
        assert!(worst < 0.1, "{rate}: off by {worst} dB");
    }
}

#[test]
fn the_top_bands_dont_leave_a_dip_between_them() {
    for rate in [44_100.0, 48_000.0] {
        let coefs = design_all(&fit(&[MAX_DB; 10], rate), rate);
        let mid = curve_db(&coefs, (8_000f64 * 16_000.0).sqrt(), rate);
        assert!((mid - MAX_DB as f64).abs() < 0.5, "{rate}: {mid}");
    }
}

#[test]
fn headroom_matches_the_loudest_point() {
    assert_eq!(headroom_db(&[0.0; 10], 48_000.0), 0.0);

    assert!(headroom_db(&fit(&[-6.0; 10], 48_000.0), 48_000.0) >= -0.2);
    let h = headroom_db(&fit(&PRESETS[1].1, 48_000.0), 48_000.0);
    assert!(h < -6.0 && h > -7.5, "{h}");

    let mut g = [0.0; 10];
    g[9] = 12.0;
    let curve = response(&g);
    let peak = (0..=2400)
        .map(|k| curve(k as f32 * 10.0))
        .fold(0.0, f32::max);
    assert!(-headroom_db(&fit(&g, 48_000.0), 48_000.0) >= peak, "{peak}");
}

#[test]
fn headroom_finds_peaks_sharper_than_its_points() {
    let mut seed = 7u32;
    let mut rnd = || -> Gains {
        std::array::from_fn(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            if (seed >> 9) & 1 == 1 { 12.0 } else { -12.0 }
        })
    };
    let mut cases = vec![(
        35_556.0,
        [
            -12.0, 12.0, -12.0, 12.0, 12.0, -12.0, -12.0, 12.0, -12.0, 12.0,
        ],
    )];
    for b in &BANDS[6..] {
        for r in [0.999, 1.001, 1.01] {
            (0..8).for_each(|_| cases.push((*b as f64 / 0.45 * r, rnd())));
        }
    }
    for (rate, sliders) in cases {
        let g = fit(&sliders, rate);
        let coefs = design_all(&g, rate);
        let peak = (0..=20_000)
            .map(|k| curve_db(&coefs, rate / 2.0 * k as f64 / 20_000.0, rate))
            .fold(0.0, f64::max);
        assert!(
            -headroom_db(&g, rate) as f64 >= peak,
            "{rate} {sliders:?}: {peak}"
        );
    }
}

#[test]
fn a_loud_low_tone_stays_under_full_scale_through_a_change() {
    let flip = [
        12.0, -12.0, 12.0, 12.0, 12.0, -12.0, 12.0, 12.0, -12.0, 12.0,
    ];
    let other = [
        12.0, 12.0, 12.0, -12.0, -12.0, -12.0, -12.0, -12.0, -12.0, -12.0,
    ];
    let classical = PRESETS.iter().find(|p| p.0 == "Classical").unwrap().1;
    let cases = [
        (flip, other, 31.25, 48_000),
        (other, flip, 31.25, 48_000),
        (classical, PRESETS[1].1, 62.5, 48_000),
        (PRESETS[1].1, [0.0; 10], 62.5, 48_000),
        ([-12.0; 10], [0.0; 10], 10.0, 192_000),
        ([-12.0; 10], [0.0; 10], 12.0, 44_100),
        ([-2.0; 10], [0.0; 10], 20.0, 192_000),
    ];

    for (on, (from, to, f, rate)) in cases.into_iter().flat_map(|c| [(true, c), (false, c)]) {
        let (mut e, p) = eq(true, from, true, rate);
        let w = 2.0 * PI * f / rate as f64;
        let mut tone = (0..).map(|k| (w * k as f64).sin() as f32);
        (0..rate).for_each(|_| _ = e.process(tone.next().unwrap(), 0));
        p.set(on, &to, true);
        let peak = (0..rate * 2)
            .map(|_| e.process(tone.next().unwrap(), 0).abs())
            .fold(0.0, f32::max);

        assert!(
            peak <= 1.0001,
            "{from:?} to {to:?} ({on}) at {f} Hz, {rate}: {peak}"
        );
    }
}

#[test]
fn dragging_a_slider_doesnt_sink_the_level() {
    let (mut e, p) = eq(true, PRESETS[1].1, true, 48_000);
    let mut g = PRESETS[1].1;
    let target = headroom_db(&fit(&g, 48_000.0), 48_000.0);

    for k in 0..3_000 {
        g[0] = if k % 2 == 0 { 5.5 } else { 6.0 };
        p.set(true, &g, true);
        (0..e.block * 5).for_each(|_| _ = e.process(0.0, 0));
        assert!(e.pre > target - 1.5, "{k}: {}", e.pre);
    }
}

#[test]
fn a_broken_sample_doesnt_stick() {
    let (mut e, _) = eq(true, PRESETS[1].1, false, 48_000);
    assert_eq!(e.process(f32::NAN, 0), 0.0);
    assert!((0..1000).all(|k| e.process((k as f32 * 0.1).sin(), 0).is_finite()));
}

#[test]
fn the_level_makes_room_before_boosts_and_takes_it_back_after() {
    let (mut e, p) = eq(true, [0.0; 10], true, 48_000);

    let sharp = [
        -12.0, -12.0, 12.0, 12.0, -12.0, 12.0, -12.0, -12.0, -12.0, 12.0,
    ];
    let mut flipped = sharp;
    flipped[4] = 12.0;
    for (from, to) in [
        ([0.0; 10], PRESETS[1].1),
        (PRESETS[1].1, [0.0; 10]),
        (PRESETS[1].1, PRESETS[2].1),
        (sharp, flipped),
        (flipped, sharp),
    ] {
        p.set(true, &from, true);
        (0..48_000).for_each(|_| _ = e.process(0.0, 0));
        p.set(true, &to, true);
        for k in 0..24_000 {
            e.process(0.0, 0);
            if k % e.block as usize == 1 {
                assert!(
                    e.pre <= headroom_db(&e.gains, 48_000.0) + 0.05,
                    "{k}: {} {:?}",
                    e.pre,
                    e.gains
                );
            }
        }
        let to = fit(&to, 48_000.0);
        assert_eq!((e.gains, e.pre), (to, headroom_db(&to, 48_000.0)));
    }
}

#[test]
fn reaching_flat_or_off_glides_to_passing_samples_through_without_a_click() {
    let mut g = [0.0; 10];
    (g[0], g[5]) = (6.0, 6.0);

    for (on, no_clip) in [(true, false), (false, true)] {
        let (mut e, p) = eq(true, g, no_clip, 48_000);
        p.set(on, &if on { [0.0; 10] } else { g }, no_clip);
        let w = 2.0 * PI * 1000.0 / 48_000.0;
        let mut y = [0f64; 3];
        for k in 0..48_000 {
            y = [
                y[1],
                y[2],
                e.process((w * k as f64).sin() as f32 * 0.5, 0) as f64,
            ];

            if k > 2 {
                assert!(
                    (y[2] - 2.0 * y[1] + y[0]).abs() < 0.5 * 2.0 * w * w * 1.05,
                    "{on}: click at {k}"
                );
            }
        }
        assert!(!e.active);
        assert_eq!(e.process(0.3, 0), 0.3);
    }
}

#[test]
fn bands_past_what_the_rate_holds_are_left_out() {
    let mut g = [0.0; 10];
    g[9] = 12.0;
    let (mut e, _) = eq(true, g, true, 22_050);

    assert_eq!(bands_at(22_050.0), 9);
    assert_eq!(e.gains, [0.0; 10]);
    assert_eq!(e.process(0.3, 0), 0.3);
}

#[test]
fn a_device_opened_mid_song_starts_at_the_settings() {
    let (e, _) = eq(true, PRESETS[1].1, true, 48_000);
    assert_eq!(
        (e.gains, e.pre, e.step),
        (
            fit(&PRESETS[1].1, 48_000.0),
            headroom_db(&e.gains, 48_000.0),
            e.steps
        )
    );
}

#[test]
fn channels_keep_to_themselves() {
    let p = Arc::new(EqParams::default());
    p.set(true, &PRESETS[1].1, true);
    let mut e = Eq::new(p, 48_000, 2);
    for k in 0..4_800 {
        e.process((k as f32 * 0.05).sin(), 0);
        assert_eq!(e.process(0.0, 1), 0.0, "{k}");
    }
}
