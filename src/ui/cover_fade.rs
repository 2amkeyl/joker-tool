use egui::{Id, Ui};

use crate::model::Thumb;
use crate::theme;

const FADE_SECS: f64 = 0.5;
const LOAD_WAIT_SECS: f64 = 0.8;
const MAX_LAYERS: usize = 4;

#[derive(Clone)]
struct Layer {
    thumbs: Vec<Thumb>,
    added: f64,
    since: Option<f64>,
}

#[derive(Clone, Default)]
struct Layers {
    layers: Vec<Layer>,
    pass: u64,
}

pub(super) fn show(
    ui: &mut Ui,
    key: &str,
    thumbs: &[Thumb],
    ready: impl Fn(&egui::Context, &[Thumb]) -> bool,
    paint: impl Fn(&Ui, &[Thumb]),
) {
    let id = Id::unique(("cover-fade", key));
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    let pass = ctx.cumulative_pass_nr();
    let secs = (FADE_SECS / f64::from(theme::anim_speed())).max(1e-3);
    let mut state = ctx
        .data_mut(|d| d.remove_temp::<Layers>(id))
        .filter(|s| s.pass + 1 >= pass)
        .unwrap_or_default();
    state.pass = pass;

    if state.layers.last().is_none_or(|l| l.thumbs != thumbs) {
        let instant = state.layers.is_empty() || theme::anim_off();
        if instant {
            state.layers.clear();
        }
        state.layers.push(Layer {
            thumbs: thumbs.to_vec(),
            added: now,
            since: instant.then_some(f64::NEG_INFINITY),
        });
        if state.layers.len() > MAX_LAYERS {
            state.layers.remove(0);
        }
    }
    if let Some(top) = state.layers.last_mut()
        && top.since.is_none()
        && (now - top.added >= LOAD_WAIT_SECS || ready(&ctx, &top.thumbs))
    {
        top.since = Some(now);
    }

    let base = ui.opacity();
    let mut covered = 0;
    for (i, layer) in state.layers.iter().enumerate() {
        let alpha = match layer.since {
            _ if i == 0 => 1.0,
            None => 0.0,
            Some(t) => theme::ease_in_out(((now - t) / secs) as f32),
        };
        if alpha >= 1.0 {
            covered = i;
        }
        if alpha > 0.0 {
            ui.set_opacity(base * alpha);
            paint(ui, &layer.thumbs);
        }
    }
    ui.set_opacity(base);
    state.layers.drain(..covered);
    if state.layers.len() > 1 {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, state));
}
