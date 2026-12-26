use std::time::Duration;

use egui::{
    Align2, Key, Pos2, Rect, RichText, Sense, Vec2, ViewportBuilder, ViewportCommand, ViewportId,
    WindowLevel, pos2, vec2,
};

use super::{Action, App, Repeat};
use crate::model::Thumb;
use crate::theme::{self, icon};
use crate::ui::widgets;

const CARD: Vec2 = vec2(400.0, 128.0);
const PILL: Vec2 = vec2(320.0, 56.0);
const ROWS: usize = 5;
const ROW: f32 = 30.0;
/// Height the "up next" list adds under the card.
const QUEUE_H: f32 = ROWS as f32 * ROW + 8.0;
const ART: f32 = 80.0;

pub(super) struct State {
    pub(super) pinned: bool,
    pub(super) pill: bool,
    pub(super) queue_open: bool,
    /// Where the window is now, kept for the next time it opens.
    last: Option<Pos2>,
    /// Fixed while the window is open, so dragging it is not undone.
    opened: Option<Pos2>,
    /// Position of the progress bar while it is being dragged, from 0 to 1.
    seeking: Option<f32>,
    /// Whether Windows has been told to draw no frame around the window.
    frameless: bool,
    /// Whether the window exists, shown or not.
    created: bool,
}

impl State {
    pub(super) fn load(get: impl Fn(&str) -> Option<String>) -> Self {
        let last = get("mini_pos").and_then(|v| {
            let (x, y) = v.split_once(',')?;
            Some(pos2(x.parse().ok()?, y.parse().ok()?))
        });
        Self {
            pinned: get("mini_pinned").is_none_or(|v| v == "1"),
            pill: get("mini_pill").is_some_and(|v| v == "1"),
            queue_open: get("mini_queue").is_some_and(|v| v == "1"),
            last,
            opened: None,
            seeking: None,
            frameless: false,
            created: false,
        }
    }

    pub(super) fn saved_pos(&self) -> Option<String> {
        self.last.map(|p| format!("{},{}", p.x, p.y))
    }

    fn size(&self) -> Vec2 {
        if self.pill {
            PILL
        } else if self.queue_open {
            CARD + vec2(0.0, QUEUE_H)
        } else {
            CARD
        }
    }

    /// The saved position if it is still on screen, else the bottom right corner.
    fn place(&self, monitor: Vec2, scale: f32) -> Pos2 {
        let room = monitor - self.size();
        let size = self.size();
        self.last
            .filter(|p| on_a_monitor(*p + size / 2.0, scale))
            .unwrap_or_else(|| (room - vec2(16.0, 64.0)).to_pos2())
    }
}

/// The shortcut: closes the mini player, or opens it in the form it was last in, which
/// is the full one until the person shrinks it.
pub(super) fn toggle_pill(app: &mut App) {
    app.mini = !app.mini;
}

pub(super) fn show(app: &mut App, ctx: &egui::Context) {
    // Destroying a window while the main one is minimised leaves OpenGL drawing on a
    // window that is gone, which ends the app. Until the main window is back, the
    // closed player is only hidden.
    let keep = app.mini_state.created && app.window_hidden;
    if !app.mini && !keep {
        app.mini_state.created = false;
        app.mini_state.opened = None;
        app.mini_state.seeking = None;
        app.mini_state.frameless = false;
        return;
    }
    let level = if app.mini_state.pinned {
        WindowLevel::AlwaysOnTop
    } else {
        WindowLevel::Normal
    };
    let mut builder = ViewportBuilder::default()
        .with_title(tr!("mini-title"))
        .with_inner_size(app.mini_state.size())
        .with_transparent(true)
        .with_resizable(false)
        .with_decorations(false)
        .with_window_level(level)
        .with_visible(app.mini)
        .with_taskbar(false);
    if app.mini_state.opened.is_none()
        && let Some(monitor) = ctx.input(|i| i.viewport().monitor_size)
    {
        let scale = ctx.pixels_per_point();
        app.mini_state.opened = Some(app.mini_state.place(monitor, scale));
    }
    if let Some(pos) = app.mini_state.opened {
        builder = builder.with_position(pos);
    }
    let mut open_main = false;
    app.mini_state.created = true;
    ctx.show_viewport_immediate(ViewportId::from_hash_of("mini"), builder, |ui, _| {
        if app.mini {
            open_main = contents(app, ui);
        }
    });
    if !app.mini_state.frameless {
        app.mini_state.frameless = remove_frame(tr!("mini-title"));
    }
    if open_main {
        app.mini = false;
        app.show_window(ctx);
    }
}

#[path = "../platform/windows/floating.rs"]
mod floating;
pub(crate) use floating::remove_frame;
use floating::{low_on_its_screen, on_a_monitor};

fn button(ui: &mut egui::Ui, glyph: char, size: f32, name: &str, active: bool) -> bool {
    widgets::icon_button(ui, glyph, size, name, active).clicked()
}

/// Draws the window and says whether the main window was asked for.
fn contents(app: &mut App, ui: &mut egui::Ui) -> bool {
    let rect = ui.ctx().content_rect();
    let minimized = ui.ctx().input(|i| i.viewport().minimized == Some(true));
    // Win+D shrinks this window too: nothing to lay out, and no position to remember.
    if minimized || rect.width() < 1.0 || rect.height() < 1.0 {
        return false;
    }
    let before = app.mini_state.size();
    let radius = if app.mini_state.pill {
        rect.height() / 2.0
    } else {
        12.0
    };
    ui.painter().rect_filled(rect, radius, theme::bg());
    let drag = ui.interact(rect, egui::Id::unique("mini-drag"), Sense::click_and_drag());
    if drag.drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    let mut open_main = drag.double_clicked();

    let (close, space, scroll, pos) = ui.ctx().input(|i| {
        (
            i.viewport().close_requested() || i.key_pressed(Key::Escape),
            i.key_pressed(Key::Space),
            i.smooth_scroll_delta().y,
            i.viewport().outer_rect.map(|r| r.min),
        )
    });
    if close {
        app.mini = false;
    }
    if space {
        app.toggle();
    }
    if scroll != 0.0 {
        let volume = app.audio.volume() + scroll * 0.001;
        app.audio.set_volume(volume.clamp(0.0, 1.0));
    }
    if pos.is_some() {
        app.mini_state.last = pos;
    }

    let track = app
        .current()
        .map(|t| (t.title.clone(), t.artist_line(), t.thumbs.clone()));
    let (title, artist, cover) =
        track.unwrap_or_else(|| (tr!("mini-idle").to_owned(), String::new(), Vec::new()));

    if app.mini_state.pill {
        pill(app, ui, rect, &title, &artist, &cover);
        keep_on_screen(app, ui.ctx(), before);
        return open_main;
    }

    let inner = Rect::from_min_size(rect.min, CARD).shrink(10.0);
    let art = Rect::from_min_size(inner.min, Vec2::splat(ART));
    fading_art(ui, art, 8.0, &cover);

    let side = Rect::from_min_max(
        pos2(art.right() + 10.0, inner.top()),
        pos2(inner.right(), art.bottom()),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(side), |ui| {
        ui.horizontal(|ui| {
            ui.scope(|ui| {
                ui.set_width(ui.available_width() - 150.0);
                ui.add(
                    egui::Label::new(RichText::new(title).strong().color(theme::text())).truncate(),
                );
            });
            let pinned = app.mini_state.pinned;
            let pin = if pinned { icon::PIN } else { icon::PIN_OFF };
            if button(ui, pin, 13.0, tr!("mini-pin"), pinned) {
                app.mini_state.pinned = !pinned;
            }
            if button(
                ui,
                icon::LIST_MUSIC,
                13.0,
                tr!("mini-up-next"),
                app.mini_state.queue_open,
            ) {
                app.mini_state.queue_open = !app.mini_state.queue_open;
            }
            if button(ui, icon::SHRINK, 13.0, tr!("mini-pill"), false) {
                app.mini_state.pill = true;
            }
            open_main |= button(ui, icon::EXPAND, 13.0, tr!("mini-open"), false);
            if button(ui, icon::X, 13.0, tr!("mini-close"), false) {
                app.mini = false;
            }
        });
        ui.add(
            egui::Label::new(RichText::new(artist).size(12.0).color(theme::text_dim())).truncate(),
        );
        ui.horizontal(|ui| {
            if button(
                ui,
                icon::SHUFFLE,
                15.0,
                tr!("ui-shuffle"),
                app.queue.shuffled(),
            ) {
                app.toggle_shuffle();
            }
            if button(ui, icon::SKIP_BACK, 18.0, tr!("mini-prev"), false) {
                app.prev();
            }
            let glyph = if app.playing() {
                icon::PAUSE
            } else {
                icon::PLAY
            };
            if button(ui, glyph, 20.0, tr!("mini-play"), false) {
                app.toggle();
            }
            if button(ui, icon::SKIP_FORWARD, 18.0, tr!("mini-next"), false) {
                app.next();
            }
            let (glyph, on) = match app.queue.repeat {
                Repeat::Off => (icon::REPEAT, false),
                Repeat::All => (icon::REPEAT, true),
                Repeat::One => (icon::REPEAT_1, true),
            };
            if button(ui, glyph, 15.0, tr!("ui-repeat"), on) {
                app.queue.repeat = app.queue.repeat.next();
            }
            let volume = app.audio.volume();
            let glyph = if volume <= 0.0 {
                icon::VOLUME_X
            } else if volume < 0.5 {
                icon::VOLUME_1
            } else {
                icon::VOLUME_2
            };
            if button(ui, glyph, 15.0, tr!("mini-mute"), false) {
                super::shell::toggle_mute(app, ui.ctx());
            }
        });
    });

    progress(
        app,
        ui,
        Rect::from_min_max(pos2(inner.left(), art.bottom() + 6.0), inner.max),
    );
    if app.mini_state.queue_open {
        let top = pos2(inner.left(), rect.top() + CARD.y);
        up_next(
            app,
            ui,
            Rect::from_min_size(top, vec2(inner.width(), QUEUE_H - 8.0)),
        );
    }
    keep_on_screen(app, ui.ctx(), before);
    open_main
}

fn fading_art(ui: &mut egui::Ui, art: Rect, radius: f32, thumbs: &[Thumb]) {
    super::cover_fade::show(
        ui,
        "mini",
        thumbs,
        |ctx, thumbs| widgets::cover_ready(ctx, art.size(), thumbs),
        |ui, thumbs| widgets::paint_cover(ui, art, thumbs, radius, 1.0),
    );
}

/// After the window changes size, keeps its bottom edge still if it sits low on the
/// screen, so a taller window does not run off it.
fn keep_on_screen(app: &App, ctx: &egui::Context, before: Vec2) {
    let after = app.mini_state.size();
    if before == after {
        return;
    }
    if let Some(outer) = ctx.input(|i| i.viewport().outer_rect)
        && low_on_its_screen(outer.center(), ctx.pixels_per_point())
    {
        let pos = pos2(outer.left(), outer.bottom() - after.y);
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
    }
    ctx.request_repaint_of(ViewportId::ROOT);
}

/// The small rounded form: cover, song and the three transport buttons.
fn pill(app: &mut App, ui: &mut egui::Ui, rect: Rect, title: &str, artist: &str, thumbs: &[Thumb]) {
    let art = Rect::from_min_size(rect.min + vec2(8.0, 8.0), Vec2::splat(40.0));
    fading_art(ui, art, 20.0, thumbs);
    let text = Rect::from_min_max(
        pos2(art.right() + 8.0, rect.top() + 10.0),
        pos2(rect.right() - 148.0, rect.bottom() - 8.0),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(text), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let title = RichText::new(title)
            .size(13.0)
            .strong()
            .color(theme::text());
        ui.add(egui::Label::new(title).truncate());
        let artist = RichText::new(artist).size(11.0).color(theme::text_dim());
        ui.add(egui::Label::new(artist).truncate());
    });
    let controls = Rect::from_min_max(
        pos2(rect.right() - 144.0, rect.top() + 11.0),
        pos2(rect.right() - 10.0, rect.bottom() - 11.0),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(controls), |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if button(ui, icon::SKIP_BACK, 14.0, tr!("mini-prev"), false) {
                app.prev();
            }
            let glyph = if app.playing() {
                icon::PAUSE
            } else {
                icon::PLAY
            };
            if button(ui, glyph, 16.0, tr!("mini-play"), false) {
                app.toggle();
            }
            if button(ui, icon::SKIP_FORWARD, 14.0, tr!("mini-next"), false) {
                app.next();
            }
            if button(ui, icon::EXPAND, 13.0, tr!("mini-card"), false) {
                app.mini_state.pill = false;
            }
        });
    });
}

/// The next few songs of the queue; clicking one plays it.
fn up_next(app: &mut App, ui: &mut egui::Ui, area: Rect) {
    let start = app.queue.index.map_or(0, |i| i + 1);
    let songs: Vec<_> = app
        .queue
        .tracks
        .iter()
        .enumerate()
        .skip(start)
        .take(ROWS)
        .map(|(i, t)| (i, t.title.clone(), t.artist_line()))
        .collect();
    if songs.is_empty() {
        ui.painter().text(
            area.center(),
            Align2::CENTER_CENTER,
            tr!("mini-queue-empty"),
            theme::regular(12.0),
            theme::text_dim(),
        );
    }
    for (row, (i, title, artist)) in songs.into_iter().enumerate() {
        let r = Rect::from_min_size(
            area.min + vec2(0.0, row as f32 * ROW),
            vec2(area.width(), ROW),
        );
        let resp = ui.interact(r, egui::Id::unique(("mini-queue", i)), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, 6.0, theme::glass_panel(0.1));
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink(6.0)), |ui| {
            let line = format!("{title}  ·  {artist}");
            let line = RichText::new(line).size(12.0).color(theme::text());
            ui.add(egui::Label::new(line).truncate().selectable(false));
        });
        if resp.clicked() {
            app.actions.push(Action::QueueJump(i));
            ui.ctx().request_repaint_of(ViewportId::ROOT);
        }
    }
}

/// Elapsed time, a bar that seeks on click or drag, and the song's length.
fn progress(app: &mut App, ui: &mut egui::Ui, row: Rect) {
    let total = app
        .audio
        .status
        .duration()
        .filter(|_| app.current().is_some());
    let at = app.resume_at.unwrap_or_else(|| app.audio.status.position());
    let length = total.map_or(0.0, |d| d.as_secs_f32());
    let played = if length > 0.0 {
        (at.as_secs_f32() / length).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let bar = row.shrink2(vec2(44.0, 0.0));
    let resp = ui
        .interact(bar, egui::Id::unique("mini-seek"), Sense::click_and_drag())
        .on_hover_text(tr!("mini-seek"));
    let pointed = resp
        .interact_pointer_pos()
        .map(|p| ((p.x - bar.left()) / bar.width()).clamp(0.0, 1.0));
    if resp.dragged() {
        app.mini_state.seeking = pointed;
    }
    if (resp.clicked() || resp.drag_stopped())
        && length > 0.0
        && let Some(to) = pointed.or(app.mini_state.seeking)
    {
        app.seek_to(Duration::from_secs_f32(length * to));
    }
    if !resp.dragged() {
        app.mini_state.seeking = None;
    }

    let shown = app.mini_state.seeking.unwrap_or(played);
    let line = Rect::from_center_size(bar.center(), vec2(bar.width(), 4.0));
    ui.painter()
        .rect_filled(line, 2.0, theme::glass_panel(0.16));
    let mut done = line;
    done.set_width(line.width() * shown);
    ui.painter().rect_filled(done, 2.0, app.accent_color());

    let font = theme::regular(11.0);
    ui.painter().text(
        row.left_center(),
        Align2::LEFT_CENTER,
        super::fmt_time((length * shown) as u32),
        font.clone(),
        theme::text_dim(),
    );
    ui.painter().text(
        row.right_center(),
        Align2::RIGHT_CENTER,
        super::fmt_time(length as u32),
        font,
        theme::text_dim(),
    );
}
