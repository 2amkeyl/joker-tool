use egui::{Align2, Key, Modifiers, Rect, RichText, Sense, Ui, Vec2, pos2, vec2};

use crate::model::{Target, Thumb};
use crate::theme::{self, icon};

use super::pages::SettingsTab;
use super::{Action, App, Page, Repeat, START_PAGES, notes, start_page, widgets};

const RECENT: usize = 8;

#[derive(Default)]
pub(super) struct Palette {
    open: bool,
    query: String,
    selected: usize,
    fresh: bool,
    keys: (bool, bool, bool, bool, bool),
    recent: Vec<Command>,
}

fn id() -> egui::Id {
    egui::Id::unique("command-palette")
}

#[derive(Clone, PartialEq)]
enum Command {
    Go(Page),
    NowPlaying,
    Setting(SettingsTab, &'static str),
    Open(Target),
    Search(String),
    Act(Act),
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    TogglePlay,
    Next,
    Prev,
    Shuffle,
    Repeat,
    Lyrics,
    Queue,
    FullScreen,
    Recognize,
}

#[derive(Clone, Copy, PartialEq)]
enum Group {
    Pages,
    Settings,
    Playlists,
    Actions,
    Search,
}

impl Group {
    fn label(self) -> &'static str {
        match self {
            Self::Pages => crate::tr!("palette-pages"),
            Self::Settings => crate::tr!("settings-title"),
            Self::Playlists => crate::tr!("nav-playlists"),
            Self::Actions => crate::tr!("palette-actions"),
            Self::Search => crate::tr!("settings-search"),
        }
    }
}

struct Entry {
    cmd: Command,
    group: Group,
    label: String,
    detail: &'static str,
    glyph: char,
    cover: Vec<Thumb>,
}

fn sections() -> [(&'static str, SettingsTab); 15] {
    use SettingsTab::*;
    let mut all = [("", General); 15];

    for (slot, tab) in all.iter_mut().zip(SettingsTab::ALL) {
        *slot = (tab.label(), tab);
    }
    all[8..].copy_from_slice(&[
        (tr!("settings-playback-speed"), Playback),
        (tr!("settings-lyrics-timing"), Lyrics),
        (tr!("settings-content"), Playback),
        (tr!("settings-colours"), General),
        (tr!("settings-window"), General),
        (tr!("settings-network"), Advanced),
        (tr!("settings-storage"), Advanced),
    ]);
    all
}

impl Palette {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }
}

pub(super) fn shortcut(app: &mut App, ctx: &egui::Context) {
    let p = &mut app.palette;

    let other_modal = ctx
        .memory(|m| m.top_modal_layer())
        .is_some_and(|l| l.id != id());
    if app.dialog.is_some() || other_modal {
        p.open = false;
        return;
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K)) {
        p.open = !p.open;
        p.query.clear();
        p.selected = 0;
        p.fresh = true;
    }
    p.keys = if p.open {
        ctx.input_mut(|i| {
            let enter_started = i.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key {
                        key: Key::Enter,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                        ..
                    }
                )
            });
            let mut key = |k| i.consume_key(Modifiers::NONE, k);
            (
                key(Key::ArrowUp),
                key(Key::ArrowDown),
                key(Key::Enter),
                key(Key::Escape),
                enter_started,
            )
        })
    } else {
        Default::default()
    };
}

fn entries(app: &App) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut add = |group, cmd, label: &str, detail, glyph| {
        out.push(Entry {
            cmd,
            group,
            label: label.to_owned(),
            detail,
            glyph,
            cover: Vec::new(),
        })
    };
    for (_, page) in START_PAGES {
        if start_page(&page) == page {
            let glyph = match page {
                Page::Home => icon::HOUSE,
                Page::Explore | Page::Mood(_) => icon::COMPASS,
                Page::Library(_) | Page::Album(_) | Page::Playlist(_) => icon::LIBRARY,
                Page::Artist(_) => icon::USER,
                Page::Search(_) => icon::SEARCH,
                Page::Settings => icon::SETTINGS,
                Page::JokerHub => icon::DISCORD,
                Page::TftComps => icon::TFT,
                Page::Tweaks => icon::LIST_CHECKS,
            };
            let label = super::start_page_label(&page);
            add(Group::Pages, Command::Go(page), &label, "", glyph);
        }
    }
    add(
        Group::Pages,
        Command::Go(Page::JokerHub),
        crate::tr!("joker-tools-title"),
        "",
        icon::DISCORD,
    );
    add(
        Group::Pages,
        Command::Go(Page::Tweaks),
        crate::tr!("tweaks-title"),
        "Windows",
        icon::LIST_CHECKS,
    );
    add(
        Group::Pages,
        Command::Go(Page::TftComps),
        crate::tr!("tft-comps-title"),
        "TFT Academy",
        icon::TFT,
    );
    add(
        Group::Pages,
        Command::Go(Page::Settings),
        crate::tr!("settings-title"),
        "",
        icon::SETTINGS,
    );
    let song = app.current().is_some();
    if song {
        add(
            Group::Pages,
            Command::NowPlaying,
            crate::tr!("ui-now-playing"),
            "",
            icon::MUSIC,
        );
    }
    for (name, tab) in sections() {
        add(
            Group::Settings,
            Command::Setting(tab, name),
            name,
            if name == tab.label() { "" } else { tab.label() },
            icon::SETTINGS,
        );
    }
    let cards = app
        .library
        .as_ref()
        .map(|l| l.playlists.as_slice())
        .or(app.sidebar_cache.as_deref())
        .unwrap_or_default();

    let lists: Vec<_> = super::collections::pinned_first(&app.pinned, cards, 0..cards.len())
        .into_iter()
        .map(|i| &cards[i])
        .filter(|c| !matches!(c.target, Target::Song(_)))
        .collect();
    for c in &lists {
        add(
            Group::Playlists,
            Command::Open(c.target.clone()),
            &c.title,
            "",
            icon::LIST_MUSIC,
        );
    }
    let act = |a| Command::Act(a);
    if song {
        let playing = app.playing();
        add(
            Group::Actions,
            act(Act::TogglePlay),
            if playing {
                crate::tr!("ui-pause")
            } else {
                crate::tr!("ui-play")
            },
            crate::tr!("settings-space"),
            if playing { icon::PAUSE } else { icon::PLAY },
        );
        add(
            Group::Actions,
            act(Act::Next),
            crate::tr!("player-next-song"),
            "Ctrl + →",
            icon::SKIP_FORWARD,
        );
        add(
            Group::Actions,
            act(Act::Prev),
            crate::tr!("player-previous-song"),
            "Ctrl + ←",
            icon::SKIP_BACK,
        );
        add(
            Group::Actions,
            act(Act::Shuffle),
            if app.queue.shuffled() {
                crate::tr!("player-shuffle-off")
            } else {
                crate::tr!("player-shuffle-on")
            },
            "",
            icon::SHUFFLE,
        );
        add(
            Group::Actions,
            act(Act::Lyrics),
            crate::tr!("settings-lyrics-and-now-playing"),
            "L",
            icon::MIC_VOCAL,
        );
        let (label, glyph) = if app.fullscreen {
            (crate::tr!("player-exit-full-screen"), icon::SHRINK)
        } else {
            (crate::tr!("player-full-screen"), icon::EXPAND)
        };
        add(Group::Actions, act(Act::FullScreen), label, "F", glyph);
    }

    let (label, glyph) = match app.queue.repeat.next() {
        Repeat::Off => (crate::tr!("player-repeat-off"), icon::REPEAT),
        Repeat::All => (crate::tr!("player-repeat-all"), icon::REPEAT),
        Repeat::One => (crate::tr!("player-repeat-one"), icon::REPEAT_1),
    };
    add(Group::Actions, act(Act::Repeat), label, "", glyph);
    add(
        Group::Actions,
        act(Act::Recognize),
        crate::tr!("recognize-song"),
        crate::tr!("recognize-experimental"),
        icon::HEADPHONES,
    );
    add(
        Group::Actions,
        act(Act::Queue),
        if app.queue_shown() {
            crate::tr!("player-hide-queue")
        } else {
            crate::tr!("player-show-queue")
        },
        "",
        icon::LIST_MUSIC,
    );

    for (e, c) in out
        .iter_mut()
        .filter(|e| e.group == Group::Playlists)
        .zip(lists)
    {
        e.cover = c.thumbs.clone();
    }
    out
}

fn fuzzy_score(query: &str, text: &str) -> Option<i32> {
    let text: Vec<char> = text.to_lowercase().chars().collect();
    query
        .to_lowercase()
        .split_whitespace()
        .try_fold(0, |sum, word| {
            Some(sum + word_score(&word.chars().collect::<Vec<_>>(), &text)?)
        })
}

fn word_score(word: &[char], text: &[char]) -> Option<i32> {
    let starts = text
        .iter()
        .enumerate()
        .filter(|(_, c)| **c == word[0])
        .map(|(i, _)| i);
    starts
        .filter_map(|start| {
            let (mut score, mut at, mut last) = (if start == 0 { 4 } else { 0 }, start, None);
            for &c in word {
                let i = at + text[at..].iter().position(|&t| t == c)?;
                score += 1;
                if i == 0 || !text[i - 1].is_alphanumeric() {
                    score += 8;
                }
                if last.is_some_and(|l| l + 1 == i) {
                    score += 6;
                }
                (last, at) = (Some(i), i + 1);
            }
            Some(score)
        })
        .max()
}

fn rank(entries: Vec<Entry>, query: &str, recent: &[Command]) -> Vec<Entry> {
    let mut scored: Vec<(i32, Entry)> = entries
        .into_iter()
        .filter_map(|e| {
            let score = fuzzy_score(query, &format!("{} {}", e.label, e.detail))?;
            let lately = recent
                .iter()
                .position(|c| *c == e.cmd)
                .map_or(0, |i| 2 * (RECENT - i) as i32);
            Some((score + lately, e))
        })
        .collect();

    scored.sort_by_key(|(score, _)| -score);
    let mut groups = Vec::new();
    for (_, e) in &scored {
        if !groups.contains(&e.group) {
            groups.push(e.group);
        }
    }
    scored.sort_by_key(|(_, e)| groups.iter().position(|g| *g == e.group));
    scored.into_iter().map(|(_, e)| e).collect()
}

fn results(entries: Vec<Entry>, query: &str, recent: &[Command]) -> Vec<Entry> {
    let mut list = rank(entries, query, recent);
    let query = query.trim();
    if !query.is_empty() {
        let label = tr!("palette-search-for", query = query);
        list.push(Entry {
            cmd: Command::Search(query.to_owned()),
            group: Group::Search,
            label,
            detail: "",
            glyph: icon::SEARCH,
            cover: Vec::new(),
        });
    }
    list
}

pub(super) fn show(app: &mut App, ctx: &egui::Context) {
    if !app.palette.open {
        return;
    }
    let all = entries(app);
    let p = &mut app.palette;
    let (up, down, enter, esc, _enter_started) = std::mem::take(&mut p.keys);
    let screen = ctx.content_rect();
    widgets::modal_extras(ctx, id());
    let area = egui::Modal::default_area(id()).anchor(
        Align2::CENTER_TOP,
        vec2(0.0, (screen.height() * 0.12).max(24.0)),
    );
    let modal = egui::Modal::new(id())
        .area(area)
        .frame(notes::surface())
        .backdrop_color(theme::shade(0.45))
        .show(ctx, |ui| {
            ui.set_width(560.0_f32.min(screen.width() - 32.0));
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::hover());
            widgets::icon_at(
                ui,
                pos2(rect.left() + 24.0, rect.center().y),
                icon::SEARCH,
                17.0,
                theme::text_dim(),
            );
            let inner = Rect::from_min_max(
                pos2(rect.left() + 46.0, rect.top()),
                pos2(rect.right() - 18.0, rect.bottom()),
            );
            let edit = ui.put(
                inner,
                egui::TextEdit::singleline(&mut p.query)
                    .hint_text(
                        RichText::new(crate::tr!("palette-search")).color(theme::text_faint()),
                    )
                    .font(theme::regular(16.0))
                    .frame(egui::Frame::NONE)
                    .align(Align2::LEFT_CENTER)
                    .desired_width(inner.width()),
            );

            if !edit.has_focus() {
                edit.request_focus();
            }

            let top = std::mem::take(&mut p.fresh) || edit.changed();
            if top {
                p.selected = 0;
            }

            let list = results(all, &p.query, &p.recent);
            let n = list.len();
            p.selected = p.selected.min(n.saturating_sub(1));
            if n > 0 && down {
                p.selected = (p.selected + 1) % n;
            }
            if n > 0 && up {
                p.selected = (p.selected + n - 1) % n;
            }
            let mut run = enter.then_some(p.selected).filter(|_| n > 0);
            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(line, 0.0, theme::glass(0.08));
            let mut chosen = None;

            egui::Frame::new()
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);

                    let max = (screen.height() * 0.6).min(420.0);
                    let mut scroll = egui::ScrollArea::vertical()
                        .max_height(max)
                        .min_scrolled_height(max)
                        .auto_shrink([false, true]);
                    if top {
                        scroll = scroll.vertical_scroll_offset(0.0);
                    }
                    scroll.show(ui, |ui| {
                        let mut group = None;
                        for (i, e) in list.iter().enumerate() {
                            if group != Some(e.group) {
                                group = Some(e.group);
                                heading(ui, e.group.label());
                            }
                            let selected = i == p.selected;
                            let (resp, activate) = row(ui, e, selected);
                            if i == p.selected {
                                chosen = Some(resp.id);
                                if up || down {
                                    resp.scroll_to_me(None);
                                }
                            }

                            if resp.hovered() && moved {
                                p.selected = i;
                            }
                            if activate {
                                run = Some(i);
                            }
                        }
                    });
                });
            (edit.id, chosen, run.and_then(|i| list.into_iter().nth(i)))
        });

    let (edit, chosen, run) = modal.inner;
    ctx.accesskit_node_builder(edit, |node| {
        node.set_label(crate::tr!("palette-title"));
        if let Some(row) = chosen {
            node.set_active_descendant(row.accesskit_id());
        }
    });
    if esc || modal.backdrop_response.clicked() {
        app.palette.open = false;
    }
    let Some(entry) = run else { return };
    let p = &mut app.palette;
    p.open = false;
    if !matches!(entry.cmd, Command::Search(_)) {
        p.recent.retain(|c| *c != entry.cmd);
        p.recent.insert(0, entry.cmd.clone());
        p.recent.truncate(RECENT);
    }
    run_command(app, ctx, entry.cmd);
    ctx.request_repaint();
}

fn heading(ui: &mut Ui, label: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    ui.painter().text(
        pos2(rect.left() + 10.0, rect.bottom() - 7.0),
        Align2::LEFT_BOTTOM,
        label.to_uppercase(),
        theme::semibold(11.0),
        theme::text_faint(),
    );
}

fn row(ui: &mut Ui, e: &Entry, selected: bool) -> (egui::Response, bool) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    let name = [e.label.as_str(), e.detail, e.group.label()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, selected, &name)
    });
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if !ui.is_rect_visible(rect) {
        return (resp, false);
    }
    let s = theme::anim_bool(ui.ctx(), resp.id.with("s"), selected, 0.1);
    if s > 0.0 {
        ui.painter().rect_filled(rect, 8.0, theme::glass(0.10 * s));
    }
    let mid = rect.center().y;
    let at = pos2(rect.left() + 20.0, mid);
    if e.cover.is_empty() {
        widgets::icon_at(
            ui,
            at,
            e.glyph,
            16.0,
            theme::lerp_color(theme::text_dim(), theme::text(), s),
        );
    } else {
        widgets::paint_cover(
            ui,
            Rect::from_center_size(at, Vec2::splat(26.0)),
            &e.cover,
            theme::thumb_radius() * 26.0 / 36.0,
            1.0,
        );
    }
    let detail_w = if e.detail.is_empty() {
        0.0
    } else {
        ui.painter()
            .text(
                pos2(rect.right() - 12.0, mid),
                Align2::RIGHT_CENTER,
                e.detail,
                theme::regular(12.5),
                theme::text_faint(),
            )
            .width()
            + 16.0
    };
    let x = rect.left() + 42.0;
    let g = widgets::galley(
        ui,
        &e.label,
        theme::regular(14.0),
        theme::text(),
        rect.right() - 12.0 - detail_w - x,
    );
    let pos = pos2(x, mid - g.size().y / 2.0);
    widgets::galley_tipped(ui, pos, g, theme::text(), &e.label);
    let activated = resp.clicked();
    (resp, activated)
}

fn run_command(app: &mut App, ctx: &egui::Context, cmd: Command) {
    let to_page = matches!(
        cmd,
        Command::Go(_) | Command::Setting(..) | Command::Open(_) | Command::Search(_)
    );
    if to_page && app.fullscreen {
        app.set_fullscreen(ctx, false);
    }
    match cmd {
        Command::Go(page) => app.actions.push(Action::Go(page)),
        Command::NowPlaying => app.actions.push(Action::OpenNowPlaying(true)),
        Command::Setting(tab, name) => {
            app.go(Page::Settings);
            app.settings_tab = tab;
            app.settings_page = true;
            if name != tab.label() {
                app.settings_query = name.to_owned();
            }
        }
        Command::Open(target) => app.actions.push(Action::Open(target)),
        Command::Search(q) => app.actions.push(match crate::link::parse(&q) {
            Some(link) => Action::OpenLink(link, false),
            None => Action::Go(Page::Search(q)),
        }),
        Command::Act(a) => match a {
            Act::TogglePlay => app.actions.push(Action::TogglePlay),
            Act::Next => app.next(),
            Act::Prev => app.prev(),
            Act::Shuffle => app.toggle_shuffle(),
            Act::Repeat => app.queue.repeat = app.queue.repeat.next(),
            Act::Lyrics => app.toggle_lyrics(),
            Act::Recognize => super::recognize::start(app),
            Act::Queue => app.toggle_queue(),
            Act::FullScreen => {
                app.np_open = true;
                app.toggle_fullscreen(ctx);
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(group: Group, label: &str) -> Entry {
        Entry {
            cmd: Command::Search(label.to_owned()),
            group,
            label: label.to_owned(),
            detail: "",
            glyph: icon::PLAY,
            cover: Vec::new(),
        }
    }

    fn labels(list: &[Entry]) -> Vec<&str> {
        list.iter().map(|e| e.label.as_str()).collect()
    }

    #[test]
    fn sections_are_in_settings() {
        let code = [concat!(
            include_str!("pages.rs"),
            include_str!("pages/settings.rs")
        )]
        .concat()
        .replace("crate::", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace("( ", "(");

        let titled = |name: &str| {
            code.contains(&format!("(ui, \"{name}\""))
                || code.match_indices("(ui, tr!(\"").any(|(i, _)| {
                    let rest = &code[i + 10..];
                    let id = &rest[..rest.find('"').unwrap_or(0)];
                    crate::i18n::text(Box::leak(id.to_owned().into_boxed_str())) == name
                })
        };

        for tab in SettingsTab::ALL {
            assert!(
                sections()
                    .iter()
                    .any(|&(name, t)| t == tab && name == tab.label()),
                "{:?} isn't listed as its own tab",
                tab.label()
            );
        }
        for (name, tab) in sections()
            .into_iter()
            .filter(|(name, tab)| *name != tab.label())
        {
            assert!(
                titled(name),
                "no section titled {name:?} in {:?}",
                tab.label()
            );
        }
    }

    #[test]
    fn matches_letters_in_order() {
        assert!(fuzzy_score("nxt", "Next song").is_some());
        assert!(fuzzy_score("NEXT", "next song").is_some());
        assert_eq!(fuzzy_score("txn", "Next song"), None, "out of order");
        assert_eq!(fuzzy_score("nexts", "Next"), None, "a letter too many");
        assert_eq!(
            fuzzy_score("", "anything"),
            Some(0),
            "nothing typed matches everything"
        );
    }

    #[test]
    fn every_word_in_any_order() {
        assert!(fuzzy_score("song next", "Next song").is_some());
        assert_eq!(fuzzy_score("next radio", "Next song"), None);
    }

    #[test]
    fn word_starts_and_runs_count_more() {
        assert!(
            fuzzy_score("pl", "Playlists") > fuzzy_score("pl", "Apple"),
            "a word's start over its middle"
        );
        assert!(
            fuzzy_score("mu", "Music") > fuzzy_score("mu", "Menu"),
            "together over apart"
        );
        assert!(
            fuzzy_score("lib", "Library") > fuzzy_score("lib", "Public library"),
            "the start of it all over a later word"
        );

        assert_eq!(
            fuzzy_score("pla", "Apple Playlist"),
            fuzzy_score("pla", "x Playlist")
        );
    }

    #[test]
    fn groups_go_by_their_best_match() {
        let list = vec![
            entry(Group::Pages, "Library › Playlists"),
            entry(Group::Settings, "Lyrics"),
            entry(Group::Actions, "Play this song"),
            entry(Group::Pages, "Home"),
        ];
        assert_eq!(
            labels(&rank(list, "play", &[])),
            ["Play this song", "Library › Playlists"]
        );
    }

    #[test]
    fn ties_keep_the_listed_order() {
        let list = vec![
            entry(Group::Pages, "Home"),
            entry(Group::Pages, "Explore"),
            entry(Group::Actions, "Play"),
            entry(Group::Pages, "Settings"),
        ];
        assert_eq!(
            labels(&rank(list, "", &[])),
            ["Home", "Explore", "Settings", "Play"]
        );
    }

    #[test]
    fn recent_ones_rank_higher() {
        let list = || {
            vec![
                entry(Group::Pages, "Home"),
                entry(Group::Pages, "Explore"),
                entry(Group::Actions, "Play"),
                entry(Group::Actions, "Pause"),
            ]
        };
        let recent = [
            Command::Search("Pause".into()),
            Command::Search("Explore".into()),
        ];
        assert_eq!(
            labels(&rank(list(), "", &recent)),
            ["Pause", "Play", "Explore", "Home"]
        );

        assert_eq!(labels(&rank(list(), "pla", &recent))[0], "Play");
    }
}
