use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const TRANSLATION_LANGUAGE: &str = "vi";

const LRCLIB_SEARCH: &str = "https://lrclib.net/api/search";

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Provider {
    UnisonSynced,
    LrclibSynced,
    UnisonPlain,
    LrclibPlain,
    YoutubePlain,
}

impl Provider {
    pub const ALL: [Provider; 5] = [
        Provider::UnisonSynced,
        Provider::LrclibSynced,
        Provider::UnisonPlain,
        Provider::LrclibPlain,
        Provider::YoutubePlain,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Provider::UnisonSynced => "unison-synced",
            Provider::LrclibSynced => "lrclib-synced",
            Provider::UnisonPlain => "unison-plain",
            Provider::LrclibPlain => "lrclib-plain",
            Provider::YoutubePlain => "yt-lyrics",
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

    pub translations: Vec<(String, String)>,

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
    recent: std::sync::Mutex<std::collections::VecDeque<(String, LyricsSet)>>,
    youtube_checked: std::sync::Mutex<HashSet<String>>,
    cache_dir: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct DiskEntry {
    version: u32,
    saved: u64,
    video_id: String,
    set: LyricsSet,
}

const RECENT: usize = 8;
const DISK_VERSION: u32 = 1;
const CACHE_TTL: u64 = 14 * 24 * 60 * 60;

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
        Self {
            http,
            recent: Default::default(),
            youtube_checked: Default::default(),
            cache_dir: data_dir.join("lyrics-cache"),
        }
    }

    fn cache_file(&self, video_id: &str) -> Option<PathBuf> {
        let safe = !video_id.is_empty()
            && video_id.len() <= 64
            && video_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
        safe.then(|| self.cache_dir.join(format!("{video_id}.json")))
    }

    fn load_disk(&self, video_id: &str, now: u64) -> Option<LyricsSet> {
        let path = self.cache_file(video_id)?;
        let bytes = std::fs::read(&path).ok()?;
        let entry = match serde_json::from_slice::<DiskEntry>(&bytes) {
            Ok(entry)
                if entry.version == DISK_VERSION
                    && entry.video_id == video_id
                    && !entry.set.sources.is_empty() =>
            {
                entry
            }
            _ => {
                let _ = std::fs::remove_file(&path);
                return None;
            }
        };
        if now.saturating_sub(entry.saved) >= CACHE_TTL {
            let _ = std::fs::remove_file(&path);
            return None;
        }
        if let Ok(file) = std::fs::File::options().write(true).open(&path) {
            let _ = file.set_modified(SystemTime::now());
        }
        Some(entry.set)
    }

    fn store_disk(&self, video_id: &str, set: &LyricsSet, now: u64) {
        let Some(path) = self.cache_file(video_id) else {
            return;
        };
        if set.sources.is_empty() {
            return;
        }
        let entry = DiskEntry {
            version: DISK_VERSION,
            saved: now,
            video_id: video_id.to_owned(),
            set: set.clone(),
        };
        let Ok(bytes) = serde_json::to_vec(&entry) else {
            return;
        };
        static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let tmp = path.with_extension(format!(
            "{}.{}.tmp",
            std::process::id(),
            WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let result = std::fs::create_dir_all(&self.cache_dir).and_then(|_| {
            std::fs::write(&tmp, bytes)?;
            std::fs::rename(&tmp, &path).inspect_err(|_| {
                let _ = std::fs::remove_file(&tmp);
            })
        });
        if let Err(error) = result {
            log::debug!("lyrics cache: couldn't write {video_id}: {error}");
        }
    }

    /// Includes the official YouTube Music fallback in an existing complete cache entry.
    pub fn store_cached(&self, video_id: &str, set: &LyricsSet) {
        // Keep the in-memory copy in sync too; otherwise the official YouTube
        // fallback is appended to disk but fetched again on the next play.
        self.remember(video_id, set);
        if self.cache_file(video_id).is_some_and(|path| path.is_file()) {
            self.store_disk(video_id, set, crate::unix_secs());
        }
    }

    /// Returns true once per video id so a missing YouTube fallback is not
    /// requested repeatedly during the same application session.
    pub fn begin_youtube_fallback(&self, video_id: &str) -> bool {
        self.youtube_checked
            .lock()
            .unwrap()
            .insert(video_id.to_owned())
    }

    fn remember(&self, video_id: &str, set: &LyricsSet) {
        let mut recent = self.recent.lock().unwrap();
        if let Some(index) = recent.iter().position(|(id, _)| id == video_id) {
            recent.remove(index);
        }
        if recent.len() == RECENT {
            recent.pop_front();
        }
        recent.push_back((video_id.to_owned(), set.clone()));
    }

    pub async fn fetch(&self, q: &Query<'_>) -> anyhow::Result<LyricsSet> {
        if let Some((_, lyrics)) = self
            .recent
            .lock()
            .unwrap()
            .iter()
            .find(|(id, _)| id == q.video_id)
        {
            return Ok(lyrics.clone());
        }
        if let Some(cached) = self.load_disk(q.video_id, crate::unix_secs()) {
            self.remember(q.video_id, &cached);
            return Ok(cached);
        }
        // Ask Unison and LRCLIB independently: a temporary failure or an empty
        // answer from one provider must not hide lyrics returned by the other.
        let (unison, lrclib) = tokio::join!(self.fetch_unison(q), self.fetch_lrclib(q));
        let cacheable = unison.is_ok() && lrclib.is_ok() && q.duration.is_some_and(|d| d > 0);
        let mut sources = Vec::new();
        match unison {
            Ok(found) => sources.extend(found),
            Err(error) => log::info!("Unison lyrics: {error:#}"),
        }
        match lrclib {
            Ok(found) => sources.extend(found),
            Err(error) => log::info!("LRCLIB: {error:#}"),
        }
        sources.sort_by_key(|lyrics| Provider::ALL.iter().position(|p| *p == lyrics.provider));
        let set = LyricsSet { sources };
        if cacheable && !set.sources.is_empty() {
            self.store_disk(q.video_id, &set, crate::unix_secs());
        }
        self.remember(q.video_id, &set);
        Ok(set)
    }

    async fn fetch_unison(&self, q: &Query<'_>) -> anyhow::Result<Vec<Lyrics>> {
        if q.song.trim().is_empty() || q.artist.trim().is_empty() {
            return Ok(vec![]);
        }
        let mut params = vec![
            ("v", q.video_id.to_owned()),
            ("song", q.song.to_owned()),
            ("artist", q.artist.to_owned()),
            ("duration", q.duration.unwrap_or(0).to_string()),
        ];
        if let Some(album) = q.album.filter(|a| !a.trim().is_empty()) {
            params.push(("album", album.to_owned()));
        }
        let response = self
            .http
            .get("https://unison.betterlyrics.org/lyrics")
            .query(&params)
            .timeout(Duration::from_secs(10))
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(vec![]);
        }
        let data: Value = response.error_for_status()?.json().await?;
        Ok(from_unison(
            &data["data"],
            q.duration.unwrap_or(0) as i32 * 1000,
        ))
    }

    async fn fetch_lrclib(&self, q: &Query<'_>) -> anyhow::Result<Vec<Lyrics>> {
        if q.bare_song.is_empty()
            || q.main_artist.is_empty()
            || q.duration.is_none_or(|duration| duration == 0)
        {
            return Ok(vec![]);
        }
        let hits: Vec<Value> = self
            .http
            .get(LRCLIB_SEARCH)
            .query(&[("track_name", q.bare_song), ("artist_name", q.main_artist)])
            .header(
                reqwest::header::USER_AGENT,
                concat!("Joker-Tool/", env!("CARGO_PKG_VERSION")),
            )
            .timeout(Duration::from_secs(10))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(from_lrclib(&hits, q.duration.unwrap_or(0) as i32 * 1000))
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
    let mut out = Vec::new();
    if let Some(synced) = text(best, "syncedLyrics")
        && let Some(lyrics) = Lyrics::new(
            Provider::LrclibSynced,
            parse_lrc(&synced, dur_ms),
            None,
            lrc_songwriters(&synced),
        )
    {
        out.push(lyrics);
    }
    if let Some(plain) = text(best, "plainLyrics")
        && let Some(lyrics) = Lyrics::new(Provider::LrclibPlain, parse_plain(&plain), None, vec![])
    {
        out.push(lyrics);
    }
    out
}

fn from_unison(data: &Value, song_ms: i32) -> Vec<Lyrics> {
    let (Some(format), Some(text)) = (data["format"].as_str(), data["lyrics"].as_str()) else {
        return vec![];
    };
    let language = data["language"].as_str().map(str::to_owned);
    let lyrics = match format {
        "ttml" => {
            let (lines, xml_language) = parse_ttml(text, song_ms);
            Lyrics::new(
                Provider::UnisonSynced,
                lines,
                language.or(xml_language),
                vec![],
            )
        }
        "lrc" => Lyrics::new(
            Provider::UnisonSynced,
            parse_lrc(text, song_ms),
            language,
            lrc_songwriters(text),
        ),
        "plain" => Lyrics::new(Provider::UnisonPlain, parse_plain(text), language, vec![]),
        _ => None,
    };
    lyrics.into_iter().collect()
}

fn ttml_time(value: &str) -> i32 {
    let value = value.trim();
    if value.is_empty() {
        return 0;
    }
    for (suffix, factor) in [
        ("ms", 1.0),
        ("h", 3_600_000.0),
        ("m", 60_000.0),
        ("s", 1000.0),
    ] {
        if let Some(number) = value.strip_suffix(suffix)
            && !number.is_empty()
            && number.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        {
            return (number.parse::<f64>().unwrap_or(0.0) * factor).round() as i32;
        }
    }
    let parts: Vec<f64> = value
        .split(':')
        .map(|part| {
            part.chars()
                .filter(|c| c.is_ascii_digit() || *c == '.')
                .collect::<String>()
                .parse::<f64>()
                .unwrap_or(0.0)
        })
        .collect();
    let millis = match parts.len() {
        1 => parts[0] * 1000.0,
        2 => parts[0].trunc() * 60_000.0 + parts[1] * 1000.0,
        3 => parts[0].trunc() * 3_600_000.0 + parts[1].trunc() * 60_000.0 + parts[2] * 1000.0,
        _ => 0.0,
    };
    millis.round() as i32
}

/// Some lyric providers return prefixed TTML names without declaring their
/// namespaces. Bind only missing prefixes so the document remains parseable.
fn bind_ttml_prefixes(source: &str) -> String {
    let Some(start) = source.find("<tt") else {
        return source.to_owned();
    };
    let Some(length) = source[start..].find('>') else {
        return source.to_owned();
    };
    let tag = &source[start..start + length + 1];
    let mut declared = vec!["xml".to_owned(), "xmlns".to_owned()];
    for (index, _) in tag.match_indices("xmlns:") {
        let prefix: String = tag[index + 6..]
            .chars()
            .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
            .collect();
        declared.push(prefix);
    }
    let chars: Vec<char> = source.chars().collect();
    let mut used = Vec::<String>::new();
    let mut index = 0;
    while index < chars.len() {
        let at_tag =
            chars[index] == '<' || (chars[index] == '/' && index > 0 && chars[index - 1] == '<');
        let at_attr = chars[index].is_whitespace();
        if at_tag || at_attr {
            let mut cursor = index + 1;
            let mut prefix = String::new();
            while cursor < chars.len()
                && (chars[cursor].is_alphanumeric() || matches!(chars[cursor], '_' | '.' | '-'))
            {
                prefix.push(chars[cursor]);
                cursor += 1;
            }
            if !prefix.is_empty()
                && prefix
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic())
                && cursor < chars.len()
                && chars[cursor] == ':'
            {
                let valid = if at_attr {
                    let mut tail = cursor + 1;
                    while tail < chars.len()
                        && (chars[tail].is_alphanumeric() || matches!(chars[tail], '_' | '.' | '-'))
                    {
                        tail += 1;
                    }
                    while tail < chars.len() && chars[tail].is_whitespace() {
                        tail += 1;
                    }
                    tail < chars.len() && chars[tail] == '='
                } else {
                    true
                };
                if valid && !used.contains(&prefix) {
                    used.push(prefix);
                }
            }
        }
        index += 1;
    }
    let missing: Vec<String> = used
        .into_iter()
        .filter(|prefix| !declared.contains(prefix))
        .collect();
    if missing.is_empty() {
        return source.to_owned();
    }
    let extra: String = missing
        .iter()
        .map(|prefix| format!(" xmlns:{prefix}=\"urn:joker:unbound:{prefix}\""))
        .collect();
    let replacement = format!("{}{}>", &tag[..tag.len() - 1], extra);
    source.replacen(tag, &replacement, 1)
}

fn ttml_attr<'a>(node: roxmltree::Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attributes()
        .find(|attribute| attribute.name() == name)
        .map(|attribute| attribute.value())
}

fn ttml_span_text(node: roxmltree::Node<'_, '_>) -> String {
    let mut text = String::new();
    for child in node.children() {
        if let Some(value) = child.text().filter(|_| child.is_text()) {
            text.push_str(value);
        } else if child.is_element() && child.tag_name().name() == "span" {
            text.push_str(&ttml_span_text(child));
        }
    }
    text
}

fn ttml_parts(node: roxmltree::Node<'_, '_>, line_start: i32) -> (Vec<Part>, String, bool) {
    let mut text = String::new();
    let mut parts = Vec::<Part>::new();
    let mut timed = false;
    for child in node.children() {
        let background = child.is_element() && ttml_attr(child, "role") == Some("x-bg");
        let group: Vec<roxmltree::Node<'_, '_>> = if background {
            child.children().collect()
        } else {
            vec![child]
        };
        for item in group {
            if item.is_text() {
                let value = item.text().unwrap_or_default();
                if value.is_empty() {
                    continue;
                }
                text.push_str(value);
                let start = parts
                    .last()
                    .map_or(line_start, |part| part.start + part.dur);
                parts.push(Part {
                    start,
                    dur: 0,
                    text: value.to_owned(),
                    bg: background,
                });
            } else if item.is_element() && item.tag_name().name() == "span" {
                let value = ttml_span_text(item);
                if value.is_empty() {
                    continue;
                }
                let begin = ttml_time(ttml_attr(item, "begin").unwrap_or_default());
                let end = ttml_time(ttml_attr(item, "end").unwrap_or_default());
                parts.push(Part {
                    start: begin,
                    dur: end - begin,
                    text: value.clone(),
                    bg: background,
                });
                text.push_str(&value);
                timed = true;
            }
        }
    }
    if !timed {
        parts.clear();
    }
    (parts, text, timed)
}

fn insert_ttml_instrumentals(mut lines: Vec<Line>, song_ms: i32) -> Vec<Line> {
    if lines.is_empty() {
        return lines;
    }
    const GAP_MS: i32 = 5000;
    for index in 0..lines.len() {
        if lines[index].dur < 0 {
            let until = lines.get(index + 1).map_or(song_ms, |next| next.start);
            lines[index].dur = (until - lines[index].start).max(0);
        }
    }
    let gap = |start, dur| Line {
        start,
        dur,
        instrumental: true,
        ..Default::default()
    };
    let mut output = Vec::with_capacity(lines.len() + 4);
    if lines[0].start > GAP_MS {
        output.push(gap(0, lines[0].start));
    }
    let last_end = lines
        .iter()
        .map(|line| line.start + line.dur)
        .max()
        .unwrap_or(0);
    for (index, line) in lines.iter().enumerate() {
        output.push(line.clone());
        if let Some(next) = lines.get(index + 1) {
            let end = line.start + line.dur;
            let duration = next.start - end;
            if duration > GAP_MS {
                output.push(gap(end, duration));
            }
        }
    }
    if song_ms - last_end > GAP_MS {
        output.push(gap(last_end, song_ms - last_end));
    }
    output
}

/// Parses Unison/Apple TTML, including word timing, background vocals,
/// translations and embedded transliterations keyed to the original lines.
fn parse_ttml(text: &str, song_ms: i32) -> (Vec<Line>, Option<String>) {
    let empty = |language| (Vec::new(), language);
    let source = bind_ttml_prefixes(&text.replace("\\\"", "\""));
    let document = match roxmltree::Document::parse_with_options(
        &source,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    ) {
        Ok(document) => document,
        Err(_) => return empty(None),
    };
    let root = document.root_element();
    if root.tag_name().name() != "tt" {
        return empty(None);
    }
    let body = root
        .children()
        .find(|node| node.is_element() && node.tag_name().name() == "body");
    let language = ttml_attr(root, "lang")
        .or_else(|| body.and_then(|node| ttml_attr(node, "lang")))
        .map(str::to_owned);
    let Some(body) = body else {
        return empty(language);
    };
    let head_meta = root
        .children()
        .find(|node| node.is_element() && node.tag_name().name() == "head")
        .and_then(|head| {
            head.children()
                .find(|node| node.is_element() && node.tag_name().name() == "metadata")
        });

    let mut agents = HashMap::<String, String>::new();
    if let Some(metadata) = head_meta {
        let mut index = 0;
        for agent in metadata
            .children()
            .filter(|node| node.is_element() && node.tag_name().name() == "agent")
        {
            let Some(id) = ttml_attr(agent, "id") else {
                continue;
            };
            match ttml_attr(agent, "type").unwrap_or_default() {
                "person" | "character" => {
                    index += 1;
                    agents.insert(id.to_owned(), format!("v{index}"));
                }
                _ => {
                    agents.insert(id.to_owned(), "v1000".to_owned());
                }
            }
        }
    }

    let paragraphs: Vec<roxmltree::Node<'_, '_>> = body
        .children()
        .filter(|node| node.is_element() && node.tag_name().name() == "div")
        .flat_map(|div| {
            div.children()
                .filter(|node| node.is_element() && node.tag_name().name() == "p")
        })
        .collect();
    if paragraphs.is_empty() {
        return empty(language);
    }

    let mut lines = Vec::<Line>::new();
    let mut keys = HashMap::<String, Vec<usize>>::new();
    for paragraph in paragraphs {
        let Some(begin) = ttml_attr(paragraph, "begin") else {
            continue;
        };
        let start = ttml_time(begin);
        let end = ttml_time(ttml_attr(paragraph, "end").unwrap_or_default());
        let (parts, content, _) = ttml_parts(paragraph, start);
        let agent = ttml_attr(paragraph, "agent")
            .map(|id| agents.get(id).cloned().unwrap_or_else(|| id.to_owned()));
        if let Some(key) = ttml_attr(paragraph, "key") {
            keys.entry(key.to_owned()).or_default().push(lines.len());
        }
        lines.push(Line {
            start,
            dur: end - start,
            text: content,
            parts,
            agent,
            ..Default::default()
        });
    }

    if let Some(metadata) = head_meta {
        let metadata_root = metadata
            .descendants()
            .find(|node| node.tag_name().name() == "iTunesMetadata")
            .unwrap_or(metadata);
        if let Some(translations) = metadata_root
            .descendants()
            .find(|node| node.tag_name().name() == "translations")
        {
            let default_language = ttml_attr(translations, "lang");
            for translation in translations
                .children()
                .filter(|node| node.is_element() && node.tag_name().name() == "translation")
            {
                let language = ttml_attr(translation, "lang").or(default_language);
                for item in translation.children().filter(|node| node.is_element()) {
                    let Some(key) =
                        ttml_attr(item, "for").or_else(|| ttml_attr(translation, "for"))
                    else {
                        continue;
                    };
                    let value = ttml_span_text(item);
                    let Some(language) = language.filter(|_| !value.is_empty()) else {
                        continue;
                    };
                    for &index in keys.get(key).map(Vec::as_slice).unwrap_or_default() {
                        lines[index]
                            .translations
                            .push((language.to_owned(), value.clone()));
                    }
                }
            }
        }
        if let Some(transliterations) = metadata_root
            .descendants()
            .find(|node| node.tag_name().name() == "transliterations")
        {
            for transliteration in transliterations
                .children()
                .filter(|node| node.is_element() && node.tag_name().name() == "transliteration")
            {
                for item in transliteration.children().filter(|node| node.is_element()) {
                    let Some(key) = ttml_attr(item, "for") else {
                        continue;
                    };
                    for &index in keys.get(key).map(Vec::as_slice).unwrap_or_default() {
                        let (parts, value, _) = ttml_parts(item, lines[index].start);
                        if value.is_empty() {
                            continue;
                        }
                        lines[index].romanization = Some(value);
                        lines[index].timed_roman = parts;
                    }
                }
            }
        }
    }

    let duration = ttml_attr(body, "dur").map(ttml_time).unwrap_or(song_ms);
    (insert_ttml_instrumentals(lines, duration), language)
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

pub fn parse_lrc(text: &str, song_ms: i32) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut meta: HashMap<String, String> = HashMap::new();
    for raw in text.split('\n') {
        let line = raw.trim();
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
        let words = word_stamps(&content);
        let plain = remove_ranges(&content, &words).trim().to_owned();
        if plain.is_empty() || is_credit_line(&plain) {
            continue;
        }
        let mut parts = Vec::new();
        if let Some((first, _)) = words.first() {
            let prefix = content[..first.start].trim();
            if !prefix.is_empty() {
                parts.push(Part {
                    start,
                    dur: 0,
                    text: prefix.to_owned(),
                    bg: false,
                });
            }
        }
        for (index, (range, stamp)) in words.iter().enumerate() {
            let segment_end = words
                .get(index + 1)
                .map(|(next, _)| next.start)
                .unwrap_or(content.len());
            let text_part = content[range.end..segment_end].trim();
            if !text_part.is_empty() {
                parts.push(Part {
                    start: lrc_time(stamp),
                    dur: 0,
                    text: text_part.to_owned(),
                    bg: false,
                });
            }
        }
        lines.push(Line {
            start,
            dur: end - start,
            text: plain,
            parts,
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
        for part_index in 0..line.parts.len() {
            let part_end = line
                .parts
                .get(part_index + 1)
                .map(|part| part.start)
                .unwrap_or(next_start);
            line.parts[part_index].dur = (part_end - line.parts[part_index].start).max(0);
        }
    }

    if let Some(offset) = meta.get("offset") {
        let offset = (offset.trim().parse::<f64>().unwrap_or(0.0) * 1000.0) as i32;
        for line in &mut lines {
            line.start -= offset;
            for part in &mut line.parts {
                part.start -= offset;
            }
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
    fn unison_ttml_keeps_embedded_translation_and_romanization() {
        let xml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:itunes="http://music.apple.com/lyric-ttml-internal" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" xml:lang="ja"><head><metadata><ttm:agent type="person" xml:id="v1"/><iTunesMetadata xmlns="http://music.apple.com/lyric-ttml-internal"><translations><translation xml:lang="en"><text for="L1">Hello world</text></translation></translations><transliterations><transliteration xml:lang="ja-Latn"><text for="L1"><span begin="1.0" end="1.5">kon</span> <span begin="1.5" end="2.0">nichiwa</span></text></transliteration></transliterations></iTunesMetadata></metadata></head><body dur="4.0"><div><p begin="1.0" end="3.0" itunes:key="L1" ttm:agent="v1"><span begin="1.0" end="1.5">こん</span><span begin="1.5" end="2.0">に</span> <span begin="2.0" end="3.0">ちは</span></p></div></body></tt>"#;
        let sources = from_unison(
            &serde_json::json!({ "format": "ttml", "lyrics": xml, "language": "ja" }),
            3000,
        );
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].provider, Provider::UnisonSynced);
        let line = &sources[0].lines[0];
        assert_eq!(
            line.translations,
            vec![("en".to_owned(), "Hello world".to_owned())]
        );
        assert_eq!(line.romanization.as_deref(), Some("kon nichiwa"));
        assert!(!line.parts.is_empty());
        assert_eq!(line.agent.as_deref(), Some("v1"));
    }

    #[test]
    fn prefers_line_synced_lrclib_and_keeps_enhanced_word_timestamps() {
        let hits = vec![serde_json::json!({
            "duration": 180.0,
            "instrumental": false,
            "syncedLyrics": "[00:01.00]Hello <00:01.20>world",
            "plainLyrics": "Plain fallback",
        })];
        let lyrics = from_lrclib(&hits, 180_000);
        assert_eq!(lyrics.len(), 2);
        assert_eq!(lyrics[0].provider, Provider::LrclibSynced);
        assert_eq!(lyrics[0].sync, Sync::Line);
        assert_eq!(lyrics[0].lines[0].text, "Hello world");
        assert!(!lyrics[0].lines[0].parts.is_empty());
        assert_eq!(lyrics[1].provider, Provider::LrclibPlain);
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
