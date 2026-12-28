use super::*;

fn s(secs: u64) -> Duration {
    Duration::from_secs(secs)
}

#[test]
fn seeks_land_within_the_song() {
    let to = |ev, pos| seek_target(&ev, s(pos), s(200));
    assert_eq!(
        to(MediaControlEvent::SetPosition(MediaPosition(s(42))), 100),
        Some(s(42))
    );
    assert_eq!(
        to(MediaControlEvent::SetPosition(MediaPosition(s(500))), 100),
        Some(s(200))
    );
    assert_eq!(
        to(MediaControlEvent::Seek(SeekDirection::Forward), 100),
        Some(s(110))
    );
    assert_eq!(
        to(MediaControlEvent::Seek(SeekDirection::Backward), 5),
        Some(s(0))
    );
    assert_eq!(
        to(
            MediaControlEvent::SeekBy(SeekDirection::Forward, s(30)),
            195
        ),
        Some(s(200))
    );
    assert_eq!(
        to(
            MediaControlEvent::SeekBy(SeekDirection::Backward, s(30)),
            100
        ),
        Some(s(70))
    );
    assert_eq!(to(MediaControlEvent::Next, 100), None);
}

#[test]
fn repeat_maps_both_ways_onto_mpris_loop_status() {
    for (repeat, status) in [
        (Repeat::Off, LoopStatus::None),
        (Repeat::One, LoopStatus::Track),
        (Repeat::All, LoopStatus::Playlist),
    ] {
        assert!(loop_status(repeat) == status);
        assert!(repeat_from_os(status) == repeat);
    }

    for status in [LoopStatus::None, LoopStatus::Track, LoopStatus::Playlist] {
        assert_eq!(LoopStatus::from_name(status.as_str()), Some(status));
    }
    assert_eq!(LoopStatus::from_name("track"), None);
    assert_eq!(LoopStatus::from_name(""), None);
}

#[test]
fn volume_is_reported_once_it_settles() {
    let t = Instant::now();
    let ms = Duration::from_millis;
    assert_eq!(volume_wait(None, 0.5, t, t), Some(ms(500)));
    assert_eq!(volume_wait(Some(0.4), 0.5, t, t + ms(200)), Some(ms(300)));
    assert_eq!(
        volume_wait(Some(0.4), 0.5, t, t + s(1)),
        Some(Duration::ZERO)
    );
    assert_eq!(volume_wait(Some(0.5), 0.5, t, t), None);
}

#[test]
fn the_streams_length_fills_in_for_a_song_listed_without_one() {
    let ms = Duration::from_millis;
    assert!(takes_length(false, None, Some(ms(160_400))));
    assert!(takes_length(false, Some(s(158)), Some(ms(160_400))));
    assert!(!takes_length(false, Some(s(160)), Some(ms(160_400))));
    assert!(!takes_length(false, None, None));

    assert!(!takes_length(true, Some(s(181)), Some(s(300))));
}

#[test]
fn a_loading_song_keeps_its_start_and_new_metadata_resends() {
    let t = Instant::now();
    let started = Sent {
        playing: true,
        pos: s(0),
        at: t,
    };

    assert_eq!(
        due(Some(&started), false, true, true, s(180), t + s(2), true),
        None
    );
    assert_eq!(
        due(Some(&started), false, true, true, s(180), t + s(2), false),
        None
    );

    assert_eq!(
        due(Some(&started), true, true, true, s(180), t + s(2), true),
        Some(s(2))
    );
    assert_eq!(
        due(Some(&started), true, true, true, s(180), t + s(2), false),
        Some(s(0))
    );

    assert_eq!(
        due(Some(&started), true, true, false, s(1), t + s(2), true),
        Some(s(1))
    );
    assert_eq!(due(None, false, false, false, s(30), t, true), Some(s(30)));
}

#[test]
fn os_volume_is_kept_to_the_slider() {
    assert_eq!(volume_from_os(0.5), Some(0.5));
    assert_eq!(volume_from_os(1.7), Some(1.0));
    assert_eq!(volume_from_os(-0.2), Some(0.0));
    assert_eq!(volume_from_os(f64::NAN), None);
}

#[test]
fn position_is_sent_only_when_the_os_has_it_wrong() {
    let t = Instant::now();
    let playing = Sent {
        playing: true,
        pos: s(10),
        at: t,
    };
    let paused = Sent {
        playing: false,
        pos: s(10),
        at: t,
    };
    assert!(stale(None, true, s(0), t, true));

    assert!(!stale(Some(&playing), true, s(15), t + s(5), true));
    assert!(!stale(
        Some(&playing),
        true,
        Duration::from_millis(14_500),
        t + s(5),
        true
    ));

    assert!(stale(Some(&playing), true, s(60), t + s(5), true));
    assert!(stale(Some(&playing), true, s(10), t + s(5), true));

    assert!(!stale(Some(&paused), false, s(10), t + s(60), true));
    assert!(stale(Some(&paused), false, s(30), t + s(60), true));
    assert!(stale(Some(&paused), false, s(11), t, true));
    assert!(stale(
        Some(&paused),
        false,
        Duration::from_millis(9_500),
        t,
        true
    ));
    assert!(stale(Some(&paused), false, s(11), t, false));

    assert!(stale(Some(&paused), true, s(10), t, true));
    assert!(stale(Some(&playing), false, s(10), t, true));
}

#[test]
fn only_a_jump_in_the_position_is_seeked() {
    let t = Instant::now();
    let playing = Sent {
        playing: true,
        pos: s(10),
        at: t,
    };
    let paused = Sent {
        playing: false,
        pos: s(10),
        at: t,
    };

    assert!(!jumped(Some(&playing), false, s(15), t + s(5)));
    assert!(!jumped(
        Some(&playing),
        false,
        Duration::from_millis(15_500),
        t + s(5)
    ));
    assert!(!jumped(Some(&paused), false, s(10), t + s(60)));
    assert!(!jumped(Some(&playing), false, s(12), t + s(2)));

    assert!(jumped(Some(&playing), false, s(13), t + s(1)));
    assert!(jumped(Some(&playing), false, s(5), t + s(1)));
    assert!(jumped(Some(&playing), false, s(10), t + s(5)));
    assert!(jumped(Some(&paused), false, s(30), t + s(60)));

    assert!(!jumped(Some(&playing), true, s(0), t + s(1)));
    assert!(!jumped(None, false, s(30), t));
}

#[test]
fn position_is_sent_as_it_goes_where_the_os_keeps_it_still() {
    let t = Instant::now();
    let playing = Sent {
        playing: true,
        pos: s(10),
        at: t,
    };
    assert!(!stale(Some(&playing), true, s(15), t + s(5), false));
    assert!(stale(
        Some(&playing),
        true,
        Duration::from_millis(15_100),
        t + s(5),
        false
    ));

    assert!(stale(Some(&playing), true, s(60), t + s(1), false));
    assert_eq!(playing.shown(t + s(5), false), s(10));
    assert_eq!(playing.shown(t + s(5), true), s(15));
}
