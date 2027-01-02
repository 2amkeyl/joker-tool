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
mod tests;
