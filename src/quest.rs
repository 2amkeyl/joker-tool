use tokio::time::sleep;
use anyhow::Result;
use base64::Engine;
use chrono::{DateTime, TimeZone, Utc};
use regex::Regex;
use reqwest::header::{HeaderMap, HeaderValue};
use serde_json::{json, Value};
use std::sync::LazyLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;
use crate::events::ProgressEvent;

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

static BUILD_CACHE: LazyLock<parking_lot::Mutex<(u64, f64)>> =
    LazyLock::new(|| parking_lot::Mutex::new((FALLBACK_BUILD, 0.0)));

pub(crate) fn unix_f64() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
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
        if let Some(gn) = &self.global_name {
            if !gn.is_empty() { return gn.clone(); }
        }
        self.username.clone()
    }
}

pub async fn validate_token(token: &str) -> Result<UserInfo, String> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("Lỗi HTTP: {e}"))?;

    let resp = client.get(format!("{}/users/@me", API_BASE)).header("Authorization", token).send().await.map_err(|e| format!("Không kết nối được Discord: {e}"))?;
    let status = resp.status().as_u16();

    if status == 401 { return Err("Token không hợp lệ hoặc đã hết hạn.".into()); }
    if status == 403 { return Err("Bị Discord chặn (403). Thử tắt VPN hoặc đợi vài phút.".into()); }
    if status == 429 { return Err("Bị rate limit (429). Đợi 5-10 phút rồi thử lại.".into()); }
    if status != 200 { return Err(format!("Discord trả mã {status}.")); }

    let data: Value = resp.json().await.map_err(|e| format!("Không đọc được response: {e}"))?;
    Ok(UserInfo {
        id: data.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        username: data.get("username").and_then(|v| v.as_str()).unwrap_or("unknown").to_string(),
        global_name: data.get("global_name").and_then(|v| v.as_str()).map(|s| s.to_string()),
        avatar: data.get("avatar").and_then(|v| v.as_str()).map(|s| s.to_string()),
    })
}

async fn fetch_latest_build_number() -> u64 {
    let ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Safari/537.36";
    let client = match reqwest::Client::builder().user_agent(ua).build() { Ok(c) => c, Err(_) => return FALLBACK_BUILD };
    let html = match client.get("https://discord.com/app").timeout(Duration::from_secs(15)).send().await {
        Ok(r) if r.status().is_success() => match r.text().await { Ok(t) => t, Err(_) => return FALLBACK_BUILD },
        _ => return FALLBACK_BUILD,
    };
    if let Some(m) = BUILD_RE.captures(&html) { if let Ok(n) = m[1].parse() { return n; } }
    FALLBACK_BUILD
}

pub async fn get_build_number() -> u64 {
    let now = unix_f64();
    { let cache = BUILD_CACHE.lock(); if cache.1 > 0.0 && now - cache.1 < 21600.0 { return cache.0; } }
    let v = fetch_latest_build_number().await;
    { let mut cache = BUILD_CACHE.lock(); cache.0 = v; cache.1 = now; }
    v
}

pub fn _get<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    let obj = v.as_object()?;
    for k in keys { if let Some(val) = obj.get(*k) { return Some(val); } }
    None
}

/// Parse a quest expiry supplied as RFC3339 text or a Unix timestamp (seconds/milliseconds).
pub fn parse_expiry_datetime(value: &str) -> Option<DateTime<Utc>> {
    let value = value.trim();
    if let Ok(parsed) = DateTime::parse_from_rfc3339(value) {
        return Some(parsed.with_timezone(&Utc));
    }

    value.parse::<i64>().ok().and_then(datetime_from_unix)
}

/// Reads an integer as Unix seconds, or as milliseconds when it is too large to be seconds.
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
            let timestamp = number.as_i64().or_else(|| number.as_u64().and_then(|v| i64::try_from(v).ok()))?;
            datetime_from_unix(timestamp)
        }
        _ => None,
    }
}

fn quest_expiry_value(q: &Value) -> Option<&Value> {
    q.get("config").and_then(|config| _get(config, &["expiresAt", "expires_at"]))
}

pub fn user_status(q: &Value) -> Option<&Value> { _get(q, &["userStatus", "user_status"]) }

pub fn task_config(q: &Value) -> Option<&Value> {
    q.get("config").and_then(|c| _get(c, &["taskConfig", "task_config", "taskConfigV2", "task_config_v2"]))
}

pub fn quest_name(q: &Value) -> String {
    let cfg = q.get("config");
    let msgs = cfg.and_then(|c| c.get("messages"));
    let app = cfg.and_then(|c| c.get("application"));
    let name = msgs.and_then(|m| _get(m, &["questName", "quest_name"]))
        .or_else(|| msgs.and_then(|m| _get(m, &["gameTitle", "game_title"])))
        .or_else(|| app.and_then(|a| a.get("name")))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    name.unwrap_or_else(|| format!("Quest#{}", q.get("id").and_then(|v| v.as_str()).unwrap_or("?")))
}

pub fn is_valid_task_config(t: &Value) -> bool {
    let val = match t.get("target") { Some(v) => v, None => return false };
    if val.is_boolean() { return false; }
    matches!(val.as_f64(), Some(f) if f.is_finite() && f >= 1.0)
}

pub fn is_completable(q: &Value) -> bool {
    if let Some(expiry) = quest_expiry_value(q) {
        match parse_expiry_value(expiry) {
            Some(deadline) if deadline > Utc::now() => {}
            _ => return false,
        }
    }
    let tasks = match task_config(q).and_then(|c| c.get("tasks")) { Some(t) if t.is_object() => t, _ => return false };
    SUPPORTED_TASKS.iter().any(|t| tasks.get(*t).map(is_valid_task_config).unwrap_or(false))
}

pub fn is_enrolled(q: &Value) -> bool {
    user_status(q).and_then(|u| _get(u, &["enrolledAt", "enrolled_at"])).map(|v| !v.is_null()).unwrap_or(false)
}

pub fn is_completed(q: &Value) -> bool {
    user_status(q).and_then(|u| _get(u, &["completedAt", "completed_at"])).map(|v| !v.is_null()).unwrap_or(false)
}

pub fn get_task_type(q: &Value) -> Option<String> {
    let tasks = task_config(q)?.get("tasks")?;
    SUPPORTED_TASKS.iter().find(|t| tasks.get(**t).map(is_valid_task_config).unwrap_or(false)).map(|s| s.to_string())
}

pub fn get_seconds_needed(q: &Value) -> i64 {
    let t = match get_task_type(q) { Some(t) => t, None => return 0 };
    let task = match task_config(q).and_then(|c| c.get("tasks")).and_then(|tasks| tasks.get(&t)) {
        Some(v) if is_valid_task_config(v) => v, _ => return 0,
    };
    task.get("target").and_then(|v| v.as_f64()).filter(|f| f.is_finite() && *f >= 1.0).map(|f| f as i64).unwrap_or(0)
}

pub fn get_seconds_done(q: &Value, needed: i64) -> f64 {
    let t = match get_task_type(q) { Some(t) => t, None => return 0.0 };
    let entry = match user_status(q).and_then(|u| u.get("progress")).and_then(|p| p.get(&t)) {
        Some(e) if e.is_object() => e, _ => return 0.0,
    };
    entry.get("value").and_then(|v| v.as_f64()).filter(|f| f.is_finite() && *f >= 0.0).map(|f| f.min(needed as f64)).unwrap_or(0.0)
}

#[derive(Debug, Clone)]
pub struct QuestInfo {
    pub id: String,
    pub name: String,
    pub task_type: String,
    pub needed: i64,
    pub done: f64,
    pub enrolled: bool,
    pub completed: bool,
    pub completable: bool,
    pub expires: Option<String>,
    pub reward: Option<String>,
}

impl QuestInfo {
    pub fn is_expired(&self) -> bool {
        self.expires
            .as_deref()
            .and_then(parse_expiry_datetime)
            .map(|deadline| deadline <= Utc::now())
            .unwrap_or(false)
    }

    pub fn selectable(&self) -> bool {
        !self.completed && self.completable && !self.is_expired()
    }
}

fn quest_reward(q: &Value) -> Option<String> {
    let cfg = q.get("config")?;
    let rewards = _get(cfg, &["rewardsConfig", "rewards_config"])?;
    let first = rewards.get("rewards")?.as_array()?.first()?;
    let name = first.get("messages").and_then(|m| _get(m, &["name", "nameWithArticle", "name_with_article"])).and_then(|v| v.as_str())?;
    Some(name.trim().to_string()).filter(|s| !s.is_empty())
}

fn normalize_quests(data: Value) -> Vec<Value> {
    let arr = if data.is_object() { data.get("quests").cloned().unwrap_or(Value::Array(vec![])) } else { data };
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
                q.as_object_mut().unwrap().insert("id".into(), Value::String(id_str));
                quests.push(q);
            }
        }
    }
    quests
}

/// Tells the UI that Discord refused the saved token, so it can sign out instead of failing again and again.
fn report_rejected(tx: Option<&UnboundedSender<ProgressEvent>>) {
    if let Some(tx) = tx {
        let _ = tx.send(ProgressEvent::TokenRejected);
    }
}

pub async fn fetch_quests(token: &str, cancel: &CancellationToken, tx: Option<&UnboundedSender<ProgressEvent>>) -> Result<Vec<QuestInfo>, String> {
    let api = DiscordApi::new(token).await.map_err(|e| e.to_string())?;
    let (status, data) = api.get("/quests/@me", cancel).await;
    match status {
        200 => {}
        0 => return Err("network".to_string()),
        401 => {
            report_rejected(tx);
            return Err("HTTP 401".to_string());
        }
        s => return Err(format!("HTTP {}", s)),
    }
    let quests = normalize_quests(data.unwrap_or(Value::Null));
    Ok(quests
        .iter()
        .map(|q| {
            let needed = get_seconds_needed(q);
            QuestInfo {
                id: q.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                name: quest_name(q),
                task_type: get_task_type(q).unwrap_or_default(),
                needed,
                done: get_seconds_done(q, needed),
                enrolled: is_enrolled(q),
                completed: is_completed(q),
                completable: is_completable(q),
                expires: quest_expiry_value(q).and_then(|value| match value {
                    Value::String(text) => Some(text.clone()),
                    Value::Number(number) => Some(number.to_string()),
                    _ => None,
                }),
                reward: quest_reward(q),
            }
        })
        .collect())
}

pub async fn list_quests(token: String, tx: UnboundedSender<ProgressEvent>, cancel: CancellationToken) {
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
        let wait = if first { Duration::from_secs(20) } else { interval };
        first = false;
        tokio::select! {
            _ = cancel.cancelled() => return,
            _ = sleep(wait) => {}
        }
        if let Ok(list) = fetch_quests(&token, &cancel, Some(&tx)).await {
            let available: Vec<&QuestInfo> = list.iter().filter(|q| q.selectable()).collect();
            let new: Vec<QuestInfo> = if baseline {
                Vec::new()
            } else {
                available.iter().filter(|q| !seen.contains(&q.id)).map(|q| (*q).clone()).collect()
            };
            for q in &available {
                seen.insert(q.id.clone());
            }
            baseline = false;
            let _ = tx.send(ProgressEvent::QuestsFound { new, all_ids: seen.iter().cloned().collect() });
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

        let http = reqwest::Client::builder().default_headers(headers).timeout(Duration::from_secs(20)).build()?;
        Ok(Self { http, notify: None })
    }

    async fn request(&self, method: reqwest::Method, path: &str, payload: Option<Value>, cancel: &CancellationToken) -> (u16, Option<Value>) {
        let url = format!("{}{}", API_BASE, path);

        for attempt in 0..3u32 {
            if cancel.is_cancelled() { return (0, None); }
            let mut req = self.http.request(method.clone(), &url);
            if let Some(p) = &payload { req = req.json(p); }

            let send_fut = req.send();
            let res = tokio::select! {
                _ = cancel.cancelled() => return (0, None),
                r = send_fut => r
            };

            match res {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    let body: Value = resp.json().await.unwrap_or(Value::Null);
                    if status == 401 { report_rejected(self.notify.as_ref()); }

                    if status == 429 {
                        let retry_after = body.get("retry_after").and_then(|v| v.as_f64()).unwrap_or(5.0);
                        if attempt < 2 {
                            let wait = retry_after + rand::random::<f64>() + 0.5;
                            if let Some(tx) = &self.notify {
                                let _ = tx.send(ProgressEvent::RateLimit { secs: wait.ceil() as u64 });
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
                    if method == reqwest::Method::POST { return (0, None); }
                    if attempt < 2 {
                        tokio::select! { _ = cancel.cancelled() => return (0, None), _ = sleep(Duration::from_secs(2)) => {} }
                    }
                }
            }
        }
        (0, None)
    }

    async fn get(&self, path: &str, cancel: &CancellationToken) -> (u16, Option<Value>) { self.request(reqwest::Method::GET, path, None, cancel).await }
    async fn post(&self, path: &str, payload: Option<Value>, cancel: &CancellationToken) -> (u16, Option<Value>) { self.request(reqwest::Method::POST, path, payload, cancel).await }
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

pub async fn run_quest_session(token: String, tx: UnboundedSender<ProgressEvent>, cancel: CancellationToken, filter: Option<Vec<String>>) {
    let emit = |e: ProgressEvent| { let _ = tx.send(e); };
    emit(ProgressEvent::Log("→ Đang khởi động phiên cày quest...".into()));

    let api = match DiscordApi::new(&token).await {
        Ok(mut a) => {
            a.notify = Some(tx.clone());
            a
        }
        Err(e) => { emit(ProgressEvent::QuestAllDone { completed: 0, failed: 0, reason: format!("Không khởi tạo được API client: {e}") }); return; }
    };

    emit(ProgressEvent::Log("→ Đang quét quest...".into()));

    match run_quest_inner(&api, &tx, &cancel, filter.as_deref()).await {
        Ok(_) => {}
        Err((completed, failed, reason)) => {
            emit(ProgressEvent::QuestAllDone { completed, failed, reason });
        }
    }
}

async fn run_quest_inner(api: &DiscordApi, tx: &UnboundedSender<ProgressEvent>, cancel: &CancellationToken, filter: Option<&[String]>) -> Result<(), (usize, usize, String)> {
    let mut attempts: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    let mut total_completed = 0usize;
    let mut total_failed = 0usize;
    let mut worker_fails = 0u32;
    let mut enroll_fails: std::collections::HashMap<String, u32> = std::collections::HashMap::new();

    loop {
        if cancel.is_cancelled() { return Err((total_completed, total_failed, "Đã huỷ bởi người dùng.".into())); }

        let (status, data) = api.get("/quests/@me", cancel).await;
        if status == 401 { return Err((total_completed, total_failed, "Token hết hạn hoặc bị từ chối.".into())); }
        if status != 200 {
            worker_fails += 1;
            if worker_fails >= MAX_FAILS { return Err((total_completed, total_failed, format!("Lỗi lấy quest liên tục (HTTP {status})."))); }
            let _ = tx.send(ProgressEvent::Log(format!("⚠ Lấy quest lỗi HTTP {status}, thử lại sau 5s...")));
            tokio::select! { _ = cancel.cancelled() => return Err((total_completed, total_failed, "Đã huỷ.".into())), _ = sleep(Duration::from_secs(5)) => {} }
            continue;
        }

        let mut quests: Vec<Value> = normalize_quests(data.unwrap_or(Value::Null));
        if let Some(sel) = filter {
            quests.retain(|q| q.get("id").and_then(|v| v.as_str()).map(|id| sel.iter().any(|s| s == id)).unwrap_or(false));
            // Keep the order chosen in the queue (drag & drop in the UI).
            quests.sort_by_key(|q| {
                let id = q.get("id").and_then(|v| v.as_str()).unwrap_or("");
                sel.iter().position(|s| s == id).unwrap_or(usize::MAX)
            });
        }

        let pending: Vec<&Value> = quests.iter().filter(|q| {
            !is_enrolled(q) && !is_completed(q) && is_completable(q) &&
            *enroll_fails.get(q.get("id").and_then(|v| v.as_str()).unwrap_or("")).unwrap_or(&0) < MAX_ATTEMPTS
        }).collect();

        if !pending.is_empty() {
            let mut enrolled_any = false;
            for q in &pending {
                if cancel.is_cancelled() { return Err((total_completed, total_failed, "Đã huỷ.".into())); }
                let qid = q.get("id").and_then(|v| v.as_str()).unwrap_or("");
                
                let _ = tx.send(ProgressEvent::Log(format!("→ Đang nhận quest: {}", quest_name(q))));
                if enroll_quest(api, q, cancel).await {
                    enrolled_any = true;
                } else {
                    *enroll_fails.entry(qid.to_string()).or_insert(0) += 1;
                }
                tokio::select! { _ = cancel.cancelled() => return Err((total_completed, total_failed, "Đã huỷ.".into())), _ = sleep(Duration::from_secs(3)) => {} }
            }
            if enrolled_any { tokio::select! { _ = cancel.cancelled() => return Err((0,0,"".into())), _ = sleep(Duration::from_secs(2)) => {} }; }
            continue;
        }

        let actionable: Vec<Value> = quests.iter().filter(|q| {
            is_enrolled(q) && !is_completed(q) && is_completable(q)
        }).filter(|q| {
            let qid = q.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
            attempts.get(&qid).copied().unwrap_or(0) < MAX_ATTEMPTS
        }).cloned().collect();

        if actionable.is_empty() {
            let reason = if total_completed > 0 { format!("Đã cày xong {} quest!", total_completed) } else { "Không tìm thấy quest nào cần cày.".into() };
            let _ = tx.send(ProgressEvent::QuestAllDone { completed: total_completed, failed: total_failed, reason });
            return Ok(());
        }

        for q in &actionable {
            if cancel.is_cancelled() { return Err((total_completed, total_failed, "Đã huỷ.".into())); }
            let qid = q.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let name = quest_name(q);
            *attempts.entry(qid).or_insert(0) += 1;

            match process_quest(api, q, tx, cancel).await {
                Ok(()) => {
                    total_completed += 1;
                    let _ = tx.send(ProgressEvent::QuestCompleted { name, success: true, reason: None });
                }
                Err(QuestError::Abort(e)) => {
                    let _ = tx.send(ProgressEvent::QuestCompleted { name, success: false, reason: Some(e.clone()) });
                    return Err((total_completed, total_failed, format!("Dừng vì lỗi: {e}")));
                }
                Err(QuestError::Fail(e)) => {
                    total_failed += 1;
                    let _ = tx.send(ProgressEvent::QuestCompleted { name, success: false, reason: Some(e) });
                }
            }
        }

        tokio::select! { _ = cancel.cancelled() => return Err((total_completed, total_failed, "Đã huỷ.".into())), _ = sleep(Duration::from_secs(3)) => {} }
        worker_fails = 0;
    }
}

#[derive(Debug)]
enum QuestError { Abort(String), Fail(String) }

/// How many progress checks in a row may pass without Discord moving the counter forward.
const STALL_LIMIT: u32 = 10;

/// Detects a quest that stopped advancing: progress has to grow at least once every `STALL_LIMIT` checks.
struct StallGuard { last: f64, stalled: u32 }

impl StallGuard {
    fn new(start: f64) -> Self { Self { last: start, stalled: 0 } }

    fn check(&mut self, sec_done: f64) -> Result<(), QuestError> {
        if sec_done > self.last {
            self.last = sec_done;
            self.stalled = 0;
            return Ok(());
        }
        self.stalled += 1;
        if self.stalled >= STALL_LIMIT { Err(QuestError::Fail("Discord không cập nhật tiến độ (kẹt).".into())) } else { Ok(()) }
    }
}

/// Counts a failed request and gives up after `MAX_FAILS` in a row.
fn count_failure(fails: &mut u32, status: u16) -> Result<(), QuestError> {
    *fails += 1;
    if *fails >= MAX_FAILS { Err(QuestError::Fail(format!("Lỗi liên tục (HTTP {}).", status))) } else { Ok(()) }
}

/// True when a progress response reports the quest as completed.
fn body_completed(body: &Option<Value>) -> bool {
    body.as_ref().and_then(|b| b.get("completed_at")).map(|v| !v.is_null()).unwrap_or(false)
}

/// Waits `secs` seconds, returning early with `Abort` when the task is cancelled.
async fn sleep_or_abort(cancel: &CancellationToken, secs: u64) -> Result<(), QuestError> {
    tokio::select! {
        _ = cancel.cancelled() => Err(QuestError::Abort("Đã huỷ.".into())),
        _ = sleep(Duration::from_secs(secs)) => Ok(()),
    }
}

/// Final step of both runners: accept an explicit completion, otherwise wait briefly and ask Discord.
async fn confirm_completion(api: &DiscordApi, qid: &str, status: u16, body: &Option<Value>, cancel: &CancellationToken, not_done: &str) -> Result<(), QuestError> {
    if status == 200 && body_completed(body) { return Ok(()); }
    sleep_or_abort(cancel, 2).await?;
    if verify_completed(api, qid, cancel).await { return Ok(()); }
    Err(QuestError::Fail(not_done.into()))
}

async fn enroll_quest(api: &DiscordApi, quest: &Value, cancel: &CancellationToken) -> bool {
    let qid = match quest.get("id").and_then(|v| v.as_str()) { Some(s) => s, None => return false };
    let payload = json!({ "location": 11, "is_targeted": false, "metadata_raw": null, "metadata_sealed": null });
    let (status, _) = api.post(&format!("/quests/{}/enroll", qid), Some(payload), cancel).await;
    matches!(status, 200 | 201 | 204)
}

async fn process_quest(api: &DiscordApi, quest: &Value, tx: &UnboundedSender<ProgressEvent>, cancel: &CancellationToken) -> Result<(), QuestError> {
    let task_type = match get_task_type(quest) { Some(t) => t, None => return Err(QuestError::Fail("Không xác định được task.".into())) };
    let name = quest_name(quest);
    let needed = get_seconds_needed(quest) as f64;
    let done = get_seconds_done(quest, needed as i64);

    let _ = tx.send(ProgressEvent::Log(format!("→ Cày quest: {} ({} · {:.0}/{:.0}s)", name, task_type, done, needed)));

    if task_type == "WATCH_VIDEO" || task_type == "WATCH_VIDEO_ON_MOBILE" {
        complete_video(api, quest, &name, &task_type, tx, cancel).await
    } else {
        complete_heartbeat(api, quest, &name, &task_type, tx, cancel).await
    }
}

async fn complete_video(api: &DiscordApi, quest: &Value, name: &str, task_type: &str, tx: &UnboundedSender<ProgressEvent>, cancel: &CancellationToken) -> Result<(), QuestError> {
    let qid = quest.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let sec_needed = get_seconds_needed(quest) as f64;
    let mut sec_done = get_seconds_done(quest, sec_needed as i64);
    let enrolled_ts = unix_f64();
    let speed = 7.0;
    let max_future = 10.0;
    let mut fails = 0u32;
    let mut stall = StallGuard::new(sec_done);
    let mut last_emit = Instant::now() - Duration::from_secs(10);

    while sec_done < sec_needed {
        if cancel.is_cancelled() { return Err(QuestError::Abort("Đã huỷ.".into())); }
        let max_allowed = (unix_f64() - enrolled_ts) + max_future;
        let diff = max_allowed - sec_done;
        let timestamp = sec_done + speed;

        if diff >= speed {
            let payload = json!({ "timestamp": (timestamp + rand::random::<f64>()).min(sec_needed) });
            let (status, body) = api.post(&format!("/quests/{}/video-progress", qid), Some(payload), cancel).await;

            if status == 200 {
                fails = 0;
                if body_completed(&body) { return Ok(()); }
                sec_done = timestamp.min(sec_needed);
                stall.check(sec_done)?;

                if last_emit.elapsed().as_millis() > 500 {
                    let _ = tx.send(ProgressEvent::QuestUpdate { name: name.to_string(), task_type: task_type.to_string(), sec_done, sec_needed });
                    last_emit = Instant::now();
                }
            } else {
                count_failure(&mut fails, status)?;
                sleep_or_abort(cancel, 2).await?;
            }
        }
        if timestamp >= sec_needed { break; }
        sleep_or_abort(cancel, 1).await?;
    }

    let (status, body) = api.post(&format!("/quests/{}/video-progress", qid), Some(json!({"timestamp": sec_needed})), cancel).await;
    confirm_completion(api, &qid, status, &body, cancel, "Gửi xong nhưng Discord chưa báo hoàn thành.").await
}

async fn complete_heartbeat(api: &DiscordApi, quest: &Value, name: &str, task_type: &str, tx: &UnboundedSender<ProgressEvent>, cancel: &CancellationToken) -> Result<(), QuestError> {
    let qid = quest.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let sec_needed = get_seconds_needed(quest) as f64;
    let mut sec_done = get_seconds_done(quest, sec_needed as i64);
    let stream_key = if task_type == "PLAY_ACTIVITY" { "call:0:1".to_string() } else { format!("call:0:{}", rand::random::<u32>() % 29000 + 1000) };
    let mut fails = 0u32;
    let mut stall = StallGuard::new(sec_done);

    while sec_done < sec_needed {
        if cancel.is_cancelled() { return Err(QuestError::Abort("Đã huỷ.".into())); }
        let payload = json!({"stream_key": stream_key, "terminal": false});
        let (status, body) = api.post(&format!("/quests/{}/heartbeat", qid), Some(payload), cancel).await;

        if status == 200 {
            fails = 0;
            if let Some(progress) = body.as_ref().and_then(|b| b.get("progress")) {
                if let Some(v) = progress.get(task_type).and_then(|e| e.get("value")).and_then(|v| v.as_f64()) {
                    if v.is_finite() && v >= 0.0 {
                        sec_done = v.min(sec_needed);
                        let _ = tx.send(ProgressEvent::QuestUpdate { name: name.to_string(), task_type: task_type.to_string(), sec_done, sec_needed });
                    }
                }
            }
            if body_completed(&body) || sec_done >= sec_needed { break; }
            stall.check(sec_done)?;
        } else {
            count_failure(&mut fails, status)?;
        }

        sleep_or_abort(cancel, HEARTBEAT_INTERVAL).await?;
    }

    let (status, body) = api.post(&format!("/quests/{}/heartbeat", qid), Some(json!({"stream_key": stream_key, "terminal": true})), cancel).await;
    confirm_completion(api, &qid, status, &body, cancel, "Heartbeat xong nhưng Discord chưa báo hoàn thành.").await
}

async fn verify_completed(api: &DiscordApi, qid: &str, cancel: &CancellationToken) -> bool {
    let (status, data) = api.get("/quests/@me", cancel).await;
    if status == 200 {
        if let Some(arr) = data.and_then(|d| d.get("quests").cloned()).and_then(|v| v.as_array().cloned()) {
            if let Some(q) = arr.iter().find(|q| q.get("id").and_then(|v| v.as_str()) == Some(qid)) {
                return is_completed(q);
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offline_api() -> DiscordApi {
        DiscordApi { http: reqwest::Client::new(), notify: None }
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
        assert!(matches!(guard.check(101.0), Err(QuestError::Fail(_))), "the limit-th stalled check fails");
        assert!(matches!(guard.check(50.0), Err(QuestError::Fail(_))), "going backwards is not progress");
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
        assert!(matches!(count_failure(&mut fails, 500), Err(QuestError::Fail(m)) if m.contains("500")));
    }

    #[test]
    fn body_completed_needs_a_non_null_completed_at() {
        assert!(body_completed(&Some(json!({ "completed_at": "2026-01-01T00:00:00Z" }))));
        assert!(!body_completed(&Some(json!({ "completed_at": null }))));
        assert!(!body_completed(&Some(json!({ "progress": {} }))));
        assert!(!body_completed(&None));
    }

    #[tokio::test]
    async fn sleep_or_abort_stops_when_cancelled_and_waits_otherwise() {
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert!(matches!(sleep_or_abort(&cancelled, 30).await, Err(QuestError::Abort(_))));
        assert!(sleep_or_abort(&CancellationToken::new(), 0).await.is_ok());
    }

    #[tokio::test]
    async fn confirm_completion_accepts_an_explicit_completion_without_waiting_or_asking() {
        let body = Some(json!({ "completed_at": "2026-01-01T00:00:00Z" }));
        let res = tokio::time::timeout(Duration::from_millis(500), confirm_completion(&offline_api(), "1", 200, &body, &CancellationToken::new(), "x")).await;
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
