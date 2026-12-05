use egui::{
    Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, TouchPhase, vec2,
};

use crate::theme;

const DEAD_ZONE: f32 = 14.0;

const PROBE: f32 = 0.05;

const SPEED: f32 = 5.0;
const ACCEL: f32 = 0.04;
const MAX_SPEED: f32 = 6000.0;

const EASE: f32 = 0.08;

#[derive(Default)]
pub(super) struct Autoscroll {
    state: State,

    pointer: Pos2,

    swallow: u8,

    lost: u8,

    down: u8,

    swallow_esc: bool,

    paste: Option<Event>,

    click: Option<(Pos2, bool)>,

    checked: bool,

    restore: bool,

    restore_next: bool,

    wheeled: bool,

    gone: bool,
    speed: f32,

    last: Option<f64>,

    sent: f32,
    pub(super) smooth: bool,
}

#[derive(Default, Clone, Copy, PartialEq, Debug)]
enum State {
    #[default]
    Off,

    Probe {
        at: Pos2,
        up: bool,
        held: bool,
        moved: bool,
    },
    On {
        at: Pos2,
        held: bool,
        moved: bool,
    },
}

fn bit(button: PointerButton) -> u8 {
    1 << button as u8
}

fn speed(dy: f32) -> f32 {
    let past = (dy.abs() - DEAD_ZONE).max(0.0);
    ((SPEED * past + ACCEL * past * past).min(MAX_SPEED)).copysign(dy)
}

impl Autoscroll {
    pub(super) fn active(&self) -> bool {
        self.state != State::Off
    }

    pub(super) fn cancel(&mut self) {
        if self.active() {
            self.end();
        }
    }

    fn end(&mut self) {
        if matches!(
            self.state,
            State::Probe { held: true, .. } | State::On { held: true, .. }
        ) {
            self.swallow |= bit(PointerButton::Middle);
        }
        self.state = State::Off;
        self.paste = None;
        self.speed = 0.0;
        self.restore = true;
    }

    pub(super) fn filter(
        &mut self,
        events: &mut Vec<Event>,
        now: Option<f64>,
        predicted: f32,
    ) -> bool {
        let dt = match (now, self.last) {
            (Some(now), Some(last)) if now > last => (now - last) as f32,
            _ => predicted,
        }
        .clamp(0.001, 0.05);
        self.last = now;
        self.sent = 0.0;
        let mut out = Vec::with_capacity(events.len());
        let mut took_middle = false;
        self.wheeled = false;
        self.restore |= std::mem::take(&mut self.restore_next);
        if self.active() && !std::mem::take(&mut self.checked) {
            self.end();
        }
        self.restore_pointer(&mut out, false);
        for e in std::mem::take(events) {
            match e {
                Event::Key {
                    key: Key::Escape,
                    pressed,
                    ..
                } if self.swallow_esc => self.swallow_esc = pressed,

                Event::MouseWheel { .. } if self.active() => {}

                Event::PointerGone if self.active() => {
                    self.gone = true;
                    if matches!(
                        self.state,
                        State::Probe { held: false, .. } | State::On { held: false, .. }
                    ) {
                        self.end();
                    }
                }
                Event::PointerMoved(p) => {
                    self.pointer = p;
                    self.gone = false;
                    match &mut self.state {
                        State::Off => out.push(e),
                        State::Probe {
                            at,
                            held: true,
                            moved,
                            ..
                        }
                        | State::On {
                            at,
                            held: true,
                            moved,
                        } if p.distance(*at) > DEAD_ZONE => *moved = true,
                        _ => {}
                    }
                }
                Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    ..
                } => {
                    self.lost &= !bit(button);
                    if !self.active() {
                        self.swallow &= !bit(button);
                    }
                    if self.active() {
                        self.end();
                        self.swallow |= bit(button);
                        took_middle |= button == PointerButton::Middle;
                    } else if button == PointerButton::Middle
                        && self.down | (self.swallow & !self.lost) == 0
                    {
                        self.restore = false;
                        self.restore_next = false;
                        self.paste = None;
                        self.click = None;

                        self.checked = false;
                        out.push(Event::PointerMoved(pos));
                        self.pointer = pos;
                        self.state = State::Probe {
                            at: pos,
                            up: false,
                            held: true,
                            moved: false,
                        };
                        took_middle = true;
                    } else {
                        self.down |= bit(button);
                        out.push(e);
                    }
                }
                Event::PointerButton {
                    button,
                    pressed: false,
                    ..
                } => {
                    if self.swallow & bit(button) != 0 {
                        self.swallow &= !bit(button);
                        continue;
                    }
                    match &mut self.state {
                        State::Probe { held, .. } if button == PointerButton::Middle => {
                            *held = false
                        }

                        State::On {
                            held, moved: true, ..
                        } if *held && button == PointerButton::Middle => {
                            *held = false;
                            self.end();
                        }
                        State::On { held, .. } if button == PointerButton::Middle => *held = false,
                        State::Off => {
                            self.down &= !bit(button);
                            out.push(e);
                        }
                        _ => {}
                    }
                }

                Event::MiddleClickPaste { .. } if took_middle || self.active() => {
                    if matches!(self.state, State::Probe { up: false, .. }) {
                        self.paste = Some(e);
                    }
                }

                Event::Key {
                    key: Key::Escape,
                    pressed: true,
                    ..
                } if self.active() => {
                    self.end();
                    self.swallow_esc = true;
                }

                Event::WindowFocused(false) => {
                    self.down = 0;
                    self.swallow_esc = false;
                    if self.active() {
                        self.end();
                    }

                    self.lost = self.swallow;
                    out.push(e);
                }
                Event::MouseWheel { .. } => {
                    self.wheeled = true;
                    out.push(e);
                }
                Event::PointerGone => {
                    self.gone = true;
                    out.push(e);
                }
                _ => out.push(e),
            }
        }
        self.restore_pointer(&mut out, true);
        match self.state {
            State::Off => {}
            State::Probe { up, .. } => self.sent = if up { PROBE } else { -PROBE },
            State::On { at, .. } => {
                let target = speed(self.pointer.y - at.y);
                self.speed = if self.smooth {
                    self.speed + (target - self.speed) * (1.0 - (-dt / EASE).exp())
                } else {
                    target
                };

                self.sent = -self.speed * dt;
            }
        }

        let n = (self.sent.abs() / 7.5).ceil();
        for _ in 0..n as usize {
            out.push(Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0.0, self.sent / n),
                phase: TouchPhase::Move,
                modifiers: Modifiers::NONE,
                source: MouseWheelSource::Wheel,
            });
        }
        *events = out;
        match self.state {
            State::Off => false,
            State::Probe { .. } => true,
            State::On { .. } => self.speed.abs() > 0.5,
        }
    }

    fn restore_pointer(&mut self, out: &mut Vec<Event>, last: bool) {
        if !self.restore {
            return;
        }

        if let Some((at, released)) = self.click.take() {
            let button = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Middle,
                pressed,
                modifiers: Modifiers::NONE,
            };
            out.extend([Event::PointerMoved(at), button(true)]);
            if released {
                out.push(button(false));
            } else {
                self.down |= bit(PointerButton::Middle);
            }
        }
        if self.paste.is_some() && !last {
            return;
        }
        self.restore = false;
        if let Some(paste) = self.paste.take() {
            if let Event::MiddleClickPaste { pos, .. } = paste {
                out.push(Event::PointerMoved(pos));
            }
            out.push(paste);
            self.restore_next = true;
            return;
        }
        out.push(if self.gone {
            Event::PointerGone
        } else {
            Event::PointerMoved(self.pointer)
        });
    }

    pub(super) fn tell(&self, ctx: &egui::Context) {
        let ours = self.active();
        let probing = matches!(self.state, State::Probe { .. }) && !self.wheeled;
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::unique("autoscroll-probing"), probing);
            d.insert_temp(egui::Id::unique("autoscroll-ours"), ours);
        });
    }

    pub(super) fn after_frame(&mut self, ctx: &egui::Context) {
        self.checked = true;

        let os = |c: &egui::ViewportCommand| {
            matches!(
                c,
                egui::ViewportCommand::StartDrag | egui::ViewportCommand::BeginResize(_)
            )
        };
        if ctx.viewport(|v| v.commands.iter().any(os)) {
            self.down &= !bit(PointerButton::Primary);
        }

        let taken = self.sent != 0.0 && ctx.input(|i| i.smooth_scroll_delta.y.abs() < PROBE * 0.5);
        if let State::Probe {
            at,
            up,
            held,
            moved,
        } = self.state
        {
            self.state = match (taken, up) {
                (true, _) if !held && moved => {
                    self.restore = true;
                    self.paste = None;
                    State::Off
                }
                (true, _) => {
                    self.paste = None;
                    State::On { at, held, moved }
                }
                (false, false) => State::Probe {
                    at,
                    up: true,
                    held,
                    moved,
                },

                (false, true) => {
                    self.restore = true;
                    self.click = Some((at, !held));
                    State::Off
                }
            };
            ctx.request_repaint();
        }
        let State::On { at, .. } = self.state else {
            if self.restore {
                ctx.request_repaint();
            }
            return;
        };
        let dy = self.pointer.y - at.y;
        ctx.set_cursor_icon(if dy.abs() <= DEAD_ZONE {
            egui::CursorIcon::ResizeVertical
        } else if dy < 0.0 {
            egui::CursorIcon::ResizeNorth
        } else {
            egui::CursorIcon::ResizeSouth
        });
        paint_marker(ctx, at, dy);
    }

    #[cfg(test)]
    fn anchor(&self) -> Option<Pos2> {
        match self.state {
            State::Off => None,
            State::Probe { at, .. } | State::On { at, .. } => Some(at),
        }
    }
}

pub(super) fn probing(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(egui::Id::unique("autoscroll-probing")))
        .unwrap_or(false)
}

pub(super) fn wheel_y(ui: &egui::Ui) -> f32 {
    let ours = ui
        .ctx()
        .data(|d| d.get_temp(egui::Id::unique("autoscroll-ours")))
        .unwrap_or(false);
    if ours {
        0.0
    } else {
        ui.input(|i| i.smooth_scroll_delta.y)
    }
}

fn paint_marker(ctx: &egui::Context, at: Pos2, dy: f32) {
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::unique("autoscroll"),
    ));
    let fg = theme::text();
    painter.circle(
        at,
        15.0,
        theme::panel(0.92),
        egui::Stroke::new(1.0, theme::with_alpha(fg, 0.35)),
    );
    painter.circle_filled(at, 2.0, theme::with_alpha(fg, 0.8));
    for dir in [-1.0f32, 1.0] {
        let lit = dy * dir > DEAD_ZONE;
        let tip = at + vec2(0.0, 10.0 * dir);
        let base = at.y + 5.0 * dir;
        let arrow = vec![
            tip,
            egui::pos2(at.x - 4.5, base),
            egui::pos2(at.x + 4.5, base),
        ];
        painter.add(egui::Shape::convex_polygon(
            arrow,
            theme::with_alpha(fg, if lit { 1.0 } else { 0.55 }),
            egui::Stroke::NONE,
        ));
    }
}

#[cfg(test)]
mod tests {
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

    fn frame(
        a: &mut Autoscroll,
        ctx: &egui::Context,
        events: Vec<Event>,
        scrolls: bool,
    ) -> Vec<Event> {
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
}
