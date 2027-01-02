use super::*;
use egui::{Modifiers, TouchPhase, pos2, vec2};

const BAR: Rect = Rect {
    min: pos2(0.0, 0.0),
    max: pos2(100.0, 10.0),
};
const IN: Option<Pos2> = Some(pos2(50.0, 5.0));

fn wheel(unit: MouseWheelUnit, y: f32) -> Event {
    Event::MouseWheel {
        unit,
        delta: vec2(0.0, y),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: MouseWheelSource::Unknown,
    }
}

fn notch(n: f32) -> Event {
    wheel(MouseWheelUnit::Line, n)
}

fn turn(w: &mut SeekWheel, mut events: Vec<Event>, time: f64, pos: f32) -> Option<f32> {
    w.over = Some(BAR);
    assert!(w.take(&mut events, time, IN, pos, 200.0));
    assert!(events.is_empty(), "{events:?}");
    w.target
}

#[test]
fn notches_seek_a_step_each_and_settle_once() {
    let mut w = SeekWheel::default();
    assert_eq!(turn(&mut w, vec![notch(1.0)], 1.0, 60.0), Some(65.0));

    assert_eq!(
        turn(&mut w, vec![notch(1.0), notch(1.0)], 1.1, 65.0),
        Some(75.0)
    );
    assert_eq!(turn(&mut w, vec![notch(-1.0)], 1.2, 75.0), Some(70.0));
    assert_eq!(w.settled(1.2 + SETTLE - 0.01), None);
    assert_eq!(w.wait(1.3), Some((SETTLE - 0.1) as f32));
    assert_eq!(w.settled(1.2 + SETTLE), Some(70.0));
    assert_eq!(w.settled(5.0), None);
}

#[test]
fn the_position_shown_waits_for_the_seek_to_land() {
    let mut w = SeekWheel::default();
    turn(&mut w, vec![notch(1.0)], 1.0, 60.0);
    assert_eq!(w.settled(2.0), Some(65.0));

    assert!(!w.landed(2.5, 60.0));
    assert_eq!(turn(&mut w, vec![notch(1.0)], 2.5, 65.0), Some(70.0));
    assert!(!w.landed(5.0, 60.0));
    assert_eq!(w.settled(5.0), Some(70.0));
    assert!(w.landed(5.1, 70.2));

    assert!(!w.landed(5.0 + HOLD - 0.01, 60.0));
    assert_eq!(w.wait(5.0 + HOLD - 0.5), Some(0.5));
    assert!(w.landed(5.0 + HOLD, 60.0));
}

#[test]
fn a_touchpad_seeks_in_proportion_past_its_drift() {
    let mut w = SeekWheel::default();

    assert_eq!(turn(&mut w, vec![notch(0.1)], 1.0, 60.0), None);
    assert_eq!(turn(&mut w, vec![notch(0.1)], 1.02, 60.0), Some(61.0));
    assert_eq!(turn(&mut w, vec![notch(0.1)], 1.04, 61.0), Some(61.5));

    let mut w = SeekWheel::default();
    let t = turn(
        &mut w,
        vec![wheel(MouseWheelUnit::Point, -2.0 * NOTCH_PT)],
        1.0,
        60.0,
    )
    .unwrap();
    assert!((t - 50.0).abs() < 1e-3, "{t}");
}

#[test]
fn drift_too_small_to_move_is_dropped() {
    let mut w = SeekWheel::default();
    assert_eq!(turn(&mut w, vec![notch(0.1)], 1.0, 60.0), None);
    assert!(w.wait(1.0).is_some());
    assert_eq!(w.settled(1.0 + SETTLE), None);
    assert_eq!(w.wait(1.0 + SETTLE), None);
    assert_eq!(turn(&mut w, vec![notch(0.1)], 5.0, 60.0), None);
}

#[test]
fn a_macos_coast_seeks_nothing_and_scrolls_nothing() {
    let mut w = SeekWheel::default();
    let coast = Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 40.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: MouseWheelSource::Momentum,
    };
    assert_eq!(turn(&mut w, vec![coast], 1.0, 60.0), None);
    assert_eq!(w.wait(1.0), None);
}

#[test]
fn it_stops_at_the_start_and_the_end() {
    let mut w = SeekWheel::default();
    assert_eq!(turn(&mut w, vec![notch(-3.0)], 1.0, 4.0), Some(0.0));
    let mut w = SeekWheel::default();

    assert_eq!(turn(&mut w, vec![notch(10.0)], 1.0, 190.0), Some(199.0));

    assert_eq!(turn(&mut w, vec![notch(-1.0)], 1.1, 199.0), Some(194.0));
}

#[test]
fn in_the_last_second_onward_goes_nowhere() {
    let mut w = SeekWheel::default();
    assert_eq!(turn(&mut w, vec![notch(1.0)], 1.0, 199.5), None);
    assert_eq!(w.wait(1.0 + SETTLE), None);
    assert_eq!(w.settled(1.0 + SETTLE), None);
    assert_eq!(turn(&mut w, vec![notch(-1.0)], 2.0, 199.5), Some(194.5));
}

#[test]
fn a_high_res_wheels_part_notches_dont_count_twice() {
    let mut w = SeekWheel::default();

    assert_eq!(
        turn(
            &mut w,
            vec![wheel(MouseWheelUnit::Point, 1.25), notch(1.0)],
            1.0,
            60.0
        ),
        Some(65.0)
    );
    assert_eq!(
        turn(&mut w, vec![wheel(MouseWheelUnit::Point, 1.25)], 1.1, 65.0),
        Some(65.0)
    );
}

#[test]
fn the_wheel_scrolls_on_elsewhere_or_without_a_length() {
    let mut w = SeekWheel::default();
    let mut events = vec![notch(1.0)];
    assert!(!w.take(&mut events, 1.0, IN, 60.0, 200.0));
    assert_eq!(events.len(), 1);

    w.over = Some(BAR);
    assert!(!w.take(&mut events, 1.0, IN, 0.0, 0.0));
    assert_eq!(events.len(), 1);

    assert_eq!(w.over, None);
}

#[test]
fn the_pointer_moving_off_the_bar_takes_the_wheel_with_it() {
    let mut w = SeekWheel {
        over: Some(BAR),
        ..SeekWheel::default()
    };
    let mut events = vec![
        notch(1.0),
        Event::PointerMoved(pos2(50.0, 40.0)),
        notch(1.0),
        Event::PointerGone,
        notch(1.0),
    ];
    assert!(w.take(&mut events, 1.0, IN, 60.0, 200.0));
    assert_eq!(events.len(), 4);
    assert_eq!(w.target, Some(65.0));

    let mut w = SeekWheel {
        over: Some(BAR),
        ..SeekWheel::default()
    };
    let mut events = vec![notch(1.0)];
    assert!(!w.take(&mut events, 1.0, Some(pos2(50.0, 40.0)), 60.0, 200.0));
}

#[test]
fn zooming_passes_through() {
    let mut w = SeekWheel {
        over: Some(BAR),
        ..SeekWheel::default()
    };
    let zoom = Event::MouseWheel {
        unit: MouseWheelUnit::Line,
        delta: vec2(0.0, 1.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::CTRL,
        source: MouseWheelSource::Wheel,
    };
    let mut events = vec![zoom.clone()];
    assert!(!w.take(&mut events, 1.0, IN, 60.0, 200.0));
    assert_eq!(events, vec![zoom]);
    assert_eq!(w.target, None);
}

#[test]
fn something_else_moving_the_bar_or_a_new_song_makes_it_stale() {
    let mut w = SeekWheel {
        song: Some("a".into()),
        ..SeekWheel::default()
    };
    assert!(!w.stale(None, Some("b")));
    turn(&mut w, vec![notch(1.0)], 1.0, 60.0);
    assert!(!w.stale(Some(65.0), Some("a")));

    assert!(w.stale(Some(30.0), Some("a")));
    assert!(w.stale(None, Some("a")));
    assert!(w.stale(Some(65.0), Some("b")));
}

#[test]
fn nothing_turned_sends_nothing_again() {
    let mut w = SeekWheel::default();
    turn(&mut w, vec![notch(1.0)], 1.0, 60.0);
    assert_eq!(w.settled(2.0), Some(65.0));

    let sideways = Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(30.0, 0.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: MouseWheelSource::Unknown,
    };
    assert_eq!(turn(&mut w, vec![sideways], 2.1, 65.0), Some(65.0));
    assert_eq!(turn(&mut w, vec![notch(0.1)], 2.2, 65.0), Some(65.0));
    assert_eq!(w.settled(3.0), None);

    assert_eq!(turn(&mut w, vec![notch(0.1)], 2.3, 65.0), Some(66.0));
    assert_eq!(w.settled(3.0), Some(66.0));

    assert_eq!(turn(&mut w, vec![notch(0.1)], 3.1, 66.0), Some(66.0));
    assert_eq!(turn(&mut w, vec![notch(0.1)], 4.1, 66.0), Some(66.0));
    assert_eq!(w.settled(5.0), None);
}

#[test]
fn an_arrow_key_seeks_a_step_at_once() {
    let mut w = SeekWheel::default();
    assert_eq!(w.key(false, false, 1.0, 60.0, 200.0), Some(65.0));

    assert_eq!(w.settled(2.0), None);
    assert!(w.landed(2.0, 65.1));
    w.reset();
    assert_eq!(w.key(true, false, 3.0, 65.0, 200.0), Some(60.0));
}

#[test]
fn a_held_arrow_key_seeks_once_it_rests() {
    let mut w = SeekWheel::default();
    assert_eq!(w.key(false, false, 1.0, 60.0, 200.0), Some(65.0));

    for (n, time) in [1.5, 1.53, 1.56].into_iter().enumerate() {
        assert_eq!(w.key(false, true, time, 60.0, 200.0), None);
        assert_eq!(w.target, Some(65.0 + 5.0 * (n + 1) as f32));
    }
    assert_eq!(w.settled(1.56 + SETTLE - 0.01), None);
    assert_eq!(w.settled(1.56 + SETTLE), Some(80.0));

    assert_eq!(w.key(true, false, 2.0, 60.0, 200.0), None);
    assert_eq!(w.key(true, false, 2.25, 60.0, 200.0), None);
    assert_eq!(w.settled(2.25 + SETTLE - 0.01), None);
    assert_eq!(w.settled(2.6), Some(70.0));
}

#[test]
fn arrow_keys_stop_at_the_start_and_short_of_the_end() {
    let mut w = SeekWheel::default();
    assert_eq!(w.key(true, false, 1.0, 3.0, 200.0), Some(0.0));
    let mut w = SeekWheel::default();
    assert_eq!(w.key(false, false, 1.0, 197.0, 200.0), Some(199.0));

    let mut w = SeekWheel::default();
    assert_eq!(w.key(true, false, 1.0, 0.0, 200.0), None);
    assert_eq!(w.key(false, false, 1.0, 199.5, 200.0), None);
    assert_eq!(w.wait(1.0), None);

    let mut w = SeekWheel::default();
    assert_eq!(w.key(false, false, 1.0, 190.0, 200.0), Some(195.0));
    assert_eq!(w.key(false, true, 1.5, 190.0, 200.0), None);
    assert_eq!(w.key(false, true, 1.53, 190.0, 200.0), None);
    assert_eq!(w.target, Some(199.0));
    assert_eq!(w.settled(2.0), Some(199.0));
    assert_eq!(w.key(false, true, 2.1, 195.0, 200.0), None);
    assert_eq!(w.settled(3.0), None);
}

#[test]
fn arrow_keys_do_nothing_without_a_length() {
    let mut w = SeekWheel::default();
    assert_eq!(w.key(false, false, 1.0, 0.0, 0.0), None);
    assert_eq!(w.target, None);
    assert_eq!(w.wait(1.0), None);
}

#[test]
fn past_the_end_a_seek_sent_there_isnt_sent_again() {
    let mut w = SeekWheel::default();
    turn(&mut w, vec![notch(3.0)], 1.0, 190.0);
    assert_eq!(w.settled(2.0), Some(199.0));
    assert_eq!(turn(&mut w, vec![notch(1.0)], 2.1, 199.0), Some(199.0));
    assert_eq!(w.settled(3.0), None);
}
