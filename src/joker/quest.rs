use super::CancellationToken;
use super::ProgressEvent;
use anyhow::Result;
use base64::Engine;
use chrono::{DateTime, TimeZone, Utc};
use regex::Regex;
use reqwest::header::{HeaderMap, HeaderValue};
use serde_json::{Value, json};
use std::sync::LazyLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc::UnboundedSender;
use tokio::time::sleep;

const API_BASE: &str = "https://discord.com/api/v9";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
    (KHTML, like Gecko) discord/1.0.9175 Chrome/128.0.6613.186 Electron/32.2.7 Safari/537.36";

pub const HEARTBEAT_INTERVAL: u64 = 20;
pub const MAX_FAILS: u32 = 5;
pub const MAX_ATTEMPTS: u32 = 3;
pub const FALLBACK_BUILD: u64 = 504_649;

pub const SUPPORTED_TASKS: &[&str] = &[
    "WATCH_VIDEO",
    "PLAY_ON_DESKTOP",
    "STREAM_ON_DESKTOP",
    "PLAY_ACTIVITY",
    "WATCH_VIDEO_ON_MOBILE",
];

static BUILD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?:buildNumber|build_number|BUILD_NUMBER)["\s:=]+["\s]*(\d{5,7})"#)
        .expect("valid regex")
});

static BUILD_CACHE: LazyLock<std::sync::Mutex<(u64, f64)>> =
    LazyLock::new(|| std::sync::Mutex::new((FALLBACK_BUILD, 0.0)));

pub(crate) fn unix_f64() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn random_u64() -> u64 {
    let bytes = uuid::Uuid::new_v4();
    let mut value = [0_u8; 8];
    value.copy_from_slice(&bytes.as_bytes()[..8]);
    u64::from_be_bytes(value)
}

fn random_f64() -> f64 {
    (random_u64() >> 11) as f64 / 9_007_199_254_740_992.0
}

fn random_u32() -> u32 {
    random_u64() as u32
}

#[derive(Debug, Clone)]
pub struct UserInfo {
    pub id: String,
    pub username: String,
    pub global_name: Option<String>,
    pub avatar: Option<String>,
}

impl UserInfo {
    pub fn display(&self) -> String {
        if let Some(gn) = &self.global_name
            && !gn.is_empty()
        {
            return gn.clone();
        }
        self.username.clone()
    }
}

pub async fn validate_token(token: &str) -> Result<UserInfo, String> {
    let mut auth = HeaderValue::from_str(token)
        .map_err(|_| crate::tr!("joker-token-invalid-chars").to_owned())?;
    auth.set_sensitive(true);
    let build = get_build_number().await;
    let super_props = HeaderValue::from_str(&make_super_properties(build))
        .map_err(|e| crate::tr!("joker-http-client-error", error = e.to_string()))?;

    let mut headers = HeaderMap::new();
    headers.insert("Authorization", auth);
    headers.insert("X-Super-Properties", super_props);
    headers.insert("X-Discord-Locale", HeaderValue::from_static("en-US"));
    headers.insert("Origin", HeaderValue::from_static("https://discord.com"));

    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .default_headers(headers)
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| crate::tr!("joker-http-client-error", error = e.to_string()))?;

    let resp = client
        .get(format!("{}/users/@me", API_BASE))
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                crate::tr!("joker-discord-timeout").to_owned()
            } else {
                let kind = if e.is_connect() {
                    "connect"
                } else if e.is_builder() {
                    "request"
                } else {
                    "network"
                };
                crate::tr!("joker-discord-connect-error", error = kind)
            }
        })?;
    let status = resp.status().as_u16();

    match status {
        200 => {}
        401 => return Err(crate::tr!("joker-token-rejected").to_owned()),
        403 => return Err(crate::tr!("joker-token-blocked").to_owned()),
        429 => return Err(crate::tr!("joker-token-rate-limited").to_owned()),
        500..=599 => return Err(crate::tr!("joker-discord-server-error", status = status)),
        _ => return Err(crate::tr!("joker-discord-status", status = status)),
    }

    let data: Value = resp.json().await.map_err(|e| {
        crate::tr!(
            "joker-response-read-error",
            error = e.without_url().to_string()
        )
    })?;
    let id = data
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if id.is_empty() {
        return Err(crate::tr!(
            "joker-response-read-error",
            error = "missing id"
        ));
    }
    Ok(UserInfo {
        id,
        username: data
            .get("username")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string(),
        global_name: data
            .get("global_name")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        avatar: data
            .get("avatar")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
    })
}

async fn fetch_latest_build_number() -> u64 {
    let ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Safari/537.36";
    let client = match reqwest::Client::builder().user_agent(ua).build() {
        Ok(c) => c,
        Err(_) => return FALLBACK_BUILD,
    };
    let html = match client
        .get("https://discord.com/app")
        .timeout(Duration::from_secs(15))
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => match r.text().await {
            Ok(t) => t,
            Err(_) => return FALLBACK_BUILD,
        },
        _ => return FALLBACK_BUILD,
    };
    if let Some(m) = BUILD_RE.captures(&html)
        && let Ok(n) = m[1].parse()
    {
        return n;
    }
    FALLBACK_BUILD
}

pub async fn get_build_number() -> u64 {
    let now = unix_f64();
    {
        let cache = BUILD_CACHE
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if cache.1 > 0.0 && now - cache.1 < 21600.0 {
            return cache.0;
        }
    }
    let v = fetch_latest_build_number().await;
    {
        let mut cache = BUILD_CACHE
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        cache.0 = v;
        cache.1 = now;
    }
    v
}

pub fn _get<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    let obj = v.as_object()?;
    for k in keys {
        if let Some(val) = obj.get(*k) {
            return Some(val);
        }
    }
    None
}

pub fn parse_expiry_datetime(value: &str) -> Option<DateTime<Utc>> {
    let value = value.trim();
    if let Ok(parsed) = DateTime::parse_from_rfc3339(value) {
        return Some(parsed.with_timezone(&Utc));
    }

    value.parse::<i64>().ok().and_then(datetime_from_unix)
}

fn datetime_from_unix(timestamp: i64) -> Option<DateTime<Utc>> {
    if timestamp.unsigned_abs() >= 100_000_000_000 {
        Utc.timestamp_millis_opt(timestamp).single()
    } else {
        Utc.timestamp_opt(timestamp, 0).single()
    }
}

fn parse_expiry_value(value: &Value) -> Option<DateTime<Utc>> {
    match value {
        Value::String(text) => parse_expiry_datetime(text),
        Value::Number(number) => {
            let timestamp = number
                .as_i64()
                .or_else(|| number.as_u64().and_then(|v| i64::try_from(v).ok()))?;
            datetime_from_unix(timestamp)
        }
        _ => None,
    }
}

fn quest_expiry_value(q: &Value) -> Option<&Value> {
    q.get("config")
        .and_then(|config| _get(config, &["expiresAt", "expires_at"]))
}

pub fn user_status(q: &Value) -> Option<&Value> {
    _get(q, &["userStatus", "user_status"])
}

pub fn task_config(q: &Value) -> Option<&Value> {
    q.get("config").and_then(|c| {
        _get(
            c,
            &[
                "taskConfig",
                "task_config",
                "taskConfigV2",
                "task_config_v2",
            ],
        )
    })
}

pub fn quest_name(q: &Value) -> String {
    let cfg = q.get("config");
    let msgs = cfg.and_then(|c| c.get("messages"));
    let app = cfg.and_then(|c| c.get("application"));
    let name = msgs
        .and_then(|m| _get(m, &["questName", "quest_name"]))
        .or_else(|| msgs.and_then(|m| _get(m, &["gameTitle", "game_title"])))
        .or_else(|| app.and_then(|a| a.get("name")))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    name.unwrap_or_else(|| {
        format!(
            "Quest#{}",
            q.get("id").and_then(|v| v.as_str()).unwrap_or("?")
        )
    })
}

pub fn is_valid_task_config(t: &Value) -> bool {
    let val = match t.get("target") {
        Some(v) => v,
        None => return false,
    };
    if val.is_boolean() {
        return false;
    }
    matches!(val.as_f64(), Some(f) if f.is_finite() && f >= 1.0)
}

pub fn is_completable(q: &Value) -> bool {
    if let Some(expiry) = quest_expiry_value(q) {
        match parse_expiry_value(expiry) {
            Some(deadline) if deadline.timestamp() > unix_f64() as i64 => {}
            _ => return false,
        }
    }
    let tasks = match task_config(q).and_then(|c| c.get("tasks")) {
        Some(t) if t.is_object() => t,
        _ => return false,
    };
    SUPPORTED_TASKS
        .iter()
        .any(|t| tasks.get(*t).map(is_valid_task_config).unwrap_or(false))
}

pub fn is_enrolled(q: &Value) -> bool {
    user_status(q)
        .and_then(|u| _get(u, &["enrolledAt", "enrolled_at"]))
        .map(|v| !v.is_null())
        .unwrap_or(false)
}

pub fn is_completed(q: &Value) -> bool {
    user_status(q)
        .and_then(|u| _get(u, &["completedAt", "completed_at"]))
        .map(|v| !v.is_null())
        .unwrap_or(false)
}

pub fn get_task_type(q: &Value) -> Option<String> {
    let tasks = task_config(q)?.get("tasks")?;
    SUPPORTED_TASKS
        .iter()
        .find(|t| tasks.get(**t).map(is_valid_task_config).unwrap_or(false))
        .map(|s| s.to_string())
}

pub fn get_seconds_needed(q: &Value) -> i64 {
    let t = match get_task_type(q) {
        Some(t) => t,
        None => return 0,
    };
    let task = match task_config(q)
        .and_then(|c| c.get("tasks"))
        .and_then(|tasks| tasks.get(&t))
    {
        Some(v) if is_valid_task_config(v) => v,
        _ => return 0,
    };
    task.get("target")
        .and_then(|v| v.as_f64())
        .filter(|f| f.is_finite() && *f >= 1.0)
        .map(|f| f as i64)
        .unwrap_or(0)
}

pub fn get_seconds_done(q: &Value, needed: i64) -> f64 {
    let t = match get_task_type(q) {
        Some(t) => t,
        None => return 0.0,
    };
    let entry = match user_status(q)
        .and_then(|u| u.get("progress"))
        .and_then(|p| p.get(&t))
    {
        Some(e) if e.is_object() => e,
        _ => return 0.0,
    };
    entry
        .get("value")
        .and_then(|v| v.as_f64())
        .filter(|f| f.is_finite() && *f >= 0.0)
        .map(|f| f.min(needed as f64))
        .unwrap_or(0.0)
}

#[derive(Debug, Clone)]
pub struct QuestInfo {
    pub id: String,
    pub name: String,
    pub task_type: String,
    pub needed: i64,
    pub done: f64,
    pub completed: bool,
    pub completable: bool,
    pub expires: Option<String>,
}

impl QuestInfo {
    pub fn is_expired(&self) -> bool {
        self.expires
            .as_deref()
            .and_then(parse_expiry_datetime)
            .map(|deadline| deadline.timestamp() <= unix_f64() as i64)
            .unwrap_or(false)
    }

    pub fn selectable(&self) -> bool {
        !self.completed && self.completable && !self.is_expired()
    }
}

fn normalize_quests(data: Value) -> Vec<Value> {
    let arr = if data.is_object() {
        data.get("quests").cloned().unwrap_or(Value::Array(vec![]))
    } else {
        data
    };
    let mut quests = Vec::new();
    if let Some(arr) = arr.as_array() {
        for q in arr {
            let id_str = match q.get("id") {
                Some(v) if v.is_string() => v.as_str().unwrap().trim().to_string(),
                Some(v) if v.is_number() => v.to_string(),
                _ => continue,
            };
            if id_str.parse::<u64>().is_ok() {
                let mut q = q.clone();
                q.as_object_mut()
                    .unwrap()
                    .insert("id".into(), Value::String(id_str));
                quests.push(q);
            }
        }
    }
    quests
}

fn report_rejected(tx: Option<&UnboundedSender<ProgressEvent>>) {
    if let Some(tx) = tx {
        let _ = tx.send(ProgressEvent::TokenRejected);
    }
}

pub async fn fetch_quests(
    token: &str,
    cancel: &CancellationToken,
    tx: Option<&UnboundedSender<ProgressEvent>>,
) -> Result<Vec<QuestInfo>, String> {
    let api = tokio::select! {
        _ = cancel.cancelled() => return Err(crate::tr!("joker-cancelled").to_owned()),
        api = DiscordApi::new(token) => api.map_err(|e| crate::tr!("joker-api-client-error", error = e.to_string()))?,
    };
    let (status, data) = api.get("/quests/@me", cancel).await;
    match status {
        200 => {}
        0 => return Err(crate::tr!("joker-network-error").to_owned()),
        401 => {
            report_rejected(tx);
            return Err(crate::tr!("joker-http-401").to_owned());
        }
        s => return Err(crate::tr!("joker-http-error", status = s)),
    }
    let quests = normalize_quests(data.unwrap_or(Value::Null));
    Ok(quests
        .iter()
        .map(|q| {
            let needed = get_seconds_needed(q);
            QuestInfo {
                id: q
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                name: quest_name(q),
                task_type: get_task_type(q).unwrap_or_default(),
                needed,
                done: get_seconds_done(q, needed),
                completed: is_completed(q),
                completable: is_completable(q),
                expires: quest_expiry_value(q).and_then(|value| match value {
                    Value::String(text) => Some(text.clone()),
                    Value::Number(number) => Some(number.to_string()),
                    _ => None,
                }),
            }
        })
        .collect())
}

pub async fn list_quests(
    token: String,
    tx: UnboundedSender<ProgressEvent>,
    cancel: CancellationToken,
) {
    let result = fetch_quests(&token, &cancel, Some(&tx)).await;
    let _ = tx.send(ProgressEvent::QuestList(result));
}

pub async fn watch_quests(
    token: String,
    tx: UnboundedSender<ProgressEvent>,
    cancel: CancellationToken,
    interval: Duration,
    mut seen: std::collections::HashSet<String>,
) {
    let mut baseline = seen.is_empty();
    let mut first = true;
    loop {
        let wait = if first {
            Duration::from_secs(20)
        } else {
            interval
        };
        first = false;
        tokio::select! {
            _ = cancel.cancelled() => return,
            _ = sleep(wait) => {}
        }
        match fetch_quests(&token, &cancel, Some(&tx)).await {
            Ok(list) => {
                let available: Vec<&QuestInfo> = list.iter().filter(|q| q.selectable()).collect();
                let initial = baseline;
                let new: Vec<QuestInfo> = if initial {
                    available.iter().map(|q| (*q).clone()).collect()
                } else {
                    available
                        .iter()
                        .filter(|q| !seen.contains(&q.id))
                        .map(|q| (*q).clone())
                        .collect()
                };
                for q in &available {
                    seen.insert(q.id.clone());
                }
                let all_ids = available.iter().map(|q| q.id.clone()).collect();
                baseline = false;
                let _ = tx.send(ProgressEvent::QuestsFound {
                    new,
                    all_ids,
                    initial,
                });
            }
            Err(error)
                if error == crate::tr!("joker-http-401")
                    || error == crate::tr!("joker-cancelled") =>
            {
                let _ = tx.send(ProgressEvent::WatchStopped);
                return;
            }
            Err(error) => {
                let _ = tx.send(ProgressEvent::Log(crate::tr!(
                    "joker-quest-watch-error",
                    error = error
                )));
            }
        }
    }
}

struct DiscordApi {
    http: reqwest::Client,
    notify: Option<UnboundedSender<ProgressEvent>>,
}

impl DiscordApi {
    async fn new(token: &str) -> Result<Self> {
        let build = get_build_number().await;
        let super_props = make_super_properties(build);

        let mut headers = HeaderMap::new();
        headers.insert("Authorization", HeaderValue::from_str(token)?);
        headers.insert("Content-Type", HeaderValue::from_static("application/json"));
        headers.insert("User-Agent", HeaderValue::from_static(USER_AGENT));
        headers.insert("X-Super-Properties", HeaderValue::from_str(&super_props)?);
        headers.insert("X-Discord-Locale", HeaderValue::from_static("en-US"));
        headers.insert("Origin", HeaderValue::from_static("https://discord.com"));

        let http = reqwest::Client::builder()
            .default_headers(headers)
            .timeout(Duration::from_secs(20))
            .build()?;
        Ok(Self { http, notify: None })
    }

    async fn request(
        &self,
        method: reqwest::Method,
        path: &str,
        payload: Option<Value>,
        cancel: &CancellationToken,
    ) -> (u16, Option<Value>) {
        let url = format!("{}{}", API_BASE, path);

        for attempt in 0..3u32 {
            if cancel.is_cancelled() {
                return (0, None);
            }
            let mut req = self.http.request(method.clone(), &url);
            if let Some(p) = &payload {
                req = req.json(p);
            }

            let send_fut = req.send();
            let res = tokio::select! {
                _ = cancel.cancelled() => return (0, None),
                r = send_fut => r
            };

            match res {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    let body: Value = resp.json().await.unwrap_or(Value::Null);
                    if status == 401 {
                        report_rejected(self.notify.as_ref());
                    }

                    if status == 429 {
                        let retry_after = body
                            .get("retry_after")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(5.0);
                        if attempt < 2 {
                            let wait = retry_after + random_f64() + 0.5;
                            if let Some(tx) = &self.notify {
                                let _ = tx.send(ProgressEvent::RateLimit {
                                    secs: wait.ceil() as u64,
                                });
                            }
                            tokio::select! {
                                _ = cancel.cancelled() => return (0, None),
                                _ = sleep(Duration::from_secs_f64(wait)) => {}
                            }
                            continue;
                        } else {
                            return (429, Some(body));
                        }
                    }

                    if matches!(status, 500..=504) && method == reqwest::Method::POST {
                        return (status, Some(body));
                    } else if matches!(status, 500..=504) && attempt < 2 {
                        tokio::select! { _ = cancel.cancelled() => return (0, None), _ = sleep(Duration::from_secs(2)) => {} }
                        continue;
                    }
                    return (status, Some(body));
                }
                Err(_) => {
                    if method == reqwest::Method::POST {
                        return (0, None);
                    }
                    if attempt < 2 {
                        tokio::select! { _ = cancel.cancelled() => return (0, None), _ = sleep(Duration::from_secs(2)) => {} }
                    }
                }
            }
        }
        (0, None)
    }

    async fn get(&self, path: &str, cancel: &CancellationToken) -> (u16, Option<Value>) {
        self.request(reqwest::Method::GET, path, None, cancel).await
    }
    async fn post(
        &self,
        path: &str,
        payload: Option<Value>,
        cancel: &CancellationToken,
    ) -> (u16, Option<Value>) {
        self.request(reqwest::Method::POST, path, payload, cancel)
            .await
    }
}

fn make_super_properties(build_number: u64) -> String {
    let obj = json!({
        "os": "Windows", "browser": "Discord Client", "release_channel": "stable",
        "client_version": "1.0.9175", "os_arch": "x64", "app_arch": "x64", "system_locale": "en-US",
        "browser_user_agent": USER_AGENT, "browser_version": "32.2.7",
        "client_build_number": build_number, "native_build_number": 59498, "client_event_source": null,
    });
    base64::engine::general_purpose::STANDARD.encode(serde_json::to_vec(&obj).unwrap())
}

pub async fn run_quest_session(
    token: String,
    tx: UnboundedSender<ProgressEvent>,
    cancel: CancellationToken,
    filter: Option<Vec<String>>,
) {
    let emit = |e: ProgressEvent| {
        let _ = tx.send(e);
    };
    emit(ProgressEvent::Log(
        crate::tr!("joker-quest-starting").to_owned(),
    ));

    let api = tokio::select! {
        _ = cancel.cancelled() => {
            emit(ProgressEvent::QuestAllDone { completed: 0, failed: 0, reason: crate::tr!("joker-cancelled").to_owned() });
            return;
        }
        result = DiscordApi::new(&token) => match result {
            Ok(mut api) => {
                api.notify = Some(tx.clone());
                api
            }
            Err(error) => {
                emit(ProgressEvent::QuestAllDone {
                    completed: 0,
                    failed: 0,
                    reason: crate::tr!("joker-api-client-error", error = error.to_string()),
                });
                return;
            }
        }
    };

    emit(ProgressEvent::Log(
        crate::tr!("joker-quest-scanning").to_owned(),
    ));

    match run_quest_inner(&api, &tx, &cancel, filter.as_deref()).await {
        Ok(_) => {}
        Err((completed, failed, reason)) => {
            emit(ProgressEvent::QuestAllDone {
                completed,
                failed,
                reason,
            });
        }
    }
}

async fn run_quest_inner(
    api: &DiscordApi,
    tx: &UnboundedSender<ProgressEvent>,
    cancel: &CancellationToken,
    filter: Option<&[String]>,
) -> Result<(), (usize, usize, String)> {
    let mut attempts: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    let mut total_completed = 0usize;
    let mut total_failed = 0usize;
    let mut worker_fails = 0u32;
    let mut enroll_fails: std::collections::HashMap<String, u32> = std::collections::HashMap::new();

    loop {
        if cancel.is_cancelled() {
            return Err((
                total_completed,
                total_failed,
                crate::tr!("joker-cancelled").to_owned(),
            ));
        }

        let (status, data) = api.get("/quests/@me", cancel).await;
        if status == 401 {
            return Err((
                total_completed,
                total_failed,
                crate::tr!("joker-token-rejected").to_owned(),
            ));
        }
        if status != 200 {
            worker_fails += 1;
            if worker_fails >= MAX_FAILS {
                return Err((
                    total_completed,
                    total_failed,
                    crate::tr!("joker-quest-fetch-failed", status = status),
                ));
            }
            let _ = tx.send(ProgressEvent::Log(crate::tr!(
                "joker-quest-retry",
                status = status
            )));
            tokio::select! { _ = cancel.cancelled() => return Err((total_completed, total_failed, crate::tr!("joker-cancelled").to_owned())), _ = sleep(Duration::from_secs(5)) => {} }
            continue;
        }

        let mut quests: Vec<Value> = normalize_quests(data.unwrap_or(Value::Null));
        if let Some(sel) = filter {
            quests.retain(|q| {
                q.get("id")
                    .and_then(|v| v.as_str())
                    .map(|id| sel.iter().any(|s| s == id))
                    .unwrap_or(false)
            });
            quests.sort_by_key(|q| {
                let id = q.get("id").and_then(|v| v.as_str()).unwrap_or("");
                sel.iter().position(|s| s == id).unwrap_or(usize::MAX)
            });
        }

        let pending: Vec<&Value> = quests
            .iter()
            .filter(|q| {
                !is_enrolled(q)
                    && !is_completed(q)
                    && is_completable(q)
                    && *enroll_fails
                        .get(q.get("id").and_then(|v| v.as_str()).unwrap_or(""))
                        .unwrap_or(&0)
                        < MAX_ATTEMPTS
            })
            .collect();

        if !pending.is_empty() {
            let mut enrolled_any = false;
            for q in &pending {
                if cancel.is_cancelled() {
                    return Err((
                        total_completed,
                        total_failed,
                        crate::tr!("joker-cancelled").to_owned(),
                    ));
                }
                let qid = q.get("id").and_then(|v| v.as_str()).unwrap_or("");

                let _ = tx.send(ProgressEvent::Log(crate::tr!(
                    "joker-quest-enrolling",
                    name = quest_name(q)
                )));
                if enroll_quest(api, q, cancel).await {
                    enrolled_any = true;
                } else {
                    *enroll_fails.entry(qid.to_string()).or_insert(0) += 1;
                }
                tokio::select! { _ = cancel.cancelled() => return Err((total_completed, total_failed, crate::tr!("joker-cancelled").to_owned())), _ = sleep(Duration::from_secs(3)) => {} }
            }
            if enrolled_any {
                tokio::select! {
                    _ = cancel.cancelled() => return Err((total_completed, total_failed, crate::tr!("joker-cancelled").to_owned())),
                    _ = sleep(Duration::from_secs(2)) => {}
                }
            }
            continue;
        }

        let actionable: Vec<Value> = quests
            .iter()
            .filter(|q| is_enrolled(q) && !is_completed(q) && is_completable(q))
            .filter(|q| {
                let qid = q
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                attempts.get(&qid).copied().unwrap_or(0) < MAX_ATTEMPTS
            })
            .cloned()
            .collect();

        if actionable.is_empty() {
            let reason = if total_completed > 0 {
                crate::tr!("joker-quest-all-finished", count = total_completed)
            } else {
                crate::tr!("joker-quest-no-active").to_owned()
            };
            let _ = tx.send(ProgressEvent::QuestAllDone {
                completed: total_completed,
                failed: total_failed,
                reason,
            });
            return Ok(());
        }

        for q in &actionable {
            if cancel.is_cancelled() {
                return Err((
                    total_completed,
                    total_failed,
                    crate::tr!("joker-cancelled").to_owned(),
                ));
            }
            let qid = q
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let name = quest_name(q);
            *attempts.entry(qid).or_insert(0) += 1;

            match process_quest(api, q, tx, cancel).await {
                Ok(()) => {
                    total_completed += 1;
                    let _ = tx.send(ProgressEvent::QuestCompleted {
                        name,
                        success: true,
                        reason: None,
                    });
                }
                Err(QuestError::Abort(e)) => {
                    let _ = tx.send(ProgressEvent::QuestCompleted {
                        name,
                        success: false,
                        reason: Some(e.clone()),
                    });
                    return Err((
                        total_completed,
                        total_failed,
                        crate::tr!("joker-stop-on-error", error = e.to_string()),
                    ));
                }
                Err(QuestError::Fail(e)) => {
                    total_failed += 1;
                    let _ = tx.send(ProgressEvent::QuestCompleted {
                        name,
                        success: false,
                        reason: Some(e),
                    });
                }
            }
        }

        tokio::select! { _ = cancel.cancelled() => return Err((total_completed, total_failed, crate::tr!("joker-cancelled").to_owned())), _ = sleep(Duration::from_secs(3)) => {} }
        worker_fails = 0;
    }
}

#[derive(Debug)]
enum QuestError {
    Abort(String),
    Fail(String),
}

const STALL_LIMIT: u32 = 10;

struct StallGuard {
    last: f64,
    stalled: u32,
}

impl StallGuard {
    fn new(start: f64) -> Self {
        Self {
            last: start,
            stalled: 0,
        }
    }

    fn check(&mut self, sec_done: f64) -> Result<(), QuestError> {
        if sec_done > self.last {
            self.last = sec_done;
            self.stalled = 0;
            return Ok(());
        }
        self.stalled += 1;
        if self.stalled >= STALL_LIMIT {
            Err(QuestError::Fail(
                crate::tr!("joker-quest-no-progress").to_owned(),
            ))
        } else {
            Ok(())
        }
    }
}

fn count_failure(fails: &mut u32, status: u16) -> Result<(), QuestError> {
    *fails += 1;
    if *fails >= MAX_FAILS {
        Err(QuestError::Fail(crate::tr!(
            "joker-quest-fetch-failed",
            status = status
        )))
    } else {
        Ok(())
    }
}

fn body_completed(body: &Option<Value>) -> bool {
    body.as_ref()
        .and_then(|b| b.get("completed_at"))
        .map(|v| !v.is_null())
        .unwrap_or(false)
}

async fn sleep_or_abort(cancel: &CancellationToken, secs: u64) -> Result<(), QuestError> {
    tokio::select! {
        _ = cancel.cancelled() => Err(QuestError::Abort(crate::tr!("joker-cancelled").to_owned())),
        _ = sleep(Duration::from_secs(secs)) => Ok(()),
    }
}

async fn confirm_completion(
    api: &DiscordApi,
    qid: &str,
    status: u16,
    body: &Option<Value>,
    cancel: &CancellationToken,
    not_done: &str,
) -> Result<(), QuestError> {
    if status == 200 && body_completed(body) {
        return Ok(());
    }
    sleep_or_abort(cancel, 2).await?;
    if verify_completed(api, qid, cancel).await {
        return Ok(());
    }
    Err(QuestError::Fail(not_done.into()))
}

async fn enroll_quest(api: &DiscordApi, quest: &Value, cancel: &CancellationToken) -> bool {
    let qid = match quest.get("id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return false,
    };
    let payload = json!({ "location": 11, "is_targeted": false, "metadata_raw": null, "metadata_sealed": null });
    let (status, _) = api
        .post(&format!("/quests/{}/enroll", qid), Some(payload), cancel)
        .await;
    matches!(status, 200 | 201 | 204)
}

async fn process_quest(
    api: &DiscordApi,
    quest: &Value,
    tx: &UnboundedSender<ProgressEvent>,
    cancel: &CancellationToken,
) -> Result<(), QuestError> {
    let task_type = match get_task_type(quest) {
        Some(t) => t,
        None => {
            return Err(QuestError::Fail(
                crate::tr!("joker-quest-unknown-task").to_owned(),
            ));
        }
    };
    let name = quest_name(quest);
    let needed = get_seconds_needed(quest) as f64;
    let done = get_seconds_done(quest, needed as i64);

    let _ = tx.send(ProgressEvent::Log(crate::tr!(
        "joker-quest-progress",
        name = name.as_str(),
        task = task_type.as_str(),
        done = format!("{done:.0}"),
        needed = format!("{needed:.0}")
    )));

    if task_type == "WATCH_VIDEO" || task_type == "WATCH_VIDEO_ON_MOBILE" {
        complete_video(api, quest, &name, &task_type, tx, cancel).await
    } else {
        complete_heartbeat(api, quest, &name, &task_type, tx, cancel).await
    }
}

async fn complete_video(
    api: &DiscordApi,
    quest: &Value,
    name: &str,
    task_type: &str,
    tx: &UnboundedSender<ProgressEvent>,
    cancel: &CancellationToken,
) -> Result<(), QuestError> {
    let qid = quest
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let sec_needed = get_seconds_needed(quest) as f64;
    let mut sec_done = get_seconds_done(quest, sec_needed as i64);
    let enrolled_ts = unix_f64();
    let speed = 7.0;
    let max_future = 10.0;
    let mut fails = 0u32;
    let mut stall = StallGuard::new(sec_done);
    let mut last_emit = Instant::now() - Duration::from_secs(10);

    while sec_done < sec_needed {
        if cancel.is_cancelled() {
            return Err(QuestError::Abort(crate::tr!("joker-cancelled").to_owned()));
        }
        let max_allowed = (unix_f64() - enrolled_ts) + max_future;
        let diff = max_allowed - sec_done;
        let timestamp = sec_done + speed;

        if diff >= speed {
            let payload = json!({ "timestamp": (timestamp + random_f64()).min(sec_needed) });
            let (status, body) = api
                .post(
                    &format!("/quests/{}/video-progress", qid),
                    Some(payload),
                    cancel,
                )
                .await;

            if status == 200 {
                fails = 0;
                if body_completed(&body) {
                    return Ok(());
                }
                sec_done = timestamp.min(sec_needed);
                stall.check(sec_done)?;

                if last_emit.elapsed().as_millis() > 500 {
                    let _ = tx.send(ProgressEvent::QuestUpdate {
                        name: name.to_string(),
                        task_type: task_type.to_string(),
                        sec_done,
                        sec_needed,
                    });
                    last_emit = Instant::now();
                }
            } else {
                count_failure(&mut fails, status)?;
                sleep_or_abort(cancel, 2).await?;
            }
        }
        if timestamp >= sec_needed {
            break;
        }
        sleep_or_abort(cancel, 1).await?;
    }

    let (status, body) = api
        .post(
            &format!("/quests/{}/video-progress", qid),
            Some(json!({"timestamp": sec_needed})),
            cancel,
        )
        .await;
    confirm_completion(
        api,
        &qid,
        status,
        &body,
        cancel,
        crate::tr!("joker-quest-video-not-confirmed"),
    )
    .await
}

async fn complete_heartbeat(
    api: &DiscordApi,
    quest: &Value,
    name: &str,
    task_type: &str,
    tx: &UnboundedSender<ProgressEvent>,
    cancel: &CancellationToken,
) -> Result<(), QuestError> {
    let qid = quest
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let sec_needed = get_seconds_needed(quest) as f64;
    let mut sec_done = get_seconds_done(quest, sec_needed as i64);
    let stream_key = if task_type == "PLAY_ACTIVITY" {
        "call:0:1".to_string()
    } else {
        format!("call:0:{}", random_u32() % 29000 + 1000)
    };
    let mut fails = 0u32;
    let mut stall = StallGuard::new(sec_done);

    while sec_done < sec_needed {
        if cancel.is_cancelled() {
            return Err(QuestError::Abort(crate::tr!("joker-cancelled").to_owned()));
        }
        let payload = json!({"stream_key": stream_key, "terminal": false});
        let (status, body) = api
            .post(&format!("/quests/{}/heartbeat", qid), Some(payload), cancel)
            .await;

        if status == 200 {
            fails = 0;
            if let Some(progress) = body.as_ref().and_then(|b| b.get("progress"))
                && let Some(v) = progress
                    .get(task_type)
                    .and_then(|e| e.get("value"))
                    .and_then(|v| v.as_f64())
                && v.is_finite()
                && v >= 0.0
            {
                sec_done = v.min(sec_needed);
                let _ = tx.send(ProgressEvent::QuestUpdate {
                    name: name.to_string(),
                    task_type: task_type.to_string(),
                    sec_done,
                    sec_needed,
                });
            }
            if body_completed(&body) || sec_done >= sec_needed {
                break;
            }
            stall.check(sec_done)?;
        } else {
            count_failure(&mut fails, status)?;
        }

        sleep_or_abort(cancel, HEARTBEAT_INTERVAL).await?;
    }

    let (status, body) = api
        .post(
            &format!("/quests/{}/heartbeat", qid),
            Some(json!({"stream_key": stream_key, "terminal": true})),
            cancel,
        )
        .await;
    confirm_completion(
        api,
        &qid,
        status,
        &body,
        cancel,
        crate::tr!("joker-quest-heartbeat-not-confirmed"),
    )
    .await
}

async fn verify_completed(api: &DiscordApi, qid: &str, cancel: &CancellationToken) -> bool {
    let (status, data) = api.get("/quests/@me", cancel).await;
    if status == 200
        && let Some(arr) = data
            .and_then(|d| d.get("quests").cloned())
            .and_then(|v| v.as_array().cloned())
        && let Some(q) = arr
            .iter()
            .find(|q| q.get("id").and_then(|v| v.as_str()) == Some(qid))
    {
        return is_completed(q);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offline_api() -> DiscordApi {
        DiscordApi {
            http: reqwest::Client::new(),
            notify: None,
        }
    }

    #[test]
    fn quest_parser_accepts_supported_and_rejects_completed_tasks() {
        let raw = json!({
            "id": "12345",
            "config": {
                "messages": { "questName": "Watch a video" },
                "taskConfig": { "tasks": { "WATCH_VIDEO": { "target": 60 } } }
            },
            "userStatus": { "progress": { "WATCH_VIDEO": { "value": 20 } } }
        });
        assert_eq!(quest_name(&raw), "Watch a video");
        assert!(is_completable(&raw));
        assert_eq!(get_seconds_needed(&raw), 60);
        assert_eq!(get_seconds_done(&raw, 60), 20.0);
        assert_eq!(get_task_type(&raw).as_deref(), Some("WATCH_VIDEO"));
    }

    #[test]
    fn expiry_parser_accepts_rfc3339_and_unix_seconds_or_milliseconds() {
        let rfc3339 = parse_expiry_datetime("2030-01-02T03:04:05Z").unwrap();
        let seconds = parse_expiry_datetime("1893553445").unwrap();
        let milliseconds = parse_expiry_datetime("1893553445000").unwrap();
        assert_eq!(rfc3339.timestamp(), seconds.timestamp());
        assert_eq!(seconds.timestamp(), milliseconds.timestamp());
        assert!(parse_expiry_datetime("not-a-date").is_none());
    }

    #[test]
    fn normalizer_keeps_only_numeric_quest_ids() {
        let list = normalize_quests(
            json!([{"id":"123"}, {"id":"not-numeric"}, {"id":42}, {"name":"missing"}]),
        );
        assert_eq!(list.len(), 2);
        assert_eq!(list[0]["id"], "123");
        assert_eq!(list[1]["id"], "42");
    }

    #[test]
    fn stall_guard_trips_only_after_the_limit_and_resets_on_progress() {
        let mut guard = StallGuard::new(100.0);
        for _ in 0..STALL_LIMIT - 1 {
            assert!(guard.check(100.0).is_ok());
        }
        assert!(guard.check(101.0).is_ok(), "progress resets the counter");
        for _ in 0..STALL_LIMIT - 1 {
            assert!(guard.check(101.0).is_ok());
        }
        assert!(
            matches!(guard.check(101.0), Err(QuestError::Fail(_))),
            "the limit-th stalled check fails"
        );
        assert!(
            matches!(guard.check(50.0), Err(QuestError::Fail(_))),
            "going backwards is not progress"
        );
    }

    #[test]
    fn report_rejected_sends_one_event_and_tolerates_no_listener() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        report_rejected(Some(&tx));
        assert!(matches!(rx.try_recv(), Ok(ProgressEvent::TokenRejected)));
        assert!(rx.try_recv().is_err());
        report_rejected(None);
    }

    #[test]
    fn count_failure_gives_up_after_max_fails() {
        let mut fails = 0;
        for _ in 0..MAX_FAILS - 1 {
            assert!(count_failure(&mut fails, 500).is_ok());
        }
        assert!(
            matches!(count_failure(&mut fails, 500), Err(QuestError::Fail(m)) if m.contains("500"))
        );
    }

    #[test]
    fn body_completed_needs_a_non_null_completed_at() {
        assert!(body_completed(&Some(
            json!({ "completed_at": "2026-01-01T00:00:00Z" })
        )));
        assert!(!body_completed(&Some(json!({ "completed_at": null }))));
        assert!(!body_completed(&Some(json!({ "progress": {} }))));
        assert!(!body_completed(&None));
    }

    #[tokio::test]
    async fn sleep_or_abort_stops_when_cancelled_and_waits_otherwise() {
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert!(matches!(
            sleep_or_abort(&cancelled, 30).await,
            Err(QuestError::Abort(_))
        ));
        assert!(sleep_or_abort(&CancellationToken::new(), 0).await.is_ok());
    }

    #[tokio::test]
    async fn confirm_completion_accepts_an_explicit_completion_without_waiting_or_asking() {
        let body = Some(json!({ "completed_at": "2026-01-01T00:00:00Z" }));
        let res = tokio::time::timeout(
            Duration::from_millis(500),
            confirm_completion(
                &offline_api(),
                "1",
                200,
                &body,
                &CancellationToken::new(),
                "x",
            ),
        )
        .await;
        assert!(matches!(res, Ok(Ok(()))));
    }

    #[tokio::test]
    async fn confirm_completion_honours_cancellation_before_asking_discord() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        let res = confirm_completion(&offline_api(), "1", 500, &None, &cancel, "x").await;
        assert!(matches!(res, Err(QuestError::Abort(_))));
    }
}
