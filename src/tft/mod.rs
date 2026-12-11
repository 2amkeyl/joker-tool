use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::backend::Backend;

pub mod checklist;
pub mod library;
pub mod teamcode;
pub mod ui;

pub use checklist::CompChecklist;
pub use library::{AssetKind, TftLibrary};

const SET: u32 = 19;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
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
    checklists: Arc<Mutex<HashMap<String, CompChecklist>>>,
}

#[derive(Clone)]
pub struct View {
    pub snapshot: Option<Arc<TftLibrary>>,
    pub loading: bool,
    pub error: Option<FetchError>,
}

impl State {
    pub fn from_saved(
        favorites: Option<&str>,
        changes: Option<&str>,
        checklists: Option<&str>,
    ) -> Self {
        let favorites = favorites
            .and_then(|value| serde_json::from_str::<HashSet<String>>(value).ok())
            .unwrap_or_default();
        let tracker = changes
            .and_then(|value| serde_json::from_str::<ChangeTracker>(value).ok())
            .unwrap_or_default();
        let checklists = checklists
            .and_then(|value| serde_json::from_str::<HashMap<String, CompChecklist>>(value).ok())
            .unwrap_or_default();
        Self {
            cache: Arc::new(Mutex::new(Cache::default())),
            favorites: Arc::new(Mutex::new(favorites)),
            tracker: Arc::new(Mutex::new(tracker)),
            checklists: Arc::new(Mutex::new(checklists)),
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

    pub fn checklists_json(&self) -> String {
        let checklists = self.checklists.lock().unwrap_or_else(|e| e.into_inner());
        serde_json::to_string(&*checklists).unwrap_or_else(|_| "{}".to_owned())
    }

    pub fn checklist_for(&self, guide: &Guide) -> CompChecklist {
        let key = guide_key(guide);
        let mut all = self.checklists.lock().unwrap_or_else(|e| e.into_inner());
        let checklist = all.entry(key).or_default();
        checklist::reconcile_for_guide(checklist, guide);
        checklist.clone()
    }

    pub fn set_checklist_unit_acquired(
        &self,
        guide: &Guide,
        champion_api_name: &str,
        acquired: bool,
    ) {
        let _ = self.checklist_for(guide);
        let key = guide_key(guide);
        let mut all = self.checklists.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(unit) = all
            .get_mut(&key)
            .and_then(|checklist| checklist.units.get_mut(champion_api_name))
        {
            unit.acquired = acquired;
        }
    }

    pub fn set_checklist_item_completed(
        &self,
        guide: &Guide,
        champion_api_name: &str,
        item_api_name: &str,
        completed: bool,
    ) {
        let _ = self.checklist_for(guide);
        let key = guide_key(guide);
        let mut all = self.checklists.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(unit) = all
            .get_mut(&key)
            .and_then(|checklist| checklist.units.get_mut(champion_api_name))
        {
            if completed {
                unit.completed_items.insert(item_api_name.to_owned());
            } else {
                unit.completed_items.remove(item_api_name);
            }
        }
    }

    pub fn reset_checklist(&self, guide: &Guide) {
        self.checklists
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&guide_key(guide));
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

    fn start_load(&self, backend: &Backend, force: bool) {
        let (need_guides, need_champions, need_items, need_traits, need_planner) = {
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
            );
            if !needs.0 && !needs.1 && !needs.2 && !needs.3 && !needs.4 {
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
        let checklists = self.checklists.clone();
        backend.spawn(async move {
            let (guides, champions, items, traits, planner) = tokio::join!(
                fetch_guides(&http, need_guides),
                fetch_value(&http, CHAMPIONS_URL, need_champions, ASSETS_CACHE),
                fetch_value(&http, ITEMS_URL, need_items, ASSETS_CACHE),
                fetch_value(&http, TRAITS_URL, need_traits, ASSETS_CACHE),
                fetch_value(&http, teamcode::TEAMPLANNER_URL, need_planner, ASSETS_CACHE),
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
                    {
                        let mut saved = checklists.lock().unwrap_or_else(|e| e.into_inner());
                        checklist::reconcile_library(&mut saved, &library.guides);
                    }
                    cache.snapshot = Some(library);
                }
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

pub fn main_cost(guide: &Guide) -> Option<u8> {
    let value = guide.main_champion.as_ref()?.get("cost")?;
    value
        .as_u64()
        .or_else(|| value.as_str().and_then(|text| text.parse::<u64>().ok()))
        .and_then(|cost| u8::try_from(cost).ok())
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

pub fn asset_name(root: &Value, api_name: &str) -> String {
    find_record(root, api_name)
        .and_then(|record| {
            ["name", "displayName", "localizedName", "title"]
                .into_iter()
                .find_map(|key| record.get(key).and_then(Value::as_str))
        })
        .map(str::to_owned)
        .unwrap_or_else(|| readable_api_name(api_name))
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

pub fn find_record<'a>(root: &'a Value, api_name: &str) -> Option<&'a Value> {
    match root {
        Value::Array(values) => values.iter().find_map(|value| find_record(value, api_name)),
        Value::Object(object) => {
            if object.get("apiName").and_then(Value::as_str) == Some(api_name) {
                return Some(root);
            }
            object.iter().find_map(|(key, value)| {
                if key == api_name && value.is_object() {
                    Some(value)
                } else {
                    find_record(value, api_name)
                }
            })
        }
        _ => None,
    }
}

#[derive(Clone, Debug)]
pub struct TraitCount {
    pub api_name: String,
    pub label: String,
    pub count: usize,
    pub active_breakpoint: Option<usize>,
}

pub fn trait_summary(final_comp: &[Unit], champions: &Value, traits: &Value) -> Vec<TraitCount> {
    let mut counts = std::collections::HashMap::<String, usize>::new();
    for unit in final_comp {
        let Some(api_name) = unit.api_name.as_deref() else {
            continue;
        };
        let Some(champion) = find_record(champions, api_name) else {
            continue;
        };
        let Some(contributions) = champion.get("traitContributions") else {
            continue;
        };
        collect_contributions(contributions, &mut counts);
    }

    let mut result = Vec::new();
    for (api_name, count) in counts {
        let record = find_record(traits, &api_name);
        let breakpoints = record
            .and_then(|value| value.get("breakpoints"))
            .map(read_breakpoints)
            .unwrap_or_default();
        let active_breakpoint = breakpoints
            .into_iter()
            .filter(|breakpoint| *breakpoint <= count)
            .max();
        if active_breakpoint.is_none() {
            continue;
        }
        let label = record
            .and_then(|value| {
                ["name", "displayName", "localizedName", "title"]
                    .into_iter()
                    .find_map(|key| value.get(key).and_then(Value::as_str))
            })
            .map(str::to_owned)
            .unwrap_or_else(|| readable_api_name(&api_name));
        result.push(TraitCount {
            api_name,
            label,
            count,
            active_breakpoint,
        });
    }
    result.sort_by(|a, b| b.count.cmp(&a.count).then(a.label.cmp(&b.label)));
    result.truncate(5);
    result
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
        let restored = State::from_saved(Some(&serialized), None, None);
        assert!(restored.is_favorite("id:guide-53"));
    }

    #[test]
    fn checklist_progress_round_trips_and_is_scoped_to_each_guide() {
        let state = State::default();
        let first = Guide {
            id: Some("guide-53-a".to_owned()),
            final_comp: vec![Unit {
                api_name: Some("Champion_A".to_owned()),
                items: vec![serde_json::json!({"apiName": "Item_A"})],
                ..Default::default()
            }],
            ..Default::default()
        };
        let second = Guide {
            id: Some("guide-53-b".to_owned()),
            ..first.clone()
        };
        state.set_checklist_unit_acquired(&first, "Champion_A", true);
        state.set_checklist_item_completed(&first, "Champion_A", "Item_A", true);

        let first_progress = state.checklist_for(&first);
        let second_progress = state.checklist_for(&second);
        assert!(first_progress.units["Champion_A"].acquired);
        assert!(
            first_progress.units["Champion_A"]
                .completed_items
                .contains("Item_A")
        );
        assert!(!second_progress.units["Champion_A"].acquired);

        let saved = state.checklists_json();
        let restored = State::from_saved(None, None, Some(&saved));
        let restored_progress = restored.checklist_for(&first);
        assert!(restored_progress.units["Champion_A"].acquired);
        assert!(
            restored_progress.units["Champion_A"]
                .completed_items
                .contains("Item_A")
        );
    }

    #[test]
    fn checklist_reconciliation_preserves_existing_progress_and_adds_new_requirements() {
        let state = State::default();
        let original = Guide {
            id: Some("guide-53".to_owned()),
            final_comp: vec![
                Unit {
                    api_name: Some("Champion_A".to_owned()),
                    items: vec![
                        serde_json::json!({"apiName": "Item_A"}),
                        serde_json::json!({"apiName": "Item_B"}),
                    ],
                    ..Default::default()
                },
                Unit {
                    api_name: Some("Champion_B".to_owned()),
                    items: vec![serde_json::json!({"apiName": "Item_C"})],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        state.set_checklist_unit_acquired(&original, "Champion_A", true);
        state.set_checklist_item_completed(&original, "Champion_A", "Item_A", true);
        state.set_checklist_item_completed(&original, "Champion_A", "Item_B", true);
        state.set_checklist_unit_acquired(&original, "Champion_B", true);

        let updated = Guide {
            final_comp: vec![
                Unit {
                    api_name: Some("Champion_A".to_owned()),
                    items: vec![
                        serde_json::json!({"apiName": "Item_B"}),
                        serde_json::json!({"apiName": "Item_D"}),
                    ],
                    ..Default::default()
                },
                Unit {
                    api_name: Some("Champion_C".to_owned()),
                    ..Default::default()
                },
            ],
            ..original.clone()
        };

        let progress = state.checklist_for(&updated);
        assert!(progress.units["Champion_A"].acquired);
        assert!(
            progress.units["Champion_A"]
                .completed_items
                .contains("Item_B")
        );
        assert!(
            !progress.units["Champion_A"]
                .completed_items
                .contains("Item_A")
        );
        assert!(
            !progress.units["Champion_A"]
                .completed_items
                .contains("Item_D")
        );
        assert!(!progress.units.contains_key("Champion_B"));
        assert!(!progress.units["Champion_C"].acquired);
    }

    #[test]
    fn resetting_checklist_clears_only_the_selected_guide() {
        let state = State::default();
        let first = Guide {
            id: Some("guide-a".to_owned()),
            final_comp: vec![Unit {
                api_name: Some("A".to_owned()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let second = Guide {
            id: Some("guide-b".to_owned()),
            ..first.clone()
        };
        state.set_checklist_unit_acquired(&first, "A", true);
        state.set_checklist_unit_acquired(&second, "A", true);
        state.reset_checklist(&first);
        assert!(!state.checklist_for(&first).units["A"].acquired);
        assert!(state.checklist_for(&second).units["A"].acquired);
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
    fn reads_main_champion_cost_as_number_or_numeric_string() {
        let numeric = Guide {
            main_champion: Some(serde_json::json!({"apiName": "A", "cost": 4})),
            ..Default::default()
        };
        let string = Guide {
            main_champion: Some(serde_json::json!({"apiName": "B", "cost": "2"})),
            ..Default::default()
        };
        assert_eq!(main_cost(&numeric), Some(4));
        assert_eq!(main_cost(&string), Some(2));
    }

    #[test]
    fn finds_assets_in_nested_payloads() {
        let value = serde_json::json!({"champions": [{"apiName": "DA_Ahri19", "name": "Ahri"}]});
        assert_eq!(asset_name(&value, "DA_Ahri19"), "Ahri");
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
    fn builds_trait_summary_from_api_contributions_and_breakpoints() {
        let champions = serde_json::json!({"champions": [
            {"apiName": "A", "traitContributions": [{"apiName": "T", "count": 1}]},
            {"apiName": "B", "traitContributions": [{"apiName": "T", "count": 1}]}
        ]});
        let traits = serde_json::json!({"traits": [{"apiName": "T", "name": "Test Trait", "breakpoints": [2, 4]}]});
        let comp = vec![
            Unit {
                api_name: Some("A".to_owned()),
                ..Default::default()
            },
            Unit {
                api_name: Some("B".to_owned()),
                ..Default::default()
            },
        ];
        let summary = trait_summary(&comp, &champions, &traits);
        assert_eq!(summary.len(), 1);
        assert_eq!(summary[0].label, "Test Trait");
        assert_eq!(summary[0].active_breakpoint, Some(2));
    }
}
