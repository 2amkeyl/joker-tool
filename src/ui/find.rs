use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use egui::{Rect, Sense, Ui, Vec2, pos2, vec2};

use super::widgets::{icon_at, named};
use super::{LibTab, Page};
use crate::model::{Card, Track};
use crate::theme::{self, icon};

const MIN_SONGS: usize = 12;
pub const BOX_W: f32 = 260.0;
const BOX_H: f32 = 38.0;

const KEEP_SORTS: usize = 100;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, serde::Serialize, serde::Deserialize)]
pub enum Sort {
    #[default]
    Default,
    Title,
    TitleDesc,
    Artist,
    Album,
    Duration,
    Reversed,
}

#[derive(Default)]
pub struct ListFind {
    page: Option<Page>,
    query: String,
    pub hide_explicit: bool,
    pub sorts: Vec<(String, Sort)>,
    held: Option<Page>,
    memo: RefCell<Option<Memo>>,
    card_memo: RefCell<Option<(Sort, ListKey, Vec<usize>)>>,
}

struct Memo {
    query: String,
    hide_explicit: bool,
    sort: Sort,
    list: ListKey,
    rows: Vec<usize>,
}

type ListKey = (usize, usize, u64);

fn list_key(tracks: &[Track]) -> ListKey {
    let mut ids = DefaultHasher::new();
    for t in tracks {
        t.id.hash(&mut ids);
    }
    (tracks.as_ptr() as usize, tracks.len(), ids.finish())
}

impl ListFind {
    pub fn rows(&self, page: &Page, tracks: &[Track]) -> Option<Vec<usize>> {
        let asked = if self.page.as_ref() == Some(page) {
            self.query.as_str()
        } else {
            ""
        };
        let sort = self.sort(page);
        if asked.trim().is_empty()
            && sort == Sort::Default
            && !(self.hide_explicit && tracks.iter().any(|t| t.explicit))
        {
            return None;
        }
        let list = list_key(tracks);
        let mut memo = self.memo.borrow_mut();
        if let Some(m) = memo.as_ref().filter(|m| {
            m.query == asked
                && m.hide_explicit == self.hide_explicit
                && m.sort == sort
                && m.list == list
        }) {
            return Some(m.rows.clone());
        }
        let query = fold(asked);
        let words: Vec<&str> = query.split_whitespace().collect();
        let mut rows: Vec<usize> = tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| !(self.hide_explicit && t.explicit) && matches(t, &words))
            .map(|(i, _)| i)
            .collect();
        sort_rows(&mut rows, tracks, sort);
        *memo = Some(Memo {
            query: asked.to_owned(),
            hide_explicit: self.hide_explicit,
            sort,
            list,
            rows: rows.clone(),
        });
        Some(rows)
    }

    pub fn sorted(&self, page: &Page, tracks: &[Track]) -> Option<Vec<usize>> {
        let sort = self.sort(page);
        (sort != Sort::Default).then(|| {
            let mut rows: Vec<usize> = (0..tracks.len()).collect();
            sort_rows(&mut rows, tracks, sort);
            rows
        })
    }

    pub fn searching(&self, page: &Page) -> bool {
        self.page.as_ref() == Some(page) && !self.query.trim().is_empty()
    }

    pub fn reordered(&self, page: &Page) -> bool {
        self.sort(page) != Sort::Default
    }

    pub fn sort(&self, page: &Page) -> Sort {
        if self.held.as_ref() == Some(page) {
            return Sort::Default;
        }
        list_id(page)
            .and_then(|id| self.sorts.iter().find(|(k, _)| *k == id))
            .map_or(Sort::Default, |(_, s)| *s)
    }

    pub fn set_sort(&mut self, page: &Page, sort: Sort) {
        let Some(id) = list_id(page) else { return };
        self.sorts.retain(|(k, _)| *k != id);
        if sort != Sort::Default {
            self.sorts.insert(0, (id, sort));
            self.sorts.truncate(KEEP_SORTS);
        }
    }

    pub fn hold(&mut self, page: &Page, held: bool) {
        if held {
            self.held = Some(page.clone());
        } else if self.held.as_ref() == Some(page) {
            self.held = None;
        }
    }

    pub fn holding(&self, page: &Page) -> bool {
        self.held.as_ref() == Some(page)
    }

    pub fn cards(&self, page: &Page, cards: &[Card]) -> Vec<usize> {
        let mut rows: Vec<usize> = (0..cards.len()).collect();
        let sort = self.sort(page);
        if !matches!(sort, Sort::Title | Sort::TitleDesc) {
            return rows;
        }
        let mut titles = DefaultHasher::new();
        for c in cards {
            c.title.hash(&mut titles);
        }
        let list = (cards.as_ptr() as usize, cards.len(), titles.finish());
        let mut memo = self.card_memo.borrow_mut();
        if let Some((_, _, rows)) = memo.as_ref().filter(|(s, l, _)| *s == sort && *l == list) {
            return rows.clone();
        }
        match sort {
            Sort::Title => rows.sort_by_cached_key(|&i| fold(&cards[i].title)),
            _ => rows.sort_by_cached_key(|&i| std::cmp::Reverse(fold(&cards[i].title))),
        }
        *memo = Some((sort, list, rows.clone()));
        rows
    }

    pub fn show(&mut self, ui: &mut Ui, page: &Page, tracks: &[Track]) -> bool {
        let total = tracks
            .iter()
            .filter(|t| !(self.hide_explicit && t.explicit))
            .count();
        if self.page.as_ref() != Some(page) {
            self.page = Some(page.clone());
            self.query.clear();
        }
        if total < MIN_SONGS && self.query.is_empty() {
            return false;
        }
        let w = ui.available_width().min(BOX_W);
        let (rect, field) = ui.allocate_exact_size(vec2(w, BOX_H), Sense::click());
        let field = field.on_hover_cursor(egui::CursorIcon::Text);
        ui.painter()
            .rect_filled(rect, BOX_H / 2.0, theme::glass(0.09));
        icon_at(
            ui,
            pos2(rect.left() + 18.0, rect.center().y),
            icon::SEARCH,
            15.0,
            theme::text_dim(),
        );
        let clearable = !self.query.is_empty();
        let end = rect.right() - if clearable { 36.0 } else { 12.0 };
        let count = self
            .searching(page)
            .then(|| self.rows(page, tracks))
            .flatten()
            .map(|s| {
                ui.painter().layout_no_wrap(
                    crate::tr!("ui-find-count", found = s.len(), total = total),
                    theme::regular(12.5),
                    theme::text_faint(),
                )
            });
        let count_w = count.as_ref().map_or(0.0, |g| g.size().x + 8.0);
        let inner = Rect::from_min_max(
            pos2(rect.left() + 34.0, rect.top() + 3.0),
            pos2((end - count_w).max(rect.left() + 60.0), rect.bottom() - 3.0),
        );
        if let Some(g) = count {
            let at = pos2(end - g.size().x, rect.center().y - g.size().y / 2.0);
            ui.painter().galley(at, g, theme::text_faint());
        }

        let edit = ui
            .new_child(
                egui::UiBuilder::new()
                    .id_salt("find-field")
                    .max_rect(inner)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            )
            .add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text(
                        egui::RichText::new(crate::tr!("ui-find-list")).color(theme::text_faint()),
                    )
                    .font(theme::regular(14.0))
                    .frame(egui::Frame::NONE)
                    .align(egui::Align2::LEFT_CENTER)
                    .desired_width(inner.width()),
            );
        let mut changed = edit.changed();
        if clearable {
            let x = Rect::from_center_size(
                pos2(rect.right() - 19.0, rect.center().y),
                Vec2::splat(26.0),
            );
            let resp = named(
                ui.interact(x, ui.scope_id().with("find-clear"), Sense::click()),
                crate::tr!("settings-clear"),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
            let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.15);
            if h > 0.0 {
                ui.painter()
                    .circle_filled(x.center(), 13.0, theme::glass(0.10 * h));
            }
            icon_at(
                ui,
                x.center(),
                icon::X,
                14.0,
                theme::lerp_color(theme::text_dim(), theme::text(), h),
            );
            if resp.clicked() {
                self.query.clear();
                changed = true;
                edit.request_focus();
            }
        }
        if field.clicked()
            || ui.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::F))
        {
            edit.request_focus();
        }
        changed
    }
}

fn list_id(page: &Page) -> Option<String> {
    let tab = match page {
        Page::Playlist(id) => return Some(id.clone()),
        Page::Library(LibTab::Playlists) => "playlists",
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
            return None;
        }
    };
    Some(tab.to_owned())
}

fn sort_rows(rows: &mut [usize], tracks: &[Track], sort: Sort) {
    match sort {
        Sort::Default => {}
        Sort::Reversed => rows.reverse(),
        Sort::Duration => rows.sort_by_key(|&i| tracks[i].duration.unwrap_or(u32::MAX)),
        Sort::TitleDesc => rows.sort_by_cached_key(|&i| std::cmp::Reverse(fold(&tracks[i].title))),
        Sort::Title | Sort::Artist | Sort::Album => rows.sort_by_cached_key(|&i| {
            let t = &tracks[i];
            let by = match sort {
                Sort::Artist => t.artists.first().map(|a| fold(&a.name)),
                Sort::Album => t.album.as_ref().map(|a| fold(&a.name)),
                _ => None,
            };
            (sort != Sort::Title && by.is_none(), by, fold(&t.title))
        }),
    }
}

fn fold(s: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    use unicode_normalization::char::is_combining_mark;
    s.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

pub fn run(shown: Option<&[usize]>, from: usize, to: usize) -> Vec<usize> {
    let Some(s) = shown else {
        return (from.min(to)..=from.max(to)).collect();
    };
    match (
        s.iter().position(|&r| r == from),
        s.iter().position(|&r| r == to),
    ) {
        (Some(a), Some(b)) => s[a.min(b)..=a.max(b)].to_vec(),
        _ => vec![to],
    }
}

pub(super) fn has_words(text: &str, query: &str) -> bool {
    let text = fold(text);
    fold(query).split_whitespace().all(|w| text.contains(w))
}

fn matches(t: &Track, words: &[&str]) -> bool {
    let title = fold(&t.title);
    let artists: Vec<String> = t.artists.iter().map(|a| fold(&a.name)).collect();
    let album = t.album.as_ref().map(|a| fold(&a.name));
    words.iter().all(|w| {
        title.contains(w)
            || artists.iter().any(|a| a.contains(w))
            || album.as_ref().is_some_and(|a| a.contains(w))
    })
}

#[cfg(test)]
mod tests;
