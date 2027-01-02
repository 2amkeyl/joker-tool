use std::cell::RefCell;
use std::sync::atomic::Ordering;

use egui::{Align2, Color32, Rect, RichText, Sense, Ui, Vec2, pos2, vec2};

use super::arrive;
use super::find::{ListFind, Sort};
use super::row_drag::{self, RowDrag};
use super::widgets::{
    self, RowOpts, card, chip, h_scroll, named, paint_cover, pill, shelf_arrows, shelf_header,
    track_row,
};
use super::{Action, App, LibTab, Page, Selection};
use crate::backend::{PlaylistSort, SearchResults, SearchSection, compact};
use crate::model::{Card, ShelfKind, Target, Track};
use crate::theme::{self, icon};
use crate::ytm::Scope;

mod search;
mod settings;

use search::*;
pub(crate) use settings::*;

const CARD: f32 = 180.0;

pub fn page(app: &mut App, ui: &mut Ui, now: f64) {
    arrive::page(ui.ctx(), app.page_changed);
    let t = if theme::anim_off() {
        1.0
    } else {
        theme::ease_out(((now - app.page_changed) / theme::secs(0.32)) as f32)
    };
    let rise = app.look().app.page_rise_px * (1.0 - t);
    if rise > 0.0 {
        ui.add_space(rise);
    }
    if t < 1.0 {
        ui.ctx().request_repaint();
    }
    ui.set_opacity(0.15 + 0.85 * t);
    let page = app.page.clone();
    let insets = app.page_insets;
    if page == Page::Home && app.look().app.scrollbar_home_hidden {
        let bar = &mut ui.spacing_mut().scroll;
        (
            bar.dormant_handle_opacity,
            bar.active_handle_opacity,
            bar.interact_handle_opacity,
        ) = (0.0, 0.0, 0.0);
    }

    let mut area = egui::ScrollArea::vertical()
        .id_salt(("page", &page, app.search_all_shown()))
        .auto_shrink(false);

    ui.spacing_mut().scroll.bar_outer_margin += super::titlebar::edge_inset();

    if let Some(y) = super::dev_var("YTM_SCROLL").and_then(|v| v.parse::<f32>().ok()) {
        area = area.vertical_scroll_offset(y);
    }
    if page == Page::TftComps && crate::tft::ui::take_scroll_top(ui.ctx()) {
        area = area.vertical_scroll_offset(0.0);
    }
    let out = area.show(ui, |ui| {
        ui.set_max_width((ui.available_width() - 20.0).max(0.0));
        ui.add_space(18.0 * (1.0 - t) + insets[0]);
        match &page {
            Page::Home => home(app, ui, now),
            Page::Explore => explore(app, ui, now),
            Page::Mood(p) => mood(app, ui, p, now),
            Page::Search(q) => search(app, ui, q, now),
            Page::Album(id) | Page::Playlist(id) => collection(app, ui, id, now),
            Page::Artist(id) => artist(app, ui, id, now),
            Page::Library(tab) => library(app, ui, *tab, now),
            Page::Settings => {}
            Page::JokerHub => crate::joker::page(ui),
            Page::Tweaks => crate::tweaks::page(&mut app.tweaks, ui),
            Page::TftComps => crate::tft::ui::page(&app.tft, &app.backend, ui),
        }
        ui.add_space(40.0 + insets[1]);
    });
    app.page_scrolled = out.state.clamped_offset().y;
    if page == Page::TftComps
        && !app.settings_open
        && !app.np_open
        && app.dialog.is_none()
        && !app.palette.is_open()
    {
        crate::tft::ui::overlay(
            ui.ctx(),
            out.inner_rect,
            insets[0],
            insets[1],
            out.state.clamped_offset().y,
        );
    }
    selection_bar(app, ui.ctx(), &page, out.inner_rect);

    if page == Page::Home {
        let remaining =
            out.content_size.y - (out.state.clamped_offset().y + out.inner_rect.height());
        if let Some(h) = &mut app.home {
            if h.loading_more.is_some_and(|t| now - t > 20.0) {
                h.loading_more = None;
            }
            if remaining < 700.0
                && h.loading_more.is_none()
                && let Some(token) = h.continuation.clone()
            {
                h.loading_more = Some(now);
                app.backend.request(crate::backend::Req::HomeMore(token));
            }
        }
    }
}

pub(super) struct Rows {
    current: widgets::PlayingSong,
    playing: bool,
    accent: Color32,
    now: f64,
    hide_explicit: bool,
}

impl Rows {
    pub(super) fn new(app: &App, now: f64) -> Self {
        Self {
            current: app.playing_song(),
            playing: app.audio.status.playing.load(Ordering::Relaxed),
            accent: app.accent_color(),
            now,
            hide_explicit: app.hide_explicit,
        }
    }

    pub(super) fn shows(&self, t: &Track) -> bool {
        !(self.hide_explicit && t.explicit)
    }

    pub(super) fn opts(&self, t: &Track, number: Option<usize>, show_album: bool) -> RowOpts {
        RowOpts {
            number,
            show_album,
            current: self.current.is(&t.id),
            playing: self.playing,
            accent: self.accent,
            time: self.now,
            added: None,
            pick: false,
            selected: None,
            remove: None,
            queue_remove: None,
        }
    }
}

fn placeholder(app: &mut App, ui: &mut Ui, now: f64, rows: usize, card: f32) {
    if app.load_failed {
        if app.offline {
            let mut next = *app.online_check.get_or_insert(now + app.online_wait);
            if now >= next {
                app.online_wait = (app.online_wait * 2.0).min(super::ONLINE_WAIT_MOST);
                next = now + app.online_wait;
                app.online_check = Some(next);
                app.backend.request(crate::backend::Req::Reachable);
            }
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64((next - now).max(0.1)));
        }
        ui.add_space(40.0);
        let why = if app.offline {
            super::offline_text()
        } else {
            crate::tr!("nav-load-failed")
        };
        ui.add(egui::Label::new(RichText::new(why).color(theme::text_dim())).wrap());
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if pill(ui, crate::tr!("ui-try-again"), None, false).clicked() {
                app.refresh();
            }
        });
    } else {
        widgets::skeleton(ui, now, rows, card);
    }
}

fn play_pill(
    ui: &mut Ui,
    acts: &mut Vec<Action>,
    target: &Target,
    tracks: &[Track],
    find: &ListFind,
    page: &Page,
) {
    let active = widgets::active_state(ui, target);
    let (label, glyph) = if active == Some(true) {
        (crate::tr!("ui-pause"), icon::PAUSE)
    } else {
        (crate::tr!("ui-play"), icon::PLAY)
    };

    let shadow_at = ui.painter().add(egui::Shape::Noop);
    let resp = pill(ui, label, Some(glyph), true);
    if let Some([y, blur, a]) = crate::preset::active().app.header_play_shadow {
        let accent = ui
            .ctx()
            .data(|d| d.get_temp::<Color32>(egui::Id::unique("accent")))
            .unwrap_or(theme::RED);
        let s = egui::epaint::Shadow {
            offset: [0, y as i8],
            blur: blur as u8,
            spread: 0,
            color: theme::with_alpha(accent, a),
        };
        ui.painter().set(
            shadow_at,
            s.as_shape(
                resp.rect,
                egui::CornerRadius::same((resp.rect.height() / 2.0) as u8),
            ),
        );
    }
    if resp.clicked() {
        if active.is_some() {
            acts.push(Action::TogglePlay);
        } else if !tracks.is_empty() {
            acts.push(play_all(find, page, tracks));
        }
    }
}

fn play_all(find: &ListFind, page: &Page, tracks: &[Track]) -> Action {
    match find.sorted(page, tracks) {
        Some(order) => Action::PlayFound(order.iter().map(|&i| tracks[i].clone()).collect(), 0),
        None => Action::Play(tracks.to_vec(), 0),
    }
}

fn card_row(ui: &mut Ui, id: &str, title: &str, cards: &[Card], acts: &mut Vec<Action>) {
    if cards.is_empty() {
        return;
    }
    let g = arrive::group(ui, id);
    let (l, r) = arrive::item(ui, g, 0, 10.0, |ui| {
        shelf_header(ui, title, None, None, Some(shelf_arrows(ui, id, false)))
    });
    let nudge = r as i32 - l as i32;
    h_scroll(ui, id, nudge, cards.len(), CARD, 18.0, |ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        for (i, c) in cards.iter().enumerate() {
            arrive::item(ui, g, 1 + i, 16.0, |ui| card(ui, c, CARD, None, acts));
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn song_grid(
    ui: &mut Ui,
    rows_ctx: &Rows,
    acts: &mut Vec<Action>,
    id: &str,
    title: &str,
    strap: Option<&str>,
    tracks: &[Track],
    rows: usize,
    more: bool,
) -> bool {
    let g = arrive::group(ui, id);
    let (l, r) = arrive::item(ui, g, 0, 10.0, |ui| {
        shelf_header(ui, title, strap, None, Some(shelf_arrows(ui, id, more)))
    });
    let nudge = r as i32 - l as i32;
    let col_w = (ui.available_width() / 2.6).clamp(300.0, 420.0);
    let tracks: Vec<&Track> = tracks.iter().filter(|t| rows_ctx.shows(t)).collect();
    let mut picked = None;
    let (_, reached_end) = h_scroll(
        ui,
        id,
        nudge,
        tracks.len().div_ceil(rows.max(1)),
        col_w,
        16.0,
        |ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            for (c, col) in tracks.chunks(rows.max(1)).enumerate() {
                ui.allocate_ui(vec2(col_w, rows as f32 * 60.0), |ui| {
                    ui.set_width(col_w);
                    ui.vertical(|ui| {
                        for (i, t) in col.iter().enumerate() {
                            let o = rows_ctx.opts(t, None, false);
                            if arrive::item(ui, g, 1 + c + i, 10.0, |ui| track_row(ui, t, &o, acts))
                                .clicked()
                            {
                                picked = Some(c * rows + i);
                            }
                        }
                    });
                });
            }
        },
    );
    if let Some(i) = picked {
        acts.push(Action::Open(Target::Song(Track::clone(tracks[i]))));
    }
    reached_end
}

struct ListCtx<'a> {
    sel: &'a mut Selection,
    find: &'a ListFind,
    drag: &'a mut Option<RowDrag>,
    movable: bool,
    page: &'a Page,
    own: bool,
}

#[allow(clippy::too_many_arguments)]
fn list(
    ui: &mut Ui,
    rows: &Rows,
    tracks: &[Track],
    show_album: bool,
    number: impl Fn(usize, &Track) -> Option<usize>,
    cx: ListCtx,
    acts: &mut Vec<Action>,
) {
    let ListCtx {
        sel,
        find,
        drag,
        movable,
        page,
        own,
    } = cx;
    let shown = find.rows(page, tracks);
    let selecting = sel.on(page);
    let mods = ui.input(|i| i.modifiers);

    let reordered = find.reordered(page);
    let movable = movable && !selecting && !find.searching(page) && !reordered;
    let n = shown.as_ref().map_or(tracks.len(), Vec::len);

    let (drag_list, top) = (
        egui::Id::unique(("list", page)).with(&shown),
        ui.cursor().top(),
    );
    let g = arrive::group(ui, ("list", page));
    widgets::visible_rows(ui, n, |ui, k| {
        let i = shown.as_ref().map_or(k, |s| s[k]);
        let t = &tracks[i];

        ui.push_id(&t.id, |ui| {
            row_drag::grip(ui, drag, drag_list, k, t);
            let o = RowOpts {
                selected: selecting.then(|| sel.rows.contains(&i)),
                remove: own.then_some(i),
                ..rows.opts(t, number(i, t), show_album)
            };
            if arrive::item(ui, g, k, 10.0, |ui| track_row(ui, t, &o, acts)).clicked() {
                if selecting || mods.command || mods.shift {
                    sel.pick(page, i, mods.shift, shown.as_deref());
                } else if let Some(s) = shown.as_ref().filter(|_| reordered || find.searching(page))
                {
                    acts.push(Action::PlayFound(
                        s.iter().map(|&r| tracks[r].clone()).collect(),
                        k,
                    ));
                } else {
                    acts.push(Action::Play(tracks.to_vec(), i));
                }
            }
        });
    });
    if !movable {
        row_drag::carry(ui, drag, drag_list);
    } else if let Some(d) = row_drag::feedback(
        ui,
        drag,
        drag_list,
        row_drag::Rows {
            top,
            first: 0,
            lowest: 0,
            end: n,
            accent: rows.accent,
            spaced: None,
        },
    ) {
        let whole = |r: usize| {
            shown
                .as_ref()
                .map_or(r, |s| s.get(r).copied().unwrap_or(tracks.len()))
        };
        acts.push(Action::PlaylistMove {
            from: whole(d.from),
            gap: whole(d.gap),
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn find_tools(
    ui: &mut Ui,
    find: &mut ListFind,
    sel: &mut Selection,
    page: &Page,
    tracks: &[Track],
    saved: &[PlaylistSort],
    busy: bool,
    sorting: bool,
    acts: &mut Vec<Action>,
    right: bool,
) {
    let layout = if right {
        egui::Layout::right_to_left(egui::Align::Center)
    } else {
        egui::Layout::left_to_right(egui::Align::Center)
    };

    ui.allocate_ui_with_layout(vec2(ui.available_width(), 38.0), layout, |ui| {
        if right {
            find_field(ui, find, sel, page, tracks);
        }
        match page {
            Page::Playlist(id) if !saved.is_empty() => {
                saved_sort_pill(ui, find, page, id, saved, busy, sorting, acts)
            }
            Page::Home
            | Page::Explore
            | Page::Mood(_)
            | Page::Search(_)
            | Page::Album(_)
            | Page::Playlist(_)
            | Page::Artist(_)
            | Page::Library(_)
            | Page::Settings
            | Page::JokerHub
            | Page::Tweaks
            | Page::TftComps => sort_pill(ui, find, page),
        }
        if !right {
            find_field(ui, find, sel, page, tracks);
        }
    });
}

fn find_field(
    ui: &mut Ui,
    find: &mut ListFind,
    sel: &mut Selection,
    page: &Page,
    tracks: &[Track],
) {
    if find.show(ui, page, tracks) && sel.page.as_ref() == Some(page) {
        sel.rows.clear();
        sel.anchor = None;
    }
}

const SORT_W: f32 = 175.0;

fn sort_options(page: &Page) -> Vec<(Sort, &'static str)> {
    let (own, newest_first) = match page {
        Page::Playlist(_) => (crate::tr!("ui-custom-order"), false),
        Page::Library(LibTab::Playlists) => {
            return vec![
                (Sort::Default, crate::tr!("ui-recent")),
                (Sort::Title, "A–Z"),
                (Sort::TitleDesc, "Z–A"),
            ];
        }
        Page::Home
        | Page::Explore
        | Page::Mood(_)
        | Page::Search(_)
        | Page::Album(_)
        | Page::Artist(_)
        | Page::Settings
        | Page::JokerHub
        | Page::Tweaks
        | Page::TftComps => {
            return Vec::new();
        }
    };
    let mut options = vec![(Sort::Default, own)];
    if newest_first {
        options.push((Sort::Reversed, crate::tr!("ui-oldest-first")));
    }
    options.extend([
        (Sort::Title, crate::tr!("ui-title")),
        (Sort::Artist, crate::tr!("ui-artist")),
        (Sort::Album, crate::tr!("ui-album")),
        (Sort::Duration, crate::tr!("ui-duration")),
    ]);
    options
}

fn sort_pill(ui: &mut Ui, find: &mut ListFind, page: &Page) {
    let options = sort_options(page);
    if options.is_empty() || find.holding(page) {
        return;
    }
    let now = find.sort(page);
    let label = match options
        .iter()
        .find(|(s, _)| *s == now && now != Sort::Default)
    {
        Some((_, name)) => tr!("ui-sort-by", name = *name),
        None => crate::tr!("ui-sort").to_owned(),
    };
    let resp = pill(ui, &label, None, false);
    widgets::menu_popup(&resp).show(|ui| {
        widgets::menu_body(ui, 190.0);
        for (s, name) in options {
            if widgets::menu_choice(ui, name, s == now) {
                find.set_sort(page, s);
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn saved_sort_pill(
    ui: &mut Ui,
    find: &mut ListFind,
    page: &Page,
    _id: &str,
    saved: &[PlaylistSort],
    busy: bool,
    sorting: bool,
    _acts: &mut Vec<Action>,
) {
    if find.holding(page) {
        return;
    }

    if find.sort(page) != Sort::Default {
        find.set_sort(page, Sort::Default);
    }

    let label = match saved.iter().find(|s| s.on && !s.manual) {
        _ if sorting => crate::tr!("ui-sorting").to_owned(),
        Some(s) => tr!("ui-sort-by", name = s.name.as_str()),
        None => crate::tr!("ui-sort").to_owned(),
    };
    let resp = ui
        .add_enabled_ui(!busy, |ui| pill(ui, &label, None, false))
        .inner;
    widgets::menu_popup(&resp).show(|ui| {
        widgets::menu_body(ui, 190.0);
        for s in saved {
            if widgets::menu_choice(ui, &s.name, s.on) && !s.on {}
        }
    });
}

fn select_pill(ui: &mut Ui, sel: &mut Selection, page: &Page) {
    let on = sel.on(page);
    if pill(
        ui,
        if on {
            crate::tr!("ui-done")
        } else {
            crate::tr!("ui-select")
        },
        Some(icon::LIST_CHECKS),
        false,
    )
    .clicked()
    {
        if on { sel.clear() } else { sel.start(page) }
    }
}

fn selectable<'a>(app: &'a App, page: &Page) -> Option<(&'a [Track], bool)> {
    match page {
        Page::Album(id) | Page::Playlist(id) => app.opened(id).map(|o| &o.c).map(|c| {
            (
                c.tracks.as_slice(),
                id.starts_with(crate::library::PLAYLIST_PREFIX) && !c.is_album,
            )
        }),
        Page::Home
        | Page::Explore
        | Page::Mood(_)
        | Page::Search(_)
        | Page::Artist(_)
        | Page::Library(_)
        | Page::Settings
        | Page::JokerHub
        | Page::Tweaks
        | Page::TftComps => None,
    }
}

fn selection_bar(app: &mut App, ctx: &egui::Context, page: &Page, area: Rect) {
    if !app.selection.on(page) {
        return;
    }
    let Some((tracks, own)) = selectable(app, page) else {
        return;
    };

    let shown = app.find.rows(page, tracks);
    let n = shown.as_ref().map_or(tracks.len(), Vec::len);

    let picked: Vec<Track> = match &shown {
        Some(s) => s
            .iter()
            .filter(|i| app.selection.rows.contains(i))
            .map(|&i| tracks[i].clone())
            .collect(),
        None => app
            .selection
            .rows
            .iter()
            .filter_map(|&i| tracks.get(i).cloned())
            .collect(),
    };
    let all = !picked.is_empty() && picked.len() == n;

    let wide = area.width() > 820.0;
    let button = |ui: &mut Ui, label: &str, glyph: char, primary: bool| {
        if wide {
            pill(ui, label, Some(glyph), primary)
        } else {
            widgets::icon_button(ui, glyph, 18.0, label, false)
        }
    };
    let mut acts = Vec::new();
    let mut toggle_all = false;
    let mut done = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    egui::Area::new(egui::Id::unique("selection-bar"))
        .order(egui::Order::Foreground)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(pos2(
            area.center().x,
            area.bottom() - 18.0 - app.page_insets[1],
        ))
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(theme::menu_fill_solid())
                .corner_radius(ui.visuals().menu_corner_radius)
                .inner_margin(egui::Margin {
                    left: 20,
                    right: 10,
                    top: 8,
                    bottom: 8,
                })
                .shadow(egui::epaint::Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 0,
                    color: theme::shade(0.45),
                })
                .show(ui, |ui| {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let count = if picked.is_empty() {
                            crate::tr!("ui-select-songs").to_owned()
                        } else {
                            tr!("ui-selected-count", count = picked.len())
                        };
                        ui.label(
                            RichText::new(count)
                                .font(theme::semibold(14.0))
                                .color(theme::text()),
                        );
                        ui.add_space(10.0);
                        if !picked.is_empty() {
                            if button(ui, crate::tr!("ui-add-playlist"), icon::LIST_PLUS, true)
                                .clicked()
                            {
                                acts.push(Action::AddToPlaylist(picked.clone()));
                            }
                            if own
                                && button(
                                    ui,
                                    crate::tr!("ui-remove-playlist"),
                                    icon::LIST_MINUS,
                                    false,
                                )
                                .clicked()
                            {
                                acts.push(Action::RemoveFromPlaylist(
                                    app.selection.rows.iter().copied().collect(),
                                ));
                            }
                            if button(ui, crate::tr!("ui-add-queue"), icon::LIST_MUSIC, false)
                                .clicked()
                            {
                                acts.extend(picked.iter().cloned().map(Action::Enqueue));
                            }
                        }
                        toggle_all = button(
                            ui,
                            if all {
                                crate::tr!("ui-select-none")
                            } else {
                                crate::tr!("ui-select-all")
                            },
                            icon::LIST_CHECKS,
                            false,
                        )
                        .clicked();
                        done |= widgets::icon_button(
                            ui,
                            icon::X,
                            18.0,
                            crate::tr!("ui-done-selecting"),
                            false,
                        )
                        .clicked();
                    });
                });
        });
    if toggle_all {
        let page = page.clone();
        app.selection.start(&page);
        if !all {
            app.selection.rows =
                shown.map_or_else(|| (0..n).collect(), |s| s.into_iter().collect());
        }
    }
    if done || !acts.is_empty() {
        app.selection.clear();
    }
    app.actions.extend(acts);
}

fn home(app: &mut App, ui: &mut Ui, now: f64) {
    if let Some(h) = &app.home
        && !h.chips.is_empty()
    {
        ui.add_space(6.0);
        let g = arrive::group(ui, "home-chips");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
            for (i, c) in h.chips.iter().enumerate() {
                if arrive::item(ui, g, i, 6.0, |ui| {
                    chip(ui, browse_label(&c.title), c.selected)
                })
                .clicked()
                {
                    let params = if c.selected { None } else { c.params.clone() };
                    app.actions.push(Action::HomeChip(params));
                }
            }
        });
    }

    if app
        .home
        .as_ref()
        .is_none_or(|h| app.home_loading && h.shelves.is_empty())
    {
        placeholder(app, ui, now, 3, CARD);
        return;
    }
    let rows = Rows::new(app, now);
    let Some(h) = &app.home else { return };
    if h.shelves.is_empty() {
        ui.add_space(40.0);
        ui.label(RichText::new(crate::tr!("nav-empty")).color(theme::text_dim()));
    }

    let chip = h
        .chips
        .iter()
        .find(|c| c.selected)
        .map(|c| c.title.as_str());
    for (i, s) in h.shelves.iter().enumerate() {
        let id = format!("{:?}", ("home", i, &s.title, chip));
        let title = match s.title.as_str() {
            "Listen again" => tr!("nav-listen-again"),
            "Quick picks" => tr!("nav-quick-picks"),
            "Your mixes" => tr!("nav-your-mixes"),
            _ => browse_label(&s.title),
        };
        match &s.kind {
            ShelfKind::Cards(cards) => {
                let cards: Vec<&Card> = cards
                    .iter()
                    .filter(|c| !matches!(&c.target, Target::Song(t) if !rows.shows(t)))
                    .collect();
                if cards.is_empty() {
                    continue;
                }
                let (strap, thumb) = if s.own {
                    (None, None)
                } else {
                    (s.strapline.as_deref(), s.strap_thumb.as_deref())
                };
                cards_shelf(ui, &mut app.actions, &id, title, strap, thumb, &cards);
            }
            ShelfKind::Songs { tracks, rows: n } => {
                song_grid(
                    ui,
                    &rows,
                    &mut app.actions,
                    &id,
                    title,
                    s.strapline.as_deref(),
                    tracks,
                    *n,
                    false,
                );
            }
        }
    }
    let loading_more = h.loading_more.is_some();
    if loading_more {
        widgets::skeleton(ui, now, 1, CARD);
    }
}

#[allow(clippy::too_many_arguments)]
fn cards_shelf(
    ui: &mut Ui,
    acts: &mut Vec<Action>,
    id: &str,
    title: &str,
    strap: Option<&str>,
    thumb: Option<&str>,
    cards: &[&Card],
) {
    let g = arrive::group(ui, id);
    let (l, r) = arrive::item(ui, g, 0, 10.0, |ui| {
        shelf_header(ui, title, strap, thumb, Some(shelf_arrows(ui, id, false)))
    });
    let nudge = r as i32 - l as i32;
    h_scroll(ui, id, nudge, cards.len(), CARD, 18.0, |ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        for (i, c) in cards.iter().enumerate() {
            arrive::item(ui, g, 1 + i, 16.0, |ui| card(ui, c, CARD, None, acts));
        }
    });
}

fn explore(app: &mut App, ui: &mut Ui, now: f64) {
    page_title(ui, crate::tr!("nav-explore"));
    if app.explore.is_none() {
        placeholder(app, ui, now, 2, CARD);
        return;
    }
    let Some(e) = &app.explore else { return };
    card_row(
        ui,
        "ex-new",
        { crate::tr!("nav-new-releases") },
        &e.new_albums,
        &mut app.actions,
    );
    for g in &e.moods {
        mood_grid(ui, g, &mut app.actions);
    }
}

fn browse_label(title: &str) -> &str {
    match title {
        "Moods & genres" => tr!("nav-mood-genres"),
        "Moods & moments" => tr!("mood-group-moments"),
        "Genres" => tr!("mood-group-genres"),
        "Autumn" => tr!("mood-autumn"),
        "Chill" => tr!("mood-chill"),
        "Commute" => tr!("mood-commute"),
        "Energize" => tr!("mood-energize"),
        "Feel good" => tr!("mood-feel-good"),
        "Focus" => tr!("mood-focus"),
        "Gaming" => tr!("mood-gaming"),
        "Party" => tr!("mood-party"),
        "Relax" => tr!("mood-relax"),
        "Romance" => tr!("mood-romance"),
        "Sad" => tr!("mood-sad"),
        "Sleep" => tr!("mood-sleep"),
        "Summer" => tr!("mood-summer"),
        "Winter" => tr!("mood-winter"),
        "Workout" => tr!("mood-workout"),
        "African" => tr!("genre-african"),
        "Arabic" => tr!("genre-arabic"),
        "Blues" => tr!("genre-blues"),
        "Bollywood & Indian" => tr!("genre-bollywood"),
        "Classical" => tr!("genre-classical"),
        "Country & Americana" => tr!("genre-country"),
        "Dance & electronic" => tr!("genre-dance"),
        "Decades" => tr!("genre-decades"),
        "Family" => tr!("genre-family"),
        "Folk & acoustic" => tr!("genre-folk"),
        "German hip-hop" => tr!("genre-german-hip-hop"),
        "German pop" => tr!("genre-german-pop"),
        "Hip-hop" => tr!("genre-hip-hop"),
        "Indie & alternative" => tr!("genre-indie"),
        "J-Pop" => tr!("genre-j-pop"),
        "Jazz" => tr!("genre-jazz"),
        "K-Pop" => tr!("genre-k-pop"),
        "Latin" => tr!("genre-latin"),
        "Mandopop & cantopop" => tr!("genre-mandopop"),
        "Metal" => tr!("genre-metal"),
        "Pop" => tr!("genre-pop"),
        "R&B & soul" => tr!("genre-rnb"),
        "Reggae & caribbean" => tr!("genre-reggae"),
        "Rock" => tr!("genre-rock"),
        "Schlager" => tr!("genre-schlager"),
        "Soundtracks & musicals" => tr!("genre-soundtracks"),
        "Throwback" => tr!("home-throwback"),
        "Song mixes" => tr!("home-song-mixes"),
        _ => title,
    }
}

fn mood_grid(ui: &mut Ui, g: &crate::ytm::MoodGroup, acts: &mut Vec<Action>) {
    let arr = arrive::group(ui, ("moods", &g.title));
    arrive::item(ui, arr, 0, 10.0, |ui| {
        shelf_header(ui, browse_label(&g.title), None, None, None)
    });
    let gap = 14.0;
    let w = ui.available_width();
    let cols = ((w + gap) / (190.0 + gap)).floor().max(1.0);

    let bw = ((w - gap * (cols - 1.0)) / cols - 0.5).max(60.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        for (i, m) in g.moods.iter().enumerate() {
            if arrive::item(ui, arr, 1 + i / 2, 10.0, |ui| mood_button(ui, m, bw)).clicked() {
                acts.push(Action::Go(Page::Mood(m.params.clone())));
            }
        }
    });
}

fn mood_button(ui: &mut Ui, m: &crate::ytm::Mood, w: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 48.0), Sense::click());
    let title = browse_label(&m.title);
    let resp = named(resp, title).on_hover_cursor(egui::CursorIcon::PointingHand);
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.15);
    let radius = (crate::preset::active().chrome.radius * 0.4).clamp(4.0, 12.0) as u8;
    let p = ui.painter();
    p.rect_filled(rect, radius, theme::glass(0.08 + 0.06 * h));
    let [_, r, g, b] = m.color.to_be_bytes();
    let stripe = Rect::from_min_size(rect.min, vec2(6.0, rect.height()));
    p.rect_filled(
        stripe,
        egui::CornerRadius {
            nw: radius,
            sw: radius,
            ne: 0,
            se: 0,
        },
        Color32::from_rgb(r, g, b),
    );
    let font = theme::semibold(14.5);
    let y = rect.center().y - ui.fonts_mut(|f| f.row_height(&font)) / 2.0;
    widgets::text_at(
        ui,
        pos2(rect.left() + 20.0, y),
        title,
        font,
        theme::text(),
        w - 28.0,
    );
    resp
}

fn mood(app: &mut App, ui: &mut Ui, params: &str, now: f64) {
    let Some(m) = app.mood.as_ref().filter(|m| m.params == params) else {
        placeholder(app, ui, now, 3, CARD);
        return;
    };
    page_title(ui, browse_label(&m.title));
    let rows = Rows::new(app, now);
    for (i, s) in m.shelves.iter().enumerate() {
        let id = format!("{:?}", ("mood", i, &s.title, params));
        match &s.kind {
            ShelfKind::Cards(cards) => {
                let cards: Vec<&Card> = cards
                    .iter()
                    .filter(|c| !matches!(&c.target, Target::Song(t) if !rows.shows(t)))
                    .collect();
                if !cards.is_empty() {
                    cards_shelf(
                        ui,
                        &mut app.actions,
                        &id,
                        &s.title,
                        s.strapline.as_deref(),
                        s.strap_thumb.as_deref(),
                        &cards,
                    );
                }
            }
            ShelfKind::Songs { tracks, rows: n } => {
                song_grid(
                    ui,
                    &rows,
                    &mut app.actions,
                    &id,
                    &s.title,
                    s.strapline.as_deref(),
                    tracks,
                    *n,
                    false,
                );
            }
        }
    }
}

pub(super) fn page_title(ui: &mut Ui, title: &str) {
    ui.add_space(14.0);
    ui.label(
        RichText::new(title)
            .font(theme::bold(34.0))
            .color(theme::text()),
    );
}

fn show_all_pill(ui: &mut Ui) -> bool {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        pill(ui, crate::tr!("nav-show-all"), None, false).clicked()
    })
    .inner
}

fn search_heading(ui: &mut Ui, title: &str, show_all: bool) -> bool {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(theme::bold(24.0)));
        show_all && show_all_pill(ui)
    })
    .inner
}

fn search_all(app: &mut App, ui: &mut Ui, q: &str, section: SearchSection, pick: bool, now: f64) {
    let scope = app.scope_for(q);
    if shown_results(&app.search, q).is_none() {
        placeholder(app, ui, now, 2, CARD);
        return;
    }
    let rows = Rows::new(app, now);
    let current = app.playing_song();
    let Some(r) = shown_results(&app.search, q) else {
        return;
    };
    let (title, found, more, loading) = match section {
        SearchSection::Songs => (
            crate::tr!("nav-songs"),
            &r.tracks,
            r.tracks_more.is_some(),
            r.tracks_more_loading,
        ),
    };
    let found: Vec<&Track> = found.iter().filter(|t| rows.shows(t)).collect();
    let acts = &mut app.actions;
    let drag = &mut app.row_drag;
    let mut close = false;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.set_min_height(38.0);
        if widgets::icon_button(ui, icon::CHEVRON_LEFT, 20.0, crate::tr!("nav-back"), false)
            .clicked()
        {
            close = true;
        }
        ui.label(RichText::new(title).font(theme::bold(24.0)));
        if !pick
            && section == SearchSection::Songs
            && !found.is_empty()
            && pill(ui, crate::tr!("ui-play"), Some(icon::PLAY), true).clicked()
        {
            acts.push(Action::PlayFound(
                found.iter().map(|&t| t.clone()).collect(),
                0,
            ));
        }
    });
    ui.add_space(10.0);
    let list = egui::Id::unique(("search-all", section));
    let g = arrive::group(ui, ("search-all", section));
    for (i, t) in found.iter().copied().enumerate() {
        ui.push_id(i, |ui| {
            row_drag::grip(ui, drag, list, i, t);
            let o = RowOpts {
                pick,
                ..rows.opts(t, None, section == SearchSection::Songs)
            };
            if arrive::item(ui, g, i, 10.0, |ui| track_row(ui, t, &o, acts)).clicked() {
                acts.push(search_play(t, pick, &current));
            }
        });
    }
    row_drag::carry(ui, drag, list);

    let mut load = false;
    if more {
        let top = ui.cursor().top();
        widgets::skeleton_rows(ui, now, 2);
        let near = Rect::from_x_y_ranges(ui.max_rect().x_range(), top - 600.0..=ui.cursor().top());
        load = !loading && ui.is_rect_visible(near);
    }
    if close {
        app.show_search_all(None);
    } else if load {
        search_more(app, q, scope, section);
    }
}

fn search_more(app: &mut App, q: &str, scope: Scope, section: SearchSection) {
    if scope != Scope::Everywhere {
        return;
    }
    let Some(r) = app.search.as_mut().filter(|r| r.query == q) else {
        return;
    };
    let (more, loading) = match section {
        SearchSection::Songs => (&r.tracks_more, &mut r.tracks_more_loading),
    };
    if let Some(token) = more.clone().filter(|_| !*loading) {
        *loading = true;
        app.backend.request(crate::backend::Req::SearchMore {
            query: q.to_owned(),
            scope,
            section,
            token,
        });
    }
}

fn shown_results<'a>(search: &'a Option<SearchResults>, q: &str) -> Option<&'a SearchResults> {
    search.as_ref().filter(|r| r.query == q)
}

const TOP_RESULT_W: f32 = 420.0;
const TOP_RESULT_GAP: f32 = 24.0;

const SONGS_MIN_W: f32 = 320.0;

fn top_result(ui: &mut Ui, c: &Card, pick: bool, acts: &mut Vec<Action>) {
    ui.vertical(|ui| {
        ui.label(RichText::new(crate::tr!("nav-top-result")).font(theme::bold(24.0)));
        ui.add_space(8.0);

        let w = ui.available_width().clamp(260.0, TOP_RESULT_W);
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 236.0), Sense::click());
        let resp = named(resp, &c.title).on_hover_cursor(egui::CursorIcon::PointingHand);
        let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.contains_pointer(), 0.2);
        ui.painter()
            .rect_filled(rect, 14.0, theme::glass(0.07 + 0.05 * h));
        let img = Rect::from_min_size(rect.min + vec2(20.0, 20.0), Vec2::splat(110.0));
        paint_cover(
            ui,
            img,
            &c.thumbs,
            if c.round { 55.0 } else { theme::card_radius() },
            1.0,
        );
        let x = rect.left() + 20.0;
        widgets::text_at(
            ui,
            pos2(x, img.bottom() + 16.0),
            &c.title,
            theme::bold(26.0),
            theme::text(),
            rect.width() - 40.0,
        );
        widgets::linked_text(
            ui,
            pos2(x, img.bottom() + 52.0),
            &c.subtitle,
            &c.links,
            theme::regular(14.0),
            theme::text_dim(),
            rect.width() - 40.0,
            acts,
        );

        let pc = rect.right_bottom() + vec2(-44.0, -44.0 + 6.0 * (1.0 - h));
        let pr = Rect::from_center_size(pc, Vec2::splat(52.0));
        let active = widgets::active_state(ui, &c.target);
        let playing = active == Some(true);
        let label = if playing {
            tr!("player-pause-item", title = c.title.as_str())
        } else {
            tr!("player-play-item", title = c.title.as_str())
        };
        let p = named(
            ui.interact(pr, resp.id.with("play"), Sense::click()),
            &label,
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter()
            .circle_filled(pc, 26.0, theme::with_alpha(Color32::WHITE, 0.4 + 0.6 * h));
        widgets::play_pause_glyph(ui, pc, 10.0, Color32::from_gray(15), playing);
        let behavior = if matches!(c.target, Target::Song(_)) {
            egui::PopupCloseBehavior::CloseOnClickOutside
        } else {
            egui::PopupCloseBehavior::CloseOnClick
        };

        widgets::right_click_menu(&resp)
            .close_behavior(behavior)
            .show(|ui| widgets::card_menu_contents(ui, c, None, acts));
        if p.clicked() {
            acts.push(match &c.target {
                _ if active.is_some() => Action::TogglePlay,
                Target::Song(t) => Action::Open(Target::Song(t.clone())),
                t => Action::PlayCollection(t.clone(), false),
            });
        } else if resp.clicked() {
            acts.push(match &c.target {
                Target::Song(t) if pick => Action::Open(Target::Song(t.clone())),
                t => Action::Open(t.clone()),
            });
        }
    });
}

fn collection(app: &mut App, ui: &mut Ui, id: &str, now: f64) {
    if app.opened(id).is_none() {
        placeholder(app, ui, now, 1, 232.0);
        return;
    }
    let rows = Rows::new(app, now);
    let Some(o) = app.lists.get(id) else { return };

    app.find.hold(&app.page, !o.complete);
    let (c, more) = (&o.c, app.receiving(id));

    let sorting = app.sorting.contains_key(id);
    let busy = sorting || app.lists.loading(id) || app.lists.moving(id);
    let acts = &mut app.actions;
    let tracks = &c.tracks;
    let is_album = c.is_album;
    let look = &crate::preset::active();

    if let Some(a) = look.app.immersive_header {
        let top = ui.cursor().min;
        let band = Rect::from_min_max(
            pos2(ui.max_rect().left(), top.y),
            pos2(ui.max_rect().right(), top.y + 340.0),
        );

        let shown =
            look.app.header_image_alpha.unwrap_or(a) * if theme::light() { 0.35 } else { 1.0 };
        widgets::paint_cover_fill(
            ui,
            band,
            &c.thumbs,
            theme::with_alpha(Color32::WHITE, shown),
        );
        match look.app.header_gradient {
            Some([from, to]) => {
                super::shell::vgradient(ui.painter(), band, theme::shade(from), theme::shade(to))
            }
            None => super::shell::vgradient(ui.painter(), band, Color32::TRANSPARENT, look.solid()),
        }
    }
    ui.add_space(18.0);

    let local_playlist = id.starts_with(crate::library::PLAYLIST_PREFIX);
    let editable = local_playlist && !is_album;
    ui.horizontal_top(|ui| {
        let (img, img_resp) = ui.allocate_exact_size(
            Vec2::splat(232.0),
            if editable {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let img = if look.app.header_art_hover != 1.0 {
            Rect::from_center_size(
                img.center(),
                img.size()
                    * (1.0
                        + (look.app.header_art_hover - 1.0)
                            * theme::anim_bool(ui.ctx(), "header-art-h", img_resp.hovered(), 0.2)),
            )
        } else {
            img
        };
        let [sy, sb, sa] = look.app.header_art_shadow.unwrap_or([0.0, 40.0, 0.5]);
        widgets::soft_shadow(ui, img.translate(vec2(0.0, sy)), 10.0, sb, sa);
        paint_cover(ui, img, &c.thumbs, theme::card_radius() + 2.0, 1.0);

        if editable {
            let resp = widgets::named(img_resp, tr!("dialog-edit-playlist"))
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let h = theme::anim_bool(
                ui.ctx(),
                resp.id.with("edit"),
                resp.hovered() || resp.has_focus(),
                0.15,
            );
            if h > 0.0 {
                ui.painter()
                    .rect_filled(img, theme::card_radius() + 2.0, theme::shade(0.45 * h));
                super::vector::pencil(ui, img.center(), 36.0, theme::with_alpha(Color32::WHITE, h));
            }
            if resp.clicked() {
                acts.push(Action::EditPlaylist);
            }
        }
        ui.add_space(26.0);
        ui.vertical(|ui| {
            let full = ui.available_width();
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.set_max_width(full.min(760.0));
                let kind = if is_album {
                    tr!("ui-album")
                } else {
                    tr!("ui-playlist")
                };
                ui.label(
                    RichText::new(kind.to_uppercase())
                        .font(theme::semibold(12.0))
                        .color(theme::text_dim()),
                );
                ui.label(
                    RichText::new(&c.title)
                        .font(theme::weighted(
                            look.app.header_title_weight,
                            look.app.header_title_px,
                        ))
                        .color(theme::text()),
                );
                ui.add_space(2.0);
                if !local_playlist {
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
                    widgets::linked_text(
                        ui,
                        r.min,
                        &c.byline(),
                        &c.artists,
                        theme::regular(15.0),
                        theme::text_dim(),
                        r.width(),
                        acts,
                    );
                }
                let total: u32 = tracks.iter().filter_map(|t| t.duration).sum();
                if total > 0 {
                    ui.label(
                        RichText::new(format!(
                            "{} • {}",
                            c.item_count(tracks.len() as u64),
                            tr!("keyl-duration-minutes", count = total / 60)
                        ))
                        .font(theme::regular(13.5))
                        .color(theme::text_faint()),
                    );
                }
                if let Some(d) = c.description.as_deref().filter(|d| !d.trim().is_empty()) {
                    ui.add_space(6.0);
                    let trimmed = d.trim();
                    let g = widgets::galley_wrapped(
                        ui,
                        trimmed,
                        theme::regular(13.5),
                        theme::text_dim(),
                        ui.available_width(),
                        2,
                    );
                    let resp = ui.label(g.clone());
                    if widgets::is_elided(&g, trimmed) {
                        resp.on_hover_text(trimmed);
                    }
                }
            });
            ui.add_space(16.0);

            const BUTTONS_W: f32 = 820.0;
            let tools_w = super::find::BOX_W + if is_album { 0.0 } else { SORT_W };
            let beside = full >= BUTTONS_W + tools_w;
            let page = &app.page;
            let (selection, find) = (&mut app.selection, &mut app.find);
            ui.horizontal(|ui| {
                let width = if beside { full - tools_w - 16.0 } else { full };
                ui.allocate_ui_with_layout(
                    vec2(width, 38.0),
                    egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true),
                    |ui| {
                        ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
                        let target = if is_album {
                            Target::Album(id.to_owned())
                        } else {
                            Target::Playlist(id.to_owned())
                        };
                        play_pill(ui, acts, &target, tracks, find, page);
                        if pill(ui, crate::tr!("ui-shuffle"), Some(icon::SHUFFLE), false).clicked()
                            && !tracks.is_empty()
                        {
                            acts.push(Action::Shuffle(tracks.clone()));
                        }
                        if !tracks.is_empty() {
                            select_pill(ui, selection, page);
                        }

                        let own = local_playlist && !is_album;
                        let can_delete = own;
                        let more = widgets::more_pill(ui, crate::tr!("ui-more-options"));
                        widgets::menu_popup(&more).show(|ui| {
                            widgets::menu_body(ui, 190.0);
                            if super::actions::shareable(&target)
                                && widgets::menu_action(
                                    ui,
                                    Some(icon::LINK),
                                    crate::tr!("ui-share"),
                                )
                            {
                                acts.push(Action::Share(target.clone()));
                            }
                            if !is_album
                                && widgets::menu_action(
                                    ui,
                                    None,
                                    crate::tr!("transfer-export-playlist"),
                                )
                            {
                                acts.push(Action::ExportPlaylist(id.to_owned(), c.title.clone()));
                            }
                            if own
                                && widgets::menu_action(
                                    ui,
                                    Some(icon::SETTINGS),
                                    crate::tr!("ui-edit"),
                                )
                            {
                                acts.push(Action::EditPlaylist);
                            }
                            if can_delete
                                && widgets::menu_action(
                                    ui,
                                    Some(icon::TRASH_2),
                                    crate::tr!("ui-delete"),
                                )
                            {
                                acts.push(Action::DeletePlaylist);
                            }
                        });
                    },
                );
                if beside {
                    find_tools(
                        ui, find, selection, page, tracks, &c.sorts, busy, sorting, acts, true,
                    );
                }
            });
            if !beside {
                ui.add_space(10.0);
                find_tools(
                    ui, find, selection, page, tracks, &c.sorts, busy, sorting, acts, false,
                );
            }
        });
    });
    ui.add_space(26.0);
    let number = |i: usize, t: &Track| is_album.then(|| t.track_nr.map_or(i + 1, |n| n as usize));
    let own = id.starts_with(crate::library::PLAYLIST_PREFIX) && !is_album;

    let movable = own
        && o.complete
        && !app.lists.loading(id)
        && !matches!(id, "LM" | "SE")
        && c.sorts.iter().all(|s| !s.on || s.manual);
    list(
        ui,
        &rows,
        tracks,
        !is_album,
        number,
        ListCtx {
            sel: &mut app.selection,
            find: &app.find,
            drag: &mut app.row_drag,
            movable,
            page: &app.page,
            own,
        },
        acts,
    );
    if more {
        widgets::skeleton_rows(ui, now, 3);
    }
}

fn artist(app: &mut App, ui: &mut Ui, id: &str, now: f64) {
    if app.artist.as_ref().is_none_or(|a| a.id != id) {
        placeholder(app, ui, now, 2, CARD);
        return;
    }
    let rows = Rows::new(app, now);
    let accent = app.accent_color();
    let Some(a) = &app.artist else { return };
    let acts = &mut app.actions;
    let drag = &mut app.row_drag;
    let top: Vec<Track> = a.top.iter().filter(|t| rows.shows(t)).cloned().collect();
    let top = &top;

    let header_tracks: Vec<Track> = top.clone();

    let w = ui.available_width();
    let hero_h = (w * 0.34).clamp(240.0, 380.0);
    let (hero, _) = ui.allocate_exact_size(vec2(w, hero_h), Sense::hover());
    if let Some(t) = a.banner.iter().max_by_key(|t| t.width) {
        let img_ratio = if t.height > 0 {
            t.width as f32 / t.height as f32
        } else {
            16.0 / 9.0
        };

        let vis_h = (img_ratio / (w / hero_h)).min(1.0);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, vis_h));
        ui.painter()
            .rect_filled(hero, 14.0, theme::glass_panel(0.07));
        widgets::paint_remote(ui, &t.url, hero, 14.0, uv, Color32::WHITE);
    } else {
        ui.painter()
            .rect_filled(hero, 14.0, theme::with_alpha(accent, 0.25));
    }

    let [from, to] = crate::preset::active()
        .app
        .header_gradient
        .unwrap_or([0.0, 0.85])
        .map(|a| a.clamp(0.0, 1.0));
    let wash = egui::Rangef::new(hero.center().y - 40.0, hero.bottom());
    super::shell::picture_wash(
        ui.painter(),
        hero,
        egui::CornerRadius::same(14),
        14.0,
        wash,
        from,
        to,
    );
    let base = hero.left_bottom() + vec2(28.0, -30.0);

    let t = egui::remap_clamp(base.y - 10.0, wash.min..=wash.max, 0.0..=1.0);
    let scrim = 1.0 - (1.0 - 0.85 * t) / (1.0 - egui::lerp(from..=to, t)).max(1e-3);
    if scrim > 0.002 {
        super::shell::picture_wash(
            ui.painter(),
            hero,
            egui::CornerRadius::same(14),
            14.0,
            egui::Rangef::new(base.y - 210.0, base.y - 110.0),
            0.0,
            scrim,
        );
    }
    ui.painter().text(
        base - vec2(0.0, 44.0),
        Align2::LEFT_BOTTOM,
        &a.name,
        theme::bold(58.0),
        Color32::WHITE,
    );
    if let Some(s) = a.subscribers {
        ui.painter().text(
            base - vec2(0.0, 18.0),
            Align2::LEFT_BOTTOM,
            crate::tr!(
                "status-subscribers",
                count = s,
                shown = crate::i18n::decimal(&compact(s))
            ),
            theme::regular(14.0),
            theme::text_dim(),
        );
    }
    ui.add_space(18.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        play_pill(
            ui,
            acts,
            &Target::Artist(id.to_owned()),
            &header_tracks,
            &app.find,
            &app.page,
        );
        if pill(ui, crate::tr!("ui-shuffle"), Some(icon::SHUFFLE), false).clicked()
            && !header_tracks.is_empty()
        {
            acts.push(Action::Shuffle(header_tracks.clone()));
        }
    });
    if !top.is_empty() {
        ui.add_space(26.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(crate::tr!("nav-top-songs"))
                    .font(theme::bold(24.0))
                    .color(theme::text()),
            );
            if let Some(pl) = &a.top_playlist {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if pill(ui, crate::tr!("nav-show-all"), None, false).clicked() {
                        acts.push(Action::Open(Target::Playlist(pl.clone())));
                    }
                });
            }
        });
        ui.add_space(12.0);

        let list = egui::Id::unique(("artist-top", id));

        let cols = crate::preset::active().app.top_songs_cols.clamp(1, 2) as usize;
        if cols == 2 && ui.available_width() >= 900.0 {
            let shown = top.len().min(8);
            ui.columns(2, |c| {
                for (i, t) in top.iter().enumerate().take(shown) {
                    c[i % 2].push_id(i, |ui| {
                        row_drag::grip(ui, drag, list, i, t);
                        let o = RowOpts {
                            ..rows.opts(t, None, true)
                        };
                        if track_row(ui, t, &o, acts).clicked() {
                            acts.push(Action::Play(top.clone(), i));
                        }
                    });
                }
            });
        } else {
            for (i, t) in top.iter().enumerate().take(5) {
                ui.push_id(i, |ui| {
                    row_drag::grip(ui, drag, list, i, t);
                    let o = RowOpts {
                        ..rows.opts(t, None, true)
                    };
                    if track_row(ui, t, &o, acts).clicked() {
                        acts.push(Action::Play(top.clone(), i));
                    }
                });
            }
        }
        row_drag::carry(ui, drag, list);
    }
    card_row(
        ui,
        &format!("a-albums-{id}"),
        crate::tr!("nav-albums-singles"),
        &a.albums,
        acts,
    );
    let library: Vec<&Card> = a
        .library
        .iter()
        .filter(|c| !matches!(&c.target, Target::Song(t) if !rows.shows(t)))
        .collect();
    if !library.is_empty() {
        cards_shelf(
            ui,
            acts,
            &format!("a-lib-{id}"),
            crate::tr!("nav-from-library"),
            None,
            None,
            &library,
        );
    }
    card_row(
        ui,
        &format!("a-pl-{id}"),
        crate::tr!("nav-featured-on"),
        &a.playlists,
        acts,
    );
    card_row(
        ui,
        &format!("a-sim-{id}"),
        crate::tr!("nav-similar-artists"),
        &a.similar,
        acts,
    );
    if let Some(d) = a.description.as_deref().filter(|d| !d.trim().is_empty()) {
        shelf_header(ui, crate::tr!("settings-about"), None, None, None);
        let trimmed = d.trim();
        let g = widgets::galley_wrapped(
            ui,
            trimmed,
            theme::regular(14.5),
            theme::text_dim(),
            ui.available_width().min(820.0),
            8,
        );
        let resp = ui.label(g.clone());
        if widgets::is_elided(&g, trimmed) {
            resp.on_hover_text(trimmed);
        }
    }
}

fn library(app: &mut App, ui: &mut Ui, tab: LibTab, now: f64) {
    page_title(ui, tr!("nav-library"));
    ui.add_space(12.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        for t in LibTab::ALL {
            if chip(ui, t.label(), tab == t).clicked() {
                if tab == t {
                    app.refresh();
                } else {
                    app.page = Page::Library(t);
                    app.page_loaded();
                }
            }
        }
    });
    ui.add_space(12.0);

    let grid = |ui: &mut Ui,
                cards: &[Card],
                order: &[usize],
                pinned: Option<&[String]>,
                acts: &mut Vec<Action>| {
        let g = arrive::group(ui, "library-grid");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(20.0, 22.0);
            for (k, &i) in order.iter().enumerate() {
                let pin = pinned
                    .map(|p| matches!(&cards[i].target, Target::Playlist(id) if p.contains(id)));
                arrive::item(ui, g, k, 16.0, |ui| card(ui, &cards[i], CARD, pin, acts));
            }
        });
    };
    let _ = Rows::new(app, now);
    {
        {
            if app.library.is_none() {
                placeholder(app, ui, now, 2, CARD);
                return;
            }
            let Some(lib) = &app.library else { return };
            let cards: Vec<crate::model::Card> = match tab {
                LibTab::Playlists => lib
                    .playlists
                    .iter()
                    .filter(|card| !app.is_empty_playlist(card))
                    .cloned()
                    .collect(),
            };
            let page = app.page.clone();
            ui.horizontal(|ui| {
                if tab == LibTab::Playlists
                    && pill(ui, crate::tr!("ui-new-playlist"), None, false).clicked()
                {
                    app.actions.push(Action::NewPlaylist(Vec::new()));
                }
                if tab == LibTab::Playlists {
                    ui.menu_button("Thư viện JSON", |ui| {
                        if ui.button("Xuất JSON").clicked() {
                            ui.close();
                            let path = rfd::FileDialog::new()
                                .add_filter("JSON", &["json"])
                                .set_file_name("library.json")
                                .save_file();
                            if let Some(path) = path {
                                match app.local_library.export_to(&path) {
                                    Ok(()) => app.toast("Đã xuất thư viện JSON".to_owned()),
                                    Err(error) => {
                                        app.toast(format!("Không thể xuất thư viện: {error}"))
                                    }
                                }
                            }
                        }
                        if ui.button("Nhập JSON").clicked() {
                            ui.close();
                            let path = rfd::FileDialog::new()
                                .add_filter("JSON", &["json"])
                                .pick_file();
                            if let Some(path) = path {
                                match crate::library::LocalLibrary::import_from(&path) {
                                    Ok(library) => {
                                        app.local_library = library;
                                        app.persist_local_library();
                                        app.sync_local_library();
                                        app.toast("Đã nhập thư viện JSON".to_owned());
                                    }
                                    Err(error) => {
                                        app.toast(format!("Không thể nhập thư viện: {error}"))
                                    }
                                }
                            }
                        }
                    });
                }
                if !cards.is_empty() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        sort_pill(ui, &mut app.find, &page)
                    });
                }
            });
            ui.add_space(14.0);
            let pinned = (tab == LibTab::Playlists).then_some(app.pinned.as_slice());
            let order = super::collections::pinned_first(
                pinned.unwrap_or_default(),
                &cards,
                app.find.cards(&page, &cards),
            );
            grid(ui, &cards, &order, pinned, &mut app.actions);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum SettingsTab {
    Playback,
    Sound,
    Equalizer,
    Lyrics,
    Discord,
    #[default]
    General,
    Advanced,
    About,
}

enum TabIcon {
    Glyph(char),
    Path(&'static str),
}

mod tab_icons {
    pub const GAMEPAD: &str = "M6 11h4M8 9v4M15 12h.01M18 10h.01M17.32 5H6.68a4 4 0 0 0-3.978 3.59c-.006.052-.01.101-.017.152C2.604 9.416 2 14.456 2 16a3 3 0 0 0 3 3c1 0 1.5-.5 2-1l1.414-1.414A2 2 0 0 1 9.828 16h4.344a2 2 0 0 1 1.414.586L17 18c.5.5 1 1 2 1a3 3 0 0 0 3-3c0-1.545-.604-6.584-.685-7.258-.007-.05-.011-.1-.017-.151A4 4 0 0 0 17.32 5z";
    pub const SLIDERS: &str =
        "M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3M2 14h4M10 8h4M18 16h4";
    pub const WRENCH: &str = "M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z";
    pub const INFO: &str = "M2 12a10 10 0 1 0 20 0a10 10 0 1 0-20 0M12 16v-4M12 8h.01";
}

impl SettingsTab {
    pub(super) const ALL: [Self; 8] = [
        Self::Playback,
        Self::Sound,
        Self::Equalizer,
        Self::Lyrics,
        Self::Discord,
        Self::General,
        Self::Advanced,
        Self::About,
    ];

    fn groups() -> [(&'static str, &'static [Self]); 2] {
        use SettingsTab::*;
        [
            (
                tr!("settings-group-listening"),
                &[Playback, Sound, Equalizer, Lyrics],
            ),
            (
                tr!("settings-group-app"),
                &[General, Discord, Advanced, About],
            ),
        ]
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Playback => tr!("settings-playback"),
            Self::Sound => tr!("settings-sound"),
            Self::Equalizer => tr!("settings-equalizer"),
            Self::Lyrics => tr!("settings-lyrics"),
            Self::Discord => "Discord",
            Self::General => tr!("settings-general"),
            Self::Advanced => tr!("settings-advanced"),
            Self::About => tr!("settings-about"),
        }
    }

    fn icon(self) -> TabIcon {
        use TabIcon::{Glyph, Path};
        match self {
            Self::Playback => Glyph(icon::PLAY),
            Self::Sound => Glyph(icon::VOLUME_2),
            Self::Equalizer => Path(tab_icons::SLIDERS),
            Self::Lyrics => Glyph(icon::MIC_VOCAL),
            Self::Discord => Path(tab_icons::GAMEPAD),
            Self::General => Glyph(icon::SETTINGS),
            Self::Advanced => Path(tab_icons::WRENCH),
            Self::About => Path(tab_icons::INFO),
        }
    }

    fn paint_icon(self, ui: &Ui, center: egui::Pos2, size: f32, color: Color32) {
        match self.icon() {
            TabIcon::Glyph(g) => widgets::icon_at(ui, center, g, size, color),
            TabIcon::Path(d) => super::vector::lucide(ui, d, center, size, color),
        }
    }
}

#[derive(Default)]
struct SettingsFilter {
    words: Vec<String>,
    section: String,
    tab: &'static str,
    in_section: usize,
    total: usize,
}

thread_local! {
    static FILTER: RefCell<SettingsFilter> = RefCell::default();
}

fn words_match(words: &[String], section: &str, text: &str) -> bool {
    let (section, text) = (section.to_lowercase(), text.to_lowercase());
    words
        .iter()
        .all(|w| section.contains(w.as_str()) || text.contains(w.as_str()))
}

pub(super) fn filtering() -> bool {
    FILTER.with_borrow(|f| !f.words.is_empty())
}

fn filter_hit(text: &str) -> bool {
    FILTER.with_borrow(|f| f.words.is_empty() || words_match(&f.words, &f.section, text))
}

pub(super) fn filter_show(ui: &mut Ui, text: &str) -> bool {
    if !filtering() {
        return true;
    }
    if !filter_hit(text) {
        return false;
    }
    let first = FILTER.with_borrow_mut(|f| {
        f.in_section += 1;
        f.total += 1;
        f.in_section == 1
    });
    if !first {
        divider_line(ui);
    }
    true
}

const SETTINGS_NARROW: f32 = 860.0;

const SETTINGS_MAX: Vec2 = vec2(1180.0, 860.0);
const SETTINGS_NAV: f32 = 236.0;
const SETTINGS_HEAD: f32 = 56.0;
const SETTINGS_COLUMN: f32 = 760.0;
const SETTINGS_SEARCH_H: f32 = 34.0;

#[cfg(test)]
mod settings_search_tests;

#[cfg(test)]
mod eq_preset_tests;
