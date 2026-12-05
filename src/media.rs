mod thumbbar;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use souvlaki::{
    LoopStatus, MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition,
    PlatformConfig, SeekDirection,
};

use crate::ui::Repeat;

const SEEK_STEP: Duration = Duration::from_secs(10);

const DRIFT: Duration = Duration::from_secs(1);

const STILL_DRIFT: Duration = Duration::from_secs(5);

const VOLUME_SETTLE: Duration = Duration::from_millis(500);

const MPRIS: bool = false;

const MOVES_ON: bool = !MPRIS;

#[derive(Clone)]
pub struct Direct {
    audio: crate::audio::AudioHandle,
    open: Arc<AtomicBool>,
}

impl Direct {
    pub fn new(audio: crate::audio::AudioHandle) -> Self {
        Self {
            audio,
            open: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn set_open(&self, open: bool) {
        self.open.store(open, Ordering::Relaxed);
    }

    fn handle(&self, ev: &MediaControlEvent) -> bool {
        use crate::audio::AudioCmd;
        if !self.open.load(Ordering::Relaxed) {
            return false;
        }
        let cmd = match ev {
            MediaControlEvent::Pause | MediaControlEvent::Stop => AudioCmd::Pause,
            MediaControlEvent::Play => AudioCmd::Resume,
            MediaControlEvent::Toggle if self.audio.status.playing.load(Ordering::Relaxed) => {
                AudioCmd::Pause
            }
            MediaControlEvent::Toggle => AudioCmd::Resume,
            _ => return false,
        };
        log::debug!("media controls: {ev:?} straight to the player");
        self.audio.send(cmd);
        true
    }
}

pub struct Media {
    controls: MediaControls,
    direct: Direct,

    sent: Option<Sent>,

    resend: bool,

    playing: Option<bool>,

    volume: Option<(f32, Instant)>,

    reported: Option<f32>,

    track: Option<Track>,

    shuffle: Option<bool>,
    repeat: Option<LoopStatus>,
    thumbbar: Option<Box<std::cell::RefCell<Option<thumbbar::ThumbBar>>>>,
}

impl Media {
    pub fn new(
        hwnd: Option<*mut std::ffi::c_void>,
        tx: Sender<MediaControlEvent>,
        direct: Direct,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Option<Self> {
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let config = PlatformConfig {
            display_name: "Joker Tool",
            dbus_name: "joker_tool",
            desktop_entry: Some("joker-tool"),
            hwnd,
        };
        let mut controls = MediaControls::new(config)
            .map_err(|e| log::warn!("media controls unavailable: {e:?}"))
            .ok()?;
        let (smtc_tx, smtc_wake, smtc_direct) = (tx.clone(), wake.clone(), direct.clone());
        controls
            .attach(move |ev| {
                if !smtc_direct.handle(&ev) {
                    let _ = smtc_tx.send(ev);
                }
                smtc_wake();
            })
            .map_err(|e| log::warn!("media controls attach failed: {e:?}"))
            .ok()?;
        let thumbbar = hwnd.and_then(|h| thumbbar::ThumbBar::install(h, tx, wake));
        Some(Self {
            controls,
            direct,
            sent: None,
            resend: false,
            playing: None,
            volume: None,
            reported: None,
            track: None,
            shuffle: None,
            repeat: None,
            thumbbar,
        })
    }

    pub fn set_direct(&self, open: bool) {
        self.direct.set_open(open);
    }

    pub fn set_track(
        &mut self,
        title: &str,
        artist: &str,
        album: Option<&str>,
        cover: Option<&str>,
        secs: Option<u32>,
    ) {
        self.track = Some(Track {
            title: title.into(),
            artist: artist.into(),
            album: album.map(Into::into),
            cover: cover.map(Into::into),
            listed: secs.is_some(),
            len: secs.map(|s| Duration::from_secs(s as u64)),
        });
        self.show();
    }

    pub fn set_cover(&mut self, file: &str) {
        if let Some(t) = &mut self.track {
            t.cover = Some(file.into());
            self.show();
        }
    }

    pub fn sync_length(&mut self, len: Option<Duration>) {
        if let Some(t) = &mut self.track
            && takes_length(t.listed, t.len, len)
        {
            t.len = len;
            self.show();
        }
    }

    fn show(&mut self) {
        if let Some(t) = &self.track {
            let _ = self.controls.set_metadata(MediaMetadata {
                title: Some(&t.title),
                artist: Some(&t.artist),
                album: t.album.as_deref(),
                cover_url: t.cover.as_deref(),
                duration: t.len,
            });
        }

        self.resend = true;
    }

    pub fn start(&mut self, at: Duration) {
        self.send(true, at, Instant::now());
    }

    pub fn sync(&mut self, playing: bool, loading: bool, pos: Duration) {
        let now = Instant::now();

        let jumped = MPRIS && jumped(self.sent.as_ref(), loading, pos, now);
        if let Some(pos) = due(
            self.sent.as_ref(),
            self.resend,
            playing,
            loading,
            pos,
            now,
            MOVES_ON,
        )
        .or(jumped.then_some(pos))
        {
            self.send(playing, pos, now);
        }
    }

    fn send(&mut self, playing: bool, pos: Duration, now: Instant) {
        self.resend = false;
        self.sent = Some(Sent {
            playing,
            pos,
            at: now,
        });
        let progress = Some(MediaPosition(pos));
        let _ = self.controls.set_playback(if playing {
            MediaPlayback::Playing { progress }
        } else {
            MediaPlayback::Paused { progress }
        });
        if self.playing == Some(playing) {
            return;
        }
        self.playing = Some(playing);
        if let Some(bar) = self
            .thumbbar
            .as_ref()
            .and_then(|c| c.try_borrow_mut().ok())
            .as_mut()
            .and_then(|b| b.as_mut())
        {
            bar.set_playing(playing);
        }
    }

    pub fn sync_volume(&mut self, volume: f32) -> Option<Duration> {
        if !MPRIS {
            return None;
        }
        let now = Instant::now();
        let since = match self.volume {
            Some((v, at)) if v == volume => at,
            _ => self.volume.insert((volume, now)).1,
        };
        let wait = volume_wait(self.reported, volume, since, now)?;
        if !wait.is_zero() {
            return Some(wait);
        }
        self.reported = Some(volume);
        None
    }

    pub fn sync_modes(&mut self, shuffle: bool, repeat: Repeat) {
        if !MPRIS {
            return;
        }
        let repeat = loop_status(repeat);
        self.shuffle.replace(shuffle);
        self.repeat.replace(repeat);
    }

    pub fn resend_shuffle(&mut self) {
        self.shuffle = None;
    }

    pub fn resend_repeat(&mut self) {
        self.repeat = None;
    }
}

pub fn loop_status(repeat: Repeat) -> LoopStatus {
    match repeat {
        Repeat::Off => LoopStatus::None,
        Repeat::One => LoopStatus::Track,
        Repeat::All => LoopStatus::Playlist,
    }
}

pub fn repeat_from_os(status: LoopStatus) -> Repeat {
    match status {
        LoopStatus::None => Repeat::Off,
        LoopStatus::Track => Repeat::One,
        LoopStatus::Playlist => Repeat::All,
    }
}

struct Track {
    title: String,
    artist: String,
    album: Option<String>,
    cover: Option<String>,

    listed: bool,
    len: Option<Duration>,
}

fn takes_length(listed: bool, shown: Option<Duration>, len: Option<Duration>) -> bool {
    !listed && len.is_some_and(|l| shown.is_none_or(|s| s.as_secs() != l.as_secs()))
}

struct Sent {
    playing: bool,
    pos: Duration,
    at: Instant,
}

impl Sent {
    fn shown(&self, now: Instant, moves_on: bool) -> Duration {
        if self.playing && moves_on {
            self.pos + now.saturating_duration_since(self.at)
        } else {
            self.pos
        }
    }
}

fn due(
    sent: Option<&Sent>,
    resend: bool,
    playing: bool,
    loading: bool,
    pos: Duration,
    now: Instant,
    moves_on: bool,
) -> Option<Duration> {
    let pos = match sent {
        Some(s) if loading => s.shown(now, moves_on),
        _ => pos,
    };
    (resend || stale(sent, playing, pos, now, moves_on)).then_some(pos)
}

fn stale(sent: Option<&Sent>, playing: bool, pos: Duration, now: Instant, moves_on: bool) -> bool {
    sent.is_none_or(|s| {
        let slack = match (s.playing, moves_on) {
            (false, _) => Duration::ZERO,
            (true, true) => DRIFT,
            (true, false) => STILL_DRIFT,
        };
        s.playing != playing || pos.abs_diff(s.shown(now, moves_on)) > slack
    })
}

fn jumped(sent: Option<&Sent>, loading: bool, pos: Duration, now: Instant) -> bool {
    !loading && sent.is_some_and(|s| pos.abs_diff(s.shown(now, true)) > DRIFT)
}

fn volume_wait(
    reported: Option<f32>,
    volume: f32,
    since: Instant,
    now: Instant,
) -> Option<Duration> {
    (reported != Some(volume))
        .then(|| VOLUME_SETTLE.saturating_sub(now.saturating_duration_since(since)))
}

pub fn seek_target(ev: &MediaControlEvent, pos: Duration, len: Duration) -> Option<Duration> {
    let by = |dir, step| match dir {
        SeekDirection::Forward => pos.saturating_add(step),
        SeekDirection::Backward => pos.saturating_sub(step),
    };
    let to = match *ev {
        MediaControlEvent::SetPosition(MediaPosition(at)) => at,
        MediaControlEvent::Seek(dir) => by(dir, SEEK_STEP),
        MediaControlEvent::SeekBy(dir, step) => by(dir, step),
        _ => return None,
    };
    Some(to.min(len))
}

pub fn volume_from_os(v: f64) -> Option<f32> {
    v.is_finite().then(|| v.clamp(0.0, 1.0) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(secs: u64) -> Duration {
        Duration::from_secs(secs)
    }

    #[test]
    fn seeks_land_within_the_song() {
        let to = |ev, pos| seek_target(&ev, s(pos), s(200));
        assert_eq!(
            to(MediaControlEvent::SetPosition(MediaPosition(s(42))), 100),
            Some(s(42))
        );
        assert_eq!(
            to(MediaControlEvent::SetPosition(MediaPosition(s(500))), 100),
            Some(s(200))
        );
        assert_eq!(
            to(MediaControlEvent::Seek(SeekDirection::Forward), 100),
            Some(s(110))
        );
        assert_eq!(
            to(MediaControlEvent::Seek(SeekDirection::Backward), 5),
            Some(s(0))
        );
        assert_eq!(
            to(
                MediaControlEvent::SeekBy(SeekDirection::Forward, s(30)),
                195
            ),
            Some(s(200))
        );
        assert_eq!(
            to(
                MediaControlEvent::SeekBy(SeekDirection::Backward, s(30)),
                100
            ),
            Some(s(70))
        );
        assert_eq!(to(MediaControlEvent::Next, 100), None);
    }

    #[test]
    fn repeat_maps_both_ways_onto_mpris_loop_status() {
        for (repeat, status) in [
            (Repeat::Off, LoopStatus::None),
            (Repeat::One, LoopStatus::Track),
            (Repeat::All, LoopStatus::Playlist),
        ] {
            assert!(loop_status(repeat) == status);
            assert!(repeat_from_os(status) == repeat);
        }

        for status in [LoopStatus::None, LoopStatus::Track, LoopStatus::Playlist] {
            assert_eq!(LoopStatus::from_name(status.as_str()), Some(status));
        }
        assert_eq!(LoopStatus::from_name("track"), None);
        assert_eq!(LoopStatus::from_name(""), None);
    }

    #[test]
    fn volume_is_reported_once_it_settles() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        assert_eq!(volume_wait(None, 0.5, t, t), Some(ms(500)));
        assert_eq!(volume_wait(Some(0.4), 0.5, t, t + ms(200)), Some(ms(300)));
        assert_eq!(
            volume_wait(Some(0.4), 0.5, t, t + s(1)),
            Some(Duration::ZERO)
        );
        assert_eq!(volume_wait(Some(0.5), 0.5, t, t), None);
    }

    #[test]
    fn the_streams_length_fills_in_for_a_song_listed_without_one() {
        let ms = Duration::from_millis;
        assert!(takes_length(false, None, Some(ms(160_400))));
        assert!(takes_length(false, Some(s(158)), Some(ms(160_400))));
        assert!(!takes_length(false, Some(s(160)), Some(ms(160_400))));
        assert!(!takes_length(false, None, None));

        assert!(!takes_length(true, Some(s(181)), Some(s(300))));
    }

    #[test]
    fn a_loading_song_keeps_its_start_and_new_metadata_resends() {
        let t = Instant::now();
        let started = Sent {
            playing: true,
            pos: s(0),
            at: t,
        };

        assert_eq!(
            due(Some(&started), false, true, true, s(180), t + s(2), true),
            None
        );
        assert_eq!(
            due(Some(&started), false, true, true, s(180), t + s(2), false),
            None
        );

        assert_eq!(
            due(Some(&started), true, true, true, s(180), t + s(2), true),
            Some(s(2))
        );
        assert_eq!(
            due(Some(&started), true, true, true, s(180), t + s(2), false),
            Some(s(0))
        );

        assert_eq!(
            due(Some(&started), true, true, false, s(1), t + s(2), true),
            Some(s(1))
        );
        assert_eq!(due(None, false, false, false, s(30), t, true), Some(s(30)));
    }

    #[test]
    fn os_volume_is_kept_to_the_slider() {
        assert_eq!(volume_from_os(0.5), Some(0.5));
        assert_eq!(volume_from_os(1.7), Some(1.0));
        assert_eq!(volume_from_os(-0.2), Some(0.0));
        assert_eq!(volume_from_os(f64::NAN), None);
    }

    #[test]
    fn position_is_sent_only_when_the_os_has_it_wrong() {
        let t = Instant::now();
        let playing = Sent {
            playing: true,
            pos: s(10),
            at: t,
        };
        let paused = Sent {
            playing: false,
            pos: s(10),
            at: t,
        };
        assert!(stale(None, true, s(0), t, true));

        assert!(!stale(Some(&playing), true, s(15), t + s(5), true));
        assert!(!stale(
            Some(&playing),
            true,
            Duration::from_millis(14_500),
            t + s(5),
            true
        ));

        assert!(stale(Some(&playing), true, s(60), t + s(5), true));
        assert!(stale(Some(&playing), true, s(10), t + s(5), true));

        assert!(!stale(Some(&paused), false, s(10), t + s(60), true));
        assert!(stale(Some(&paused), false, s(30), t + s(60), true));
        assert!(stale(Some(&paused), false, s(11), t, true));
        assert!(stale(
            Some(&paused),
            false,
            Duration::from_millis(9_500),
            t,
            true
        ));
        assert!(stale(Some(&paused), false, s(11), t, false));

        assert!(stale(Some(&paused), true, s(10), t, true));
        assert!(stale(Some(&playing), false, s(10), t, true));
    }

    #[test]
    fn only_a_jump_in_the_position_is_seeked() {
        let t = Instant::now();
        let playing = Sent {
            playing: true,
            pos: s(10),
            at: t,
        };
        let paused = Sent {
            playing: false,
            pos: s(10),
            at: t,
        };

        assert!(!jumped(Some(&playing), false, s(15), t + s(5)));
        assert!(!jumped(
            Some(&playing),
            false,
            Duration::from_millis(15_500),
            t + s(5)
        ));
        assert!(!jumped(Some(&paused), false, s(10), t + s(60)));
        assert!(!jumped(Some(&playing), false, s(12), t + s(2)));

        assert!(jumped(Some(&playing), false, s(13), t + s(1)));
        assert!(jumped(Some(&playing), false, s(5), t + s(1)));
        assert!(jumped(Some(&playing), false, s(10), t + s(5)));
        assert!(jumped(Some(&paused), false, s(30), t + s(60)));

        assert!(!jumped(Some(&playing), true, s(0), t + s(1)));
        assert!(!jumped(None, false, s(30), t));
    }

    #[test]
    fn position_is_sent_as_it_goes_where_the_os_keeps_it_still() {
        let t = Instant::now();
        let playing = Sent {
            playing: true,
            pos: s(10),
            at: t,
        };
        assert!(!stale(Some(&playing), true, s(15), t + s(5), false));
        assert!(stale(
            Some(&playing),
            true,
            Duration::from_millis(15_100),
            t + s(5),
            false
        ));

        assert!(stale(Some(&playing), true, s(60), t + s(1), false));
        assert_eq!(playing.shown(t + s(5), false), s(10));
        assert_eq!(playing.shown(t + s(5), true), s(15));
    }
}
