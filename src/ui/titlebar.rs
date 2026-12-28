use egui::{
    Color32, CursorIcon, Id, Pos2, Rect, ResizeDirection, Sense, Stroke, Ui, ViewportCommand, pos2,
    vec2,
};

use crate::theme;

pub const HEIGHT: f32 = 56.0;

const NOTCH_H: f32 = 32.0;

pub const NOTCH_BUTTON: egui::Vec2 = vec2(30.0, 24.0);
const NOTCH_TOP: f32 = 3.0;
const NOTCH_GAP: f32 = 2.0;

const NOTCH_PAD_EDGE: f32 = 3.0;
const NOTCH_PAD_IN: f32 = 8.0;

const NOTCH_FLARE: f32 = 8.0;
const NOTCH_CURVE: f32 = 14.0;

const NOTCH_SEP: f32 = 7.0;
const BUTTONS_W: f32 = 3.0 * NOTCH_BUTTON.x + 2.0 * NOTCH_GAP;

const EDGE: f32 = 5.0;
const CORNER: f32 = 14.0;

pub fn set_fullscreen(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("titlebar-fullscreen"), on));
}

fn shown(ctx: &egui::Context) -> bool {
    !ctx.data(|d| {
        d.get_temp::<bool>(Id::unique("titlebar-fullscreen"))
            .unwrap_or(false)
    }) && !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
}

fn maximized(ctx: &egui::Context) -> bool {
    covering(ctx) || ctx.input(|i| i.viewport().maximized.unwrap_or(false))
}

/// Whether maximizing has put the window over the whole monitor, taskbar included.
pub fn covering(ctx: &egui::Context) -> bool {
    ctx.data(|d| {
        d.get_temp::<bool>(Id::unique("titlebar-cover"))
            .unwrap_or(false)
    })
}

fn cover(ctx: &egui::Context, on: bool) {
    let done = crate::fullscreen::set(on);
    ctx.data_mut(|d| d.insert_temp(Id::unique("titlebar-cover"), on && done));
    if !on || !done {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(on));
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Side {
    Start,
    End,
}

#[derive(Clone, Copy, Default)]
struct Taken {
    pass: u64,
    end: f32,
    start: f32,
    last_end: f32,
}

fn taken(ctx: &egui::Context) -> Taken {
    let pass = ctx.cumulative_pass_nr();
    let t = ctx
        .data(|d| d.get_temp::<Taken>(Id::unique("notch-taken")))
        .unwrap_or_default();
    if t.pass == pass {
        t
    } else {
        Taken {
            pass,
            end: 0.0,
            start: 0.0,
            last_end: t.end,
        }
    }
}

fn items_w(taken: f32) -> f32 {
    (taken - NOTCH_GAP).max(0.0)
}

fn notch_body(ctx: &egui::Context, side: Side, end: f32, start: f32) -> Option<Rect> {
    if !notch_shown(ctx) {
        return None;
    }
    let s = ctx.content_rect();
    let px = 1.0 / ctx.pixels_per_point();

    let snap = |x: f32| (x / px).round() * px;
    match side {
        Side::End => {
            let items = items_w(end);
            let w = NOTCH_PAD_EDGE
                + BUTTONS_W
                + if items > 0.0 { NOTCH_SEP + items } else { 0.0 }
                + NOTCH_PAD_IN;
            Some(Rect::from_min_max(
                pos2(snap(s.right() - w), s.top()),
                pos2(s.right(), snap(s.top() + NOTCH_H)),
            ))
        }
        Side::Start => {
            let items = items_w(start);
            (items > 0.0).then(|| {
                Rect::from_min_max(
                    s.min,
                    pos2(
                        snap(s.left() + NOTCH_PAD_EDGE + items + NOTCH_PAD_IN),
                        snap(s.top() + NOTCH_H),
                    ),
                )
            })
        }
    }
}

pub fn buttons_rect(ctx: &egui::Context) -> Option<Rect> {
    let t = taken(ctx);
    notch_body(ctx, Side::End, t.end.max(t.last_end), 0.0)
        .map(|b| b.with_min_x(b.left() - NOTCH_FLARE))
}

fn notch_layer() -> egui::LayerId {
    egui::LayerId::new(egui::Order::Foreground, Id::unique("window-buttons"))
}

fn notch_items_layer() -> egui::LayerId {
    egui::LayerId::new(egui::Order::Foreground, Id::unique("notch-items"))
}

pub fn notch_ui(ui: &mut Ui, side: Side, w: f32) -> Option<Ui> {
    let ctx = ui.ctx();
    if !notch_shown(ctx) {
        return None;
    }
    let s = ctx.content_rect();
    let mut t = taken(ctx);
    let (x0, x1, layout) = match side {
        Side::End => {
            let right = s.right() - NOTCH_PAD_EDGE - BUTTONS_W - NOTCH_SEP - t.end;
            t.end += w + NOTCH_GAP;
            (
                right - w,
                right,
                egui::Layout::right_to_left(egui::Align::Center),
            )
        }
        Side::Start => {
            let left = s.left() + NOTCH_PAD_EDGE + t.start;
            t.start += w + NOTCH_GAP;
            (
                left,
                left + w,
                egui::Layout::left_to_right(egui::Align::Center),
            )
        }
    };
    ctx.data_mut(|d| d.insert_temp(Id::unique("notch-taken"), t));

    ctx.set_sublayer(notch_layer(), notch_items_layer());
    let rect = Rect::from_x_y_ranges(
        x0..=x1,
        s.top() + NOTCH_TOP..=s.top() + NOTCH_TOP + NOTCH_BUTTON.y,
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .layer_id(notch_items_layer())
            .max_rect(rect)
            .layout(layout),
    );
    child.set_clip_rect(s);

    child.set_opacity(1.0);

    child.spacing_mut().item_spacing.x = 0.0;
    Some(child)
}

pub fn notch_shown(ctx: &egui::Context) -> bool {
    shown(ctx)
}

pub fn notch_highlight(ui: &Ui, r: Rect, h: f32, down: bool) {
    if h > 0.0 {
        ui.painter()
            .rect_filled(r, 7.0, theme::glass(if down { 0.20 } else { 0.14 } * h));
    }
}

pub fn notch_button(ui: &mut Ui, glyph: char, size: f32, name: &str, on: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(NOTCH_BUTTON, Sense::click());
    let resp = super::widgets::named(resp, name)
        .on_hover_text(name)
        .on_hover_cursor(CursorIcon::PointingHand);
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered() || on, 0.12);
    notch_highlight(ui, r, h, resp.is_pointer_button_down_on());
    super::widgets::focus_ring(ui, &resp, r, 7.0);
    super::widgets::icon_at(
        ui,
        r.center(),
        glyph,
        size,
        theme::lerp_color(theme::text_dim(), theme::text(), h),
    );
    resp
}

pub fn notch_chip(ui: &mut Ui, label: &str, selected: bool) -> egui::Response {
    let text = ui.painter().layout_no_wrap(
        label.to_owned(),
        theme::semibold(12.5),
        Color32::PLACEHOLDER,
    );
    let (r, resp) =
        ui.allocate_exact_size(vec2(text.size().x + 22.0, NOTCH_BUTTON.y), Sense::click());
    let resp = super::widgets::named(resp, label).on_hover_cursor(CursorIcon::PointingHand);
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.15);
    let s = theme::anim_bool(ui.ctx(), resp.id.with("s"), selected, 0.2);
    ui.painter().rect_filled(
        r,
        7.0,
        theme::lerp_color(theme::glass(0.12 + 0.06 * h), theme::text(), s),
    );
    super::widgets::focus_ring(ui, &resp, r, 7.0);
    let fg = theme::lerp_color(theme::text(), Color32::from_gray(15), s);
    ui.painter()
        .galley(r.center() - text.size() / 2.0, text, fg);
    resp
}

fn notch_fill() -> Color32 {
    if theme::light() {
        theme::with_alpha(Color32::WHITE, 0.55)
    } else {
        theme::with_alpha(Color32::BLACK, 0.42)
    }
}

fn paint_notch(painter: &egui::Painter, body: Rect, side: Side, fill: Color32) {
    let corner = match side {
        Side::End => egui::CornerRadius {
            sw: NOTCH_CURVE as u8,
            ..Default::default()
        },
        Side::Start => egui::CornerRadius {
            se: NOTCH_CURVE as u8,
            ..Default::default()
        },
    };
    painter.rect_filled(body, corner, fill);

    let px = 1.0 / painter.ctx().pixels_per_point();
    let (k, c, from, to) = match side {
        Side::End => (
            body.left_top(),
            pos2(body.left() - NOTCH_FLARE, body.top() + NOTCH_FLARE),
            -std::f32::consts::FRAC_PI_2,
            0.0,
        ),
        Side::Start => (
            body.right_top(),
            pos2(body.right() + NOTCH_FLARE, body.top() + NOTCH_FLARE),
            -std::f32::consts::FRAC_PI_2,
            -std::f32::consts::PI,
        ),
    };
    let clear = theme::with_alpha(fill, 0.0);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(k, fill);
    const N: u32 = 12;
    for i in 0..=N {
        let a = from + (to - from) * i as f32 / N as f32;
        let dir = vec2(a.cos(), a.sin());
        mesh.colored_vertex(c + dir * (NOTCH_FLARE + px / 2.0), fill);
        mesh.colored_vertex(c + dir * (NOTCH_FLARE - px / 2.0), clear);
    }
    for i in 0..N {
        let (s0, t0, s1, t1) = (1 + 2 * i, 2 + 2 * i, 3 + 2 * i, 4 + 2 * i);
        mesh.add_triangle(0, s0, s1);
        mesh.add_triangle(s0, t0, s1);
        mesh.add_triangle(t0, t1, s1);
    }
    painter.add(mesh);
}

pub fn top_margin(row: f32) -> i8 {
    ((HEIGHT - row) / 2.0).round() as i8
}

fn overlap(ctx: &egui::Context, row: Rect) -> f32 {
    buttons_rect(ctx).map_or(0.0, |b| (row.right() - b.left()).max(0.0))
}

pub fn right_gap(ctx: &egui::Context, row: Rect, normal: f32) -> f32 {
    let o = overlap(ctx, row);
    if o > 0.0 { o + 10.0 } else { normal }
}

pub fn left_gap(_ctx: &egui::Context, _row: Rect, normal: f32) -> f32 {
    normal
}

pub fn sync(ctx: &egui::Context, full: Option<bool>) {
    frame::snap_forget();
    let _ = (ctx, full);
}

pub fn drag_area(ui: &Ui, rect: Rect, id: &str) {
    if !shown(ui.ctx()) {
        return;
    }
    if toggles(ui, &drag_strip(ui, rect, id)) {
        let max = maximized(ui.ctx());

        cover(ui.ctx(), !max);
    }
}

fn toggles(ui: &Ui, resp: &egui::Response) -> bool {
    let finger = ui.input(|i| {
        i.events
            .iter()
            .any(|e| matches!(e, egui::Event::Touch { .. }))
    });
    if finger {
        double_tapped(ui, resp)
    } else {
        resp.double_clicked()
    }
}

fn double_tapped(ui: &Ui, resp: &egui::Response) -> bool {
    const DELAY: f64 = 0.4;
    const NEAR: f32 = 48.0;
    let (Some(at), true) = (resp.interact_pointer_pos(), resp.clicked()) else {
        return false;
    };
    let now = ui.input(|i| i.time);
    let id = resp.id.with("tap");
    let double = ui
        .data(|d| d.get_temp::<(f64, Pos2)>(id))
        .is_some_and(|(t, p)| now - t < DELAY && p.distance(at) < NEAR);
    ui.data_mut(|d| {
        if double {
            d.remove::<(f64, Pos2)>(id);
        } else {
            d.insert_temp(id, (now, at));
        }
    });
    double
}

pub fn drag_strip(ui: &Ui, rect: Rect, id: &str) -> egui::Response {
    let resp = ui.interact(rect, Id::unique(("titlebar-drag", id)), Sense::CLICK);
    let pressed_here = resp.id.with("pressed");
    let (pressed, down, dragging) = ui.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.pointer.is_decidedly_dragging(),
        )
    });
    if pressed {
        let here = resp.is_pointer_button_down_on();
        ui.ctx().data_mut(|d| d.insert_temp(pressed_here, here));
    } else if !down {
        ui.ctx().data_mut(|d| d.remove::<bool>(pressed_here));
    }
    if !covering(ui.ctx())
        && !resp.double_clicked()
        && down
        && dragging
        && ui
            .ctx()
            .data_mut(|d| d.remove_temp::<bool>(pressed_here))
            .unwrap_or(false)
    {
        let from = ui
            .input(|i| i.pointer.press_origin().map(|p| p * i.pixels_per_point()))
            .map(|p| (p.x.round() as i32, p.y.round() as i32));
        if !from.is_some_and(crate::fullscreen::start_drag) {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
    }
    resp
}

pub fn edge_inset() -> f32 {
    EDGE
}

fn window_button_hit(r: Rect, screen: Rect, notch_bottom: f32, close: bool) -> Rect {
    Rect::from_min_max(
        pos2(r.left(), screen.top()),
        pos2(if close { screen.right() } else { r.right() }, notch_bottom),
    )
}

pub fn window_buttons(ctx: &egui::Context) {
    let t = taken(ctx);
    let Some(body) = notch_body(ctx, Side::End, t.end, 0.0) else {
        return;
    };
    let start = notch_body(ctx, Side::Start, 0.0, t.start);
    let max = maximized(ctx);
    let screen = ctx.content_rect();

    egui::Area::new(Id::unique("window-buttons"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.set_clip_rect(screen);
            let fill = notch_fill();

            for (b, side) in [(Some(body), Side::End), (start, Side::Start)] {
                let Some(b) = b else { continue };
                paint_notch(ui.painter(), b, side, fill);
                drag_area(
                    ui,
                    b,
                    if side == Side::End {
                        "notch-end"
                    } else {
                        "notch-start"
                    },
                );
            }
            let items = items_w(t.end);
            if items > 0.0 {
                let x = screen.right() - NOTCH_PAD_EDGE - BUTTONS_W - NOTCH_SEP / 2.0;
                let mid = screen.top() + NOTCH_TOP + NOTCH_BUTTON.y / 2.0;
                ui.painter().vline(
                    x,
                    mid - 7.0..=mid + 7.0,
                    Stroke::new(1.0, theme::glass(0.18)),
                );
            }
            let left = screen.right() - NOTCH_PAD_EDGE - BUTTONS_W;
            for (i, (kind, name)) in kinds(max).into_iter().enumerate() {
                let r = Rect::from_min_size(
                    pos2(
                        left + i as f32 * (NOTCH_BUTTON.x + NOTCH_GAP),
                        screen.top() + NOTCH_TOP,
                    ),
                    NOTCH_BUTTON,
                );
                let hit = window_button_hit(r, screen, body.bottom(), kind == Kind::Close);
                let resp = ui.interact(hit, Id::unique(("window-button", i)), Sense::click());
                let resp = super::widgets::named(resp, name);
                let snap = if kind.maximizes() {
                    snap(
                        ui,
                        if max {
                            hit
                        } else {
                            hit.with_min_y(screen.top() + EDGE)
                        },
                    )
                } else {
                    Snap::default()
                };
                paint_button(ui, r, kind, &resp, snap);
                if resp.has_focus() {
                    ui.painter().rect_stroke(
                        r,
                        7.0,
                        Stroke::new(1.5, theme::text()),
                        egui::StrokeKind::Inside,
                    );
                }
                if resp.clicked() || snap.clicked {
                    let command = kind.command();
                    if kind.maximizes() {
                        cover(ctx, kind == Kind::Maximize);
                    } else if command != ViewportCommand::Close || !crate::tray::hide() {
                        ctx.send_viewport_cmd(command);
                    } else {
                        log::info!("window hidden to the tray");
                        ctx.request_repaint();
                    }
                }
            }
        });
}

fn kinds(max: bool) -> [(Kind, &'static str); 3] {
    [
        (Kind::Minimize, crate::tr!("window-minimize")),
        if max {
            (Kind::Restore, crate::tr!("window-restore"))
        } else {
            (Kind::Maximize, crate::tr!("window-maximize"))
        },
        (Kind::Close, crate::tr!("ui-close")),
    ]
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Minimize,
    Maximize,
    Restore,
    Close,
}

impl Kind {
    fn maximizes(self) -> bool {
        matches!(self, Self::Maximize | Self::Restore)
    }

    fn command(self) -> ViewportCommand {
        match self {
            Self::Minimize => ViewportCommand::Minimized(true),
            Self::Maximize => ViewportCommand::Maximized(true),
            Self::Restore => ViewportCommand::Maximized(false),
            Self::Close => ViewportCommand::Close,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Snap {
    hovered: bool,
    down: bool,
    clicked: bool,
}

fn snap(ui: &Ui, hit: Rect) -> Snap {
    frame::snap(ui, hit)
}

fn paint_button(ui: &Ui, r: Rect, kind: Kind, resp: &egui::Response, snap: Snap) {
    let h = theme::anim_bool(
        ui.ctx(),
        resp.id.with("h"),
        resp.hovered() || snap.hovered,
        0.1,
    );
    let down = resp.is_pointer_button_down_on() || snap.down;
    let p = ui.painter();
    let radius = 7.0;
    let fg = if kind == Kind::Close {
        let red = if down {
            Color32::from_rgb(0xB8, 0x0F, 0x1D)
        } else {
            Color32::from_rgb(0xE8, 0x11, 0x23)
        };
        if h > 0.0 {
            p.rect_filled(r, radius, red.gamma_multiply(h));
        }
        theme::lerp_color(theme::text_dim(), Color32::WHITE, h)
    } else {
        notch_highlight(ui, r, h, down);
        theme::lerp_color(theme::text_dim(), theme::text(), h)
    };

    let px = 1.0 / ui.ctx().pixels_per_point();
    let snap = |p: Pos2| {
        pos2(
            (p.x / px).round() * px + px / 2.0,
            (p.y / px).round() * px + px / 2.0,
        )
    };
    let c = snap(r.center());
    let s = Stroke::new(1.0, fg);
    match kind {
        Kind::Minimize => {
            p.line_segment([c + vec2(-5.0, 0.0), c + vec2(5.0, 0.0)], s);
        }
        Kind::Maximize => {
            p.rect_stroke(
                Rect::from_center_size(c, vec2(10.0, 10.0)),
                2.0,
                s,
                egui::StrokeKind::Middle,
            );
        }
        Kind::Restore => {
            p.rect_stroke(
                Rect::from_center_size(c + vec2(-1.0, 1.0), vec2(8.0, 8.0)),
                1.5,
                s,
                egui::StrokeKind::Middle,
            );

            let b = Rect::from_center_size(c + vec2(1.0, -1.0), vec2(8.0, 8.0));
            p.line_segment([pos2(b.left() + 2.0, b.top()), b.right_top()], s);
            p.line_segment([b.right_top(), pos2(b.right(), b.bottom() - 2.0)], s);
        }
        Kind::Close => {
            p.line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], s);
            p.line_segment([c + vec2(-5.0, 5.0), c + vec2(5.0, -5.0)], s);
        }
    }
}

pub fn resize_edges(ctx: &egui::Context) {
    edges(ctx, false);
}

fn edges(ctx: &egui::Context, sides_only: bool) {
    if !shown(ctx) || maximized(ctx) {
        return;
    }
    let s = ctx.content_rect();
    let (l, r, t, b) = (s.left(), s.right(), s.top(), s.bottom());
    let edges = [
        (
            Rect::from_min_max(pos2(l + CORNER, t), pos2(r - CORNER, t + EDGE)),
            ResizeDirection::North,
            CursorIcon::ResizeNorth,
        ),
        (
            Rect::from_min_max(pos2(l + CORNER, b - EDGE), pos2(r - CORNER, b)),
            ResizeDirection::South,
            CursorIcon::ResizeSouth,
        ),
        (
            Rect::from_min_max(pos2(l, t + CORNER), pos2(l + EDGE, b - CORNER)),
            ResizeDirection::West,
            CursorIcon::ResizeWest,
        ),
        (
            Rect::from_min_max(pos2(r - EDGE, t + CORNER), pos2(r, b - CORNER)),
            ResizeDirection::East,
            CursorIcon::ResizeEast,
        ),
        (
            Rect::from_min_max(pos2(l, t), pos2(l + CORNER, t + EDGE)),
            ResizeDirection::NorthWest,
            CursorIcon::ResizeNorthWest,
        ),
        (
            Rect::from_min_max(pos2(l, t), pos2(l + EDGE, t + CORNER)),
            ResizeDirection::NorthWest,
            CursorIcon::ResizeNorthWest,
        ),
        (
            Rect::from_min_max(pos2(r - CORNER, t), pos2(r, t + EDGE)),
            ResizeDirection::NorthEast,
            CursorIcon::ResizeNorthEast,
        ),
        (
            Rect::from_min_max(pos2(r - EDGE, t), pos2(r, t + CORNER)),
            ResizeDirection::NorthEast,
            CursorIcon::ResizeNorthEast,
        ),
        (
            Rect::from_min_max(pos2(l, b - EDGE), pos2(l + CORNER, b)),
            ResizeDirection::SouthWest,
            CursorIcon::ResizeSouthWest,
        ),
        (
            Rect::from_min_max(pos2(l, b - CORNER), pos2(l + EDGE, b)),
            ResizeDirection::SouthWest,
            CursorIcon::ResizeSouthWest,
        ),
        (
            Rect::from_min_max(pos2(r - CORNER, b - EDGE), pos2(r, b)),
            ResizeDirection::SouthEast,
            CursorIcon::ResizeSouthEast,
        ),
        (
            Rect::from_min_max(pos2(r - EDGE, b - CORNER), pos2(r, b)),
            ResizeDirection::SouthEast,
            CursorIcon::ResizeSouthEast,
        ),
    ];

    egui::Area::new(Id::unique("resize-edges"))
        .order(egui::Order::Tooltip)
        .sense(Sense::hover())
        .fixed_pos(s.min)
        .show(ctx, |ui| {
            ui.set_clip_rect(s);
            for (i, (rect, dir, cursor)) in edges.into_iter().enumerate() {
                let side = matches!(dir, ResizeDirection::East | ResizeDirection::West);
                if sides_only && !side {
                    continue;
                }

                let rect = if sides_only {
                    Rect::from_x_y_ranges(rect.x_range(), s.y_range())
                } else {
                    rect
                };

                let resp = ui
                    .interact(
                        rect,
                        Id::unique(("resize-edge", i)),
                        Sense::CLICK | Sense::DRAG,
                    )
                    .on_hover_cursor(cursor);

                if resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()) {
                    ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
                }
            }
        });
}

pub fn set_hwnd(hwnd: *mut std::ffi::c_void, gl_vendor: Option<&str>) {
    frame::init(
        hwnd,
        drop_caption(gl_vendor, std::env::var("YTM_DROP_CAPTION").ok().as_deref()),
    );
}

fn drop_caption(gl_vendor: Option<&str>, forced: Option<&str>) -> bool {
    match forced {
        Some("1") => true,
        Some("0") => false,
        _ => gl_vendor.is_some_and(|v| v.to_ascii_lowercase().contains("intel")),
    }
}

#[path = "../platform/windows/titlebar_frame.rs"]
mod frame;

#[cfg(test)]
mod tests {
    use egui::{Rect, pos2, vec2};

    use super::{NOTCH_BUTTON, NOTCH_H, NOTCH_PAD_EDGE, NOTCH_TOP, window_button_hit};

    #[test]
    fn close_button_hit_reaches_top_right_corner() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0));
        let close_r = Rect::from_min_size(
            pos2(screen.right() - NOTCH_PAD_EDGE - NOTCH_BUTTON.x, NOTCH_TOP),
            NOTCH_BUTTON,
        );
        let close_hit = window_button_hit(close_r, screen, NOTCH_H, true);
        assert!(close_hit.contains(pos2(screen.right(), screen.top())));
        assert!(close_hit.contains(pos2(close_r.center().x, NOTCH_H)));
        let max_r = close_r.translate(vec2(-(NOTCH_BUTTON.x + 2.0), 0.0));
        let max_hit = window_button_hit(max_r, screen, NOTCH_H, false);
        assert!(max_hit.contains(pos2(max_r.center().x, screen.top())));
        assert!(!max_hit.contains(pos2(screen.right(), screen.top())));
    }

    #[test]
    fn only_intel_opengl_drops_the_caption_style_unless_forced() {
        use super::drop_caption;
        assert!(drop_caption(Some("Intel"), None));
        assert!(!drop_caption(Some("NVIDIA Corporation"), None));
        assert!(!drop_caption(None, None));
        assert!(drop_caption(None, Some("1")));
        assert!(!drop_caption(Some("Intel"), Some("0")));
        assert!(!drop_caption(Some("ATI Technologies Inc."), Some("")));
    }
}
#[cfg(test)]
mod tap_tests {
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

    fn second_is_double(finger: bool, gap: f64, dx: f32) -> bool {
        let doubles = toggles(finger, &[(0.5, 0.0), (0.5 + gap, dx)]);
        assert!(doubles <= 1);
        doubles == 1
    }

    fn toggles(finger: bool, clicks: &[(f64, f32)]) -> usize {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx, "", &[]);
        let click = |t: f64, p: Pos2, id: u64| {
            let touch = |phase| Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(id),
                phase,
                pos: p,
                force: None,
            };
            let button = |pressed| Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            match finger {
                true => vec![
                    (
                        t,
                        vec![
                            touch(egui::TouchPhase::Start),
                            Event::PointerMoved(p),
                            button(true),
                        ],
                    ),
                    (
                        t + 0.08,
                        vec![
                            touch(egui::TouchPhase::End),
                            button(false),
                            Event::PointerGone,
                        ],
                    ),
                ],
                false => vec![
                    (t, vec![Event::PointerMoved(p), button(true)]),
                    (t + 0.08, vec![button(false)]),
                ],
            }
        };
        let mut frames = vec![(0.0, vec![])];
        for (n, &(t, dx)) in clicks.iter().enumerate() {
            frames.extend(click(t, pos2(300.0 + dx, 20.0), n as u64 + 1));
        }
        let mut doubles = 0;
        for (t, events) in frames {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                time: Some(t),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                let strip = super::drag_strip(
                    ui,
                    Rect::from_min_size(Pos2::ZERO, vec2(800.0, 50.0)),
                    "test",
                );
                doubles += usize::from(super::toggles(ui, &strip));
            });
            out.textures_delta.clear();
        }
        doubles
    }

    #[test]
    fn a_quick_triple_tap_maximizes_once() {
        assert_eq!(toggles(true, &[(0.5, 0.0), (0.65, 0.0), (0.8, 0.0)]), 1);
        assert_eq!(toggles(true, &[(0.5, 0.0), (0.85, 0.0), (1.0, 0.0)]), 1);
    }

    #[test]
    fn a_finger_double_taps_the_title_bar_as_a_finger_lands() {
        assert!(second_is_double(true, 0.15, 0.0));

        assert!(second_is_double(true, 0.15, 8.0));
        assert!(second_is_double(true, 0.35, 0.0));

        assert!(!second_is_double(true, 0.5, 0.0));
        assert!(!second_is_double(true, 0.15, 60.0));
    }

    #[test]
    fn the_mouse_double_clicks_as_before() {
        assert!(second_is_double(false, 0.15, 0.0));
        assert!(!second_is_double(false, 0.15, 8.0));
        assert!(!second_is_double(false, 0.35, 0.0));
    }
}
