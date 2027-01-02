use egui::{Rect, Sense, pos2, vec2};

use super::*;

pub(in crate::ui) fn song_times(app: &App, track: &crate::model::Track) -> (f32, f32) {
    let status = app.audio.status.clone();
    let total = status
        .duration()
        .map(|d| d.as_secs_f32())
        .or(track.duration.map(|d| d as f32))
        .unwrap_or(0.0);
    (
        app.seek_drag
            .unwrap_or(status.position_smooth().as_secs_f32())
            .min(total.max(0.0)),
        total,
    )
}

pub(in crate::ui) fn seek_line(
    app: &mut App,
    ui: &mut Ui,
    hit: Rect,
    id: egui::Id,
    (pos, total): (f32, f32),
    fill: Color32,
) -> egui::Response {
    let line_y = hit.center().y;
    let seek = ui.interact(hit, id, Sense::click_and_drag());
    let seek = if total > 0.0 {
        seek.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        seek
    };
    seek.widget_info(|| egui::WidgetInfo::slider(total > 0.0, pos as f64, crate::tr!("ui-seek")));
    app.seek_wheel.hover(&seek);
    let lit = theme::anim_bool(
        ui.ctx(),
        id.with("h"),
        seek.hovered() || seek.dragged(),
        0.15,
    );
    let thick = 3.0 + 2.0 * lit;
    let track_r = Rect::from_center_size(pos2(hit.center().x, line_y), vec2(hit.width(), thick));
    ui.painter().rect_filled(
        track_r,
        thick / 2.0,
        theme::with_alpha(Color32::WHITE, 0.25),
    );
    let frac = if total > 0.0 { pos / total } else { 0.0 };
    let filled = Rect::from_min_size(track_r.min, vec2(track_r.width() * frac, thick));
    ui.painter().rect_filled(filled, thick / 2.0, fill);
    super::ab_loop::paint_loop(app, ui, track_r, total, pos, thick / 2.0, Color32::WHITE);
    super::ab_loop::loop_menu(app, ui, &seek, track_r, total, pos);
    if lit > 0.0 && total > 0.0 {
        ui.painter()
            .circle_filled(pos2(filled.right(), line_y), 6.5 * lit, fill);
        if let Some(p) = seek.hover_pos() {
            let t = ((p.x - track_r.left()) / track_r.width()).clamp(0.0, 1.0) * total;
            let g = widgets::time_galley(
                ui,
                &super::fmt_time(t as u32),
                theme::semibold(12.0),
                Color32::WHITE,
            );
            let tip = Rect::from_center_size(pos2(p.x, line_y - 22.0), g.size() + vec2(12.0, 6.0));
            ui.painter().rect_filled(tip, 6.0, theme::shade(0.75));
            ui.painter()
                .galley(tip.min + vec2(6.0, 3.0), g, Color32::WHITE);
        }
    }
    if total > 0.0
        && let Some(p) = seek.interact_pointer_pos()
    {
        let t = ((p.x - track_r.left()) / track_r.width()).clamp(0.0, 1.0) * total;

        if seek.dragged_by(egui::PointerButton::Primary) {
            app.seek_drag = Some(t);
        }
        if seek.drag_stopped_by(egui::PointerButton::Primary) || seek.clicked() {
            app.seek_drag = None;
            app.actions.push(Action::Seek(t));
        }
    }
    seek
}
