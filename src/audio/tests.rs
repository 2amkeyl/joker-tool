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
        listed.contains(&"alsa:pipewire".to_owned()) && !listed.contains(&"alsa:pulse".to_owned()),
        "{listed:?}"
    );
    assert_eq!(listed.len(), 5);

    let no_pipewire = |list: Vec<OutputDevice>| {
        list.into_iter()
            .filter(|d| d.id != "alsa:pipewire")
            .collect::<Vec<_>>()
    };
    assert!(offered_ids(on_card(no_pipewire(alsa_listing()))).contains(&"alsa:pulse".to_owned()));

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
    assert!((a * a + b * b - 1.0).abs() < 1e-4);
    assert!((a - 0.708).abs() < 1e-3);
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
    player.append(Meter::new(sine(), status.clone(), 0, fade_out.clone()).with_norm(norm.clone()));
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
