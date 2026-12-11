pub mod badge;
pub mod hypesquad;
pub mod quest;
mod token;
pub mod ui;

use std::collections::HashSet;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use egui::Context;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::backend::Backend;

#[derive(Clone, Default)]
pub struct CancellationToken(Arc<AtomicBool>);

impl CancellationToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
    pub async fn cancelled(&self) {
        while !self.is_cancelled() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

#[derive(Debug, Clone)]
pub enum ProgressEvent {
    TokenRejected,
    TokenChecked {
        generation: u64,
        result: Result<quest::UserInfo, String>,
    },
    Log(String),
    QuestList(Result<Vec<quest::QuestInfo>, String>),
    QuestsFound {
        new: Vec<quest::QuestInfo>,
        all_ids: Vec<String>,
        initial: bool,
    },
    WatchStopped,
    RateLimit {
        secs: u64,
    },
    QuestUpdate {
        name: String,
        task_type: String,
        sec_done: f64,
        sec_needed: f64,
    },
    QuestCompleted {
        name: String,
        success: bool,
        reason: Option<String>,
    },
    QuestAllDone {
        completed: usize,
        failed: usize,
        reason: String,
    },
    BadgeGames(Vec<badge::SpooferGame>),
    BadgeUpdate {
        done: usize,
        failed: usize,
        total: usize,
        desc: String,
    },
    BadgeDone {
        success: bool,
        done: usize,
        failed: usize,
        total: usize,
        reason: String,
    },
    HypeSquadResult {
        success: bool,
        msg: String,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FeatureTab {
    #[default]
    Quest,
    Badge,
    HypeSquad,
}

pub struct State {
    pub feature_tab: FeatureTab,
    pub token: String,
    pub cookie: String,
    pub user: Option<quest::UserInfo>,
    pub token_error: Option<String>,
    pub checking_token: bool,
    token_check_attempted: bool,
    token_check_cancel: Option<CancellationToken>,
    token_check_generation: u64,
    pub quest_list: Option<Vec<quest::QuestInfo>>,
    pub quest_selected: HashSet<String>,
    pub quest_search: String,
    pub quest_scanning: bool,
    pub quest_running: bool,
    pub quest_watching: bool,
    pub quest_current: Option<(String, String, f64, f64)>,
    pub quest_result: Option<String>,
    pub badge_games: Vec<badge::SpooferGame>,
    pub badge_games_loading: bool,
    pub badge_games_auto: bool,
    pub badge_selected: HashSet<String>,
    pub badge_time_key: String,
    pub badge_game_key: String,
    pub badge_running: bool,
    pub badge_progress: (usize, usize, usize),
    pub badge_desc: String,
    pub badge_result: Option<(bool, String)>,
    pub hype_house: String,
    pub hype_running: bool,
    pub hype_result: Option<(bool, String)>,
    pub log: Vec<String>,
    tx: UnboundedSender<ProgressEvent>,
    pending_rx: Option<UnboundedReceiver<ProgressEvent>>,
    ui_tx: Sender<ProgressEvent>,
    ui_rx: Receiver<ProgressEvent>,
    quest_cancel: Option<CancellationToken>,
    badge_games_cancel: Option<CancellationToken>,
    watch_cancel: Option<CancellationToken>,
    badge_cancel: Option<CancellationToken>,
    hype_cancel: Option<CancellationToken>,
    attached: bool,
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    pub fn new() -> Self {
        let (tx, pending_rx) = unbounded_channel();
        let (ui_tx, ui_rx) = crossbeam_channel::unbounded();
        Self {
            feature_tab: FeatureTab::Quest,
            token: token::load("user-token").unwrap_or_default(),
            cookie: token::load("badge-cookie").unwrap_or_default(),
            user: None,
            token_error: None,
            checking_token: false,
            token_check_attempted: false,
            token_check_cancel: None,
            token_check_generation: 0,
            quest_list: None,
            quest_selected: HashSet::new(),
            quest_search: String::new(),
            quest_scanning: false,
            quest_running: false,
            quest_watching: false,
            quest_current: None,
            quest_result: None,
            badge_games: Vec::new(),
            badge_games_loading: false,
            badge_games_auto: false,
            badge_selected: HashSet::new(),
            badge_time_key: "1".into(),
            badge_game_key: "1".into(),
            badge_running: false,
            badge_progress: (0, 0, 0),
            badge_desc: String::new(),
            badge_result: None,
            hype_house: "bravery".into(),
            hype_running: false,
            hype_result: None,
            log: Vec::new(),
            tx,
            pending_rx: Some(pending_rx),
            ui_tx,
            ui_rx,
            quest_cancel: None,
            badge_games_cancel: None,
            watch_cancel: None,
            badge_cancel: None,
            hype_cancel: None,
            attached: false,
        }
    }

    pub fn attach_runtime(&mut self, backend: &Backend, ctx: &Context) {
        if self.attached {
            return;
        }
        self.attached = true;
        if let Some(mut rx) = self.pending_rx.take() {
            let tx = self.ui_tx.clone();
            let ctx = ctx.clone();
            backend.spawn(async move {
                while let Some(event) = rx.recv().await {
                    let _ = tx.send(event);
                    ctx.request_repaint();
                }
            });
        }
    }

    pub fn poll(&mut self, ctx: &Context) {
        let events = self.ui_rx.try_iter().collect::<Vec<_>>();
        for event in events {
            match event {
                ProgressEvent::TokenChecked { generation, result } => {
                    if generation != self.token_check_generation {
                        continue;
                    }
                    self.checking_token = false;
                    self.token_check_cancel = None;
                    match result {
                        Ok(user) => {
                            self.user = Some(user);
                            self.token_error = None;
                            self.push_log(ctx, crate::tr!("joker-token-verified").to_owned());
                        }
                        Err(err) => {
                            self.user = None;
                            let message = self.sanitize(&err);
                            self.token_error = Some(message);
                        }
                    }
                }
                ProgressEvent::TokenRejected => {
                    self.user = None;
                    self.token_error = Some(crate::tr!("joker-token-rejected").to_owned());
                }
                ProgressEvent::Log(msg) => self.push_log(ctx, msg),
                ProgressEvent::QuestList(result) => {
                    self.quest_scanning = false;
                    self.quest_cancel = None;
                    match result {
                        Ok(list) => {
                            self.quest_selected
                                .retain(|id| list.iter().any(|q| &q.id == id && q.selectable()));
                            self.quest_selected.extend(
                                list.iter().filter(|q| q.selectable()).map(|q| q.id.clone()),
                            );
                            self.quest_list = Some(list);
                            self.token_error = None;
                        }
                        Err(err) => {
                            let message = self.sanitize(&err);
                            self.quest_result = Some(message);
                        }
                    }
                }
                ProgressEvent::QuestsFound {
                    new,
                    all_ids,
                    initial,
                } => {
                    let ids = all_ids.into_iter().collect::<HashSet<_>>();
                    let mut fresh_names = Vec::new();
                    {
                        let list = self.quest_list.get_or_insert_with(Vec::new);
                        list.retain(|quest| ids.contains(&quest.id));
                        self.quest_selected.retain(|id| ids.contains(id));
                        for quest in new {
                            if !list.iter().any(|existing| existing.id == quest.id) {
                                fresh_names.push(quest.name.clone());
                                list.push(quest);
                            }
                        }
                    }
                    if !initial {
                        for name in fresh_names {
                            self.push_log(ctx, crate::tr!("joker-quest-new", name = name));
                        }
                    }
                }
                ProgressEvent::WatchStopped => {
                    self.quest_watching = false;
                    self.watch_cancel = None;
                }
                ProgressEvent::RateLimit { secs } => {
                    self.push_log(ctx, crate::tr!("joker-rate-limit", secs = secs))
                }
                ProgressEvent::QuestUpdate {
                    name,
                    task_type,
                    sec_done,
                    sec_needed,
                } => self.quest_current = Some((name, task_type, sec_done, sec_needed)),
                ProgressEvent::QuestCompleted {
                    name,
                    success,
                    reason,
                } => {
                    self.push_log(
                        ctx,
                        crate::tr!(
                            "joker-quest-status",
                            status = if success {
                                crate::tr!("joker-done")
                            } else {
                                crate::tr!("joker-error")
                            },
                            name = name,
                            reason = reason.map(|r| format!(" — {r}")).unwrap_or_default()
                        ),
                    );
                }
                ProgressEvent::QuestAllDone {
                    completed,
                    failed,
                    reason,
                } => {
                    self.quest_running = false;
                    self.quest_cancel = None;
                    self.quest_current = None;
                    let message = self.sanitize(&crate::tr!(
                        "joker-quest-summary",
                        reason = reason,
                        completed = completed,
                        failed = failed
                    ));
                    self.quest_result = Some(message);
                }
                ProgressEvent::BadgeGames(games) => {
                    self.badge_games = games;
                    self.badge_games_loading = false;
                    self.badge_games_cancel = None;
                    if self.badge_games.is_empty() {
                        self.push_log(ctx, crate::tr!("joker-badge-games-unavailable").to_owned());
                    } else {
                        let count = self.badge_games.len();
                        self.push_log(ctx, crate::tr!("joker-badge-games-loaded", count = count));
                    }
                }
                ProgressEvent::BadgeUpdate {
                    done,
                    failed,
                    total,
                    desc,
                } => {
                    self.badge_progress = (done, failed, total);
                    self.badge_desc = self.sanitize(&desc);
                }
                ProgressEvent::BadgeDone {
                    success,
                    done,
                    failed,
                    total,
                    reason,
                } => {
                    self.badge_running = false;
                    self.badge_cancel = None;
                    self.badge_progress = (done, failed, total);
                    let message = self.sanitize(&reason);
                    self.badge_result = Some((success, message));
                }
                ProgressEvent::HypeSquadResult { success, msg } => {
                    self.hype_running = false;
                    self.hype_cancel = None;
                    let message = self.sanitize(&msg);
                    self.hype_result = Some((success, message));
                }
            }
        }
    }

    fn clean_token(&self) -> Option<String> {
        token::normalize(&self.token)
    }

    fn sanitize(&self, message: &str) -> String {
        let without_token = token::redact(message, &self.token);
        token::redact(&without_token, &self.cookie)
    }

    fn push_log(&mut self, _ctx: &Context, message: String) {
        let message = self.sanitize(&message);
        self.log.push(message);
        if self.log.len() > 120 {
            self.log.remove(0);
        }
    }

    pub fn token_input_changed(&mut self) {
        self.stop_all();
        self.user = None;
        self.token_error = None;
        self.token_check_attempted = false;
    }

    pub fn save_token(&mut self) -> Result<(), String> {
        if self.token.trim().is_empty() {
            return Err(crate::tr!("joker-token-empty").to_owned());
        }
        let Some(value) = self.clean_token() else {
            return Err(crate::tr!("joker-token-invalid-chars").to_owned());
        };
        let previous = token::load("user-token")?;
        let changed = previous.trim() != value;
        token::save("user-token", &value)?;
        if changed {
            self.stop_all();
            self.user = None;
            self.token_error = None;
            self.token_check_attempted = false;
        }
        self.token = value;
        Ok(())
    }

    pub fn delete_token(&mut self) -> Result<(), String> {
        token::delete("user-token")?;
        self.stop_all();
        self.token.clear();
        self.user = None;
        self.token_error = None;
        self.token_check_attempted = false;
        Ok(())
    }

    pub fn save_cookie(&mut self) -> Result<(), String> {
        let value = self.cookie.trim().to_owned();
        if value.is_empty() {
            return Err(crate::tr!("joker-cookie-empty").to_owned());
        }
        let previous = token::load("badge-cookie")?;
        if previous.trim() != value {
            self.stop_badge();
        }
        token::save("badge-cookie", &value)?;
        self.cookie = value.to_owned();
        Ok(())
    }

    pub fn delete_cookie(&mut self) -> Result<(), String> {
        token::delete("badge-cookie")?;
        self.stop_badge();
        self.cookie.clear();
        Ok(())
    }

    pub fn check_token(&mut self, backend: &Backend) {
        if self.checking_token {
            return;
        }
        if self.token.trim().is_empty() {
            return;
        }
        self.token_check_attempted = true;
        let Some(secret) = self.clean_token() else {
            self.user = None;
            self.token_error = Some(crate::tr!("joker-token-invalid-chars").to_owned());
            return;
        };
        self.user = None;
        self.token_error = None;
        self.checking_token = true;
        let cancel = CancellationToken::new();
        self.token_check_cancel = Some(cancel.clone());
        let generation = self.token_check_generation;
        let tx = self.tx.clone();
        backend.spawn(async move {
            let result = tokio::select! {
                _ = cancel.cancelled() => return,
                result = quest::validate_token(&secret) => result,
            };
            let _ = tx.send(ProgressEvent::TokenChecked { generation, result });
        });
    }

    fn stop_token_check(&mut self) {
        if let Some(cancel) = self.token_check_cancel.take() {
            cancel.cancel();
        }
        self.token_check_generation = self.token_check_generation.wrapping_add(1);
        self.checking_token = false;
    }

    pub fn scan_quests(&mut self, backend: &Backend) {
        if self.user.is_none() || self.quest_scanning || self.quest_running {
            return;
        }
        let Some(token) = self.clean_token() else {
            return;
        };
        self.quest_scanning = true;
        self.quest_result = None;
        let tx = self.tx.clone();
        let cancel = CancellationToken::new();
        self.quest_cancel = Some(cancel.clone());
        backend.spawn(async move {
            quest::list_quests(token, tx, cancel).await;
        });
    }

    pub fn start_quest(&mut self, backend: &Backend) {
        if self.user.is_none() || self.quest_running {
            return;
        }
        let selected = self.quest_selected.iter().cloned().collect::<Vec<_>>();
        if selected.is_empty() {
            return;
        }
        let Some(token) = self.clean_token() else {
            return;
        };
        self.stop_watch();
        let cancel = CancellationToken::new();
        self.quest_cancel = Some(cancel.clone());
        self.quest_running = true;
        self.quest_result = None;
        self.quest_current = None;
        let tx = self.tx.clone();
        backend.spawn(async move {
            quest::run_quest_session(token, tx, cancel, Some(selected)).await;
        });
    }

    pub fn stop_quest(&mut self) {
        if let Some(cancel) = self.quest_cancel.take() {
            cancel.cancel();
        }
        if let Some(cancel) = self.watch_cancel.take() {
            cancel.cancel();
        }
        self.quest_running = false;
        self.quest_scanning = false;
        self.quest_watching = false;
    }

    pub fn toggle_watch(&mut self, backend: &Backend) {
        if self.quest_watching {
            self.stop_watch();
            return;
        }
        if self.user.is_none() {
            return;
        }
        let Some(token) = self.clean_token() else {
            return;
        };
        let tx = self.tx.clone();
        let cancel = CancellationToken::new();
        self.watch_cancel = Some(cancel.clone());
        self.quest_watching = true;
        backend.spawn(async move {
            quest::watch_quests(token, tx, cancel, Duration::from_secs(60), HashSet::new()).await;
        });
    }

    pub fn stop_watch(&mut self) {
        if let Some(c) = self.watch_cancel.take() {
            c.cancel();
        }
        self.quest_watching = false;
    }

    pub fn stop_badge_games(&mut self) {
        if let Some(cancel) = self.badge_games_cancel.take() {
            cancel.cancel();
        }
        self.badge_games_loading = false;
    }

    pub fn load_badge_games(&mut self, backend: &Backend) {
        if self.badge_games_loading {
            return;
        }
        self.badge_games_loading = true;
        let tx = self.tx.clone();
        let cancel = CancellationToken::new();
        self.badge_games_cancel = Some(cancel.clone());
        backend.spawn(async move {
            let games = tokio::select! {
                _ = cancel.cancelled() => return,
                games = badge::load_games(&tx) => games,
            };
            let _ = tx.send(ProgressEvent::BadgeGames(games));
        });
    }

    pub fn start_badge(&mut self, backend: &Backend) {
        let Some(time) = badge::find_time(&self.badge_time_key) else {
            return;
        };
        let Some(game) = badge::find_games(&self.badge_game_key) else {
            return;
        };
        let selected = self.badge_selected.iter().cloned().collect::<Vec<_>>();
        if self.user.is_none()
            || self.cookie.trim().is_empty()
            || selected.len() != game.games as usize
        {
            return;
        }
        let Some(token) = self.clean_token() else {
            return;
        };
        self.badge_progress = (0, 0, selected.len());
        self.badge_result = None;
        self.badge_running = true;
        let cancel = CancellationToken::new();
        self.badge_cancel = Some(cancel.clone());
        let job = badge::BadgeJob {
            token,
            cookie: self.cookie.trim().to_owned(),
            hours_per_game: time.hours as f64 / game.games as f64,
            games_count: selected.len(),
            selected_games: selected,
        };
        let tx = self.tx.clone();
        let cancel_wait = cancel.clone();
        backend.spawn(async move {
            let total = job.games_count;
            tokio::select! {
                _ = cancel_wait.cancelled() => {
                    let _ = tx.send(ProgressEvent::BadgeDone {
                        success: false, done: 0, failed: 0, total,
                        reason: crate::tr!("joker-cancelled").to_owned(),
                    });
                }
                _ = badge::run_badge_session(job, tx.clone(), cancel) => {}
            }
        });
    }

    pub fn stop_badge(&mut self) {
        if let Some(cancel) = self.badge_cancel.take() {
            cancel.cancel();
        }
        self.badge_running = false;
    }

    pub fn apply_hype(&mut self, backend: &Backend) {
        if self.user.is_none() || self.hype_running {
            return;
        }
        let Some(token) = self.clean_token() else {
            return;
        };
        let house = self.hype_house.clone();
        let cancel = CancellationToken::new();
        self.hype_cancel = Some(cancel.clone());
        self.hype_running = true;
        self.hype_result = None;
        let tx = self.tx.clone();
        backend.spawn(async move {
            let result = tokio::select! {
                _ = cancel.cancelled() => (false, crate::tr!("joker-cancelled").to_owned()),
                result = hypesquad::set_hypesquad_house(&token, &house) => result,
            };
            let _ = tx.send(ProgressEvent::HypeSquadResult {
                success: result.0,
                msg: result.1,
            });
        });
    }

    pub fn stop_hype(&mut self) {
        if let Some(cancel) = self.hype_cancel.take() {
            cancel.cancel();
        }
        self.hype_running = false;
    }

    pub fn stop_all(&mut self) {
        self.stop_token_check();
        self.stop_quest();
        self.stop_badge();
        self.stop_hype();
        self.stop_badge_games();
    }
}

impl Drop for State {
    fn drop(&mut self) {
        if let Some(cancel) = &self.token_check_cancel {
            cancel.cancel();
        }
        if let Some(cancel) = &self.quest_cancel {
            cancel.cancel();
        }
        if let Some(cancel) = &self.badge_games_cancel {
            cancel.cancel();
        }
        if let Some(cancel) = &self.watch_cancel {
            cancel.cancel();
        }
        if let Some(cancel) = &self.badge_cancel {
            cancel.cancel();
        }
        if let Some(cancel) = &self.hype_cancel {
            cancel.cancel();
        }
    }
}
