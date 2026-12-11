use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use discord_rich_presence::activity::{
    Activity, ActivityType, Assets, Button, StatusDisplayType, Timestamps,
};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};
use serde::{Deserialize, Serialize};

const CLIENT_ID: &str = "1521756469433991299";

pub const APP_NAME: &str = "Joker Tool";

pub const ICON: &str =
    "https://raw.githubusercontent.com/2amkeyl/joker-tool/main/assets/icon/icon.png";

const RETRY: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Show {
    Title,
    Artist,
    Album,
    Nothing,
}

impl Show {
    pub const ALL: [Self; 4] = [Self::Title, Self::Artist, Self::Album, Self::Nothing];

    pub fn label(self) -> &'static str {
        match self {
            Self::Title => crate::tr!("discord-song-title"),
            Self::Artist => crate::tr!("ui-artist"),
            Self::Album => crate::tr!("ui-album"),
            Self::Nothing => crate::tr!("ui-none"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Name,
    #[default]
    Line1,
    Line2,
}

impl Status {
    pub const ALL: [Self; 3] = [Self::Name, Self::Line1, Self::Line2];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BadgeShows {
    #[default]
    Nothing,
    Artist,
    AppIcon,
}

impl BadgeShows {
    pub const ALL: [Self; 3] = [Self::Nothing, Self::Artist, Self::AppIcon];

    pub fn label(self) -> &'static str {
        match self {
            Self::Nothing => crate::tr!("ui-none"),
            Self::Artist => crate::tr!("discord-artist-photo"),
            Self::AppIcon => crate::tr!("discord-app-icon"),
        }
    }
}

impl<'de> Deserialize<'de> for BadgeShows {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match serde_json::Value::deserialize(d)?.as_str() {
            Some("artist") => Self::Artist,
            Some("app_icon") => Self::AppIcon,
            _ => Self::Nothing,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Page {
    None,
    Song,
    Artist,
    Album,
}

impl Page {
    pub const ALL: [Self; 4] = [Self::None, Self::Song, Self::Artist, Self::Album];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => crate::tr!("ui-none"),
            Self::Song => crate::tr!("ui-song"),
            Self::Artist => crate::tr!("ui-artist"),
            Self::Album => crate::tr!("ui-album"),
        }
    }

    fn button(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Song => crate::tr!("discord-listen-on-youtube"),
            Self::Artist => crate::tr!("discord-view-artist"),
            Self::Album => crate::tr!("discord-view-album"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub when_paused: bool,
    pub hide_details: bool,
    pub app_name: String,
    pub status: Status,
    pub lines: [Show; 3],
    pub art: bool,
    pub badge: BadgeShows,
    pub progress: bool,
    pub links: [bool; 2],
    pub art_link: bool,
    pub show_buttons: bool,
    pub buttons: [Page; 2],
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            when_paused: false,
            hide_details: false,
            app_name: String::new(),
            status: Status::Line1,
            lines: [Show::Title, Show::Artist, Show::Album],
            art: true,
            badge: BadgeShows::Nothing,
            progress: true,
            links: [true, false],
            art_link: false,
            show_buttons: true,
            buttons: [Page::Song, Page::None],
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Presence {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub artist_id: Option<String>,
    pub album: Option<String>,
    pub album_id: Option<String>,
    pub art: Option<String>,
    pub artist_pic: Option<Badge>,
    pub start_ms: i64,
    pub end_ms: Option<i64>,
    pub paused: bool,
}

impl Presence {
    fn url(&self, page: Page) -> Option<String> {
        match page {
            Page::None => None,
            Page::Song => Some(format!(
                "https://music.youtube.com/watch?v={}",
                self.video_id
            )),
            Page::Artist => self
                .artist_id
                .as_ref()
                .map(|id| format!("https://music.youtube.com/channel/{id}")),
            Page::Album => self
                .album_id
                .as_ref()
                .map(|id| format!("https://music.youtube.com/browse/{id}")),
        }
    }

    fn line(&self, show: Show, link: bool) -> Option<Line> {
        let (text, page) = match show {
            Show::Title => (Some(&self.title), Page::Song),
            Show::Artist => (Some(&self.artist), Page::Artist),
            Show::Album => (self.album.as_ref(), Page::Album),
            Show::Nothing => (None, Page::None),
        };
        let text = text.filter(|t| !t.trim().is_empty())?.clone();
        Some(Line {
            text,
            url: link.then(|| self.url(page)).flatten(),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Badge {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    pub url: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub name: Option<String>,
    pub status: Status,
    pub lines: [Option<Line>; 3],
    pub art: Option<String>,
    pub art_url: Option<String>,
    pub badge: Option<Badge>,
    pub times: Option<(i64, Option<i64>)>,
    pub buttons: Vec<(&'static str, String)>,
}

impl Card {
    pub fn new(p: &Presence, prefs: &Prefs) -> Self {
        let name = Some(
            Some(prefs.app_name.trim())
                .filter(|n| !n.is_empty())
                .unwrap_or(APP_NAME)
                .to_owned(),
        );
        if prefs.hide_details {
            return Self {
                name,
                status: Status::Name,
                ..Default::default()
            };
        }

        let art = p.art.clone().filter(|u| prefs.art && u.len() <= 256);
        let lines = [
            p.line(prefs.lines[0], prefs.links[0]),
            p.line(prefs.lines[1], prefs.links[1]),
            art.as_ref().and_then(|_| p.line(prefs.lines[2], false)),
        ];

        let status = match prefs.status {
            Status::Line1 if lines[0].is_none() => Status::Name,
            Status::Line2 if lines[1].is_none() => Status::Name,
            s => s,
        };
        let art_url = art
            .as_ref()
            .filter(|_| prefs.art_link)
            .and_then(|_| p.url(Page::Album).or_else(|| p.url(Page::Song)));
        let badge = match prefs.badge {
            BadgeShows::Nothing => None,
            BadgeShows::Artist => p.artist_pic.clone(),
            BadgeShows::AppIcon => Some(Badge {
                name: name.clone().unwrap_or_else(|| APP_NAME.to_owned()),
                url: ICON.to_owned(),
            }),
        }
        .filter(|b| art.is_some() && b.url.len() <= 256);
        let mut buttons: Vec<(&'static str, String)> = Vec::new();
        for page in prefs.buttons.into_iter().filter(|_| prefs.show_buttons) {
            if let Some(url) = p.url(page).filter(|u| buttons.iter().all(|(_, b)| b != u)) {
                buttons.push((page.button(), url));
            }
        }
        Self {
            name,
            status,
            lines,
            badge,
            art,
            art_url,
            times: (prefs.progress && !p.paused).then_some((p.start_ms, p.end_ms)),
            buttons,
        }
    }

    pub fn name(&self) -> &str {
        self.name.as_deref().unwrap_or(APP_NAME)
    }

    pub fn same(&self, other: &Self) -> bool {
        let Self {
            name,
            status,
            lines,
            art,
            art_url,
            badge,
            times,
            buttons,
        } = self;
        let near = |a: i64, b: i64| (a - b).abs() < 2000;
        let near_end = |a: Option<i64>, b: Option<i64>| match (a, b) {
            (Some(a), Some(b)) => near(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        let times = match (*times, other.times) {
            (Some((a, x)), Some((b, y))) => near(a, b) && near_end(x, y),
            (a, b) => a.is_none() && b.is_none(),
        };
        times
            && *name == other.name
            && *status == other.status
            && *lines == other.lines
            && *art == other.art
            && *art_url == other.art_url
            && *badge == other.badge
            && *buttons == other.buttons
    }

    pub fn status_text(&self) -> &str {
        let line = |i: usize| self.lines[i].as_ref().map(|l| l.text.as_str());
        match self.status {
            Status::Name => None,
            Status::Line1 => line(0),
            Status::Line2 => line(1),
        }
        .unwrap_or(self.name())
    }

    pub fn member_text(&self) -> String {
        let other = match self.status {
            Status::Name => None,
            Status::Line1 => self.lines[1].as_ref(),
            Status::Line2 => self.lines[0].as_ref(),
        };
        match other {
            Some(l) => format!("{} - {}", self.status_text(), l.text),
            None => self.status_text().to_owned(),
        }
    }
}

pub struct Discord {
    tx: Sender<Option<Card>>,
}

impl Discord {
    pub fn spawn() -> Option<Self> {
        let id = std::env::var("YTM_DISCORD_ID")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| CLIENT_ID.to_owned());
        let (tx, rx) = crossbeam_channel::unbounded();
        std::thread::Builder::new()
            .name("discord".into())
            .spawn(move || run(&id, rx))
            .ok()?;
        Some(Self { tx })
    }

    pub fn set(&self, card: Option<Card>) {
        let _ = self.tx.send(card);
    }
}

fn run(id: &str, rx: Receiver<Option<Card>>) {
    let mut client: Option<DiscordIpcClient> = None;
    let mut want: Option<Card> = None;
    let mut dirty = false;
    let mut next_try = Instant::now();
    loop {
        match rx.recv_timeout(RETRY) {
            Ok(p) => {
                std::thread::sleep(Duration::from_millis(400));
                want = rx.try_iter().last().unwrap_or(p);
                dirty = true;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if !dirty {
            continue;
        }
        if client.is_none() {
            if Instant::now() < next_try {
                continue;
            }
            let mut c = DiscordIpcClient::new(id);
            match c.connect() {
                Ok(()) => {
                    log::info!("discord: connected");
                    client = Some(c);
                }
                Err(_) => {
                    next_try = Instant::now() + RETRY;
                    continue;
                }
            }
        }
        let c = client.as_mut().expect("connected above");
        let res = match &want {
            Some(card) => c.set_activity(activity(card)),
            None => c.clear_activity(),
        };

        let res = res.and_then(|()| c.recv());
        match res {
            Ok((_, reply)) => {
                if reply["evt"] == "ERROR" {
                    log::warn!("discord rejected activity: {}", reply["data"]);
                } else {
                    log::debug!("discord: activity set: {}", reply["data"]);
                }
                dirty = false;
            }
            Err(e) => {
                log::warn!("discord: {e}; reconnecting");
                let _ = c.close();
                client = None;
                next_try = Instant::now() + RETRY;
            }
        }
    }
    if let Some(mut c) = client {
        let _ = c.close();
    }
}

fn activity(c: &Card) -> Activity<'_> {
    let mut a = Activity::new()
        .activity_type(ActivityType::Listening)
        .status_display_type(match c.status {
            Status::Name => StatusDisplayType::Name,
            Status::Line1 => StatusDisplayType::Details,
            Status::Line2 => StatusDisplayType::State,
        });
    if let Some(name) = &c.name {
        a = a.name(field(name));
    }
    if let Some(l) = &c.lines[0] {
        a = a.details(field(&l.text));
        if let Some(u) = &l.url {
            a = a.details_url(u.as_str());
        }
    }
    if let Some(l) = &c.lines[1] {
        a = a.state(field(&l.text));
        if let Some(u) = &l.url {
            a = a.state_url(u.as_str());
        }
    }
    let fallback = (c.art.is_none()).then(|| c.name().to_owned());
    if let Some(name) = &fallback {
        a = a.assets(Assets::new().large_image(ICON).large_text(field(name)));
    }
    if let Some(art) = &c.art {
        let mut assets = Assets::new().large_image(art.as_str());
        if let Some(l) = &c.lines[2] {
            assets = assets.large_text(field(&l.text));
        }
        if let Some(u) = &c.art_url {
            assets = assets.large_url(u.as_str());
        }
        if let Some(b) = &c.badge {
            assets = assets
                .small_image(b.url.as_str())
                .small_text(field(&b.name));
        }
        a = a.assets(assets);
    }
    if let Some((start, end)) = c.times {
        let mut ts = Timestamps::new().start(start);
        if let Some(end) = end {
            ts = ts.end(end);
        }
        a = a.timestamps(ts);
    }
    a.buttons(
        c.buttons
            .iter()
            .map(|(label, url)| Button::new(*label, url.as_str()))
            .collect(),
    )
}

fn field(s: &str) -> String {
    let mut out: String = s.chars().take(128).collect();
    while out.chars().count() < 2 {
        out.push('\u{2800}');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song() -> Presence {
        Presence {
            video_id: "v1".into(),
            title: "Believer".into(),
            artist: "Imagine Dragons".into(),
            artist_id: Some("UC1".into()),
            album: Some("Evolve".into()),
            album_id: None,
            art: Some("https://img/1".into()),
            artist_pic: Some(Badge {
                name: "Imagine Dragons".into(),
                url: "https://img/a".into(),
            }),
            start_ms: 1000,
            end_ms: Some(200_000),
            paused: false,
        }
    }

    const SONG_URL: &str = "https://music.youtube.com/watch?v=v1";
    const ARTIST_URL: &str = "https://music.youtube.com/channel/UC1";

    #[test]
    fn defaults_keep_the_old_card() {
        let c = Card::new(&song(), &Prefs::default());
        assert_eq!(
            c.lines[0],
            Some(Line {
                text: "Believer".into(),
                url: Some(SONG_URL.into())
            })
        );
        assert_eq!(
            c.lines[1],
            Some(Line {
                text: "Imagine Dragons".into(),
                url: None
            })
        );
        assert_eq!(c.lines[2].as_ref().map(|l| l.text.as_str()), Some("Evolve"));
        assert_eq!(c.times, Some((1000, Some(200_000))));
        let listen = crate::tr!("discord-listen-on-youtube");
        assert_eq!(c.buttons, vec![(listen, SONG_URL.to_owned())]);
        assert_eq!(c.status_text(), "Believer");
        assert_eq!(c.member_text(), "Believer - Imagine Dragons");
        assert_eq!(c.name(), APP_NAME);
    }

    #[test]
    fn hidden_details_leave_only_the_name() {
        let prefs = Prefs {
            hide_details: true,
            app_name: " Music ".into(),
            ..Prefs::default()
        };
        let c = Card::new(&song(), &prefs);
        assert_eq!(
            c,
            Card {
                name: Some("Music".into()),
                status: Status::Name,
                ..Default::default()
            }
        );
        assert_eq!(c.status_text(), "Music");
    }

    #[test]
    fn line_three_and_badge_need_the_art() {
        let prefs = Prefs {
            art: false,
            badge: BadgeShows::Artist,
            ..Prefs::default()
        };
        let c = Card::new(&song(), &prefs);
        assert!(c.lines[2].is_none() && c.badge.is_none() && c.art.is_none());
    }

    #[test]
    fn badge_is_the_artists_picture() {
        let prefs = Prefs {
            badge: BadgeShows::Artist,
            ..Prefs::default()
        };
        let c = Card::new(&song(), &prefs);
        let a = serde_json::to_value(activity(&c)).unwrap();
        assert_eq!(a["assets"]["small_image"], "https://img/a");
        assert_eq!(a["assets"]["small_text"], "Imagine Dragons");

        let c = Card::new(
            &Presence {
                artist_pic: None,
                ..song()
            },
            &prefs,
        );
        let a = serde_json::to_value(activity(&c)).unwrap();
        assert!(
            a["assets"]["small_image"].is_null() && a["assets"]["large_image"] == "https://img/1"
        );
    }

    #[test]
    fn the_activity_always_carries_the_app_name() {
        let a = serde_json::to_value(activity(&Card::new(&song(), &Prefs::default()))).unwrap();
        assert_eq!(a["name"], APP_NAME);
        let custom = Prefs {
            app_name: "Mine".into(),
            ..Prefs::default()
        };
        let a = serde_json::to_value(activity(&Card::new(&song(), &custom))).unwrap();
        assert_eq!(a["name"], "Mine");
    }

    #[test]
    fn app_icon_badge_uses_a_public_url_and_the_app_name() {
        assert!(ICON.starts_with("https://") && !ICON.contains("://localhost"));
        assert_eq!(APP_NAME, "Joker Tool");
        let prefs = Prefs {
            badge: BadgeShows::AppIcon,
            ..Prefs::default()
        };
        let a = serde_json::to_value(activity(&Card::new(&song(), &prefs))).unwrap();
        assert_eq!(a["assets"]["small_image"], ICON);
        assert_eq!(a["assets"]["small_text"], APP_NAME);
        let saved = serde_json::to_string(&BadgeShows::AppIcon).unwrap();
        assert_eq!(saved, "\"app_icon\"");
    }

    #[test]
    fn card_without_art_shows_the_app_icon() {
        let prefs = Prefs {
            art: false,
            ..Prefs::default()
        };
        let a = serde_json::to_value(activity(&Card::new(&song(), &prefs))).unwrap();
        assert_eq!(a["assets"]["large_image"], ICON);
    }

    #[test]
    fn badge_switch_saved_before_it_had_choices_still_loads() {
        let p: Prefs = serde_json::from_str(r#"{"badge":true}"#).unwrap();
        assert_eq!(p.badge, BadgeShows::Nothing);
        let p: Prefs = serde_json::from_str(r#"{"badge":false,"when_paused":true}"#).unwrap();
        assert_eq!((p.badge, p.when_paused), (BadgeShows::Nothing, true));
        let p: Prefs = serde_json::from_str(
            &serde_json::to_string(&Prefs {
                badge: BadgeShows::Artist,
                ..Prefs::default()
            })
            .unwrap(),
        )
        .unwrap();
        assert_eq!(p.badge, BadgeShows::Artist);
    }

    #[test]
    fn button_goes_out_within_discords_limits() {
        let a = serde_json::to_value(activity(&Card::new(&song(), &Prefs::default()))).unwrap();
        let listen = crate::tr!("discord-listen-on-youtube");
        assert_eq!(
            a["buttons"],
            serde_json::json!([{ "label": listen, "url": SONG_URL }])
        );
        for page in Page::ALL {
            assert!(page.button().chars().count() <= 32, "{page:?}");
        }

        let c = Card::new(
            &song(),
            &Prefs {
                show_buttons: false,
                ..Prefs::default()
            },
        );
        assert!(c.buttons.is_empty());
        assert!(serde_json::to_value(activity(&c)).unwrap()["buttons"].is_null());
    }

    #[test]
    fn same_card_allows_clock_drift_not_seeks_or_edits() {
        let prefs = Prefs::default();
        let c = Card::new(&song(), &prefs);
        let at = |start_ms: i64| {
            Card::new(
                &Presence {
                    start_ms,
                    end_ms: song().end_ms.map(|e| e + start_ms - song().start_ms),
                    ..song()
                },
                &prefs,
            )
        };
        assert!(c.same(&at(song().start_ms + 150)));
        assert!(!c.same(&at(song().start_ms + 5_000)));
        assert!(!c.same(&Card::new(
            &song(),
            &Prefs {
                app_name: "Mine".into(),
                ..Prefs::default()
            }
        )));

        let paused = |start_ms: i64| {
            Card::new(
                &Presence {
                    paused: true,
                    start_ms,
                    ..song()
                },
                &prefs,
            )
        };
        assert!(paused(0).same(&paused(60_000)));
    }

    #[test]
    fn paused_drops_the_progress_bar() {
        let c = Card::new(
            &Presence {
                paused: true,
                ..song()
            },
            &Prefs::default(),
        );
        assert_eq!(c.times, None);
        assert!(Card::new(&song(), &Prefs::default()).times.is_some());
    }

    #[test]
    fn links_and_buttons_skip_missing_pages() {
        let prefs = Prefs {
            lines: [Show::Album, Show::Artist, Show::Title],
            links: [true, true],
            art_link: true,
            buttons: [Page::Album, Page::Artist],
            ..Prefs::default()
        };
        let c = Card::new(&song(), &prefs);

        assert_eq!(c.lines[0].as_ref().and_then(|l| l.url.clone()), None);
        assert_eq!(
            c.lines[1].as_ref().and_then(|l| l.url.as_deref()),
            Some(ARTIST_URL)
        );
        assert_eq!(c.art_url.as_deref(), Some(SONG_URL));
        let view = crate::tr!("discord-view-artist");
        assert_eq!(c.buttons, vec![(view, ARTIST_URL.to_owned())]);
    }

    #[test]
    fn same_button_twice_shows_once() {
        let prefs = Prefs {
            buttons: [Page::Song, Page::Song],
            ..Prefs::default()
        };
        assert_eq!(Card::new(&song(), &prefs).buttons.len(), 1);
    }

    #[test]
    fn empty_status_line_falls_back_to_the_name() {
        let prefs = Prefs {
            lines: [Show::Nothing, Show::Artist, Show::Album],
            ..Prefs::default()
        };
        let c = Card::new(&song(), &prefs);
        assert_eq!((c.status, c.status_text()), (Status::Name, APP_NAME));
    }

    #[test]
    fn prefs_saved_before_a_field_existed_still_load() {
        let p: Prefs = serde_json::from_str(r#"{"when_paused":true}"#).unwrap();
        assert_eq!(
            p,
            Prefs {
                when_paused: true,
                ..Prefs::default()
            }
        );
    }
}
