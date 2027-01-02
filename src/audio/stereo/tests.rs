use super::*;

fn stereo(s: Settings) -> (Stereo, Arc<StereoParams>) {
    let p = Arc::new(StereoParams::default());
    p.set(s);
    (Stereo::new(p.clone(), 48_000), p)
}

fn run(st: &mut Stereo, frame: [f32; 2]) -> [f32; 2] {
    let mut f = frame;
    st.process(&mut f);
    f
}

fn peaks(st: &mut Stereo, f: f64, amp: [f32; 2]) -> [f32; 2] {
    let mut peak = [0f32; 2];
    for k in 0..48_000 {
        let s = (2.0 * PI * f * k as f64 / 48_000.0).sin() as f32;
        let y = run(st, [s * amp[0], s * amp[1]]);
        if k > 24_000 {
            peak = std::array::from_fn(|i| peak[i].max(y[i].abs()));
        }
    }
    peak
}

fn noise() -> impl Iterator<Item = [f32; 2]> {
    let mut seed = 1u32;
    std::iter::repeat_with(move || {
        std::array::from_fn(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 23) as f32 - 1.0
        })
    })
}

#[test]
fn settings_survive_the_atomic() {
    for crossfeed in Crossfeed::ALL {
        for balance in [-100, -37, 0, 1, 100] {
            let s = Settings {
                crossfeed,
                mono: balance == 1,
                balance,
            };
            assert_eq!(Settings::from_bits(s.to_bits()), s);
            assert_eq!(Crossfeed::from_key(crossfeed.key()), crossfeed);
        }
    }
    assert_eq!(Settings::from_bits(0), Settings::default());
}

#[test]
fn neutral_passes_samples_through_unchanged() {
    let (mut st, _) = stereo(Settings::default());
    for x in noise()
        .take(10_000)
        .chain([[f32::MAX, f32::MIN_POSITIVE], [-0.0, f32::NAN]])
    {
        let y = run(&mut st, x);
        assert_eq!(y.map(f32::to_bits), x.map(f32::to_bits));
    }
    assert!(st.idle);

    let (mut st, _) = stereo(Settings {
        crossfeed: Crossfeed::Strong,
        mono: false,
        balance: 40,
    });
    let mut f = [0.1, 0.2, 0.3, 0.4, 0.5, 0.6];
    st.process(&mut f);
    assert_eq!(f[2..], [0.3, 0.4, 0.5, 0.6]);
}

#[test]
fn mono_sums_both_sides_into_each() {
    let (mut st, _) = stereo(Settings {
        mono: true,
        ..Default::default()
    });
    for x in noise().take(1_000).chain([[0.9, -0.8]]) {
        let mid = (x[0] + x[1]) / 2.0;
        assert_eq!(run(&mut st, x), [mid, mid]);
    }

    assert_eq!(run(&mut st, [0.8, 0.8]), [0.8, 0.8]);
    assert_eq!(run(&mut st, [0.8, 0.0]), [0.4, 0.4]);
}

#[test]
fn balance_holds_the_level_and_centre_is_unity() {
    assert_eq!(balance_gains(0.0), [1.0, 1.0]);
    assert_eq!(balance_gains(-1.0)[1], 0.0);
    assert_eq!(balance_gains(1.0)[0], 0.0);
    for b in -100..=100 {
        let [l, r] = balance_gains(b as f32 / 100.0);
        assert!((l * l + r * r - 2.0).abs() < 1e-5, "{b}");
        assert!((b <= 0 || r > l) && (b >= 0 || l > r), "{b}");
    }
    let (mut st, _) = stereo(Settings {
        balance: 100,
        ..Default::default()
    });
    let y = run(&mut st, [0.5, 0.5]);
    assert_eq!(y[0], 0.0);
    assert!((y[1] - 0.5 * SQRT_2).abs() < 1e-6);
}

#[test]
fn crossfeed_off_passes_samples_through_unchanged() {
    let (mut st, p) = stereo(Settings {
        crossfeed: Crossfeed::Strong,
        mono: true,
        balance: -30,
    });
    p.set(Settings::default());
    noise().take(4_800).for_each(|x| _ = run(&mut st, x));
    for x in noise().take(1_000) {
        assert_eq!(run(&mut st, x), x);
    }
    assert!(st.idle);
}

#[test]
fn crossfeed_feeds_bass_across_and_keeps_it_level_in_the_middle() {
    for c in [Crossfeed::Light, Crossfeed::Medium, Crossfeed::Strong] {
        let (_, feed_db) = c.filter().unwrap();
        let (mut st, _) = stereo(Settings {
            crossfeed: c,
            ..Default::default()
        });

        let mid = peaks(&mut st, 50.0, [0.5, 0.5]);
        assert!(mid.iter().all(|p| (p - 0.5).abs() < 0.01), "{c:?}: {mid:?}");

        let [l, r] = peaks(&mut st, 50.0, [0.5, 0.0]);
        let db = 20.0 * (l / r).log10();
        assert!((db - feed_db as f32).abs() < 0.3, "{c:?}: {db}");

        let [l, r] = peaks(&mut st, 10_000.0, [0.5, 0.0]);
        assert!(r < l * 0.1, "{c:?}: {l} {r}");
    }
}

#[test]
fn changes_glide_and_land_exactly() {
    let all = [
        Settings::default(),
        Settings {
            crossfeed: Crossfeed::Strong,
            ..Default::default()
        },
        Settings {
            crossfeed: Crossfeed::Light,
            ..Default::default()
        },
        Settings {
            mono: true,
            crossfeed: Crossfeed::Light,
            balance: 0,
        },
        Settings {
            balance: -100,
            ..Default::default()
        },
        Settings {
            balance: 100,
            ..Default::default()
        },
    ];
    for from in all {
        for to in all {
            let (mut st, p) = stereo(from);

            let w = 2.0 * PI * 200.0 / 48_000.0;
            let tone = |k: usize| (w * k as f64).sin() as f32 * 0.5;
            (0..4_800).for_each(|k| _ = run(&mut st, [tone(k), tone(k)]));
            p.set(to);
            let mut last = run(&mut st, [tone(4_800), tone(4_800)]);
            for k in 4_801..9_600 {
                let y = run(&mut st, [tone(k), tone(k)]);

                assert!(
                    y.iter().zip(last).all(|(a, b)| (a - b).abs() < 0.03),
                    "{from:?} to {to:?}: {last:?} {y:?} at {k}"
                );

                let [l, r] = st.gains;
                assert!(
                    (l * l + r * r - 2.0).abs() < 1e-5,
                    "{from:?} to {to:?}: {:?} at {k}",
                    st.gains
                );
                last = y;
            }
            let (mix, mono, pan) = st.targets();
            assert_eq!(
                (st.mix, st.mono, st.pan, st.gains, st.crossfeed),
                (mix, mono, pan, balance_gains(pan), to.crossfeed),
                "{from:?} to {to:?}"
            );
            assert_eq!(st.boosts(), mix > 0.0 || pan != 0.0, "{from:?} to {to:?}");
        }
    }
}

#[test]
fn a_broken_sample_doesnt_stick() {
    let (mut st, _) = stereo(Settings {
        crossfeed: Crossfeed::Medium,
        ..Default::default()
    });
    assert_eq!(run(&mut st, [f32::NAN, 0.25])[1], 0.25);
    assert!(
        noise()
            .take(1_000)
            .all(|x| run(&mut st, x).iter().all(|s| s.is_finite()))
    );
}

#[test]
fn silence_after_a_sound_doesnt_ring_down_into_denormals() {
    let (mut st, _) = stereo(Settings {
        crossfeed: Crossfeed::Strong,
        ..Default::default()
    });
    run(&mut st, [1.0, -1.0]);
    (0..48_000).for_each(|_| _ = run(&mut st, [0.0, 0.0]));
    let d = st.delays;
    assert!(
        d.lo.iter().chain(&d.hi).all(|v| *v == 0.0 || v.is_normal()),
        "{:?} {:?}",
        d.lo,
        d.hi
    );
}

#[test]
fn a_mono_device_is_left_alone() {
    let (mut st, _) = stereo(Settings {
        mono: true,
        balance: 50,
        crossfeed: Crossfeed::Strong,
    });
    let mut f = [0.7];
    st.process(&mut f);
    assert_eq!(f, [0.7]);
}
