use egui::{Color32, RichText, Ui};

use crate::backend::Backend;
use crate::theme::{self, icon};
use crate::ui::widgets;

use super::{State, badge};

#[derive(Clone, Copy)]
pub enum FeaturePage {
    Quest,
    Badge,
    HypeSquad,
}

pub fn page(state: &mut State, backend: &Backend, ui: &mut Ui, page: FeaturePage) {
    state.attach_runtime(backend, ui.ctx());
    if !state.token.is_empty()
        && state.user.is_none()
        && !state.checking_token
        && !state.token_check_attempted
    {
        state.check_token(backend);
    }
    state.poll(ui.ctx());
    ui.add_space(12.0);
    ui.heading(match page {
        FeaturePage::Quest => tr!("joker-quest-title"),
        FeaturePage::Badge => tr!("joker-badge-title"),
        FeaturePage::HypeSquad => tr!("joker-hype-title"),
    });
    ui.add_space(8.0);
    warning(ui);
    token_section(state, backend, ui);
    ui.add_space(14.0);
    match page {
        FeaturePage::Quest => quest_page(state, backend, ui),
        FeaturePage::Badge => badge_page(state, backend, ui),
        FeaturePage::HypeSquad => hype_page(state, backend, ui),
    }
    ui.add_space(16.0);
    log_section(state, ui);
}

fn warning(ui: &mut Ui) {
    let text = tr!("joker-warning");
    egui::Frame::new()
        .fill(theme::RED.gamma_multiply(0.10))
        .stroke(egui::Stroke::new(1.0, theme::RED.gamma_multiply(0.42)))
        .corner_radius(10.0)
        .inner_margin(10.0)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("⚠").color(theme::RED).strong());
                ui.label(RichText::new(text).color(theme::text()).size(12.5));
            });
        });
}

fn token_section(state: &mut State, backend: &Backend, ui: &mut Ui) {
    crate::ui::pages::settings_section(
        ui,
        tr!("joker-token-section"),
        None,
        Some(tr!("joker-token-note")),
        |ui| {
            crate::ui::pages::setting_row(
                ui,
                tr!("joker-token-label"),
                Some(tr!("joker-token-description")),
                |ui| {
                    let changed = ui
                        .add_enabled(
                            !state.checking_token,
                            egui::TextEdit::singleline(&mut state.token)
                                .password(true)
                                .hint_text(tr!("joker-token-placeholder"))
                                .desired_width(260.0),
                        )
                        .changed();
                    if changed {
                        state.token_input_changed();
                    }
                },
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let check = ui
                    .add_enabled_ui(
                        !state.token.trim().is_empty() && !state.checking_token,
                        |ui| widgets::pill(ui, tr!("joker-check"), Some(icon::CHECK), false),
                    )
                    .inner;
                if check.clicked() {
                    state.check_token(backend);
                }
                let save = ui
                    .add_enabled_ui(!state.token.trim().is_empty(), |ui| {
                        widgets::pill(ui, tr!("joker-save"), Some(icon::CHECK), true)
                    })
                    .inner;
                if save.clicked() {
                    state.token_error = state.save_token().err();
                }
                let delete = widgets::pill(ui, tr!("joker-delete"), Some(icon::TRASH_2), false);
                if delete.clicked() {
                    state.token_error = state.delete_token().err();
                }
                if state.checking_token {
                    ui.spinner();
                }
            });
            if let Some(user) = &state.user {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let avatar_url = match &user.avatar {
                        Some(hash) => format!(
                            "https://cdn.discordapp.com/avatars/{}/{}.png?size=64",
                            user.id, hash
                        ),
                        None => {
                            let index = user
                                .id
                                .parse::<u64>()
                                .unwrap_or_default()
                                .checked_shr(22)
                                .unwrap_or_default()
                                % 6;
                            format!("https://cdn.discordapp.com/embed/avatars/{index}.png")
                        }
                    };
                    ui.add(
                        egui::Image::from_uri(avatar_url)
                            .fit_to_exact_size(egui::vec2(36.0, 36.0))
                            .corner_radius(18.0),
                    );
                    ui.label(RichText::new(user.display()).strong().color(theme::text()));
                    ui.label(
                        RichText::new(tr!("joker-token-valid"))
                            .color(Color32::from_rgb(92, 190, 130)),
                    );
                });
            }
            if let Some(error) = &state.token_error {
                ui.label(RichText::new(error).color(theme::RED).size(12.5));
            }
            if state.user.is_none() {
                ui.label(
                    RichText::new(tr!("joker-token-required"))
                        .color(theme::text_dim())
                        .size(12.5),
                );
            }
        },
    );
}

fn quest_page(state: &mut State, backend: &Backend, ui: &mut Ui) {
    crate::ui::pages::settings_section(
        ui,
        tr!("joker-quest-section"),
        None,
        Some(tr!("joker-quest-description")),
        |ui| {
            ui.horizontal_wrapped(|ui| {
                let load = ui
                    .add_enabled_ui(
                        state.quest_scanning || (state.user.is_some() && !state.quest_running),
                        |ui| {
                            widgets::pill(
                                ui,
                                if state.quest_scanning {
                                    tr!("joker-cancel-loading")
                                } else {
                                    tr!("joker-load-quests")
                                },
                                Some(if state.quest_scanning {
                                    icon::X
                                } else {
                                    icon::HISTORY
                                }),
                                false,
                            )
                        },
                    )
                    .inner;
                if load.clicked() {
                    if state.quest_scanning {
                        state.stop_quest();
                    } else {
                        state.scan_quests(backend);
                    }
                }
                let watch = ui
                    .add_enabled_ui(
                        state.quest_watching || (state.user.is_some() && !state.quest_running),
                        |ui| {
                            widgets::pill(
                                ui,
                                if state.quest_watching {
                                    tr!("joker-stop-watch")
                                } else {
                                    tr!("joker-watch")
                                },
                                Some(icon::HISTORY),
                                false,
                            )
                        },
                    )
                    .inner;
                if watch.clicked() {
                    state.toggle_watch(backend);
                }
                let can_start = state.quest_running
                    || (state.user.is_some()
                        && !state.quest_selected.is_empty()
                        && !state.quest_scanning);
                let start = ui
                    .add_enabled_ui(can_start, |ui| {
                        widgets::pill(
                            ui,
                            if state.quest_running {
                                tr!("joker-stop")
                            } else {
                                tr!("joker-start")
                            },
                            Some(if state.quest_running {
                                icon::X
                            } else {
                                icon::PLAY
                            }),
                            true,
                        )
                    })
                    .inner;
                if start.clicked() {
                    if state.quest_running {
                        state.stop_quest();
                    } else if state.user.is_some() {
                        state.start_quest(backend);
                    }
                }
                if state.quest_scanning || state.checking_token {
                    ui.spinner();
                }
                if state.user.is_none() {
                    ui.label(
                        RichText::new(tr!("joker-token-required"))
                            .color(theme::text_dim())
                            .size(12.0),
                    );
                }
            });
            if let Some(result) = &state.quest_result {
                ui.label(RichText::new(result).color(theme::text_dim()).size(12.5));
            }
            if let Some((name, kind, done, needed)) = &state.quest_current {
                ui.add_space(6.0);
                ui.label(RichText::new(name).strong());
                ui.label(tr!(
                    "joker-progress-time",
                    task = kind,
                    done = format!("{done:.0}"),
                    needed = format!("{needed:.0}")
                ));
                ui.add(egui::ProgressBar::new((done / needed.max(1.0)) as f32).show_percentage());
            }
            if let Some(quests) = &state.quest_list {
                ui.label(
                    RichText::new(tr!("joker-quests-found", count = quests.len()))
                        .color(theme::text_dim()),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut state.quest_search)
                        .hint_text(tr!("joker-quest-search"))
                        .desired_width(f32::INFINITY),
                );
                let needle = state.quest_search.to_lowercase();
                egui::ScrollArea::vertical()
                    .max_height(310.0)
                    .show(ui, |ui| {
                        let mut visible = 0usize;
                        for quest in quests
                            .iter()
                            .filter(|q| q.name.to_lowercase().contains(&needle))
                        {
                            visible += 1;
                            ui.push_id(&quest.id, |ui| {
                                egui::Frame::new()
                                    .fill(theme::glass(0.045))
                                    .corner_radius(8.0)
                                    .inner_margin(8.0)
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let mut selected =
                                                state.quest_selected.contains(&quest.id);
                                            ui.add_enabled_ui(
                                                quest.selectable() && !state.quest_running,
                                                |ui| {
                                                    if ui.checkbox(&mut selected, "").changed() {
                                                        if selected {
                                                            state
                                                                .quest_selected
                                                                .insert(quest.id.clone());
                                                        } else {
                                                            state.quest_selected.remove(&quest.id);
                                                        }
                                                    }
                                                },
                                            );
                                            ui.vertical(|ui| {
                                                ui.label(
                                                    RichText::new(&quest.name)
                                                        .color(theme::text())
                                                        .strong(),
                                                );
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} · {:.0}/{:.0}s",
                                                        quest.task_type, quest.done, quest.needed
                                                    ))
                                                    .color(theme::text_dim())
                                                    .size(11.5),
                                                );
                                            });
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if quest.done >= quest.needed
                                                        && quest.needed > 0.0
                                                    {
                                                        ui.label(
                                                            RichText::new("✓").strong().color(
                                                                Color32::from_rgb(92, 190, 130),
                                                            ),
                                                        );
                                                    }
                                                },
                                            );
                                        });
                                    });
                            });
                            ui.add_space(4.0);
                        }
                        if visible == 0 {
                            ui.label(
                                RichText::new(tr!("joker-quest-empty")).color(theme::text_dim()),
                            );
                        }
                    });
                ui.label(
                    RichText::new(tr!(
                        "joker-selected-count",
                        count = state.quest_selected.len()
                    ))
                    .color(theme::text_dim())
                    .size(12.0),
                );
            } else {
                ui.label(RichText::new(tr!("joker-quest-empty")).color(theme::text_dim()));
            }
        },
    );
}

fn badge_page(state: &mut State, backend: &Backend, ui: &mut Ui) {
    crate::ui::pages::settings_section(
        ui,
        tr!("joker-badge-section"),
        None,
        Some(tr!("joker-badge-description")),
        |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr!("joker-time-milestone"));
                egui::ComboBox::from_id_salt("joker-badge-time")
                    .selected_text(
                        badge::find_time(&state.badge_time_key)
                            .map(|m| format!("{} · {}h", time_milestone_name(m.key), m.hours))
                            .unwrap_or_default(),
                    )
                    .show_ui(ui, |ui| {
                        for m in badge::TIME_MILESTONES {
                            ui.selectable_value(
                                &mut state.badge_time_key,
                                m.key.to_owned(),
                                format!("{} · {}h", time_milestone_name(m.key), m.hours),
                            );
                        }
                    });
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(tr!("joker-game-milestone"));
                egui::ComboBox::from_id_salt("joker-badge-count")
                    .selected_text(
                        badge::find_games(&state.badge_game_key)
                            .map(|m| format!("{} · {}", game_milestone_name(m.key), m.games))
                            .unwrap_or_default(),
                    )
                    .show_ui(ui, |ui| {
                        for m in badge::GAME_MILESTONES {
                            ui.selectable_value(
                                &mut state.badge_game_key,
                                m.key.to_owned(),
                                format!("{} · {}", game_milestone_name(m.key), m.games),
                            );
                        }
                    });
            });
            if let (Some(time), Some(game)) = (
                badge::find_time(&state.badge_time_key),
                badge::find_games(&state.badge_game_key),
            ) {
                ui.label(
                    RichText::new(tr!(
                        "joker-hours-per-game",
                        hours = format!("{:.2}", time.hours as f64 / game.games as f64)
                    ))
                    .color(theme::text_dim()),
                );
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                let load = widgets::pill(
                    ui,
                    if state.badge_games_loading {
                        tr!("joker-cancel-loading")
                    } else {
                        tr!("joker-load-games")
                    },
                    Some(if state.badge_games_loading {
                        icon::X
                    } else {
                        icon::HISTORY
                    }),
                    false,
                );
                if load.clicked() {
                    if state.badge_games_loading {
                        state.stop_badge_games();
                    } else {
                        state.load_badge_games(backend);
                    }
                }
                let save = ui
                    .add_enabled_ui(!state.cookie.trim().is_empty(), |ui| {
                        widgets::pill(ui, tr!("joker-save-cookie"), Some(icon::CHECK), false)
                    })
                    .inner;
                if save.clicked() {
                    if let Err(err) = state.save_cookie() {
                        state.badge_result = Some((false, err));
                    } else {
                        state.badge_result = Some((true, tr!("joker-cookie-saved").to_owned()));
                    }
                }
                let delete =
                    widgets::pill(ui, tr!("joker-delete-cookie"), Some(icon::TRASH_2), false);
                if delete.clicked() {
                    if let Err(err) = state.delete_cookie() {
                        state.badge_result = Some((false, err));
                    } else {
                        state.badge_result = Some((true, tr!("joker-cookie-deleted").to_owned()));
                    }
                }
            });
            crate::ui::pages::setting_row(
                ui,
                tr!("joker-cookie-label"),
                Some(tr!("joker-cookie-description")),
                |ui| {
                    ui.add_enabled(
                        !state.badge_running,
                        egui::TextEdit::singleline(&mut state.cookie)
                            .password(true)
                            .hint_text(tr!("joker-cookie-placeholder"))
                            .desired_width(250.0),
                    );
                },
            );
            if let (Some(_time), Some(game)) = (
                badge::find_time(&state.badge_time_key),
                badge::find_games(&state.badge_game_key),
            ) {
                ui.label(
                    RichText::new(tr!(
                        "joker-games-selected",
                        selected = state.badge_selected.len(),
                        needed = game.games
                    ))
                    .color(theme::text_dim()),
                );
                egui::Frame::new()
                    .fill(theme::glass(0.045))
                    .corner_radius(8.0)
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(260.0)
                            .show(ui, |ui| {
                                for g in &state.badge_games {
                                    let mut checked = state.badge_selected.contains(&g.id);
                                    ui.add_enabled_ui(
                                        !state.badge_running
                                            && (checked
                                                || state.badge_selected.len()
                                                    < game.games as usize),
                                        |ui| {
                                            if ui.checkbox(&mut checked, &g.name).changed() {
                                                if checked {
                                                    state.badge_selected.insert(g.id.clone());
                                                } else {
                                                    state.badge_selected.remove(&g.id);
                                                }
                                            }
                                        },
                                    );
                                }
                            });
                    });
                let ready = state.user.is_some()
                    && !state.cookie.trim().is_empty()
                    && !state.badge_games.is_empty()
                    && state.badge_selected.len() == game.games as usize
                    && !state.badge_running;
                ui.horizontal_wrapped(|ui| {
                    let start = ui
                        .add_enabled_ui(state.badge_running || ready, |ui| {
                            widgets::pill(
                                ui,
                                if state.badge_running {
                                    tr!("joker-stop")
                                } else {
                                    tr!("joker-start")
                                },
                                Some(if state.badge_running {
                                    icon::X
                                } else {
                                    icon::PLAY
                                }),
                                true,
                            )
                        })
                        .inner;
                    if start.clicked() {
                        if state.badge_running {
                            state.stop_badge();
                        } else if ready {
                            state.start_badge(backend);
                        }
                    }
                    if !ready && !state.badge_running {
                        ui.label(
                            RichText::new(tr!("joker-badge-locked"))
                                .color(theme::text_dim())
                                .size(12.0),
                        );
                    }
                });
                if state.badge_running || state.badge_progress.2 > 0 {
                    let (done, failed, total) = state.badge_progress;
                    ui.add(
                        egui::ProgressBar::new(if total > 0 {
                            done as f32 / total as f32
                        } else {
                            0.0
                        })
                        .text(tr!(
                            "joker-progress-count",
                            done = done,
                            total = total,
                            failed = failed
                        )),
                    );
                    if !state.badge_desc.is_empty() {
                        ui.label(RichText::new(&state.badge_desc).color(theme::text_dim()));
                    }
                }
            }
            if let Some((ok, msg)) = &state.badge_result {
                ui.label(RichText::new(msg).color(if *ok {
                    Color32::from_rgb(90, 190, 120)
                } else {
                    theme::RED
                }));
            }
        },
    );
}

fn hype_page(state: &mut State, backend: &Backend, ui: &mut Ui) {
    crate::ui::pages::settings_section(
        ui,
        tr!("joker-hype-section"),
        None,
        Some(tr!("joker-hype-description")),
        |ui| {
            ui.horizontal_wrapped(|ui| {
                for (key, label) in [
                    ("bravery", tr!("joker-house-bravery")),
                    ("brilliance", tr!("joker-house-brilliance")),
                    ("balance", tr!("joker-house-balance")),
                    ("leave", tr!("joker-house-leave")),
                ] {
                    let selected = state.hype_house == key;
                    if widgets::pill(ui, label, None, selected).clicked() {
                        state.hype_house = key.to_owned();
                    }
                }
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                let apply = ui
                    .add_enabled_ui(state.hype_running || state.user.is_some(), |ui| {
                        widgets::pill(
                            ui,
                            if state.hype_running {
                                tr!("joker-stop")
                            } else {
                                tr!("joker-apply-house")
                            },
                            Some(if state.hype_running {
                                icon::X
                            } else {
                                icon::CHECK
                            }),
                            true,
                        )
                    })
                    .inner;
                if apply.clicked() && (state.hype_running || state.user.is_some()) {
                    if state.hype_running {
                        state.stop_hype();
                    } else if state.user.is_some() {
                        state.apply_hype(backend);
                    }
                }
                if state.user.is_none() {
                    ui.label(
                        RichText::new(tr!("joker-token-required"))
                            .color(theme::text_dim())
                            .size(12.0),
                    );
                }
            });
            if let Some((ok, msg)) = &state.hype_result {
                ui.label(RichText::new(msg).color(if *ok {
                    Color32::from_rgb(90, 190, 120)
                } else {
                    theme::RED
                }));
            }
        },
    );
}

fn log_section(state: &State, ui: &mut Ui) {
    crate::ui::pages::settings_section(ui, tr!("joker-log-title"), None, None, |ui| {
        egui::ScrollArea::vertical()
            .max_height(180.0)
            .show(ui, |ui| {
                if state.log.is_empty() {
                    ui.label(RichText::new(tr!("joker-log-empty")).color(theme::text_dim()));
                }
                for line in state.log.iter().rev() {
                    ui.label(RichText::new(line).color(theme::text_dim()).size(12.0));
                }
            });
    });
}

fn time_milestone_name(key: &str) -> &'static str {
    match key {
        "1" => tr!("joker-time-tier-1"),
        "2" => tr!("joker-time-tier-2"),
        "3" => tr!("joker-time-tier-3"),
        "4" => tr!("joker-time-tier-4"),
        "5" => tr!("joker-time-tier-5"),
        "6" => tr!("joker-time-tier-6"),
        "7" => tr!("joker-time-tier-7"),
        "8" => tr!("joker-time-tier-8"),
        "9" => tr!("joker-time-tier-9"),
        "10" => tr!("joker-time-tier-10"),
        _ => "",
    }
}

fn game_milestone_name(key: &str) -> &'static str {
    match key {
        "1" => tr!("joker-game-tier-1"),
        "2" => tr!("joker-game-tier-2"),
        "3" => tr!("joker-game-tier-3"),
        "4" => tr!("joker-game-tier-4"),
        "5" => tr!("joker-game-tier-5"),
        "6" => tr!("joker-game-tier-6"),
        "7" => tr!("joker-game-tier-7"),
        "8" => tr!("joker-game-tier-8"),
        "9" => tr!("joker-game-tier-9"),
        "10" => tr!("joker-game-tier-10"),
        _ => "",
    }
}
