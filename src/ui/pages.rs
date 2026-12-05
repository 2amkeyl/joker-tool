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
            Page::Quest => crate::joker::ui::page(
                &mut app.joker,
                &app.backend,
                ui,
                crate::joker::ui::FeaturePage::Quest,
            ),
            Page::Badge => crate::joker::ui::page(
                &mut app.joker,
                &app.backend,
                ui,
                crate::joker::ui::FeaturePage::Badge,
            ),
            Page::HypeSquad => crate::joker::ui::page(
                &mut app.joker,
                &app.backend,
                ui,
                crate::joker::ui::FeaturePage::HypeSquad,
            ),
        }
        ui.add_space(40.0 + insets[1]);
    });
    app.page_scrolled = out.state.clamped_offset().y;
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
            | Page::Quest
            | Page::Badge
            | Page::HypeSquad => sort_pill(ui, find, page),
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
        | Page::Quest
        | Page::Badge
        | Page::HypeSquad => {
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
        | Page::Quest
        | Page::Badge
        | Page::HypeSquad => None,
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

fn search(app: &mut App, ui: &mut Ui, q: &str, now: f64) {
    let pick = false;
    if let Some(section) = app.search_all_shown() {
        search_all(app, ui, q, section, pick, now);
        return;
    }
    let scope = app.scope_for(q);
    if shown_results(&app.search, q).is_none() {
        placeholder(app, ui, now, 2, CARD);
        return;
    }
    let rows = Rows::new(app, now);

    let current = app.playing_song();
    let play = |t: &Track| search_play(t, pick, &current);
    let Some(r) = shown_results(&app.search, q) else {
        return;
    };

    let mut show_all: Option<SearchSection> = None;
    let acts = &mut app.actions;

    let drag = &mut app.row_drag;
    let ids = |section: &str| egui::Id::unique(("search", section));

    let shelf = |name: &str| format!("s-{name}-{scope:?}-{q}");
    let tracks: Vec<&Track> = r.tracks.iter().filter(|t| rows.shows(t)).collect();

    let more = r.tracks_more.is_some();
    if !more
        && tracks.is_empty()
        && r.artists.is_empty()
        && r.albums.is_empty()
        && r.playlists.is_empty()
        && r.community.is_empty()
    {
        page_title(ui, crate::tr!("nav-no-results"));
        return;
    }
    ui.add_space(8.0);

    let top_card = |ui: &mut Ui, acts: &mut Vec<Action>| {
        if let Some(top) = r
            .artists
            .first()
            .filter(|a| a.title.eq_ignore_ascii_case(q.trim()))
        {
            top_result(ui, top, false, acts);
        } else if let Some(t) = tracks.first().copied() {
            let c = Card {
                title: t.title.clone(),
                subtitle: format!("{} • {}", tr!("ui-song"), t.artist_line()),
                thumbs: t.thumbs.clone(),
                target: Target::Song(t.clone()),
                round: false,
                links: t.artists.clone(),
            };
            top_result(ui, &c, pick, acts);
        }
    };
    let mut songs = |ui: &mut Ui, acts: &mut Vec<Action>| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                if !pick && !tracks.is_empty() {
                    ui.set_min_height(38.0);
                }
                ui.label(RichText::new(crate::tr!("nav-songs")).font(theme::bold(24.0)));

                if !pick
                    && !tracks.is_empty()
                    && pill(ui, crate::tr!("ui-play"), Some(icon::PLAY), true).clicked()
                {
                    acts.push(Action::PlayFound(
                        tracks.iter().map(|&t| t.clone()).collect(),
                        0,
                    ));
                }

                if tracks.len() <= 4 && r.tracks_more.is_some() && show_all_pill(ui) {
                    show_all = Some(SearchSection::Songs);
                }
            });
            ui.add_space(8.0);
            let g = arrive::group(ui, "search-songs");
            for (i, t) in tracks.iter().copied().take(4).enumerate() {
                ui.push_id(i, |ui| {
                    row_drag::grip(ui, drag, ids("songs"), i, t);
                    let o = RowOpts {
                        pick,
                        ..rows.opts(t, None, false)
                    };
                    if arrive::item(ui, g, i, 10.0, |ui| track_row(ui, t, &o, acts)).clicked() {
                        acts.push(play(t));
                    }
                });
            }
            row_drag::carry(ui, drag, ids("songs"));
        });
    };

    if ui.available_width() >= TOP_RESULT_W + TOP_RESULT_GAP + SONGS_MIN_W {
        ui.horizontal_top(|ui| {
            top_card(ui, acts);
            ui.add_space(TOP_RESULT_GAP);
            songs(ui, acts);
        });
    } else {
        top_card(ui, acts);
        if !tracks.is_empty() || r.tracks_more.is_some() {
            ui.add_space(26.0);
            songs(ui, acts);
        }
    }
    card_row(
        ui,
        &shelf("artists"),
        crate::tr!("nav-artists"),
        &r.artists,
        acts,
    );
    card_row(
        ui,
        &shelf("albums"),
        crate::tr!("nav-albums"),
        &r.albums,
        acts,
    );
    if tracks.len() > 4 {
        ui.add_space(26.0);
        if search_heading(ui, crate::tr!("nav-more-songs"), r.tracks_more.is_some()) {
            show_all = Some(SearchSection::Songs);
        }
        ui.add_space(10.0);
        let g = arrive::group(ui, "search-more");
        for (i, t) in tracks.iter().copied().skip(4).enumerate() {
            ui.push_id(("more", i), |ui| {
                row_drag::grip(ui, drag, ids("more"), i, t);
                let o = RowOpts {
                    pick,
                    ..rows.opts(t, None, true)
                };
                if arrive::item(ui, g, i, 10.0, |ui| track_row(ui, t, &o, acts)).clicked() {
                    acts.push(play(t));
                }
            });
        }
        row_drag::carry(ui, drag, ids("more"));
    }
    card_row(
        ui,
        &shelf("pl"),
        crate::tr!("nav-playlists"),
        &r.playlists,
        acts,
    );
    card_row(
        ui,
        &shelf("community"),
        crate::tr!("nav-community-playlists"),
        &r.community,
        acts,
    );
    if show_all.is_some() {
        app.show_search_all(show_all);
    }
}

fn search_play(t: &Track, pick: bool, current: &widgets::PlayingSong) -> Action {
    if pick {
        Action::Open(Target::Song(t.clone()))
    } else if current.is(&t.id) {
        Action::TogglePlay
    } else {
        Action::Open(Target::Song(t.clone()))
    }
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

    let videos: Vec<&Card> = if top.is_empty() {
        a.videos
            .iter()
            .filter(|c| !matches!(&c.target, Target::Song(t) if !rows.shows(t)))
            .collect()
    } else {
        Vec::new()
    };
    let header_tracks: Vec<Track> = if !top.is_empty() {
        top.clone()
    } else {
        videos
            .iter()
            .filter_map(|c| match &c.target {
                Target::Song(t) => Some(t.clone()),
                _ => None,
            })
            .collect()
    };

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
    if !videos.is_empty() {
        cards_shelf(
            ui,
            acts,
            &format!("a-videos-{id}"),
            crate::tr!("nav-videos"),
            None,
            None,
            &videos,
        );
    }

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
            let cards = match tab {
                LibTab::Playlists => lib.playlists.clone(),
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

pub(super) fn settings_sheet(app: &mut App, ctx: &egui::Context, region: Rect) {
    let e = theme::anim_bool_linear(ctx, "settings-sheet", app.settings_open, 0.16);
    if e <= 0.001 {
        app.settings_page = false;
        return;
    }
    let words: Vec<String> = app
        .settings_query
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    FILTER.set(SettingsFilter {
        words,
        ..Default::default()
    });
    let narrow = region.width() < SETTINGS_NARROW;

    let top = 44.0;
    let sheet = if narrow {
        region.with_min_y(region.top() + top)
    } else {
        let room = Rect::from_min_max(
            pos2(region.left() + 32.0, region.top() + top),
            pos2(region.right() - 32.0, region.bottom() - 20.0),
        );
        Rect::from_center_size(room.center(), room.size().min(SETTINGS_MAX))
    };
    let sheet = sheet.translate(vec2(0.0, (1.0 - theme::ease_out(e)) * 14.0));

    ctx.move_to_top(egui::LayerId::new(
        egui::Order::Middle,
        egui::Id::unique("settings-sheet"),
    ));
    egui::Area::new(egui::Id::unique("settings-sheet"))
        .order(egui::Order::Middle)
        .fixed_pos(region.min)
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_clip_rect(region);

            let scrim = ui.allocate_rect(region, Sense::click());
            ui.painter()
                .rect_filled(region, 0.0, theme::shade(0.45 * e));
            super::titlebar::drag_area(
                ui,
                Rect::from_min_size(region.min, vec2(region.width(), top)),
                "settings-scrim",
            );
            ui.multiply_opacity(e);
            let frame = super::notes::surface();
            let [r, g, b, _] = frame.fill.to_srgba_unmultiplied();
            let radius = if narrow {
                egui::CornerRadius {
                    nw: frame.corner_radius.nw,
                    ne: frame.corner_radius.ne,
                    sw: 0,
                    se: 0,
                }
            } else {
                frame.corner_radius
            };
            let frame = frame.fill(Color32::from_rgb(r, g, b)).corner_radius(radius);
            ui.painter().add(
                if narrow {
                    frame.shadow(egui::epaint::Shadow::NONE)
                } else {
                    frame
                }
                .paint(sheet),
            );

            ui.interact(sheet, ui.scope_id().with("sheet"), Sense::click());
            let line = egui::Stroke::new(1.0, theme::glass(0.07));
            if narrow {
                settings_header(
                    app,
                    ui,
                    Rect::from_min_size(sheet.min, vec2(sheet.width(), SETTINGS_HEAD)),
                    true,
                );
                ui.painter()
                    .hline(sheet.x_range(), sheet.top() + SETTINGS_HEAD, line);
                let below = sheet.with_min_y(sheet.top() + SETTINGS_HEAD + 1.0);
                if app.settings_page && !filtering() {
                    settings_body(app, ui, below);
                } else {
                    let mut search = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(below.shrink2(vec2(16.0, 12.0)))
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    settings_search(app, &mut search);
                    let rest = below.with_min_y(search.min_rect().bottom() + 6.0);
                    if filtering() {
                        settings_body(app, ui, rest);
                    } else {
                        settings_nav(
                            app,
                            &mut ui.new_child(
                                egui::UiBuilder::new().max_rect(rest.shrink2(vec2(10.0, 0.0))),
                            ),
                            true,
                        );
                    }
                }
            } else {
                let nav = sheet.with_max_x(sheet.left() + SETTINGS_NAV);
                let rr = egui::CornerRadius {
                    nw: radius.nw,
                    sw: radius.sw,
                    ne: 0,
                    se: 0,
                };
                ui.painter().rect_filled(nav, rr, theme::glass(0.03));
                ui.painter().vline(nav.right(), nav.y_range(), line);
                let mut side = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(nav.shrink2(vec2(12.0, 14.0)))
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                settings_search(app, &mut side);
                side.add_space(6.0);
                settings_nav(app, &mut side, false);
                let main = sheet.with_min_x(nav.right() + 1.0);
                settings_header(
                    app,
                    ui,
                    Rect::from_min_size(main.min, vec2(main.width(), SETTINGS_HEAD)),
                    false,
                );
                ui.painter()
                    .hline(main.x_range(), main.top() + SETTINGS_HEAD, line);
                settings_body(app, ui, main.with_min_y(main.top() + SETTINGS_HEAD + 1.0));
            }
            if scrim.clicked() {
                app.settings_open = false;
            }
        });
    FILTER.take();
}

fn settings_header(app: &mut App, ui: &mut Ui, rect: Rect, narrow: bool) {
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(vec2(if narrow { 10.0 } else { 24.0 }, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let page = if filtering() {
        tr!("settings-search-results")
    } else {
        app.settings_tab.label()
    };
    if !narrow {
        row.label(
            RichText::new(tr!("settings-title"))
                .font(theme::regular(14.5))
                .color(theme::text_dim()),
        );
        widgets::icon_at(
            &row,
            pos2(row.cursor().left() + 11.0, rect.center().y),
            icon::CHEVRON_RIGHT,
            14.0,
            theme::text_faint(),
        );
        row.add_space(22.0);
        row.label(
            RichText::new(page)
                .font(theme::semibold(14.5))
                .color(theme::text()),
        );
    } else if app.settings_page && !filtering() {
        if widgets::icon_button(
            &mut row,
            icon::CHEVRON_LEFT,
            18.0,
            crate::tr!("nav-back"),
            false,
        )
        .clicked()
        {
            app.settings_page = false;
        }
        row.label(
            RichText::new(page)
                .font(theme::bold(17.0))
                .color(theme::text()),
        );
    } else {
        row.add_space(6.0);
        row.label(
            RichText::new(tr!("settings-title"))
                .font(theme::bold(19.0))
                .color(theme::text()),
        );
    }
    row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if widgets::icon_button(ui, icon::X, 16.0, crate::tr!("ui-close"), false).clicked() {
            app.settings_open = false;
        }
        let why = restart_reasons(app);
        if !why.is_empty() {
            ui.add_space(6.0);
            if pill(ui, tr!("settings-restart-to-apply"), None, true)
                .on_hover_text(why.join("\n\n"))
                .clicked()
            {
                app.restart(ui.ctx());
            }
        }
    });
}

fn restart_reasons(app: &App) -> Vec<&'static str> {
    use crate::renderer::{self, Renderer};
    let dir = app.backend.data_dir();
    let opengl = renderer::active() == Renderer::OpenGl;
    let mut why = Vec::new();

    if app.wgpu_renderer != (renderer::active() == Renderer::Wgpu) {
        why.push(tr!("settings-renderer-restart-desc"));
    }
    if app.disable_rtss != crate::rtss::active() {
        why.push(tr!("settings-rtss-restart-desc"));
    }

    if opengl
        && crate::backdrop::supported()
        && crate::backdrop::load(dir) != crate::backdrop::active()
    {
        why.push(tr!("settings-window-material-restart-desc"));
    }
    if app.proxy_saved != *crate::proxy::active() {
        why.push(tr!("settings-proxy-restart-desc"));
    }
    why
}

fn settings_body(app: &mut App, ui: &mut Ui, rect: Rect) {
    let mut area = egui::ScrollArea::vertical()
        .id_salt((
            "settings",
            if filtering() {
                None
            } else {
                Some(app.settings_tab.label())
            },
        ))
        .auto_shrink(false);

    if let Some(y) = super::dev_var("YTM_SCROLL").and_then(|v| v.parse::<f32>().ok()) {
        area = area.vertical_scroll_offset(y);
    }
    let mut column = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    column.set_clip_rect(rect.intersect(ui.clip_rect()));
    area.show_viewport(&mut column, |ui, viewport| {
        let w = ui.available_width();
        let col = (w - 48.0).clamp(0.0, SETTINGS_COLUMN);
        let side = ((w - col) / 2.0).min(127.0) as i8;
        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: side,
                right: side,
                top: 0,
                bottom: 0,
            })
            .show(ui, |ui| {
                ui.set_width(col);
                if filtering() {
                    for tab in SettingsTab::ALL {
                        FILTER.with_borrow_mut(|f| f.tab = tab.label());
                        settings_tab(app, ui, tab);
                    }
                    if FILTER.with_borrow(|f| f.total == 0) {
                        ui.add_space(40.0);
                        ui.label(
                            RichText::new(tr!(
                                "settings-no-match",
                                query = app.settings_query.trim()
                            ))
                            .font(theme::regular(14.0))
                            .color(theme::text_dim()),
                        );
                    }
                } else {
                    FILTER.with_borrow_mut(|f| f.tab = app.settings_tab.label());
                    settings_tab(app, ui, app.settings_tab);
                }
                ui.add_space(32.0);
            });

        if !filtering() {
            let h = ui.min_rect().height() + ui.spacing().item_spacing.y;
            let room = settle_room(
                ui.ctx(),
                viewport.bottom() - h,
                (viewport.height() - h).max(0.0),
                h,
            );
            if room > 0.0 {
                ui.add_space(room);
            }
        }
    });
}

fn settle_room(ctx: &egui::Context, needed: f32, fill: f32, h: f32) -> f32 {
    #[derive(Clone, Copy, Default)]
    struct Settle {
        h: f32,

        scroll: f32,
        since: f64,
    }
    const SECS: f64 = 0.45;
    let id = egui::Id::unique("settings-settle");
    let now = ctx.input(|i| i.time);
    let mut s = ctx.data(|d| d.get_temp::<Settle>(id)).unwrap_or_default();
    let needed = needed.max(0.0);
    if h < s.h - 0.5 {
        s.scroll = (needed - fill).max(0.0);
        s.since = now;
    }
    s.h = h;
    ctx.data_mut(|d| d.insert_temp(id, s));
    let t = ((now - s.since) / theme::secs(SECS)) as f32;

    let room = (fill + s.scroll * (1.0 - theme::ease_in_out(t.clamp(0.0, 1.0)))).min(needed);
    if t < 1.0 && s.scroll > 0.0 {
        ctx.request_repaint();
    }
    room
}

fn settings_open(app: &mut App, tab: SettingsTab) {
    app.settings_tab = tab;
    app.settings_query.clear();
    app.settings_page = true;
}

fn settings_tab(app: &mut App, ui: &mut Ui, tab: SettingsTab) {
    match tab {
        SettingsTab::Playback => {
            settings_playback(app, ui);
            settings_content(app, ui);
            settings_tempo(app, ui);
        }
        SettingsTab::Sound => settings_sound(app, ui),
        SettingsTab::Equalizer => settings_equalizer(app, ui),
        SettingsTab::Lyrics => settings_lyrics(app, ui),
        SettingsTab::Discord => super::presence::settings(app, ui),
        SettingsTab::General => {
            super::hotkeys::settings_section(app, ui);
            settings_song_info(app, ui);
            settings_window(app, ui);
            settings_themes(app, ui);
            settings_appearance(app, ui);
        }
        SettingsTab::Advanced => {
            settings_advanced(app, ui);
            settings_section(ui, tr!("settings-network"), None, None, |ui| {
                network(app, ui)
            });

            settings_storage(app, ui);
        }
        SettingsTab::About => settings_about(app, ui),
    }
}

fn settings_nav(app: &mut App, ui: &mut Ui, chevrons: bool) {
    let accent = app.accent_color();
    let mut pick = None;
    egui::ScrollArea::vertical()
        .id_salt("settings-nav")
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (i, (group, tabs)) in SettingsTab::groups().into_iter().enumerate() {
                let (rect, _) = ui.allocate_exact_size(
                    vec2(ui.available_width(), if i == 0 { 24.0 } else { 34.0 }),
                    Sense::hover(),
                );
                ui.painter().text(
                    pos2(rect.left() + 10.0, rect.bottom() - 7.0),
                    Align2::LEFT_BOTTOM,
                    group,
                    theme::semibold(12.0),
                    theme::text_faint(),
                );
                for &tab in tabs {
                    let selected = !chevrons && !filtering() && tab == app.settings_tab;
                    if settings_nav_row(ui, tab, selected, chevrons, accent).clicked() {
                        pick = Some(tab);
                    }
                }
            }
            ui.add_space(10.0);
        });
    if let Some(t) = pick {
        settings_open(app, t);
    }
}

fn settings_nav_row(
    ui: &mut Ui,
    tab: SettingsTab,
    selected: bool,
    chevron: bool,
    accent: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(
        vec2(ui.available_width(), if chevron { 44.0 } else { 32.0 }),
        Sense::click(),
    );
    let resp = named(resp, tab.label()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
    let s = theme::anim_bool(ui.ctx(), resp.id.with("s"), selected, 0.15);
    if h + s > 0.0 {
        ui.painter()
            .rect_filled(rect, 8.0, theme::glass(0.05 * h + 0.09 * s));
    }
    let color = theme::lerp_color(theme::text_dim(), theme::text(), h.max(s));
    tab.paint_icon(
        ui,
        pos2(rect.left() + 20.0, rect.center().y),
        16.0,
        theme::lerp_color(color, accent, s),
    );
    let label = ui
        .painter()
        .with_clip_rect(rect.shrink(2.0).intersect(ui.clip_rect()));
    label.text(
        pos2(rect.left() + 40.0, rect.center().y),
        Align2::LEFT_CENTER,
        tab.label(),
        theme::semibold(13.5),
        color,
    );
    if chevron {
        widgets::icon_at(
            ui,
            pos2(rect.right() - 16.0, rect.center().y),
            icon::CHEVRON_RIGHT,
            15.0,
            theme::text_faint(),
        );
    }
    resp
}

fn settings_search(app: &mut App, ui: &mut Ui) {
    let (rect, field) = ui.allocate_exact_size(
        vec2(ui.available_width(), SETTINGS_SEARCH_H),
        Sense::click(),
    );
    let field = field.on_hover_cursor(egui::CursorIcon::Text);
    ui.painter().rect_filled(rect, 9.0, theme::glass(0.07));
    widgets::icon_at(
        ui,
        pos2(rect.left() + 16.0, rect.center().y),
        icon::SEARCH,
        14.0,
        theme::text_dim(),
    );
    let clearable = !app.settings_query.is_empty();
    let end = rect.right() - if clearable { 32.0 } else { 34.0 };
    let inner = Rect::from_min_max(
        pos2(rect.left() + 31.0, rect.top() + 3.0),
        pos2(end, rect.bottom() - 3.0),
    );
    let edit = ui.put(
        inner,
        egui::TextEdit::singleline(&mut app.settings_query)
            .id(egui::Id::unique("settings-search"))
            .hint_text(widgets::ui_text(
                tr!("settings-search-box"),
                egui::TextStyle::Body.resolve(ui.style()),
                theme::text_faint(),
            ))
            .font(theme::regular(13.5))
            .frame(egui::Frame::NONE)
            .align(Align2::LEFT_CENTER)
            .desired_width(inner.width()),
    );
    if clearable {
        let x = Rect::from_center_size(
            pos2(rect.right() - 17.0, rect.center().y),
            Vec2::splat(24.0),
        );
        let resp = named(
            ui.interact(x, ui.scope_id().with("settings-clear"), Sense::click()),
            tr!("settings-clear"),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
        let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.15);
        if h > 0.0 {
            ui.painter()
                .circle_filled(x.center(), 12.0, theme::glass(0.10 * h));
        }
        widgets::icon_at(
            ui,
            x.center(),
            icon::X,
            13.0,
            theme::lerp_color(theme::text_dim(), theme::text(), h),
        );
        if resp.clicked() {
            app.settings_query.clear();
            edit.request_focus();
        }
    } else if !edit.has_focus() {
        let key =
            Rect::from_center_size(pos2(rect.right() - 17.0, rect.center().y), vec2(18.0, 18.0));
        ui.painter().rect_stroke(
            key,
            4.0,
            egui::Stroke::new(1.0, theme::glass(0.16)),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            key.center(),
            Align2::CENTER_CENTER,
            "/",
            theme::semibold(11.0),
            theme::text_faint(),
        );
    }
    if field.clicked()
        || (!ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(egui::Key::Slash)))
    {
        edit.request_focus();
    }

    if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.settings_query.clear();
    }
}

fn settings_playback(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("settings-playback"), None, None, |ui| {
        ui.add_enabled_ui(!app.crossfade, |ui| {
            setting_row(
                ui,
                tr!("settings-gapless-playback"),
                Some(tr!("settings-gapless-playback-desc")),
                |ui| {
                    let mut on = !app.crossfade && app.gapless;
                    if toggle(ui, &mut on, tr!("settings-gapless-playback")).changed() {
                        app.gapless = on;
                        app.set_gapless();
                    }
                },
            );
        });
        divider(ui);
        setting_row(
            ui,
            tr!("settings-crossfade-songs"),
            Some(tr!("settings-crossfade-songs-desc")),
            |ui| {
                if toggle(ui, &mut app.crossfade, tr!("settings-crossfade-songs")).changed() {
                    app.set_crossfade();
                }
            },
        );
        if app.crossfade {
            divider(ui);
            setting_row_wide(ui, tr!("settings-crossfade-length"), None, SLIDER_W, |ui| {
                if seconds_slider(
                    ui,
                    &mut app.crossfade_secs,
                    1..=super::CROSSFADE_MAX,
                    tr!("settings-crossfade-length"),
                )
                .changed()
                {
                    app.set_crossfade();
                }
            });
            divider(ui);
            setting_row(
                ui,
                tr!("settings-crossfade-when-skipping"),
                Some(tr!("settings-crossfade-when-skipping-desc")),
                |ui| {
                    toggle(
                        ui,
                        &mut app.crossfade_skips,
                        tr!("settings-crossfade-when-skipping"),
                    );
                },
            );
        }
        divider(ui);
        setting_row(
            ui,
            tr!("settings-skip-silence"),
            Some(tr!("settings-skip-silence-desc")),
            |ui| {
                if toggle(ui, &mut app.skip_silence, tr!("settings-skip-silence")).changed() {
                    app.audio.set_skip_silence(app.skip_silence);
                }
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-keep-screen-on"),
            Some(tr!("settings-keep-screen-on-desc")),
            |ui| {
                toggle(ui, &mut app.keep_screen_on, tr!("settings-keep-screen-on"));
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-skip-non-music-parts"),
            Some(tr!("settings-skip-non-music-parts-desc")),
            |ui| {
                if toggle(
                    ui,
                    &mut app.sponsorblock,
                    tr!("settings-skip-non-music-parts"),
                )
                .changed()
                {
                    app.request_segments();
                }
            },
        );
    });
}

fn settings_content(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("settings-content"), None, None, |ui| {
        setting_row(
            ui,
            tr!("settings-hide-explicit-songs"),
            Some(tr!("settings-hide-explicit-songs-desc")),
            |ui| {
                if toggle(
                    ui,
                    &mut app.hide_explicit,
                    tr!("settings-hide-explicit-songs"),
                )
                .changed()
                {
                    app.set_hide_explicit();
                }
            },
        );
        divider(ui);
        ui.add_enabled_ui(app.hide_explicit, |ui| {
            setting_row(
                ui,
                tr!("settings-use-youtubes-restricted-mode"),
                Some(tr!("settings-use-youtubes-restricted-mode-desc")),
                |ui| {
                    let mut on = app.hide_explicit && app.restricted_mode;
                    if toggle(ui, &mut on, tr!("settings-use-youtubes-restricted-mode")).changed() {
                        app.restricted_mode = on;
                        app.set_hide_explicit();
                    }
                },
            );
        });
    });
}

fn settings_sound(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("settings-sound"), None, None, |ui| {
        let desc = normalization_desc(app);
        setting_row(
            ui,
            tr!("settings-volume-normalization"),
            Some(&desc),
            |ui| {
                use crate::audio::Normalize;
                let btn = dropdown_button(
                    ui,
                    app.normalize.label(),
                    120.0,
                    tr!("settings-volume-normalization"),
                );
                widgets::menu_popup(&btn).show(|ui| {
                    widgets::menu_body(ui, 120.0);
                    for level in Normalize::ALL {
                        if option_row(ui, level.label(), level == app.normalize).clicked() {
                            app.normalize = level;
                            app.audio.set_normalize(level);
                            ui.close();
                        }
                    }
                });
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-logarithmic-volume"),
            Some(tr!("settings-logarithmic-volume-desc")),
            |ui| {
                if toggle(ui, &mut app.log_volume, tr!("settings-logarithmic-volume")).changed() {
                    app.audio.set_log_volume(app.log_volume);
                }
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-fade-when-pausing"),
            Some(tr!("settings-fade-when-pausing-desc")),
            |ui| {
                if toggle(ui, &mut app.pause_fade, tr!("settings-fade-when-pausing")).changed() {
                    app.audio.set_pause_fade(app.pause_fade);
                }
            },
        );
        divider(ui);
        stereo_settings(app, ui);
        divider(ui);
        let desc = { tr!("settings-output-device-desc") };
        setting_row(ui, tr!("settings-output-device"), Some(desc), |ui| {
            play_on_picker(app, ui);
        });
    });
}

fn settings_storage(app: &mut App, ui: &mut Ui) {
    if let Some(freed) = app.storage.take_freed() {
        app.toast(tr!(
            "settings-cache-cleared",
            size = crate::cache::size_text(freed)
        ));
    }
    let now = ui.input(|i| i.time);
    let size = app.storage.size(ui.ctx(), app.backend.data_dir(), now);
    let clearing = app.storage.clearing();
    settings_section(ui, tr!("settings-storage"), None, None, |ui| {
        let desc = match size {
            _ if clearing => tr!("settings-clearing").to_owned(),
            Some(n) => crate::cache::size_text(n),
            None => tr!("settings-measuring").to_owned(),
        };
        setting_row(ui, tr!("settings-cache"), Some(&desc), |ui| {
            if pill(ui, tr!("settings-clear-cache"), None, false).clicked() && !clearing {
                app.dialog = Some(super::Dialog::ConfirmClearCache);
            }
        });
    });
}

fn settings_lyrics(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("settings-lyrics"), None, None, |ui| {
        setting_row(
            ui,
            tr!("settings-romanization"),
            Some(tr!("settings-romanization-desc")),
            |ui| {
                toggle(ui, &mut app.show_roman, tr!("settings-romanization"));
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-translation"),
            Some(tr!("settings-translation-desc")),
            |ui| {
                toggle(ui, &mut app.show_trans, tr!("settings-translation"));
                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!(
                        "{}: {}",
                        tr!("settings-translate-into"),
                        crate::i18n::lyrics_name(crate::lyrics::TRANSLATION_LANGUAGE)
                    ))
                    .font(theme::regular(13.0))
                    .color(theme::text_dim()),
                );
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-text-size"),
            Some(tr!("settings-text-size-desc")),
            |ui| {
                percent_stepper(
                    ui,
                    &mut app.lyric_prefs.text_scale,
                    super::lyric_prefs::TEXT_SCALE,
                    tr!("settings-larger"),
                    tr!("settings-smaller"),
                );
            },
        );
        divider(ui);
        use crate::preset::Weight;
        let weight_name = |w: Option<Weight>| match w {
            None => tr!("settings-theme-default"),
            Some(Weight::Light) => tr!("settings-weight-light"),
            Some(Weight::Regular) => tr!("settings-weight-regular"),
            Some(Weight::Medium) => tr!("settings-weight-medium"),
            Some(Weight::Semibold) => tr!("settings-weight-semibold"),
            Some(Weight::Bold) => tr!("settings-weight-bold"),
            Some(Weight::ExtraBold) => tr!("settings-weight-extra-bold"),
        };
        setting_row(
            ui,
            tr!("settings-line-weight"),
            Some(tr!("settings-line-weight-desc")),
            |ui| {
                let now = app.lyric_prefs.weight;
                let btn = dropdown_button(ui, weight_name(now), 160.0, tr!("settings-line-weight"));
                widgets::menu_popup(&btn).show(|ui| {
                    widgets::menu_body(ui, 160.0);
                    for w in std::iter::once(None).chain(Weight::ALL.map(Some)) {
                        if option_row(ui, weight_name(w), w == now).clicked() {
                            app.lyric_prefs.weight = w;
                            ui.close();
                        }
                    }
                });
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-translation-size"),
            Some(tr!("settings-translation-size-desc")),
            |ui| {
                percent_stepper(
                    ui,
                    &mut app.lyric_prefs.deco_scale,
                    super::lyric_prefs::DECO_SCALE,
                    tr!("settings-larger"),
                    tr!("settings-smaller"),
                );
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-quick-line-changes"),
            Some(tr!("settings-quick-line-changes-desc")),
            |ui| {
                toggle(
                    ui,
                    &mut app.quick_lyric_scroll,
                    tr!("settings-quick-line-changes"),
                );
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-lyrics-full-frame-rate"),
            Some(tr!("settings-lyrics-full-frame-rate-desc")),
            |ui| {
                toggle(
                    ui,
                    &mut app.lyrics_full_rate,
                    tr!("settings-lyrics-full-frame-rate"),
                );
            },
        );
    });
    settings_section(ui, tr!("settings-lyrics-timing"), None, None, |ui| {
        setting_row(
            ui,
            tr!("settings-timing-offset"),
            Some(tr!("settings-timing-offset-desc")),
            |ui| {
                let v = &mut app.lyric_prefs.global_offset;
                if ui
                    .add(egui::Button::new("+").min_size(vec2(28.0, 26.0)))
                    .on_hover_text(tr!("settings-later"))
                    .clicked()
                {
                    *v = ((*v + 0.1) * 10.0).round() / 10.0;
                }
                ui.label(
                    egui::RichText::new(format!("{:+.1} s", *v).replace("+0.0", "0.0"))
                        .font(theme::semibold(13.0)),
                );
                if ui
                    .add(egui::Button::new("−").min_size(vec2(28.0, 26.0)))
                    .on_hover_text(tr!("settings-earlier"))
                    .clicked()
                {
                    *v = ((*v - 0.1) * 10.0).round() / 10.0;
                }
            },
        );
    });
}

fn percent_stepper(
    ui: &mut Ui,
    v: &mut f32,
    (min, max, step): (f32, f32, f32),
    more: &str,
    less: &str,
) {
    let snap = |x: f32| (x * 100.0).round() / 100.0;
    if ui
        .add_enabled(
            *v < max - 0.001,
            egui::Button::new("+").min_size(vec2(28.0, 26.0)),
        )
        .on_hover_text(more)
        .clicked()
    {
        *v = snap(*v + step).min(max);
    }
    ui.label(egui::RichText::new(format!("{:.0}%", *v * 100.0)).font(theme::semibold(13.0)));
    if ui
        .add_enabled(
            *v > min + 0.001,
            egui::Button::new("−").min_size(vec2(28.0, 26.0)),
        )
        .on_hover_text(less)
        .clicked()
    {
        *v = snap(*v - step).max(min);
    }
}

fn anim_speed_stepper(ui: &mut Ui, v: &mut f32) {
    let (min, max, step) = theme::ANIM_SPEED_RANGE;
    let snap = |x: f32| (x * 100.0).round() / 100.0;
    if ui
        .add_enabled(
            *v < theme::ANIM_OFF,
            egui::Button::new("+").min_size(vec2(28.0, 26.0)),
        )
        .on_hover_text(tr!("settings-faster"))
        .clicked()
    {
        *v = if *v >= max - 0.001 {
            theme::ANIM_OFF
        } else {
            snap(*v + step).min(max)
        };
    }

    let off = *v >= theme::ANIM_OFF;
    let shown = if off {
        tr!("ui-off").to_owned()
    } else {
        format!("{:.0}%", *v * 100.0)
    };
    ui.label(egui::RichText::new(shown).font(theme::semibold(13.0)));
    if ui
        .add_enabled(
            *v > min + 0.001,
            egui::Button::new("−").min_size(vec2(28.0, 26.0)),
        )
        .on_hover_text(tr!("settings-slower"))
        .clicked()
    {
        *v = if off { max } else { snap(*v - step).max(min) };
    }
}

fn settings_themes(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("settings-colours"), None, None, |ui| {
        use super::AccentSource;
        let has_system = theme::system_accent().is_some();
        let desc = if app.accent_source == AccentSource::File {
            tr!("settings-accent-desc-file").to_owned()
        } else if has_system {
            tr!("settings-accent-desc-windows").to_owned()
        } else {
            tr!("settings-accent-desc").to_owned()
        };
        setting_row(ui, tr!("settings-accent-colour"), Some(&desc), |ui| {
            let btn = dropdown_button(
                ui,
                app.accent_source.label(),
                120.0,
                tr!("settings-accent-colour"),
            );
            let mut pick = None;
            widgets::menu_popup(&btn).show(|ui| {
                widgets::menu_body(ui, 120.0);
                let current = app.accent_source;
                let options = [
                    AccentSource::Theme,
                    AccentSource::System,
                    AccentSource::File,
                    AccentSource::Custom(app.base_accent()),
                ];
                for option in options
                    .into_iter()
                    .filter(|option| has_system || *option != AccentSource::System)
                {
                    let selected =
                        std::mem::discriminant(&option) == std::mem::discriminant(&current);
                    if option_row(ui, option.label(), selected).clicked() {
                        pick = (!selected).then_some(option);
                        ui.close();
                    }
                }
            });
            let mut edit = pick == Some(AccentSource::File);
            if let Some(selected) = pick {
                if selected == AccentSource::File
                    && let Err(error) =
                        theme::ensure_theme_file(&app.theme_file(), app.base_accent())
                {
                    log::warn!(
                        "theme file: couldn't write {}: {error}",
                        app.theme_file().display()
                    );
                }
                app.accent_source = selected;
            }
            if app.accent_source == AccentSource::File {
                ui.add_space(8.0);
                edit |= pill(ui, tr!("settings-edit-file"), None, false).clicked();
            }
            if edit {
                let file = app.theme_file();
                if let Err(error) = theme::ensure_theme_file(&file, app.base_accent()) {
                    log::warn!("theme file: couldn't write {}: {error}", file.display());
                }
                theme::open_in_editor(&file);
            }
            if let AccentSource::Custom(color) = &mut app.accent_source {
                ui.add_space(8.0);
                super::colorpick::button(ui, color, tr!("settings-custom-accent-colour"));
            }
        });
        divider(ui);
        setting_row(
            ui,
            tr!("settings-accent-coloured-controls"),
            Some(tr!("settings-accent-coloured-controls-desc")),
            |ui| {
                toggle(
                    ui,
                    &mut app.accent_controls,
                    tr!("settings-accent-coloured-controls"),
                );
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-flat-background"),
            Some(tr!("settings-flat-background-desc")),
            |ui| {
                toggle(ui, &mut app.flat_bg, tr!("settings-flat-background"));

                if app.flat_bg {
                    ui.add_space(8.0);
                    let was = super::shell::base_color(app);
                    let mut c = was;
                    super::colorpick::button(ui, &mut c, tr!("settings-flat-background-colour"));
                    if c != was {
                        app.flat_color = Some(c);
                    }
                }
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-dim-bright-covers"),
            Some(tr!("settings-dim-bright-covers-desc")),
            |ui| {
                toggle(ui, &mut app.dim_bright, tr!("settings-dim-bright-covers"));
            },
        );
    });
}

fn settings_appearance(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("settings-appearance"), None, None, |ui| {
        setting_row(
            ui,
            tr!("settings-always-show-seek-knob"),
            Some(tr!("settings-always-show-seek-knob-desc")),
            |ui| {
                toggle(
                    ui,
                    &mut app.seek_knob_always,
                    tr!("settings-always-show-seek-knob"),
                );
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-centered-search-bar"),
            Some(tr!("settings-centered-search-bar-desc")),
            |ui| {
                toggle(
                    ui,
                    &mut app.centered_search_bar,
                    tr!("settings-centered-search-bar"),
                );
            },
        );
        if crate::backdrop::supported() {
            divider(ui);
            settings_backdrop(app, ui);
        }
        divider(ui);
        setting_row(
            ui,
            tr!("settings-animated-background"),
            Some(tr!("settings-animated-background-desc")),
            |ui| {
                toggle(ui, &mut app.anim_bg, tr!("settings-animated-background"));
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-background-speed"),
            Some(tr!("settings-background-speed-desc")),
            |ui| {
                percent_stepper(
                    ui,
                    &mut app.bg_speed,
                    super::shell::BG_SPEED,
                    tr!("settings-faster"),
                    tr!("settings-slower"),
                );
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-background-brightness"),
            Some(tr!("settings-background-brightness-desc")),
            |ui| {
                percent_stepper(
                    ui,
                    &mut app.bg_brightness,
                    super::shell::BG_BRIGHTNESS,
                    tr!("settings-brighter"),
                    tr!("settings-darker"),
                );
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-frosted-glass"),
            Some(tr!("settings-frosted-glass-desc")),
            |ui| {
                toggle(ui, &mut app.glass_on, tr!("settings-frosted-glass"));
            },
        );

        divider(ui);
        setting_row(
            ui,
            tr!("settings-pulse-with-the-music"),
            Some(tr!("settings-pulse-with-the-music-desc")),
            |ui| {
                toggle(
                    ui,
                    &mut app.reactive_bg,
                    tr!("settings-pulse-with-the-music"),
                );
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-visualizer"),
            Some(tr!("settings-visualizer-desc")),
            |ui| {
                if toggle(ui, &mut app.visualizer, tr!("settings-visualizer")).changed() {
                    app.audio.set_spectrum(app.visualizer);
                }
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-font"),
            Some(tr!("settings-font-desc")),
            |ui| {
                if let Some(name) = font_picker(ui) {
                    theme::set_font_choice(&name);

                    app.chrome_applied = Some(String::new());
                }
            },
        );
        divider(ui);
        settings_zoom(ui);
        divider(ui);
        setting_row(
            ui,
            tr!("settings-animation-speed"),
            Some(tr!("settings-animation-speed-desc")),
            |ui| {
                anim_speed_stepper(ui, &mut app.anim_speed);
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-smooth-scrolling"),
            Some(tr!("settings-smooth-scrolling-desc")),
            |ui| {
                toggle(ui, &mut app.smooth_scroll, tr!("settings-smooth-scrolling"));
            },
        );
    });
}

fn settings_zoom(ui: &mut Ui) {
    const STEPS: [f32; 9] = [0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];
    let pct = |z: f32| format!("{}%", (z * 100.0).round() as i32);
    let zoom = ui.ctx().zoom_factor();
    let mut pick = None;
    setting_row(
        ui,
        tr!("settings-zoom"),
        Some(tr!("settings-zoom-desc")),
        |ui| {
            let btn = dropdown_button(ui, &pct(zoom), 120.0, tr!("settings-zoom"));
            widgets::menu_popup(&btn).show(|ui| {
                widgets::menu_body(ui, 120.0);
                for z in STEPS {
                    if option_row(ui, &pct(z), (z - zoom).abs() < 0.005).clicked() {
                        pick = Some(z);
                        ui.close();
                    }
                }
            });
        },
    );
    if let Some(z) = pick {
        ui.ctx().set_zoom_factor(z);
    }
}

fn settings_song_info(app: &mut App, ui: &mut Ui) {
    use crate::locale::{self, COUNTRIES};
    let mut pick = app.locale;
    settings_section(ui, tr!("settings-song-info"), None, None, |ui| {
        setting_row(
            ui,
            tr!("settings-song-info-language"),
            Some(tr!("settings-song-info-language-desc")),
            |ui| {
                ui.label(
                    RichText::new(locale::language(locale::CONTENT_LANGUAGE).map_or_else(
                        || locale::CONTENT_LANGUAGE.to_owned(),
                        locale::language_label,
                    ))
                    .font(theme::regular(14.0))
                    .color(theme::text_dim()),
                );
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-song-info-country"),
            Some(tr!("settings-song-info-country-desc")),
            |ui| {
                let current = crate::i18n::country_name(pick.gl);
                let btn = dropdown_button(ui, &current, 210.0, tr!("settings-song-info-country"));
                widgets::menu_popup(&btn).show(|ui| {
                    widgets::menu_body(ui, 260.0);
                    dropdown_list(ui, 320.0, |ui| {
                        for c in COUNTRIES {
                            if option_row(ui, &crate::i18n::country_name(c.0), c.0 == pick.gl)
                                .clicked()
                            {
                                pick.gl = c.0;
                                ui.close();
                            }
                        }
                    });
                });
            },
        );
    });
    if pick != app.locale {
        app.locale = pick;
        app.set_locale();
    }
}

fn settings_window(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("settings-window"), None, None, |ui| {
        setting_row(
            ui,
            tr!("settings-open-on"),
            Some(tr!("settings-open-on-desc")),
            |ui| {
                let current = super::start_page_label(&app.start_page);
                let btn = dropdown_button(ui, &current, 200.0, tr!("settings-open-on"));
                widgets::menu_popup(&btn).show(|ui| {
                    widgets::menu_body(ui, 200.0);
                    for (_, page) in super::START_PAGES {
                        if option_row(ui, &super::start_page_label(&page), page == app.start_page)
                            .clicked()
                        {
                            app.start_page = page;
                            ui.close();
                        }
                    }
                });
            },
        );
        divider(ui);

        if crate::autostart::supported() {
            use crate::autostart::Start;
            divider(ui);
            let label = |s: Start| match s {
                Start::Off => tr!("settings-autostart-off"),
                Start::Window => tr!("settings-autostart-window"),
                Start::Minimized => tr!("settings-autostart-minimized"),
            };
            setting_row(
                ui,
                tr!("settings-autostart"),
                Some(tr!("settings-autostart-desc")),
                |ui| {
                    let btn =
                        dropdown_button(ui, label(app.autostart), 200.0, tr!("settings-autostart"));
                    widgets::menu_popup(&btn).show(|ui| {
                        widgets::menu_body(ui, 200.0);
                        for s in Start::ALL {
                            if option_row(ui, label(s), s == app.autostart).clicked() {
                                app.set_autostart(s);
                                ui.close();
                            }
                        }
                    });
                },
            );
            if let Some(e) = &app.autostart_error {
                ui.label(
                    RichText::new(e)
                        .font(theme::regular(12.5))
                        .color(theme::RED),
                );
                ui.add_space(8.0);
            }
        }
        divider(ui);
        setting_row(
            ui,
            tr!("settings-collapse-sidebar"),
            Some(tr!("settings-collapse-sidebar-desc")),
            |ui| {
                let mut collapsed = super::shell::is_rail(app);
                if toggle(ui, &mut collapsed, tr!("settings-collapse-sidebar")).changed() {
                    app.sidebar_collapsed = !app.sidebar_collapsed;
                }
            },
        );
    });
}

fn settings_advanced(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("settings-advanced"), None, None, |ui| {
        let api = crate::renderer::api_name();
        let title = tr!("settings-draw-with", api = api);
        let desc = tr!("extra-renderer-desc", api = api);
        setting_row(ui, &title, Some(&desc), |ui| {
            if toggle(ui, &mut app.wgpu_renderer, &title).changed() {
                use crate::renderer::Renderer;
                let r = if app.wgpu_renderer {
                    Renderer::Wgpu
                } else {
                    Renderer::OpenGl
                };
                if let Err(e) = crate::renderer::save(app.backend.data_dir(), r) {
                    log::warn!("renderer: couldn't save the setting: {e}");
                }
            }
        });
        {
            divider(ui);
            let title = tr!("settings-disable-rtss");
            let desc = tr!("settings-disable-rtss-desc");
            setting_row(ui, title, Some(desc), |ui| {
                if toggle(ui, &mut app.disable_rtss, title).changed()
                    && let Err(e) = crate::rtss::save(app.backend.data_dir(), app.disable_rtss)
                {
                    log::warn!("rtss: couldn't save the setting: {e}");
                }
            });
        }
    });
}

fn settings_backdrop(app: &mut App, ui: &mut Ui) {
    use crate::backdrop::{self, Backdrop};
    let saved = backdrop::load(app.backend.data_dir());
    let opengl = crate::renderer::active() == crate::renderer::Renderer::OpenGl;
    let desc = if opengl {
        tr!("settings-window-material-desc")
    } else {
        tr!("settings-window-material-desc-needs-opengl")
    };
    let mut pick = None;
    ui.add_enabled_ui(opengl, |ui| {
        setting_row(ui, tr!("settings-window-material"), Some(desc), |ui| {
            let btn = dropdown_button(ui, saved.label(), 160.0, tr!("settings-window-material"));
            widgets::menu_popup(&btn).show(|ui| {
                widgets::menu_body(ui, 160.0);
                for b in Backdrop::ALL {
                    if option_row(ui, b.label(), b == saved).clicked() {
                        pick = Some(b);
                        ui.close();
                    }
                }
            });
        });
    });
    if let Some(b) = pick
        && let Err(e) = backdrop::save(app.backend.data_dir(), b)
    {
        log::warn!("backdrop: couldn't save the setting: {e}");
    }
}

fn settings_about(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("settings-about"), None, None, |ui| {
        let version = crate::version::build_version();

        let (mut copy, mut on_pill) = (false, false);
        let row = setting_row_response(ui, &format!("Joker Tool {version}"), None, 210.0, |ui| {
            let p = pill(ui, tr!("settings-copy"), Some(icon::COPY), false);
            (copy, on_pill) = (p.clicked(), p.contains_pointer());
        });
        let twice = row
            .filter(|r| r.contains_pointer() && !on_pill)
            .is_some_and(|r| {
                r.on_hover_text(tr!("settings-copy-version-tip"));
                let (click, double, now) = ui.input(|i| {
                    let p = &i.pointer;
                    (
                        p.primary_clicked(),
                        p.button_double_clicked(egui::PointerButton::Primary),
                        i.time,
                    )
                });
                let delay = ui.ctx().options(|o| o.input_options.max_double_click_delay);

                let id = egui::Id::unique("about-version-click");
                let last = ui.data_mut(|d| {
                    let last = d.get_temp::<f64>(id);
                    if click {
                        d.insert_temp(id, now);
                    }
                    last
                });
                click && double && last.is_some_and(|t| now - t <= delay)
            });
        if copy || twice {
            ui.ctx().copy_text(version);
            app.toast(tr!("settings-version-copied"));
        }
        divider(ui);
        setting_row(
            ui,
            tr!("settings-log-files"),
            Some(tr!("settings-log-files-desc")),
            |ui| {
                if pill(ui, tr!("settings-open"), Some(icon::FOLDER_OPEN), false).clicked() {
                    crate::legacy_media::open_dir(&crate::data_dir());
                }
            },
        );
    });
}

fn network(app: &mut App, ui: &mut Ui) {
    use crate::proxy::{self, Setting};
    const HIGHLIGHT_SECS: f64 = 3.0;
    let label = tr!("settings-backup-stream");
    setting_row(ui, label, Some(tr!("settings-backup-stream-desc")), |ui| {
        let response = toggle(ui, &mut app.backup_stream, label);
        let now = ui.input(|input| input.time);
        if std::mem::take(&mut app.reveal_backup_setting) {
            response.scroll_to_me(Some(egui::Align::Center));
            response.request_focus();
            app.backup_setting_highlight_until = now + HIGHLIGHT_SECS;
        }
        let remaining = app.backup_setting_highlight_until - now;
        if remaining > 0.0 {
            let elapsed = (HIGHLIGHT_SECS - remaining) as f32;
            let pulse = 0.5 + 0.5 * (elapsed * std::f32::consts::TAU).cos();
            let fade = (remaining / theme::secs(0.25)).min(1.0) as f32;
            let color = theme::with_alpha(app.accent_color(), (0.2 + 0.8 * pulse) * fade);
            let stroke = egui::Stroke::new(2.0, color);
            ui.painter().rect_stroke(
                response.rect.expand(4.0),
                response.rect.height() / 2.0 + 4.0,
                stroke,
                egui::StrokeKind::Outside,
            );
            ui.ctx().request_repaint();
        }
        if response.changed() {
            app.backend.set_backup_stream(app.backup_stream);
        }
    });
    divider(ui);
    let same = |a: &Setting, b: &Setting| std::mem::discriminant(a) == std::mem::discriminant(b);
    let mut pick = None;
    setting_row(
        ui,
        tr!("settings-proxy"),
        Some(tr!("settings-proxy-desc")),
        |ui| {
            let btn = dropdown_button(ui, app.proxy_mode.label(), 220.0, tr!("settings-proxy"));
            widgets::menu_popup(&btn).show(|ui| {
                widgets::menu_body(ui, 220.0);
                for s in [
                    Setting::System,
                    Setting::Off,
                    Setting::Custom(String::new()),
                ] {
                    if option_row(ui, s.label(), same(&s, &app.proxy_mode)).clicked() {
                        pick = Some(s);
                        ui.close();
                    }
                }
            });
        },
    );
    if let Some(s) = pick {
        app.proxy_error = None;
        *app.proxy_test.lock().unwrap() = None;
        app.proxy_mode = s.clone();

        if !matches!(s, Setting::Custom(_)) {
            match proxy::save(app.backend.data_dir(), &s) {
                Ok(()) => app.proxy_saved = s,
                Err(e) => app.proxy_error = Some(format!("{e:#}")),
            }
        }
    }
    match &app.proxy_mode {
        Setting::System => {
            divider(ui);

            let now = ui.input(|i| i.time);
            let id = egui::Id::unique("windows-proxy-desc");
            let cached = ui
                .data(|d| d.get_temp::<(f64, String)>(id))
                .filter(|(at, _)| now - at < 2.0);
            let desc = match cached {
                Some((_, desc)) => desc,
                None => {
                    let desc = match (proxy::system(), true) {
                        (Some(p), true) => {
                            tr!("settings-proxy-windows-uses", proxy = proxy::redact(&p))
                        }
                        (None, true) => tr!("settings-proxy-windows-none").to_owned(),
                        (Some(p), false) => {
                            tr!("settings-proxy-environment-sets", proxy = proxy::redact(&p))
                        }
                        (None, false) => tr!("settings-proxy-environment-none").to_owned(),
                    };
                    ui.data_mut(|d| d.insert_temp(id, (now, desc.clone())));
                    desc
                }
            };
            setting_row(ui, { tr!("settings-windows-proxy") }, Some(&desc), |_| {});
        }
        Setting::Custom(_) if !filter_hit(tr!("settings-proxy-address")) => {}
        Setting::Custom(_) => {
            divider(ui);
            ui.add_space(12.0);
            super::text_field(
                ui,
                tr!("settings-address"),
                &mut app.proxy_url,
                false,
                "http://127.0.0.1:8080 or socks5://user:pass@host:1080",
            );
            ui.add_space(10.0);
            let custom = Setting::Custom(app.proxy_url.trim().to_owned());
            let saved = app.proxy_saved == custom;
            let mut save = false;
            ui.horizontal(|ui| {
                save = pill(
                    ui,
                    if saved {
                        tr!("settings-saved")
                    } else {
                        tr!("settings-save")
                    },
                    None,
                    !saved,
                )
                .clicked()
                    && !saved;
                ui.add_space(8.0);
                let note = { tr!("settings-proxy-password-note") };
                widgets::note(ui, note, theme::regular(12.5), theme::text_dim());
            });
            if save {
                match proxy::save(app.backend.data_dir(), &custom) {
                    Ok(()) => {
                        app.proxy_saved = custom;
                        app.proxy_error = None;
                    }
                    Err(e) => app.proxy_error = Some(format!("{e:#}")),
                }
            }
            ui.add_space(12.0);
        }
        Setting::Off => {}
    }
    if let Some(e) = &app.proxy_error {
        ui.label(
            RichText::new(e)
                .font(theme::regular(12.5))
                .color(theme::RED),
        );
        ui.add_space(8.0);
    }
    divider(ui);
    let result = app.proxy_test.lock().unwrap().clone();
    let desc = match &result {
        Some(Some((_, msg))) => msg.clone(),
        Some(None) => tr!("settings-checking").to_owned(),
        None => tr!("settings-proxy-test-desc").to_owned(),
    };
    setting_row(ui, tr!("settings-test-connection"), Some(&desc), |ui| {
        if matches!(result, Some(None)) {
            widgets::loader(ui);
        } else if pill(ui, tr!("settings-test"), None, false).clicked() {
            let s = match &app.proxy_mode {
                Setting::Custom(_) => Setting::Custom(app.proxy_url.trim().to_owned()),
                other => other.clone(),
            };
            let (slot, b) = (app.proxy_test.clone(), app.backend.clone());
            *slot.lock().unwrap() = Some(None);
            app.backend.spawn(async move {
                let out = match proxy::test(&s).await {
                    Ok(t) => (
                        true,
                        tr!("settings-test-working", ms = t.as_millis() as u64),
                    ),
                    Err(e) => (false, tr!("settings-test-failed", error = format!("{e:#}"))),
                };
                *slot.lock().unwrap() = Some(Some(out));
                b.wake();
            });
        }
    });
}

fn font_picker(ui: &mut Ui) -> Option<String> {
    let current = theme::font_choice();
    let btn = dropdown_button(
        ui,
        if current.is_empty() {
            tr!("settings-themes-font")
        } else {
            &current
        },
        220.0,
        tr!("settings-font"),
    );
    let just_opened = btn.clicked();
    let mut picked = None;
    widgets::menu_popup(&btn).show(|ui| {
        widgets::menu_body(ui, 220.0);
        dropdown_list(ui, 360.0, |ui| {
            let mut row = |ui: &mut Ui, label: &str, value: &str| {
                let on = current.eq_ignore_ascii_case(value);
                let r = option_row(ui, label, on);
                if on && just_opened {
                    r.scroll_to_me(Some(egui::Align::Center));
                }
                if r.clicked() {
                    picked = Some(value.to_owned());
                    ui.close();
                }
            };
            row(ui, tr!("settings-themes-font"), "");
            for name in theme::BUNDLED_FONTS {
                row(ui, name, name);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                widgets::note(
                    ui,
                    tr!("settings-installed-on-this-pc"),
                    theme::semibold(12.0),
                    theme::text_faint(),
                );
            });
            ui.add_space(4.0);
            let ctx = ui.ctx().clone();
            match theme::installed_fonts(move || ctx.request_repaint()) {
                Some(fonts) => {
                    for f in fonts {
                        row(ui, &f.name, &f.name);
                    }
                }
                None => {
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        widgets::note(
                            ui,
                            tr!("settings-looking-for-fonts"),
                            theme::regular(13.0),
                            theme::text_dim(),
                        );
                    });
                }
            }
        });
    });
    picked.filter(|p| *p != current)
}

fn system_default() -> &'static str {
    tr!("settings-windows-default")
}

pub(super) fn destination_label(app: &App) -> String {
    use crate::destination::Destination;
    match &app.destination {
        Destination::LocalDefault => system_default().to_owned(),
        Destination::LocalDevice(id) => match app.output_devices.iter().find(|d| &d.id == id) {
            Some(d) => d.name.clone(),
            None if app.output_devices.is_empty() => app.destination_name.clone(),
            None => system_default().to_owned(),
        },
    }
}

fn play_on_picker(app: &mut App, ui: &mut Ui) {
    let btn = dropdown_button(
        ui,
        &destination_label(app),
        210.0,
        tr!("settings-output-device"),
    );
    let popup = widgets::menu_popup(&btn);
    play_on_menu(app, btn.clicked(), popup, 340.0);
}

pub(super) fn play_on_menu(app: &mut App, opened: bool, popup: egui::Popup, width: f32) {
    use crate::destination::Destination;

    if opened {
        let card = match &app.destination {
            Destination::LocalDefault => None,
            Destination::LocalDevice(id) => Some(id.as_str()),
        };
        app.output_devices = crate::audio::output_devices(card);
    }
    let mut pick: Option<(Destination, String)> = None;

    popup
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            widgets::menu_body(ui, width);
            let room = ui.ctx().content_rect().height() - 40.0;
            dropdown_list(ui, room.max(160.0), |ui| {
                super::nowplaying::menu_caption(ui, tr!("settings-this-computer"));
                let speaker = Some(theme::icon::MONITOR_SPEAKER);

                if option_row_marked(
                    ui,
                    system_default(),
                    speaker,
                    app.destination == Destination::LocalDefault,
                )
                .clicked()
                {
                    pick = Some((Destination::LocalDefault, String::new()));
                    ui.close();
                }
                for d in &app.output_devices {
                    if option_row_marked(
                        ui,
                        &d.name,
                        speaker,
                        app.destination == Destination::LocalDevice(d.id.clone()),
                    )
                    .clicked()
                    {
                        pick = Some((Destination::LocalDevice(d.id.clone()), d.name.clone()));
                        ui.close();
                    }
                }
            });
        });
    if let Some((to, name)) = pick {
        app.audio
            .send(crate::audio::AudioCmd::SetDestination(to.clone()));
        app.destination = to;
        app.destination_name = name;
    }
}

fn eq_preset_label(name: &'static str) -> &'static str {
    eq_preset_message(name).unwrap_or(name)
}

fn eq_preset_message(name: &str) -> Option<&'static str> {
    Some(match name {
        "Flat" => tr!("settings-eq-flat"),
        "Bass boost" => tr!("settings-eq-bass-boost"),
        "Treble boost" => tr!("settings-eq-treble-boost"),
        "Vocal" => tr!("settings-eq-vocal"),
        "Rock" => tr!("settings-eq-rock"),
        "Pop" => tr!("settings-eq-pop"),
        "Electronic" => tr!("settings-eq-electronic"),
        "Acoustic" => tr!("settings-eq-acoustic"),
        "Classical" => tr!("settings-eq-classical"),
        "Late night" => tr!("settings-eq-late-night"),
        _ => return None,
    })
}

fn settings_equalizer(app: &mut App, ui: &mut Ui) {
    use crate::audio::eq;
    settings_section(ui, tr!("settings-equalizer"), None, None, |ui| {
        setting_row(
            ui,
            tr!("settings-equalizer"),
            Some(tr!("settings-equalizer-desc")),
            |ui| {
                if toggle(ui, &mut app.eq_on, tr!("settings-equalizer")).changed() {
                    app.set_eq();
                }
            },
        );
        ui.add_enabled_ui(app.eq_on, |ui| {
            divider(ui);
            setting_row(ui, tr!("settings-preset"), None, |ui| {
                let btn = dropdown_button(
                    ui,
                    eq::preset_name(&app.eq_gains).map_or(tr!("settings-custom"), eq_preset_label),
                    180.0,
                    tr!("settings-equalizer-preset"),
                );
                let mut pick = None;
                widgets::menu_popup(&btn).show(|ui| {
                    widgets::menu_body(ui, 200.0);
                    dropdown_list(ui, 380.0, |ui| {
                        for (name, gains) in &eq::PRESETS {
                            if option_row(ui, eq_preset_label(name), app.eq_gains == *gains)
                                .clicked()
                            {
                                pick = Some(*gains);
                                ui.close();
                            }
                        }
                    });
                });
                if let Some(g) = pick {
                    app.eq_gains = g;
                    app.set_eq();
                }
            });
            if filter_show(ui, tr!("settings-equalizer-search-words")) {
                divider(ui);
                if eq_bands(ui, &mut app.eq_gains) {
                    app.set_eq();
                }
            }
            divider(ui);
            setting_row(
                ui,
                tr!("settings-prevent-clipping"),
                Some(tr!("settings-prevent-clipping-desc")),
                |ui| {
                    if toggle(ui, &mut app.eq_no_clip, tr!("settings-prevent-clipping")).changed() {
                        app.set_eq();
                    }
                },
            );
        });
    });
}

fn settings_tempo(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("settings-playback-speed"), None, None, |ui| {
        setting_row(
            ui,
            tr!("settings-playback-speed"),
            Some(tr!("settings-playback-speed-desc")),
            |ui| {
                toggle(ui, &mut app.tempo_on, tr!("settings-playback-speed"));
            },
        );
        ui.add_enabled_ui(app.tempo_on, |ui| {
            use crate::audio::tempo::{MAX_SPEED, MIN_SPEED};
            divider(ui);
            setting_row_wide(ui, tr!("settings-speed"), None, SLIDER_W, |ui| {
                step_slider(
                    ui,
                    &mut app.speed,
                    (MIN_SPEED, MAX_SPEED, 0.05),
                    Some(1.0),
                    times,
                    tr!("settings-speed"),
                );
            });
            divider(ui);
            setting_row(
                ui,
                tr!("settings-keep-pitch"),
                Some(tr!("settings-keep-pitch-desc")),
                |ui| {
                    toggle(ui, &mut app.keep_pitch, tr!("settings-keep-pitch"));
                },
            );
            divider(ui);
            setting_row_wide(
                ui,
                tr!("settings-transpose"),
                Some(tr!("settings-transpose-desc")),
                SLIDER_W,
                |ui| {
                    let mut v = app.transpose as f32;
                    let max = crate::audio::tempo::MAX_SEMITONES as f32;
                    step_slider(
                        ui,
                        &mut v,
                        (-max, max, 1.0),
                        Some(0.0),
                        |v| semitones(v.round() as i32),
                        tr!("settings-transpose"),
                    );
                    app.transpose = v.round() as i32;
                },
            );
        });
    });
}

pub(super) fn times(v: f32) -> String {
    format!("{}×", (v * 100.0).round() / 100.0)
}

pub(super) fn semitones(n: i32) -> String {
    match n {
        0 => "0".to_owned(),
        n if n > 0 => format!("+{n}"),
        n => format!("\u{2212}{}", -n),
    }
}

fn eq_bands(ui: &mut Ui, gains: &mut crate::audio::eq::Gains) -> bool {
    use crate::audio::eq::{BANDS, MAX_DB, response};
    const LABELS: [&str; 10] = [
        "31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k",
    ];
    const NAMES: [&str; 10] = [
        "31 Hz", "62 Hz", "125 Hz", "250 Hz", "500 Hz", "1 kHz", "2 kHz", "4 kHz", "8 kHz",
        "16 kHz",
    ];
    const GUTTER: f32 = 34.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 210.0), Sense::hover());
    let fade = if ui.is_enabled() { 1.0 } else { 0.45 };
    let accent = ui
        .ctx()
        .data(|d| d.get_temp::<Color32>(egui::Id::unique("accent")))
        .unwrap_or(theme::RED);
    let p = ui.painter();
    let top = rect.top() + 26.0;
    let bottom = rect.bottom() - 30.0;
    let mid = (top + bottom) / 2.0;
    let y_of = |db: f32| mid - db / MAX_DB * (bottom - top) / 2.0;
    let col_w = (rect.width() - GUTTER) / BANDS.len() as f32;
    let x_of = |i: f32| rect.left() + GUTTER + col_w * (i + 0.5);
    for (db, text) in [(MAX_DB, "+12"), (0.0, "0"), (-MAX_DB, "−12")] {
        p.text(
            pos2(rect.left(), y_of(db)),
            Align2::LEFT_CENTER,
            text,
            theme::regular(11.5),
            theme::with_alpha(theme::text_dim(), fade),
        );
    }
    p.line_segment(
        [pos2(x_of(-0.5), mid), pos2(x_of(9.5), mid)],
        egui::Stroke::new(1.0, theme::glass(0.10 * fade)),
    );

    let db_at = response(gains);
    let curve: Vec<egui::Pos2> = (0..=180)
        .map(|k| {
            let i = 9.0 * k as f32 / 180.0;
            pos2(x_of(i), y_of(db_at(BANDS[0] * 2f32.powf(i))))
        })
        .collect();
    ui.painter_at(rect).add(egui::Shape::line(
        curve,
        egui::Stroke::new(2.0, theme::with_alpha(accent, 0.55 * fade)),
    ));
    let mut changed = false;
    for (i, g) in gains.iter_mut().enumerate() {
        let x = x_of(i as f32);

        let col = Rect::from_min_max(
            pos2(x - col_w / 2.0, top - 8.0),
            pos2(x + col_w / 2.0, bottom + 8.0),
        );
        let mut resp = ui.interact(
            col,
            ui.scope_id().with(("eq-band", i)),
            Sense::click_and_drag(),
        );
        let name = NAMES[i];
        let old = *g;
        if resp.double_clicked() {
            *g = 0.0;
        } else if let Some(pos) = resp.interact_pointer_pos()
            && (resp.dragged() || resp.clicked())
        {
            *g = (((mid - pos.y) / ((bottom - top) / 2.0) * MAX_DB * 2.0).round() / 2.0)
                .clamp(-MAX_DB, MAX_DB);
        }
        if *g != old {
            changed = true;
            resp.mark_changed();
        }
        let value = *g;
        resp.widget_info(|| egui::WidgetInfo::slider(ui.is_enabled(), value as f64, name));
        let resp = resp.on_hover_cursor(egui::CursorIcon::ResizeVertical);
        let h = theme::anim_bool(
            ui.ctx(),
            resp.id.with("h"),
            resp.hovered() || resp.dragged() || resp.has_focus(),
            0.12,
        );
        let track = Rect::from_center_size(pos2(x, mid), vec2(4.0, bottom - top));
        p.rect_filled(track, 2.0, theme::glass(0.15 * fade));
        let knob = pos2(x, y_of(value));
        p.rect_filled(
            Rect::from_two_pos(pos2(x - 2.0, mid), pos2(x + 2.0, knob.y)),
            2.0,
            theme::with_alpha(accent, fade),
        );
        p.circle_filled(knob + vec2(0.0, 1.0), 7.0 + h, theme::shade(0.25 * fade));
        p.circle_filled(knob, 7.0 + h, theme::with_alpha(Color32::WHITE, fade));
        if h > 0.0 {
            let text = match value {
                0.0 => tr!("settings-0-db").to_owned(),
                v if v > 0.0 => format!("+{v} dB"),
                v => format!("−{} dB", -v),
            };
            p.text(
                pos2(x, rect.top() + 9.0),
                Align2::CENTER_CENTER,
                text,
                theme::semibold(12.0),
                theme::with_alpha(theme::text(), h * fade),
            );
        }
        p.text(
            pos2(x, rect.bottom() - 12.0),
            Align2::CENTER_CENTER,
            LABELS[i],
            theme::regular(12.0),
            theme::with_alpha(theme::text_dim(), fade),
        );
    }
    changed
}

fn normalization_desc(app: &App) -> String {
    use crate::audio::Normalize;
    let what = match app.normalize {
        Normalize::Off => return tr!("settings-normalization-off-desc").to_owned(),
        Normalize::Normal => tr!("settings-normalization-normal-desc"),
        Normalize::Quiet => tr!("settings-normalization-quiet-desc"),
    };
    match (
        app.current().is_some(),
        super::shell::normalization_note(app),
    ) {
        (true, Some(note)) => format!("{what} {note}"),
        _ => what.to_owned(),
    }
}

fn stereo_settings(app: &mut App, ui: &mut Ui) {
    use crate::audio::stereo::Crossfeed;
    let before = app.stereo;

    ui.add_enabled_ui(!app.stereo.mono, |ui| {
        setting_row(
            ui,
            tr!("settings-headphone-crossfeed"),
            Some(tr!("settings-headphone-crossfeed-desc")),
            |ui| {
                let shown = if app.stereo.mono {
                    Crossfeed::Off
                } else {
                    app.stereo.crossfeed
                };
                let btn = dropdown_button(
                    ui,
                    shown.label(),
                    120.0,
                    tr!("settings-headphone-crossfeed"),
                );
                widgets::menu_popup(&btn).show(|ui| {
                    widgets::menu_body(ui, 120.0);
                    for c in Crossfeed::ALL {
                        if option_row(ui, c.label(), c == app.stereo.crossfeed).clicked() {
                            app.stereo.crossfeed = c;
                            ui.close();
                        }
                    }
                });
            },
        );
    });
    divider(ui);
    setting_row(
        ui,
        tr!("settings-mono-audio"),
        Some(tr!("settings-mono-audio-desc")),
        |ui| {
            toggle(ui, &mut app.stereo.mono, tr!("settings-mono-audio"));
        },
    );
    divider(ui);
    setting_row_wide(
        ui,
        tr!("settings-balance"),
        Some(tr!("settings-balance-desc")),
        SLIDER_W,
        |ui| {
            let mut b = app.stereo.balance as f32;
            let side = |v: f32| match v {
                0.0 => tr!("settings-centre").to_owned(),
                v if v < 0.0 => format!("L {}", -v),
                v => format!("R {v}"),
            };
            if step_slider(
                ui,
                &mut b,
                (-100.0, 100.0, 5.0),
                Some(0.0),
                side,
                tr!("settings-balance"),
            )
            .changed()
            {
                app.stereo.balance = b as i8;
            }
        },
    );
    if app.stereo != before {
        app.audio.set_stereo(app.stereo);
    }
}

pub(super) fn dropdown_button(ui: &mut Ui, value: &str, width: f32, name: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    let resp = widgets::named(resp, name).on_hover_cursor(egui::CursorIcon::PointingHand);
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered() || open, 0.12);
    ui.painter()
        .rect_filled(rect, 10.0, theme::glass(0.08 + 0.05 * h));
    widgets::text_at(
        ui,
        pos2(rect.left() + 14.0, rect.center().y - 9.0),
        value,
        theme::regular(14.0),
        theme::text(),
        rect.width() - 44.0,
    );
    let glyph = if open {
        theme::icon::CHEVRON_UP
    } else {
        theme::icon::CHEVRON_DOWN
    };
    widgets::icon_at(
        ui,
        pos2(rect.right() - 18.0, rect.center().y),
        glyph,
        15.0,
        theme::lerp_color(theme::text_dim(), theme::text(), h),
    );
    resp
}

fn dropdown_list(ui: &mut Ui, max_height: f32, add: impl FnOnce(&mut Ui)) {
    let key = ui.scope_id().with("overflows");
    let overflows = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    let scroll = &mut ui.spacing_mut().scroll;
    scroll.bar_width = 6.0;
    let gutter = scroll.bar_width + scroll.bar_outer_margin + 2.0;
    let out = egui::ScrollArea::vertical()
        .max_height(max_height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if overflows {
                ui.set_max_width(ui.available_width() - gutter);
            }
            add(ui);
        });
    ui.data_mut(|d| d.insert_temp(key, out.content_size.y > out.inner_rect.height() + 0.5));
}

pub(super) fn option_row(ui: &mut Ui, label: &str, selected: bool) -> egui::Response {
    option_row_marked(ui, label, None, selected)
}

fn option_row_marked(
    ui: &mut Ui,
    label: &str,
    mark: Option<char>,
    selected: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    let resp = widgets::named(resp, label).on_hover_cursor(egui::CursorIcon::PointingHand);
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
    if h > 0.0 || selected {
        ui.painter().rect_filled(
            rect,
            theme::menu_item_radius(),
            theme::glass(0.05 * selected as u8 as f32 + 0.08 * h),
        );
    }
    let font = if selected {
        theme::semibold(14.0)
    } else {
        theme::regular(14.0)
    };
    let mut x = rect.left() + 12.0;
    if let Some(m) = mark {
        widgets::icon_at(
            ui,
            pos2(x + 8.0, rect.center().y),
            m,
            15.0,
            theme::text_dim(),
        );
        x += 26.0;
    }
    widgets::text_at(
        ui,
        pos2(x, rect.center().y - 9.0),
        label,
        font,
        theme::text(),
        rect.right() - 32.0 - x,
    );
    if selected {
        widgets::icon_at(
            ui,
            pos2(rect.right() - 16.0, rect.center().y),
            theme::icon::CHECK,
            15.0,
            theme::text(),
        );
    }
    resp
}

pub(super) fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub(super) fn section_label(ui: &mut Ui, title: &str, value: Option<&str>) {
    ui.add_space(30.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    section_heading(ui, rect, title, value);
    ui.add_space(10.0);
}

fn section_heading(ui: &Ui, rect: Rect, title: &str, value: Option<&str>) {
    ui.painter().text(
        pos2(rect.left() + 2.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        theme::bold(17.0),
        theme::text(),
    );
    if let Some(v) = value {
        ui.painter().text(
            pos2(rect.right() - 2.0, rect.center().y),
            Align2::RIGHT_CENTER,
            v,
            theme::semibold(13.0),
            theme::text_dim(),
        );
    }
}

fn settings_value(value: Option<&str>) -> Option<String> {
    FILTER.with_borrow(|f| {
        if f.words.is_empty() {
            value.map(str::to_owned)
        } else {
            Some(f.tab.to_owned())
        }
    })
}

fn settings_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::glass_panel(0.06))
        .stroke(egui::Stroke::new(1.0, theme::glass_panel(0.05)))
        .corner_radius(theme::panel_radius())
        .inner_margin(egui::Margin::symmetric(20, 6))
}

pub(super) fn settings_card(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    settings_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        body(ui);
    });
}

pub(crate) fn settings_section(
    ui: &mut Ui,
    title: &str,
    value: Option<&str>,
    note: Option<&str>,
    body: impl FnOnce(&mut Ui),
) {
    if !filtering() {
        if FILTER.with_borrow(|f| f.tab == title) {
            ui.add_space(24.0);
        } else {
            section_label(ui, title, value);
        }
        if let Some(n) = note {
            widgets::note(ui, n, theme::regular(13.0), theme::text_dim());
            ui.add_space(12.0);
        }
        settings_card(ui, body);
        return;
    }
    FILTER.with_borrow_mut(|f| {
        f.section = title.to_owned();
        f.in_section = 0;
    });

    const HEADING: f32 = 60.0;
    let area = ui.available_rect_before_wrap();
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("settings-section", title))
            .max_rect(area)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.add_space(HEADING);
    let mut card = settings_frame().begin(&mut child);
    let w = card.content_ui.available_width();
    card.content_ui.set_width(w);
    body(&mut card.content_ui);
    if FILTER.with_borrow(|f| f.in_section > 0) {
        card.end(&mut child);
        let heading = Rect::from_min_size(
            pos2(area.left(), area.top() + 30.0),
            vec2(area.width(), 20.0),
        );
        section_heading(
            ui,
            heading,
            title,
            settings_value(value).as_deref().filter(|v| *v != title),
        );
        ui.advance_cursor_after_rect(child.min_rect());
    }
}

pub(crate) fn setting_row(
    ui: &mut Ui,
    title: &str,
    desc: Option<&str>,
    control: impl FnOnce(&mut Ui),
) {
    setting_row_wide(ui, title, desc, 210.0, control);
}

pub(crate) fn setting_row_wide(
    ui: &mut Ui,
    title: &str,
    desc: Option<&str>,
    control_w: f32,
    control: impl FnOnce(&mut Ui),
) {
    setting_row_response(ui, title, desc, control_w, control);
}

fn setting_row_response(
    ui: &mut Ui,
    title: &str,
    desc: Option<&str>,
    control_w: f32,
    control: impl FnOnce(&mut Ui),
) -> Option<egui::Response> {
    if !filter_show(ui, &format!("{title} {}", desc.unwrap_or_default())) {
        return None;
    }
    let w = ui.available_width();

    let drawn = ui.scope_id().with(("setting-control", title));
    let control_w = control_w.max(ui.data(|d| d.get_temp::<f32>(drawn)).unwrap_or(0.0));
    let text_w = (w - control_w - 20.0).max(200.0);
    let base = widgets::ui_base();
    let title_g = widgets::galley_based(
        ui,
        title,
        theme::semibold(14.5),
        theme::text(),
        text_w,
        base,
    );

    let desc_g = desc.map(|d| {
        widgets::galley_wrapped_based(
            ui,
            d,
            theme::regular(12.5),
            theme::text_dim(),
            text_w,
            3 * (1 + d.matches('\n').count()),
            base,
        )
    });
    let text_h = title_g.size().y + desc_g.as_ref().map_or(0.0, |g| g.size().y + 3.0);
    let h = (text_h + 26.0).max(58.0);
    let (rect, row) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let fade = if ui.is_enabled() { 1.0 } else { 0.45 };
    let top = rect.center().y - text_h / 2.0;

    let x = |g: &egui::Galley| {
        if base.is_some() {
            rect.left() + text_w - g.size().x
        } else {
            rect.left()
        }
    };
    let title_pos = pos2(x(&title_g), top);
    widgets::galley_tipped(
        ui,
        title_pos,
        title_g.clone(),
        theme::with_alpha(theme::text(), fade),
        title,
    );
    if let (Some(d), Some(g)) = (desc, desc_g) {
        let desc_pos = pos2(x(&g), top + title_g.size().y + 3.0);
        widgets::galley_tipped(
            ui,
            desc_pos,
            g,
            theme::with_alpha(theme::text_dim(), fade),
            d,
        );
    }
    let ctl = Rect::from_min_max(pos2(rect.left() + text_w + 20.0, rect.top()), rect.max);
    let mut cui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(ctl)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    control(&mut cui);
    let used = cui.min_rect().width();
    if used > control_w + 0.5 {
        ui.data_mut(|d| d.insert_temp(drawn, used));
        ui.ctx().request_repaint();
    }
    Some(row)
}

pub(super) fn divider(ui: &mut Ui) {
    if !filtering() {
        divider_line(ui);
    }
}

fn divider_line(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, 0.0, theme::glass_panel(0.07));
}

pub(crate) fn toggle(ui: &mut Ui, on: &mut bool, name: &str) -> egui::Response {
    let tl = crate::preset::active().app.toggle_look;
    let [tw, th] = tl.size.unwrap_or([44.0, 26.0]);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(tw, th), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let value = *on;
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), value, name)
    });
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let t = theme::anim_bool(ui.ctx(), resp.id.with("t"), value, 0.16);
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
    let accent = ui
        .ctx()
        .data(|d| d.get_temp::<Color32>(egui::Id::unique("accent")))
        .unwrap_or(theme::RED);
    let fade = if ui.is_enabled() { 1.0 } else { 0.4 };
    let off = theme::glass(0.16 + 0.06 * h);
    let off = if tl.outline {
        Color32::TRANSPARENT
    } else {
        off
    };
    ui.painter().rect_filled(
        rect,
        th / 2.0,
        theme::with_alpha(theme::lerp_color(off, accent, t), fade),
    );
    if tl.outline && t < 1.0 {
        let line = match tl.off_outline {
            Some([px, a]) => egui::Stroke::new(
                px,
                theme::with_alpha(
                    if theme::light() {
                        Color32::BLACK
                    } else {
                        Color32::WHITE
                    },
                    a * (1.0 - t) * fade,
                ),
            ),
            None => egui::Stroke::new(1.5, theme::with_alpha(theme::text_dim(), (1.0 - t) * fade)),
        };
        ui.painter()
            .rect_stroke(rect, th / 2.0, line, egui::StrokeKind::Inside);
    }
    if tl.on_outline && t > 0.0 {
        ui.painter().rect_filled(
            rect,
            th / 2.0,
            theme::with_alpha(theme::shade(1.0), t * fade),
        );
        ui.painter().rect_stroke(
            rect,
            th / 2.0,
            egui::Stroke::new(2.0, theme::with_alpha(Color32::WHITE, t * fade)),
            egui::StrokeKind::Inside,
        );
    }
    let knob_r = tl.knob.unwrap_or(20.0) / 2.0;
    let knob = pos2(
        egui::lerp(rect.left() + th / 2.0..=rect.right() - th / 2.0, t),
        rect.center().y,
    );
    ui.painter()
        .circle_filled(knob + vec2(0.0, 1.0), knob_r, theme::shade(0.25 * fade));

    let pale = accent.r() as u32 + accent.g() as u32 + accent.b() as u32 > 620 && !tl.on_outline;
    let on_knob = if pale {
        Color32::from_gray(24)
    } else {
        Color32::WHITE
    };
    ui.painter().circle_filled(
        knob,
        knob_r,
        theme::with_alpha(
            if tl.outline && t < 0.5 {
                theme::text_dim()
            } else if t < 0.5 {
                Color32::WHITE
            } else {
                on_knob
            },
            fade,
        ),
    );
    resp
}

fn seconds_slider(
    ui: &mut Ui,
    v: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    name: &str,
) -> egui::Response {
    let mut f = *v as f32;
    let resp = step_slider(
        ui,
        &mut f,
        (*range.start() as f32, *range.end() as f32, 1.0),
        None,
        |v| format!("{v} s"),
        name,
    );
    *v = f as u32;
    resp
}

fn step_slider(
    ui: &mut Ui,
    v: &mut f32,
    range: (f32, f32, f32),
    from: Option<f32>,
    text: impl Fn(f32) -> String,
    name: &str,
) -> egui::Response {
    step_slider_home(ui, v, range, from, from, text, name)
}

fn step_slider_home(
    ui: &mut Ui,
    v: &mut f32,
    (lo, hi, step): (f32, f32, f32),
    fill_from: Option<f32>,
    home: Option<f32>,
    text: impl Fn(f32) -> String,
    name: &str,
) -> egui::Response {
    let label = |ui: &mut Ui, g: std::sync::Arc<egui::Galley>, w: Option<f32>, color: Color32| {
        let (rect, _) = ui.allocate_exact_size(vec2(w.unwrap_or(g.size().x), 26.0), Sense::hover());
        ui.painter().galley(
            pos2(
                rect.right() - g.size().x,
                rect.center().y - g.size().y / 2.0,
            ),
            g,
            color,
        );
    };
    let end = |ui: &Ui, v: f32| {
        widgets::galley(ui, &text(v), theme::regular(12.0), theme::text_dim(), 60.0)
    };
    let (hi_g, lo_g) = (end(ui, hi), end(ui, lo));
    label(
        ui,
        widgets::galley(ui, &text(*v), theme::semibold(13.0), theme::text(), 60.0),
        Some(40.0),
        theme::text(),
    );
    ui.add_space(6.0);
    label(ui, hi_g, None, theme::text_dim());

    let width = (ui.available_width() - lo_g.size().x - 2.0 * ui.spacing().item_spacing.x)
        .clamp(60.0, 170.0);
    let resp = slider_track_home(ui, v, (lo, hi, step), fill_from, home, width, name);
    label(ui, lo_g, None, theme::text_dim());
    resp
}

const SLIDER_W: f32 = 310.0;

pub(super) fn slider_track(
    ui: &mut Ui,
    v: &mut f32,
    range: (f32, f32, f32),
    from: Option<f32>,
    width: f32,
    name: &str,
) -> egui::Response {
    slider_track_home(ui, v, range, from, from, width, name)
}

pub(super) fn slider_track_home(
    ui: &mut Ui,
    v: &mut f32,
    (lo, hi, step): (f32, f32, f32),
    fill_from: Option<f32>,
    home: Option<f32>,
    width: f32,
    name: &str,
) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width, 26.0), Sense::click_and_drag());
    let track = Rect::from_center_size(rect.center(), vec2(rect.width() - 16.0, 4.0));
    let old = *v;

    if let Some(home) = home.filter(|_| resp.double_clicked()) {
        *v = home;
    } else if let Some(p) = resp.interact_pointer_pos()
        && (resp.dragged() || resp.clicked())
    {
        let t = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
        *v = (((lo + t * (hi - lo)) / step).round() * step).clamp(lo, hi);
    }
    if *v != old {
        resp.mark_changed();
    }
    let value = *v;
    resp.widget_info(|| egui::WidgetInfo::slider(ui.is_enabled(), value as f64, name));
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let h = theme::anim_bool(
        ui.ctx(),
        resp.id.with("h"),
        resp.hovered() || resp.dragged(),
        0.12,
    );
    let accent = ui
        .ctx()
        .data(|d| d.get_temp::<Color32>(egui::Id::unique("accent")))
        .unwrap_or(theme::RED);
    let x = |v: f32| egui::lerp(track.left()..=track.right(), (v - lo) / (hi - lo));
    let knob = pos2(x(value), track.center().y);
    let from = x(fill_from.unwrap_or(lo));
    ui.painter().rect_filled(track, 2.0, theme::glass(0.15));
    ui.painter().rect_filled(
        Rect::from_min_max(
            pos2(from.min(knob.x), track.min.y),
            pos2(from.max(knob.x), track.max.y),
        ),
        2.0,
        accent,
    );
    ui.painter()
        .circle_filled(knob + vec2(0.0, 1.0), 7.0 + h, theme::shade(0.25));
    ui.painter().circle_filled(knob, 7.0 + h, Color32::WHITE);
    resp
}

pub(super) fn keycap(ui: &Ui, right: egui::Pos2, key: &str) -> f32 {
    let g = widgets::galley(ui, key, theme::semibold(12.5), theme::text(), 200.0);
    let size = vec2((g.size().x + 18.0).max(30.0), 26.0);
    let rect = Rect::from_min_size(pos2(right.x - size.x, right.y - size.y / 2.0), size);
    ui.painter().rect_filled(rect, 7.0, theme::glass(0.08));
    ui.painter().rect_stroke(
        rect,
        7.0,
        egui::Stroke::new(1.0, theme::glass(0.12)),
        egui::StrokeKind::Inside,
    );
    ui.painter().rect_filled(
        Rect::from_min_max(
            pos2(rect.left() + 2.0, rect.bottom() - 2.0),
            pos2(rect.right() - 2.0, rect.bottom()),
        ),
        2.0,
        theme::shade(0.25),
    );
    ui.painter()
        .galley(rect.center() - g.size() / 2.0, g, theme::text());
    rect.left()
}

#[cfg(test)]
mod settings_search_tests {
    use super::*;

    fn words(q: &str) -> Vec<String> {
        q.to_lowercase()
            .split_whitespace()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn every_word_has_to_be_there_in_any_case() {
        assert!(words_match(&words("Always TOP"), "Window", "Always on top"));
        assert!(!words_match(
            &words("always discord"),
            "Window",
            "Always on top"
        ));
    }

    #[test]
    fn a_section_s_name_counts_for_its_rows() {
        assert!(words_match(&words("network"), "Network", "Test connection"));
        assert!(words_match(
            &words("network test"),
            "Network",
            "Test connection"
        ));
    }

    fn section_with_a_row(q: &str) -> (bool, f32) {
        let ctx = egui::Context::default();
        let (mut ran, mut height) = (false, 0.0);
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            FILTER.set(SettingsFilter {
                words: words(q),
                ..Default::default()
            });
            let top = ui.cursor().top();
            settings_section(ui, "Window", None, None, |ui| {
                setting_row(
                    ui,
                    "Always on top",
                    Some("Keeps the window above others."),
                    |_| ran = true,
                );
            });
            height = ui.cursor().top() - top;
            FILTER.take();
        });
        output.textures_delta.clear();
        (ran, height)
    }

    #[test]
    fn a_section_with_nothing_found_takes_no_room() {
        let (ran, height) = section_with_a_row("discord");
        assert!(!ran);
        assert_eq!(height, 0.0);
    }

    #[test]
    fn a_section_with_a_match_shows_it() {
        let (ran, height) = section_with_a_row("window");
        assert!(ran);
        assert!(
            height > 60.0,
            "the heading and the row need room, got {height}"
        );
    }

    #[test]
    fn rows_elsewhere_are_never_filtered() {
        assert!(!filtering());
        assert!(filter_hit("anything at all"));
    }
}

#[cfg(test)]
mod eq_preset_tests {
    #[test]
    fn every_equalizer_preset_has_a_message() {
        for (name, _) in &crate::audio::eq::PRESETS {
            assert!(super::eq_preset_message(name).is_some(), "{name}");
        }
    }
}
