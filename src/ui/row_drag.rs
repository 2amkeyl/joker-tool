use egui::{Id, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};

use super::widgets::{paint_cover, row_height, text_at};
use crate::model::Track;
use crate::theme;

const SCROLL_EDGE: f32 = 56.0;

const SCROLL_SPEED: f32 = 900.0;

const SIDE_MARGIN: f32 = 40.0;

pub struct RowDrag {
    list: Id,
    from: usize,
    track: Track,
    seen: u64,
}

pub struct Dropped {
    pub from: usize,
    pub gap: usize,
    pub id: String,
}

#[derive(Clone, Copy)]
pub struct Rows {
    pub top: f32,
    pub first: usize,
    pub lowest: usize,
    pub end: usize,
    pub accent: egui::Color32,
    pub spaced: Option<(usize, f32)>,
}

impl Rows {
    fn gap_at(&self, y: f32, h: f32) -> usize {
        let y = match self.spaced {
            Some((after, px)) => {
                let edge = self.top + (after + 1).saturating_sub(self.first) as f32 * h;
                if y > edge + px { y - px } else { y.min(edge) }
            }
            None => y,
        };
        self.first
            + gap_at(
                y,
                self.top,
                h,
                self.lowest.saturating_sub(self.first),
                self.end.saturating_sub(self.first),
            )
    }

    fn gap_y(&self, g: usize, h: f32, spacing: f32) -> f32 {
        let extra = self
            .spaced
            .filter(|&(after, _)| g > after)
            .map_or(0.0, |(_, px)| px);
        self.top + (g - self.first) as f32 * h + extra - spacing / 2.0
    }
}

pub fn grip(ui: &mut Ui, drag: &mut Option<RowDrag>, list: Id, i: usize, t: &Track) {
    let id = list.with(("grip", i));
    let finger = finger(ui);
    let rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), row_height(ui)));

    if finger && ui.ctx().is_being_dragged(id) {
        super::widgets::shelf_drag(ui, &ui.interact(rect, id, Sense::DRAG), id.with("swipe"));
    } else if !finger {
        let grip = ui.interact(rect, id, Sense::DRAG);
        let held = drag.as_ref().is_some_and(|d| d.list == list && d.from == i);
        if grip.dragged_by(egui::PointerButton::Primary)
            && !held
            && ui.input(|input| input.pointer.is_decidedly_dragging())
        {
            *drag = Some(RowDrag {
                list,
                from: i,
                track: t.clone(),
                seen: ui.ctx().cumulative_frame_nr(),
            });
        }
    }

    if drag.as_ref().is_some_and(|d| d.list == list && d.from == i) {
        ui.multiply_opacity(0.35);
    }
}

fn finger(ui: &Ui) -> bool {
    ui.data(|d| d.get_temp::<bool>(finger_id()))
        .unwrap_or(false)
}

fn finger_id() -> Id {
    Id::unique("row-drag-finger")
}

pub fn note_pointer(ctx: &egui::Context, events: &[egui::Event]) {
    use egui::Event;
    let touched = events.iter().any(|e| matches!(e, Event::Touch { .. }));
    let pointed = events
        .iter()
        .any(|e| matches!(e, Event::PointerMoved(_) | Event::PointerButton { .. }));
    if touched || pointed {
        ctx.data_mut(|d| d.insert_temp(finger_id(), touched));
    }
}

pub fn feedback(ui: &mut Ui, drag: &mut Option<RowDrag>, list: Id, rows: Rows) -> Option<Dropped> {
    let (from, id) = keep(ui, drag, list)?;
    let (pos, down, dt) = ui.input(|i| {
        (
            i.pointer.latest_pos(),
            i.pointer.primary_down(),
            i.stable_dt,
        )
    });
    let clip = ui.clip_rect();
    let h = row_height(ui);
    let width = ui.max_rect().x_range();
    let over = pos.filter(|p| p.x >= width.min - SIDE_MARGIN && p.x <= width.max + SIDE_MARGIN);
    let gap = over.map(|p| rows.gap_at(p.y, h));
    let moves = gap.filter(|&g| g != from && g != from + 1);
    if !down {
        *drag = None;
        return moves.map(|gap| Dropped { from, gap, id });
    }
    if let Some(g) = moves {
        line(
            ui,
            rows.gap_y(g, h, ui.spacing().item_spacing.y),
            width,
            rows.accent,
        );
    }
    if let Some(p) = over {
        let speed = edge_speed(p.y, clip.top(), clip.bottom());
        if speed != 0.0 {
            ui.scroll_with_delta(Vec2::new(0.0, speed * dt));
        }
    }
    follow(ui, drag, pos, width.span());
    None
}

pub fn receive(
    ui: &Ui,
    drag: &mut Option<RowDrag>,
    list: Id,
    rows: Rows,
) -> Option<(usize, Track)> {
    if !live(ui, drag) || drag.as_ref().is_some_and(|d| d.list == list) {
        return None;
    }
    let (pos, down, dt) = ui.input(|i| {
        (
            i.pointer.latest_pos(),
            i.pointer.primary_down(),
            i.stable_dt,
        )
    });
    let clip = ui.clip_rect();
    let p = pos.filter(|p| clip.contains(*p))?;
    let h = row_height(ui);
    let gap = rows.gap_at(p.y, h);
    if !down {
        return drag.take().map(|d| (gap, d.track));
    }
    line(
        ui,
        rows.gap_y(gap, h, ui.spacing().item_spacing.y),
        ui.max_rect().x_range(),
        rows.accent,
    );
    let speed = edge_speed(p.y, clip.top(), clip.bottom());
    if speed != 0.0 {
        ui.scroll_with_delta(Vec2::new(0.0, speed * dt));
    }
    None
}

fn line(ui: &Ui, y: f32, width: egui::Rangef, accent: egui::Color32) {
    if ui.clip_rect().y_range().contains(y) {
        let line = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Debug,
            Id::unique("row-drag-line"),
        ));
        line.hline(width, y, egui::Stroke::new(2.0, accent));
        line.circle_filled(pos2(width.min + 3.0, y), 4.0, accent);
    }
}

pub fn carry(ui: &Ui, drag: &mut Option<RowDrag>, list: Id) {
    if keep(ui, drag, list).is_none() {
        return;
    }
    let (pos, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
    if !down {
        *drag = None;
        return;
    }
    follow(ui, drag, pos, ui.max_rect().width());
}

pub enum Over {
    Held,
    Dropped(Track),
}

pub fn target(ui: &Ui, drag: &mut Option<RowDrag>, rect: Rect) -> Option<Over> {
    if !live(ui, drag) {
        return None;
    }
    let (pos, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
    if !pos.is_some_and(|p| rect.intersect(ui.clip_rect()).contains(p)) {
        return None;
    }
    if down {
        return Some(Over::Held);
    }
    drag.take().map(|d| Over::Dropped(d.track))
}

pub fn scroll_targets(ui: &Ui, drag: &Option<RowDrag>) {
    if !live(ui, drag) {
        return;
    }
    let clip = ui.clip_rect();
    let Some(p) = ui
        .input(|i| i.pointer.latest_pos())
        .filter(|p| clip.contains(*p))
    else {
        return;
    };
    let speed = edge_speed(p.y, clip.top(), clip.bottom());
    if speed != 0.0 {
        ui.scroll_with_delta(Vec2::new(0.0, speed * ui.input(|i| i.stable_dt)));
    }
}

fn live(ui: &Ui, drag: &Option<RowDrag>) -> bool {
    drag.as_ref()
        .is_some_and(|d| d.seen + 1 >= ui.ctx().cumulative_frame_nr())
}

fn keep(ui: &Ui, drag: &mut Option<RowDrag>, list: Id) -> Option<(usize, String)> {
    let frame = ui.ctx().cumulative_frame_nr();
    let d = drag.as_mut().filter(|d| d.list == list)?;
    if d.seen + 1 < frame {
        *drag = None;
        return None;
    }
    d.seen = frame;
    Some((d.from, d.track.id.clone()))
}

fn follow(ui: &Ui, drag: &Option<RowDrag>, pos: Option<Pos2>, width: f32) {
    if let (Some(p), Some(d)) = (pos, drag) {
        ghost(ui, d, p, width.min(320.0));
    }
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    ui.ctx().request_repaint();
}

fn ghost(ui: &Ui, d: &RowDrag, pointer: Pos2, width: f32) {
    egui::Area::new(Id::unique("row-drag-ghost"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .fixed_pos(pointer + vec2(-28.0, -28.0))
        .show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(width, 56.0), Sense::hover());
            ui.painter().rect_filled(rect, 8.0, theme::panel(0.92));
            let img = Rect::from_min_size(rect.min + vec2(8.0, 8.0), Vec2::splat(40.0));
            paint_cover(ui, img, &d.track.thumbs, theme::thumb_radius(), 1.0);
            let (x, w) = (img.right() + 10.0, rect.right() - img.right() - 18.0);
            text_at(
                ui,
                pos2(x, rect.top() + 10.0),
                &d.track.title,
                theme::semibold(14.0),
                theme::text(),
                w,
            );
            text_at(
                ui,
                pos2(x, rect.top() + 30.0),
                &d.track.artist_line(),
                theme::regular(12.5),
                theme::text_dim(),
                w,
            );
        });
}

fn gap_at(y: f32, top: f32, row: f32, lowest: usize, end: usize) -> usize {
    (((y - top) / row + 0.5).floor().max(0.0) as usize).clamp(lowest.min(end), end)
}

fn edge_speed(y: f32, top: f32, bottom: f32) -> f32 {
    let near = |dist: f32| ((SCROLL_EDGE - dist) / SCROLL_EDGE).clamp(0.0, 1.0);
    SCROLL_SPEED * (near(y - top) - near(bottom - y))
}

#[cfg(test)]
mod tests;
