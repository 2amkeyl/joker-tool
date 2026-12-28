use egui::{Event, Modifiers, MouseWheelSource, MouseWheelUnit, TouchPhase, Vec2};

pub(super) const NOTCH_PX: f32 = 70.0;

const GLIDE: f32 = 0.06;

const COAST: f32 = 0.25;

const SPEED_WINDOW: f64 = 0.15;

pub(super) const TOUCHPAD_SCALE: f32 = 2.5;

const MAX_SPEED: f32 = 6000.0 * TOUCHPAD_SCALE;

pub(super) const PAUSE: f64 = 0.15;

pub(super) struct Glide {
    pending: Vec2,
    tau: f32,
    mods: Modifiers,
    coasting: bool,
    swipe: Vec<(f64, f32, Vec2)>,
    last_time: f64,
    wheel_spin: bool,
    last_scroll: f64,
    kinetic: bool,
    last_part: f64,
    pub(super) smooth: bool,
}

impl Default for Glide {
    fn default() -> Self {
        Self {
            pending: Vec2::ZERO,
            tau: GLIDE,
            mods: Modifiers::NONE,
            coasting: false,
            swipe: Vec::new(),
            last_time: f64::NEG_INFINITY,
            wheel_spin: false,
            last_scroll: f64::NEG_INFINITY,
            kinetic: true,
            last_part: f64::NEG_INFINITY,
            smooth: true,
        }
    }
}

impl Glide {
    pub(super) fn filter(
        &mut self,
        events: &mut Vec<Event>,
        time: f64,
        predicted_dt: f32,
        viewport_h: f32,
    ) -> bool {
        let gap = ((time - self.last_time) as f32).clamp(0.001, SPEED_WINDOW as f32);
        let first_gap = gap.min(predicted_dt.max(0.001));
        self.last_time = time;

        let notched = events.iter().any(|e| {
            matches!(e, Event::MouseWheel { unit: MouseWheelUnit::Line | MouseWheelUnit::Page, modifiers, .. }
                if !(modifiers.command || modifiers.ctrl))
        });

        if events.iter().any(|e| {
                matches!(e, Event::MouseWheel { unit: MouseWheelUnit::Line, delta, modifiers, .. }
                    if !(modifiers.command || modifiers.ctrl) && (delta.x.fract() != 0.0 || delta.y.fract() != 0.0))
            })
        {
            self.last_part = time;
        }

        let mut at_once: Vec<(Vec2, Modifiers)> = Vec::new();
        for e in std::mem::take(events) {
            let Event::MouseWheel {
                unit,
                delta,
                phase,
                modifiers,
                source,
            } = e
            else {
                if matches!(
                    e,
                    Event::PointerButton { pressed: true, .. } | Event::Key { pressed: true, .. }
                ) {
                    self.stop_coast();
                }
                events.push(e);
                continue;
            };
            if modifiers.command || modifiers.ctrl {
                self.stop_coast();
                events.push(e);
                continue;
            }
            let new_scroll = time - self.last_scroll > PAUSE || phase == TouchPhase::Start;
            self.wheel_spin = notched || (self.wheel_spin && !new_scroll);
            self.last_scroll = time;
            let px = match unit {
                MouseWheelUnit::Line => delta * NOTCH_PX,
                MouseWheelUnit::Page => delta * viewport_h * 0.8,
                MouseWheelUnit::Point if !self.kinetic => {
                    events.push(e);
                    continue;
                }

                MouseWheelUnit::Point if self.wheel_spin => {
                    match phase {
                        TouchPhase::End => {}
                        TouchPhase::Start => {
                            events.push(e);
                            events.push(Event::MouseWheel {
                                unit,
                                delta,
                                phase: TouchPhase::Move,
                                modifiers,
                                source,
                            });
                        }
                        _ => events.push(e),
                    }
                    continue;
                }
                MouseWheelUnit::Point => {
                    let delta = delta * TOUCHPAD_SCALE;
                    let e = Event::MouseWheel {
                        unit,
                        delta,
                        phase,
                        modifiers,
                        source,
                    };
                    match phase {
                        TouchPhase::Start => {
                            self.stop_coast();
                            self.swipe.clear();
                            self.swipe.push((time, first_gap, delta));
                            events.push(e);
                            events.push(Event::MouseWheel {
                                unit,
                                delta,
                                phase: TouchPhase::Move,
                                modifiers,
                                source,
                            });
                        }
                        TouchPhase::Move => {
                            self.swipe.retain(|(t, ..)| *t > time - SPEED_WINDOW);
                            let gap = if self.swipe.is_empty() {
                                self.stop_coast();
                                events.push(Event::MouseWheel {
                                    unit,
                                    delta: Vec2::ZERO,
                                    phase: TouchPhase::Start,
                                    modifiers,
                                    source,
                                });
                                first_gap
                            } else {
                                gap
                            };
                            self.swipe.push((time, gap, delta));
                            events.push(e);
                        }

                        TouchPhase::End => {
                            let coast = delta + lift_off_speed(&self.swipe, time) * COAST;
                            if coast.length() >= 0.5 {
                                self.pending += coast;
                                self.tau = COAST;
                                self.coasting = true;
                                self.mods = modifiers;
                            }
                            self.swipe.clear();
                        }
                        TouchPhase::Cancel => {
                            self.swipe.clear();
                            events.push(e);
                        }
                    }
                    continue;
                }
            };

            self.stop_coast();
            self.swipe.clear();

            let part_line = unit == MouseWheelUnit::Line && time - self.last_part <= PAUSE;
            if self.pending.y * px.y < 0.0 || self.pending.x * px.x < 0.0 {
                self.pending = Vec2::ZERO;
            }
            if !self.smooth && !part_line {
                add(&mut at_once, px, modifiers);
                continue;
            }
            self.pending += px;
            self.tau = GLIDE;
            self.coasting = false;
            self.mods = modifiers;
        }

        for (delta, modifiers) in at_once {
            let n = ((delta.x.abs() + delta.y.abs()) / 7.5).ceil();
            for _ in 0..n as usize {
                events.push(Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: delta / n,
                    phase: TouchPhase::Move,
                    modifiers,
                    source: MouseWheelSource::Wheel,
                });
            }
        }
        if self.pending.length() < 0.5 {
            self.coasting = false;
            self.pending = Vec2::ZERO;
            return false;
        }

        let dt = if self.coasting {
            gap.min(0.05)
        } else {
            predicted_dt.clamp(0.001, 0.05)
        };
        let step = self.pending * (1.0 - (-dt / self.tau).exp());
        self.pending -= step;
        events.push(Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: step,
            phase: TouchPhase::Move,
            modifiers: self.mods,
            source: MouseWheelSource::Wheel,
        });
        true
    }

    pub(super) fn stop(&mut self) {
        self.pending = Vec2::ZERO;
        self.coasting = false;
        self.swipe.clear();
    }

    pub(super) fn stop_coast(&mut self) {
        if self.coasting {
            self.pending = Vec2::ZERO;
            self.coasting = false;
        }
    }
}

fn add(at_once: &mut Vec<(Vec2, Modifiers)>, delta: Vec2, mods: Modifiers) {
    match at_once.last_mut() {
        Some((d, m)) if *m == mods => *d += delta,
        _ if delta != Vec2::ZERO => at_once.push((delta, mods)),
        _ => {}
    }
}

fn lift_off_speed(swipe: &[(f64, f32, Vec2)], time: f64) -> Vec2 {
    let Some(i) = swipe.iter().position(|(t, ..)| *t > time - SPEED_WINDOW) else {
        return Vec2::ZERO;
    };
    let (first, gap, _) = swipe[i];
    let speed =
        swipe[i..].iter().fold(Vec2::ZERO, |sum, (.., d)| sum + *d) / ((time - first) as f32 + gap);
    if speed.length() > MAX_SPEED {
        speed * (MAX_SPEED / speed.length())
    } else {
        speed
    }
}

#[cfg(test)]
mod tests;
