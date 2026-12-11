use egui::{Color32, RichText, Ui};

use crate::backend::Backend;
use crate::theme::{self, icon};
use crate::ui::widgets;

use super::{FeatureTab, State, badge};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FeaturePage {
    Hub,
    Quest,
    Badge,
    HypeSquad,
}

pub fn page(state: &mut State, backend: &Backend, ui: &mut Ui, page: FeaturePage) {
    state.attach_runtime(backend, ui.ctx());
    if !state.token.trim().is_empty()
        && state.user.is_none()
        && !state.checking_token
        && !state.token_check_attempted
    {
        state.check_token(backend);
    }
    state.poll(ui.ctx());
    ui.add_space(12.0);
    ui.heading(match page {
        FeaturePage::Hub => tr!("joker-tools-title"),
        FeaturePage::Quest => tr!("joker-quest-title"),
        FeaturePage::Badge => tr!("joker-badge-title"),
        FeaturePage::HypeSquad => tr!("joker-hype-title"),
    });
    if page == FeaturePage::Hub {
        ui.add_space(2.0);
        ui.label(
            RichText::new(tr!("joker-tools-subtitle"))
                .color(theme::text_dim())
                .size(12.5),
        );
    }
    ui.add_space(12.0);
    account_card(state, backend, ui);
    ui.add_space(10.0);
    warning(ui);
    ui.add_space(14.0);
    let active_tab = match page {
        FeaturePage::Hub => {
            feature_tabs(state, ui);
            ui.add_space(12.0);
            state.feature_tab
        }
        FeaturePage::Quest => FeatureTab::Quest,
        FeaturePage::Badge => FeatureTab::Badge,
        FeaturePage::HypeSquad => FeatureTab::HypeSquad,
    };
    match active_tab {
        FeatureTab::Quest => quest_page(state, backend, ui),
        FeatureTab::Badge => badge_page(state, backend, ui),
        FeatureTab::HypeSquad => hype_page(state, backend, ui),
    }
    ui.add_space(16.0);
    log_section(state, ui);
    ui.add_space(24.0);
}

fn feature_tabs(state: &mut State, ui: &mut Ui) {
    egui::Frame::new()
        .fill(theme::glass(0.05))
        .corner_radius(16.0)
        .inner_margin(egui::Margin::same(4))
        .show(ui, |ui| feature_tab_buttons(state, ui));
}

fn feature_tab_buttons(state: &mut State, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        for (tab, label, glyph) in [
            (
                FeatureTab::Quest,
                tr!("joker-quest-title"),
                icon::LIST_CHECKS,
            ),
            (FeatureTab::Badge, tr!("joker-badge-title"), icon::DISC_3),
            (FeatureTab::HypeSquad, tr!("joker-hype-title"), icon::USER),
        ] {
            if widgets::pill(ui, label, Some(glyph), state.feature_tab == tab).clicked() {
                state.feature_tab = tab;
            }
        }
    });
}

fn avatar_url(user: &super::quest::UserInfo) -> String {
    match &user.avatar {
        Some(hash) => format!(
            "https://cdn.discordapp.com/avatars/{}/{}.png?size=96",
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
    }
}

fn status_dot(ui: &mut Ui, color: Color32) {
    let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
    ui.painter().circle_filled(dot.center(), 4.0, color);
}

fn account_card(state: &mut State, backend: &Backend, ui: &mut Ui) {
    let edit_id = egui::Id::unique("joker-token-edit");
    let mut editing = ui.data(|d| d.get_temp::<bool>(edit_id)).unwrap_or(false);
    let verified = state
        .user
        .clone()
        .filter(|_| !editing && !state.checking_token);
    if let Some(user) = verified {
        let green = Color32::from_rgb(92, 190, 130);
        egui::Frame::new()
            .fill(theme::glass(0.05))
            .stroke(egui::Stroke::new(1.0, green.gamma_multiply(0.35)))
            .corner_radius(14.0)
            .inner_margin(egui::Margin::symmetric(14, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Image::from_uri(avatar_url(&user))
                            .fit_to_exact_size(egui::vec2(48.0, 48.0))
                            .corner_radius(24.0),
                    );
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(user.display())
                                .strong()
                                .size(16.0)
                                .color(theme::text()),
                        );
                        ui.horizontal(|ui| {
                            status_dot(ui, green);
                            ui.label(
                                RichText::new(tr!("joker-token-valid"))
                                    .color(green)
                                    .size(12.5),
                            );
                        });
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::pill(ui, tr!("joker-delete"), Some(icon::TRASH_2), false)
                            .clicked()
                        {
                            state.token_error = state.delete_token().err();
                        }
                        if widgets::pill(ui, tr!("joker-change-token"), Some(icon::SETTINGS), false)
                            .clicked()
                        {
                            editing = true;
                        }
                    });
                });
            });
    } else {
        ui.horizontal(|ui| {
            if state.checking_token {
                ui.spinner();
                ui.label(
                    RichText::new(tr!("joker-checking-token"))
                        .color(theme::text_dim())
                        .size(12.5),
                );
            } else if state.user.is_none() {
                status_dot(ui, theme::text_faint());
                ui.label(
                    RichText::new(tr!("joker-token-unverified"))
                        .color(theme::text_faint())
                        .size(12.5),
                );
            }
        });
        ui.add_space(6.0);
        token_section(state, backend, ui);
        if editing && state.user.is_some() {
            ui.add_space(8.0);
            if widgets::pill(ui, tr!("ui-close"), Some(icon::CHECK), false).clicked() {
                editing = false;
            }
        }
    }
    ui.data_mut(|d| d.insert_temp(edit_id, editing));
}

fn warning(ui: &mut Ui) {
    let text = tr!("joker-warning");
    egui::Frame::new()
        .fill(theme::RED.gamma_multiply(0.07))
        .stroke(egui::Stroke::new(1.0, theme::RED.gamma_multiply(0.25)))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("⚠").color(theme::RED).strong());
                ui.label(RichText::new(text).color(theme::text_dim()).size(12.0));
            });
        });
}

fn token_section(state: &mut State, backend: &Backend, ui: &mut Ui) {
    let _ = backend;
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
                                .desired_width(300.0),
                        )
                        .changed();
                    if changed {
                        state.token_input_changed();
                    }
                },
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let save = ui
                    .add_enabled_ui(!state.token.trim().is_empty(), |ui| {
                        widgets::pill(ui, tr!("joker-save"), Some(icon::CHECK), true)
                    })
                    .inner;
                if save.clicked() {
                    state.token_error = state.save_token().err();
                    if state.token_error.is_none() && state.user.is_none() {
                        state.token_check_attempted = false;
                    }
                }
                let delete = widgets::pill(ui, tr!("joker-delete"), Some(icon::TRASH_2), false);
                if delete.clicked() {
                    state.token_error = state.delete_token().err();
                }
            });
            if let Some(error) = &state.token_error {
                ui.add_space(6.0);
                ui.label(RichText::new(error).color(theme::RED).size(12.5));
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
                ui.add_space(6.0);
                ui.label(RichText::new(result).color(theme::text_dim()).size(12.5));
            }
            if let Some((name, kind, done, needed)) = &state.quest_current {
                ui.add_space(8.0);
                egui::Frame::new()
                    .fill(theme::glass(0.05))
                    .corner_radius(12.0)
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(name).strong().color(theme::text()));
                        ui.label(
                            RichText::new(tr!(
                                "joker-progress-time",
                                task = kind,
                                done = format!("{done:.0}"),
                                needed = format!("{needed:.0}")
                            ))
                            .color(theme::text_dim())
                            .size(12.0),
                        );
                        ui.add(
                            egui::ProgressBar::new((done / needed.max(1.0)) as f32)
                                .desired_height(8.0)
                                .show_percentage(),
                        );
                    });
            }
            ui.add_space(10.0);
            match state.quest_list.clone() {
                None => {
                    let text = if state.quest_scanning {
                        tr!("joker-quest-loading")
                    } else if state.user.is_none() {
                        tr!("joker-quest-empty")
                    } else {
                        tr!("joker-quest-empty-authed")
                    };
                    empty_state(ui, text, state.quest_scanning);
                    if state.user.is_some() && !state.quest_scanning && !state.quest_running {
                        ui.add_space(10.0);
                        ui.vertical_centered(|ui| {
                            if widgets::pill(
                                ui,
                                tr!("joker-load-quests"),
                                Some(icon::HISTORY),
                                true,
                            )
                            .clicked()
                            {
                                state.scan_quests(backend);
                            }
                        });
                    }
                }
                Some(quests) if quests.is_empty() => {
                    empty_state(ui, tr!("joker-quest-none"), false);
                }
                Some(quests) => quest_list(state, ui, &quests),
            }
        },
    );
}

fn quest_list(state: &mut State, ui: &mut Ui, quests: &[super::quest::QuestInfo]) {
    let needle = state.quest_search.trim().to_lowercase();
    let matching: Vec<&super::quest::QuestInfo> = quests
        .iter()
        .filter(|q| needle.is_empty() || q.name.to_lowercase().contains(&needle))
        .collect();
    let (open, closed): (Vec<_>, Vec<_>) = matching.iter().copied().partition(|q| q.selectable());

    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr!("joker-quests-found", count = quests.len()))
                .color(theme::text_dim())
                .size(12.5),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_enabled_ui(!state.quest_running, |ui| {
                if widgets::pill(ui, tr!("joker-clear-selection"), Some(icon::X), false).clicked() {
                    state.quest_selected.clear();
                }
                if widgets::pill(ui, tr!("joker-select-all"), Some(icon::CHECK), false).clicked() {
                    for q in &open {
                        state.quest_selected.insert(q.id.clone());
                    }
                }
            });
        });
    });
    ui.add_space(8.0);
    let finished = quests.iter().filter(|q| q.completed).count();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
        stat_chip(ui, tr!("joker-stat-open"), open.len(), theme::RED);
        stat_chip(
            ui,
            tr!("joker-stat-done"),
            finished,
            Color32::from_rgb(92, 190, 130),
        );
        stat_chip(
            ui,
            tr!("joker-stat-selected"),
            state.quest_selected.len(),
            theme::text(),
        );
    });
    ui.add_space(10.0);
    ui.add(
        egui::TextEdit::singleline(&mut state.quest_search)
            .hint_text(tr!("joker-quest-search"))
            .desired_width(f32::INFINITY),
    );
    ui.add_space(10.0);
    if matching.is_empty() {
        empty_state(ui, tr!("joker-quest-no-match"), false);
        return;
    }

    section_label(ui, &tr!("joker-quest-group-open", count = open.len()));
    if open.is_empty() {
        ui.label(
            RichText::new(tr!("joker-quest-none-open"))
                .color(theme::text_faint())
                .size(12.5),
        );
    }
    egui::ScrollArea::vertical()
        .id_salt("quest-open")
        .max_height(300.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for quest in &open {
                quest_row(state, ui, quest);
            }
        });
    if !closed.is_empty() {
        ui.add_space(10.0);
        egui::CollapsingHeader::new(
            RichText::new(tr!("joker-quest-group-closed", count = closed.len()))
                .color(theme::text_dim())
                .size(12.5),
        )
        .id_salt("quest-closed")
        .default_open(false)
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("quest-closed-list")
                .max_height(240.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for quest in &closed {
                        quest_row(state, ui, quest);
                    }
                });
        });
    }
    ui.add_space(8.0);
    ui.label(
        RichText::new(tr!(
            "joker-selected-count",
            count = state.quest_selected.len()
        ))
        .color(theme::text_dim())
        .size(12.5),
    );
}

fn stat_chip(ui: &mut Ui, label: &str, value: usize, color: Color32) {
    egui::Frame::new()
        .fill(theme::glass(0.05))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(14, 8))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(value.to_string())
                        .strong()
                        .size(20.0)
                        .color(color),
                );
                ui.label(RichText::new(label).size(11.5).color(theme::text_dim()));
            });
        });
}

fn section_label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(theme::text()).strong().size(13.0));
    ui.add_space(4.0);
}

fn quest_row(state: &mut State, ui: &mut Ui, quest: &super::quest::QuestInfo) {
    let enabled = quest.selectable() && !state.quest_running;
    let selected = state.quest_selected.contains(&quest.id);
    let needed = quest.needed.max(1) as f64;
    let in_progress = quest.selectable() && quest.done > 0.0;
    let accent = theme::RED;
    let out = egui::Frame::new()
        .fill(if selected {
            accent.gamma_multiply(0.12)
        } else {
            theme::glass(0.05)
        })
        .stroke(if selected {
            egui::Stroke::new(1.0, accent.gamma_multiply(0.55))
        } else {
            egui::Stroke::NONE
        })
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (box_rect, _) =
                    ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                let painter = ui.painter();
                if selected {
                    painter.rect_filled(box_rect, 5.0, accent);
                    painter.text(
                        box_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "✓",
                        egui::FontId::proportional(13.0),
                        Color32::WHITE,
                    );
                } else {
                    let stroke = if enabled {
                        theme::text_dim()
                    } else {
                        theme::text_faint().gamma_multiply(0.5)
                    };
                    painter.rect_stroke(
                        box_rect,
                        5.0,
                        egui::Stroke::new(1.5, stroke),
                        egui::StrokeKind::Inside,
                    );
                }
                ui.vertical(|ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&quest.name)
                                .color(if quest.selectable() {
                                    theme::text()
                                } else {
                                    theme::text_dim()
                                })
                                .strong()
                                .size(14.0),
                        )
                        .truncate(),
                    );
                    ui.label(
                        RichText::new(&quest.task_type)
                            .color(theme::text_faint())
                            .size(11.5),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (text, color) = if quest.completed {
                        (
                            tr!("joker-quest-done").to_owned(),
                            Color32::from_rgb(92, 190, 130),
                        )
                    } else if !quest.selectable() {
                        (
                            tr!("joker-quest-unavailable").to_owned(),
                            theme::text_faint(),
                        )
                    } else {
                        (
                            format!("{:.0} / {}s", quest.done, quest.needed),
                            theme::text_dim(),
                        )
                    };
                    ui.label(RichText::new(text).color(color).size(12.0));
                });
            });
            if in_progress {
                ui.add_space(4.0);
                let fraction = (quest.done / needed).clamp(0.0, 1.0) as f32;
                ui.add(egui::ProgressBar::new(fraction).desired_height(4.0));
            }
        });
    let response = ui.interact(
        out.response.rect,
        ui.scope_id().with(("joker-quest-row", quest.id.as_str())),
        egui::Sense::click(),
    );
    if enabled {
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.clicked() {
            if selected {
                state.quest_selected.remove(&quest.id);
            } else {
                state.quest_selected.insert(quest.id.clone());
            }
        }
    }
    ui.add_space(4.0);
}

fn empty_state(ui: &mut Ui, text: &str, loading: bool) {
    egui::Frame::new()
        .fill(theme::glass(0.04))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(14, 18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                if loading {
                    ui.spinner();
                    ui.add_space(6.0);
                }
                ui.label(RichText::new(text).color(theme::text_dim()).size(12.5));
            });
        });
}

fn result_line(ui: &mut Ui, ok: bool, msg: &str) {
    let color = if ok {
        Color32::from_rgb(92, 190, 130)
    } else {
        theme::RED
    };
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(if ok { "✓" } else { "✕" })
                .color(color)
                .strong(),
        );
        ui.label(RichText::new(msg).color(color).size(12.5));
    });
}

fn badge_page(state: &mut State, backend: &Backend, ui: &mut Ui) {
    if state.badge_games.is_empty() && !state.badge_games_loading && !state.badge_games_auto {
        state.badge_games_auto = true;
        state.load_badge_games(backend);
    }

    crate::ui::pages::settings_section(
        ui,
        tr!("joker-badge-section"),
        None,
        Some(tr!("joker-badge-description")),
        |ui| {
            egui::Grid::new("joker-badge-goals")
                .num_columns(2)
                .spacing([18.0, 10.0])
                .show(ui, |ui| {
                    ui.label(RichText::new(tr!("joker-time-milestone")).color(theme::text()));
                    egui::ComboBox::from_id_salt("joker-badge-time")
                        .width(240.0)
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
                    ui.end_row();
                    ui.label(RichText::new(tr!("joker-game-milestone")).color(theme::text()));
                    egui::ComboBox::from_id_salt("joker-badge-count")
                        .width(240.0)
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
                    ui.end_row();
                });
            if let (Some(time), Some(game)) = (
                badge::find_time(&state.badge_time_key),
                badge::find_games(&state.badge_game_key),
            ) {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(tr!(
                        "joker-hours-per-game",
                        hours = format!("{:.2}", time.hours as f64 / game.games as f64)
                    ))
                    .color(theme::text_dim())
                    .size(12.5),
                );
            }
        },
    );

    ui.add_space(12.0);
    crate::ui::pages::settings_section(ui, tr!("joker-badge-cookie-section"), None, None, |ui| {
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
                        .desired_width(300.0),
                );
            },
        );
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let save = ui
                .add_enabled_ui(!state.cookie.trim().is_empty(), |ui| {
                    widgets::pill(ui, tr!("joker-save-cookie"), Some(icon::CHECK), true)
                })
                .inner;
            if save.clicked() {
                state.badge_result = Some(match state.save_cookie() {
                    Ok(()) => (true, tr!("joker-cookie-saved").to_owned()),
                    Err(err) => (false, err),
                });
            }
            let delete = widgets::pill(ui, tr!("joker-delete-cookie"), Some(icon::TRASH_2), false);
            if delete.clicked() {
                state.badge_result = Some(match state.delete_cookie() {
                    Ok(()) => (true, tr!("joker-cookie-deleted").to_owned()),
                    Err(err) => (false, err),
                });
            }
        });
    });

    ui.add_space(12.0);
    crate::ui::pages::settings_section(ui, tr!("joker-badge-games-section"), None, None, |ui| {
        let (Some(_), Some(game)) = (
            badge::find_time(&state.badge_time_key),
            badge::find_games(&state.badge_game_key),
        ) else {
            return;
        };
        let needed = game.games as usize;
        let have = state.badge_games.len();
        if have == 0 {
            if state.badge_games_loading {
                empty_state(ui, tr!("joker-badge-games-loading"), true);
            } else {
                empty_state(ui, tr!("joker-badge-games-unavailable"), false);
                ui.add_space(8.0);
                if widgets::pill(ui, tr!("joker-retry"), Some(icon::HISTORY), false).clicked() {
                    state.load_badge_games(backend);
                }
            }
        } else if have < needed {
            ui.label(
                RichText::new(tr!(
                    "joker-badge-games-too-few",
                    have = have,
                    needed = needed
                ))
                .color(theme::RED)
                .size(12.5),
            );
        } else {
            ui.label(
                RichText::new(tr!("joker-badge-auto-games", count = needed))
                    .color(theme::text_dim())
                    .size(12.5),
            );
        }
        let ready = state.user.is_some()
            && !state.cookie.trim().is_empty()
            && have >= needed
            && !state.badge_running;
        ui.add_space(8.0);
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
                    state.badge_selected = state
                        .badge_games
                        .iter()
                        .take(needed)
                        .map(|g| g.id.clone())
                        .collect();
                    state.start_badge(backend);
                }
            }
            if !ready && !state.badge_running && have >= needed {
                ui.label(
                    RichText::new(tr!("joker-badge-locked"))
                        .color(theme::text_dim())
                        .size(12.0),
                );
            }
        });
        if state.badge_running || state.badge_progress.2 > 0 {
            let (done, failed, total) = state.badge_progress;
            ui.add_space(6.0);
            ui.add(
                egui::ProgressBar::new(if total > 0 {
                    done as f32 / total as f32
                } else {
                    0.0
                })
                .desired_height(10.0)
                .text(tr!(
                    "joker-progress-count",
                    done = done,
                    total = total,
                    failed = failed
                )),
            );
            if !state.badge_desc.is_empty() {
                ui.label(
                    RichText::new(&state.badge_desc)
                        .color(theme::text_dim())
                        .size(12.0),
                );
            }
        }
        if let Some((ok, msg)) = &state.badge_result {
            result_line(ui, *ok, msg);
        }
    });
}

fn hype_page(state: &mut State, backend: &Backend, ui: &mut Ui) {
    crate::ui::pages::settings_section(
        ui,
        tr!("joker-hype-section"),
        None,
        Some(tr!("joker-hype-description")),
        |ui| {
            ui.add_enabled_ui(!state.hype_running, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(14.0, 14.0);
                    for (key, label, color) in [
                        (
                            "bravery",
                            tr!("joker-house-bravery"),
                            Color32::from_rgb(156, 132, 239),
                        ),
                        (
                            "brilliance",
                            tr!("joker-house-brilliance"),
                            Color32::from_rgb(244, 123, 103),
                        ),
                        (
                            "balance",
                            tr!("joker-house-balance"),
                            Color32::from_rgb(69, 221, 192),
                        ),
                    ] {
                        let texture = house_texture(ui.ctx(), key);
                        if house_card(ui, texture.as_ref(), label, color, state.hype_house == key)
                            .clicked()
                        {
                            state.hype_house = key.to_owned();
                        }
                    }
                });
                ui.add_space(10.0);
                if widgets::pill(
                    ui,
                    tr!("joker-house-leave"),
                    Some(icon::X),
                    state.hype_house == "leave",
                )
                .clicked()
                {
                    state.hype_house = "leave".to_owned();
                }
            });
            ui.add_space(12.0);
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
                result_line(ui, *ok, msg);
            }
        },
    );
}

fn house_texture(ctx: &egui::Context, key: &str) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique(("joker-house-texture", key));
    if let Some(texture) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(texture);
    }
    let bytes: &[u8] = match key {
        "bravery" => include_bytes!("../../assets/hypesquad/bravery.png"),
        "brilliance" => include_bytes!("../../assets/hypesquad/brilliance.png"),
        "balance" => include_bytes!("../../assets/hypesquad/balance.png"),
        _ => return None,
    };
    let image = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    let texture = ctx.load_texture(
        format!("hypesquad-{key}"),
        egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    Some(texture)
}

fn house_card(
    ui: &mut Ui,
    texture: Option<&egui::TextureHandle>,
    label: &str,
    color: Color32,
    selected: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(170.0, 168.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let enabled = ui.is_enabled();
    let hover = if response.hovered() && enabled {
        0.05
    } else {
        0.0
    };
    let fill = if selected {
        color.gamma_multiply(0.16)
    } else {
        theme::glass(0.05 + hover)
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 14.0, fill);
    if selected {
        painter.rect_stroke(
            rect,
            14.0,
            egui::Stroke::new(2.0, color),
            egui::StrokeKind::Inside,
        );
    }
    let tint = if enabled || selected {
        Color32::WHITE
    } else {
        Color32::from_white_alpha(120)
    };
    let dim = if selected || response.hovered() {
        1.0
    } else {
        0.82
    };
    if let Some(texture) = texture {
        let image = egui::Rect::from_center_size(
            egui::pos2(rect.center().x, rect.top() + 72.0),
            egui::vec2(96.0, 96.0),
        );
        painter.image(
            texture.id(),
            image,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            tint.gamma_multiply(dim),
        );
    } else {
        painter.circle_filled(egui::pos2(rect.center().x, rect.top() + 72.0), 34.0, color);
    }
    painter.text(
        egui::pos2(rect.center().x, rect.bottom() - 26.0),
        egui::Align2::CENTER_CENTER,
        label,
        theme::semibold(15.0),
        if enabled {
            theme::text()
        } else {
            theme::text_faint()
        },
    );
    response
}

fn log_section(state: &mut State, ui: &mut Ui) {
    let title = format!("{} ({})", tr!("joker-log-title"), state.log.len());
    egui::CollapsingHeader::new(
        RichText::new(title)
            .strong()
            .size(14.0)
            .color(theme::text()),
    )
    .id_salt("joker-log")
    .default_open(false)
    .show(ui, |ui| {
        if state.log.is_empty() {
            ui.label(RichText::new(tr!("joker-log-empty")).color(theme::text_dim()));
            return;
        }
        if widgets::pill(ui, tr!("joker-log-clear"), Some(icon::TRASH_2), false).clicked() {
            state.log.clear();
        }
        ui.add_space(6.0);
        egui::ScrollArea::vertical()
            .max_height(200.0)
            .show(ui, |ui| {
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
