use std::collections::HashSet;

use crate::backend::{Collection, Req};
use crate::library::PLAYLIST_PREFIX;
use crate::model::{Card, ShelfKind, Target, Track};
use crate::ytm::Duplicates;

use super::App;
use super::lists::{Arrival, Done, Opened, Start};
use super::pages::thousands;
use super::queue::QueueFill;

impl App {
    pub(super) fn playing_from(&self) -> Option<(&'static str, String, Target)> {
        let source = self
            .queue_source
            .as_ref()
            .filter(|_| !self.queue.plays_elsewhere())?;
        let current = self.current();

        let played = || {
            self.played_title
                .as_ref()
                .filter(|(t, _)| t == source)
                .map(|(_, n)| n.clone())
        };
        let (label, name) = match source {
            Target::Playlist(id) => {
                let sidebar = || {
                    let list = self
                        .library
                        .as_ref()
                        .map(|l| l.playlists.as_slice())
                        .or(self.sidebar_cache.as_deref())
                        .unwrap_or_default();
                    list.iter()
                        .find(|c| matches!(&c.target, Target::Playlist(p) if p == id))
                        .map(|c| c.title.clone())
                };
                let opened = self.opened(id);
                let label = crate::tr!("player-playing-playlist");
                (
                    label,
                    opened
                        .map(|o| o.c.title.clone())
                        .or_else(played)
                        .or_else(sidebar)?,
                )
            }
            Target::Album(id) => {
                let from_song = || {
                    current?
                        .album
                        .as_ref()
                        .filter(|a| a.id.as_deref() == Some(id.as_str()))
                        .map(|a| a.name.clone())
                };
                (
                    crate::tr!("player-playing-album"),
                    self.opened(id)
                        .map(|o| o.c.title.clone())
                        .or_else(played)
                        .or_else(from_song)?,
                )
            }
            Target::Artist(id) => {
                let from_song = || {
                    current?
                        .artists
                        .iter()
                        .find(|a| a.id.as_deref() == Some(id.as_str()))
                        .map(|a| a.name.clone())
                };
                (
                    crate::tr!("player-playing-artist"),
                    self.artist
                        .as_ref()
                        .filter(|a| &a.id == id)
                        .map(|a| a.name.clone())
                        .or_else(played)
                        .or_else(from_song)?,
                )
            }
            Target::Song(_) => return None,
        };
        (!name.trim().is_empty()).then(|| (label, name, source.clone()))
    }

    pub(super) fn load_list(&mut self, id: &str, album: bool, changed: bool) {
        if let Some(local_id) = id.strip_prefix(PLAYLIST_PREFIX) {
            if let Some(playlist) = self.local_library.playlist(local_id).cloned() {
                self.lists
                    .set_local_collection(id, &playlist.name, playlist.tracks);
                if let Some((Target::Playlist(p), shuffled)) = self.play_pending.clone()
                    && p == id
                {
                    self.play_pending = None;
                    self.play_opened(id.to_owned(), shuffled);
                }
            }
            return;
        }
        if let Some(s) = self.lists.load(id, album, changed) {
            self.start_load(s);
        }
    }

    pub(super) fn visit_list(&mut self, id: &str, album: bool) {
        if let Some(local_id) = id.strip_prefix(PLAYLIST_PREFIX) {
            if let Some(playlist) = self.local_library.playlist(local_id).cloned() {
                self.lists
                    .set_local_collection(id, &playlist.name, playlist.tracks);
            }
            return;
        }
        if let Some(s) = self.lists.visit(id, album, std::time::Instant::now()) {
            self.start_load(s);
        }
    }

    pub(super) fn persist_local_library(&mut self) {
        if let Err(error) = self.local_library.save(self.backend.data_dir()) {
            log::error!("couldn't save local library: {error:#}");
            self.toast(format!("Không thể lưu thư viện: {error}"));
        }
    }

    pub(super) fn sync_local_library(&mut self) {
        for playlist in &self.local_library.playlists {
            self.lists.set_local_collection(
                &format!("{PLAYLIST_PREFIX}{}", playlist.id),
                &playlist.name,
                playlist.tracks.clone(),
            );
        }
        if let Some(library) = &mut self.library {
            library.playlists = self.local_library.playlist_cards();
        }
    }

    pub(super) fn add_to_playlist(
        &mut self,
        playlist_id: String,
        tracks: &[Track],
        _duplicates: Duplicates,
    ) {
        if let Some(local_id) = playlist_id.strip_prefix(PLAYLIST_PREFIX).map(str::to_owned) {
            match self.local_library.add_to_playlist(&local_id, tracks) {
                Ok(added) => {
                    self.persist_local_library();
                    self.sync_local_library();
                    self.toast(format!("Đã thêm {added} bài hát vào playlist"));
                }
                Err(error) => self.toast(format!("Không thể thêm bài hát: {error}")),
            }
        }
    }

    pub(super) fn is_empty_playlist(&self, card: &Card) -> bool {
        let Target::Playlist(id) = &card.target else {
            return false;
        };
        if self
            .lists
            .get(id)
            .is_some_and(|o| o.complete && o.c.count == Some(0))
        {
            return true;
        }
        if let Some(local) = id.strip_prefix(PLAYLIST_PREFIX) {
            return self
                .local_library
                .playlists
                .iter()
                .any(|p| p.id == local && p.tracks.is_empty());
        }
        card.subtitle
            .split(" • ")
            .any(|part| count_of(part).is_some_and(|(n, _)| n == 0))
    }

    pub(super) fn sync_card_count(&mut self, id: &str) {
        let Some(n) = self
            .lists
            .get(id)
            .filter(|o| o.complete)
            .and_then(|o| o.c.count)
        else {
            return;
        };
        let cards = self
            .library
            .as_mut()
            .map(|l| &mut l.playlists)
            .into_iter()
            .chain(self.sidebar_cache.as_mut());
        for c in cards
            .flatten()
            .filter(|c| matches!(&c.target, Target::Playlist(p) if p == id))
        {
            if let Some(s) = with_count(&c.subtitle, n) {
                c.subtitle = s;
            }
        }
    }

    pub(super) fn start_load(&self, s: Start) {
        self.backend.request(match s.album {
            true => Req::Album {
                id: s.id,
                load: s.load,
            },
            false => Req::Playlist {
                id: s.id,
                load: s.load,
                stream: s.stream,
            },
        });
    }

    pub(super) fn opened(&self, id: &str) -> Option<&Opened> {
        self.lists.get(id)
    }

    pub(super) fn receiving(&self, id: &str) -> bool {
        self.lists.receiving(id)
    }

    pub(super) fn play_opened(&mut self, id: String, shuffled: bool) {
        let Some(o) = self.opened(&id).filter(|o| !o.c.tracks.is_empty()) else {
            return;
        };
        let tracks = o.c.tracks.clone();
        let fill = self.receiving(&id).then(|| QueueFill {
            id: id.clone(),
            load: o.load,
            ran_out: false,
        });
        self.queue_source = Some(if o.c.is_album {
            Target::Album(id)
        } else {
            Target::Playlist(id)
        });
        if shuffled {
            self.play_shuffled(tracks, fill);
        } else {
            self.play_list_filling(tracks, 0, fill);
        }
    }

    pub(super) fn current_collection(&mut self) -> Option<&mut Collection> {
        let id = self.page_list()?.to_owned();
        self.lists.collection_mut(&id)
    }

    pub(super) fn collection_in(&mut self, load: u64, c: Collection, more: bool) {
        let id = c.id.clone();
        let keep = self.keep_lists();
        let keep: Vec<&str> = keep.iter().map(String::as_str).collect();
        let Some(arrival) = self.lists.arrived(load, c, more, &keep) else {
            return;
        };
        if self.page_list() == Some(id.as_str()) {
            self.loading = false;
        }
        if let Arrival::Done(done) = arrival {
            self.load_done(&id, done);
        }
        self.sync_card_count(&id);

        if let Some((Target::Playlist(p), shuffled)) = &self.play_pending
            && *p == id
        {
            let shuffled = *shuffled;
            self.play_pending = None;
            self.play_opened(id, shuffled);
        }
    }

    pub(super) fn collection_more(
        &mut self,
        id: String,
        load: u64,
        tracks: Vec<Track>,
        set_ids: Vec<Option<String>>,
        more: bool,
    ) {
        let keep = self.keep_lists();
        let keep: Vec<&str> = keep.iter().map(String::as_str).collect();
        let Some(page) = self.lists.page(&id, load, tracks, set_ids, more, &keep) else {
            return;
        };
        self.fill_queue(&id, load, page.tracks, more);
        if let Some(done) = page.done {
            self.load_done(&id, done);
        }
        self.sync_card_count(&id);
    }

    fn load_done(&mut self, id: &str, done: Done) {
        match done {
            Done::Kept => {}
            Done::Reload(s) => self.start_load(s),
            Done::NotKept => {
                if matches!(&self.play_pending, Some((Target::Playlist(p), _)) if p == id) {
                    self.play_pending = None;
                }
                if self.page_list() == Some(id) {
                    self.loading = false;
                    self.load_failed = true;
                }
            }
        }
    }

    fn keep_lists(&self) -> Vec<String> {
        let playing = match &self.queue_source {
            Some(Target::Album(id) | Target::Playlist(id)) => Some(id.clone()),
            _ => None,
        };
        self.page_list()
            .map(str::to_owned)
            .into_iter()
            .chain(playing)
            .collect()
    }

    fn fill_queue(&mut self, id: &str, load: u64, tracks: Vec<Track>, more: bool) {
        let playing_it = self.queue_source == Some(Target::Playlist(id.to_owned()));
        let saved = match &mut self.undo {
            Some(super::undo::Undo::Queue(saved)) => Some(saved),
            _ => None,
        };
        let Some(filled) = self
            .queue
            .fill_saved(saved, id, load, tracks, more, playing_it)
        else {
            return;
        };
        if filled.ran_out {
            self.next();
        } else if filled.was_at_end && !self.buffering {
            self.prefetch_next();
        }
        self.top_up();
    }

    pub(super) fn request_library(&mut self) {
        self.library_requested = std::time::Instant::now();
        self.sync_local_library();
    }

    pub(super) fn preferred_artist_ids(&self) -> Vec<String> {
        let mut ids = HashSet::new();
        if let Some(home) = &self.home {
            let picks = crate::model::quick_picks(&home.shelves, self.locale.hl);
            for (i, shelf) in home.shelves.iter().enumerate() {
                if !shelf.own && picks != Some(i) {
                    continue;
                }
                match &shelf.kind {
                    ShelfKind::Cards(cards) => {
                        for card in cards {
                            ids.extend(card.links.iter().filter_map(|link| link.id.clone()));
                            if let Target::Song(track) = &card.target {
                                ids.extend(
                                    track.artists.iter().filter_map(|artist| artist.id.clone()),
                                );
                            }
                        }
                    }
                    ShelfKind::Songs { tracks, .. } => {
                        for track in tracks {
                            ids.extend(track.artists.iter().filter_map(|artist| artist.id.clone()));
                        }
                    }
                }
            }
        }
        ids.into_iter().collect()
    }
}

fn with_count(subtitle: &str, n: u64) -> Option<String> {
    let mut parts: Vec<&str> = subtitle.split(" • ").collect();

    let (i, (old, noun)) = parts
        .iter()
        .enumerate()
        .rev()
        .find_map(|(i, p)| Some((i, count_of(p)?)))?;
    if old == n {
        return None;
    }
    let count = format!("{} {noun}{}", thousands(n), if n == 1 { "" } else { "s" });
    parts[i] = &count;
    Some(parts.join(" • "))
}

pub(super) fn pinned_first(
    pinned: &[String],
    cards: &[Card],
    order: impl IntoIterator<Item = usize>,
) -> Vec<usize> {
    let rank = |i: usize| match &cards[i].target {
        Target::Playlist(id) => pinned.iter().position(|p| p == id),
        _ => None,
    };
    let mut order: Vec<usize> = order.into_iter().collect();

    order.sort_by_key(|&i| rank(i).unwrap_or(usize::MAX));
    order
}

fn count_of(part: &str) -> Option<(u64, &str)> {
    let (n, noun) = part.split_once(' ')?;
    let noun = noun.strip_suffix('s').unwrap_or(noun);
    matches!(noun, "track" | "song").then_some(())?;
    Some((n.replace(',', "").parse().ok()?, noun))
}

#[cfg(test)]
mod tests {
    use super::{pinned_first, with_count};
    use crate::model::{Card, Target};

    #[test]
    fn pinned_playlists_come_first() {
        let card = |id: &str| Card {
            title: String::new(),
            subtitle: String::new(),
            thumbs: Vec::new(),
            target: Target::Playlist(id.into()),
            round: false,
            links: Vec::new(),
        };
        let cards = [card("a"), card("b"), card("c"), card("d")];
        let pinned = ["d".to_owned(), "b".to_owned(), "gone".to_owned()];
        assert_eq!(pinned_first(&pinned, &cards, 0..4), [3, 1, 0, 2]);

        assert_eq!(pinned_first(&pinned, &cards, [2, 1, 0, 3]), [3, 1, 2, 0]);
        assert_eq!(pinned_first(&[], &cards, 0..4), [0, 1, 2, 3]);
    }

    #[test]
    fn a_card_counts_what_its_playlist_has() {
        assert_eq!(
            with_count("Suko • 4 tracks", 5).as_deref(),
            Some("Suko • 5 tracks")
        );
        assert_eq!(
            with_count("Playlist • Suko • 2 songs", 1).as_deref(),
            Some("Playlist • Suko • 1 song")
        );
        assert_eq!(
            with_count("Suko • 1 track", 2).as_deref(),
            Some("Suko • 2 tracks")
        );
        assert_eq!(
            with_count("Suko • 999 tracks", 1000).as_deref(),
            Some("Suko • 1,000 tracks")
        );
        assert_eq!(
            with_count("2 songs • 4 tracks", 5).as_deref(),
            Some("2 songs • 5 tracks")
        );

        assert_eq!(with_count("Suko • 4 tracks", 4), None);
        assert_eq!(with_count("Auto playlist", 4), None);
        assert_eq!(with_count("Suko • 4 views", 5), None);
    }
}
