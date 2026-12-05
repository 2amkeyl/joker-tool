use std::time::Duration;

use crate::model::Track;

use super::App;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Saved {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) playing_as: Option<Track>,
}

impl Saved {
    pub(super) fn capture(app: &App) -> Self {
        Self {
            playing_as: app.playing_as().cloned(),
        }
    }

    pub(super) fn restore(
        self,
        app: &mut App,
        generation: u64,
        listed: String,
        fallback: Track,
    ) -> Track {
        let shown = self.playing_as.clone().unwrap_or(fallback);
        app.set_playing_as(generation, listed, self.playing_as);
        shown
    }
}

pub(super) struct StartChoice {
    pub carried: Option<Track>,
    pub song_of: Option<Track>,
}

pub(super) struct Staged {
    wants_song: bool,
    song: Option<Track>,
}

pub(super) fn merge_song(song: Track, listed: &Track) -> Track {
    Track {
        album: song.album.or(listed.album.clone()),
        thumbs: if song.thumbs.is_empty() {
            listed.thumbs.clone()
        } else {
            song.thumbs
        },
        ..song
    }
}

impl Staged {
    pub(super) fn new(wants_song: bool) -> Self {
        Self {
            wants_song,
            song: None,
        }
    }

    pub(super) fn wants_song(&self) -> bool {
        self.wants_song
    }

    pub(super) fn song_arrived(&mut self, song: Track) {
        self.song = Some(song);
    }

    pub(super) fn finish(self, app: &mut App, generation: u64, listed: Track) -> Track {
        match self.song {
            Some(song) => {
                let song = merge_song(song, &listed);
                app.set_playing_as(generation, listed.id, Some(song.clone()));
                song
            }
            None => {
                app.clear_playing_as();
                listed
            }
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    playing_as: Option<PlayingAs>,
}

impl State {
    fn wants_song_version(&self, track: &Track) -> bool {
        track.music_video
    }

    fn set_playing_as(&mut self, generation: u64, listed: String, song: Option<Track>) {
        self.playing_as = song.map(|song| PlayingAs {
            generation,
            listed,
            song,
        });
    }

    fn clear_playing_as(&mut self) {
        self.playing_as = None;
    }

    fn playing_as(&self, generation: u64, listed: Option<&str>) -> Option<&Track> {
        self.playing_as
            .as_ref()
            .filter(|p| p.generation == generation && listed == Some(p.listed.as_str()))
            .map(|p| &p.song)
    }
}

struct PlayingAs {
    generation: u64,
    listed: String,
    song: Track,
}

impl App {
    pub(super) fn set_playing_as(&mut self, generation: u64, listed: String, song: Option<Track>) {
        self.video_state.set_playing_as(generation, listed, song);
    }

    pub(super) fn clear_playing_as(&mut self) {
        self.video_state.clear_playing_as();
    }

    pub(super) fn playing_as(&self) -> Option<&Track> {
        self.video_state
            .playing_as(self.generation, self.current_id())
    }

    pub(super) fn playing_track(&self) -> Option<&Track> {
        self.playing_as().or(self.current())
    }

    pub(super) fn playing_id(&self) -> Option<&str> {
        self.playing_track().map(|track| track.id.as_str())
    }

    pub(super) fn playing_song(&self) -> super::widgets::PlayingSong {
        let id = |track: Option<&Track>| track.map(|track| track.id.clone());
        super::widgets::PlayingSong([id(self.current()), id(self.playing_as())])
    }

    pub(super) fn wants_song_version(&self, track: &Track) -> bool {
        self.video_state.wants_song_version(track)
    }

    pub(super) fn choose_start(&self, track: &Track, at: Duration, swap: bool) -> StartChoice {
        let carried = if at.is_zero() && !swap {
            None
        } else {
            self.playing_as().cloned()
        };
        let song_of = if carried.is_none() && (at.is_zero() || swap) {
            self.song_of(track)
        } else {
            None
        };
        StartChoice { carried, song_of }
    }

    pub(super) fn song_of(&self, track: &Track) -> Option<Track> {
        self.wants_song_version(track).then(|| track.clone())
    }
}

#[cfg(test)]
mod staged_tests {
    use super::{Staged, State, merge_song};
    use crate::model::{Link, Thumb, Track};

    #[test]
    fn selected_song_version_is_scoped_to_its_listed_track_and_generation() {
        let mut state = State::default();
        let song = Track {
            id: "song-version".into(),
            ..Default::default()
        };
        state.set_playing_as(7, "listed-video".into(), Some(song));

        assert_eq!(
            state
                .playing_as(7, Some("listed-video"))
                .map(|t| t.id.as_str()),
            Some("song-version")
        );
        assert!(state.playing_as(8, Some("listed-video")).is_none());
        assert!(state.playing_as(7, Some("another-video")).is_none());
        assert!(state.playing_as(7, None).is_none());
    }

    #[test]
    fn clearing_selected_song_version_does_not_leave_a_stale_track() {
        let mut state = State::default();
        state.set_playing_as(
            7,
            "listed-video".into(),
            Some(Track {
                id: "song-version".into(),
                ..Default::default()
            }),
        );
        state.clear_playing_as();
        assert!(state.playing_as(7, Some("listed-video")).is_none());
    }

    #[test]
    fn staged_video_state_tracks_requested_song_version() {
        let staged = Staged::new(true);
        assert!(staged.wants_song());

        let staged = Staged::new(false);
        assert!(!staged.wants_song());
    }

    #[test]
    fn staged_song_response_is_kept_until_transition_finishes() {
        let mut staged = Staged::new(true);
        let song = Track {
            id: "song-version".into(),
            ..Default::default()
        };
        staged.song_arrived(song);
        assert_eq!(
            staged.song.as_ref().map(|track| track.id.as_str()),
            Some("song-version")
        );
    }

    #[test]
    fn song_version_inherits_missing_album_and_artwork_from_listed_video() {
        let album = Link {
            name: "Album".into(),
            id: Some("album-id".into()),
        };
        let thumb = Thumb {
            url: "cover.jpg".into(),
            width: 544,
            height: 544,
        };
        let listed = Track {
            album: Some(album.clone()),
            thumbs: vec![thumb.clone()],
            ..Default::default()
        };
        let song = Track {
            id: "song-version".into(),
            ..Default::default()
        };

        let merged = merge_song(song, &listed);
        assert_eq!(merged.album, Some(album));
        assert_eq!(merged.thumbs, vec![thumb]);
    }

    #[test]
    fn song_version_keeps_its_own_album_and_artwork_when_available() {
        let listed = Track {
            album: Some(Link {
                name: "Video album".into(),
                id: None,
            }),
            ..Default::default()
        };
        let album = Link {
            name: "Song album".into(),
            id: Some("song-album".into()),
        };
        let thumb = Thumb {
            url: "song-cover.jpg".into(),
            width: 544,
            height: 544,
        };
        let song = Track {
            id: "song-version".into(),
            album: Some(album.clone()),
            thumbs: vec![thumb.clone()],
            ..Default::default()
        };

        let merged = merge_song(song, &listed);
        assert_eq!(merged.album, Some(album));
        assert_eq!(merged.thumbs, vec![thumb]);
    }
}
