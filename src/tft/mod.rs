use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::backend::Backend;

pub mod library;
pub mod teamcode;
pub mod ui;

pub use library::{AssetKind, TftLibrary};

const SET: u32 = 19;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const PATCH_URL: &str = "https://tftacademy.com/tierlist/comps";
const PATCH_CACHE: Duration = Duration::from_secs(60 * 60);
const REFRESH_EVERY: Duration = Duration::from_secs(60 * 60);
const COMPS_CACHE: Duration = Duration::from_secs(5 * 60);
const ASSETS_CACHE: Duration = Duration::from_secs(60 * 60);
const AUTO_RETRY_AFTER: Duration = Duration::from_secs(20);
const MANUAL_RETRY_AFTER: Duration = Duration::from_secs(2);

const COMPS_URL: &str = "https://tftacademy.com/api/tierlist/comps?set=19";
const CHAMPIONS_URL: &str = "https://tftacademy.com/api/assets/champions?set=19";
const ITEMS_URL: &str = "https://tftacademy.com/api/assets/items?set=19";
const TRAITS_URL: &str = "https://tftacademy.com/api/assets/traits?set=19";

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Guide {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub meta_title: Option<String>,
    #[serde(default)]
    pub comp_slug: Option<String>,
    #[serde(default)]
    pub tier: Option<String>,
    #[serde(default)]
    pub is_public: bool,
    #[serde(default)]
    pub display_index: i32,
    #[serde(default)]
    pub set: Option<u32>,
    #[serde(default)]
    pub main_champion: Option<Value>,
    #[serde(default)]
    pub final_comp: Vec<Unit>,
    #[serde(default)]
    pub early_comp: Vec<Unit>,
    #[serde(default)]
    pub level_up_units: Vec<Unit>,
    #[serde(default)]
    pub max_cap: Vec<Unit>,
    #[serde(default)]
    pub alt_builds: Vec<Unit>,
    #[serde(default)]
    pub main_item: Option<Value>,
    #[serde(default)]
    pub main_augment: Option<Value>,
    #[serde(default)]
    pub augments: Vec<Value>,
    #[serde(default)]
    pub carousel: Vec<Value>,
    #[serde(default)]
    pub style: Option<String>,
    #[serde(default)]
    pub difficulty: Option<String>,
    #[serde(default)]
    pub updated: Option<String>,
    #[serde(default)]
    pub created: Option<String>,
    #[serde(default)]
    pub augments_tip: Option<String>,
    #[serde(default)]
    pub tips: Vec<Tip>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Unit {
    #[serde(default)]
    pub api_name: Option<String>,
    #[serde(default)]
    pub stars: u8,
    #[serde(default)]
    pub items: Vec<Value>,
    #[serde(default)]
    pub board_index: Option<u8>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tip {
    #[serde(default)]
    pub stage: Option<String>,
    #[serde(default)]
    pub tip: Option<String>,
}

#[derive(Clone)]
pub struct Snapshot {
    pub guides: Vec<Guide>,
    pub champions: Arc<Value>,
    pub items: Arc<Value>,
    pub traits: Arc<Value>,
}

#[derive(Clone, Debug)]
pub enum FetchError {
    Timeout,
    Network(String),
    Http(u16),
    Json(String),
}

impl FetchError {
    pub fn label(&self) -> String {
        match self {
            Self::Timeout => "Yêu cầu TFT Academy quá thời gian chờ (10 giây).".to_owned(),
            Self::Network(message) => format!("Lỗi mạng khi kết nối TFT Academy: {message}"),
            Self::Http(status) => format!("TFT Academy trả về lỗi HTTP {status}."),
            Self::Json(message) => format!("Không phân tích được JSON từ TFT Academy: {message}"),
        }
    }
}

#[derive(Clone)]
struct Timed<T> {
    value: Arc<T>,
    fetched_at: Instant,
    ttl: Duration,
}

impl<T> Timed<T> {
    fn fresh(&self) -> bool {
        self.fetched_at.elapsed() < self.ttl
    }
}

#[derive(Default)]
struct Cache {
    guides: Option<Timed<Vec<Guide>>>,
    champions: Option<Timed<Value>>,
    items: Option<Timed<Value>>,
    traits: Option<Timed<Value>>,

    planner: Option<Timed<Value>>,
    patch: Option<Timed<String>>,
    refreshed_at: Option<Instant>,
    snapshot: Option<Arc<TftLibrary>>,
    loading: bool,
    last_attempt: Option<Instant>,
    error: Option<FetchError>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct ChangeTracker {
    #[serde(default)]
    initialized: bool,
    #[serde(default)]
    tracked: HashMap<String, TrackedGuide>,
    #[serde(default)]
    history: Vec<GuideChange>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TrackedGuide {
    signature: String,
    title: String,
    tier: String,
    updated: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GuideChange {
    pub key: String,
    pub title: String,
    pub tier: String,

    pub kind: String,
    pub detected_at: String,
    pub guide_updated: Option<String>,
}

#[derive(Clone, Default)]
pub struct State {
    cache: Arc<Mutex<Cache>>,
    favorites: Arc<Mutex<HashSet<String>>>,
    tracker: Arc<Mutex<ChangeTracker>>,
}

#[derive(Clone)]
pub struct View {
    pub patch: Option<String>,
    pub snapshot: Option<Arc<TftLibrary>>,
    pub loading: bool,
    pub error: Option<FetchError>,
}

impl State {
    pub fn from_saved(favorites: Option<&str>, changes: Option<&str>) -> Self {
        let favorites = favorites
            .and_then(|value| serde_json::from_str::<HashSet<String>>(value).ok())
            .unwrap_or_default();
        let tracker = changes
            .and_then(|value| serde_json::from_str::<ChangeTracker>(value).ok())
            .unwrap_or_default();
        Self {
            cache: Arc::new(Mutex::new(Cache::default())),
            favorites: Arc::new(Mutex::new(favorites)),
            tracker: Arc::new(Mutex::new(tracker)),
        }
    }

    pub fn favorites_json(&self) -> String {
        let favorites = self.favorites.lock().unwrap_or_else(|e| e.into_inner());
        serde_json::to_string(&*favorites).unwrap_or_else(|_| "[]".to_owned())
    }

    pub fn changes_json(&self) -> String {
        let tracker = self.tracker.lock().unwrap_or_else(|e| e.into_inner());
        serde_json::to_string(&*tracker).unwrap_or_else(|_| "{}".to_owned())
    }

    pub fn is_favorite(&self, key: &str) -> bool {
        self.favorites
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(key)
    }

    pub fn toggle_favorite(&self, key: &str) -> bool {
        let mut favorites = self.favorites.lock().unwrap_or_else(|e| e.into_inner());
        if !favorites.insert(key.to_owned()) {
            favorites.remove(key);
            false
        } else {
            true
        }
    }

    pub fn recent_changes(&self) -> Vec<GuideChange> {
        self.tracker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .history
            .clone()
    }

    pub fn clear_changes(&self) {
        self.tracker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .history
            .clear();
    }

    pub fn view(&self) -> View {
        let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        View {
            patch: cache.patch.as_ref().map(|patch| (*patch.value).clone()),
            snapshot: cache.snapshot.clone(),
            loading: cache.loading,
            error: cache.error.clone(),
        }
    }

    pub fn ensure_loaded(&self, backend: &Backend) {
        self.start_load(backend, false);
    }

    pub fn reload(&self, backend: &Backend) {
        self.start_load(backend, true);
    }

    /// Reload everything once an hour for as long as the app runs, even while
    /// the TFT page is closed. Does nothing until the page was opened once.
    pub fn refresh_if_due(&self, backend: &Backend) {
        let due = {
            let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            !cache.loading
                && cache.snapshot.is_some()
                && cache
                    .refreshed_at
                    .is_some_and(|at| at.elapsed() >= REFRESH_EVERY)
        };
        if due {
            self.start_load(backend, true);
        }
    }

    fn start_load(&self, backend: &Backend, force: bool) {
        let (need_guides, need_champions, need_items, need_traits, need_planner, need_patch) = {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            if cache.loading {
                return;
            }
            if let Some(last) = cache.last_attempt {
                let limit = if force {
                    MANUAL_RETRY_AFTER
                } else {
                    AUTO_RETRY_AFTER
                };
                if last.elapsed() < limit {
                    return;
                }
            }
            let needs = (
                force || cache.guides.as_ref().is_none_or(|v| !v.fresh()),
                force || cache.champions.as_ref().is_none_or(|v| !v.fresh()),
                force || cache.items.as_ref().is_none_or(|v| !v.fresh()),
                force || cache.traits.as_ref().is_none_or(|v| !v.fresh()),
                force || cache.planner.as_ref().is_none_or(|v| !v.fresh()),
                force || cache.patch.as_ref().is_none_or(|v| !v.fresh()),
            );
            if !(needs.0 || needs.1 || needs.2 || needs.3 || needs.4 || needs.5) {
                return;
            }
            cache.loading = true;
            cache.last_attempt = Some(Instant::now());
            cache.error = None;
            needs
        };

        let http = backend.http();
        let worker_backend = backend.clone();
        let shared = self.cache.clone();
        let tracker = self.tracker.clone();
        backend.spawn(async move {
            let (guides, champions, items, traits, planner, patch) = tokio::join!(
                fetch_guides(&http, need_guides),
                fetch_value(&http, CHAMPIONS_URL, need_champions, ASSETS_CACHE),
                fetch_value(&http, ITEMS_URL, need_items, ASSETS_CACHE),
                fetch_value(&http, TRAITS_URL, need_traits, ASSETS_CACHE),
                fetch_value(&http, teamcode::TEAMPLANNER_URL, need_planner, ASSETS_CACHE),
                fetch_patch(&http, need_patch),
            );

            let mut cache = shared.lock().unwrap_or_else(|e| e.into_inner());
            let mut error = None;
            apply_result(&mut cache.guides, guides, &mut error);
            apply_result(&mut cache.champions, champions, &mut error);
            apply_result(&mut cache.items, items, &mut error);
            apply_result(&mut cache.traits, traits, &mut error);

            let mut planner_updated = false;
            match planner {
                Ok(Some(value)) => {
                    cache.planner = Some(value);
                    planner_updated = true;
                }
                Ok(None) => {}
                Err(e) => log::warn!("Team Planner data unavailable: {e:?}"),
            }
            match patch {
                Ok(Some(value)) => cache.patch = Some(value),
                Ok(None) => {}
                Err(e) => log::warn!("TFT patch name unavailable: {e:?}"),
            }
            let main_fetched = need_guides || need_champions || need_items || need_traits;

            if error.is_none() && (main_fetched || planner_updated || cache.snapshot.is_none()) {
                let snapshot_parts = (
                    cache.guides.as_ref().map(|value| value.value.clone()),
                    cache.champions.as_ref().map(|value| value.value.clone()),
                    cache.items.as_ref().map(|value| value.value.clone()),
                    cache.traits.as_ref().map(|value| value.value.clone()),
                );
                if let (Some(guides), Some(champions), Some(items), Some(traits)) = snapshot_parts {
                    let mut public: Vec<Guide> = guides
                        .iter()
                        .filter(|guide| guide.is_public && guide.set.is_none_or(|set| set == SET))
                        .cloned()
                        .collect();
                    public.sort_by(|a, b| {
                        tier_order(a.tier.as_deref())
                            .cmp(&tier_order(b.tier.as_deref()))
                            .then(a.display_index.cmp(&b.display_index))
                    });
                    {
                        let mut change_tracker = tracker.lock().unwrap_or_else(|e| e.into_inner());
                        update_change_tracker(&mut change_tracker, &public);
                    }
                    let planner_map = cache.planner.as_ref().and_then(|value| {
                        teamcode::PlannerMap::from_value(&value.value, &format!("TFTSet{SET}"))
                    });
                    let mut library = TftLibrary::build(
                        Snapshot {
                            guides: public,
                            champions,
                            items,
                            traits,
                        },
                        SET,
                    );
                    library.set_planner(planner_map);
                    let library = Arc::new(library);
                    cache.snapshot = Some(library);
                }
            }
            if error.is_none() {
                cache.refreshed_at = Some(Instant::now());
            }
            cache.error = error;
            cache.loading = false;
            drop(cache);
            worker_backend.wake();
        });
    }
}

pub(crate) fn guide_key(guide: &Guide) -> String {
    guide
        .id
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(|value| format!("id:{value}"))
        .or_else(|| {
            guide
                .comp_slug
                .as_deref()
                .filter(|value| !value.trim().is_empty())
                .map(|value| format!("slug:{value}"))
        })
        .unwrap_or_else(|| {
            let champion = guide
                .main_champion
                .as_ref()
                .and_then(value_api_name)
                .unwrap_or_default();
            format!(
                "title:{}:{champion}",
                guide.title.as_deref().unwrap_or_default()
            )
        })
}

fn guide_signature(guide: &Guide) -> String {
    let serialized = serde_json::to_vec(guide).unwrap_or_default();
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in serialized {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn update_change_tracker(tracker: &mut ChangeTracker, guides: &[Guide]) {
    let mut current = HashMap::with_capacity(guides.len());
    for guide in guides {
        let key = guide_key(guide);
        current.insert(
            key,
            TrackedGuide {
                signature: guide_signature(guide),
                title: guide
                    .title
                    .clone()
                    .or_else(|| guide.meta_title.clone())
                    .unwrap_or_else(|| "TFT composition".to_owned()),
                tier: guide.tier.clone().unwrap_or_default(),
                updated: guide.updated.clone(),
            },
        );
    }

    if !tracker.initialized {
        tracker.tracked = current;
        tracker.initialized = true;
        return;
    }

    let detected_at =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).to_rfc3339();
    let mut changes = Vec::new();
    for (key, current_guide) in &current {
        let kind = match tracker.tracked.get(key) {
            None => Some("added"),
            Some(previous) if previous.signature != current_guide.signature => Some("updated"),
            _ => None,
        };
        if let Some(kind) = kind {
            changes.push(GuideChange {
                key: key.clone(),
                title: current_guide.title.clone(),
                tier: current_guide.tier.clone(),
                kind: kind.to_owned(),
                detected_at: detected_at.clone(),
                guide_updated: current_guide.updated.clone(),
            });
        }
    }
    for (key, previous) in &tracker.tracked {
        if !current.contains_key(key) {
            changes.push(GuideChange {
                key: key.clone(),
                title: previous.title.clone(),
                tier: previous.tier.clone(),
                kind: "removed".to_owned(),
                detected_at: detected_at.clone(),
                guide_updated: previous.updated.clone(),
            });
        }
    }
    changes.sort_by(|a, b| a.title.cmp(&b.title));
    if !changes.is_empty() {
        changes.append(&mut tracker.history);
        changes.truncate(40);
        tracker.history = changes;
    }
    tracker.tracked = current;
}

fn apply_result<T>(
    slot: &mut Option<Timed<T>>,
    result: Result<Option<Timed<T>>, FetchError>,
    error: &mut Option<FetchError>,
) {
    match result {
        Ok(Some(value)) => *slot = Some(value),
        Ok(None) => {}
        Err(e) => {
            if error.is_none() {
                *error = Some(e);
            }
        }
    }
}

fn tier_order(tier: Option<&str>) -> u8 {
    match tier.unwrap_or_default().to_ascii_uppercase().as_str() {
        "S" => 0,
        "A" => 1,
        "B" => 2,
        "C" => 3,
        "X" => 4,
        _ => 5,
    }
}

async fn fetch_guides(
    http: &reqwest::Client,
    needed: bool,
) -> Result<Option<Timed<Vec<Guide>>>, FetchError> {
    if !needed {
        return Ok(None);
    }
    let (value, ttl) = fetch_json(http, COMPS_URL, COMPS_CACHE).await?;
    let Some(guides) = value.get("guides").and_then(Value::as_array) else {
        return Err(FetchError::Json(
            "thiếu mảng `guides` trong phản hồi comps".to_owned(),
        ));
    };
    let mut parsed = Vec::with_capacity(guides.len());
    for (index, guide) in guides.iter().enumerate() {
        match serde_json::from_value::<Guide>(guide.clone()) {
            Ok(guide) => parsed.push(guide),
            Err(error) => log::warn!("TFT Academy: bỏ qua guide #{index} không hợp lệ: {error}"),
        }
    }
    if !guides.is_empty() && parsed.is_empty() {
        return Err(FetchError::Json(
            "không có guide nào phù hợp với cấu trúc dữ liệu".to_owned(),
        ));
    }
    Ok(Some(Timed {
        value: Arc::new(parsed),
        fetched_at: Instant::now(),
        ttl,
    }))
}

async fn fetch_value(
    http: &reqwest::Client,
    url: &str,
    needed: bool,
    fallback_ttl: Duration,
) -> Result<Option<Timed<Value>>, FetchError> {
    if !needed {
        return Ok(None);
    }
    let (value, ttl) = fetch_json(http, url, fallback_ttl).await?;
    Ok(Some(Timed {
        value: Arc::new(value),
        fetched_at: Instant::now(),
        ttl,
    }))
}

async fn fetch_patch(
    http: &reqwest::Client,
    needed: bool,
) -> Result<Option<Timed<String>>, FetchError> {
    if !needed {
        return Ok(None);
    }
    let response = http
        .get(PATCH_URL)
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .map_err(classify_network)?;
    let status = response.status();
    if !status.is_success() {
        return Err(FetchError::Http(status.as_u16()));
    }
    let body = response.text().await.map_err(classify_network)?;
    let patch = parse_patch(&body)
        .ok_or_else(|| FetchError::Json("không thấy tên bản vá trong trang".to_owned()))?;
    Ok(Some(Timed {
        value: Arc::new(patch),
        fetched_at: Instant::now(),
        ttl: PATCH_CACHE,
    }))
}

static PATCH_NAME: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"(?i)\bpatch\s+([0-9]{1,3}\.[0-9]{1,2}[a-z]?)\b").unwrap()
});

/// The patch name TFT Academy puts in its page title, like `19.1c`.
fn parse_patch(html: &str) -> Option<String> {
    PATCH_NAME
        .captures(html)
        .map(|found| found[1].to_ascii_lowercase())
}

async fn fetch_json(
    http: &reqwest::Client,
    url: &str,
    fallback_ttl: Duration,
) -> Result<(Value, Duration), FetchError> {
    let response = http
        .get(url)
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .map_err(classify_network)?;
    let status = response.status();
    if !status.is_success() {
        return Err(FetchError::Http(status.as_u16()));
    }
    let ttl = response
        .headers()
        .get(reqwest::header::CACHE_CONTROL)
        .and_then(|value| value.to_str().ok())
        .and_then(parse_max_age)
        .unwrap_or(fallback_ttl);
    let body = response.bytes().await.map_err(classify_network)?;
    let value = serde_json::from_slice::<Value>(&body)
        .map_err(|error| FetchError::Json(error.to_string()))?;
    if value.is_null() {
        return Err(FetchError::Json("phản hồi JSON là null".to_owned()));
    }
    Ok((value, ttl))
}

fn classify_network(error: reqwest::Error) -> FetchError {
    if error.is_timeout() {
        FetchError::Timeout
    } else {
        FetchError::Network(error.to_string())
    }
}

fn parse_max_age(cache_control: &str) -> Option<Duration> {
    cache_control.split(',').find_map(|directive| {
        let (name, value) = directive.trim().split_once('=')?;
        if !name.trim().eq_ignore_ascii_case("max-age") {
            return None;
        }
        value
            .trim()
            .trim_matches('"')
            .parse::<u64>()
            .ok()
            .map(Duration::from_secs)
    })
}

pub fn value_api_name(value: &Value) -> Option<&str> {
    value
        .as_str()
        .or_else(|| value.get("apiName").and_then(Value::as_str))
}

pub fn champion_icon_url(api_name: &str) -> Option<String> {
    safe_asset_name(api_name)
        .then(|| format!("https://assets.tftacademy.com/champions/champion_icons/{api_name}.webp"))
}

pub fn item_icon_url(api_name: &str) -> Option<String> {
    safe_asset_name(api_name)
        .then(|| format!("https://assets.tftacademy.com/items/{api_name}.webp"))
}

fn safe_asset_name(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

pub(super) fn readable_api_name(api_name: &str) -> String {
    let mut name = api_name
        .strip_prefix("DA_")
        .unwrap_or(api_name)
        .replace('_', " ");
    if name.ends_with("19") {
        name.truncate(name.len() - 2);
    }
    name
}

#[derive(Clone, Debug)]
pub struct TraitCount {
    pub api_name: String,
    pub label: String,
    pub count: usize,
}

fn collect_contributions(value: &Value, counts: &mut std::collections::HashMap<String, usize>) {
    match value {
        Value::Array(values) => {
            for value in values {
                collect_contributions(value, counts);
            }
        }
        Value::Object(object) => {
            if let Some(api_name) = object.get("apiName").and_then(Value::as_str) {
                let amount = ["contribution", "count", "amount", "value", "units"]
                    .into_iter()
                    .find_map(|key| object.get(key).and_then(Value::as_u64))
                    .unwrap_or(1) as usize;
                *counts.entry(api_name.to_owned()).or_default() += amount;
            } else {
                for (key, value) in object {
                    let amount = value.as_u64().or_else(|| {
                        ["contribution", "count", "amount", "value", "units"]
                            .into_iter()
                            .find_map(|field| value.get(field).and_then(Value::as_u64))
                    });
                    if let Some(amount) = amount {
                        *counts.entry(key.clone()).or_default() += amount as usize;
                    } else {
                        collect_contributions(value, counts);
                    }
                }
            }
        }
        _ => {}
    }
}

fn read_breakpoints(value: &Value) -> Vec<usize> {
    let mut values = Vec::new();
    collect_breakpoints(value, &mut values);
    values.sort_unstable();
    values.dedup();
    values
}

fn collect_breakpoints(value: &Value, out: &mut Vec<usize>) {
    match value {
        Value::Array(values) => {
            for value in values {
                collect_breakpoints(value, out);
            }
        }
        Value::Number(number) => {
            if let Some(value) = number.as_u64() {
                out.push(value as usize);
            }
        }
        Value::Object(object) => {
            for key in [
                "minUnits",
                "units",
                "count",
                "threshold",
                "value",
                "breakpoint",
            ] {
                if let Some(value) = object.get(key).and_then(Value::as_u64) {
                    out.push(value as usize);
                }
            }
            for key in object.keys() {
                if let Ok(value) = key.parse::<usize>() {
                    out.push(value);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorites_survive_state_serialization_and_restore() {
        let state = State::default();
        assert!(state.toggle_favorite("id:guide-53"));
        let serialized = state.favorites_json();
        let restored = State::from_saved(Some(&serialized), None);
        assert!(restored.is_favorite("id:guide-53"));
    }

    #[test]
    fn parses_cache_max_age() {
        assert_eq!(
            parse_max_age("public, max-age=3600"),
            Some(Duration::from_secs(3600))
        );
        assert_eq!(
            parse_max_age("max-age=300, stale-while-revalidate=20"),
            Some(Duration::from_secs(300))
        );
        assert_eq!(parse_max_age("no-cache"), None);
    }

    #[test]
    fn ignores_non_public_guides_when_building_public_list() {
        let guides = vec![
            Guide {
                is_public: true,
                set: Some(19),
                tier: Some("A".to_owned()),
                ..Default::default()
            },
            Guide {
                is_public: false,
                set: Some(19),
                tier: Some("S".to_owned()),
                ..Default::default()
            },
        ];
        let public: Vec<_> = guides
            .into_iter()
            .filter(|guide| guide.is_public && guide.set == Some(19))
            .collect();
        assert_eq!(public.len(), 1);
        assert_eq!(public[0].tier.as_deref(), Some("A"));
    }

    #[test]
    fn change_tracker_uses_first_snapshot_as_baseline_then_detects_add_update_remove() {
        let first = Guide {
            id: Some("guide-1".to_owned()),
            title: Some("First comp".to_owned()),
            tier: Some("A".to_owned()),
            is_public: true,
            ..Default::default()
        };
        let mut tracker = ChangeTracker::default();
        update_change_tracker(&mut tracker, std::slice::from_ref(&first));
        assert!(tracker.history.is_empty());

        let updated = Guide {
            title: Some("First comp updated".to_owned()),
            ..first.clone()
        };
        let added = Guide {
            id: Some("guide-2".to_owned()),
            title: Some("New comp".to_owned()),
            tier: Some("B".to_owned()),
            is_public: true,
            ..Default::default()
        };
        update_change_tracker(&mut tracker, &[updated.clone(), added]);
        assert!(
            tracker
                .history
                .iter()
                .any(|change| change.kind == "updated")
        );
        assert!(tracker.history.iter().any(|change| change.kind == "added"));

        update_change_tracker(&mut tracker, std::slice::from_ref(&updated));
        assert!(
            tracker
                .history
                .iter()
                .any(|change| change.kind == "removed")
        );
    }

    #[test]
    fn reads_the_patch_name_from_the_page_title() {
        let html = "<head><title>Best TFT Meta Comps for Set 19 (Patch 19.1c)</title></head>";
        assert_eq!(parse_patch(html).as_deref(), Some("19.1c"));
        assert_eq!(
            parse_patch("Patch 17.2B Last Updated").as_deref(),
            Some("17.2b")
        );
        assert_eq!(parse_patch("Patch 19.1 is live").as_deref(), Some("19.1"));
        assert_eq!(parse_patch("no version here"), None);
    }
}
