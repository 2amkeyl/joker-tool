use super::CancellationToken;
use base64::Engine;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;
use tokio::time::sleep;

use super::ProgressEvent;
use super::quest::{get_build_number, unix_f64, validate_token};

const SCIENCE_URL: &str = "https://discord.com/api/v9/science";
const ME_URL: &str = "https://discord.com/api/v9/users/@me?with_analytics_token=true";
const GAMES_CDN_URL: &str = "https://cdn.discordapp.com/detectables/games.json";
const PROPERTIES_URL: &str = "https://cordapi.dolfi.es/api/v2/properties/windows";

const BATCH_SIZE: usize = 50;
const BATCH_DELAY_MS: u64 = 300;
const GAMES_TTL_SECS: u64 = 24 * 3600;
const MAX_GAMES: usize = 200;

const USER_AGENT_BADGE: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
    (KHTML, like Gecko) discord/1.0.9253 Chrome/148.0.7778.280 Electron/42.7.1 Safari/537.36";

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub struct TimeMilestone {
    pub key: &'static str,
    pub hours: u32,
}
pub struct GameMilestone {
    pub key: &'static str,
    pub games: u32,
}

pub const TIME_MILESTONES: &[TimeMilestone] = &[
    TimeMilestone { key: "1", hours: 1 },
    TimeMilestone { key: "2", hours: 5 },
    TimeMilestone {
        key: "3",
        hours: 20,
    },
    TimeMilestone {
        key: "4",
        hours: 75,
    },
    TimeMilestone {
        key: "5",
        hours: 150,
    },
    TimeMilestone {
        key: "6",
        hours: 300,
    },
    TimeMilestone {
        key: "7",
        hours: 500,
    },
    TimeMilestone {
        key: "8",
        hours: 1000,
    },
    TimeMilestone {
        key: "9",
        hours: 2000,
    },
    TimeMilestone {
        key: "10",
        hours: 5000,
    },
];

pub const GAME_MILESTONES: &[GameMilestone] = &[
    GameMilestone { key: "1", games: 2 },
    GameMilestone { key: "2", games: 5 },
    GameMilestone {
        key: "3",
        games: 10,
    },
    GameMilestone {
        key: "4",
        games: 15,
    },
    GameMilestone {
        key: "5",
        games: 20,
    },
    GameMilestone {
        key: "6",
        games: 30,
    },
    GameMilestone {
        key: "7",
        games: 40,
    },
    GameMilestone {
        key: "8",
        games: 60,
    },
    GameMilestone {
        key: "9",
        games: 80,
    },
    GameMilestone {
        key: "10",
        games: 100,
    },
];

pub fn find_time(key: &str) -> Option<&'static TimeMilestone> {
    TIME_MILESTONES.iter().find(|m| m.key == key)
}
pub fn find_games(key: &str) -> Option<&'static GameMilestone> {
    GAME_MILESTONES.iter().find(|m| m.key == key)
}

#[derive(Clone, Debug)]
pub struct SpooferGame {
    pub id: String,
    pub name: String,
    pub exe: String,
}

struct GamesCache {
    games: Vec<SpooferGame>,
    at: f64,
}

static CACHE: LazyLock<Arc<Mutex<Option<GamesCache>>>> =
    LazyLock::new(|| Arc::new(Mutex::new(None)));

fn games_cache_path() -> PathBuf {
    std::env::temp_dir().join("joker-tool-joker-games.json")
}

fn parse_games(raw: &str) -> Vec<SpooferGame> {
    let data: Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let arr = match data.as_array() {
        Some(a) => a,
        None => return Vec::new(),
    };
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for entry in arr {
        let obj = match entry.as_object() {
            Some(o) => o,
            None => continue,
        };
        let name = obj
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown")
            .trim()
            .to_string();
        let name = if name.is_empty() {
            "Unknown".to_string()
        } else {
            name
        };
        let gid = obj
            .get("id")
            .and_then(|v| {
                v.as_str()
                    .map(|s| s.to_string())
                    .or_else(|| v.as_u64().map(|n| n.to_string()))
            })
            .unwrap_or_default();
        if gid.is_empty() || !gid.chars().all(|c| c.is_ascii_digit()) || seen.contains(&gid) {
            continue;
        }
        let exes = match obj.get("executables").and_then(|v| v.as_array()) {
            Some(e) => e,
            None => continue,
        };
        let mut exe: Option<String> = None;
        let mut has_win = false;
        for e in exes {
            if let Some(eo) = e.as_object()
                && eo.get("os").and_then(|v| v.as_str()) == Some("win32")
            {
                has_win = true;
                if let Some(n) = eo.get("name").and_then(|v| v.as_str()) {
                    exe = Some(n.to_string());
                    break;
                }
            }
        }
        if !has_win {
            continue;
        }
        seen.insert(gid.clone());
        out.push(SpooferGame {
            id: gid,
            name,
            exe: exe.unwrap_or_else(|| "game.exe".into()),
        });
    }
    out
}

pub async fn load_games(
    tx: &tokio::sync::mpsc::UnboundedSender<ProgressEvent>,
) -> Vec<SpooferGame> {
    let now = unix_f64();
    {
        let cache = CACHE.lock().await;
        if let Some(c) = cache.as_ref()
            && now - c.at < GAMES_TTL_SECS as f64
        {
            return c.games.clone();
        }
    }

    let cp = games_cache_path();
    let mut old_games = Vec::new();

    if cp.exists() {
        let is_fresh = tokio::fs::metadata(&cp)
            .await
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|mtime| SystemTime::now().duration_since(mtime).ok())
            .map(|age| age.as_secs() < GAMES_TTL_SECS)
            .unwrap_or(false);

        if is_fresh && let Ok(raw) = tokio::fs::read_to_string(&cp).await {
            let games = parse_games(&raw);
            if !games.is_empty() {
                *CACHE.lock().await = Some(GamesCache {
                    games: games.clone(),
                    at: now,
                });
                return games;
            }
        }
        if let Ok(raw) = tokio::fs::read_to_string(&cp).await {
            old_games = parse_games(&raw);
        }
    }

    let _ = tx.send(ProgressEvent::Log(
        crate::tr!("joker-badge-loading-games").to_owned(),
    ));
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
    {
        Ok(c) => c,
        Err(_) => return old_games,
    };

    if let Ok(resp) = client.get(GAMES_CDN_URL).send().await
        && resp.status().is_success()
        && let Ok(raw) = resp.text().await
    {
        let games = parse_games(&raw);
        if !games.is_empty() {
            if let Some(parent) = cp.parent() {
                let _ = tokio::fs::create_dir_all(parent).await;
            }
            let _ = tokio::fs::write(&cp, &raw).await;
            *CACHE.lock().await = Some(GamesCache {
                games: games.clone(),
                at: now,
            });
            return games;
        }
    }
    old_games
}

async fn build_super_props(
    build_number: u64,
    launch_signature: &str,
    heartbeat_session: &str,
) -> String {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap_or_default();
    let mut props = match client
        .post(PROPERTIES_URL)
        .header("content-type", "application/json")
        .header("user-agent", USER_AGENT_BADGE)
        .body("{}")
        .send()
        .await
    {
        Ok(res) => res.json::<Value>().await.unwrap_or_else(|_| json!({}))["properties"].clone(),
        Err(_) => json!({}),
    };

    if props.is_null() || !props.is_object() {
        props = json!({
            "os": "Windows", "browser": "Discord Client", "release_channel": "stable",
            "client_version": "1.0.9253", "os_version": "10.0.26200", "os_arch": "x64", "app_arch": "x64",
            "system_locale": "en-GB", "browser_user_agent": USER_AGENT_BADGE, "browser_version": "42.7.1",
            "client_build_number": build_number, "native_build_number": 88414, "client_event_source": null,
        });
    }
    props["client_launch_id"] = json!(uuid::Uuid::new_v4().to_string());
    props["launch_signature"] = json!(launch_signature);
    props["client_heartbeat_session_id"] = json!(heartbeat_session);
    base64::engine::general_purpose::STANDARD.encode(serde_json::to_vec(&props).unwrap())
}

async fn fetch_analytics_token(token: &str, super_props: &str) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| crate::tr!("joker-http-client-error", error = e.to_string()))?;
    let res = client
        .get(ME_URL)
        .header("authorization", token)
        .header("user-agent", USER_AGENT_BADGE)
        .header("x-super-properties", super_props)
        .send()
        .await
        .map_err(|e| crate::tr!("joker-discord-connect-error", error = e.to_string()))?;
    if !res.status().is_success() {
        return Err(crate::tr!(
            "joker-badge-auth-error",
            status = res.status().as_u16()
        ));
    }
    let data: Value = res
        .json()
        .await
        .map_err(|e| crate::tr!("joker-response-read-error", error = e.to_string()))?;
    data.get("analytics_token")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| crate::tr!("joker-badge-analytics-missing").to_owned())
}

struct ScienceSpoofer {
    analytics_token: String,
    heartbeat_session: String,
    launch_signature: String,
    seq: std::sync::atomic::AtomicU64,
    client: reqwest::Client,
    notify: Option<tokio::sync::mpsc::UnboundedSender<ProgressEvent>>,
}

impl ScienceSpoofer {
    fn new(
        token: &str,
        cookie: &str,
        analytics_token: String,
        super_props: String,
        heartbeat_session: String,
        launch_signature: String,
    ) -> Result<Self, String> {
        use reqwest::header::{HeaderMap, HeaderValue};
        let mut headers = HeaderMap::new();
        headers.insert("accept", HeaderValue::from_static("*/*"));
        headers.insert("accept-language", HeaderValue::from_static("en-GB"));
        headers.insert(
            "authorization",
            HeaderValue::from_str(token).map_err(|e| e.to_string())?,
        );
        headers.insert(
            "cookie",
            HeaderValue::from_str(cookie).map_err(|e| e.to_string())?,
        );
        headers.insert("content-type", HeaderValue::from_static("application/json"));
        headers.insert("origin", HeaderValue::from_static("https://discord.com"));
        headers.insert(
            "referer",
            HeaderValue::from_static("https://discord.com/channels/@me"),
        );
        headers.insert("user-agent", HeaderValue::from_static(USER_AGENT_BADGE));
        headers.insert(
            "x-debug-options",
            HeaderValue::from_static("bugReporterEnabled"),
        );
        headers.insert("x-discord-locale", HeaderValue::from_static("en-GB"));
        headers.insert(
            "x-discord-timezone",
            HeaderValue::from_static("Europe/Oslo"),
        );
        headers.insert(
            "x-super-properties",
            HeaderValue::from_str(&super_props).map_err(|e| e.to_string())?,
        );

        let client = reqwest::Client::builder()
            .default_headers(headers)
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| e.to_string())?;

        Ok(Self {
            analytics_token,
            heartbeat_session,
            launch_signature,
            seq: std::sync::atomic::AtomicU64::new(0),
            client,
            notify: None,
        })
    }

    fn next_seq(&self) -> u64 {
        self.seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
    }

    fn build_launch(&self, game: &SpooferGame) -> Value {
        let now = now_ms();
        let props = json!({
            "client_track_timestamp": now,
            "client_heartbeat_session_id": self.heartbeat_session,
            "event_sequence_number": self.next_seq(),
            "game": game.name, "game_id": game.id, "verified": true, "elevated": false,
            "is_launcher": false, "game_platform": "desktop", "detection_method": "verified_game",
            "is_overlay_enabled": false, "is_overlay_game_enabled": true,
            "is_overlay_game_source": "OOP_DEFAULT_DATABASE",
            "fullscreen_type": "UNKNOWN", "hardware_display_count": 1,
            "overlay_method": "Disabled", "activity_status_enabled": true,
            "activity_status_shared_guilds": [], "current_user_status": "online",
            "game_detection_enabled": true, "executable_path": game.exe,
            "voice_channel_id": null, "voice_channel_type": null, "voice_channel_bitrate": null,
            "voice_channel_guild_id": null, "hidden_by_distributor": false, "game_metadata": null,
            "client_performance_cpu": null, "client_performance_memory": null,
            "cpu_core_count": null, "accessibility_features": 0,
            "rendered_locale": "en-GB",
            "client_rtc_state": null, "client_app_state": "focused", "client_send_timestamp": now,
        });
        json!({"type": "launch_game", "properties": props})
    }

    fn build_heartbeat(
        &self,
        game: &SpooferGame,
        duration_ms: u64,
        session_id: &str,
        initial: bool,
        final_: bool,
        ts: u64,
    ) -> Value {
        json!({"type": "running_game_heartbeat", "properties": {
            "client_track_timestamp": ts,
            "client_heartbeat_session_id": self.heartbeat_session,
            "event_sequence_number": self.next_seq(),
            "game_id": game.id, "game_name": game.name, "game_metadata": null,
            "game_executable": game.exe, "game_detection_enabled": true,
            "initial_heartbeat": initial, "final_heartbeat": final_,
            "game_session_id": session_id, "duration_tracked_ms": duration_ms,
            "rtc_connection_id": null, "media_session_id": null,
            "launch_signature": self.launch_signature,
            "client_app_state": "focused", "client_send_timestamp": ts,
        }})
    }

    fn build_events(&self, game: &SpooferGame, duration_ms: u64) -> Vec<Value> {
        let sid = uuid::Uuid::new_v4().to_string();
        let now = now_ms();
        let start = if now > duration_ms {
            now - duration_ms
        } else {
            now
        };
        vec![
            self.build_heartbeat(game, 0, &sid, true, false, start),
            self.build_launch(game),
            self.build_heartbeat(game, duration_ms, &sid, false, true, now),
        ]
    }

    async fn post(&self, events: Vec<Value>) -> u16 {
        let payload = json!({"token": self.analytics_token, "events": events});
        match self.client.post(SCIENCE_URL).json(&payload).send().await {
            Ok(r) => {
                let status = r.status().as_u16();
                if status == 429 {
                    if let Some(tx) = &self.notify {
                        let _ = tx.send(ProgressEvent::RateLimit { secs: 6 });
                    }
                    sleep(Duration::from_secs(6)).await;
                }
                status
            }
            Err(_) => 0,
        }
    }
}

pub struct BadgeJob {
    pub token: String,
    pub cookie: String,
    pub hours_per_game: f64,
    pub games_count: usize,
    pub selected_games: Vec<String>,
}

pub async fn run_badge_session(
    job: BadgeJob,
    tx: tokio::sync::mpsc::UnboundedSender<ProgressEvent>,
    cancel: CancellationToken,
) {
    let emit = |e: ProgressEvent| {
        let _ = tx.send(e);
    };
    emit(ProgressEvent::Log(
        crate::tr!("joker-badge-checking-token").to_owned(),
    ));

    if let Err(e) = validate_token(&job.token).await {
        emit(ProgressEvent::BadgeDone {
            success: false,
            done: 0,
            failed: 0,
            total: job.games_count,
            reason: e,
        });
        return;
    }

    match execute(&job, &tx, &cancel).await {
        Ok((done, failed, total)) => emit(ProgressEvent::BadgeDone {
            success: true,
            done,
            failed,
            total,
            reason: crate::tr!("joker-done").to_owned(),
        }),
        Err((done, failed, total, reason)) => emit(ProgressEvent::BadgeDone {
            success: false,
            done,
            failed,
            total,
            reason,
        }),
    }
}

async fn execute(
    job: &BadgeJob,
    tx: &tokio::sync::mpsc::UnboundedSender<ProgressEvent>,
    cancel: &CancellationToken,
) -> Result<(usize, usize, usize), (usize, usize, usize, String)> {
    let emit = |e: ProgressEvent| {
        let _ = tx.send(e);
    };
    emit(ProgressEvent::Log(
        crate::tr!("joker-badge-fetching-build").to_owned(),
    ));

    let build = get_build_number().await;
    let hb = uuid::Uuid::new_v4().to_string();
    let sig = uuid::Uuid::new_v4().to_string();
    let super_props = build_super_props(build, &sig, &hb).await;

    emit(ProgressEvent::Log(
        crate::tr!("joker-badge-fetching-analytics").to_owned(),
    ));
    let analytics = match fetch_analytics_token(&job.token, &super_props).await {
        Ok(t) => t,
        Err(e) => return Err((0, 0, job.games_count, e)),
    };

    if cancel.is_cancelled() {
        return Err((
            0,
            0,
            job.games_count,
            crate::tr!("joker-cancelled").to_owned(),
        ));
    }

    let all = load_games(tx).await;
    if all.is_empty() {
        return Err((
            0,
            0,
            job.games_count,
            crate::tr!("joker-badge-games-unavailable").to_owned(),
        ));
    }

    let count = job.games_count.min(MAX_GAMES);
    let selected: Vec<_> = all
        .into_iter()
        .filter(|game| job.selected_games.iter().any(|id| id == &game.id))
        .take(count)
        .collect();
    if selected.len() != count || count == 0 {
        return Err((
            0,
            0,
            count,
            crate::tr!("joker-badge-select-games").to_owned(),
        ));
    }

    emit(ProgressEvent::Log(crate::tr!(
        "joker-badge-starting",
        count = count
    )));

    if cancel.is_cancelled() {
        return Err((0, 0, count, crate::tr!("joker-cancelled").to_owned()));
    }

    let mut spoofer =
        match ScienceSpoofer::new(&job.token, &job.cookie, analytics, super_props, hb, sig) {
            Ok(s) => s,
            Err(e) => return Err((0, 0, count, e)),
        };
    spoofer.notify = Some(tx.clone());
    let duration_ms = (job.hours_per_game * 3600.0 * 1000.0) as u64;

    let Some(test_game) = selected.first().cloned() else {
        return Err((0, 0, count, crate::tr!("joker-badge-no-games").to_owned()));
    };
    let test_status = spoofer
        .post(spoofer.build_events(&test_game, duration_ms))
        .await;

    let mut done = 1usize;
    let mut failed = 0usize;

    if test_status == 204 {
        let _ = tx.send(ProgressEvent::BadgeUpdate {
            done,
            failed,
            total: count,
            desc: crate::tr!("joker-badge-test-ok", game = test_game.name),
        });
    } else if matches!(test_status, 401 | 403) {
        return Err((
            0,
            0,
            count,
            crate::tr!("joker-badge-auth-rejected", status = test_status),
        ));
    } else {
        return Err((
            0,
            0,
            count,
            crate::tr!("joker-badge-test-failed", status = test_status),
        ));
    }

    for chunk in selected[1..].chunks(BATCH_SIZE) {
        if cancel.is_cancelled() {
            return Err((
                done,
                failed,
                count,
                crate::tr!("joker-cancelled").to_owned(),
            ));
        }

        let mut events = Vec::with_capacity(chunk.len() * 3);
        for g in chunk {
            events.extend(spoofer.build_events(g, duration_ms));
        }

        let mut success = false;
        for _ in 0..3 {
            let status = spoofer.post(events.clone()).await;
            if status == 204 {
                success = true;
                break;
            }
            if matches!(status, 401 | 403) {
                return Err((
                    done,
                    failed,
                    count,
                    crate::tr!("joker-badge-auth-midrun", status = status),
                ));
            }
            sleep(Duration::from_secs(3)).await;
        }
        if success {
            done += chunk.len();
        } else {
            failed += chunk.len();
        }

        let _ = tx.send(ProgressEvent::BadgeUpdate {
            done,
            failed,
            total: count,
            desc: crate::tr!("joker-badge-progress", done = done, count = count),
        });
        sleep(Duration::from_millis(BATCH_DELAY_MS)).await;
    }

    if failed > 0 {
        Err((
            done,
            failed,
            count,
            crate::tr!(
                "joker-badge-summary",
                done = done,
                count = count,
                failed = failed
            ),
        ))
    } else {
        Ok((done, failed, count))
    }
}

#[cfg(test)]
pub fn hours_per_game(time_key: &str, game_key: &str) -> Option<f64> {
    let time = find_time(time_key)?;
    let games = find_games(game_key)?;
    Some(time.hours as f64 / games.games as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_hours_are_divided_by_selected_game_count() {
        assert_eq!(hours_per_game("1", "1"), Some(0.5));
        assert_eq!(hours_per_game("10", "10"), Some(50.0));
        assert_eq!(hours_per_game("unknown", "1"), None);
    }
}
