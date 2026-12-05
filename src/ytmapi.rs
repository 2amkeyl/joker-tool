use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

use serde_json::{Value, json};

use crate::locale::Locale;

const ORIGIN: &str = "https://music.youtube.com";
const WEB_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

const FALLBACK_VERSION: &str = "1.20261006.10.00";

const REFRESH: Duration = Duration::from_secs(24 * 3600);

fn purge_legacy_credentials(data_dir: &Path) {
    crate::vault::delete("google session", data_dir);

    let _ = std::fs::remove_file(data_dir.join("account.json"));
    let _ = std::fs::remove_file(data_dir.join("lyrics_jwt"));
    let _ = std::fs::remove_dir_all(data_dir.join("webview-lyrics"));
    let _ = std::fs::remove_dir_all(data_dir.join("rustypipe_reports"));
    let legacy = data_dir.join("rustypipe_cache.json");
    if let Some(mut cache) = std::fs::read(&legacy)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        && let Some(object) = cache.as_object_mut()
        && object.remove("auth_cookie").is_some()
    {
        let _ = std::fs::write(legacy, serde_json::to_vec(&cache).unwrap_or_default());
    }
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct Web {
    version: String,
    visitor_data: String,

    at: u64,
}

pub struct Api {
    file: PathBuf,
    web: tokio::sync::Mutex<Option<Web>>,

    epoch: std::sync::atomic::AtomicU64,

    tz: (String, i32),

    checked: std::sync::atomic::AtomicBool,
    unavailable: std::sync::atomic::AtomicBool,

    failed_at: std::sync::atomic::AtomicU64,

    paused_until: std::sync::atomic::AtomicU64,

    refusals: std::sync::atomic::AtomicU64,

    restricted: std::sync::atomic::AtomicBool,

    locale: RwLock<Locale>,
}

#[derive(Debug)]
struct Unavailable;

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(crate::tr!("backend-proxy-region"))
    }
}

impl std::error::Error for Unavailable {}

impl Api {
    pub fn new(data_dir: &Path) -> Self {
        purge_legacy_credentials(data_dir);
        let file = data_dir.join("ytmapi.json");
        let web = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice::<Web>(&b).ok());
        Self {
            file,
            web: tokio::sync::Mutex::new(web),
            epoch: Default::default(),
            tz: local_tz(),
            checked: Default::default(),
            unavailable: Default::default(),
            failed_at: Default::default(),
            paused_until: Default::default(),
            refusals: Default::default(),
            restricted: Default::default(),
            locale: Default::default(),
        }
    }

    pub fn set_restricted(&self, on: bool) {
        self.restricted.store(on, Relaxed);
    }

    pub fn set_locale(&self, locale: Locale) {
        *self.locale.write().unwrap() = locale;
    }

    pub fn locale(&self) -> Locale {
        *self.locale.read().unwrap()
    }

    pub fn epoch(&self) -> u64 {
        self.epoch.load(Relaxed)
    }

    async fn web(&self, fresh: bool) -> Web {
        let mut slot = self.web.lock().await;
        let now = crate::unix_secs();

        let refresh = if crate::proxy::can_switch_exit() {
            9 * 60
        } else {
            REFRESH.as_secs()
        };
        let unchecked = crate::proxy::active().resolve().is_some() && !self.checked.load(Relaxed);
        let stale = unchecked
            || slot.as_ref().is_none_or(|w| {
                fresh || now.saturating_sub(w.at) > refresh || w.visitor_data.is_empty()
            });
        let backing_off = now.saturating_sub(self.failed_at.load(Relaxed)) < 30;
        if stale && !(backing_off && !unchecked) {
            let mut switched = false;
            loop {
                match self.read_web().await {
                    Ok(w) => {
                        let _ =
                            std::fs::write(&self.file, serde_json::to_vec(&w).unwrap_or_default());
                        *slot = Some(w);
                        self.unavailable.store(false, Relaxed);
                    }
                    Err(e) if e.is::<Unavailable>() => {
                        if !std::mem::replace(&mut switched, true)
                            && crate::proxy::new_circuit(offered_through).await
                        {
                            continue;
                        }
                        log::warn!("{e}");
                        self.unavailable.store(true, Relaxed);
                    }
                    Err(e) => {
                        log::warn!("couldn't read music.youtube.com: {e:#}");
                        self.failed_at.store(now, Relaxed);
                    }
                }
                break;
            }
            self.checked.store(true, Relaxed);
        }
        slot.clone().unwrap_or_else(|| Web {
            version: FALLBACK_VERSION.into(),
            ..Default::default()
        })
    }

    async fn read_web(&self) -> anyhow::Result<Web> {
        let resp = crate::proxy::http()
            .get(ORIGIN)
            .header("User-Agent", WEB_UA)
            .timeout(Duration::from_secs(20))
            .send()
            .await?
            .error_for_status()?;

        let html = resp.text().await?;

        if !html.contains("\"INNERTUBE_CONTEXT_GL\"") && html.len() < 100_000 {
            anyhow::bail!(Unavailable);
        }
        let visitor_data = between(&html, "\"VISITOR_DATA\":\"", "\"")
            .filter(|value| !value.is_empty())
            .ok_or_else(|| anyhow::anyhow!("no visitor data on the page"))?
            .to_owned();
        let version = between(&html, "\"INNERTUBE_CLIENT_VERSION\":\"", "\"")
            .or_else(|| between(&html, "\"INNERTUBE_CONTEXT_CLIENT_VERSION\":\"", "\""))
            .unwrap_or(FALLBACK_VERSION)
            .to_owned();
        log::info!("music.youtube.com client {version}");
        Ok(Web {
            version,
            visitor_data,
            at: crate::unix_secs(),
        })
    }

    pub async fn visitor_data(&self, fresh: bool) -> anyhow::Result<String> {
        let w = self.web(fresh).await;
        anyhow::ensure!(
            !w.visitor_data.is_empty(),
            "couldn't get a YouTube visitor ID"
        );
        Ok(w.visitor_data)
    }

    pub async fn call(&self, endpoint: &str, body: Value, _auth: bool) -> anyhow::Result<Value> {
        match self.call_once(endpoint, &body, false).await {
            Err(e) if is_retryable(&e) => self.retry_anonymous(endpoint, &body, e).await,
            result => result,
        }
    }

    pub async fn call_in_english(
        &self,
        endpoint: &str,
        mut body: Value,
        auth: bool,
    ) -> anyhow::Result<Value> {
        body["context"] = json!({ "client": { "hl": crate::locale::ENGLISH.hl } });
        self.call(endpoint, body, auth).await
    }

    async fn retry_anonymous(
        &self,
        endpoint: &str,
        body: &Value,
        e: anyhow::Error,
    ) -> anyhow::Result<Value> {
        let mut last = e;
        for (i, wait) in [500, 1_500, 3_000].into_iter().enumerate() {
            let stale = last
                .downcast_ref::<ApiError>()
                .is_some_and(|a| a.status == 400);
            let fresh = stale || i == 2;
            log::debug!(
                "{endpoint}: {last:#}; trying again{}",
                if fresh {
                    " with a fresh visitor ID"
                } else {
                    ""
                }
            );
            tokio::time::sleep(Duration::from_millis(wait + crate::unix_ms() % 300)).await;
            match self.call_once(endpoint, body, fresh).await {
                Err(e) if is_retryable(&e) => last = e,
                r => return r,
            }
        }
        Err(last)
    }

    async fn call_once(&self, endpoint: &str, body: &Value, fresh: bool) -> anyhow::Result<Value> {
        let web = self.web(fresh).await;
        anyhow::ensure!(!self.unavailable.load(Relaxed), Unavailable);
        let mut payload = body.clone();

        let shared = self.locale();
        let named = |key: &str| body["context"]["client"][key].as_str().map(str::to_owned);
        let (hl, gl) = (
            named("hl").unwrap_or_else(|| shared.hl.to_owned()),
            named("gl").unwrap_or_else(|| shared.gl.to_owned()),
        );
        payload["context"] = json!({
            "client": {
                "clientName": "WEB_REMIX",
                "clientVersion": web.version,
                "platform": "DESKTOP",
                "originalUrl": ORIGIN,
                "visitorData": web.visitor_data,
                "hl": hl,
                "gl": gl,
                "timeZone": self.tz.0,
                "utcOffsetMinutes": self.tz.1,
            },
            "request": {"useSsl": true},
            "user": {"lockedSafetyMode": false},
        });
        if self.restricted.load(Relaxed) {
            payload["context"]["user"]["enableSafetyMode"] = true.into();
        }
        let mut req = crate::proxy::http()
            .post(format!("{ORIGIN}/youtubei/v1/{endpoint}?prettyPrint=false"))
            .header("User-Agent", WEB_UA)
            .header("Origin", ORIGIN)
            .header("X-Origin", ORIGIN)
            .header("Referer", ORIGIN)
            .header("X-YouTube-Client-Name", "67")
            .header("X-YouTube-Client-Version", &web.version)
            .timeout(Duration::from_secs(15));
        if !web.visitor_data.is_empty() {
            req = req.header("X-Goog-Visitor-Id", &web.visitor_data);
        }
        let resp = req.json(&payload).send().await?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            let msg = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| v["error"]["message"].as_str().map(str::to_owned));
            anyhow::bail!(ApiError {
                status: status.as_u16(),
                msg: msg.unwrap_or_default()
            });
        }
        Ok(serde_json::from_str(&text)?)
    }
}

#[derive(Debug)]
pub struct ApiError {
    pub status: u16,
    pub msg: String,
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (self.status, self.msg.is_empty()) {
            (401, _) => f.write_str(&crate::tr!(
                "backend-http-status",
                status = self.status.to_string()
            )),

            (_, true) => f.write_str(&crate::tr!(
                "backend-http-status",
                status = self.status.to_string()
            )),
            (_, false) => f.write_str(&crate::tr!(
                "backend-http-status-message",
                status = self.status.to_string(),
                message = self.msg.as_str()
            )),
        }
    }
}

impl std::error::Error for ApiError {}

fn is_retryable(e: &anyhow::Error) -> bool {
    match e.downcast_ref::<ApiError>() {
        Some(a) => a.status == 400 || a.status == 403 || a.status == 429 || a.status >= 500,
        None => e
            .downcast_ref::<reqwest::Error>()
            .is_some_and(|r| r.is_timeout() || r.is_connect()),
    }
}

pub async fn reachable(http: &reqwest::Client) -> bool {
    http.head(ORIGIN)
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .is_ok()
}

pub async fn offered_through(http: &reqwest::Client) -> bool {
    let Ok(mut resp) = http
        .get(ORIGIN)
        .header("User-Agent", WEB_UA)
        .timeout(Duration::from_secs(15))
        .send()
        .await
    else {
        return false;
    };
    let mut head = Vec::new();
    while head.len() < 16 * 1024 {
        match resp.chunk().await {
            Ok(Some(b)) => head.extend_from_slice(&b),
            Ok(None) => return false,
            Err(_) => return false,
        }
    }
    resp.status().is_success()
}

pub fn between<'a>(s: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let i = s.find(start)? + start.len();
    let j = s[i..].find(end)?;
    Some(&s[i..i + j])
}

fn local_tz() -> (String, i32) {
    let name = localzone::get_local_zone().unwrap_or_else(|| "UTC".into());
    (name, utc_offset_minutes())
}

fn utc_offset_minutes() -> i32 {
    #[repr(C)]
    struct SystemTime([u16; 8]);
    #[repr(C)]
    struct TimeZoneInformation {
        bias: i32,
        standard_name: [u16; 32],
        standard_date: SystemTime,
        standard_bias: i32,
        daylight_name: [u16; 32],
        daylight_date: SystemTime,
        daylight_bias: i32,
    }
    unsafe extern "system" {
        fn GetTimeZoneInformation(info: *mut TimeZoneInformation) -> u32;
    }

    unsafe {
        let mut info: TimeZoneInformation = std::mem::zeroed();
        match GetTimeZoneInformation(&mut info) {
            1 => -(info.bias + info.standard_bias),
            2 => -(info.bias + info.daylight_bias),
            0 => -info.bias,
            _ => 0,
        }
    }
}

#[cfg(test)]
impl Api {
    fn refused(&self, endpoint: &str) {
        const RUN: u64 = 6;
        let n = self.refusals.fetch_add(1, Relaxed) + 1;
        if n < RUN {
            return;
        }
        let ms = 5_000 << (n - RUN).min(3);
        let until = crate::unix_ms() + ms;
        if self.paused_until.fetch_max(until, Relaxed) < until {
            log::info!(
                "{endpoint}: YouTube Music is limiting requests; pausing for {} s",
                ms / 1000
            );
        }
    }
    pub fn limited(&self) -> bool {
        self.paused_until.load(Relaxed) > crate::unix_ms()
    }
}

#[cfg(test)]
fn is_throttled(e: &ApiError) -> bool {
    e.status == 403 && !e.msg.to_ascii_lowercase().contains("permission")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stray_refusals_dont_pause_everything() {
        let api = Api::new(&std::env::temp_dir().join("Joker Tool-pause-test"));
        for _ in 0..5 {
            api.refused("search");
        }
        assert!(
            !api.limited(),
            "a few refusals only retry the requests refused"
        );
        api.refused("search");
        assert!(api.limited(), "a long run pauses them all");
        let wait = api.paused_until.load(Relaxed) - crate::unix_ms();
        assert!((4_000..=5_000).contains(&wait), "{wait}");

        for _ in 0..10 {
            api.refused("search");
        }
        assert!(api.paused_until.load(Relaxed) - crate::unix_ms() <= 40_000);

        assert!(!is_throttled(&ApiError {
            status: 403,
            msg: "The caller does not have permission".into()
        }));
        assert!(is_throttled(&ApiError {
            status: 403,
            msg: String::new()
        }));
    }

    #[test]
    fn legacy_google_credentials_are_purged_without_erasing_public_cache_data() {
        let dir =
            std::env::temp_dir().join(format!("Joker Tool-legacy-auth-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("account.json"), b"legacy account").unwrap();
        std::fs::write(dir.join("lyrics_jwt"), b"legacy token").unwrap();
        std::fs::write(
            dir.join("rustypipe_cache.json"),
            br#"{"auth_cookie":{"cookie":"secret"},"visitor_data":"keep"}"#,
        )
        .unwrap();

        purge_legacy_credentials(&dir);

        assert!(!dir.join("account.json").exists());
        assert!(!dir.join("lyrics_jwt").exists());
        let cache: Value =
            serde_json::from_slice(&std::fs::read(dir.join("rustypipe_cache.json")).unwrap())
                .unwrap();
        assert!(cache.get("auth_cookie").is_none());
        assert_eq!(cache["visitor_data"], "keep");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn between_finds_ytcfg_values() {
        let html = r#"ytcfg.set({"INNERTUBE_CLIENT_VERSION":"1.20261006.10.00","VISITOR_DATA":"Cgt4eXo%3D"});"#;
        assert_eq!(
            between(html, "\"INNERTUBE_CLIENT_VERSION\":\"", "\""),
            Some("1.20261006.10.00")
        );
        assert_eq!(
            between(html, "\"VISITOR_DATA\":\"", "\""),
            Some("Cgt4eXo%3D")
        );
        assert_eq!(between(html, "\"MISSING\":\"", "\""), None);
    }
}
