use std::sync::atomic::Ordering;
use std::time::Duration;

use crate::audio::AudioCmd;
use crate::backend::{self, Req};
use crate::link::Link;
use crate::lyrics::Lyrics;
use crate::model::Track;

use super::queue::QueueFill;
use super::{App, PlaybackSession, Repeat, Sleep, StagedNext, lyric_prefs};

impl App {
    pub fn current(&self) -> Option<&Track> {
        self.queue.current()
    }

    fn lyric_choice(&self) -> Option<&Lyrics> {
        let (id, set) = self.lyrics.as_ref()?;
        set.get(self.lyric_prefs.choose(id, set)?)
    }

    pub(super) fn no_lyrics(&self) -> bool {
        self.lyrics.is_some() && self.lyric_choice().is_none()
    }

    pub(super) fn request_lyric_extras(&mut self) {
        if !(self.show_roman || self.show_trans) {
            return;
        }
        let Some(l) = self.lyric_choice() else { return };
        let Some((id, _)) = &self.lyrics else { return };
        let target = self.lyric_prefs.target.clone();
        let want = (id.clone(), l.provider.key().to_owned(), target.clone());
        if self.extras_asked.as_ref() == Some(&want) {
            return;
        }
        let needs = l.lines.iter().any(|x| {
            !x.instrumental
                && !x.text.trim().is_empty()
                && ((self.show_roman
                    && x.romanization.is_none()
                    && crate::translate::non_latin(&x.text))
                    || (self.show_trans && lyric_prefs::shipped_translation(x, &target).is_none()))
        });
        let req = needs.then(|| Req::LyricsExtras {
            video_id: id.clone(),
            source: l.provider.key().to_owned(),
            lines: l
                .lines
                .iter()
                .map(|x| {
                    if x.instrumental {
                        String::new()
                    } else {
                        x.text.clone()
                    }
                })
                .collect(),
            lang: l.language.clone(),
            target,
        });
        self.extras_asked = Some(want);
        if let Some(r) = req {
            self.backend.request(r);
        }
    }

    pub(super) fn current_id(&self) -> Option<&str> {
        self.current().map(|t| t.id.as_str())
    }

    pub(super) fn playing(&self) -> bool {
        self.audio.status.playing.load(Ordering::Relaxed)
    }

    pub(super) fn request_art(&mut self) {
        let Some(track) = self.current() else { return };
        if self.art_key.as_deref() == Some(track.id.as_str()) && !self.art_uncovered {
            return;
        }

        let (key, url) = (track.id.clone(), backend::art_url(track));
        self.backend.request(Req::Art { key, url });
    }

    pub(super) fn play_list(&mut self, tracks: Vec<Track>, start: usize) {
        self.play_list_filling(tracks, start, None);
    }

    pub(super) fn play_list_filling(
        &mut self,
        tracks: Vec<Track>,
        start: usize,
        fill: Option<QueueFill>,
    ) {
        let hidden = tracks
            .get(start)
            .is_some_and(|t| self.hide_explicit && t.explicit);

        let played = self.queue.replace_keeping_shuffle(tracks, start, fill);
        if hidden {
            self.toast(if played {
                crate::tr!("status-explicit-skipped")
            } else {
                crate::tr!("status-no-clean-tracks")
            });
        }
        self.start_queue(played);
    }

    pub(super) fn play_single(&mut self, t: Track) {
        let played = self.queue.replace(vec![t], 0, None);
        self.start_queue(played);
    }

    pub(super) fn play_shuffled(&mut self, tracks: Vec<Track>, fill: Option<QueueFill>) {
        let hidden = self.hide_explicit && !tracks.is_empty() && tracks.iter().all(|t| t.explicit);
        let played = self.queue.replace_shuffled(tracks, fill);
        if hidden {
            self.toast(crate::tr!("status-no-clean-tracks"));
        }
        self.start_queue(played);
    }

    fn start_queue(&mut self, played: bool) {
        if !played {
            return;
        }
        self.drop_pending_play();
        self.picked = true;
        self.play_current();
    }

    pub(super) fn drop_pending_play(&mut self) {
        self.play_pending = None;
        self.link_pending
            .take_if(|l| matches!(l, Link::Song { .. }));
    }

    pub(super) fn restore_playback_state(&mut self, json: &str) {
        let Ok(s) = serde_json::from_str::<PlaybackSession>(json) else {
            return;
        };
        let Some(track) = s.queue.get(s.index).cloned() else {
            return;
        };

        if self.hide_explicit && track.explicit {
            return;
        }
        self.queue.adopt(s.queue, s.index, s.unshuffled);
        let generation = self.generation;
        let shown = s
            .video
            .restore(self, generation, track.id.clone(), track.clone());
        let dur = shown.duration.map_or(s.duration_ms, |d| d as u64 * 1000);
        self.audio.status.duration_ms.store(dur, Ordering::Relaxed);
        self.audio
            .status
            .position_ms
            .store(s.position_ms, Ordering::Relaxed);
        self.resume_at = Some(Duration::from_millis(s.position_ms));
        self.listened_at = s.listened_at;
        self.request_art();
        self.show_in_media(&shown);
        self.backend.request(Req::Lyrics(shown));
    }

    pub(super) fn sync_server_queue(&mut self) {
        if self.playing() {
            self.listened_at = crate::unix_secs();
        }
    }

    pub(super) fn set_sleep(&mut self, sleep: Option<Sleep>) {
        self.sleep = sleep;
        self.audio
            .status
            .stop_at_end
            .store(sleep == Some(Sleep::SongEnd), Ordering::Relaxed);
        self.audio.send(AudioCmd::SleepAt(match sleep {
            Some(Sleep::At(at)) => Some(at),
            _ => None,
        }));
    }

    pub(super) fn sync_sleep(&mut self) {
        match self.sleep {
            Some(Sleep::At(at)) if at <= std::time::Instant::now() => {
                self.sleep = None;

                if self.buffering {
                    let at = self.audio.status.position();
                    self.generation += 1;
                    self.audio
                        .status
                        .wanted_gen
                        .store(self.generation, Ordering::Relaxed);
                    self.audio.send(AudioCmd::Stop);
                    self.seek_drag = None;
                    self.resume_counts = at.is_zero();
                    self.hold_interrupted_track(at);
                }
            }
            _ => {}
        }
    }

    fn hold_at_start(&mut self, track: &Track) {
        self.clear_staged();
        self.generation = self.alloc_generation();
        self.audio
            .status
            .wanted_gen
            .store(self.generation, Ordering::Relaxed);
        self.audio.send(AudioCmd::Stop);
        self.buffering = false;
        self.seek_drag = None;
        self.resume_at = Some(Duration::ZERO);
        self.resume_counts = true;
        self.ended = false;
        self.audio.status.position_ms.store(0, Ordering::Relaxed);
        self.audio.status.duration_ms.store(
            track.duration.map_or(0, |duration| duration as u64 * 1000),
            Ordering::Relaxed,
        );
        self.show_in_media(track);
        self.request_art();
        self.refresh_lyrics(track.clone());
    }

    pub(super) fn sleep_at_song_end(&mut self) {
        self.set_sleep(None);

        if !self.repeats_one() && !self.queue.advance() {
            self.queue.started();
        }
        self.clear_playing_as();
        let Some(track) = self.current().cloned() else {
            return;
        };
        self.hold_at_start(&track);
    }

    pub(super) fn playback_state_json(&self) -> Option<String> {
        let (queue, index) = self.queue.saved()?;
        serde_json::to_string(&PlaybackSession {
            queue: queue.to_vec(),
            index,
            unshuffled: self.queue.saved_order(),
            position_ms: self.audio.status.position().as_millis() as u64,
            duration_ms: self.audio.status.duration_ms.load(Ordering::Relaxed),
            listened_at: if self.playing() {
                crate::unix_secs()
            } else {
                self.listened_at
            },
            video: super::video_playback::Saved::capture(self),
        })
        .ok()
    }

    pub(super) fn recover(&mut self, at: Duration, failure: crate::stream::DownloadFailure) {
        const MAX_RECOVERIES: u32 = 3;
        let reason = failure.reason;
        if failure.offer_backup && self.offer_backup_stream(at) {
            log::warn!("playback interrupted at {at:?} ({reason}); offering the backup stream");
            return;
        }
        if self.recoveries < MAX_RECOVERIES {
            self.recoveries += 1;
            log::warn!(
                "playback interrupted at {at:?} ({reason}); reopening (try {})",
                self.recoveries
            );
            self.play_current_at(at, false);
            return;
        }
        log::warn!("playback interrupted at {at:?} ({reason}); giving up");
        self.hold_interrupted_track(at);
        let title = self.current().map(|t| t.title.clone()).unwrap_or_default();
        self.toast(crate::tr!(
            "status-track-disconnected",
            title = title.as_str()
        ));
    }

    pub(super) fn offer_backup_stream(&mut self, at: Duration) -> bool {
        use super::BackupPrompt;
        if self.backup_stream
            || self.backup_prompt == BackupPrompt::Dismissed
            || self.current().is_none()
        {
            return false;
        }
        self.backup_prompt = BackupPrompt::Open;
        self.skip_streak = 0;
        self.recoveries = 0;
        self.audio.send(AudioCmd::Pause);
        self.hold_interrupted_track(at);
        true
    }

    fn hold_interrupted_track(&mut self, at: Duration) {
        self.audio
            .status
            .position_ms
            .store(at.as_millis() as u64, Ordering::Relaxed);
        self.resume_at = Some(at);
        self.buffering = false;
    }

    pub(super) fn play_current(&mut self) {
        self.recoveries = 0;
        self.play_current_at(Duration::ZERO, true);
    }

    pub(super) fn play_current_at(&mut self, at: Duration, report: bool) {
        self.start_current(at, report, false);
    }

    pub(super) fn current_at(&self) -> Duration {
        self.resume_at
            .unwrap_or_else(|| self.audio.status.position())
    }

    pub(super) fn start_current(&mut self, at: Duration, report: bool, swap: bool) {
        let picked = std::mem::take(&mut self.picked) && std::env::var_os("YTM_SMOKE").is_none();
        self.note_where_left();

        self.left_from = None;
        let Some(track) = self.current().cloned() else {
            return;
        };

        let resumed = (picked && at.is_zero() && report && !swap)
            .then(|| self.resume.at(&track.id))
            .flatten();
        let at = resumed.unwrap_or(at);

        let choice = self.choose_start(&track, at, swap);
        let carried = choice.carried;
        self.queue.started();
        self.clear_staged();
        self.resume_at = None;
        self.resume_counts = false;
        self.ended = false;
        self.generation = self.alloc_generation();
        self.audio
            .status
            .wanted_gen
            .store(self.generation, Ordering::Relaxed);
        let shown = carried.clone().unwrap_or_else(|| track.clone());
        self.audio.status.duration_ms.store(
            shown.duration.map_or(0, |d| d as u64 * 1000),
            Ordering::Relaxed,
        );

        self.audio.send(if self.handoff && at.is_zero() {
            AudioCmd::Handoff
        } else {
            AudioCmd::Stop
        });
        self.audio.send(AudioCmd::Warm);
        self.buffering = true;
        self.seek_drag = None;

        let song_of = choice.song_of;
        self.set_playing_as(self.generation, track.id.clone(), carried.clone());
        self.backend.request(Req::Play {
            video_id: track.id.clone(),
            generation: self.generation,
            at,
            report,
            song_of,
            song: carried,
        });
        self.show_in_media(&shown);
        if let Some(m) = &mut self.media {
            m.start(at);
        }

        self.request_art();
        self.refresh_lyrics(shown);
        self.top_up();
        if let Some(at) = resumed {
            self.toast(crate::tr!(
                "status-resumed-at",
                time = super::fmt_time(at.as_secs() as u32)
            ));
        }
    }

    pub(super) fn note_where_left(&mut self) {
        let Some(id) = self.left_from.clone() else {
            return;
        };
        let at = self.current_at().as_secs() as u32;
        let duration = (self.audio.status.duration_ms.load(Ordering::Relaxed) / 1000) as u32;
        if self.buffering || duration == 0 {
            return;
        }
        self.resume.note(&id, at, duration);
    }

    pub(super) fn left_at_end(&mut self) {
        if let Some(id) = self.left_from.take() {
            self.resume.forget(&id);
        }
    }

    pub(super) fn show_in_media(&mut self, shown: &Track) {
        let Some(track) = self.current().cloned() else {
            return;
        };
        let Some(m) = &mut self.media else { return };

        let by_url = matches!(crate::proxy::active(), crate::proxy::Setting::System);
        let art = backend::art_url(&track);
        m.set_track(
            &shown.title,
            &shown.artist_line(),
            shown.album.as_ref().map(|a| a.name.as_str()),
            art.as_deref().filter(|_| by_url),
            shown.duration,
        );
        if !by_url && let Some(url) = art {
            self.fetch_media_cover(track.id.clone(), url);
        }
    }

    pub(super) fn refresh_lyrics(&mut self, playing: Track) {
        self.lyrics = None;
        self.lyrics_extras = None;
        self.extras_asked = None;
        self.lyric_view.reset();
        self.backend.request(Req::Lyrics(playing));
        self.segments = None;
        self.request_segments();
    }

    pub(crate) fn set_eq(&self) {
        self.audio
            .set_eq(self.eq_on, &self.eq_gains, self.eq_no_clip);
    }

    pub(super) fn sync_tempo(&mut self) {
        let normal = !self.tempo_on;
        if !normal {
            self.transpose = self.transpose.max(crate::audio::tempo::lowest_semitones(
                self.speed,
                self.keep_pitch,
            ));
        }
        self.audio.set_speed(if normal { 1.0 } else { self.speed });
        self.audio.set_keep_pitch(self.keep_pitch);
        self.audio
            .set_pitch(if normal { 0 } else { self.transpose });
    }

    pub(super) fn tempo_changed(&self) -> bool {
        (self.speed - 1.0).abs() > 0.001 || self.transpose != 0
    }

    pub(crate) fn set_crossfade(&mut self) {
        if self.crossfade {
            self.clear_staged();
        }
        self.audio.set_crossfade(if self.crossfade {
            self.crossfade_secs
        } else {
            0
        });
    }

    pub(crate) fn set_gapless(&mut self) {
        if !self.gapless {
            self.clear_staged();
        }
        self.audio.set_gapless(self.gapless);
    }

    fn alloc_generation(&mut self) -> u64 {
        self.gen_counter += 1;
        self.gen_counter
    }

    fn gapless_next(&self, repeat_one: bool) -> Option<&Track> {
        let track = if repeat_one {
            self.current()
        } else if self.queue.fill.is_some() && self.queue.at_end() {
            None
        } else {
            self.queue.upcoming()
        }?;
        (!(self.hide_explicit && track.explicit)).then_some(track)
    }

    pub(super) fn stage_next(&mut self, after: u64) {
        if after != self.generation
            || !self.gapless
            || self.crossfade
            || !self.audio.status.started(after)
        {
            return;
        }

        if self.ab_stretch().is_some() {
            return;
        }
        let repeat_one = self.repeats_one();
        let Some(track) = self.gapless_next(repeat_one).cloned() else {
            return;
        };
        let song_of = self.song_of(&track);
        let generation = self.alloc_generation();
        let fallback_duration_ms = track.duration.map_or(0, |d| d as u64 * 1000);
        self.audio
            .status
            .staged_gen
            .store(generation, Ordering::Release);
        self.staged = Some(StagedNext {
            after,
            generation,
            repeat_one,
            track: track.clone(),
            video: super::video_playback::Staged::new(song_of.is_some()),
        });
        self.backend.request(Req::StageNext {
            video_id: track.id,
            after,
            generation,
            song_of,
            fallback_duration_ms,
        });
    }

    pub(super) fn clear_staged(&mut self) {
        if self.staged.take().is_some() {
            self.audio.status.staged_gen.store(0, Ordering::Release);
            self.audio.send(AudioCmd::ClearNext);
        }
    }

    pub(super) fn sync_staged(&mut self) {
        let Some(staged) = &self.staged else { return };
        let repeat_one = self.repeats_one();
        let expected = self.gapless_next(repeat_one);
        let matches = self.gapless
            && !self.crossfade
            && staged.after == self.generation
            && staged.repeat_one == repeat_one
            && expected.is_some_and(|t| {
                t.id == staged.track.id && self.wants_song_version(t) == staged.video.wants_song()
            });
        if !matches {
            self.clear_staged();
        }
    }

    fn stop_untracked_gapless(&mut self) {
        self.generation = self.alloc_generation();
        self.audio
            .status
            .wanted_gen
            .store(self.generation, Ordering::Relaxed);
        self.audio.send(AudioCmd::Stop);
        self.ended = self.queue.at_end();
        if self.ended {
            self.top_up();
        }
    }

    pub(super) fn on_gapless_advanced(&mut self, generation: u64) {
        self.sync_staged();
        let Some(staged) = self.staged.take().filter(|s| s.generation == generation) else {
            if self.audio.status.wanted_gen.load(Ordering::Relaxed) == generation {
                let before = self.generation;

                self.left_at_end();

                if self.repeats_one() {
                    self.play_current();
                } else {
                    self.next();
                }

                if self.generation == before {
                    self.stop_untracked_gapless();
                }
            }
            return;
        };
        if !staged.repeat_one && !self.queue.advance() {
            self.stop_untracked_gapless();
            return;
        }
        self.queue.started();
        self.left_at_end();
        self.left_from = self.current().map(|t| t.id.clone());
        self.generation = generation;
        self.recoveries = 0;
        self.skip_streak = 0;
        self.resume_at = None;
        self.resume_counts = false;
        self.ended = false;
        self.buffering = false;
        self.seek_drag = None;
        let track = self.current().cloned().unwrap_or(staged.track);
        let shown = staged.video.finish(self, generation, track);
        self.backend.request(Req::GaplessStarted {
            video_id: shown.id.clone(),
            generation,
        });
        self.show_in_media(&shown);
        if let Some(m) = &mut self.media {
            m.start(Duration::ZERO);
        }
        self.request_art();
        self.refresh_lyrics(shown);
        self.top_up();
        self.prefetch_next();
    }

    pub(super) fn explicit_hidden(&mut self, t: &Track) -> bool {
        let hidden = self.hide_explicit && t.explicit;
        if hidden {
            self.toast(crate::tr!("status-explicit-skipped"));
        }
        hidden
    }

    pub(super) fn repeats_one(&self) -> bool {
        self.queue.repeat == Repeat::One
            && !self
                .current()
                .is_some_and(|t| self.hide_explicit && t.explicit)
    }

    pub(super) fn set_locale(&mut self) {
        self.backend.set_locale(self.locale);
        self.search = None;
        self.mood = None;
        self.lists.outdate();
        self.home_mood = false;
        self.backend.request(Req::Home(None));
    }

    pub(super) fn set_hide_explicit(&mut self) {
        self.queue.hide_explicit = self.hide_explicit;
        self.find.hide_explicit = self.hide_explicit;
        self.queue.drop_explicit();

        self.prefetch_next();

        self.backend
            .set_hide_explicit(self.hide_explicit, self.restricted_mode);
    }

    pub(super) fn request_segments(&mut self) {
        if !self.sponsorblock || self.segments.is_some() {
            return;
        }

        let Some(video_id) = self.playing_id().map(str::to_owned) else {
            return;
        };
        self.backend.request(Req::Segments { video_id });
    }

    pub(super) fn skip_segments(&mut self, ctx: &egui::Context, now: f64) {
        if !self.sponsorblock || self.resume_at.is_some() || self.buffering || !self.playing() {
            return;
        }
        let Some((id, segs)) = &self.segments else {
            return;
        };

        if self.playing_id() != Some(id.as_str()) || now - self.segment_skipped < 1.5 {
            return;
        }

        let Some(duration) = self.audio.status.duration().map(|d| d.as_secs_f64()) else {
            return;
        };
        let pos = self.audio.status.position().as_secs_f64();

        let from = self.ab_stretch().map(|(start, _)| start);
        let mut segs = segs
            .iter()
            .filter(|s| s.fits(duration) && !from.is_some_and(|a| a >= s.start && a < s.end));
        let Some(seg) = segs
            .clone()
            .find(|s| pos >= s.start && pos < s.end - 0.3)
            .copied()
        else {
            if let Some(next) = segs.find(|s| s.start > pos) {
                ctx.request_repaint_after(Duration::from_secs_f64(next.start - pos + 0.05));
            }
            return;
        };
        self.segment_skipped = now;
        log::info!("sponsorblock: skipping {:.1}–{:.1} s", seg.start, seg.end);
        match self.ab_stretch() {
            Some((start, end)) if pos >= end || seg.end >= end => self.loop_back(start),
            None if seg.end >= duration - 1.0 => {
                if self.repeats_one() {
                    self.play_current();
                } else {
                    self.next();
                }
            }
            _ => self
                .audio
                .send(AudioCmd::Seek(Duration::from_secs_f64(seg.end))),
        }
    }

    pub(super) fn top_up(&mut self) {
        if self.radio_pending.is_none()
            && self.queue.fill.is_none()
            && self.queue.at_end()
            && self.queue.repeat != Repeat::All
            && let Some(t) = self.current().cloned()
        {
            self.ask_radio(t);
        }
    }

    fn ask_radio(&mut self, seed: Track) {
        self.radio_asks += 1;
        self.radio_pending = Some(self.radio_asks);
        self.backend.request(Req::Radio {
            song_of: self.song_of(&seed),
            seed: seed.id,
            ask: self.radio_asks,
        });
    }

    pub(super) fn prefetch_next(&self) {
        if let Some(t) = self.queue.upcoming()
            && self.staged.as_ref().is_none_or(|s| s.track.id != t.id)
        {
            self.backend.request(Req::Prefetch {
                video_id: t.id.clone(),
                song_of: self.song_of(t),
            });
        }
    }

    pub(super) fn next(&mut self) {
        if !self.queue.advance() {
            return;
        }
        let ending = self.handoff;
        self.handoff = ending || self.crossfade_skips;
        self.play_current();
        self.handoff = ending;
    }

    pub(super) fn prev(&mut self) {
        if self.audio.status.position() > Duration::from_secs(3) {
            self.seek_to(Duration::ZERO);
            return;
        }
        if self.queue.back() {
            self.play_current();
        }
    }

    pub(super) fn seek_to(&mut self, at: Duration) {
        self.seek_wheel_seeked(at.as_secs_f32());
        if self.resume_at.is_some() {
            self.resume_at = Some(at);
            self.audio
                .status
                .position_ms
                .store(at.as_millis() as u64, Ordering::Relaxed);
        } else {
            self.audio.send(AudioCmd::Seek(at));
        }
    }

    pub(super) fn toggle(&mut self) {
        if self.queue.index.is_none() {
            return;
        }
        if let Some(at) = self.resume_at {
            let report = std::mem::take(&mut self.resume_counts);
            self.play_current_at(at, report);
            return;
        }
        let playing = self.playing();

        self.audio.send(if playing {
            AudioCmd::Pause
        } else {
            AudioCmd::Resume
        });
    }

    pub(super) fn toggle_shuffle(&mut self) {
        self.queue.toggle_shuffle();

        if !self.queue.at_end()
            && self
                .queue
                .fill
                .as_mut()
                .is_some_and(|f| std::mem::take(&mut f.ran_out))
        {
            return self.next();
        }

        self.top_up();
        self.prefetch_next();
    }
}
