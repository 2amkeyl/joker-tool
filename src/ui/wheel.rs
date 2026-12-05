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
mod tests {
    use super::*;
    use egui::vec2;

    const FRAME: f32 = 1.0 / 60.0;

    fn wheel(unit: MouseWheelUnit, phase: TouchPhase, y: f32) -> Event {
        Event::MouseWheel {
            unit,
            delta: vec2(0.0, y),
            phase,
            modifiers: Modifiers::NONE,
            source: MouseWheelSource::Unknown,
        }
    }

    fn pad(phase: TouchPhase, y: f32) -> Event {
        wheel(MouseWheelUnit::Point, phase, y)
    }

    fn glide() -> Glide {
        let mut g = Glide {
            kinetic: true,
            ..Glide::default()
        };
        g.filter(&mut Vec::new(), 0.0, FRAME, 800.0);
        g
    }

    fn frame(g: &mut Glide, mut events: Vec<Event>, time: f64) -> f32 {
        g.filter(&mut events, time, FRAME, 800.0);
        events
            .iter()
            .map(|e| match e {
                Event::MouseWheel {
                    delta,
                    phase: TouchPhase::Move,
                    ..
                } => delta.y,
                _ => 0.0,
            })
            .sum()
    }

    fn settle(g: &mut Glide, mut time: f64) -> f32 {
        let mut total = 0.0;
        for _ in 0..600 {
            time += f64::from(FRAME);
            let mut events = Vec::new();
            if !g.filter(&mut events, time, FRAME, 800.0) {
                break;
            }
            total += events
                .iter()
                .map(|e| {
                    if let Event::MouseWheel { delta, .. } = e {
                        delta.y
                    } else {
                        0.0
                    }
                })
                .sum::<f32>();
        }
        total
    }

    #[test]
    fn a_wheel_notch_glides_its_whole_distance() {
        let mut g = glide();
        let first = frame(
            &mut g,
            vec![wheel(MouseWheelUnit::Line, TouchPhase::Move, -1.0)],
            1.0,
        );

        let share = NOTCH_PX * (1.0 - (-FRAME / GLIDE).exp());
        assert!((first + share).abs() < 0.01, "{first}");
        let total = first + settle(&mut g, 1.0);
        assert!((total + NOTCH_PX).abs() < 0.5, "{total}");
    }

    fn swipe(lift: f64) -> (f32, f32) {
        let mut g = glide();
        let mut t = 1.0;
        let mut touching = frame(&mut g, vec![pad(TouchPhase::Start, -20.0)], t);
        for _ in 0..5 {
            t += f64::from(FRAME);
            touching += frame(&mut g, vec![pad(TouchPhase::Move, -20.0)], t);
        }

        t += lift;
        let coast = frame(&mut g, vec![pad(TouchPhase::End, 0.0)], t);
        (touching, coast + settle(&mut g, t))
    }

    #[test]
    fn a_touchpad_swipe_scrolls_every_move_then_coasts() {
        let (touching, coast) = swipe(0.0);

        assert!(
            (touching + 120.0 * TOUCHPAD_SCALE).abs() < 0.5,
            "{touching}"
        );

        assert!(
            (coast + 1200.0 * TOUCHPAD_SCALE * COAST).abs() < 50.0,
            "{coast}"
        );
    }

    #[test]
    fn fingers_that_stop_before_lifting_dont_coast() {
        let (touching, coast) = swipe(0.5);
        assert!(
            (touching + 120.0 * TOUCHPAD_SCALE).abs() < 0.5,
            "{touching}"
        );
        assert_eq!(coast, 0.0);
    }

    #[test]
    fn a_swipe_held_up_by_a_slow_frame_coasts_at_its_real_speed() {
        let mut g = glide();
        let mut moved = frame(&mut g, vec![pad(TouchPhase::Start, -25.0)], 1.0);
        let rest = (0..5)
            .map(|_| pad(TouchPhase::Move, -25.0))
            .chain([pad(TouchPhase::End, 0.0)])
            .collect();
        moved += frame(&mut g, rest, 1.12);

        let coast = moved + settle(&mut g, 1.12) + 150.0 * TOUCHPAD_SCALE;
        let speed = 150.0 * TOUCHPAD_SCALE / (0.12 + FRAME);
        assert!((coast + speed * COAST).abs() < 50.0, "{coast}");
    }

    #[test]
    fn a_whole_swipe_in_one_frame_coasts_no_faster_than_a_hard_flick() {
        let mut g = glide();
        let swipe = [pad(TouchPhase::Start, -25.0)]
            .into_iter()
            .chain((0..5).map(|_| pad(TouchPhase::Move, -25.0)))
            .chain([pad(TouchPhase::End, 0.0)])
            .collect();
        let coast = frame(&mut g, swipe, 1.0) + 150.0 * TOUCHPAD_SCALE + settle(&mut g, 1.0);
        assert!((coast + MAX_SPEED * COAST).abs() < 50.0, "{coast}");
    }

    fn coasting() -> Glide {
        let mut g = glide();
        frame(&mut g, vec![pad(TouchPhase::Start, -20.0)], 0.05);
        frame(&mut g, vec![pad(TouchPhase::Move, -20.0)], 0.075);
        frame(&mut g, vec![pad(TouchPhase::End, 0.0)], 0.1);
        assert!(g.coasting && g.pending.y < -100.0, "{:?}", g.pending);
        g
    }

    #[test]
    fn touching_the_touchpad_stops_a_coast() {
        let mut g = coasting();
        assert_eq!(frame(&mut g, vec![pad(TouchPhase::Start, 0.0)], 0.15), 0.0);
        assert_eq!(settle(&mut g, 0.15), 0.0);

        let mut g = coasting();
        assert_eq!(frame(&mut g, vec![pad(TouchPhase::Move, 0.0)], 0.15), 0.0);
        assert_eq!(settle(&mut g, 0.15), 0.0);
    }

    #[test]
    fn a_click_or_a_key_press_stops_a_coast() {
        let click = Event::PointerButton {
            pos: egui::pos2(10.0, 10.0),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        };
        let key = Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        for e in [click, key] {
            let mut g = coasting();
            let mut out = vec![e.clone()];
            assert!(!g.filter(&mut out, 0.15, FRAME, 800.0));
            assert_eq!(out, vec![e]);
            assert_eq!(settle(&mut g, 0.15), 0.0);
        }

        let mut g = coasting();
        let release = Event::PointerButton {
            pos: egui::pos2(10.0, 10.0),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        };
        assert!(g.filter(&mut vec![release], 0.15, FRAME, 800.0));
    }

    #[test]
    fn a_click_or_a_key_press_leaves_a_wheel_glide_alone() {
        let mut g = glide();
        let first = frame(
            &mut g,
            vec![wheel(MouseWheelUnit::Line, TouchPhase::Move, -1.0)],
            1.0,
        );
        let key = Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let total = first
            + frame(&mut g, vec![key], 1.0 + f64::from(FRAME))
            + settle(&mut g, 1.0 + f64::from(FRAME));
        assert!((total + NOTCH_PX).abs() < 0.5, "{total}");
    }

    #[test]
    fn touching_the_touchpad_leaves_a_wheel_glide_alone() {
        let mut g = glide();
        let mut total = frame(
            &mut g,
            vec![wheel(MouseWheelUnit::Line, TouchPhase::Move, -1.0)],
            1.0,
        );
        let t = 1.0 + f64::from(FRAME);
        total += frame(&mut g, vec![pad(TouchPhase::Start, -10.0)], t);

        total += frame(&mut g, vec![pad(TouchPhase::End, 0.0)], t + 0.5);
        total += settle(&mut g, t + 0.5);
        assert!(
            (total + NOTCH_PX + 10.0 * TOUCHPAD_SCALE).abs() < 0.5,
            "{total}"
        );
    }

    #[test]
    fn a_swipe_without_a_start_starts_the_touch_for_egui() {
        let mut g = glide();
        let mut events = vec![pad(TouchPhase::Move, -5.0)];
        g.filter(&mut events, 1.0, FRAME, 800.0);
        let phases: Vec<_> = events
            .iter()
            .map(|e| {
                if let Event::MouseWheel { phase, .. } = e {
                    *phase
                } else {
                    unreachable!()
                }
            })
            .collect();
        assert_eq!(phases, [TouchPhase::Start, TouchPhase::Move]);

        let mut events = vec![pad(TouchPhase::Move, -5.0)];
        g.filter(&mut events, 1.0 + f64::from(FRAME), FRAME, 800.0);
        assert_eq!(events.len(), 1);
    }

    #[test]
    fn a_wheel_notch_stops_a_coast_and_glides_alone() {
        let mut g = coasting();
        let total = frame(
            &mut g,
            vec![wheel(MouseWheelUnit::Line, TouchPhase::Move, -1.0)],
            0.15,
        ) + settle(&mut g, 0.15);
        assert!((total + NOTCH_PX).abs() < 0.5, "{total}");
    }

    #[test]
    fn a_high_res_wheels_part_notches_scroll_unscaled() {
        let mut g = glide();

        let spin = vec![
            pad(TouchPhase::Move, -1.25),
            wheel(MouseWheelUnit::Line, TouchPhase::Move, -1.0),
        ];
        let mut out = spin.clone();
        g.filter(&mut out, 1.0, FRAME, 800.0);
        assert_eq!(out[0], spin[0]);
        let part = vec![pad(TouchPhase::Move, -1.25)];
        let mut out = part.clone();
        g.filter(&mut out, 1.1, FRAME, 800.0);
        assert_eq!(out[0], part[0]);

        settle(&mut g, 1.1);
        assert!(
            (frame(&mut g, vec![pad(TouchPhase::Move, -4.0)], 3.0) + 4.0 * TOUCHPAD_SCALE).abs()
                < 0.01
        );
    }

    #[test]
    fn a_high_res_wheels_first_part_notch_scrolls_too() {
        let mut g = glide();
        let spin = vec![
            pad(TouchPhase::Start, -1.25),
            wheel(MouseWheelUnit::Line, TouchPhase::Move, -1.0),
        ];
        let total = frame(&mut g, spin, 1.0) + settle(&mut g, 1.0);
        assert!((total + 1.25 + NOTCH_PX).abs() < 0.5, "{total}");
    }

    fn egui_scroll(g: &mut Glide, frames: Vec<(f64, Vec<Event>)>) -> Vec<f32> {
        let ctx = egui::Context::default();
        frames
            .into_iter()
            .map(|(time, mut events)| {
                g.filter(&mut events, time, FRAME, 800.0);
                let raw = egui::RawInput {
                    time: Some(time),
                    predicted_dt: FRAME,
                    events,
                    ..Default::default()
                };
                let mut scrolled = 0.0;
                ctx.run_pass(raw, |ctx| scrolled = ctx.input(|i| i.smooth_scroll_delta.y))
                    .textures_delta
                    .clear();
                scrolled
            })
            .collect()
    }

    #[test]
    fn a_swipe_that_pauses_scrolls_without_lag_when_it_goes_on() {
        let mut g = glide();
        let f = f64::from(FRAME);
        let s = egui_scroll(
            &mut g,
            vec![
                (1.0, vec![pad(TouchPhase::Start, -10.0)]),
                (1.0 + f, vec![pad(TouchPhase::Move, -10.0)]),
                (1.3, vec![pad(TouchPhase::Move, -10.0)]),
            ],
        );
        assert!((s[2] + 10.0 * TOUCHPAD_SCALE).abs() < 0.01, "{s:?}");
    }

    #[test]
    fn without_smoothing_a_notch_scrolls_its_whole_way_at_once() {
        let mut g = Glide {
            smooth: false,
            ..glide()
        };
        let notch = |y| wheel(MouseWheelUnit::Line, TouchPhase::Move, y);
        let s = egui_scroll(
            &mut g,
            vec![
                (1.0, vec![notch(-1.0)]),
                (1.0 + f64::from(FRAME), vec![]),
                (1.5, vec![notch(1.0), notch(1.0)]),
            ],
        );
        assert!(
            s.iter()
                .zip([-NOTCH_PX, 0.0, 2.0 * NOTCH_PX])
                .all(|(s, want)| (s - want).abs() < 0.01),
            "{s:?}"
        );
        assert!(!g.filter(&mut Vec::new(), 1.6, FRAME, 800.0));

        let part = vec![pad(TouchPhase::Move, -4.0), notch(-1.0)];
        let mut on = part.clone();
        glide().filter(&mut on, 3.0, FRAME, 800.0);
        let mut out = part;
        g.filter(&mut out, 3.0, FRAME, 800.0);
        assert_eq!(out[0], on[0]);

        let mut mac = Glide {
            kinetic: false,
            smooth: false,
            ..Glide::default()
        };
        let s = egui_scroll(
            &mut mac,
            vec![(1.0, vec![notch(-1.0), pad(TouchPhase::End, 0.0)])],
        );
        assert!((s[0] + NOTCH_PX).abs() < 0.01, "{s:?}");

        let shifted = |unit, x, y| Event::MouseWheel {
            unit,
            delta: vec2(x, y),
            phase: TouchPhase::Move,
            modifiers: Modifiers::SHIFT,
            source: MouseWheelSource::Unknown,
        };
        let mut out = vec![
            shifted(MouseWheelUnit::Point, 0.0, -5.0),
            notch(-1.0),
            shifted(MouseWheelUnit::Line, -1.0, -1.0),
        ];
        g.filter(&mut out, 4.0, FRAME, 800.0);
        let sum = |shift: bool| {
            out.iter().fold(Vec2::ZERO, |sum, e| match e {
                Event::MouseWheel {
                    delta, modifiers, ..
                } if modifiers.shift == shift => sum + *delta,
                _ => sum,
            })
        };
        assert!(
            (sum(true) - vec2(-NOTCH_PX, -5.0 - NOTCH_PX)).length() < 0.01
                && (sum(false) - vec2(0.0, -NOTCH_PX)).length() < 0.01,
            "{out:?}"
        );
        assert!(out.iter().all(|e| matches!(e, Event::MouseWheel { delta, .. } if delta.x.abs() + delta.y.abs() < 8.0)), "{out:?}");

        let mut g = Glide {
            smooth: false,
            ..glide()
        };
        assert!(
            (frame(&mut g, vec![pad(TouchPhase::Start, -20.0)], 1.0) + 20.0 * TOUCHPAD_SCALE).abs()
                < 0.01
        );
        frame(
            &mut g,
            vec![pad(TouchPhase::End, 0.0)],
            1.0 + f64::from(FRAME),
        );
        assert!(g.coasting);

        let lines = true;
        let mut g = Glide {
            smooth: false,
            ..glide()
        };
        assert_eq!(g.filter(&mut vec![notch(-0.3)], 1.0, FRAME, 800.0), lines);
        assert_eq!(
            g.filter(&mut vec![notch(-1.0)], 1.0 + f64::from(FRAME), FRAME, 800.0),
            lines
        );
        assert_eq!(
            g.filter(
                &mut vec![notch(1.0)],
                1.0 + 2.0 * f64::from(FRAME),
                FRAME,
                800.0
            ),
            lines
        );

        assert!(!lines || g.pending.y > 0.0, "{:?}", g.pending);

        if lines {
            let frames = |first: &[Event]| -> Vec<(f64, Vec<Event>)> {
                (0..30)
                    .map(|i| {
                        (
                            1.0 + f64::from(i) * f64::from(FRAME),
                            match i {
                                0 => first.to_vec(),
                                3 => vec![notch(1.0)],
                                _ => vec![],
                            },
                        )
                    })
                    .collect()
            };
            for first in [vec![notch(1.0), notch(0.3)], vec![notch(1.0 / 120.0)]] {
                let on = egui_scroll(&mut glide(), frames(&first));
                let off = egui_scroll(
                    &mut Glide {
                        smooth: false,
                        ..glide()
                    },
                    frames(&first),
                );
                assert!(
                    on.iter().zip(&off).all(|(a, b)| (a - b).abs() < 0.01),
                    "{on:?}\n{off:?}"
                );
            }
        }

        let run = |second: bool| {
            let mut g = glide();
            g.filter(&mut vec![notch(-1.0)], 1.0, FRAME, 800.0);
            g.smooth = false;
            let frames = (1..30)
                .map(|i| {
                    (
                        1.0 + f64::from(i) * f64::from(FRAME),
                        if i == 1 && second {
                            vec![notch(-1.0)]
                        } else {
                            vec![]
                        },
                    )
                })
                .collect();
            egui_scroll(&mut g, frames)
        };
        let (with, without) = (run(true), run(false));
        let added: Vec<f32> = with.iter().zip(&without).map(|(a, b)| a - b).collect();
        assert!(
            (added[0] + NOTCH_PX).abs() < 0.01 && added[1..].iter().all(|d| d.abs() < 0.01),
            "{added:?}"
        );
    }

    #[test]
    fn a_swipe_taken_for_the_wheels_keeps_its_last_moves() {
        let notch = (
            1.0,
            vec![wheel(MouseWheelUnit::Line, TouchPhase::Move, -1.0)],
        );
        let glide_alone = egui_scroll(&mut glide(), vec![notch.clone(), (1.05, vec![])]);
        let with_swipe = egui_scroll(
            &mut glide(),
            vec![
                notch,
                (
                    1.05,
                    vec![pad(TouchPhase::Move, -4.0), pad(TouchPhase::End, 0.0)],
                ),
            ],
        );
        assert!(
            (with_swipe[1] - glide_alone[1] + 4.0).abs() < 0.01,
            "{with_swipe:?} vs {glide_alone:?}"
        );
    }

    #[test]
    fn zooming_stops_a_coast_and_passes_untouched() {
        let mut g = coasting();
        let zoom = vec![Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: vec2(0.0, 1.0),
            phase: TouchPhase::Move,
            modifiers: Modifiers::CTRL,
            source: MouseWheelSource::Wheel,
        }];
        let mut out = zoom.clone();
        assert!(!g.filter(&mut out, 0.15, FRAME, 800.0));
        assert_eq!(out, zoom);
    }

    #[test]
    fn without_kinetic_touchpad_events_pass_untouched() {
        let mut g = Glide {
            kinetic: false,
            ..Glide::default()
        };
        let events = vec![
            pad(TouchPhase::Start, -5.0),
            pad(TouchPhase::Move, -5.0),
            pad(TouchPhase::End, 0.0),
        ];
        let mut out = events.clone();
        assert!(!g.filter(&mut out, 0.0, FRAME, 800.0));
        assert_eq!(out, events);
    }
}
