use std::time::Duration;

use crate::backend::{LinkUse, Req};
use crate::link::Link;
use crate::model::{Target, Track};

use super::queue::QueueFill;
use super::undo::Undo;
use super::{Action, App, Dialog, LibTab, NpTab, Page, palette};

impl App {
    pub(super) fn apply(&mut self, a: Action) {
        match a {
            Action::Play(tracks, i) | Action::PlayFound(tracks, i)
                if tracks.get(i).is_some_and(|t| self.playing_song().is(&t.id))
                    && self.resume_at.is_none() =>
            {
                self.toggle()
            }
            Action::PlayFound(tracks, i) => {
                self.queue_source = self.page_source();
                self.play_list(tracks, i);
            }
            Action::Play(tracks, i) => {
                self.queue_source = self.page_source();
                let fill = self.page_fill(&tracks);
                self.play_list_filling(tracks, i, fill);
            }
            Action::Shuffle(tracks) => {
                self.queue_source = self.page_source();
                let fill = self.page_fill(&tracks);
                self.play_shuffled(tracks, fill);
            }
            Action::TogglePlay => self.toggle(),

            Action::PlayCollection(Target::Album(id) | Target::Playlist(id), shuffle)
                if self.opened(&id).is_some() =>
            {
                self.play_opened(id, shuffle)
            }
            Action::PlayCollection(target, shuffle) => {
                self.toast(crate::tr!("status-starting-playback"));
                self.drop_pending_play();
                self.play_pending = Some((target.clone(), shuffle));
                match target {
                    Target::Playlist(id) => self.load_list(&id, false, false),
                    target => self.backend.request(Req::PlayCollection { target }),
                }
            }
            Action::Open(Target::Song(t)) if self.explicit_hidden(&t) => {}
            Action::Open(Target::Song(t)) if self.playing_song().is(&t.id) => self.toggle(),
            Action::Open(Target::Song(t)) => {
                self.queue_source = None;
                self.play_single(t);
            }
            Action::Open(Target::Album(id)) => self.go(Page::Album(id)),

            Action::Open(Target::Playlist(id)) => self.go(Page::Playlist(id)),
            Action::Open(Target::Artist(id)) => self.go(Page::Artist(id)),
            Action::OpenLink(link, queue) => self.open_link(link, queue),
            Action::PlayNext(t) | Action::Enqueue(t) | Action::QueueInsert { track: t, .. }
                if self.explicit_hidden(&t) => {}
            Action::PlayNext(t) => {
                let start = self.queue.play_next(t);
                self.toast(crate::tr!("status-playing-next"));
                if start {
                    self.play_current();
                } else {
                    self.prefetch_next();
                }
            }
            Action::Enqueue(t) => {
                let start = self.queue.enqueue(t);
                self.toast(crate::tr!("status-added-queue"));
                if start {
                    self.play_current();
                }
            }
            Action::Go(p) => self.go(p),
            Action::QueueJump(i) => {
                if i >= self.queue.tracks.len() {
                    return;
                }
                self.drop_pending_play();
                self.queue.index = Some(i);
                self.queue.drop_explicit();
                self.picked = true;
                self.play_current();
            }
            Action::QueueRemove(i) => {
                if let Some(saved) = self.queue.remove(i) {
                    self.toast_undo(crate::tr!("status-removed-queue"), Undo::Queue(saved));
                    self.prefetch_next();
                }
            }
            Action::QueueClear => {
                if let Some(saved) = self.queue.clear() {
                    self.toast_undo(crate::tr!("status-cleared-queue"), Undo::Queue(saved));
                }
            }
            Action::Undo => self.undo(),
            Action::QueueInsert { gap, track } => {
                self.queue.insert_at(gap, track);
                self.toast(crate::tr!("status-added-queue"));
                self.prefetch_next();
            }
            Action::QueueMove { from, gap, id } => {
                if self.queue.tracks.get(from).is_some_and(|t| t.id == id)
                    && self.queue.move_track(from, gap)
                {
                    self.prefetch_next();
                }
            }
            Action::Seek(secs) => {
                self.seek_to(Duration::from_secs_f32(secs.max(0.0)));
                self.lyric_view.resume();
            }
            Action::LoopStart(_) | Action::LoopEnd(_) | Action::LoopClear => {
                match a {
                    Action::LoopStart(secs) => self.loop_start_at(secs),
                    Action::LoopEnd(secs) => self.loop_end_at(secs),
                    _ => self.ab_loop = None,
                }

                self.clear_staged();
                self.audio.send(crate::audio::AudioCmd::ClearNext);
            }
            Action::Share(target) => {
                self.share_pending = Some(share_url(&target));
                self.toast(crate::tr!("status-link-copied"));
            }
            Action::Pin(id, on) => {
                self.pinned.retain(|p| *p != id);
                if on {
                    self.pinned.insert(0, id);
                }
            }
            Action::AddToPlaylist(tracks) => {
                self.dialog = Some(Dialog::PickPlaylist {
                    tracks,
                    query: String::new(),
                });
            }
            Action::RemoveFromPlaylist(rows) => {
                if let Some(list_id) = self.page_list().map(str::to_owned)
                    && let Some(local_id) = list_id
                        .strip_prefix(crate::library::PLAYLIST_PREFIX)
                        .map(str::to_owned)
                {
                    let track_ids = self.opened(&list_id).map_or_default(|opened| {
                        rows.iter()
                            .filter_map(|&index| {
                                opened.c.tracks.get(index).map(|track| track.id.clone())
                            })
                            .collect::<Vec<_>>()
                    });
                    if let Ok(emptied) = self
                        .local_library
                        .remove_from_playlist(&local_id, &track_ids)
                    {
                        self.persist_local_library();
                        self.sync_local_library();
                        self.selection.clear();
                        if emptied {
                            self.go(Page::Library(LibTab::Playlists));
                        } else {
                            self.visit_list(&list_id, false);
                        }
                    }
                }
            }
            Action::PlaylistMove { from, gap } => {
                if let Some(local_id) = self
                    .page_list()
                    .and_then(|list| list.strip_prefix(crate::library::PLAYLIST_PREFIX))
                    .map(str::to_owned)
                    && self
                        .local_library
                        .move_in_playlist(&local_id, from, gap)
                        .is_ok()
                {
                    self.persist_local_library();
                    self.sync_local_library();
                }
            }
            Action::NewPlaylist(tracks) => {
                self.dialog = Some(Dialog::NewPlaylist {
                    title: String::new(),
                    tracks,
                });
            }
            Action::EditPlaylist => {
                if let Some(c) = self
                    .current_collection()
                    .filter(|c| !c.is_album && c.id.starts_with(crate::library::PLAYLIST_PREFIX))
                {
                    self.dialog = Some(Dialog::EditPlaylist {
                        id: c.id.clone(),
                        title: c.title.clone(),
                    });
                }
            }
            Action::HideSong(id) => {
                self.queue.hidden.insert(id);
                self.queue.drop_explicit();
                self.toast(crate::tr!("transfer-song-hidden"));
            }
            Action::ExportPlaylist(id, name) => super::transfer::export_playlist(self, &id, &name),
            Action::DeletePlaylist => {
                if let Some(c) = self
                    .current_collection()
                    .filter(|c| !c.is_album && c.id.starts_with(crate::library::PLAYLIST_PREFIX))
                {
                    self.dialog = Some(Dialog::ConfirmDelete {
                        id: c.id.clone(),
                        title: c.title.clone(),
                    });
                }
            }
            Action::HomeChip(params) => {
                self.home_loading = true;
                if let Some(h) = &mut self.home {
                    h.shelves.clear();
                    for c in &mut h.chips {
                        c.selected = false;
                    }
                }
                self.home_mood = params.is_some();
                self.backend.request(Req::Home(params));
            }
            Action::OpenNowPlaying(open) => {
                if self.current().is_some() {
                    self.np_open = open;
                }
            }
        }
    }

    fn page_source(&self) -> Option<Target> {
        match &self.page {
            Page::Album(id) => Some(Target::Album(id.clone())),
            Page::Playlist(id) => Some(Target::Playlist(id.clone())),
            Page::Artist(id) => Some(Target::Artist(id.clone())),
            Page::Home
            | Page::Explore
            | Page::Mood(_)
            | Page::Search(_)
            | Page::Library(_)
            | Page::Settings
            | Page::JokerHub
            | Page::TftComps => None,
        }
    }

    fn page_fill(&self, tracks: &[Track]) -> Option<QueueFill> {
        let id = self.page_list().filter(|id| self.receiving(id))?;
        let o = self
            .opened(id)
            .filter(|o| o.c.tracks.len() == tracks.len())?;
        Some(QueueFill {
            id: id.to_owned(),
            load: o.load,
            ran_out: false,
        })
    }

    fn open_link(&mut self, link: Link, queue: bool) {
        let known = self
            .link_preview
            .take()
            .filter(|(l, _)| *l == link)
            .and_then(|(_, song)| song.ok());
        if crate::link::parse(&self.search_text).is_some() {
            self.reset_search();
        }

        let queue = queue && matches!(link, Link::Song { .. });
        if !queue {
            self.link_pending = None;
        }
        match (&link, known) {
            (Link::Page(target), _) => return self.apply(Action::Open(target.clone())),
            (Link::Song { .. }, Some(t)) if queue => return self.apply(Action::Enqueue(t)),
            (Link::Song { list: None, .. }, Some(t)) => return self.play_linked(t),
            (Link::Song { .. }, _) if queue => {
                return self.backend.request(Req::Link {
                    link,
                    to: LinkUse::Queue,
                });
            }
            (Link::Song { list, .. }, _) => {
                if list.is_some() {
                    self.toast(crate::tr!("status-starting-playback"));
                }
                self.drop_pending_play();
            }
            (Link::Resolve(_), _) => {}
            (Link::Elsewhere(url), _) => {
                self.toast(crate::tr!("transfer-searching"));
                self.backend.request(Req::Import(url.clone()));
                return;
            }
        }
        self.link_pending = Some(link.clone());
        self.backend.request(Req::Link {
            link,
            to: LinkUse::Open,
        });
    }

    pub(super) fn play_linked(&mut self, t: Track) {
        let hidden = self.hide_explicit && t.explicit || self.queue.hidden.contains(&t.id);
        let paused = !hidden && !self.playing() && self.playing_song().is(&t.id);
        self.drop_pending_play();
        self.apply(Action::Open(Target::Song(t)));
        if paused {
            self.toggle();
        }
    }

    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.hotkeys.capturing() {
            return;
        }
        palette::shortcut(self, ctx);
        let typing = ctx.egui_wants_keyboard_input();

        let editing = ctx.text_edit_focused();
        let i = ctx.input(|i| {
            let k = |key: egui::Key| {
                !typing
                    && i.events.iter().any(|e| matches!(e, egui::Event::Key { key: which, pressed: true, repeat: false, modifiers, .. } if *which == key &&!modifiers.ctrl && !modifiers.alt && !modifiers.command))
            };
            let ctrl = |key| !editing && i.modifiers.ctrl && i.key_pressed(key);
            (
                k(egui::Key::Space),
                i.pointer.button_pressed(egui::PointerButton::Extra1)
                    || (i.modifiers.alt && i.key_pressed(egui::Key::ArrowLeft)),
                i.pointer.button_pressed(egui::PointerButton::Extra2)
                    || (i.modifiers.alt && i.key_pressed(egui::Key::ArrowRight)),
                ctrl(egui::Key::ArrowRight),
                ctrl(egui::Key::ArrowLeft),
                k(egui::Key::L),
                k(egui::Key::F) || k(egui::Key::F11),
                                i.key_pressed(egui::Key::Escape),
                ctrl(egui::Key::ArrowUp),
                ctrl(egui::Key::ArrowDown),

                i.events.iter().any(|e| {
                    matches!(e, egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. }
                        if !editing && (*key == egui::Key::F5 || (*key == egui::Key::R && modifiers.ctrl)))
                }),

                i.modifiers.command && i.key_pressed(egui::Key::Q),

                !editing && i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::Z),
            )
        });
        let (space, back, fwd, next, prev, lyr, full, esc, vol_up, vol_down, refresh, quit, undo) =
            i;

        let covered = self.palette.is_open()
            || self.dialog.is_some()
            || egui::Popup::is_any_open(ctx)
            || ctx.memory(|m| m.top_modal_layer()).is_some();
        if !typing && !covered {
            let seeks: Vec<(bool, bool)> = ctx.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Key {
                            key: key @ (egui::Key::ArrowLeft | egui::Key::ArrowRight),
                            pressed: true,
                            repeat,
                            modifiers,
                            ..
                        } if modifiers.is_none() => Some((*key == egui::Key::ArrowLeft, *repeat)),
                        _ => None,
                    })
                    .collect()
            });
            for (back, repeat) in seeks {
                self.seek_by_key(ctx, back, repeat);
            }
        }
        if undo && self.undo.is_some() {
            self.actions.push(Action::Undo);
        }
        if quit {
            self.quit(ctx);
        }
        if refresh {
            self.refresh();
        }
        if space {
            self.toggle();
        }
        if back {
            self.nav_back(ctx);
        }
        if fwd {
            self.nav_forward();
        }
        if next {
            self.next();
        }
        if prev {
            self.prev();
        }
        if lyr {
            self.toggle_lyrics();
        }
        if full && self.np_open {
            self.toggle_fullscreen(ctx);
        }

        if esc && !egui::Popup::is_any_open(ctx) && ctx.memory(|m| m.top_modal_layer()).is_none() {
            if self.row_drag.take().is_some() {
            } else if self.fullscreen {
                self.set_fullscreen(ctx, false);
            } else if self.settings_open && !self.np_open {
                if self.settings_query.is_empty() {
                    self.settings_open = false;
                } else {
                    self.settings_query.clear();
                }
            } else {
                self.np_open = false;
            }
        }
        if vol_up || vol_down {
            self.nudge_volume(vol_up);
        }
    }

    pub(super) fn toggle_lyrics(&mut self) {
        if self.current().is_some() {
            self.np_open = !self.np_open;
            self.np_tab = NpTab::Lyrics;
        }
    }

    pub(super) fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        if self.fullscreen {
            self.set_fullscreen(ctx, false);
        } else {
            self.set_fullscreen(ctx, true);
        }
    }

    pub(super) fn queue_shown(&self) -> bool {
        if self.np_open {
            self.np_tab == NpTab::UpNext
        } else {
            self.queue_open
        }
    }

    pub(super) fn toggle_queue(&mut self) {
        if self.np_open {
            self.np_tab = if self.queue_shown() {
                NpTab::Art
            } else {
                NpTab::UpNext
            };
        } else {
            self.queue_open = !self.queue_open;
        }
    }

    pub(super) fn nudge_volume(&self, up: bool) {
        let v = (self.audio.volume() + if up { 0.05 } else { -0.05 }).clamp(0.0, 1.0);
        self.audio.set_volume(v);
    }

    pub(super) fn set_fullscreen(&mut self, ctx: &egui::Context, on: bool) {
        self.fullscreen = on;

        self.seek_drag = None;
        super::nowplaying::wake_cover_player(ctx);

        // Leaving the cover player must not shrink a maximized window.
        let keep = !on && super::titlebar::covering(ctx);
        if !keep && !crate::fullscreen::set(on) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
        }
        ctx.request_repaint();
    }
}

pub(super) fn shareable(target: &Target) -> bool {
    !matches!(target, Target::Playlist(id) if id.starts_with(crate::library::PLAYLIST_PREFIX))
}

fn share_url(target: &Target) -> String {
    match target {
        Target::Song(t) => format!("https://music.youtube.com/watch?v={}", t.id),
        Target::Playlist(id) => format!("https://music.youtube.com/playlist?list={}", id),
        Target::Album(id) => format!("https://music.youtube.com/browse/{id}"),
        Target::Artist(id) => format!("https://music.youtube.com/channel/{id}"),
    }
}

#[cfg(test)]
mod share_tests {
    use super::*;

    #[test]
    fn shares_youtube_music_urls() {
        let song = Track {
            id: "abc123".into(),
            title: String::new(),
            artists: vec![],
            ..Default::default()
        };
        assert_eq!(
            share_url(&Target::Song(song)),
            "https://music.youtube.com/watch?v=abc123"
        );
        assert_eq!(
            share_url(&Target::Playlist("PL123".into())),
            "https://music.youtube.com/playlist?list=PL123"
        );

        assert_eq!(
            share_url(&Target::Album("MPRE123".into())),
            "https://music.youtube.com/browse/MPRE123"
        );
        assert_eq!(
            share_url(&Target::Artist("UC123".into())),
            "https://music.youtube.com/channel/UC123"
        );
    }
}
