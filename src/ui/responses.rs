use std::collections::HashSet;
use std::time::Duration;

use souvlaki::MediaControlEvent;

use crate::audio::{AudioCmd, AudioEvent};
use crate::backend::{LinkTo, LinkUse, Req, Resp, SearchSection};
use crate::link::Link;
use crate::model::{Target, Track};
use crate::ytm::{HomePage, Scope};

use super::{Action, App, HomeState, Page, Sleep, dev_var};

impl App {
    pub(super) fn pump(&mut self, ctx: &egui::Context, now: f64) {
        let cover = self.media_cover.lock().unwrap().take();

        if let Some((id, file)) = cover
            && self.current().is_some_and(|t| t.id == id)
            && let Some(m) = &mut self.media
        {
            m.set_cover(&file);
        }
        while let Ok(r) = self.ch.resp_rx.try_recv() {
            self.on_resp(ctx, r, now);
        }
        while let Ok(ev) = self.ch.audio_rx.try_recv() {
            match ev {
                AudioEvent::Finished { generation }
                    if generation == self.generation && self.sleep == Some(Sleep::SongEnd) =>
                {
                    self.left_at_end();
                    self.sleep_at_song_end();
                }

                AudioEvent::Finished { generation }
                    if generation == self.generation && self.ab_stretch().is_some() =>
                {
                    if let Some((start, _)) = self.ab_stretch() {
                        self.loop_sought = Some(std::time::Instant::now());
                        self.play_current_at(Duration::from_secs_f64(start), false);
                    }
                }
                AudioEvent::Finished { generation } if generation == self.generation => {
                    self.left_at_end();
                    if self.repeats_one() {
                        self.play_current();
                    } else {
                        self.next();

                        self.ended = self.queue.at_end() && !self.buffering;
                        if self.ended {
                            self.top_up();
                        }
                    }
                }
                AudioEvent::Finished { .. } => {}

                AudioEvent::Ending { generation }
                    if generation == self.generation
                        && self.sleep != Some(Sleep::SongEnd)
                        && self.ab_stretch().is_some() => {}
                AudioEvent::Ending { generation }
                    if generation == self.generation && self.sleep != Some(Sleep::SongEnd) =>
                {
                    self.handoff = true;
                    if self.repeats_one() {
                        self.play_current();
                    } else {
                        self.next();
                    }
                    self.handoff = false;
                }
                AudioEvent::Ending { .. } => {}
                AudioEvent::PrepareNext { generation } => self.stage_next(generation),
                AudioEvent::GaplessAdvanced { generation } => self.on_gapless_advanced(generation),
                AudioEvent::Interrupted {
                    generation,
                    at,
                    failure,
                } if generation == self.generation => self.recover(at, failure),
                AudioEvent::Interrupted { .. } => {}
                AudioEvent::Error(e) => self.toast(e),
            }
        }
        while let Ok(ev) = self.ch.media_rx.try_recv() {
            match ev {
                MediaControlEvent::Play if self.resume_at.is_some() => self.toggle(),
                MediaControlEvent::Play => self.audio.send(AudioCmd::Resume),
                MediaControlEvent::Pause | MediaControlEvent::Stop => {
                    self.audio.send(AudioCmd::Pause)
                }
                MediaControlEvent::Toggle => self.toggle(),
                MediaControlEvent::Next => self.next(),
                MediaControlEvent::Previous => self.prev(),

                MediaControlEvent::Raise => self.show_window(ctx),
                MediaControlEvent::Quit => self.quit(ctx),

                MediaControlEvent::SetShuffle(on) => {
                    if on != self.queue.shuffled() {
                        self.toggle_shuffle();
                    }
                    if let Some(m) = &mut self.media {
                        m.resend_shuffle();
                    }
                }
                MediaControlEvent::SetLoopStatus(status) => {
                    self.queue.repeat = crate::media::repeat_from_os(status);
                    if let Some(m) = &mut self.media {
                        m.resend_repeat();
                    }
                }
                MediaControlEvent::SetVolume(v) => {
                    if let Some(v) = crate::media::volume_from_os(v) {
                        self.audio.set_volume(v);
                    }
                }

                ev => {
                    let len = self.audio.status.duration().or(self
                        .current()
                        .and_then(|t| t.duration)
                        .map(|d| Duration::from_secs(d as u64)));
                    if let Some(len) = len
                        && let Some(at) =
                            crate::media::seek_target(&ev, self.audio.status.position(), len)
                    {
                        self.apply(Action::Seek(at.as_secs_f32()));
                    }
                }
            }
        }

        if self.left_from.is_none() && self.audio.status.started(self.generation) {
            self.left_from = self.current().map(|t| t.id.clone());
        }
        if self.buffering && self.audio.status.started(self.generation) {
            self.buffering = false;
            self.skip_streak = 0;
            self.prefetch_next();

            if self.generation == 1 {
                if let Some(s) = std::env::var("YTM_SEEK")
                    .ok()
                    .and_then(|v| v.parse::<f32>().ok())
                {
                    self.audio.send(AudioCmd::Seek(Duration::from_secs_f32(s)));
                }

                if let Some((s, d)) = dev_var("YTM_SEEK_LATER")
                    .and_then(|v| v.split_once('@'))
                    .and_then(|(s, d)| Some((s.parse::<f32>().ok()?, d.parse::<f32>().ok()?)))
                {
                    let audio = self.audio.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_secs_f32(d));
                        audio.send(AudioCmd::Seek(Duration::from_secs_f32(s)));
                    });
                }
            }
        }

        let mut due = Vec::new();
        let lists = &self.lists;
        self.sorting.retain(|id, w| {
            if w.take_due(now) {
                due.push(id.clone());
                return true;
            }
            !w.awaiting() || lists.loading(id) || lists.moving(id)
        });
        for id in due {
            self.load_list(&id, false, true);
        }
        if self.suggest_due.is_some_and(|d| now >= d) {
            self.suggest_due = None;
            let q = self.search_text.trim().to_owned();
            match crate::link::parse(&q) {
                Some(link) => {
                    if matches!(link, Link::Song { .. })
                        && self
                            .link_preview
                            .as_ref()
                            .is_none_or(|(l, song)| *l != link || song.is_err())
                    {
                        self.backend.request(Req::Link {
                            link,
                            to: LinkUse::Preview,
                        });
                    }
                }

                None if !q.is_empty() || false => self.backend.request(Req::Suggest {
                    query: q,
                    round: self.suggest_round,
                }),
                None => {}
            }
        }
    }

    fn on_resp(&mut self, _ctx: &egui::Context, r: Resp, now: f64) {
        match r {
            Resp::Home(page) => self.on_home(page),
            Resp::HomeMore(page) => {
                if let Some(h) = &mut self.home {
                    h.shelves.extend(page.shelves);
                    h.continuation = page.continuation;
                    h.loading_more = None;
                }
            }
            Resp::Explore(e) => {
                self.explore = Some(e);
                self.loading = false;
            }
            Resp::Mood(m) => {
                if self.page == Page::Mood(m.params.clone()) {
                    self.loading = false;
                }
                self.mood = Some(m);
            }
            Resp::Canvas { video_id, clip } => {
                if let Some(c) = self.cover_clip.as_mut().filter(|c| c.id == video_id) {
                    c.player = clip.clone().map(|url| {
                        crate::canvas_player::Loop::start(url, self.backend.http(), c.px)
                    });
                    c.url = clip;
                }
            }
            Resp::Search(r) => {
                if self.smoke.as_ref() == Some(&r.query) {
                    self.smoke = None;
                    if !r.tracks.is_empty() {
                        log::info!("smoke: playing {}", r.tracks[0].title);
                        self.play_list(r.tracks.clone(), 0);
                    }
                }
                self.search = Some(r);
                self.loading = false;
            }

            Resp::SearchMore {
                query,
                scope,
                section,
                token,
                tracks,
                continuation,
            } => {
                self.more_search(query, scope, section, token, tracks, continuation);
            }
            Resp::Suggest {
                query,
                round,
                terms,
                mut hits,
            } => {
                if round == self.suggest_round && self.search_text.trim() == query {
                    hits.retain(|c| !matches!(&c.target, Target::Song(t) if self.hide_explicit && t.explicit));
                    self.suggestions = (query, terms, hits);
                    self.suggest_sel = None;
                }
            }
            Resp::Collection { load, c, more } => {
                let id = c.id.clone();
                let rows = |app: &Self| {
                    app.opened(&id)
                        .map(|o| o.c.tracks.iter().map(|t| t.id.clone()).collect::<Vec<_>>())
                };
                let before = rows(&*self);
                self.collection_in(load, c, more);

                let sorted = self
                    .lists
                    .get(&id)
                    .filter(|o| o.load == load)
                    .zip(self.sorting.get_mut(&id))
                    .is_some_and(|(o, w)| w.arrived(&o.c.sorts, now));
                if sorted {
                    self.sorting.remove(&id);
                }
                if self.page_list() == Some(id.as_str()) && rows(&*self) != before {
                    self.selection.clear();
                }
            }
            Resp::CollectionMore {
                id,
                load,
                tracks,
                set_ids,
                more,
                failed,
            } => {
                let failed = failed.then(|| id.clone());
                self.collection_more(id, load, tracks, set_ids, more);

                if let Some(id) = failed {
                    self.lists.load_failed(&id, load);
                }
            }
            Resp::Artist(a) => {
                if matches!(&self.page, Page::Artist(id) if *id != a.id) {
                    return;
                }
                if self.page == Page::Artist(a.id.clone()) {
                    self.loading = false;
                }
                self.artist = Some(a);
            }
            Resp::Lyrics { video_id, lyrics } => {
                if self.playing_id() == Some(video_id.as_str()) {
                    let available = self.lyric_prefs.available(&lyrics);
                    let shown = self.lyric_prefs.choose(&video_id, &lyrics);
                    let missing: Vec<&str> = self
                        .lyric_prefs
                        .order
                        .iter()
                        .filter(|(p, on)| *on && !available.contains(p))
                        .map(|(p, _)| p.key())
                        .collect();
                    log::info!(
                        "lyrics: showing {} ({}/{}); available: {}; no lyrics from: {}",
                        shown.map_or("nothing", |p| p.key()),
                        shown
                            .and_then(|p| available.iter().position(|x| *x == p))
                            .map_or(0, |i| i + 1),
                        available.len(),
                        available
                            .iter()
                            .map(|p| p.key())
                            .collect::<Vec<_>>()
                            .join(", "),
                        missing.join(", ")
                    );
                    self.lyrics = Some((video_id, lyrics));
                }
            }
            Resp::ArtistPicture { id, pic } => {
                self.artist_pics.insert(id, pic);
            }
            Resp::Segments { video_id, segments } => {
                if self.playing_id() == Some(video_id.as_str()) {
                    log::info!("sponsorblock: {} segment(s) for {video_id}", segments.len());
                    self.segments = Some((video_id, segments));
                }
            }
            Resp::LyricsExtras {
                video_id,
                source,
                target,
                extras,
            } => {
                if self.playing_id() == Some(video_id.as_str()) {
                    self.lyrics_extras = Some((video_id, source, target, extras));
                }
            }
            Resp::Art { key, art } => {
                let covered = self.art_key.as_deref() == Some(key.as_str()) && !self.art_uncovered;
                if self.current_id() == Some(key.as_str()) && (art.is_some() || !covered) {
                    self.art_uncovered = art.is_none();

                    let mut art = art.unwrap_or_else(crate::art::idle);
                    crate::art::soften(
                        &mut art,
                        self.look().background.blur_passes.saturating_sub(6),
                    );
                    self.track_art = Some(art);
                    self.art_key = Some(key);

                    self.show_cover_colours(now);
                }
            }

            Resp::Radio { seed, tracks, ask } => {
                if self.radio_pending != Some(ask) {
                    return;
                }
                self.radio_pending = None;
                if !self.queue.tracks.iter().any(|t| t.id == seed) {
                    self.top_up();
                    return;
                }
                let had = self.queue.tracks.len();
                self.queue.add_radio(&seed, tracks);
                let grew = self.queue.tracks.len() > had;
                if std::mem::take(&mut self.ended) && grew {
                    self.next();
                } else if !self.buffering {
                    self.prefetch_next();
                }
            }
            Resp::RadioFailed { ask } => {
                self.radio_pending.take_if(|p| *p == ask);
            }
            Resp::Link {
                link,
                to: LinkUse::Preview,
                found,
            } => {
                if crate::link::parse(&self.search_text).as_ref() == Some(&link) {
                    self.link_preview = match found {
                        Ok(LinkTo::Song(t)) => Some((link, Ok(t))),
                        Ok(_) => None,

                        Err(e) => Some((link, Err(super::without_urls(e)))),
                    };
                }
            }
            Resp::Link {
                found: Ok(LinkTo::Song(t)),
                to: LinkUse::Queue,
                ..
            } => self.apply(Action::Enqueue(t)),
            Resp::Link {
                found: Err(e),
                to: LinkUse::Queue,
                ..
            } => self.toast(e),
            Resp::Link { link, found, .. } => {
                if self.link_pending.take_if(|l| *l == link).is_none() {
                    return;
                }
                match found {
                    Err(e) => self.toast(e),
                    Ok(LinkTo::Page(target)) => self.apply(Action::Open(target)),
                    Ok(LinkTo::Song(t)) => self.play_linked(t),

                    Ok(LinkTo::InList(source, tracks, i)) => {
                        self.queue_source = Some(source);
                        self.play_list(tracks, i);
                    }
                }
            }

            Resp::PlayQueue {
                target,
                title,
                tracks,
            } => {
                if let Some((p, shuffled)) = &self.play_pending
                    && *p == target
                {
                    let shuffled = *shuffled;
                    self.played_title = Some((target.clone(), title));
                    self.queue_source = Some(target);
                    if shuffled {
                        self.play_shuffled(tracks, None);
                    } else {
                        self.play_list(tracks, 0);
                    }
                }
            }
            Resp::PlayingAs {
                generation,
                listed,
                song,
            } => {
                if generation == self.generation
                    && self.current_id() == Some(listed.as_str())
                    && let Some(track) = self.current().cloned()
                {
                    let shown = match song {
                        Some(song) => {
                            let song = super::video_playback::merge_song(song, &track);
                            self.set_playing_as(generation, track.id.clone(), Some(song.clone()));
                            song
                        }
                        None => {
                            self.clear_playing_as();
                            track
                        }
                    };
                    self.show_in_media(&shown);
                    self.refresh_lyrics(shown);
                }
            }
            Resp::StagedSong {
                generation,
                listed,
                song,
            } => {
                if let Some(staged) = &mut self.staged
                    && staged.generation == generation
                    && staged.track.id == listed
                {
                    staged.video.song_arrived(song);
                }
            }
            Resp::PlayError {
                generation,
                msg,
                offer_backup_at,
            } => self.on_play_error(generation, msg, offer_backup_at),

            Resp::Error(e) => {
                if self.page_waiting() {
                    self.offline = false;
                }
                self.on_error(e);
            }

            Resp::Reachable(true) if self.offline && self.load_failed => {
                let wait = self.online_wait;
                self.refresh();
                self.online_wait = wait;
            }
            Resp::Reachable(_) => {}
            Resp::Offline => {
                if self.page_waiting() {
                    self.offline = true;
                }

                self.on_error(super::offline_text().to_owned());
            }
        }
    }

    fn more_search(
        &mut self,
        query: String,
        scope: Scope,
        section: SearchSection,
        token: String,
        tracks: Vec<Track>,
        continuation: Option<String>,
    ) {
        let found = match scope {
            Scope::Everywhere => self.search.as_mut().filter(|r| r.query == query),
        };
        let Some(r) = found else { return };
        let (listed, loading, more) = match section {
            SearchSection::Songs => (
                &mut r.tracks,
                &mut r.tracks_more_loading,
                &mut r.tracks_more,
            ),
        };
        if more.as_deref() != Some(token.as_str()) {
            return;
        }
        *loading = false;

        *more = continuation.filter(|next| *next != token);

        let mut seen: HashSet<String> = listed.iter().map(|t| t.id.clone()).collect();
        listed.extend(tracks.into_iter().filter(|t| seen.insert(t.id.clone())));
    }

    fn on_home(&mut self, page: HomePage) {
        let mut chips = page.chips;

        if chips.is_empty() {
            chips = self
                .home
                .as_ref()
                .map(|h| h.chips.clone())
                .unwrap_or_default();
        }
        self.home = Some(HomeState {
            chips,
            shelves: page.shelves,
            continuation: page.continuation,
            loading_more: None,
        });
        self.home_loading = false;
        if self.page == Page::Home {
            self.loading = false;
        }

        if let Some(h) = self.home.as_ref().filter(|h| {
            !self.home_mood && !h.shelves.is_empty() && !h.chips.iter().any(|c| c.selected)
        }) {
            let cache = super::HomeCache {
                hl: self.locale.hl.to_owned(),
                gl: self.locale.gl.to_owned(),
                chips: h.chips.clone(),
                shelves: h.shelves.clone(),
            };
            super::HomeCache::store(self.backend.data_dir(), Some(cache));
        }
    }

    fn on_play_error(&mut self, generation: u64, msg: String, offer_backup_at: Option<Duration>) {
        if generation == self.generation {
            if offer_backup_at.is_some_and(|at| self.offer_backup_stream(at)) {
                return;
            }
            self.buffering = false;
            let title = self.current().map(|t| t.title.clone()).unwrap_or_default();
            let has_next = !self.queue.at_end() && self.queue.index.is_some();
            let age_restricted = msg.contains("age-restricted") || msg.contains("confirm your age");

            if restricted_content_block(&msg) {
                self.skip_streak = 0;
                self.toast(crate::tr!(
                    "status-play-unavailable",
                    title = title.as_str()
                ));
                return;
            }
            let reason = if age_restricted {
                crate::tr!("status-age-restricted")
            } else {
                msg.as_str()
            };
            if has_next && self.skip_streak < MAX_SKIPS {
                self.skip_streak += 1;
                self.toast(crate::tr!(
                    "status-skipped-track",
                    title = title.as_str(),
                    reason = reason
                ));
                self.next();
            } else {
                self.skip_streak = 0;

                self.ended = !has_next;
                self.toast(crate::tr!(
                    "status-track-failed",
                    title = title.as_str(),
                    reason = reason
                ));
            }
        }
    }

    fn page_waiting(&self) -> bool {
        self.loading || (self.page == Page::Home && self.home_loading)
    }

    fn on_error(&mut self, e: String) {
        self.load_failed |= self.page_waiting();
        self.loading = false;
        self.home_loading = false;
        if let Some(h) = &mut self.home {
            h.loading_more = None;
        }
        self.toast(e);
    }
}

const MAX_SKIPS: u32 = 3;

fn restricted_content_block(msg: &str) -> bool {
    let m = msg.to_ascii_lowercase();
    m.contains("sign in")
        || m.contains("age-restricted")
        || m.contains("confirm your age")
        || m.contains("login_required")
}

#[cfg(test)]
mod restricted_content_tests {
    use super::restricted_content_block;

    #[test]
    fn unavailable_account_restricted_tracks_are_reported_without_login_flow() {
        assert!(restricted_content_block("sign in to play this song"));
        assert!(restricted_content_block("LOGIN_REQUIRED"));
        assert!(restricted_content_block("age-restricted"));
        assert!(!restricted_content_block("decode: end of stream"));
    }
}
