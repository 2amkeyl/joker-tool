use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use crossbeam_channel::Sender;
use tokio::runtime::Runtime;

use crate::art::Art;
use crate::audio::{AudioCmd, AudioHandle};
use crate::innertube::Want;
use crate::link::Link;
use crate::lyrics::{self, LyricsSet};
use crate::model::{self, Card, Target, Thumb, Track, sized};
use crate::stream::{self, Shared};
use crate::{innertube, ytdlp, ytm, ytmapi};

#[allow(clippy::large_enum_variant)]
pub enum Req {
    Home(Option<String>),
    HomeMore(String),
    Explore(Vec<String>),

    Mood(String),
    Search(String),

    SearchMore {
        query: String,
        scope: ytm::Scope,
        section: SearchSection,
        token: String,
    },

    Suggest {
        query: String,
        round: u64,
    },

    Link {
        link: Link,
        to: LinkUse,
    },

    Album {
        id: String,
        load: u64,
    },
    Artist(String),

    Playlist {
        id: String,
        load: u64,
        stream: bool,
    },

    Lyrics(Track),

    Segments {
        video_id: String,
    },

    ArtistPicture {
        id: String,
        name: String,
    },

    LyricsExtras {
        video_id: String,
        source: String,
        lines: Vec<String>,
        lang: Option<String>,
        target: String,
    },

    Art {
        key: String,
        url: Option<String>,
    },

    PlayCollection {
        target: Target,
    },

    Play {
        video_id: String,
        generation: u64,
        at: std::time::Duration,
        report: bool,
        song_of: Option<Track>,
        song: Option<Track>,
    },

    Canvas(Track),

    Prefetch {
        video_id: String,
        song_of: Option<Track>,
    },

    StageNext {
        video_id: String,
        after: u64,
        generation: u64,
        song_of: Option<Track>,
        fallback_duration_ms: u64,
    },

    GaplessStarted {
        video_id: String,
        generation: u64,
    },

    Radio {
        seed: String,
        song_of: Option<Track>,
        ask: u64,
    },

    Reachable,
}

impl Req {
    fn name(&self) -> &'static str {
        match self {
            Req::Home(_) | Req::HomeMore(_) => crate::tr!("settings-home"),
            Req::Explore(_) => crate::tr!("nav-explore"),
            Req::Mood(_) => crate::tr!("nav-mood-genres"),
            Req::Search(_) | Req::SearchMore { .. } => crate::tr!("settings-search"),
            Req::Suggest { .. } => crate::tr!("settings-search"),
            Req::Album { .. } => crate::tr!("ui-album"),
            Req::Artist(_) => crate::tr!("ui-artist"),
            Req::Playlist { .. } => crate::tr!("ui-playlist"),
            Req::Lyrics(_) => crate::tr!("settings-lyrics"),
            Req::Segments { .. } => "SponsorBlock",
            Req::ArtistPicture { .. } => crate::tr!("discord-artist-photo"),
            Req::LyricsExtras { .. } => crate::tr!("settings-translation"),
            Req::Art { .. } => crate::tr!("ui-album"),
            Req::Link { .. } => crate::tr!("link-open"),
            Req::PlayCollection { .. } => crate::tr!("settings-playback"),
            Req::Play { .. } => crate::tr!("settings-playback"),
            Req::Prefetch { .. } | Req::StageNext { .. } | Req::GaplessStarted { .. } => {
                crate::tr!("settings-playback")
            }
            Req::Canvas(_) => crate::tr!("settings-animated-covers"),
            Req::Radio { .. } => crate::tr!("ui-radio"),
            Req::Reachable => crate::tr!("settings-network"),
        }
    }

    fn quiet(&self) -> bool {
        matches!(
            self,
            Req::Suggest { .. }
                | Req::Art { .. }
                | Req::Prefetch { .. }
                | Req::StageNext { .. }
                | Req::GaplessStarted { .. }
                | Req::Radio { .. }
                | Req::HomeMore(_)
                | Req::Lyrics(_)
                | Req::Segments { .. }
                | Req::ArtistPicture { .. }
                | Req::LyricsExtras { .. }
                | Req::Reachable
        )
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum LinkUse {
    Open,

    Queue,

    Preview,
}

pub enum LinkTo {
    Page(Target),
    Song(Track),

    InList(Target, Vec<Track>, usize),
}

pub struct Explore {
    pub new_albums: Vec<Card>,
    pub moods: Vec<ytm::MoodGroup>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SearchSection {
    Songs,
}

pub struct SearchResults {
    pub query: String,

    pub scope: ytm::Scope,
    pub tracks: Vec<Track>,

    pub tracks_more: Option<String>,

    pub tracks_more_loading: bool,

    pub albums: Vec<Card>,
    pub artists: Vec<Card>,
    pub playlists: Vec<Card>,

    pub community: Vec<Card>,
}

pub struct Collection {
    pub id: String,
    pub is_album: bool,

    pub save_id: Option<String>,
    pub title: String,
    pub subtitle: String,

    pub artists: Vec<model::Link>,
    pub description: Option<String>,
    pub thumbs: Vec<Thumb>,
    pub tracks: Vec<Track>,

    pub set_ids: Vec<Option<String>>,

    pub count: Option<u64>,

    pub owned: bool,

    pub sorts: Vec<PlaylistSort>,
}

pub struct PlaylistSort {
    pub name: String,

    pub on: bool,

    pub manual: bool,

    pub actions: serde_json::Value,
}

impl Collection {
    pub fn item_count(&self, count: u64) -> String {
        crate::tr!("status-songs", count = count)
    }

    pub fn byline(&self) -> String {
        match self.count {
            Some(n) if self.subtitle.is_empty() => self.item_count(n),
            Some(n) => format!("{} • {}", self.subtitle, self.item_count(n)),
            None => self.subtitle.clone(),
        }
    }

    pub fn remove_rows(&mut self, rows: &[usize]) {
        for &i in rows.iter().rev() {
            if i < self.tracks.len() {
                self.tracks.remove(i);
                if i < self.set_ids.len() {
                    self.set_ids.remove(i);
                }
                self.count = self.count.map(|n| n.saturating_sub(1));
            }
        }
    }
}

pub struct ArtistPage {
    pub id: String,
    pub name: String,
    pub banner: Vec<Thumb>,
    pub subscribers: Option<u64>,

    pub description: Option<String>,
    pub top: Vec<Track>,

    pub top_playlist: Option<String>,
    pub albums: Vec<Card>,
    pub videos: Vec<Card>,

    pub library: Vec<Card>,
    pub playlists: Vec<Card>,
    pub similar: Vec<Card>,
}

pub struct Library {
    pub playlists: Vec<Card>,
    pub albums: Vec<Card>,

    pub artists: Vec<Card>,

    pub playlists_failed: bool,
    pub albums_failed: bool,
    pub artists_failed: bool,
}

pub enum Resp {
    Home(ytm::HomePage),
    HomeMore(ytm::HomePage),
    Explore(Explore),
    Mood(ytm::MoodPage),
    Search(SearchResults),

    SearchMore {
        query: String,
        scope: ytm::Scope,
        section: SearchSection,
        token: String,
        tracks: Vec<Track>,
        continuation: Option<String>,
    },

    Canvas {
        video_id: String,
        clip: Option<String>,
    },
    Suggest {
        query: String,
        round: u64,
        terms: Vec<ytm::Suggestion>,
        hits: Vec<Card>,
    },

    Collection {
        load: u64,
        c: Collection,
        more: bool,
    },

    CollectionMore {
        id: String,
        load: u64,
        tracks: Vec<Track>,
        set_ids: Vec<Option<String>>,
        more: bool,
        failed: bool,
    },
    Artist(ArtistPage),

    Lyrics {
        video_id: String,
        lyrics: LyricsSet,
    },

    Segments {
        video_id: String,
        segments: Vec<crate::sponsorblock::Segment>,
    },

    ArtistPicture {
        id: String,
        pic: Option<crate::discord::Badge>,
    },

    LyricsExtras {
        video_id: String,
        source: String,
        target: String,
        extras: crate::translate::Extras,
    },

    Art {
        key: String,
        art: Option<Art>,
    },

    Link {
        link: Link,
        to: LinkUse,
        found: Result<LinkTo, String>,
    },

    PlayQueue {
        target: Target,
        title: String,
        tracks: Vec<Track>,
    },

    PlayError {
        generation: u64,
        msg: String,
        offer_backup_at: Option<std::time::Duration>,
    },

    PlayingAs {
        generation: u64,
        listed: String,
        song: Option<Track>,
    },

    StagedSong {
        generation: u64,
        listed: String,
        song: Track,
    },

    Radio {
        seed: String,
        tracks: Vec<Track>,
        ask: u64,
    },

    RadioFailed {
        ask: u64,
    },

    Error(String),

    Offline,

    Reachable(bool),
}

impl Resp {
    fn is_account_scoped(&self) -> bool {
        matches!(
            self,
            Resp::Home(_)
                | Resp::HomeMore(_)
                | Resp::Suggest { .. }
                | Resp::SearchMore { .. }
                | Resp::Artist(_)
                | Resp::Link { .. }
        )
    }

    fn ended(id: String, load: u64) -> Self {
        Resp::CollectionMore {
            id,
            load,
            tracks: Vec::new(),
            set_ids: Vec::new(),
            more: false,
            failed: true,
        }
    }
}

type StreamSlot = Arc<std::sync::Mutex<Option<(String, Arc<Shared>)>>>;

type StagedSlot = Arc<std::sync::Mutex<Option<(u64, String, Arc<Shared>)>>>;
type SongCell = Arc<tokio::sync::OnceCell<Option<Track>>>;

struct EarlyVideo(Option<tokio::task::JoinHandle<anyhow::Result<Arc<Shared>>>>);

impl Drop for EarlyVideo {
    fn drop(&mut self) {
        if let Some(open) = self.0.take()
            && let Ok(rt) = tokio::runtime::Handle::try_current()
        {
            rt.spawn(async move {
                if let Ok(Ok(s)) = open.await {
                    s.cancel();
                }
            });
        }
    }
}

const PLAY_SONG_WAIT: std::time::Duration = std::time::Duration::from_millis(2500);

const EARLY_VIDEO_AFTER: std::time::Duration = std::time::Duration::from_millis(200);

const PREFETCH_SONG_WAIT: std::time::Duration = std::time::Duration::from_secs(20);

#[derive(Clone)]
pub struct Backend {
    rt: Arc<Runtime>,
    api: Arc<ytmapi::Api>,
    tx: Sender<Resp>,
    audio: AudioHandle,
    wake: Arc<dyn Fn() + Send + Sync>,
    data_dir: PathBuf,
    lyrics: Arc<lyrics::Client>,
    translate: Arc<crate::translate::Client>,

    prefetched: StreamSlot,

    staged: StagedSlot,

    current: StreamSlot,

    backup_stream: Arc<std::sync::atomic::AtomicBool>,

    clean: Arc<std::sync::atomic::AtomicBool>,

    visionos_hls: Arc<std::sync::atomic::AtomicBool>,

    songs: Arc<std::sync::Mutex<std::collections::HashMap<String, SongCell>>>,
}

impl Backend {
    pub fn new(
        storage: PathBuf,
        tx: Sender<Resp>,
        audio: AudioHandle,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> anyhow::Result<Self> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("net")
            .enable_all()
            .build()?;
        std::fs::create_dir_all(&storage)?;
        let data_dir = storage;
        let http = crate::proxy::http();
        let lyrics = Arc::new(lyrics::Client::new(http.clone(), &data_dir));
        let translate = Arc::new(crate::translate::Client::new(http, &data_dir));
        let api = Arc::new(ytmapi::Api::new(&data_dir));
        if crate::proxy::needs_relay()
            && let Err(e) = rt.block_on(crate::proxy::start_relay())
        {
            log::warn!("proxy relay: {e:#}");
        }
        let backend = Self {
            rt: Arc::new(rt),
            api,
            tx,
            audio,
            wake,
            prefetched: Default::default(),
            staged: Default::default(),
            current: Default::default(),
            data_dir,
            lyrics,
            translate,
            backup_stream: Default::default(),
            clean: Default::default(),
            visionos_hls: Default::default(),
            songs: Default::default(),
        };
        Ok(backend)
    }

    pub fn api(&self) -> Arc<ytmapi::Api> {
        self.api.clone()
    }

    pub fn http(&self) -> reqwest::Client {
        crate::proxy::http()
    }

    pub fn spawn<F: Future<Output = ()> + Send + 'static>(&self, f: F) {
        self.rt.spawn(f);
    }

    pub fn wake(&self) {
        (self.wake)()
    }

    pub fn request(&self, req: Req) {
        let (what, quiet) = (req.name(), req.quiet());
        let play_gen = match &req {
            Req::Play { generation, .. } => Some(*generation),
            _ => None,
        };
        let collection = match &req {
            Req::Album { id, load } | Req::Playlist { id, load, .. } => Some((id.clone(), *load)),
            _ => None,
        };

        let search_more = match &req {
            Req::SearchMore {
                query,
                scope,
                section,
                token,
            } => Some((query.clone(), *scope, *section, token.clone())),
            _ => None,
        };

        let radio_ask = match &req {
            Req::Radio { ask, .. } => Some(*ask),
            _ => None,
        };

        let this = self.clone();
        let t0 = std::time::Instant::now();
        let epoch = self.api.epoch();
        let task = self.rt.spawn(async move {
            let r = this.handle(req).await;
            log::debug!("{what}: done in {:?}", t0.elapsed());
            r
        });
        let this = self.clone();
        self.rt.spawn(async move {
            let resp = match task.await {
                Ok(resp) => resp,
                Err(e) if e.is_panic() => {
                    log::error!("{what}: request panicked");
                    match play_gen {
                        Some(generation) => Some(Resp::PlayError {
                            generation,
                            msg: crate::tr!("backend-unexpected-reply").to_owned(),
                            offer_backup_at: None,
                        }),
                        None => (!quiet).then(|| {
                            Resp::Error(crate::tr!(
                                "backend-error",
                                operation = what,
                                error = crate::tr!("backend-unexpected-reply")
                            ))
                        }),
                    }
                }
                Err(_) => None,
            };

            if let Some((id, load)) = collection
                && !matches!(
                    resp,
                    Some(Resp::Collection { .. } | Resp::CollectionMore { .. })
                )
            {
                let _ = this.tx.send(Resp::ended(id, load));
            }

            let resp = resp.filter(|r| {
                let stale = this.api.epoch() != epoch && r.is_account_scoped();
                if stale {
                    log::debug!("{what}: answer for the previous account or channel dropped");
                }
                !stale
            });

            if let Some((query, scope, section, token)) = search_more
                && !matches!(resp, Some(Resp::SearchMore { .. }))
            {
                let _ = this.tx.send(Resp::SearchMore {
                    query,
                    scope,
                    section,
                    token,
                    tracks: Vec::new(),
                    continuation: None,
                });
            }
            let radio_failed = radio_ask.filter(|_| !matches!(resp, Some(Resp::Radio { .. })));
            if let Some(resp) = resp {
                let _ = this.tx.send(resp);
                this.wake();
            }
            if let Some(ask) = radio_failed {
                let _ = this.tx.send(Resp::RadioFailed { ask });
                this.wake();
            }
        });
    }

    async fn radio(&self, from: &str) -> anyhow::Result<Vec<Track>> {
        let mut tracks = ytm::radio(&self.api, from, false, 50).await?;
        tracks.retain(|t| t.id != from);
        Ok(tracks)
    }

    async fn tracks_of(&self, target: &Target, me: bool) -> anyhow::Result<(String, Vec<Track>)> {
        let api = &self.api;
        Ok(match target {
            Target::Album(id) => ytm::album(api, id).await.map(|c| (c.title, c.tracks))?,
            Target::Playlist(id) => ytm::playlist(api, id, me, None)
                .await
                .map(|c| (c.title, c.tracks))?,
            Target::Artist(id) => ytm::artist(api, id, false).await.map(|a| (a.name, a.top))?,
            Target::Song(t) => (t.title.clone(), vec![t.clone()]),
        })
    }

    async fn follow(&self, link: &Link, to: LinkUse, me: bool) -> anyhow::Result<Option<LinkTo>> {
        let api = &self.api;
        match link {
            Link::Song { id, list } => {
                if let Some(list) = list.as_ref().filter(|_| to == LinkUse::Open) {
                    let target = match crate::link::playlist(list) {
                        Link::Resolve(url) => ytm::resolve(api, &url).await.ok().flatten(),
                        Link::Page(target) => Some(target),
                        _ => None,
                    };

                    if let Some(target) = target
                        && let Ok((_, tracks)) = self.tracks_of(&target, me).await
                        && let Some(i) = tracks.iter().position(|t| t.id == *id)
                    {
                        return Ok(Some(LinkTo::InList(target, tracks, i)));
                    }
                }
                Ok(ytm::song(api, id, me).await?.map(LinkTo::Song))
            }
            Link::Resolve(url) => Ok(ytm::resolve(api, url).await?.map(LinkTo::Page)),
            Link::Page(_) => Ok(None),
        }
    }

    async fn handle(&self, req: Req) -> Option<Resp> {
        let api = &*self.api;

        let me = false;
        let (what, quiet) = (req.name(), req.quiet());
        let res: anyhow::Result<Option<Resp>> = async {
            Ok(Some(match req {
                Req::Home(params) => Resp::Home(ytm::home(api, params.as_deref(), me).await?),
                Req::HomeMore(token) => Resp::HomeMore(ytm::home_more(api, &token, me).await?),
                Req::Explore(preferred_artists) => self.explore(&preferred_artists, me).await?,
                Req::Mood(params) => Resp::Mood(ytm::mood(api, &params, me).await?),
                Req::Search(query) => self.search(query, me).await?,
                Req::SearchMore {
                    query,
                    scope,
                    section,
                    token,
                } => {
                    let page = ytm::search_more(api, &token, me).await?;
                    Resp::SearchMore {
                        query,
                        scope,
                        section,
                        token,
                        tracks: page.tracks,
                        continuation: page.continuation,
                    }
                }
                Req::Suggest { query, round } => {
                    let (terms, hits) = ytm::suggestions(api, &query, me).await?;
                    Resp::Suggest {
                        query,
                        round,
                        terms: terms.into_iter().take(8).collect(),
                        hits,
                    }
                }
                Req::Album { id, load } => Resp::Collection {
                    load,
                    c: ytm::album(api, &id).await?,
                    more: false,
                },
                Req::Playlist {
                    id,
                    load,
                    stream: false,
                } => Resp::Collection {
                    load,
                    c: ytm::playlist(api, &id, me, None).await?,
                    more: false,
                },
                Req::Playlist {
                    id,
                    load,
                    stream: true,
                } => self.stream_playlist(id, load, me).await?,
                Req::Artist(id) => Resp::Artist(ytm::artist(api, &id, me).await?),
                Req::Lyrics(track) => {
                    let video_id = track.id.clone();
                    Resp::Lyrics {
                        lyrics: self.lyrics_for(&track).await,
                        video_id,
                    }
                }
                Req::ArtistPicture { id, name } => {
                    let found = ytm::search_cards(api, &name, ytm::Filter::Artists, false).await?;
                    Resp::ArtistPicture {
                        pic: artist_pic(&found, &id, &name),
                        id,
                    }
                }
                Req::Segments { video_id } => {
                    let segments = crate::sponsorblock::segments(&self.http(), &video_id).await?;
                    Resp::Segments { video_id, segments }
                }
                Req::LyricsExtras {
                    video_id,
                    source,
                    lines,
                    lang,
                    target,
                } => {
                    let key = format!("{video_id}_{source}");
                    let Some(extras) = self
                        .translate
                        .extras(&key, &lines, lang.as_deref(), &target)
                        .await
                    else {
                        return Ok(None);
                    };
                    Resp::LyricsExtras {
                        video_id,
                        source,
                        target,
                        extras,
                    }
                }
                Req::Art { key, url } => {
                    let fetched = async {
                        let Some(url) = url else { return Ok(None) };

                        let url = model::sized(&url, 2 * crate::art::SIZE);
                        let bytes = self
                            .http()
                            .get(&url)
                            .send()
                            .await?
                            .error_for_status()?
                            .bytes()
                            .await?;
                        anyhow::Ok(Some(
                            tokio::task::spawn_blocking(move || crate::art::process(&bytes))
                                .await??,
                        ))
                    };
                    let art = match fetched.await {
                        Ok(art) => Ok(art),

                        Err(e) => {
                            let id = key.clone();
                            async {
                                let saved = tokio::task::spawn_blocking(move || {
                                    crate::legacy_media::cover(&id)
                                })
                                .await?
                                .ok_or(e)?;
                                anyhow::Ok(Some(
                                    tokio::task::spawn_blocking(move || {
                                        crate::art::process(&saved)
                                    })
                                    .await??,
                                ))
                            }
                            .await
                        }
                    };

                    let art = art.unwrap_or_else(|e| {
                        log::warn!("{what} failed: {e:#}");
                        None
                    });
                    Resp::Art { key, art }
                }
                Req::Link { link, to } => {
                    let found = match self.follow(&link, to, me).await {
                        Ok(Some(to)) => Ok(to),
                        Ok(None) => Err(crate::tr!("link-not-found").to_owned()),
                        Err(e) => {
                            log::warn!("{what} failed: {e:#}");
                            Err(if !unreachable(&e) {
                                crate::tr!("backend-error", operation = what, error = e.to_string())
                            } else if crate::proxy::in_use() {
                                crate::tr!("backend-offline-proxy").to_owned()
                            } else {
                                crate::tr!("backend-offline").to_owned()
                            })
                        }
                    };
                    Resp::Link { link, to, found }
                }
                Req::PlayCollection { target } => {
                    let (title, tracks) = self.tracks_of(&target, me).await?;
                    Resp::PlayQueue {
                        target,
                        title,
                        tracks,
                    }
                }
                Req::Play {
                    video_id,
                    generation,
                    at,
                    report,
                    song_of,
                    song,
                } => match self
                    .start_playback(&video_id, song_of.as_ref(), song, generation, at, report)
                    .await
                {
                    Ok(()) => return Ok(None),
                    Err(e) => {
                        log::warn!("play {video_id}: {e:#}");
                        let msg = if unreachable(&e) {
                            crate::tr!("backend-unreachable").to_owned()
                        } else {
                            format!("{e:#}")
                        };
                        Resp::PlayError {
                            generation,
                            msg,
                            offer_backup_at: None,
                        }
                    }
                },
                Req::Canvas(track) => Resp::Canvas {
                    clip: crate::canvas::find(&self.http(), &self.data_dir, &track).await,
                    video_id: track.id,
                },
                Req::Prefetch { video_id, song_of } => {
                    self.prefetch(video_id, song_of).await?;
                    return Ok(None);
                }
                Req::StageNext {
                    video_id,
                    after,
                    generation,
                    song_of,
                    fallback_duration_ms,
                } => {
                    self.stage_next(
                        &video_id,
                        after,
                        generation,
                        song_of.as_ref(),
                        fallback_duration_ms,
                    )
                    .await?;
                    return Ok(None);
                }
                Req::GaplessStarted {
                    video_id,
                    generation,
                } => {
                    self.gapless_started(video_id, generation);
                    return Ok(None);
                }
                Req::Radio { seed, song_of, ask } => {
                    let song = self
                        .song_version(&seed, song_of.as_ref(), PREFETCH_SONG_WAIT)
                        .await;
                    let from = song.as_ref().map_or(&seed, |s| &s.id);
                    let tracks = self.radio(from).await?;
                    log::info!("radio for {from}: {} songs", tracks.len());
                    Resp::Radio { seed, tracks, ask }
                }
                Req::Reachable => Resp::Reachable(ytmapi::reachable(&self.http()).await),
            }))
        }
        .await;
        res.unwrap_or_else(|e| {
            log::warn!("{what} failed: {e:#}");
            match unreachable(&e) {
                true => (!quiet).then_some(Resp::Offline),
                false => (!quiet).then(|| {
                    Resp::Error(crate::tr!(
                        "backend-error",
                        operation = what,
                        error = e.to_string()
                    ))
                }),
            }
        })
    }

    async fn explore(&self, preferred_artists: &[String], me: bool) -> anyhow::Result<Resp> {
        let api = &*self.api;
        let (new, moods) = tokio::join!(ytm::new_albums(api, me), ytm::moods(api, me));
        Ok(Resp::Explore(Explore {
            new_albums: preferred_new_albums(&new.unwrap_or_default(), preferred_artists),
            moods: moods.unwrap_or_default(),
        }))
    }

    async fn search(&self, query: String, me: bool) -> anyhow::Result<Resp> {
        let api = &*self.api;
        let (t, al, ar, pl, cm) = tokio::join!(
            ytm::search_songs_page(api, &query, me),
            ytm::search_cards(api, &query, ytm::Filter::Albums, me),
            ytm::search_cards(api, &query, ytm::Filter::Artists, me),
            ytm::search_cards(api, &query, ytm::Filter::Playlists, me),
            ytm::search_cards(api, &query, ytm::Filter::Community, me),
        );
        let t = t?;
        Ok(Resp::Search(SearchResults {
            tracks: t.tracks,
            tracks_more: t.continuation,
            tracks_more_loading: false,
            albums: al.unwrap_or_default(),
            artists: ar.unwrap_or_default(),
            playlists: pl.unwrap_or_default(),

            community: cm
                .unwrap_or_default()
                .into_iter()
                .filter(|c| matches!(c.target, Target::Playlist(_)))
                .collect(),
            query,
            scope: ytm::Scope::Everywhere,
        }))
    }

    async fn prefetch(&self, video_id: String, song_of: Option<Track>) -> anyhow::Result<()> {
        static LATEST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let ticket = LATEST.fetch_add(1, Ordering::Relaxed) + 1;
        let generation = self.audio.status.wanted_gen.load(Ordering::Relaxed);

        let video_id = match self
            .song_version(&video_id, song_of.as_ref(), PREFETCH_SONG_WAIT)
            .await
        {
            Some(song) => song.id,
            None => video_id,
        };
        let moot = || {
            self.audio.status.wanted_gen.load(Ordering::Relaxed) != generation
                || LATEST.load(Ordering::Relaxed) != ticket
                || self
                    .prefetched
                    .lock()
                    .unwrap()
                    .as_ref()
                    .is_some_and(|(id, _)| *id == video_id)
        };
        if moot() {
            return Ok(());
        }

        let backup_stream = self.backup_stream.load(Ordering::Relaxed);
        let playing = self
            .current
            .lock()
            .unwrap()
            .as_ref()
            .map(|(_, s)| s.clone());
        let (found, ()) = tokio::join!(self.find_stream(&video_id), async {
            if let Some(s) = playing {
                s.finished().await;
            }
        });
        if moot() {
            return Ok(());
        }
        let mut prefetched = self.prefetched.lock().unwrap();
        if self.backup_stream.load(Ordering::Relaxed) != backup_stream {
            return Ok(());
        }
        log::debug!("prefetch {video_id}");
        let shared = self.start_stream(&video_id, found?, true);
        if let Some((_, old)) = prefetched.replace((video_id, shared)) {
            old.cancel();
        }
        Ok(())
    }

    async fn lyrics_for(&self, t: &Track) -> LyricsSet {
        let saved = tokio::task::spawn_blocking({
            let id = t.id.clone();
            move || crate::legacy_media::saved_lyrics(&id)
        })
        .await
        .ok()
        .flatten();
        let (this, t) = (self.clone(), t.clone());
        let fresh = tokio::spawn(async move {
            if crate::legacy_media::lacks_plays(&t.id)
                && let Ok(Some(plays)) = ytm::song_plays(&this.api, &t).await
            {
                crate::legacy_media::set_plays(&t.id, plays);
            }
            let set = this.fetch_lyrics(&t).await;
            let keep = set.clone();
            let _ =
                tokio::task::spawn_blocking(move || crate::legacy_media::save_lyrics(&t.id, &keep))
                    .await;
            set
        });
        match saved {
            Some(saved)
                if saved.sources.iter().any(|lyrics| {
                    matches!(
                        lyrics.provider,
                        lyrics::Provider::UnisonSynced
                            | lyrics::Provider::UnisonPlain
                            | lyrics::Provider::YoutubePlain
                    )
                }) =>
            {
                saved
            }
            // Legacy cache entries only contain LRCLIB. Refresh them rather than
            // masking the newly integrated Unison and YouTube Music sources.
            _ => fresh.await.unwrap_or_default(),
        }
    }

    async fn fetch_lyrics(&self, t: &Track) -> LyricsSet {
        let artist = t.artist_line();
        let (bare_song, main_artist) = ytm::lyrics_names(t);
        let query = lyrics::Query {
            video_id: &t.id,
            song: &t.title,
            artist: &artist,
            album: t.album.as_ref().map(|a| a.name.as_str()),
            duration: match t.duration.or_else(|| crate::legacy_media::duration(&t.id)) {
                Some(d) => Some(d),
                None => self.stream_duration(&t.id).await,
            },
            bare_song: &bare_song,
            main_artist: &main_artist,
        };
        let mut set = self.lyrics.fetch(&query).await.unwrap_or_else(|error| {
            log::warn!("lyrics failed: {error:#}");
            LyricsSet::default()
        });
        let has_synced = set
            .sources
            .iter()
            .any(|source| source.sync != lyrics::Sync::None && lyrics::usable(source));
        // YouTube Music's own tab is plain text, so query it only when no usable
        // synchronized source is available and it is not already in the disk cache.
        if !has_synced
            && set.get(lyrics::Provider::YoutubePlain).is_none()
            && self.lyrics.begin_youtube_fallback(&t.id)
        {
            match tokio::time::timeout(
                std::time::Duration::from_secs(12),
                ytm::lyrics(&self.api, &t.id),
            )
            .await
            {
                Ok(Ok(Some(text))) => {
                    let lines = lyrics::parse_plain(&text);
                    if !lines.is_empty() {
                        set.sources.push(lyrics::Lyrics {
                            lines,
                            sync: lyrics::Sync::None,
                            provider: lyrics::Provider::YoutubePlain,
                            language: None,
                            songwriters: vec![],
                        });
                    }
                }
                Ok(Ok(None)) => {}
                Ok(Err(error)) => log::info!("YouTube Music lyrics: {error:#}"),
                Err(_) => log::info!("YouTube Music lyrics lookup timed out"),
            }
        }
        set.sources.sort_by_key(|source| {
            lyrics::Provider::ALL
                .iter()
                .position(|provider| *provider == source.provider)
        });
        if set.get(lyrics::Provider::YoutubePlain).is_some() {
            self.lyrics.store_cached(&t.id, &set);
        }
        if let Ok(fail) = std::env::var("YTM_LYRICS_FAIL") {
            set.sources.retain(|source| {
                !fail
                    .split(',')
                    .any(|key| key.trim() == source.provider.key())
            });
        }
        set
    }

    async fn stream_duration(&self, video_id: &str) -> Option<u32> {
        for _ in 0..150 {
            let ms = self
                .current
                .lock()
                .unwrap()
                .as_ref()
                .filter(|(id, _)| id == video_id)
                .map(|(_, s)| s.duration_ms);
            let ms = ms
                .filter(|ms| *ms > 0)
                .or_else(|| self.audio.status.duration().map(|d| d.as_millis() as u64));
            if let Some(ms) = ms.filter(|ms| *ms > 0) {
                return Some((ms / 1000) as u32);
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        log::info!("lyrics: no duration for {video_id}");
        None
    }

    async fn start_playback(
        &self,
        listed: &str,
        song_of: Option<&Track>,
        carried: Option<Track>,
        generation: u64,
        at: std::time::Duration,
        report: bool,
    ) -> anyhow::Result<()> {
        let t0 = std::time::Instant::now();

        let was_carried = carried.is_some();
        let mut early = EarlyVideo(None);
        let mut song = match carried {
            Some(song) => Some(song),
            None => {
                let lookup = self.song_version(listed, song_of, PLAY_SONG_WAIT);
                tokio::pin!(lookup);
                match tokio::time::timeout(EARLY_VIDEO_AFTER, &mut lookup).await {
                    Ok(song) => song,
                    Err(_) => {
                        let (this, id) = (self.clone(), listed.to_owned());
                        early.0 = Some(tokio::spawn(
                            async move { this.open_stream(&id, true).await },
                        ));
                        lookup.await
                    }
                }
            }
        };
        if self.audio.status.wanted_gen.load(Ordering::Relaxed) != generation {
            return Ok(());
        }
        let mut video_id = song.as_ref().map_or(listed, |s| s.id.as_str()).to_owned();

        let staged = self
            .staged
            .lock()
            .unwrap()
            .take_if(|(_, id, s)| *id == video_id && self.stream_usable(s))
            .map(|(_, _, s)| s);
        self.clear_staged();
        let prefetched = self.prefetched.lock().unwrap().take();
        let replay = self
            .current
            .lock()
            .unwrap()
            .take()
            .filter(|(id, s)| *id == video_id && s.is_complete())
            .map(|(_, s)| s);
        let ready = match prefetched {
            Some((id, s)) if id == video_id && self.stream_usable(&s) => Some(s),

            other if replay.is_some() => {
                *self.prefetched.lock().unwrap() = other;
                replay
            }

            other => {
                if let Some((_, s)) = other {
                    s.cancel();
                }
                None
            }
        };
        let ready = match (ready, staged) {
            (Some(r), Some(st)) => {
                if !Arc::ptr_eq(&r, &st) {
                    self.cancel_if_not_current(&st);
                }
                Some(r)
            }
            (r, st) => r.or(st),
        };
        let shared = match ready {
            Some(s) => {
                log::debug!("play {video_id} (gen {generation}): using buffered stream");
                s
            }
            None => {
                if self.audio.status.wanted_gen.load(Ordering::Relaxed) != generation {
                    return Ok(());
                }

                let opened = match early.0.take_if(|_| song.is_none()) {
                    Some(open) => {
                        log::debug!(
                            "play {video_id} (gen {generation}): stream opened during the song lookup"
                        );
                        open.await.map_err(anyhow::Error::from).flatten()
                    }
                    None => self.open_stream(&video_id, false).await,
                };
                match opened {
                    Ok(s) => s,

                    Err(e) if song.is_some() => {
                        log::warn!(
                            "{listed}'s song {video_id} won't play ({e:#}); playing the music video"
                        );
                        (song, video_id) = (None, listed.to_owned());

                        if was_carried {
                            let _ = self.tx.send(Resp::PlayingAs {
                                generation,
                                listed: listed.to_owned(),
                                song: None,
                            });
                        }
                        let opened = match early.0.take() {
                            Some(open) => open.await.ok().and_then(Result::ok),
                            None => None,
                        };
                        match opened {
                            Some(s) => s,
                            None => self.open_stream(listed, false).await?,
                        }
                    }
                    Err(e) => return Err(e),
                }
            }
        };

        let fallback = song
            .is_some()
            .then(|| (self.clone(), listed.to_owned(), report));
        if let Some(song) = song {
            log::info!(
                "play {listed} as its {} {video_id}",
                if song.has_video() {
                    "music video"
                } else {
                    "song"
                }
            );

            if !was_carried {
                let _ = self.tx.send(Resp::PlayingAs {
                    generation,
                    listed: listed.to_owned(),
                    song: Some(song),
                });
                (self.wake)();
            }
        }
        let video_id = video_id.as_str();
        *self.current.lock().unwrap() = Some((video_id.to_owned(), shared.clone()));
        log::debug!(
            "play {video_id} (gen {generation}): stream open in {:?}",
            t0.elapsed()
        );
        if self.audio.status.wanted_gen.load(Ordering::Relaxed) != generation {
            shared.cancel();
            return Ok(());
        }

        let audio = self.audio.clone();
        let tx = self.tx.clone();
        let wake = self.wake.clone();

        let seek = !at.is_zero();
        let shared2 = shared.clone();
        let open = move || -> anyhow::Result<crate::audio::TrackDecoder> {
            let mut d = stream::decoder(shared.clone(), seek)?;
            if seek {
                rodio::Source::try_seek(&mut d, at).map_err(|e| anyhow::anyhow!("seek: {e}"))?;
            }
            Ok(d)
        };
        tokio::task::spawn_blocking(move || match open() {
            Ok(decoder) => {
                log::debug!(
                    "play gen {generation}: decoder ready at {at:?} in {:?}",
                    t0.elapsed()
                );
                audio.send(AudioCmd::Start {
                    generation,
                    decoder,
                    shared: shared2,
                    at,
                });
            }
            Err(e) => match fallback {
                Some((this, listed, report)) => {
                    log::warn!("{listed}'s song won't start ({e}); playing the music video");
                    let _ = tx.send(Resp::PlayingAs {
                        generation,
                        listed: listed.clone(),
                        song: None,
                    });
                    this.request(Req::Play {
                        video_id: listed,
                        generation,
                        at,
                        report,
                        song_of: None,
                        song: None,
                    });
                    wake();
                }
                None => {
                    let (msg, offer_backup_at) = match shared2.failure() {
                        Some(failure) => (failure.reason, failure.offer_backup.then_some(at)),
                        None => (format!("decode: {e}"), None),
                    };
                    let _ = tx.send(Resp::PlayError {
                        generation,
                        msg,
                        offer_backup_at,
                    });
                    wake();
                }
            },
        });
        Ok(())
    }

    fn stream_usable(&self, s: &Arc<Shared>) -> bool {
        s.error().is_none()
            && !(self.visionos_hls.load(Ordering::Relaxed)
                && s.segments.is_none()
                && !s.is_complete())
    }

    fn cancel_if_not_current(&self, s: &Arc<Shared>) {
        if self
            .current
            .lock()
            .unwrap()
            .as_ref()
            .is_none_or(|(_, c)| !Arc::ptr_eq(c, s))
        {
            s.cancel();
        }
    }

    async fn stage_next(
        &self,
        listed: &str,
        after: u64,
        generation: u64,
        song_of: Option<&Track>,
        fallback_duration_ms: u64,
    ) -> anyhow::Result<()> {
        let still_staged = || {
            self.audio.status.wanted_gen.load(Ordering::Relaxed) == after
                && self.audio.status.staged_gen.load(Ordering::Acquire) == generation
        };
        if !still_staged() {
            return Ok(());
        }
        let mut song = self.song_version(listed, song_of, PREFETCH_SONG_WAIT).await;
        if !still_staged() {
            return Ok(());
        }
        let mut video_id = song.as_ref().map_or(listed, |s| s.id.as_str()).to_owned();
        let buffered = {
            let mut slot = self.prefetched.lock().unwrap();
            slot.as_ref()
                .is_some_and(|(id, s)| *id == video_id && self.stream_usable(s))
                .then(|| slot.take().unwrap().1)
        }
        .or_else(|| {
            self.current
                .lock()
                .unwrap()
                .as_ref()
                .filter(|(id, s)| *id == video_id && s.is_complete())
                .map(|(_, s)| s.clone())
        })
        .or_else(|| {
            self.staged
                .lock()
                .unwrap()
                .as_ref()
                .filter(|(_, id, s)| *id == video_id && self.stream_usable(s))
                .map(|(_, _, s)| s.clone())
        });
        let shared = match buffered {
            Some(s) => s,
            None => match self.open_stream(&video_id, false).await {
                Ok(s) => s,
                Err(e) if song.is_some() => {
                    log::warn!(
                        "stage: {listed}'s song {video_id} failed ({e:#}); falling back to music video"
                    );
                    (song, video_id) = (None, listed.to_owned());
                    self.open_stream(listed, false).await?
                }
                Err(e) => return Err(e),
            },
        };
        if !still_staged() {
            self.cancel_if_not_current(&shared);
            return Ok(());
        }
        if let Some(song) = song {
            let _ = self.tx.send(Resp::StagedSong {
                generation,
                listed: listed.to_owned(),
                song,
            });
            (self.wake)();
        }
        if let Some((_, _, old)) =
            self.staged
                .lock()
                .unwrap()
                .replace((generation, video_id, shared.clone()))
            && !Arc::ptr_eq(&old, &shared)
        {
            self.cancel_if_not_current(&old);
        }
        let (this, shared2) = (self.clone(), shared.clone());
        tokio::task::spawn_blocking(move || {
            let valid = || {
                this.audio.status.wanted_gen.load(Ordering::Relaxed) == after
                    && this.audio.status.staged_gen.load(Ordering::Acquire) == generation
            };
            let drop_if_stale = || {
                let mut slot = this.staged.lock().unwrap();
                if slot.as_ref().is_some_and(|(g, _, _)| *g == generation) {
                    slot.take();
                }
                drop(slot);
                this.cancel_if_not_current(&shared2);
            };
            match stream::decoder(shared, false) {
                Ok(decoder) => {
                    if !valid() {
                        drop_if_stale();
                        return;
                    }

                    let song_ms = Arc::new(std::sync::atomic::AtomicU64::new(0));
                    let tempo = Box::new(crate::audio::tempo::Tempo::new(
                        decoder,
                        this.audio.status.speed_arc(),
                        std::time::Duration::ZERO,
                        song_ms.clone(),
                    ));
                    shared2.warm_head(std::time::Duration::from_secs(1));
                    if valid() {
                        this.audio.send(AudioCmd::QueueNext {
                            after,
                            generation,
                            tempo,
                            song_ms,
                            shared: shared2,
                            fallback_duration_ms,
                        });
                    } else {
                        drop_if_stale();
                    }
                }
                Err(e) => {
                    log::debug!(
                        "stage gen {generation}: decoder failed ({e:#}); will fall back at end"
                    );
                    drop_if_stale();
                }
            }
        });
        Ok(())
    }

    fn gapless_started(&self, _video_id: String, generation: u64) {
        let promoted = {
            let mut slot = self.staged.lock().unwrap();
            slot.as_ref()
                .is_some_and(|(g, _, _)| *g == generation)
                .then(|| {
                    let (_, id, s) = slot.take().unwrap();
                    (id, s)
                })
        };
        if let Some(cur) = promoted {
            *self.current.lock().unwrap() = Some(cur);
        }
    }

    fn clear_staged(&self) {
        if let Some((_, _, old)) = self.staged.lock().unwrap().take() {
            self.cancel_if_not_current(&old);
        }
    }

    async fn song_version(
        &self,
        listed: &str,
        song_of: Option<&Track>,
        wait: std::time::Duration,
    ) -> Option<Track> {
        let video = song_of.filter(|t| t.id == listed && t.music_video)?;
        let clean = self.clean.load(Ordering::Relaxed);
        if let Some(song) = crate::legacy_media::song_for(listed).filter(|s| !(clean && s.explicit))
        {
            return Some(song);
        }
        let start = std::time::Instant::now();

        if video.duration.is_none() || video.artists.is_empty() {
            return None;
        }
        let cell = {
            let mut songs = self.songs.lock().unwrap();
            let key = format!("{listed} {clean}");
            match songs.get(&key) {
                Some(cell) => cell.clone(),
                None => {
                    if songs.len() >= 1000 {
                        songs.retain(|_, c| !c.initialized());
                    }
                    songs.entry(key).or_default().clone()
                }
            }
        };

        let (this, video) = (self.clone(), video.clone());
        let lookup = tokio::spawn(async move {
            cell.get_or_try_init(|| async {
                let found = this.look_up_song(&video, clean).await?;
                match &found {
                    Some(s) => log::info!(
                        "song version of {} \"{}\": {} \"{}\"",
                        video.id,
                        video.title,
                        s.id,
                        s.title
                    ),
                    None => log::info!(
                        "song version of {} \"{}\": none found",
                        video.id,
                        video.title
                    ),
                }
                anyhow::Ok(found)
            })
            .await
            .cloned()
        });
        match tokio::time::timeout(wait.saturating_sub(start.elapsed()), lookup).await {
            Ok(Ok(Ok(found))) => found,
            Ok(Ok(Err(e))) => {
                log::debug!("song version of {listed}: {e:#}");
                None
            }
            Ok(Err(e)) => {
                log::debug!("song version of {listed}: lookup stopped: {e}");
                None
            }
            Err(_) => {
                log::debug!(
                    "song version of {listed}: not found in {wait:?}, playing the music video"
                );
                None
            }
        }
    }

    async fn look_up_song(&self, video: &Track, clean: bool) -> anyhow::Result<Option<Track>> {
        ytm::searched_song(&self.api, video, clean).await
    }

    async fn open_stream(&self, video_id: &str, prefetch: bool) -> anyhow::Result<Arc<Shared>> {
        let found = self.find_stream(video_id).await?;
        Ok(self.start_stream(video_id, found, prefetch))
    }

    async fn find_stream(&self, video_id: &str) -> anyhow::Result<Found> {
        let (source, s) = self.resolve(video_id, Want::Play).await?;
        Ok(Found::Url(source, s))
    }

    fn start_stream(&self, video_id: &str, found: Found, prefetch: bool) -> Arc<Shared> {
        let (source, s) = match found {
            Found::Url(source, s) => (source, s),
        };
        match &s.starts {
            Some(starts) => log::info!(
                "stream {video_id}: {} HLS segments from {source:?}",
                starts.len()
            ),
            None => log::info!(
                "stream {video_id}: {} bytes {} from {source:?}",
                s.size,
                s.kind()
            ),
        }
        let shared = s.buffer(prefetch);
        if source == Source::YtDlpAfterBotCheck {
            shared.mark_after_bot_check();
        }
        let refresh = Some(self.refresher(source, video_id, &s));
        let (this, buffer) = (self.clone(), shared.clone());
        self.rt.spawn(async move {
            stream::download(this.http(), s.media, s.user_agent, buffer.clone(), refresh).await;

            if source == Source::VisionOs
                && buffer.refused()
                && !this.visionos_hls.swap(true, Ordering::Relaxed)
            {
                log::warn!(
                    "visionOS file streams are refused here past 1 MiB; playing HLS from now on"
                );
            }
        });
        shared
    }

    fn refresher(
        &self,
        source: Source,
        video_id: &str,
        stream: &ResolvedStream,
    ) -> stream::Refresh {
        let (this, id) = (self.clone(), video_id.to_owned());
        let (opus, size) = (stream.opus, stream.size);
        let starts = stream.starts.as_deref().map(Arc::<[f64]>::from);
        Arc::new(move || {
            let (this, id, starts) = (this.clone(), id.clone(), starts.clone());
            Box::pin(async move {
                let want = if opus { Want::Opus } else { Want::Aac };
                let s = this.resolve_from(source, &id, want).await?;

                anyhow::ensure!(s.opus == opus, "the stream changed format");

                anyhow::ensure!(s.size == size, "the stream changed size");
                anyhow::ensure!(
                    same_segments(source, starts.as_deref(), s.starts.as_deref()),
                    "the stream changed segment boundaries"
                );
                Ok(s.media)
            })
        })
    }

    async fn resolve(
        &self,
        video_id: &str,
        want: Want,
    ) -> anyhow::Result<(Source, ResolvedStream)> {
        if self.visionos_hls.load(Ordering::Relaxed) {
            match self
                .resolve_from(Source::VisionOsHls, video_id, Want::Aac)
                .await
            {
                Ok(s) => return Ok((Source::VisionOsHls, s)),

                Err(e) if anonymous_player_refused(&e) => {}
                Err(e) => {
                    log::warn!("HLS stream failed for {video_id} ({e:#}); trying the file stream")
                }
            }
        }
        match self.resolve_from(Source::VisionOs, video_id, want).await {
            Ok(s) => Ok((Source::VisionOs, s)),

            Err(e) if anonymous_player_refused(&e) => {
                log::info!("{video_id} is not available to the anonymous player ({e:#})");
                let blocked = bot_check(&e);
                if self.backup_stream.load(Ordering::Relaxed) && blocked {
                    match self
                        .resolve_from(Source::SafariHls, video_id, Want::Aac)
                        .await
                    {
                        Ok(s) => return Ok((Source::SafariHls, s)),
                        Err(e) => log::warn!(
                            "Safari HLS failed for {video_id} ({e:#}); trying the file stream"
                        ),
                    }
                }
                let source = if blocked {
                    Source::YtDlpAfterBotCheck
                } else {
                    Source::YtDlp
                };
                Ok((
                    source,
                    self.resolve_from(source, video_id, Want::Aac).await?,
                ))
            }

            Err(e) if not_available(&e) => {
                match self
                    .resolve_from(Source::IosProducer, video_id, Want::Aac)
                    .await
                {
                    Ok(s) => {
                        log::info!("{video_id}: visionOS said {e}; iOS Producer plays it");
                        Ok((Source::IosProducer, s))
                    }
                    Err(ios) => {
                        log::info!("{video_id}: iOS Producer can't play it either ({ios:#})");
                        Err(e)
                    }
                }
            }
            Err(e) => Err(e),
        }
    }

    async fn resolve_from(
        &self,
        source: Source,
        video_id: &str,
        want: Want,
    ) -> anyhow::Result<ResolvedStream> {
        let plain = |s: innertube::Stream, ua: &str| ResolvedStream {
            media: stream::Media::File(s.url),
            starts: None,
            size: s.size,
            duration_ms: s.duration_ms,
            user_agent: ua.to_owned(),
            loudness_db: s.loudness_db,
            opus: s.opus,
        };
        Ok(match source {
            Source::VisionOs => plain(self.visionos_stream(video_id, want).await?, innertube::UA),
            Source::IosProducer => {
                let vd = self.api.visitor_data(false).await?;
                plain(
                    innertube::ios_producer_audio_stream(&self.http(), video_id, &vd).await?,
                    innertube::IOS_PRODUCER_UA,
                )
            }
            Source::VisionOsHls => {
                let s = self.visionos_hls(video_id).await?;
                let (starts, urls) = s.segments.into_iter().unzip();
                ResolvedStream {
                    media: stream::Media::Segments(urls),
                    starts: Some(starts),
                    size: 0,
                    duration_ms: s.duration_ms,
                    user_agent: innertube::UA.to_owned(),
                    loudness_db: s.loudness_db,
                    opus: false,
                }
            }
            Source::YtDlp | Source::YtDlpAfterBotCheck | Source::SafariHls => {
                let format = if source == Source::SafariHls {
                    ytdlp::Format::SafariHls
                } else {
                    ytdlp::Format::File
                };
                let s = ytdlp::resolve(&self.http(), &self.data_dir, video_id, format).await?;
                if format == ytdlp::Format::SafariHls {
                    let (segments, duration_ms) =
                        crate::hls::safari_playlist(&self.http(), &s.url, &s.user_agent).await?;
                    let (starts, urls) = segments.into_iter().unzip();
                    ResolvedStream {
                        media: stream::Media::TransportStream(urls),
                        starts: Some(starts),
                        size: 0,
                        duration_ms,
                        user_agent: s.user_agent,
                        loudness_db: None,
                        opus: false,
                    }
                } else {
                    ResolvedStream {
                        media: stream::Media::File(s.url),
                        starts: None,
                        size: s.size,
                        duration_ms: s.duration_ms,
                        user_agent: s.user_agent,
                        loudness_db: None,
                        opus: false,
                    }
                }
            }
        })
    }

    async fn visionos_hls(&self, video_id: &str) -> anyhow::Result<innertube::HlsStream> {
        let vd = self.api.visitor_data(false).await?;
        match innertube::hls_audio(&self.http(), video_id, &vd).await {
            Ok(s) => Ok(s),
            Err(e) if anonymous_player_refused(&e) => Err(e),
            Err(e) => {
                log::info!("visionOS player (HLS): {e:#}; retrying with new visitor data");
                let vd = self.api.visitor_data(true).await?;
                innertube::hls_audio(&self.http(), video_id, &vd).await
            }
        }
    }

    async fn visionos_stream(
        &self,
        video_id: &str,
        want: Want,
    ) -> anyhow::Result<innertube::Stream> {
        let vd = self.api.visitor_data(false).await?;
        match innertube::audio_stream(&self.http(), video_id, &vd, want).await {
            Ok(s) => Ok(s),
            Err(e) if anonymous_player_refused(&e) => Err(e),
            Err(e) => {
                log::info!("visionOS player: {e:#}; retrying with new visitor data");
                let vd = self.api.visitor_data(true).await?;
                innertube::audio_stream(&self.http(), video_id, &vd, want).await
            }
        }
    }

    pub fn data_dir(&self) -> &std::path::Path {
        &self.data_dir
    }

    pub fn set_backup_stream(&self, on: bool) {
        let mut prefetched = self.prefetched.lock().unwrap();
        if self.backup_stream.swap(on, Ordering::Relaxed) != on {
            if let Some((_, stream)) = prefetched.take() {
                stream.cancel();
            }
            drop(prefetched);
            self.audio.status.staged_gen.store(0, Ordering::Release);
            self.audio.send(AudioCmd::ClearNext);
            self.clear_staged();
        }
    }

    pub fn set_hide_explicit(&self, on: bool, restricted: bool) {
        self.clean.store(on, Ordering::Relaxed);
        self.api.set_restricted(on && restricted);
    }

    pub fn set_locale(&self, locale: crate::locale::Locale) {
        self.api.set_locale(locale);
    }

    async fn stream_playlist(&self, id: String, load: u64, me: bool) -> anyhow::Result<Resp> {
        let (c, mut token, limit) = ytm::playlist_start(&self.api, &id, me, None).await?;
        let mut have = c.tracks.len();
        let mut resp = Resp::Collection {
            load,
            c,
            more: token.is_some() && have < limit,
        };
        while let Some(t) = token.take().filter(|_| have < limit) {
            let _ = self.tx.send(resp);
            self.wake();

            let (mut tracks, mut set_ids, next) = ytm::playlist_more(&self.api, &t, me).await?;
            tracks.truncate(limit - have);
            set_ids.truncate(limit - have);
            have += tracks.len();
            token = next.filter(|_| !tracks.is_empty());
            resp = Resp::CollectionMore {
                id: id.clone(),
                load,
                more: token.is_some() && have < limit,
                tracks,
                set_ids,
                failed: false,
            };
        }
        Ok(resp)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Source {
    VisionOs,

    VisionOsHls,

    IosProducer,
    YtDlp,
    YtDlpAfterBotCheck,
    SafariHls,
}

enum Found {
    Url(Source, ResolvedStream),
}

struct ResolvedStream {
    media: stream::Media,

    starts: Option<Vec<f64>>,

    size: u64,
    duration_ms: u64,
    user_agent: String,
    loudness_db: Option<f32>,

    opus: bool,
}

impl ResolvedStream {
    fn buffer(&self, head_only: bool) -> Arc<Shared> {
        match (&self.starts, &self.media) {
            (Some(starts), _) => Shared::segmented(
                starts.clone(),
                self.duration_ms,
                self.loudness_db,
                head_only,
            ),
            (None, _) => Shared::new(
                self.size,
                self.duration_ms,
                self.loudness_db,
                self.opus,
                head_only,
            ),
        }
    }

    fn kind(&self) -> &'static str {
        match (&self.media, self.opus) {
            (_, true) => "Opus",
            _ => "AAC",
        }
    }
}

fn anonymous_player_refused(e: &anyhow::Error) -> bool {
    let msg = e.to_string();
    msg.contains("LOGIN_REQUIRED")
}

fn bot_check(e: &anyhow::Error) -> bool {
    e.downcast_ref::<innertube::Refused>().is_some_and(|r| {
        r.status == "LOGIN_REQUIRED" && r.reason.to_ascii_lowercase().contains("not a bot")
    })
}

fn same_segments(source: Source, old: Option<&[f64]>, new: Option<&[f64]>) -> bool {
    source != Source::SafariHls || old == new
}

fn not_available(e: &anyhow::Error) -> bool {
    e.downcast_ref::<innertube::Refused>()
        .is_some_and(|r| matches!(r.status.as_str(), "ERROR" | "UNPLAYABLE"))
}

fn preferred_new_albums(albums: &[Card], preferred_artists: &[String]) -> Vec<Card> {
    let artist_ids: std::collections::HashSet<&str> =
        preferred_artists.iter().map(String::as_str).collect();
    let mut seen = std::collections::HashSet::new();
    albums
        .iter()
        .filter(|album| {
            album
                .links
                .iter()
                .any(|a| a.id.as_deref().is_some_and(|id| artist_ids.contains(id)))
        })
        .filter(|album| {
            seen.insert(match &album.target {
                Target::Album(id) => id.as_str(),
                _ => album.title.as_str(),
            })
        })
        .take(16)
        .cloned()
        .collect()
}

pub fn compact(n: u64) -> String {
    if n < 1_000 {
        return n.to_string();
    }
    let units = [(1e3, "K"), (1e6, "M"), (1e9, "B")];

    let mut at = match n {
        1_000..1_000_000 => 0,
        1_000_000..1_000_000_000 => 1,
        _ => 2,
    };
    let rounded = |at: usize| {
        let v = n as f64 / units[at].0;

        if v >= 99.95 {
            format!("{v:.0}")
        } else {
            format!("{v:.1}")
        }
    };
    let mut s = rounded(at);
    if at + 1 < units.len() && s.parse::<f64>().is_ok_and(|v| v >= 1000.0) {
        at += 1;
        s = rounded(at);
    }
    format!("{}{}", s.strip_suffix(".0").unwrap_or(&s), units[at].1)
}

fn unreachable(e: &anyhow::Error) -> bool {
    let proxy_said_no = e.chain().any(|c| {
        matches!(
            c.to_string().as_str(),
            "tunnel error: proxy authorization required" | "tunnel error: unsuccessful"
        )
    });
    !proxy_said_no
        && e.chain().any(|c| {
            c.downcast_ref::<reqwest::Error>()
                .is_some_and(reqwest::Error::is_connect)
        })
}

fn artist_pic(found: &[Card], id: &str, name: &str) -> Option<crate::discord::Badge> {
    let hit = found
        .iter()
        .find(|c| matches!(&c.target, Target::Artist(a) if a == id))
        .or_else(|| found.iter().find(|c| c.title.eq_ignore_ascii_case(name)))?;
    let url = sized(model::pick(&hit.thumbs, 120)?, 160);
    Some(crate::discord::Badge {
        name: hit.title.clone(),
        url,
    })
}

pub fn art_url(t: &Track) -> Option<String> {
    model::pick(&t.thumbs, 120).map(|u| sized(u, 544))
}

#[cfg(test)]
mod unreachable_tests {
    use anyhow::Context;

    #[tokio::test]
    async fn no_connection_is_unreachable_and_a_servers_error_isnt() {
        let http = reqwest::Client::builder().no_proxy().build().unwrap();

        let closed = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap()
            .local_addr()
            .unwrap();
        let refused = http
            .get(format!("http://{closed}/"))
            .send()
            .await
            .unwrap_err();
        assert!(super::unreachable(
            &anyhow::Error::new(refused).context("Home")
        ));

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let (mut socket, _) = listener.accept().await.unwrap();
            let _ = socket.read(&mut [0; 1024]).await;
            let _ = socket
                .write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n")
                .await;
        });
        let status = http
            .get(format!("http://{addr}/"))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap_err();
        assert!(!super::unreachable(&anyhow::Error::new(status)));
        assert!(!super::unreachable(
            &Err::<(), _>(anyhow::anyhow!("no songs"))
                .context("Search")
                .unwrap_err()
        ));

        for answer in ["407 Proxy Authentication Required", "502 Bad Gateway"] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            tokio::spawn(async move {
                use tokio::io::{AsyncReadExt, AsyncWriteExt};
                let (mut socket, _) = listener.accept().await.unwrap();
                let _ = socket.read(&mut [0; 1024]).await;
                let _ = socket
                    .write_all(
                        format!(
                            "HTTP/1.1 {answer}
Content-Length: 0

"
                        )
                        .as_bytes(),
                    )
                    .await;
            });
            let http = reqwest::Client::builder()
                .proxy(reqwest::Proxy::all(format!("http://{addr}")).unwrap())
                .build()
                .unwrap();
            let refused = http
                .get("https://music.youtube.com/")
                .send()
                .await
                .unwrap_err();
            assert!(
                !super::unreachable(&anyhow::Error::new(refused)),
                "{answer}"
            );
        }
    }
}

#[cfg(test)]
mod explore_tests {
    use super::*;

    fn card(title: &str, target: Target, artist_id: Option<&str>, subtitle: &str) -> Card {
        Card {
            title: title.into(),
            subtitle: subtitle.into(),
            thumbs: vec![],
            target,
            round: false,
            links: artist_id
                .map(|id| model::Link {
                    name: "Artist".into(),
                    id: Some(id.into()),
                })
                .into_iter()
                .collect(),
        }
    }

    #[test]
    fn new_releases_only_include_preferred_artists_and_deduplicate() {
        let album = |id: &str, artist_id: &str| {
            card(id, Target::Album(id.into()), Some(artist_id), "Album")
        };
        let albums = vec![
            album("obscure", "other"),
            album("favorite-release", "favorite"),
            album("first-release", "favorite"),
            album("second-release", "favorite"),
            album("first-release", "favorite"),
        ];
        let found = preferred_new_albums(&albums, &["favorite".into()]);
        assert_eq!(
            found.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(),
            ["favorite-release", "first-release", "second-release"]
        );
    }
}

#[cfg(test)]
mod resolve_tests {
    use super::*;

    fn refused(status: &str, reason: &str) -> anyhow::Error {
        innertube::Refused {
            status: status.into(),
            reason: reason.into(),
        }
        .into()
    }

    #[test]
    fn anonymous_stream_fallback_handles_unavailable_videos() {
        assert!(not_available(&refused(
            "ERROR",
            "This video is not available"
        )));
        assert!(not_available(&refused(
            "UNPLAYABLE",
            "This video is unavailable"
        )));
        assert!(not_available(
            &refused("ERROR", "x").context("visionOS player")
        ));

        assert!(!not_available(&refused(
            "LOGIN_REQUIRED",
            "Sign in to confirm your age"
        )));
        assert!(anonymous_player_refused(&refused(
            "LOGIN_REQUIRED",
            "Sign in to confirm your age"
        )));
        assert!(!bot_check(&refused(
            "LOGIN_REQUIRED",
            "Sign in to confirm your age"
        )));
        assert!(bot_check(&refused(
            "LOGIN_REQUIRED",
            "Sign in to confirm you’re not a bot"
        )));
        assert!(!anonymous_player_refused(&refused(
            "ERROR",
            "This video is not available"
        )));

        let region = refused(
            "UNPLAYABLE",
            "The uploader has not made this video available in your country",
        );
        assert!(not_available(&region) && !anonymous_player_refused(&region));

        assert!(!not_available(&anyhow::anyhow!(
            "ERROR: This video is not available"
        )));
    }

    #[test]
    fn only_a_safari_refresh_must_keep_its_segment_starts() {
        let (old, moved) = ([0.0, 7.0, 14.0], [0.0, 6.9, 14.0]);

        assert!(same_segments(Source::VisionOsHls, Some(&old), Some(&moved)));
        assert!(same_segments(Source::VisionOs, None, None));
        assert!(same_segments(Source::SafariHls, Some(&old), Some(&old)));
        assert!(!same_segments(Source::SafariHls, Some(&old), Some(&moved)));
    }
}

#[cfg(test)]
mod compact_tests {
    use super::compact;

    #[test]
    fn counts_round_into_the_next_unit() {
        assert_eq!(compact(999), "999");
        assert_eq!(compact(1_000), "1K");
        assert_eq!(compact(1_260), "1.3K");
        assert_eq!(compact(99_960), "100K");
        assert_eq!(compact(123_456), "123K");
        assert_eq!(compact(999_499), "999K");
        assert_eq!(compact(999_500), "1M");
        assert_eq!(compact(999_950), "1M");
        assert_eq!(compact(6_000_000), "6M");
        assert_eq!(compact(999_960_000), "1B");
        assert_eq!(compact(3_600_000_000), "3.6B");
        assert_eq!(compact(1_234_000_000_000), "1234B");
    }
}

#[cfg(test)]
impl Collection {
    pub fn move_row(&mut self, from: usize, gap: usize) -> Option<(String, Option<String>)> {
        let n = self.tracks.len();
        if from >= n || gap > n || self.set_ids.len() != n {
            return None;
        }
        let entry = self.set_ids[from].clone()?;
        let next = if gap < n {
            Some(self.set_ids[gap].clone()?)
        } else {
            None
        };
        let to = if gap > from { gap - 1 } else { gap };
        let (t, set) = (self.tracks.remove(from), self.set_ids.remove(from));
        self.tracks.insert(to, t);
        self.set_ids.insert(to, set);
        Some((entry, next))
    }
}
