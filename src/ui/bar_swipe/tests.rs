use super::*;
use egui::{TouchDeviceId, TouchId, pos2};

const BAR: Rect = Rect {
    min: pos2(0.0, 500.0),
    max: pos2(800.0, 580.0),
};

fn touch(phase: TouchPhase, x: f32, y: f32) -> Event {
    Event::Touch {
        device_id: TouchDeviceId(1),
        id: TouchId(1),
        phase,
        pos: pos2(x, y),
        force: None,
    }
}

fn swipe(s: &mut Swipe, (x, y): (f32, f32), (dx, dy): (f32, f32), secs: f64) -> Option<bool> {
    let mut out = s.feed(&[touch(TouchPhase::Start, x, y)], BAR, 0.0, false);
    out = out.or(s.feed(
        &[touch(TouchPhase::Move, x + dx / 2.0, y + dy / 2.0)],
        BAR,
        secs / 2.0,
        false,
    ));
    out.or(s.feed(&[touch(TouchPhase::End, x + dx, y + dy)], BAR, secs, false))
}

#[test]
fn up_opens_and_down_closes() {
    let mut s = Swipe::default();
    assert_eq!(swipe(&mut s, (300.0, 540.0), (5.0, -80.0), 0.2), Some(true));
    assert_eq!(
        swipe(&mut s, (300.0, 520.0), (-5.0, 60.0), 0.2),
        Some(false)
    );
}

#[test]
fn a_tap_a_sideways_drag_or_a_slow_one_is_not_a_swipe() {
    let mut s = Swipe::default();
    assert_eq!(swipe(&mut s, (300.0, 540.0), (2.0, -3.0), 0.1), None);
    assert_eq!(swipe(&mut s, (300.0, 540.0), (120.0, -50.0), 0.2), None);
    assert_eq!(swipe(&mut s, (300.0, 540.0), (0.0, -30.0), 0.2), None);
    assert_eq!(swipe(&mut s, (300.0, 540.0), (0.0, -100.0), 1.5), None);
}

#[test]
fn only_from_the_bar() {
    let mut s = Swipe::default();
    assert_eq!(swipe(&mut s, (300.0, 300.0), (0.0, -100.0), 0.2), None);

    assert_eq!(
        swipe(&mut s, (300.0, 560.0), (0.0, -150.0), 0.2),
        Some(true)
    );
}

#[test]
fn a_drag_on_the_seek_line_or_volume_is_theirs() {
    let mut s = Swipe::default();
    s.feed(&[touch(TouchPhase::Start, 300.0, 505.0)], BAR, 0.0, false);
    s.feed(&[touch(TouchPhase::Move, 300.0, 470.0)], BAR, 0.1, true);
    assert_eq!(
        s.feed(&[touch(TouchPhase::End, 300.0, 420.0)], BAR, 0.2, false),
        None
    );

    assert_eq!(swipe(&mut s, (300.0, 540.0), (0.0, -80.0), 0.2), Some(true));
}

#[test]
fn a_flick_something_took_as_the_finger_landed_is_theirs() {
    let mut s = Swipe::default();

    s.feed(&[touch(TouchPhase::Start, 300.0, 520.0)], BAR, 0.0, true);
    assert_eq!(
        s.feed(&[touch(TouchPhase::End, 300.0, 600.0)], BAR, 0.05, false),
        None
    );
    assert_eq!(swipe(&mut s, (300.0, 520.0), (0.0, 80.0), 0.2), Some(false));
}

#[test]
fn a_mouse_sends_no_touches_so_never_swipes() {
    let mut s = Swipe::default();
    let mouse = [
        Event::PointerMoved(pos2(300.0, 540.0)),
        Event::PointerMoved(pos2(300.0, 400.0)),
    ];
    assert_eq!(s.feed(&mouse, BAR, 0.1, false), None);
    assert!(s.start.is_none());
}

#[test]
fn a_cancelled_touch_is_not_a_swipe() {
    let mut s = Swipe::default();
    s.feed(&[touch(TouchPhase::Start, 300.0, 540.0)], BAR, 0.0, false);
    s.feed(&[touch(TouchPhase::Cancel, 300.0, 460.0)], BAR, 0.1, false);
    assert_eq!(
        s.feed(&[touch(TouchPhase::End, 300.0, 440.0)], BAR, 0.2, false),
        None
    );
}
