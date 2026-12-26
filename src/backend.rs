use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

use crossbeam_channel::Sender;
use tokio::runtime::Runtime;

use crate::art::Art;
use crate::audio::{AudioCmd, AudioHandle};
use crate::innertube::Want;
use crate::link::Link;
use crate::lyrics::{self, LyricsSet};
use crate::model::{self, Card, Target, Thumb, Track, sized};
use crate::stream::{self, Shared};
use crate::ytmapi::Api;
use crate::{innertube, ytm, ytmapi};

const YT3_HOST: &str = "https://yt3.googleusercontent.com/";
const LYRICS_AHEAD_DELAY: std::time::Duration = Duration::from_secs(6);
const ART_STAGGER: std::time::Duration = Duration::from_millis(1200);
const ART_RETRY_PAUSES: [std::time::Duration; 3] = [
    std::time::Duration::ZERO,
    Duration::from_secs(2),
    Duration::from_secs(5),
];

#[allow(clippy::large_enum_variant)]
pub enum Req {
    Import(String),
    ExportPlaylist {
        id: String,
        path: std::path::PathBuf,
    },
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
    LyricsAhead(Track),

    ArtistPicture {
        id: String,
        name: String,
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
    },

    Prefetch {
        video_id: String,
    },

    StageNext {
        video_id: String,
        after: u64,
        generation: u64,
        fallback_duration_ms: u64,
    },

    GaplessStarted {
        video_id: String,
        generation: u64,
    },

    Radio {
        seed: String,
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
            Req::Import(_) => crate::tr!("link-open"),
            Req::ExportPlaylist { .. } => crate::tr!("transfer-export-playlist"),
            Req::Album { .. } => crate::tr!("ui-album"),
            Req::Artist(_) => crate::tr!("ui-artist"),
            Req::Playlist { .. } => crate::tr!("ui-playlist"),
            Req::Lyrics(_) | Req::LyricsAhead(_) => crate::tr!("settings-lyrics"),
            Req::ArtistPicture { .. } => crate::tr!("discord-artist-photo"),
            Req::Art { .. } => crate::tr!("ui-album"),
            Req::Link { .. } => crate::tr!("link-open"),
            Req::PlayCollection { .. } => crate::tr!("settings-playback"),
            Req::Play { .. } => crate::tr!("settings-playback"),
            Req::Prefetch { .. } | Req::StageNext { .. } | Req::GaplessStarted { .. } => {
                crate::tr!("settings-playback")
            }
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
                | Req::LyricsAhead(_)
                | Req::ArtistPicture { .. }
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
    pub title: String,
    pub subtitle: String,
    pub artists: Vec<model::Link>,
    pub description: Option<String>,
    pub thumbs: Vec<Thumb>,
    pub tracks: Vec<Track>,
    pub set_ids: Vec<Option<String>>,
    pub count: Option<u64>,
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
    pub library: Vec<Card>,
    pub playlists: Vec<Card>,
    pub similar: Vec<Card>,
}

/// How long a search waits to learn whether an artist has anything to play.
const EMPTY_CHECK_WAIT: Duration = Duration::from_millis(2500);
/// Only the first artists of a search are checked, to keep it quick.
const ARTISTS_CHECKED: usize = 10;

/// Keeps the checks from sending YouTube a burst of requests at once.
fn check_turns() -> &'static tokio::sync::Semaphore {
    static TURNS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(6);
    &TURNS
}

/// Whether the playlist was read and has no songs. One that cannot be read is not
/// called empty.
async fn playlist_is_empty(api: &Api, card: &Card, me: bool) -> bool {
    let Target::Playlist(id) = &card.target else {
        return false;
    };
    let key = format!("{me} {id}");
    if let Some(empty) = remembered_empty(&key) {
        return empty;
    }
    let answer = {
        let _turn = check_turns().acquire().await;
        ytm::playlist(api, id, me, Some(1)).await
    };
    let Ok(found) = answer else {
        return false;
    };
    let empty = found.tracks.is_empty();
    remember_empty(key, empty);
    empty
}

/// How long an answer about a playlist is reused, so that going back to an artist or
/// searching again does not read the same playlists again.
const EMPTY_REMEMBERED: Duration = Duration::from_secs(600);

type EmptyAnswers = Mutex<HashMap<String, (Instant, bool)>>;

fn empty_answers() -> &'static EmptyAnswers {
    static ANSWERS: OnceLock<EmptyAnswers> = OnceLock::new();
    ANSWERS.get_or_init(Default::default)
}

fn remembered_empty(key: &str) -> Option<bool> {
    let answers = empty_answers().lock().ok()?;
    let (at, empty) = answers.get(key)?;
    (at.elapsed() < EMPTY_REMEMBERED).then_some(*empty)
}

fn remember_empty(key: String, empty: bool) {
    if let Ok(mut answers) = empty_answers().lock() {
        answers.retain(|_, (at, _)| at.elapsed() < EMPTY_REMEMBERED);
        answers.insert(key, (Instant::now(), empty));
    }
}

async fn drop_empty_playlists(api: &Api, cards: &mut Vec<Card>, me: bool) {
    let checks = cards.iter().map(|card| async move {
        tokio::time::timeout(EMPTY_CHECK_WAIT, playlist_is_empty(api, card, me))
            .await
            .unwrap_or(false)
    });
    let mut empty = futures_util::future::join_all(checks).await.into_iter();
    cards.retain(|_| !empty.next().unwrap_or(false));
}

/// Leaves out the artists whose page would have no song, album or playlist on it.
async fn artists_with_songs(api: &Api, cards: Vec<Card>, me: bool) -> Vec<Card> {
    let checks = cards.iter().enumerate().map(|(i, card)| async move {
        let Target::Artist(id) = &card.target else {
            return true;
        };
        if i >= ARTISTS_CHECKED {
            return true;
        }
        let check = async {
            // The turn is given back before the playlists ask for theirs.
            let answer = {
                let _turn = check_turns().acquire().await;
                ytm::artist(api, id, me).await
            };
            let Ok(mut page) = answer else {
                return true;
            };
            if !page.top.is_empty()
                || page.top_playlist.is_some()
                || !page.albums.is_empty()
                || !page.library.is_empty()
            {
                return true;
            }
            drop_empty_playlists(api, &mut page.playlists, me).await;
            !page.playlists.is_empty()
        };
        tokio::time::timeout(EMPTY_CHECK_WAIT, check)
            .await
            .unwrap_or(true)
    });
    let mut keep = futures_util::future::join_all(checks).await.into_iter();
    cards
        .into_iter()
        .filter(|_| keep.next().unwrap_or(true))
        .collect()
}

/// Finds each song of a Spotify or Apple Music link on YouTube Music.
async fn import(api: &Api, url: &str, me: bool) -> anyhow::Result<(Vec<Track>, usize)> {
    use futures_util::StreamExt as _;

    let url = url::Url::parse(url)?;
    let source = crate::elsewhere::source(
        url.host_str().unwrap_or_default(),
        url.path(),
        url.query().unwrap_or_default(),
    )
    .ok_or_else(|| anyhow::anyhow!("not a link that can be opened"))?;
    let songs = crate::elsewhere::songs(&source).await?;
    let listed = songs.len();
    let found = futures_util::stream::iter(songs)
        .map(|words| async move {
            let tracks = ytm::search_songs(api, &words, me).await.ok()?;
            tracks.into_iter().next()
        })
        .buffered(4)
        .filter_map(|track| async move { track })
        .collect::<Vec<_>>()
        .await;
    anyhow::ensure!(!found.is_empty(), "none of the songs were found");
    Ok((found, listed))
}

pub struct Library {
    pub playlists: Vec<Card>,
}

pub enum Resp {
    /// The songs found for a link to another service, and how many it listed.
    Imported(Vec<Track>, usize),
    Exported(bool),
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

    ArtistPicture {
        id: String,
        pic: Option<crate::discord::Badge>,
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

#[derive(Clone)]
pub struct Backend {
    rt: Arc<Runtime>,
    api: Arc<ytmapi::Api>,
    tx: Sender<Resp>,
    audio: AudioHandle,
    wake: Arc<dyn Fn() + Send + Sync>,
    data_dir: PathBuf,
    lyrics: Arc<lyrics::Client>,
    prefetched: StreamSlot,
    staged: StagedSlot,
    current: StreamSlot,
    clean: Arc<std::sync::atomic::AtomicBool>,
    refused: Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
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
        let lyrics = Arc::new(lyrics::Client::new(http, &data_dir));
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
            clean: Default::default(),
            refused: Default::default(),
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
            Link::Elsewhere(_) => Ok(None),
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
                Req::Import(url) => {
                    let (found, listed) = import(api, &url, me).await?;
                    Resp::Imported(found, listed)
                }
                Req::ExportPlaylist { id, path } => {
                    let done = match ytm::playlist(api, &id, me, None).await {
                        Ok(list) => {
                            crate::export::playlist(&path, &list.title, &list.tracks).is_ok()
                        }
                        Err(e) => {
                            log::warn!("could not read the playlist to export: {e}");
                            false
                        }
                    };
                    Resp::Exported(done)
                }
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
                Req::Artist(id) => {
                    let mut page = ytm::artist(api, &id, me).await?;
                    drop_empty_playlists(api, &mut page.playlists, me).await;
                    Resp::Artist(page)
                }
                Req::Lyrics(track) => {
                    let video_id = track.id.clone();
                    Resp::Lyrics {
                        lyrics: self.lyrics_for(&track).await,
                        video_id,
                    }
                }
                Req::LyricsAhead(track) => {
                    tokio::time::sleep(LYRICS_AHEAD_DELAY).await;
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
                Req::Art { key, url } => {
                    let fetched = async {
                        let Some(url) = url else { return Ok(None) };

                        let primary = model::sized(&url, 2 * crate::art::SIZE);
                        let mut urls = vec![primary.clone()];
                        if let Some(rest) = primary.strip_prefix(YT3_HOST) {
                            urls.push(format!("https://lh3.googleusercontent.com/{rest}"));
                        }
                        urls.push(format!("https://i.ytimg.com/vi/{key}/hqdefault.jpg"));

                        let mut last = None;
                        for pause in ART_RETRY_PAUSES {
                            tokio::time::sleep(pause).await;
                            let tries = urls.iter().enumerate().map(|(i, url)| {
                                Box::pin(async move {
                                    tokio::time::sleep(ART_STAGGER * i as u32).await;
                                    self.fetch_art(url).await
                                })
                            });
                            match futures_util::future::select_ok(tries).await {
                                Ok((art, _)) => return Ok(Some(art)),
                                Err(e) => last = Some(e),
                            }
                        }
                        Err(last.unwrap_or_else(|| anyhow::anyhow!("no cover")))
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
                } => match self.start_playback(&video_id, generation, at).await {
                    Ok(()) => return Ok(None),
                    Err(e) => {
                        log::warn!("play {video_id}: {e:#}");
                        let msg = if unreachable(&e) {
                            crate::tr!("backend-unreachable").to_owned()
                        } else {
                            friendly_play_error(format!("{e:#}"))
                        };
                        Resp::PlayError { generation, msg }
                    }
                },
                Req::Prefetch { video_id } => {
                    self.prefetch(video_id).await?;
                    return Ok(None);
                }
                Req::StageNext {
                    video_id,
                    after,
                    generation,
                    fallback_duration_ms,
                } => {
                    self.stage_next(&video_id, after, generation, fallback_duration_ms)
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
                Req::Radio { seed, ask } => {
                    let tracks = self.radio(&seed).await?;
                    log::info!("radio for {seed}: {} songs", tracks.len());
                    Resp::Radio { seed, tracks, ask }
                }
                Req::Reachable => Resp::Reachable(ytmapi::reachable(&self.http()).await),
            }))
        }
        .await;
        res.unwrap_or_else(|e| {
            log::warn!("{what} failed: {e:#}");
            if unreachable(&e) {
                (!quiet).then_some(Resp::Offline)
            } else {
                (!quiet).then(|| {
                    Resp::Error(crate::tr!(
                        "backend-error",
                        operation = what,
                        error = e.to_string()
                    ))
                })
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
            // Checked beside the other searches rather than after them.
            async {
                let found = ytm::search_cards(api, &query, ytm::Filter::Artists, me).await;
                artists_with_songs(api, found.unwrap_or_default(), me).await
            },
            ytm::search_cards(api, &query, ytm::Filter::Playlists, me),
            ytm::search_cards(api, &query, ytm::Filter::Community, me),
        );
        let t = t?;
        Ok(Resp::Search(SearchResults {
            tracks: t.tracks,
            tracks_more: t.continuation,
            tracks_more_loading: false,
            albums: al.unwrap_or_default(),
            artists: ar,
            playlists: pl.unwrap_or_default(),

            community: cm
                .unwrap_or_default()
                .into_iter()
                .filter(|c| matches!(c.target, Target::Playlist(_)))
                .collect(),
            query,
        }))
    }

    async fn prefetch(&self, video_id: String) -> anyhow::Result<()> {
        static LATEST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let ticket = LATEST.fetch_add(1, Ordering::Relaxed) + 1;
        let generation = self.audio.status.wanted_gen.load(Ordering::Relaxed);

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
        log::debug!("prefetch {video_id}");
        let shared = self.start_stream(&video_id, found?, true);
        if let Some((_, old)) = prefetched.replace((video_id, shared)) {
            old.cancel();
        }
        Ok(())
    }

    async fn fetch_art(&self, url: &str) -> anyhow::Result<crate::art::Art> {
        let bytes = tokio::time::timeout(Duration::from_secs(6), async {
            anyhow::Ok(
                self.http()
                    .get(url)
                    .send()
                    .await?
                    .error_for_status()?
                    .bytes()
                    .await?,
            )
        })
        .await??;
        tokio::task::spawn_blocking(move || crate::art::process(&bytes)).await?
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
            Some(mut saved) => {
                lyrics::strip_json_lines(&mut saved);
                lyrics::drop_plain(&mut saved);
                saved
            }
            None => fresh.await.unwrap_or_default(),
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
        let strip = |mut set: LyricsSet| {
            if let Ok(fail) = std::env::var("YTM_LYRICS_FAIL") {
                set.sources
                    .retain(|l| !fail.split(',').any(|k| k.trim() == l.provider.key()));
            }
            set
        };
        let (me, video_id) = (self.clone(), t.id.clone());
        let early = move |set: LyricsSet| {
            let _ = me.tx.send(Resp::Lyrics {
                video_id: video_id.clone(),
                lyrics: strip(set),
            });
            me.wake();
        };
        let set = self.lyrics.fetch(&query, early).await.unwrap_or_else(|e| {
            log::warn!("lyrics failed: {e:#}");
            LyricsSet::default()
        });
        strip(set)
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
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        log::info!("lyrics: no duration for {video_id}");
        None
    }

    async fn start_playback(
        &self,
        video_id: &str,
        generation: u64,
        at: std::time::Duration,
    ) -> anyhow::Result<()> {
        let t0 = std::time::Instant::now();

        if self.audio.status.wanted_gen.load(Ordering::Relaxed) != generation {
            return Ok(());
        }

        let staged = self
            .staged
            .lock()
            .unwrap()
            .take_if(|(_, id, s)| id == video_id && self.stream_usable(s))
            .map(|(_, _, s)| s);
        self.clear_staged();
        let prefetched = self.prefetched.lock().unwrap().take();
        let replay = self
            .current
            .lock()
            .unwrap()
            .take()
            .filter(|(id, s)| id == video_id && s.is_complete())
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
        let shared = if let Some(s) = ready {
            log::debug!("play {video_id} (gen {generation}): using buffered stream");
            s
        } else {
            if self.audio.status.wanted_gen.load(Ordering::Relaxed) != generation {
                return Ok(());
            }
            self.open_stream(video_id, false).await?
        };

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
            Err(e) => {
                let raw = match shared2.failure() {
                    Some(failure) => failure.reason,
                    None => format!("decode: {e}"),
                };
                log::warn!("play gen {generation}: {raw}");
                let msg = friendly_play_error(raw);
                let _ = tx.send(Resp::PlayError { generation, msg });
                wake();
            }
        });
        Ok(())
    }

    fn stream_usable(&self, s: &Arc<Shared>) -> bool {
        s.error().is_none()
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
        fallback_duration_ms: u64,
    ) -> anyhow::Result<()> {
        let still_staged = || {
            self.audio.status.wanted_gen.load(Ordering::Relaxed) == after
                && self.audio.status.staged_gen.load(Ordering::Acquire) == generation
        };
        if !still_staged() {
            return Ok(());
        }
        let video_id = listed.to_owned();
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
            None => self.open_stream(&video_id, false).await?,
        };
        if !still_staged() {
            self.cancel_if_not_current(&shared);
            return Ok(());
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
                    shared2.warm_head(Duration::from_secs(1));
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

    async fn open_stream(&self, video_id: &str, prefetch: bool) -> anyhow::Result<Arc<Shared>> {
        let found = self.find_stream(video_id).await?;
        Ok(self.start_stream(video_id, found, prefetch))
    }

    async fn find_stream(&self, video_id: &str) -> anyhow::Result<Found> {
        let (source, s) = self.resolve(video_id, Want::Play).await?;
        Ok(Found::Url(source, s))
    }

    fn start_stream(&self, video_id: &str, found: Found, prefetch: bool) -> Arc<Shared> {
        let Found::Url(source, s) = found;
        log::info!(
            "stream {video_id}: {} bytes {} from {source:?}",
            s.size,
            s.kind()
        );
        let shared = s.buffer(prefetch);
        let refresh = Some(self.refresher(source, video_id, &s));
        let (this, buffer, id) = (self.clone(), shared.clone(), video_id.to_owned());
        self.rt.spawn(async move {
            stream::download(this.http(), s.media, s.user_agent, buffer.clone(), refresh).await;
            if buffer
                .failure()
                .is_some_and(|failure| failure.reason.contains("403"))
            {
                log::warn!("{id}: the stream URL keeps being refused, trying another client next");
                this.refused.lock().unwrap().insert(id);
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
        Arc::new(move || {
            let (this, id) = (this.clone(), id.clone());
            Box::pin(async move {
                let want = if opus { Want::Opus } else { Want::Aac };
                let s = this.resolve_from(source, &id, want).await?;

                anyhow::ensure!(s.opus == opus, "the stream changed format");

                anyhow::ensure!(s.size == size, "the stream changed size");
                Ok(s.media)
            })
        })
    }

    async fn resolve(
        &self,
        video_id: &str,
        want: Want,
    ) -> anyhow::Result<(Source, ResolvedStream)> {
        if self.refused.lock().unwrap().contains(video_id)
            && let Ok(s) = self
                .resolve_from(Source::IosProducer, video_id, Want::Aac)
                .await
        {
            log::info!("{video_id}: visionOS was refused, iOS Producer plays it");
            return Ok((Source::IosProducer, s));
        }
        match self.resolve_from(Source::VisionOs, video_id, want).await {
            Ok(s) => Ok((Source::VisionOs, s)),

            Err(e) if not_available(&e) && !anonymous_player_refused(&e) => {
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
        })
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
    IosProducer,
}

enum Found {
    Url(Source, ResolvedStream),
}

struct ResolvedStream {
    media: stream::Media,
    size: u64,
    duration_ms: u64,
    user_agent: String,
    loudness_db: Option<f32>,
    opus: bool,
}

impl ResolvedStream {
    fn buffer(&self, head_only: bool) -> Arc<Shared> {
        Shared::new(
            self.size,
            self.duration_ms,
            self.loudness_db,
            self.opus,
            head_only,
        )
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

fn friendly_play_error(raw: String) -> String {
    let lower = raw.to_ascii_lowercase();
    let key = if lower.contains("timed out") || lower.contains("timeout") {
        crate::tr!("play-error-timeout")
    } else if lower.contains("too many requests") {
        crate::tr!("play-error-rate-limited")
    } else if lower.contains("forbidden") {
        crate::tr!("play-error-forbidden")
    } else if lower.contains("error sending request")
        || lower.contains("connect")
        || lower.contains("dns error")
        || lower.contains("connection reset")
    {
        crate::tr!("play-error-network")
    } else {
        return raw;
    };
    key.to_owned()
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
mod unreachable_tests;

#[cfg(test)]
mod explore_tests;

#[cfg(test)]
mod resolve_tests;

#[cfg(test)]
mod compact_tests;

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

#[cfg(test)]
mod play_error_tests;
