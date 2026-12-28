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
mod tests;
