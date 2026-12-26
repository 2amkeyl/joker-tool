use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::LazyLock;
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const LRCLIB_SEARCH: &str = "https://lrclib.net/api/search";
const UNISON_API: &str = "https://unison.betterlyrics.org/lyrics";
const NETEASE: &str = "https://music.163.com";
const LYRICS_PROXY: &str = "https://ytm-rs-lyrics.grapedjuice.workers.dev/";
const PROXY_RETRY: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Provider {
    LrclibSynced,
    LrclibPlain,
    UnisonWord,
    UnisonSynced,
    UnisonPlain,
    YoutubePlain,
    NeteaseSynced,
    NeteasePlain,
    BLyricsSynced,
    BinimumSynced,
    LegatoSynced,
}

impl Provider {
    pub const ALL: [Provider; 11] = [
        Provider::UnisonWord,
        Provider::BLyricsSynced,
        Provider::UnisonSynced,
        Provider::BinimumSynced,
        Provider::LrclibSynced,
        Provider::LegatoSynced,
        Provider::NeteaseSynced,
        Provider::UnisonPlain,
        Provider::LrclibPlain,
        Provider::NeteasePlain,
        Provider::YoutubePlain,
    ];

    pub fn is_plain(self) -> bool {
        matches!(
            self,
            Provider::LrclibPlain
                | Provider::UnisonPlain
                | Provider::YoutubePlain
                | Provider::NeteasePlain
        )
    }

    pub fn key(self) -> &'static str {
        match self {
            Provider::LrclibSynced => "lrclib-synced",
            Provider::LrclibPlain => "lrclib-plain",
            Provider::UnisonWord => "unison-wordsynced",
            Provider::UnisonSynced => "unison-synced",
            Provider::UnisonPlain => "unison-plain",
            Provider::YoutubePlain => "youtube-plain",
            Provider::NeteaseSynced => "netease-synced",
            Provider::NeteasePlain => "netease-plain",
            Provider::BLyricsSynced => "blyrics-synced",
            Provider::BinimumSynced => "binimum-synced",
            Provider::LegatoSynced => "legato-synced",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum Sync {
    None,
    Line,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub start: i32,
    pub dur: i32,
    pub text: String,
    pub bg: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub start: i32,
    pub dur: i32,
    pub text: String,
    pub parts: Vec<Part>,
    pub agent: Option<String>,
    pub instrumental: bool,
}

impl Line {}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Lyrics {
    pub lines: Vec<Line>,
    pub sync: Sync,
    pub provider: Provider,
    pub language: Option<String>,
    pub songwriters: Vec<String>,
}

impl Lyrics {
    fn new(
        provider: Provider,
        lines: Vec<Line>,
        language: Option<String>,
        songwriters: Vec<String>,
    ) -> Option<Self> {
        if lines.is_empty() {
            return None;
        }
        let sync = derive_sync(&lines);
        Some(Self {
            lines,
            sync,
            provider,
            language,
            songwriters,
        })
    }
}

fn derive_sync(lines: &[Line]) -> Sync {
    if lines.iter().all(|line| line.start == 0) {
        Sync::None
    } else {
        Sync::Line
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LyricsSet {
    pub sources: Vec<Lyrics>,
}

impl LyricsSet {
    pub fn get(&self, provider: Provider) -> Option<&Lyrics> {
        self.sources
            .iter()
            .find(|lyrics| lyrics.provider == provider)
    }
}

pub fn usable(l: &Lyrics) -> bool {
    l.lines
        .iter()
        .any(|x| !x.instrumental && !x.text.trim().is_empty())
}

pub fn available(order: &[(Provider, bool)], set: &LyricsSet) -> Vec<Provider> {
    order
        .iter()
        .filter(|(p, on)| *on && set.get(*p).is_some_and(usable))
        .map(|(p, _)| *p)
        .collect()
}

pub fn choose(
    order: &[(Provider, bool)],
    pins: &HashMap<String, Provider>,
    video_id: &str,
    set: &LyricsSet,
) -> Option<Provider> {
    let available = available(order, set);
    pins.get(video_id)
        .filter(|p| available.contains(p))
        .copied()
        .or_else(|| available.first().copied())
}

const EARLY_GRACE: Duration = Duration::from_millis(900);

enum Found {
    Stream(anyhow::Result<(Vec<Lyrics>, bool)>),
    Plain(usize, &'static str, anyhow::Result<Vec<Lyrics>>),
}

struct Results {
    stream: Vec<Lyrics>,
    plain: [Vec<Lyrics>; 3],
    all_ok: bool,
}

impl Default for Results {
    fn default() -> Self {
        Self {
            stream: Vec::new(),
            plain: Default::default(),
            all_ok: true,
        }
    }
}

impl Results {
    fn add(&mut self, found: Found) {
        match found {
            Found::Stream(Ok((found, clean))) => {
                self.all_ok &= clean;
                self.stream = found;
            }
            Found::Stream(Err(error)) => {
                self.all_ok = false;
                log::info!("Better Lyrics: {error:#}");
            }
            Found::Plain(slot, _, Ok(found)) => self.plain[slot - 1] = found,
            Found::Plain(_, name, Err(error)) => {
                self.all_ok = false;
                log::info!("{name}: {error:#}");
            }
        }
    }

    fn sources(&self) -> Vec<Lyrics> {
        let mut seen = Vec::new();
        let mut sources = Vec::new();
        for lyrics in self.stream.iter().chain(self.plain.iter().flatten()) {
            if !lyrics.provider.is_plain() && !seen.contains(&lyrics.provider) {
                seen.push(lyrics.provider);
                sources.push(lyrics.clone());
            }
        }
        sources
    }
}

pub struct Client {
    http: reqwest::Client,
    proxy_down: std::sync::Mutex<Option<std::time::Instant>>,
    recent: std::sync::Mutex<std::collections::VecDeque<(String, LyricsSet)>>,
    disk: std::sync::Arc<crate::lyrics_cache::DiskCache>,
}

const RECENT: usize = 8;
const SOURCE_STAGGER: Duration = Duration::from_millis(300);
const CACHE_TTL: u64 = 14 * 24 * 3600;
const CACHE_TTL_NONE: u64 = 24 * 3600;

pub struct Query<'a> {
    pub video_id: &'a str,
    pub song: &'a str,
    pub artist: &'a str,
    pub album: Option<&'a str>,
    pub duration: Option<u32>,
    pub bare_song: &'a str,
    pub main_artist: &'a str,
}

impl Client {
    pub fn new(http: reqwest::Client, data_dir: &Path) -> Self {
        let disk = std::sync::Arc::new(crate::lyrics_cache::DiskCache::new(
            data_dir.join("lyrics_cache"),
            CACHE_TTL,
            CACHE_TTL_NONE,
        ));
        disk.sweep_in_background();
        Self {
            http,
            proxy_down: Default::default(),
            recent: Default::default(),
            disk,
        }
    }

    pub async fn fetch(
        &self,
        q: &Query<'_>,
        mut update: impl FnMut(LyricsSet) + Send,
    ) -> anyhow::Result<LyricsSet> {
        if let Some((_, lyrics)) = self
            .recent
            .lock()
            .unwrap()
            .iter()
            .find(|(id, _)| id == q.video_id)
        {
            return Ok(lyrics.clone());
        }
        let kept = tokio::task::spawn_blocking({
            let (disk, id) = (self.disk.clone(), q.video_id.to_owned());
            move || disk.load(&id, crate::unix_secs())
        })
        .await
        .ok()
        .flatten();
        if let Some(mut set) = kept {
            log::info!(
                "lyrics cache: hit for {} ({} sources)",
                q.video_id,
                set.sources.len()
            );
            if strip_json_lines(&mut set) | drop_plain(&mut set) {
                self.store_later(q.video_id, &set);
            }
            if !set.sources.is_empty() {
                self.remember(q.video_id, &set);
            }
            return Ok(set);
        }

        let mut pending: FuturesUnordered<Pin<Box<dyn Future<Output = Found> + Send + '_>>> =
            FuturesUnordered::new();
        pending.push(Box::pin(async {
            Found::Stream(self.fetch_stream(q).await)
        }));
        pending.push(Box::pin(async {
            Found::Plain(1, "Unison", self.fetch_unison(q).await)
        }));
        pending.push(Box::pin(async {
            tokio::time::sleep(SOURCE_STAGGER).await;
            Found::Plain(2, "LRCLIB", self.fetch_lrclib(q).await)
        }));
        pending.push(Box::pin(async {
            tokio::time::sleep(SOURCE_STAGGER * 2).await;
            Found::Plain(3, "NetEase", self.fetch_netease(q).await)
        }));

        let mut results = Results::default();
        let mut early_sent = false;
        let mut grace: Option<Pin<Box<tokio::time::Sleep>>> = None;
        loop {
            tokio::select! {
                found = pending.next() => {
                    let Some(found) = found else { break };
                    results.add(found);
                    if grace.is_none() && !results.sources().is_empty() {
                        grace = Some(Box::pin(tokio::time::sleep(EARLY_GRACE)));
                    }
                }
                () = async {
                    match grace.as_mut() {
                        Some(sleep) => sleep.await,
                        None => std::future::pending().await,
                    }
                }, if !early_sent => {
                    early_sent = true;
                    update(LyricsSet { sources: results.sources() });
                }
            }
        }

        let all_ok = results.all_ok;
        let set = LyricsSet {
            sources: results.sources(),
        };

        if crate::lyrics_cache::cacheable(all_ok, q.duration) {
            self.store_later(q.video_id, &set);
        } else {
            log::info!("lyrics: {} not kept (a source failed)", q.video_id);
        }
        if !set.sources.is_empty() && all_ok {
            self.remember(q.video_id, &set);
        }
        Ok(set)
    }

    fn store_later(&self, video_id: &str, set: &LyricsSet) {
        let (disk, id, kept) = (self.disk.clone(), video_id.to_owned(), set.clone());
        drop(tokio::task::spawn_blocking(move || {
            disk.store(&id, &kept, crate::unix_secs())
        }));
    }

    async fn fetch_stream(&self, q: &Query<'_>) -> anyhow::Result<(Vec<Lyrics>, bool)> {
        let Some(base) = lyrics_proxy(std::env::var("JOKER_LYRICS_SERVER").ok().as_deref()) else {
            return Ok((vec![], true));
        };
        if self
            .proxy_down
            .lock()
            .unwrap()
            .is_some_and(|at| at.elapsed() < PROXY_RETRY)
        {
            return Ok((vec![], false));
        }
        let sent = self
            .http
            .post(format!("{base}v2/lyrics"))
            .header(
                reqwest::header::USER_AGENT,
                concat!("joker-tool/", env!("CARGO_PKG_VERSION")),
            )
            .form(&stream_form(q))
            .timeout(Duration::from_secs(6))
            .send()
            .await;
        let resp = match sent {
            Ok(resp) => resp,
            Err(error) => {
                *self.proxy_down.lock().unwrap() = Some(std::time::Instant::now());
                return Err(error.into());
            }
        };
        let status = resp.status();
        if status == reqwest::StatusCode::NOT_FOUND || status.is_server_error() {
            *self.proxy_down.lock().unwrap() = Some(std::time::Instant::now());
        }
        let body = resp.error_for_status()?.text().await?;
        let dur_ms = q.duration.unwrap_or(0) as i32 * 1000;
        Ok((from_stream(&body, dur_ms), stream_clean(&body)))
    }

    fn remember(&self, video_id: &str, set: &LyricsSet) {
        let mut recent = self.recent.lock().unwrap();
        recent.retain(|(id, _)| id != video_id);
        if recent.len() == RECENT {
            recent.pop_front();
        }
        recent.push_back((video_id.to_owned(), set.clone()));
    }

    async fn fetch_netease(&self, q: &Query<'_>) -> anyhow::Result<Vec<Lyrics>> {
        let Some(duration) = q.duration.filter(|d| *d > 0) else {
            return Ok(vec![]);
        };
        if q.bare_song.trim().is_empty() || q.main_artist.trim().is_empty() {
            return Ok(vec![]);
        }
        let dur_ms = duration as i32 * 1000;
        let query = format!("{} {}", q.bare_song, q.main_artist);
        let get = |path: &str| {
            self.http
                .get(format!("{NETEASE}{path}"))
                .header(reqwest::header::REFERER, NETEASE)
                .header(reqwest::header::USER_AGENT, "Mozilla/5.0")
                .timeout(Duration::from_secs(5))
        };
        let found: Value = get("/api/cloudsearch/pc")
            .query(&[("s", query.as_str()), ("type", "1"), ("limit", "10")])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let Some(id) = netease_pick(
            &found["result"]["songs"],
            q.bare_song,
            q.main_artist,
            dur_ms,
        ) else {
            return Ok(vec![]);
        };
        let lyric: Value = get("/api/song/lyric/v1")
            .query(&[
                ("id", id.to_string().as_str()),
                ("lv", "-1"),
                ("tv", "-1"),
                ("rv", "-1"),
            ])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(netease_lyrics(&lyric, dur_ms))
    }

    async fn fetch_unison(&self, q: &Query<'_>) -> anyhow::Result<Vec<Lyrics>> {
        if q.video_id.is_empty() {
            return Ok(vec![]);
        }
        let mut params = vec![
            ("v", q.video_id.to_owned()),
            ("song", q.song.to_owned()),
            ("artist", q.artist.to_owned()),
            ("duration", q.duration.unwrap_or(0).to_string()),
        ];
        if let Some(a) = q.album {
            params.push(("album", a.to_owned()));
        }
        let resp = self
            .http
            .get(UNISON_API)
            .query(&params)
            .timeout(Duration::from_secs(10))
            .send()
            .await?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(vec![]);
        }
        let v: Value = resp.error_for_status()?.json().await?;
        Ok(from_unison(
            &v["data"],
            q.duration.unwrap_or(0) as i32 * 1000,
        ))
    }

    async fn fetch_lrclib(&self, q: &Query<'_>) -> anyhow::Result<Vec<Lyrics>> {
        if q.bare_song.is_empty() || q.duration.is_none_or(|duration| duration == 0) {
            return Ok(vec![]);
        }
        let dur_ms = q.duration.unwrap_or(0) as i32 * 1000;
        let free = format!("{} {}", q.main_artist, q.bare_song)
            .trim()
            .to_owned();
        let mut attempts: Vec<Vec<(&str, &str)>> = Vec::new();
        if !q.main_artist.is_empty() {
            attempts.push(vec![
                ("track_name", q.bare_song),
                ("artist_name", q.main_artist),
            ]);
        }
        attempts.push(vec![("q", free.as_str())]);
        if !q.song.is_empty() && q.song != q.bare_song {
            attempts.push(vec![("track_name", q.song), ("artist_name", q.artist)]);
        }
        let mut last_error = None;
        let mut answered = false;
        for params in attempts {
            match self.search_lrclib(&params).await {
                Ok(hits) => {
                    answered = true;
                    let found = from_lrclib(&hits, dur_ms);
                    if !found.is_empty() {
                        return Ok(found);
                    }
                }
                Err(error) => last_error = Some(error),
            }
        }
        match (answered, last_error) {
            (false, Some(error)) => Err(error),
            _ => Ok(vec![]),
        }
    }

    async fn search_lrclib(&self, params: &[(&str, &str)]) -> anyhow::Result<Vec<Value>> {
        Ok(self
            .http
            .get(LRCLIB_SEARCH)
            .query(params)
            .header(
                reqwest::header::USER_AGENT,
                concat!("Joker-Tool/", env!("CARGO_PKG_VERSION")),
            )
            .timeout(Duration::from_secs(10))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }
}

fn netease_pick(songs: &Value, song: &str, artist: &str, dur_ms: i32) -> Option<u64> {
    let want = artist.trim().to_lowercase();
    let title = song.trim().to_lowercase();
    let names = |v: &Value| -> Vec<String> {
        v.as_array().map_or_default(|a| {
            a.iter()
                .filter_map(|n| n.as_str())
                .map(|n| n.trim().to_lowercase())
                .collect()
        })
    };
    songs
        .as_array()?
        .iter()
        .filter(|s| {
            s["dt"]
                .as_i64()
                .is_some_and(|dt| (dt as i32 - dur_ms).abs() <= 3000)
        })
        .filter(|s| {
            s["ar"].as_array().is_some_and(|artists| {
                artists.iter().any(|a| {
                    let mut all = vec![a["name"].as_str().unwrap_or("").trim().to_lowercase()];
                    all.extend(names(&a["alias"]));
                    all.extend(names(&a["tns"]));
                    all.iter().any(|n| {
                        !n.is_empty()
                            && (*n == want || n.contains(&want) || want.contains(n.as_str()))
                    })
                })
            })
        })
        .filter(|s| {
            let mut all = vec![s["name"].as_str().unwrap_or("").trim().to_lowercase()];
            all.extend(names(&s["alia"]));
            all.extend(names(&s["tns"]));
            all.iter()
                .any(|n| !n.is_empty() && (n.contains(&title) || title.contains(n.as_str())))
        })
        .find_map(|s| s["id"].as_u64())
}

fn netease_text(text: &str) -> String {
    text.split('\n')
        .map(|raw| {
            let line = raw.trim();
            let Some(object) = line
                .starts_with('{')
                .then(|| serde_json::from_str::<Value>(line).ok())
                .flatten()
            else {
                return raw.to_owned();
            };
            let Some(parts) = object["c"].as_array() else {
                return raw.to_owned();
            };
            let words: String = parts.iter().filter_map(|p| p["tx"].as_str()).collect();
            match object["t"].as_i64().filter(|t| *t >= 0) {
                Some(ms) => format!(
                    "[{:02}:{:02}.{:02}]{words}",
                    ms / 60_000,
                    ms / 1000 % 60,
                    ms % 1000 / 10
                ),
                None => words,
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn drop_plain(set: &mut LyricsSet) -> bool {
    let before = set.sources.len();
    set.sources.retain(|lyrics| !lyrics.provider.is_plain());
    set.sources.len() != before
}

pub fn strip_json_lines(set: &mut LyricsSet) -> bool {
    let before: usize = set.sources.iter().map(|l| l.lines.len()).sum();
    for lyrics in &mut set.sources {
        lyrics
            .lines
            .retain(|line| !line.text.trim_start().starts_with("{\"t\":"));
    }
    set.sources.retain(usable);
    before != set.sources.iter().map(|l| l.lines.len()).sum::<usize>()
}

fn netease_lyrics(v: &Value, dur_ms: i32) -> Vec<Lyrics> {
    let text = v["lrc"]["lyric"].as_str().unwrap_or("").trim();
    if text.is_empty()
        || v["pureMusic"].as_bool().unwrap_or(false)
        || text.contains("纯音乐，请欣赏")
    {
        return vec![];
    }
    let text = netease_text(text);
    let mut lines = parse_lrc(&text, dur_ms);
    let timed = lines.iter().any(|l| l.start > 0);
    if !timed {
        lines = parse_plain(&text)
            .into_iter()
            .filter(|l| !is_credit_line(l.text.trim()))
            .collect();
        if lines.iter().all(|l| l.text.trim().is_empty()) {
            return vec![];
        }
    }
    let provider = if timed {
        Provider::NeteaseSynced
    } else {
        Provider::NeteasePlain
    };
    Lyrics::new(provider, lines, None, vec![])
        .into_iter()
        .collect()
}

fn stream_form(q: &Query) -> Vec<(&'static str, String)> {
    let mut form = vec![("videoId", q.video_id.to_owned())];
    if !q.song.is_empty() {
        form.push(("song", q.song.to_owned()));
    }
    if !q.artist.is_empty() {
        form.push(("artist", q.artist.to_owned()));
    }
    if let Some(d) = q.duration.filter(|d| *d > 0) {
        form.push(("duration", d.to_string()));
    }
    if let Some(a) = q.album {
        form.push(("album", a.to_owned()));
    }
    form.push(("alwaysFetchMetadata", "false".to_owned()));
    form
}

fn lyrics_proxy(var: Option<&str>) -> Option<String> {
    let url = match var.map(str::trim) {
        None => LYRICS_PROXY,
        Some(v) if v.is_empty() || v.eq_ignore_ascii_case("off") => return None,
        Some(v) => v,
    };
    Some(if url.ends_with('/') {
        url.to_owned()
    } else {
        format!("{url}/")
    })
}

fn stream_clean(body: &str) -> bool {
    let (mut answered, mut error) = (false, false);
    for line in body.lines() {
        match line.strip_prefix("event:").map(str::trim) {
            Some("metadata" | "done") => answered = true,
            Some("error") => error = true,
            _ => {}
        }
    }
    answered && !error
}

fn from_stream(body: &str, dur_ms: i32) -> Vec<Lyrics> {
    let mut out: Vec<Lyrics> = Vec::new();
    let mut dur_ms = dur_ms;
    for block in body.split("\n\n").flat_map(|b| b.split("\r\n\r\n")) {
        let mut event = "";
        let mut data = String::new();
        for line in block.lines() {
            if let Some(e) = line.strip_prefix("event:") {
                event = e.trim();
            } else if let Some(d) = line.strip_prefix("data:") {
                data.push_str(d.trim());
            }
        }
        if data.is_empty() || data == "[DONE]" {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&data) else {
            continue;
        };
        if event == "metadata" {
            if let Some(d) = v["duration"]
                .as_str()
                .and_then(|d| d.parse::<f64>().ok())
                .or_else(|| v["duration"].as_f64())
            {
                dur_ms = (d * 1000.0) as i32;
            }
            continue;
        }
        let r = &v["results"];
        let text = |k: &str| r[k].as_str().filter(|s| !s.is_empty());
        let found = match v["provider"].as_str().unwrap_or_default() {
            "kugou" => text("lyrics")
                .and_then(|t| serde_json::from_str::<Value>(t).ok())
                .and_then(|j| j["lyrics"].as_str().map(str::to_owned))
                .and_then(|t| {
                    let songwriters = lrc_songwriters(&t);
                    Lyrics::new(
                        Provider::LegatoSynced,
                        parse_lrc(&t, dur_ms),
                        None,
                        songwriters,
                    )
                }),
            "golyrics" => text("lyrics").and_then(|raw| {
                let ttml = serde_json::from_str::<Value>(raw)
                    .ok()
                    .and_then(|j| j["ttml"].as_str().map(str::to_owned))
                    .unwrap_or_else(|| raw.to_owned());
                let t = parse_ttml(&ttml);
                Lyrics::new(Provider::BLyricsSynced, t.lines, t.language, vec![])
            }),
            "binimum" => text("lyrics").and_then(|raw| {
                let t = parse_ttml(raw);
                Lyrics::new(Provider::BinimumSynced, t.lines, t.language, vec![])
            }),
            _ => None,
        };
        if let Some(l) = found {
            out.retain(|o| o.provider != l.provider);
            out.push(l);
        }
    }
    out
}

fn from_unison(data: &Value, dur_ms: i32) -> Vec<Lyrics> {
    let (Some(format), Some(text)) = (data["format"].as_str(), data["lyrics"].as_str()) else {
        return vec![];
    };
    let language = data["language"].as_str().map(str::to_owned);
    let lyrics = match format {
        "ttml" => {
            let t = parse_ttml(text);
            let provider = if t.word_synced {
                Provider::UnisonWord
            } else {
                Provider::UnisonSynced
            };
            Lyrics::new(provider, t.lines, t.language.or(language), vec![])
        }
        "lrc" => {
            let lines = parse_lrc(text, dur_ms);
            Lyrics::new(
                Provider::UnisonSynced,
                lines,
                language,
                lrc_songwriters(text),
            )
        }
        "plain" => Lyrics::new(Provider::UnisonPlain, parse_plain(text), language, vec![]),
        _ => None,
    };
    lyrics.into_iter().collect()
}

type OpenSpan = (Option<String>, Option<(i32, i32)>);

pub struct Ttml {
    pub lines: Vec<Line>,
    pub word_synced: bool,
    pub language: Option<String>,
}

pub fn ttml_time(t: &str) -> i32 {
    let t = t.trim();
    if t.is_empty() {
        return 0;
    }
    for (suffix, mul) in [
        ("ms", 1.0),
        ("h", 3_600_000.0),
        ("m", 60_000.0),
        ("s", 1000.0),
    ] {
        if let Some(n) = t.strip_suffix(suffix)
            && !n.is_empty()
            && n.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        {
            return (n.parse::<f64>().unwrap_or(0.0) * mul).round() as i32;
        }
    }
    let s: Vec<f64> = t
        .split(':')
        .map(|p| {
            p.chars()
                .filter(|c| c.is_ascii_digit() || *c == '.')
                .collect::<String>()
                .parse::<f64>()
                .unwrap_or(0.0)
        })
        .collect();
    let ms = match s.len() {
        1 => s[0] * 1000.0,
        2 => s[0].trunc() * 60_000.0 + s[1] * 1000.0,
        3 => s[0].trunc() * 3_600_000.0 + s[1].trunc() * 60_000.0 + s[2] * 1000.0,
        _ => 0.0,
    };
    ms.round() as i32
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

fn xml_attr(attrs: &str, name: &str) -> Option<String> {
    let mut from = 0;
    while let Some(found) = attrs[from..].find(name) {
        let at = from + found;
        let boundary = attrs[..at]
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace() || c == ':');
        if boundary
            && let Some(value) = attrs[at + name.len()..]
                .trim_start()
                .strip_prefix('=')
                .map(str::trim_start)
                .and_then(|rest| rest.strip_prefix('"'))
            && let Some(close) = value.find('"')
        {
            return Some(xml_unescape(&value[..close]));
        }
        from = at + 1;
    }
    None
}

static TT_LANGUAGE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r#"<tt\b[^>]*?\blang\s*=\s*"([^"]+)""#).unwrap());
static PARAGRAPH: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?s)<p\b([^>]*)>(.*?)</p>").unwrap());
static TOKEN: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?s)<(/?)span\b([^>]*?)(/?)>|<br\s*/?>|<[^>]+>|([^<]+)").unwrap()
});

pub fn parse_ttml(text: &str) -> Ttml {
    let text = text.replace("\\\"", "\"");
    let language = TT_LANGUAGE.captures(&text).map(|c| c[1].to_owned());
    let mut lines = Vec::new();
    let mut word_synced = false;
    for p in PARAGRAPH.captures_iter(&text) {
        let attrs = &p[1];
        let start = xml_attr(attrs, "begin").map_or(0, |t| ttml_time(&t));
        let end = xml_attr(attrs, "end").map_or(start, |t| ttml_time(&t));
        let agent = xml_attr(attrs, "agent");
        let mut stack: Vec<OpenSpan> = Vec::new();
        let mut parts: Vec<Part> = Vec::new();
        let mut plain = String::new();
        for t in TOKEN.captures_iter(&p[2]) {
            if let Some(body) = t.get(4) {
                let body = xml_unescape(body.as_str());
                let role_has = |words: &[&str]| {
                    stack.iter().any(|(r, _)| {
                        r.as_deref()
                            .is_some_and(|r| words.iter().any(|word| r.contains(word)))
                    })
                };
                if role_has(&["translation", "roman", "translit"]) {
                    continue;
                }
                let bg = stack
                    .iter()
                    .any(|(r, _)| r.as_deref().is_some_and(|r| r.contains("bg")));
                match stack.iter().rev().find_map(|(_, timing)| *timing) {
                    Some((s, e)) if !body.trim().is_empty() => parts.push(Part {
                        start: s,
                        dur: (e - s).max(0),
                        text: body,
                        bg,
                    }),
                    _ => {
                        if let Some(last) = parts.last_mut() {
                            if body.trim().is_empty() && !last.text.ends_with(' ') {
                                last.text.push(' ');
                            }
                        } else if !bg {
                            plain.push_str(&body);
                        }
                    }
                }
            } else if t.get(2).is_some() {
                if &t[1] == "/" {
                    stack.pop();
                } else if &t[3] != "/" {
                    let a = &t[2];
                    let timing = match (xml_attr(a, "begin"), xml_attr(a, "end")) {
                        (Some(b), Some(e)) => Some((ttml_time(&b), ttml_time(&e))),
                        _ => None,
                    };
                    stack.push((xml_attr(a, "role"), timing));
                }
            }
        }
        let sung: Vec<&Part> = parts.iter().filter(|x| !x.bg).collect();
        let mut line_text: String = sung.iter().map(|x| x.text.as_str()).collect();
        if line_text.trim().is_empty() {
            line_text = plain;
        }
        let line_text = line_text.split_whitespace().collect::<Vec<_>>().join(" ");
        if line_text.is_empty() {
            continue;
        }
        word_synced |= !parts.is_empty();
        lines.push(Line {
            start,
            dur: (end - start).max(0),
            text: line_text,
            parts,
            agent,
            ..Default::default()
        });
    }
    Ttml {
        lines,
        word_synced,
        language,
    }
}

fn from_lrclib(hits: &[Value], dur_ms: i32) -> Vec<Lyrics> {
    let off = |h: &Value| {
        h["duration"]
            .as_f64()
            .map_or(i32::MAX, |d| ((d * 1000.0) as i32 - dur_ms).abs())
    };
    let text = |h: &Value, k: &str| {
        h[k].as_str()
            .filter(|t| !t.trim().is_empty())
            .map(str::to_owned)
    };
    let Some(best) = hits
        .iter()
        .filter(|h| h["instrumental"] != true && off(h) <= 3000)
        .min_by_key(|h| (text(h, "syncedLyrics").is_none(), off(h)))
    else {
        return vec![];
    };
    if let Some(synced) = text(best, "syncedLyrics")
        && let Some(lyrics) = Lyrics::new(
            Provider::LrclibSynced,
            parse_lrc(&synced, dur_ms),
            None,
            lrc_songwriters(&synced),
        )
    {
        return vec![lyrics];
    }
    text(best, "plainLyrics")
        .and_then(|plain| Lyrics::new(Provider::LrclibPlain, parse_plain(&plain), None, vec![]))
        .into_iter()
        .collect()
}

const WRITER_TAGS: &[&str] = &[
    "词",
    "詞",
    "作词",
    "作詞",
    "曲",
    "作曲",
    "词曲",
    "詞曲",
    "作词作曲",
    "作詞作曲",
    "writtenby",
    "lyricsby",
    "composedby",
    "lyricist",
    "composer",
];
const CREDIT_TAGS: &[&str] = &[
    "编曲",
    "編曲",
    "和声",
    "和聲",
    "混音",
    "吉他",
    "制作人",
    "製作人",
    "演唱",
    "原唱",
    "翻唱",
    "后期",
    "後期",
    "和音",
    "录音",
    "錄音",
    "策划",
    "策劃",
    "伴奏",
    "美工",
    "海报",
    "海報",
    "旁白",
    "producedby",
    "arrangedby",
    "mixing",
    "mastering",
    "vocal",
    "vocals",
    "guitar",
    "bass",
    "drums",
    "producer",
    "arranger",
];
const CREDIT_SUFFIXES: &[char] = &['词', '詞', '曲', '声', '聲', '音'];

fn norm_tag(t: &str) -> String {
    t.to_lowercase().split_whitespace().collect()
}

fn is_credit_tag(t: &str) -> bool {
    WRITER_TAGS.contains(&t)
        || CREDIT_TAGS.contains(&t)
        || (t.chars().count() <= 4 && t.ends_with(CREDIT_SUFFIXES))
}

fn tag_pieces(n: &str) -> Vec<String> {
    let no_latin: String = n.chars().filter(|c| !c.is_ascii_lowercase()).collect();
    no_latin
        .split(['/', '&', '、', ',', '，', '・', '·'])
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn is_credit_label(t: &str) -> bool {
    let n = norm_tag(t);
    if WRITER_TAGS.contains(&n.as_str()) || CREDIT_TAGS.contains(&n.as_str()) {
        return true;
    }
    let pieces = tag_pieces(&n);
    !pieces.is_empty() && pieces.iter().all(|p| is_credit_tag(p))
}

fn is_writer_label(t: &str) -> bool {
    let n = norm_tag(t);
    WRITER_TAGS.contains(&n.as_str())
        || (is_credit_label(t)
            && tag_pieces(&n)
                .iter()
                .any(|p| WRITER_TAGS.contains(&p.as_str())))
}

fn split_label(t: &str) -> Option<(&str, &str)> {
    let i = t.find([':', '：'])?;
    let sep = t[i..].chars().next()?.len_utf8();
    let (name, rest) = (&t[..i], t[i + sep..].trim_start());
    (!name.is_empty() && !rest.is_empty()).then_some((name, rest))
}

fn is_credit_line(t: &str) -> bool {
    split_label(t.trim()).is_some_and(|(name, _)| is_credit_label(name))
}

fn split_names(t: &str) -> Vec<String> {
    t.split(['/', '、', '，', ','])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn writers_on(t: &str) -> Vec<String> {
    match split_label(t.trim()) {
        Some((name, rest)) if is_writer_label(name) => split_names(rest),
        _ => vec![],
    }
}

fn dedup(names: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for n in names {
        let n = n.trim().to_owned();
        if !n.is_empty() && !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

fn lrc_time(t: &str) -> i32 {
    let p: Vec<&str> = t.split(':').collect();
    let s = match p.len() {
        1 => p[0].parse::<f64>().unwrap_or(0.0) * 1000.0,
        2 => {
            p[0].parse::<f64>().unwrap_or(0.0).trunc() * 60_000.0
                + p[1].parse::<f64>().unwrap_or(0.0) * 1000.0
        }
        3 => {
            p[0].parse::<f64>().unwrap_or(0.0).trunc() * 3_600_000.0
                + p[1].parse::<f64>().unwrap_or(0.0).trunc() * 60_000.0
                + p[2].parse::<f64>().unwrap_or(0.0) * 1000.0
        }
        _ => 0.0,
    };
    s.round() as i32
}

const LRC_META_TAGS: &[&str] = &[
    "ti", "ar", "al", "au", "lr", "length", "by", "offset", "re", "tool", "ve", "#",
];

fn line_stamps(s: &str) -> Vec<(std::ops::Range<usize>, &str)> {
    stamps(s, '[', ']')
}

fn word_stamps(s: &str) -> Vec<(std::ops::Range<usize>, &str)> {
    stamps(s, '<', '>')
}

fn stamps(s: &str, open: char, close: char) -> Vec<(std::ops::Range<usize>, &str)> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(o) = s[i..].find(open) {
        let o = i + o;
        let Some(c) = s[o + 1..].find(close) else {
            break;
        };
        let inner = &s[o + 1..o + 1 + c];
        let is_time = inner.split_once(':').is_some_and(|(m, sec)| {
            !m.is_empty()
                && m.bytes().all(|b| b.is_ascii_digit())
                && sec.split_once('.').is_some_and(|(a, b)| {
                    !a.is_empty()
                        && !b.is_empty()
                        && a.bytes().chain(b.bytes()).all(|b| b.is_ascii_digit())
                })
        });
        if is_time {
            out.push((o..o + c + 2, inner));
            i = o + c + 2;
        } else {
            i = o + open.len_utf8();
        }
    }
    out
}

fn remove_ranges(s: &str, ranges: &[(std::ops::Range<usize>, &str)]) -> String {
    let mut out = String::with_capacity(s.len());
    let mut at = 0;
    for (r, _) in ranges {
        out.push_str(&s[at..r.start]);
        at = r.end;
    }
    out.push_str(&s[at..]);
    out
}

fn is_json_meta_line(t: &str) -> bool {
    let t = t.trim();
    let t = match t.rfind(']') {
        Some(i) if t.starts_with('[') && !t.starts_with("[{") => t[i + 1..].trim(),
        _ => t,
    };
    t.starts_with('{')
        && t.ends_with('}')
        && serde_json::from_str::<Value>(t)
            .is_ok_and(|v| v.get("c").is_some() || v.get("t").is_some())
}

pub fn parse_lrc(text: &str, song_ms: i32) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut meta: HashMap<String, String> = HashMap::new();
    for raw in text.split('\n') {
        let line = raw.trim();
        if is_json_meta_line(line) {
            continue;
        }
        if let Some(inner) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
            && let Some((tag, value)) = inner.split_once(':')
            && !tag.is_empty()
            && tag.chars().all(|c| c.is_alphanumeric() || c == '_')
            && LRC_META_TAGS.contains(&tag)
        {
            meta.insert(tag.to_owned(), value.to_owned());
            continue;
        }

        let stamps = line_stamps(line);
        if stamps.is_empty() {
            continue;
        }
        let times: Vec<i32> = stamps.iter().map(|(_, time)| lrc_time(time)).collect();
        let start = *times.iter().min().unwrap_or(&0);
        let end = *times.iter().max().unwrap_or(&start);
        let content = remove_ranges(line, &stamps).trim().to_owned();
        let content = match content.rfind("[bg:") {
            Some(index) if content[index..].trim_end().ends_with(']') => {
                let background = content[index + 4..].trim_end();
                format!(
                    "{}{}",
                    &content[..index],
                    &background[..background.len().saturating_sub(1)]
                )
            }
            _ => content,
        };
        let plain = remove_ranges(&content, &word_stamps(&content))
            .trim()
            .to_owned();
        if plain.is_empty() || is_credit_line(&plain) {
            continue;
        }
        lines.push(Line {
            start,
            dur: end - start,
            text: plain,
            ..Default::default()
        });
    }

    for index in 0..lines.len() {
        let next_start = lines.get(index + 1).map_or(song_ms, |line| line.start);
        let line = &mut lines[index];
        if line.dur <= 0 {
            line.dur = (next_start - line.start).max(0);
        }
    }

    if let Some(offset) = meta.get("offset") {
        let offset = (offset.trim().parse::<f64>().unwrap_or(0.0) * 1000.0) as i32;
        for line in &mut lines {
            line.start -= offset;
        }
    }
    lines
}

fn lrc_songwriters(text: &str) -> Vec<String> {
    let mut n = Vec::new();
    for s in text.split('\n') {
        let e = s.trim();
        if let Some(inner) = e.strip_prefix('[').and_then(|r| r.strip_suffix(']'))
            && let Some((tag, val)) = inner.split_once(':')
            && (tag == "au" || tag == "lr")
        {
            n.extend(split_names(val));
            continue;
        }
        let ls = line_stamps(e);
        if !ls.is_empty() {
            let o = remove_ranges(e, &ls);
            let o = match o.rfind("[bg:") {
                Some(i) => o[..i].to_owned(),
                None => o,
            };
            n.extend(writers_on(&remove_ranges(&o, &word_stamps(&o))));
        }
    }
    dedup(n)
}

pub fn parse_plain(text: &str) -> Vec<Line> {
    text.split('\n')
        .filter(|s| !is_json_meta_line(s))
        .map(|s| Line {
            text: s.to_owned(),
            ..Default::default()
        })
        .collect()
}

#[cfg(test)]
pub fn plain_words(l: &Lyrics) -> String {
    l.lines
        .iter()
        .filter(|l| !l.instrumental)
        .map(|l| l.text.trim())
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod port_tests;
