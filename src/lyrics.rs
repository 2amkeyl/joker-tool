use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

const LRCLIB_SEARCH: &str = "https://lrclib.net/api/search";
const UNISON_API: &str = "https://unison.betterlyrics.org/lyrics";
const NETEASE: &str = "https://music.163.com";
const LYRICS_PROXY: &str = "https://ytm-rs-lyrics.grapedjuice.workers.dev/";
const PROXY_RETRY: Duration = Duration::from_secs(60);
const GOOGLE_TRANSLATE: &str = "https://translate.googleapis.com/translate_a/single";

const ROMAN_BUDGET: Duration = Duration::from_millis(2000);
const ROMAN_PARALLEL: usize = 10;
const ROMAN_MAX_LINES: usize = 400;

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
    pub romanization: Option<String>,
    pub timed_roman: Vec<Part>,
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

pub struct Client {
    http: reqwest::Client,
    proxy_down: std::sync::Mutex<Option<std::time::Instant>>,
    recent: std::sync::Mutex<std::collections::VecDeque<(String, LyricsSet)>>,
    disk: std::sync::Arc<crate::lyrics_cache::DiskCache>,
}

const RECENT: usize = 8;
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
        youtube: impl Future<Output = anyhow::Result<Option<String>>>,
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
            if self.add_romanization(&mut set).await {
                let (disk, id, kept) = (self.disk.clone(), q.video_id.to_owned(), set.clone());
                let _ =
                    tokio::task::spawn_blocking(move || disk.store(&id, &kept, crate::unix_secs()))
                        .await;
            }
            if !set.sources.is_empty() {
                self.remember(q.video_id, &set);
            }
            return Ok(set);
        }

        let (stream, unison, lrclib, netease, youtube) = tokio::join!(
            self.fetch_stream(q),
            self.fetch_unison(q),
            self.fetch_lrclib(q),
            self.fetch_netease(q),
            youtube
        );
        let mut sources = Vec::new();
        let mut all_ok = true;
        match stream {
            Ok((found, clean)) => {
                all_ok &= clean;
                sources.extend(found);
            }
            Err(error) => {
                all_ok = false;
                log::info!("Better Lyrics: {error:#}");
            }
        }
        for (name, found) in [("Unison", unison), ("LRCLIB", lrclib), ("NetEase", netease)] {
            match found {
                Ok(found) => sources.extend(found),
                Err(error) => {
                    all_ok = false;
                    log::info!("{name}: {error:#}");
                }
            }
        }
        match youtube {
            Ok(Some(text)) => {
                sources.extend(Lyrics::new(
                    Provider::YoutubePlain,
                    parse_plain(&text),
                    None,
                    vec![],
                ));
            }
            Ok(None) => {}
            Err(error) => {
                all_ok = false;
                log::info!("YouTube lyrics: {error:#}");
            }
        }
        let mut seen = Vec::new();
        sources.retain(|l| {
            let new = !seen.contains(&l.provider);
            seen.push(l.provider);
            new
        });
        let mut set = LyricsSet { sources };
        self.add_romanization(&mut set).await;

        if crate::lyrics_cache::cacheable(all_ok, q.duration) {
            let (disk, id, kept) = (self.disk.clone(), q.video_id.to_owned(), set.clone());
            let _ = tokio::task::spawn_blocking(move || disk.store(&id, &kept, crate::unix_secs()))
                .await;
        } else {
            log::info!("lyrics: {} not kept (a source failed)", q.video_id);
        }
        if !set.sources.is_empty() && all_ok {
            self.remember(q.video_id, &set);
        }
        Ok(set)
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

    async fn add_romanization(&self, set: &mut LyricsSet) -> bool {
        use futures_util::StreamExt;

        let mut wanted: Vec<String> = Vec::new();
        for lyrics in &set.sources {
            for line in &lyrics.lines {
                if line.romanization.is_none()
                    && !line.instrumental
                    && needs_romanization(&line.text)
                    && !wanted.contains(&line.text)
                {
                    wanted.push(line.text.clone());
                }
            }
        }
        wanted.truncate(ROMAN_MAX_LINES);
        if wanted.is_empty() {
            return false;
        }

        let done = std::sync::Mutex::new(HashMap::<String, String>::new());
        let work = futures_util::stream::iter(wanted).for_each_concurrent(ROMAN_PARALLEL, |text| {
            let done = &done;
            async move {
                match self.google_romanize(&text).await {
                    Ok(Some(roman)) => {
                        done.lock().unwrap().insert(text, roman);
                    }
                    Ok(None) => {}
                    Err(error) => log::info!("romanization: {error:#}"),
                }
            }
        });
        if tokio::time::timeout(ROMAN_BUDGET, work).await.is_err() {
            log::info!("romanization: out of time, keeping the lines done so far");
        }

        let done = done.into_inner().unwrap_or_default();
        let mut changed = false;
        for lyrics in &mut set.sources {
            for line in &mut lyrics.lines {
                if line.romanization.is_none()
                    && let Some(roman) = done.get(&line.text)
                {
                    line.romanization = Some(roman.clone());
                    changed = true;
                }
            }
        }
        changed
    }

    async fn google_romanize(&self, text: &str) -> anyhow::Result<Option<String>> {
        let body: Value = self
            .http
            .get(GOOGLE_TRANSLATE)
            .query(&[
                ("client", "gtx"),
                ("sl", "auto"),
                ("tl", "en"),
                ("dt", "t"),
                ("dt", "rm"),
                ("q", text),
            ])
            .timeout(Duration::from_secs(6))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(google_romanization(&body).filter(|r| !r.trim().eq_ignore_ascii_case(text.trim())))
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
        v.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|n| n.as_str())
                    .map(|n| n.trim().to_lowercase())
                    .collect()
            })
            .unwrap_or_default()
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

fn netease_lyrics(v: &Value, dur_ms: i32) -> Vec<Lyrics> {
    let text = v["lrc"]["lyric"].as_str().unwrap_or("").trim();
    if text.is_empty()
        || v["pureMusic"].as_bool().unwrap_or(false)
        || text.contains("纯音乐，请欣赏")
    {
        return vec![];
    }
    let mut lines = parse_lrc(text, dur_ms);
    let timed = lines.iter().any(|l| l.start > 0);
    if !timed {
        lines = parse_plain(text);
    }
    if timed
        && let Some(roman) = v["romalrc"]["lyric"]
            .as_str()
            .filter(|r| !r.trim().is_empty())
    {
        let roman = parse_lrc(roman, dur_ms);
        for line in &mut lines {
            if let Some(r) = roman
                .iter()
                .find(|r| (r.start - line.start).abs() <= 300 && !r.text.trim().is_empty())
            {
                line.romanization = Some(r.text.trim().to_owned());
            }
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

fn is_latin(c: char) -> bool {
    matches!(c as u32,
        0..=0x24F | 0x1E00..=0x1EFF | 0x2C60..=0x2C7F | 0xA720..=0xA7FF | 0xFF21..=0xFF5A)
}

pub fn needs_romanization(text: &str) -> bool {
    text.chars().any(|c| c.is_alphabetic() && !is_latin(c))
}

fn google_romanization(body: &Value) -> Option<String> {
    let parts: Vec<&str> = body
        .get(0)?
        .as_array()?
        .iter()
        .filter(|segment| segment.get(0).is_none_or(Value::is_null))
        .filter_map(|segment| segment.get(3).or_else(|| segment.get(2))?.as_str())
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(" "))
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
    let re = regex::Regex::new(&format!(
        r#"(?:^|[\s:]){}\s*=\s*"([^"]*)""#,
        regex::escape(name)
    ))
    .ok()?;
    re.captures(attrs).map(|c| xml_unescape(&c[1]))
}

fn ttml_transliterations(text: &str) -> HashMap<String, String> {
    let mut found = HashMap::new();
    let Ok(block) = regex::Regex::new(r"(?s)<transliterations\b.*?</transliterations>") else {
        return found;
    };
    let Some(block) = block.find(text) else {
        return found;
    };
    let entry =
        regex::Regex::new(r#"(?s)<text\b[^>]*\bfor\s*=\s*"([^"]+)"[^>]*>(.*?)</text>"#).unwrap();
    let tag = regex::Regex::new(r"<[^>]+>").unwrap();
    for e in entry.captures_iter(block.as_str()) {
        let line = xml_unescape(&tag.replace_all(&e[2], " "));
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !line.is_empty() {
            found.insert(e[1].to_owned(), line);
        }
    }
    found
}

pub fn parse_ttml(text: &str) -> Ttml {
    let text = text.replace("\\\"", "\"");
    let language = regex::Regex::new(r#"<tt\b[^>]*?\blang\s*=\s*"([^"]+)""#)
        .ok()
        .and_then(|re| re.captures(&text).map(|c| c[1].to_owned()));
    let keyed = ttml_transliterations(&text);
    let paragraph = regex::Regex::new(r"(?s)<p\b([^>]*)>(.*?)</p>").unwrap();
    let token =
        regex::Regex::new(r"(?s)<(/?)span\b([^>]*?)(/?)>|<br\s*/?>|<[^>]+>|([^<]+)").unwrap();
    let mut lines = Vec::new();
    let mut word_synced = false;
    for p in paragraph.captures_iter(&text) {
        let attrs = &p[1];
        let start = xml_attr(attrs, "begin").map_or(0, |t| ttml_time(&t));
        let end = xml_attr(attrs, "end").map_or(start, |t| ttml_time(&t));
        let agent = xml_attr(attrs, "agent");
        let mut stack: Vec<OpenSpan> = Vec::new();
        let mut parts: Vec<Part> = Vec::new();
        let mut plain = String::new();
        let mut roman_parts: Vec<Part> = Vec::new();
        let mut roman_plain = String::new();
        let key = xml_attr(attrs, "key");
        for t in token.captures_iter(&p[2]) {
            if let Some(body) = t.get(4) {
                let body = xml_unescape(body.as_str());
                let role_has = |words: &[&str]| {
                    stack.iter().any(|(r, _)| {
                        r.as_deref()
                            .is_some_and(|r| words.iter().any(|word| r.contains(word)))
                    })
                };
                if role_has(&["translation"]) {
                    continue;
                }
                if role_has(&["roman", "translit"]) {
                    match stack.iter().rev().find_map(|(_, timing)| *timing) {
                        Some((s, e)) if !body.trim().is_empty() => roman_parts.push(Part {
                            start: s,
                            dur: (e - s).max(0),
                            text: body,
                            bg: false,
                        }),
                        _ => {
                            if let Some(last) = roman_parts.last_mut() {
                                if body.trim().is_empty() && !last.text.ends_with(' ') {
                                    last.text.push(' ');
                                }
                            } else {
                                roman_plain.push_str(&body);
                            }
                        }
                    }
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
        let roman_text: String = if roman_parts.is_empty() {
            roman_plain
        } else {
            roman_parts.iter().map(|x| x.text.as_str()).collect()
        };
        let roman_text = roman_text.split_whitespace().collect::<Vec<_>>().join(" ");
        let romanization = Some(roman_text)
            .filter(|r| !r.is_empty())
            .or_else(|| key.and_then(|k| keyed.get(&k).cloned()));
        lines.push(Line {
            start,
            dur: (end - start).max(0),
            text: line_text,
            parts,
            agent,
            timed_roman: if romanization.is_some() && roman_parts.len() > 1 {
                roman_parts
            } else {
                Vec::new()
            },
            romanization,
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
            .map(|v| v.get("c").is_some() || v.get("t").is_some())
            .unwrap_or(false)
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
        let next_start = lines
            .get(index + 1)
            .map(|line| line.start)
            .unwrap_or(song_ms);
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
mod tests {
    use super::*;

    #[test]
    fn prefers_line_synced_lrclib_lyrics_and_ignores_word_timestamps() {
        let hits = vec![serde_json::json!({
            "duration": 180.0,
            "instrumental": false,
            "syncedLyrics": "[00:01.00]Hello <00:01.20>world",
            "plainLyrics": "Plain fallback",
        })];
        let lyrics = from_lrclib(&hits, 180_000);
        assert_eq!(lyrics.len(), 1);
        assert_eq!(lyrics[0].provider, Provider::LrclibSynced);
        assert_eq!(lyrics[0].sync, Sync::Line);
        assert_eq!(lyrics[0].lines[0].text, "Hello world");
        assert!(lyrics[0].lines[0].parts.is_empty());
    }

    #[test]
    fn better_lyrics_stream_brings_the_romanization_with_its_ttml() {
        let ttml = r#"<tt xmlns:ttm="x"><body><div><p begin="1s" end="3s"><span begin="1s" end="2s">사랑</span><span begin="2s" end="3s">해</span><span ttm:role="x-roman">sarang hae</span></p></div></body></tt>"#;
        let meta = serde_json::json!({"duration": "200"});
        let result = serde_json::json!({"provider": "golyrics", "results": {"lyrics": ttml}});
        let body = format!(
            "event: metadata\ndata: {meta}\n\nevent: result\ndata: {result}\n\nevent: done\ndata: {{}}\n\n"
        );
        assert!(stream_clean(&body));
        let got = from_stream(&body, 0);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].provider, Provider::BLyricsSynced);
        assert_eq!(got[0].lines[0].romanization.as_deref(), Some("sarang hae"));
        assert!(!stream_clean("event: error\ndata: {}\n\n"));
        assert!(from_stream("event: result\ndata: not json\n\n", 0).is_empty());
    }

    #[test]
    fn netease_json_credit_lines_are_dropped() {
        let raw = "{\"t\":-1,\"c\":[{\"tx\":\"作词: \"},{\"tx\":\"x\"}]}\n[00:01.00]Hello";
        let lrc = parse_lrc(raw, 60_000);
        assert_eq!(lrc.len(), 1);
        assert_eq!(lrc[0].text, "Hello");
        let plain = parse_plain("{\"t\":-1,\"c\":[{\"tx\":\"作曲: \"}]}\nHello");
        assert_eq!(plain.len(), 1);
    }

    #[test]
    fn falls_back_to_plain_when_synced_lrclib_text_is_empty() {
        let hits = vec![serde_json::json!({
            "duration": 180.0,
            "instrumental": false,
            "syncedLyrics": "[00:01.00]",
            "plainLyrics": "Plain fallback\nSecond line",
        })];
        let lyrics = from_lrclib(&hits, 180_000);
        assert_eq!(lyrics.len(), 1);
        assert_eq!(lyrics[0].provider, Provider::LrclibPlain);
        assert_eq!(lyrics[0].sync, Sync::None);
        assert_eq!(plain_words(&lyrics[0]), "Plain fallback\nSecond line");
    }
}

#[cfg(test)]
mod port_tests {
    use super::*;
    use serde_json::json;

    const TTML: &str = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" xml:lang="ja"><body><div>
<p begin="00:01.000" end="00:03.000" ttm:agent="v1"><span begin="00:01.000" end="00:01.500">Hel</span><span begin="00:01.500" end="00:02.000">lo</span> <span begin="00:02.000" end="00:03.000">world</span><span ttm:role="x-translation">Xin chao</span><span ttm:role="x-roman">konnichiwa</span></p>
<p begin="00:04.000" end="00:05.000">Plain line &amp; more</p>
</div></body></tt>"#;

    #[test]
    fn ttml_times_read_every_form() {
        assert_eq!(ttml_time("12.5s"), 12500);
        assert_eq!(ttml_time("1500ms"), 1500);
        assert_eq!(ttml_time("01:02.5"), 62500);
        assert_eq!(ttml_time("00:01:02.500"), 62500);
        assert_eq!(ttml_time(""), 0);
    }

    #[test]
    fn ttml_gives_words_without_the_translation_layers() {
        let t = parse_ttml(TTML);
        assert_eq!(t.language.as_deref(), Some("ja"));
        assert!(t.word_synced);
        assert_eq!(t.lines.len(), 2);
        let first = &t.lines[0];
        assert_eq!(first.text, "Hello world");
        assert_eq!(first.start, 1000);
        assert_eq!(first.dur, 2000);
        assert_eq!(first.agent.as_deref(), Some("v1"));
        assert_eq!(first.parts.len(), 3);
        assert_eq!(first.parts[1].start, 1500);
        assert_eq!(t.lines[1].text, "Plain line & more");
        assert!(t.lines[1].parts.is_empty());
    }

    #[test]
    fn unison_lrc_is_line_timed_and_plain_and_ttml_are_read() {
        let line = json!({"format": "lrc", "lyrics": "[00:01.00]first\n[00:03.00]second"});
        let got = from_unison(&line, 200_000);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].provider, Provider::UnisonSynced);
        assert_eq!(got[0].lines.len(), 2);
        let plain = json!({"format": "plain", "lyrics": "a\nb"});
        assert_eq!(from_unison(&plain, 0)[0].provider, Provider::UnisonPlain);
        let ttml = json!({"format": "ttml", "lyrics": TTML});
        assert_eq!(from_unison(&ttml, 0)[0].provider, Provider::UnisonWord);
        assert!(from_unison(&json!({"format": "srt", "lyrics": "x"}), 0).is_empty());
        assert!(from_unison(&json!(null), 0).is_empty());
    }

    #[test]
    fn lrclib_takes_synced_within_three_seconds_and_refuses_other_lengths() {
        let hits = vec![
            json!({"duration": 240.0, "syncedLyrics": "[00:01.00]cover", "plainLyrics": "cover"}),
            json!({"duration": 201.0, "syncedLyrics": "[00:01.00]real", "plainLyrics": "real"}),
        ];
        let got = from_lrclib(&hits, 200_000);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].provider, Provider::LrclibSynced);
        assert_eq!(got[0].lines[0].text, "real");
        assert!(from_lrclib(&hits, 100_000).is_empty());
        let plain = vec![json!({"duration": 200.0, "syncedLyrics": null, "plainLyrics": "a\nb"})];
        assert_eq!(
            from_lrclib(&plain, 200_000)[0].provider,
            Provider::LrclibPlain
        );
    }

    #[test]
    fn netease_picks_by_length_artist_and_title() {
        let songs = json!([
            {"id": 1, "name": "Lemon", "dt": 255000, "ar": [{"name": "Someone Else"}]},
            {"id": 2, "name": "Lemon", "dt": 290000, "ar": [{"name": "米津玄師", "alias": ["Kenshi Yonezu"]}]},
            {"id": 3, "name": "Lemon", "dt": 255500, "ar": [{"name": "米津玄師", "alias": ["Kenshi Yonezu"]}]},
        ]);
        assert_eq!(
            netease_pick(&songs, "Lemon", "Kenshi Yonezu", 255000),
            Some(3)
        );
        assert_eq!(netease_pick(&songs, "Lemon", "Kenshi Yonezu", 100000), None);
        assert_eq!(
            netease_pick(&songs, "Other Song", "Kenshi Yonezu", 255000),
            None
        );
        assert_eq!(netease_pick(&json!(null), "x", "y", 1000), None);
    }

    #[test]
    fn netease_lyrics_are_timed_with_romanization_and_pure_music_is_skipped() {
        let v = json!({
            "lrc": {"lyric": "[00:01.00]夢ならばどれほどよかったでしょう\n[00:05.00]未だにあなたのことを夢にみる"},
            "romalrc": {"lyric": "[00:01.00]yume naraba\n[00:05.00]imada ni"}
        });
        let got = netease_lyrics(&v, 200_000);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].provider, Provider::NeteaseSynced);
        assert_eq!(got[0].lines[0].romanization.as_deref(), Some("yume naraba"));
        assert_eq!(got[0].lines[1].romanization.as_deref(), Some("imada ni"));
        let plain = json!({"lrc": {"lyric": "no stamps here\nsecond line"}});
        assert_eq!(
            netease_lyrics(&plain, 0)[0].provider,
            Provider::NeteasePlain
        );
        let pure = json!({"lrc": {"lyric": "[00:00.00]纯音乐，请欣赏"}});
        assert!(netease_lyrics(&pure, 0).is_empty());
        assert!(netease_lyrics(&json!({}), 0).is_empty());
    }

    #[test]
    fn provider_keys_are_unique_and_old_names_still_load() {
        let mut keys: Vec<_> = Provider::ALL.iter().map(|p| p.key()).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), Provider::ALL.len());
        let old: Provider = serde_json::from_str("\"LrclibSynced\"").unwrap();
        assert_eq!(old, Provider::LrclibSynced);
    }

    #[test]
    fn ttml_keeps_the_romanization_layer_and_hides_the_translation() {
        let ttml = r#"<tt xmlns:ttm="x"><body><div><p begin="1s" end="3s"><span begin="1s" end="2s">사랑</span><span begin="2s" end="3s">해</span><span ttm:role="x-roman">sarang hae</span><span ttm:role="x-translation">I love you</span></p></div></body></tt>"#;
        let got = parse_ttml(ttml);
        assert_eq!(got.lines[0].text, "사랑해");
        assert_eq!(got.lines[0].romanization.as_deref(), Some("sarang hae"));
    }

    #[test]
    fn ttml_reads_header_transliterations_by_key() {
        let ttml = r#"<tt><head><metadata><iTunesMetadata><transliterations><transliteration xml:lang="ko-Latn"><text for="L1"><span>sarang hae</span></text></transliteration></transliterations></iTunesMetadata></metadata></head><body><div><p begin="1s" end="3s" itunes:key="L1">사랑해</p></div></body></tt>"#;
        let got = parse_ttml(ttml);
        assert_eq!(got.lines[0].romanization.as_deref(), Some("sarang hae"));
    }

    #[test]
    fn only_non_latin_lines_ask_for_a_transliteration() {
        assert!(needs_romanization("사랑해 baby"));
        assert!(needs_romanization("夢ならば"));
        assert!(needs_romanization("Привет"));
        assert!(!needs_romanization("Hello there"));
        assert!(!needs_romanization("Tôi yêu em, đẹp lắm ạ"));
    }

    #[test]
    fn google_reply_gives_the_source_transliteration() {
        let body = json!([
            [
                ["I love you", "사랑해", null, null, 10],
                [null, null, "saranghae", "saranghae"]
            ],
            null,
            "ko"
        ]);
        assert_eq!(google_romanization(&body).as_deref(), Some("saranghae"));
        assert_eq!(
            google_romanization(&json!([[["Hello", "Hello", null, null, 10]]])),
            None
        );
    }
}
