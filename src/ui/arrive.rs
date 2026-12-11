use std::collections::HashMap;
use std::hash::Hash;

use egui::emath::TSTransform;
use egui::{Id, Rect, Shape, Ui, vec2};

use crate::theme;

const FADE: f64 = 0.86;
const STEP: f64 = 0.07;

const MAX_SEQ: usize = 14;

const SLOWEST: f64 = 1.5;

fn speed() -> f64 {
    let fast = f64::from(theme::anim_speed());
    (f64::from(theme::motion()) * fast).min(SLOWEST) / fast
}

#[derive(Clone, Default)]
struct Shown {
    page: f64,
    groups: HashMap<Id, f64>,
}

fn shown_id() -> Id {
    Id::unique("arrive-shown")
}

pub fn page(ctx: &egui::Context, changed: f64) {
    ctx.data_mut(|d| {
        let s = d.get_temp_mut_or_default::<Shown>(shown_id());
        if s.page != changed {
            *s = Shown {
                page: changed,
                groups: HashMap::new(),
            };
        }
    });
}

pub fn group(ui: &Ui, key: impl Hash + std::fmt::Debug) -> Option<f64> {
    if crate::theme::anim_off() {
        return None;
    }
    let id = Id::unique("arrive").with(key);
    let at = ui.ctx().data(|d| {
        d.get_temp::<Shown>(shown_id())
            .and_then(|s| s.groups.get(&id).copied())
    });
    if at.is_some() {
        return at;
    }
    let top = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width().max(1.0), 24.0));
    if !ui.is_rect_visible(top) {
        return None;
    }
    let now = ui.input(|i| i.time);
    ui.ctx().data_mut(|d| {
        d.get_temp_mut_or_default::<Shown>(shown_id())
            .groups
            .insert(id, now)
    });
    Some(now)
}

fn progress(since: f64, seq: usize, now: f64) -> f32 {
    let k = speed();
    let delay = seq.min(MAX_SEQ) as f64 * STEP * k;
    ((now - since - delay) / (FADE * k)).clamp(0.0, 1.0) as f32
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn ease_out_quint(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(5)
}

pub fn item<R>(
    ui: &mut Ui,
    since: Option<f64>,
    seq: usize,
    rise: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let Some(since) = since else { return add(ui) };
    let p = progress(since, seq, ui.input(|i| i.time));

    if p >= 1.0 {
        return add(ui);
    }
    ui.ctx().request_repaint();
    let layer = ui.layer_id();
    let start = ui.painter().add(Shape::Noop);
    let dy = rise * (1.0 - ease_out_quint(p));

    let (clip, opacity) = (ui.clip_rect(), ui.opacity());
    ui.set_clip_rect(clip.translate(vec2(0.0, -dy)));
    ui.multiply_opacity(smoothstep(0.0, 0.85, p));
    let out = add(ui);
    ui.set_clip_rect(clip);
    ui.set_opacity(opacity);
    if dy > 0.0 {
        ui.ctx().graphics_mut(|g| {
            let list = g.entry(layer);
            let end = list.next_idx();
            list.transform_range(start, end, TSTransform::from_translation(vec2(0.0, dy)));
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_start_one_after_another_and_stop_at_the_cap() {
        let k = speed();
        assert_eq!(progress(0.0, 0, 0.0), 0.0);
        assert!(progress(0.0, 0, STEP * k) > 0.0);
        assert_eq!(progress(0.0, 1, STEP * k), 0.0);
        assert_eq!(progress(0.0, 0, FADE * k), 1.0);

        assert_eq!(progress(0.0, 20, 1.0), progress(0.0, MAX_SEQ, 1.0));
    }

    #[test]
    fn a_wrapped_row_of_items_wraps_as_they_arrive_and_once_they_have() {
        let k = speed();
        for time in [0.1, FADE * k * 0.5, 10.0] {
            let ctx = egui::Context::default();
            let mut rects = Vec::new();
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 2000.0))),
                time: Some(time),
                ..Default::default()
            };
            ctx.run_ui(raw, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(20.0, 22.0);
                    for i in 0..12 {
                        rects.push(item(ui, Some(0.0), i, 16.0, |ui| {
                            ui.allocate_exact_size(vec2(180.0, 238.0), egui::Sense::click())
                                .0
                        }));
                    }
                });
            })
            .textures_delta
            .clear();
            assert!(
                rects.iter().all(|r| r.right() <= 600.0),
                "at {time}: past the edge: {rects:?}"
            );
            let rows = rects
                .iter()
                .map(|r| r.top() as i32)
                .collect::<std::collections::BTreeSet<_>>();
            assert_eq!(
                rows.len(),
                4,
                "at {time}: three to a row, four rows: {rects:?}"
            );
        }
    }

    #[test]
    fn a_press_as_it_arrives_clicks_once_it_has() {
        use egui::{Event, Modifiers, PointerButton, RawInput, pos2};
        let ctx = egui::Context::default();
        let button = std::cell::Cell::new(Rect::NOTHING);
        let clicked = std::cell::Cell::new(false);
        let frame = |time: f64, events: Vec<Event>| {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 300.0))),
                time: Some(time),
                events,
                ..Default::default()
            };
            ctx.run_ui(raw, |ui| {
                let r = item(ui, Some(0.0), 0, 20.0, |ui| ui.button("Open"));
                button.set(r.rect);
                clicked.set(clicked.get() || r.clicked());
            })
            .textures_delta
            .clear();
        };
        let k = speed();
        frame(0.0, vec![]);
        let at = button.get().center();
        let press = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };

        frame(FADE * k * 0.6, vec![Event::PointerMoved(at), press(true)]);
        frame(FADE * k * 0.6 + 0.1, vec![Event::PointerMoved(at)]);
        frame(FADE * k + 0.05, vec![press(false)]);
        frame(FADE * k + 0.1, vec![]);
        assert!(
            clicked.get(),
            "the press at {:?} was lost (button at {:?})",
            pos2(at.x, at.y),
            button.get()
        );
    }
}
