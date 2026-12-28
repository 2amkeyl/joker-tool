use super::*;

fn press(button: PointerButton, pressed: bool, pos: Pos2) -> Event {
    Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn wheel_sum(events: &[Event]) -> f32 {
    events
        .iter()
        .map(|e| {
            if let Event::MouseWheel { delta, .. } = e {
                delta.y
            } else {
                0.0
            }
        })
        .sum()
}

fn frame(a: &mut Autoscroll, ctx: &egui::Context, events: Vec<Event>, scrolls: bool) -> Vec<Event> {
    let mut events = events;
    a.filter(&mut events, None, 1.0 / 60.0);
    let raw = egui::RawInput {
        events: events.clone(),
        ..Default::default()
    };
    ctx.run_pass(raw, |ctx| {
        if scrolls {
            ctx.input_mut(|i| i.smooth_scroll_delta.y = 0.0);
        }
        a.after_frame(ctx);
    })
    .textures_delta
    .clear();
    events
}

const AT: Pos2 = egui::pos2(300.0, 300.0);

#[test]
fn a_middle_click_over_a_page_that_scrolls_starts_it_out_of_egui_sight() {
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    let seen = frame(
        &mut a,
        &ctx,
        vec![
            Event::PointerMoved(AT),
            press(PointerButton::Middle, true, AT),
        ],
        true,
    );
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, Event::PointerButton { .. }))
    );
    assert_eq!(a.anchor(), Some(AT));
    assert!(matches!(a.state, State::On { .. }));
    let seen = frame(
        &mut a,
        &ctx,
        vec![press(PointerButton::Middle, false, AT)],
        true,
    );
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, Event::PointerButton { .. }))
    );

    assert!(a.active());
}

#[test]
fn over_something_that_doesnt_scroll_it_asks_both_ways_then_lets_go() {
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    frame(
        &mut a,
        &ctx,
        vec![press(PointerButton::Middle, true, AT)],
        false,
    );
    assert!(matches!(a.state, State::Probe { up: true, .. }));
    frame(&mut a, &ctx, vec![], false);
    assert!(!a.active());

    let seen = frame(
        &mut a,
        &ctx,
        vec![press(PointerButton::Middle, false, AT)],
        false,
    );
    let buttons: Vec<bool> = seen
        .iter()
        .filter_map(|e| {
            if let Event::PointerButton { pressed, .. } = e {
                Some(*pressed)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(buttons, [true, false], "{seen:?}");
    assert!(seen.iter().any(|e| matches!(e, Event::PointerMoved(_))));
}

#[test]
fn it_scrolls_faster_the_further_the_pointer_goes_and_not_near_the_marker() {
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    frame(
        &mut a,
        &ctx,
        vec![
            press(PointerButton::Middle, true, AT),
            press(PointerButton::Middle, false, AT),
        ],
        true,
    );
    let near = wheel_sum(&frame(
        &mut a,
        &ctx,
        vec![Event::PointerMoved(AT + vec2(0.0, DEAD_ZONE - 1.0))],
        true,
    ));
    let some = wheel_sum(&frame(
        &mut a,
        &ctx,
        vec![Event::PointerMoved(AT + vec2(0.0, 60.0))],
        true,
    ));
    let more = wheel_sum(&frame(
        &mut a,
        &ctx,
        vec![Event::PointerMoved(AT + vec2(0.0, 200.0))],
        true,
    ));
    let up = wheel_sum(&frame(
        &mut a,
        &ctx,
        vec![Event::PointerMoved(AT - vec2(0.0, 200.0))],
        true,
    ));
    assert_eq!(near, 0.0);

    assert!(some < 0.0 && more < some, "{some} {more}");
    assert!(up > 0.0);
}

#[test]
fn egui_keeps_the_pointer_on_the_marker_meanwhile() {
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    frame(
        &mut a,
        &ctx,
        vec![press(PointerButton::Middle, true, AT)],
        true,
    );
    let seen = frame(
        &mut a,
        &ctx,
        vec![Event::PointerMoved(AT + vec2(0.0, 100.0))],
        true,
    );
    assert!(!seen.iter().any(|e| matches!(e, Event::PointerMoved(_))));
}

#[test]
fn any_click_or_esc_ends_it_and_does_nothing_else() {
    let esc = Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };

    for (end, heard) in [
        (press(PointerButton::Primary, true, AT), 2),
        (press(PointerButton::Secondary, true, AT), 2),
        (press(PointerButton::Middle, true, AT), 2),
        (esc, 3),
    ] {
        let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
        frame(
            &mut a,
            &ctx,
            vec![
                press(PointerButton::Middle, true, AT),
                press(PointerButton::Middle, false, AT),
            ],
            true,
        );
        let seen = frame(&mut a, &ctx, vec![end], true);
        assert!(!a.active());
        assert!(
            !seen
                .iter()
                .any(|e| matches!(e, Event::PointerButton { .. } | Event::Key { .. }))
        );

        let seen = frame(
            &mut a,
            &ctx,
            vec![
                press(PointerButton::Primary, false, AT),
                press(PointerButton::Secondary, false, AT),
                press(PointerButton::Middle, false, AT),
            ],
            true,
        );
        assert_eq!(
            seen.iter()
                .filter(|e| matches!(e, Event::PointerButton { .. }))
                .count(),
            heard
        );
    }
}

#[test]
fn letting_go_after_dragging_with_the_button_held_ends_it() {
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    frame(
        &mut a,
        &ctx,
        vec![press(PointerButton::Middle, true, AT)],
        true,
    );
    frame(
        &mut a,
        &ctx,
        vec![Event::PointerMoved(AT + vec2(0.0, 80.0))],
        true,
    );
    assert!(a.active());
    let seen = frame(
        &mut a,
        &ctx,
        vec![press(PointerButton::Middle, false, AT + vec2(0.0, 80.0))],
        true,
    );
    assert!(!a.active());
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, Event::PointerButton { .. }))
    );
}

#[test]
fn pressed_dragged_and_let_go_before_it_knew_ends_it() {
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());

    frame(
        &mut a,
        &ctx,
        vec![
            press(PointerButton::Middle, true, AT),
            Event::PointerMoved(AT + vec2(0.0, 80.0)),
            press(PointerButton::Middle, false, AT + vec2(0.0, 80.0)),
        ],
        false,
    );
    frame(&mut a, &ctx, vec![], true);
    assert!(!a.active());
}

#[test]
fn leaving_the_window_ends_it_unless_the_button_is_held() {
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    frame(
        &mut a,
        &ctx,
        vec![press(PointerButton::Middle, true, AT)],
        true,
    );
    frame(&mut a, &ctx, vec![Event::PointerGone], true);
    assert!(a.active());
    frame(
        &mut a,
        &ctx,
        vec![
            Event::PointerMoved(AT),
            press(PointerButton::Middle, false, AT),
        ],
        true,
    );
    assert!(a.active());
    let seen = frame(&mut a, &ctx, vec![Event::PointerGone], true);
    assert!(!a.active());
    assert!(seen.iter().any(|e| matches!(e, Event::PointerGone)));
}

#[test]
fn the_click_that_ended_it_still_down_keeps_it_from_starting_and_lets_go_unseen() {
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    frame(
        &mut a,
        &ctx,
        vec![
            press(PointerButton::Middle, true, AT),
            press(PointerButton::Middle, false, AT),
        ],
        true,
    );
    frame(
        &mut a,
        &ctx,
        vec![press(PointerButton::Primary, true, AT)],
        true,
    );
    frame(
        &mut a,
        &ctx,
        vec![press(PointerButton::Middle, true, AT)],
        true,
    );
    assert!(!a.active());
    let seen = frame(
        &mut a,
        &ctx,
        vec![
            press(PointerButton::Primary, false, AT),
            press(PointerButton::Middle, false, AT),
        ],
        true,
    );
    assert!(
        matches!(
            seen[..],
            [Event::PointerButton {
                button: PointerButton::Middle,
                pressed: false,
                ..
            }]
        ),
        "{seen:?}"
    );
}

#[test]
fn it_doesnt_start_while_another_button_is_down() {
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    let seen = frame(
        &mut a,
        &ctx,
        vec![
            press(PointerButton::Primary, true, AT),
            press(PointerButton::Middle, true, AT),
        ],
        true,
    );
    assert!(!a.active());
    assert_eq!(
        seen.iter()
            .filter(|e| matches!(e, Event::PointerButton { .. }))
            .count(),
        2
    );
    frame(
        &mut a,
        &ctx,
        vec![
            press(PointerButton::Primary, false, AT),
            press(PointerButton::Middle, false, AT),
        ],
        true,
    );
    frame(
        &mut a,
        &ctx,
        vec![press(PointerButton::Middle, true, AT)],
        true,
    );
    assert!(a.active());
}

#[test]
fn the_middle_press_it_takes_pastes_nothing() {
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    let paste = Event::MiddleClickPaste {
        pos: AT,
        text: "x".into(),
    };
    let seen = frame(
        &mut a,
        &ctx,
        vec![press(PointerButton::Middle, true, AT), paste.clone()],
        true,
    );
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, Event::MiddleClickPaste { .. }))
    );
    let seen = frame(
        &mut a,
        &ctx,
        vec![
            press(PointerButton::Middle, false, AT),
            press(PointerButton::Middle, true, AT),
            paste,
        ],
        true,
    );
    assert!(!a.active());
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, Event::MiddleClickPaste { .. }))
    );
}

#[test]
fn the_esc_that_ends_it_repeats_and_lets_go_unseen() {
    let key = |pressed, repeat| Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed,
        repeat,
        modifiers: Modifiers::NONE,
    };
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    frame(
        &mut a,
        &ctx,
        vec![
            press(PointerButton::Middle, true, AT),
            press(PointerButton::Middle, false, AT),
        ],
        true,
    );
    frame(&mut a, &ctx, vec![key(true, false)], true);
    let seen = frame(
        &mut a,
        &ctx,
        vec![key(true, false), key(true, false), key(false, false)],
        true,
    );
    assert!(!seen.iter().any(|e| matches!(e, Event::Key { .. })));

    let seen = frame(&mut a, &ctx, vec![key(true, false)], true);
    assert!(seen.iter().any(|e| matches!(e, Event::Key { .. })));
}

#[test]
fn a_wheel_glide_still_going_doesnt_pass_for_something_that_scrolls() {
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    let mut ev = vec![press(PointerButton::Middle, true, AT)];
    a.filter(&mut ev, None, 1.0 / 60.0);
    for _ in 0..2 {
        ctx.run_pass(egui::RawInput::default(), |ctx| {
            ctx.input_mut(|i| i.smooth_scroll_delta.y += 3.0);
            a.after_frame(ctx);
        })
        .textures_delta
        .clear();
        a.filter(&mut Vec::new(), None, 1.0 / 60.0);
    }
    assert!(!a.active());
}

#[test]
fn a_frame_that_never_checks_ends_it() {
    let mut a = Autoscroll::default();
    let mut ev = vec![
        press(PointerButton::Middle, true, AT),
        press(PointerButton::Middle, false, AT),
    ];
    a.filter(&mut ev, None, 1.0 / 60.0);

    let mut ev = Vec::new();
    assert!(!a.filter(&mut ev, None, 1.0 / 60.0));
    assert!(!a.active());
    assert_eq!(wheel_sum(&ev), 0.0);
}

#[test]
fn esc_while_the_middle_button_is_held_keeps_its_release_too() {
    let esc = Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    frame(
        &mut a,
        &ctx,
        vec![press(PointerButton::Middle, true, AT)],
        true,
    );
    frame(&mut a, &ctx, vec![esc], true);
    assert!(!a.active());
    let seen = frame(
        &mut a,
        &ctx,
        vec![
            press(PointerButton::Primary, true, AT),
            press(PointerButton::Middle, false, AT),
        ],
        true,
    );
    assert!(
        matches!(
            seen[..],
            [Event::PointerButton {
                button: PointerButton::Primary,
                pressed: true,
                ..
            }]
        ),
        "{seen:?}"
    );
}

#[test]
fn a_release_that_never_came_doesnt_take_the_next_click() {
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    frame(
        &mut a,
        &ctx,
        vec![
            press(PointerButton::Middle, true, AT),
            press(PointerButton::Middle, false, AT),
        ],
        true,
    );
    frame(
        &mut a,
        &ctx,
        vec![press(PointerButton::Primary, true, AT)],
        true,
    );

    let seen = frame(
        &mut a,
        &ctx,
        vec![
            press(PointerButton::Primary, true, AT),
            press(PointerButton::Primary, false, AT),
        ],
        true,
    );
    assert_eq!(
        seen.iter()
            .filter(|e| matches!(e, Event::PointerButton { .. }))
            .count(),
        2
    );
}

#[test]
fn where_nothing_scrolls_the_paste_goes_on_where_it_clicked() {
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    let paste = Event::MiddleClickPaste {
        pos: AT,
        text: "x".into(),
    };
    let away = AT + vec2(80.0, 0.0);
    frame(
        &mut a,
        &ctx,
        vec![press(PointerButton::Middle, true, AT), paste],
        false,
    );
    frame(&mut a, &ctx, vec![Event::PointerMoved(away)], false);
    assert!(!a.active());

    let seen = frame(&mut a, &ctx, vec![Event::PointerMoved(away)], false);
    assert!(
        matches!(seen[..], [Event::PointerMoved(_), Event::PointerButton { pressed: true, .. }, Event::PointerMoved(_), Event::PointerMoved(p), Event::MiddleClickPaste { .. }] if p == AT),
        "{seen:?}"
    );
    let seen = frame(&mut a, &ctx, vec![], false);
    assert!(
        matches!(seen[..], [Event::PointerMoved(p)] if p == away),
        "{seen:?}"
    );
}

#[test]
fn a_release_lost_to_another_window_doesnt_keep_it_from_starting() {
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    frame(
        &mut a,
        &ctx,
        vec![
            press(PointerButton::Middle, true, AT),
            press(PointerButton::Middle, false, AT),
        ],
        true,
    );
    frame(
        &mut a,
        &ctx,
        vec![
            press(PointerButton::Primary, true, AT),
            Event::WindowFocused(false),
        ],
        true,
    );
    frame(
        &mut a,
        &ctx,
        vec![
            Event::WindowFocused(true),
            press(PointerButton::Middle, true, AT),
        ],
        true,
    );
    assert!(a.active());
}

#[test]
fn a_window_drag_doesnt_keep_the_left_button_down() {
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    let mut ev = vec![press(PointerButton::Primary, true, AT)];
    a.filter(&mut ev, None, 1.0 / 60.0);
    ctx.run_pass(
        egui::RawInput {
            events: ev,
            ..Default::default()
        },
        |ctx| {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            a.after_frame(ctx);
        },
    )
    .textures_delta
    .clear();
    frame(
        &mut a,
        &ctx,
        vec![press(PointerButton::Middle, true, AT)],
        true,
    );
    assert!(a.active());
}

#[test]
fn a_release_that_comes_back_after_focus_still_stays_out() {
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    frame(
        &mut a,
        &ctx,
        vec![press(PointerButton::Middle, true, AT)],
        true,
    );
    frame(&mut a, &ctx, vec![Event::WindowFocused(false)], true);
    assert!(!a.active());
    let seen = frame(
        &mut a,
        &ctx,
        vec![
            Event::WindowFocused(true),
            press(PointerButton::Primary, true, AT),
            press(PointerButton::Middle, false, AT),
        ],
        true,
    );
    assert!(
        !seen.iter().any(|e| matches!(
            e,
            Event::PointerButton {
                button: PointerButton::Middle,
                ..
            }
        )),
        "{seen:?}"
    );
}

#[test]
fn the_esc_held_since_it_ended_doesnt_end_the_next() {
    let esc = Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    frame(
        &mut a,
        &ctx,
        vec![
            press(PointerButton::Middle, true, AT),
            press(PointerButton::Middle, false, AT),
        ],
        true,
    );
    frame(&mut a, &ctx, vec![esc.clone()], true);
    frame(
        &mut a,
        &ctx,
        vec![
            press(PointerButton::Middle, true, AT),
            press(PointerButton::Middle, false, AT),
        ],
        true,
    );
    frame(&mut a, &ctx, vec![esc], true);
    assert!(a.active());
}

#[test]
fn a_wheel_with_the_press_is_more_than_the_nudge() {
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    let wheel = Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 40.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: MouseWheelSource::Wheel,
    };
    let mut ev = vec![wheel, press(PointerButton::Middle, true, AT)];
    a.filter(&mut ev, None, 1.0 / 60.0);
    a.tell(&ctx);
    assert!(!probing(&ctx));
    let mut ev = Vec::new();
    a.checked = true;
    a.filter(&mut ev, None, 1.0 / 60.0);
    a.tell(&ctx);
    assert!(probing(&ctx));
}

#[test]
fn another_page_ends_it() {
    let mut a = Autoscroll {
        state: State::On {
            at: AT,
            held: true,
            moved: false,
        },
        ..Autoscroll::default()
    };
    a.cancel();
    assert!(!a.active());

    let mut ev = vec![press(PointerButton::Middle, false, AT)];
    a.filter(&mut ev, None, 1.0 / 60.0);
    assert!(!ev.iter().any(|e| matches!(e, Event::PointerButton { .. })));
}

#[test]
fn the_volume_hears_none_of_its_scroll() {
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    let ours = |ctx: &egui::Context| {
        ctx.data(|d| d.get_temp::<bool>(egui::Id::unique("autoscroll-ours")))
            .unwrap_or(false)
    };
    let mut ev = vec![press(PointerButton::Middle, true, AT)];
    a.filter(&mut ev, None, 1.0 / 60.0);
    a.tell(&ctx);
    assert!(ours(&ctx));
    a.state = State::On {
        at: AT,
        held: true,
        moved: false,
    };
    a.checked = true;
    a.filter(&mut Vec::new(), None, 1.0 / 60.0);
    a.tell(&ctx);
    assert!(ours(&ctx) && !probing(&ctx));
    a.state = State::Off;
    a.filter(&mut Vec::new(), None, 1.0 / 60.0);
    a.tell(&ctx);
    assert!(!ours(&ctx));
}

#[test]
fn the_wheel_waits_while_it_is_on() {
    let (mut a, ctx) = (Autoscroll::default(), egui::Context::default());
    frame(
        &mut a,
        &ctx,
        vec![
            press(PointerButton::Middle, true, AT),
            press(PointerButton::Middle, false, AT),
        ],
        true,
    );
    let wheel = Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 40.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: MouseWheelSource::Wheel,
    };
    let seen = frame(&mut a, &ctx, vec![wheel], true);
    assert_eq!(wheel_sum(&seen), 0.0);
}

#[test]
fn smooth_scrolling_eases_into_the_speed_and_off_jumps_to_it() {
    let run = |smooth: bool| {
        let (mut a, ctx) = (
            Autoscroll {
                smooth,
                ..Default::default()
            },
            egui::Context::default(),
        );
        frame(
            &mut a,
            &ctx,
            vec![
                press(PointerButton::Middle, true, AT),
                press(PointerButton::Middle, false, AT),
            ],
            true,
        );
        wheel_sum(&frame(
            &mut a,
            &ctx,
            vec![Event::PointerMoved(AT + vec2(0.0, 100.0))],
            true,
        ))
    };
    assert!(run(true).abs() < run(false).abs());
    assert!((run(false) + speed(100.0) / 60.0).abs() < 0.01);
}
