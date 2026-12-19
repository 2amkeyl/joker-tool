use egui::{Color32, RichText, Ui};

use crate::backend::Backend;
use crate::theme::{self, icon};
use crate::ui::widgets;

use super::{FeatureTab, State, badge};

pub fn page(state: &mut State, backend: &Backend, ui: &mut Ui) {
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
    ui.heading(tr!("joker-tools-title"));
    ui.add_space(2.0);
    ui.label(
        RichText::new(tr!("joker-tools-subtitle"))
            .color(theme::text_dim())
            .size(12.5),
    );
    ui.add_space(12.0);
    account_card(state, backend, ui);
    ui.add_space(10.0);
    warning(ui);
    ui.add_space(14.0);
    feature_tabs(state, ui);
    ui.add_space(12.0);
    match state.feature_tab {
        FeatureTab::Quest => quest_page(state, backend, ui),
        FeatureTab::Badge => badge_page(state, backend, ui),
        FeatureTab::HypeSquad => hype_page(state, backend, ui),
    }
    ui.add_space(16.0);
    log_section(state, ui);
    ui.add_space(24.0);
}

fn feature_tabs(state: &mut State, ui: &mut Ui) {
    ui.add_space(2.0);
    feature_tab_buttons(state, ui);
}

fn feature_tab_buttons(state: &mut State, ui: &mut Ui) {
    let gap = 8.0;
    let width = ((ui.available_width() - gap * 2.0) / 3.0).max(120.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(gap, 8.0);
        for (tab, label, glyph, color) in [
            (
                FeatureTab::Quest,
                tr!("joker-quest-title"),
                icon::LIST_VIDEO,
                theme::RED,
            ),
            (
                FeatureTab::Badge,
                tr!("joker-badge-title"),
                icon::CROWN,
                Color32::from_rgb(244, 190, 88),
            ),
            (
                FeatureTab::HypeSquad,
                tr!("joker-hype-title"),
                icon::USERS,
                Color32::from_rgb(160, 137, 245),
            ),
        ] {
            let selected = state.feature_tab == tab;
            if feature_tab_card(ui, width, label, glyph, color, selected).clicked() {
                state.feature_tab = tab;
            }
        }
    });
}

fn feature_tab_card(
    ui: &mut Ui,
    width: f32,
    label: &str,
    glyph: char,
    accent: Color32,
    selected: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 72.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hover = if response.hovered() { 0.035 } else { 0.0 };
    let fill = if selected {
        theme::lerp_color(theme::glass(0.10), accent.gamma_multiply(0.18), 0.24)
    } else {
        theme::glass(0.045 + hover)
    };
    let stroke = if selected {
        egui::Stroke::new(1.4, accent.gamma_multiply(0.72))
    } else {
        egui::Stroke::new(1.0, theme::glass(0.08 + hover))
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 14.0, fill);
    painter.rect_stroke(rect, 14.0, stroke, egui::StrokeKind::Inside);

    let icon_rect =
        egui::Rect::from_min_size(rect.min + egui::vec2(12.0, 12.0), egui::vec2(48.0, 48.0));
    painter.rect_filled(
        icon_rect,
        13.0,
        accent.gamma_multiply(if selected { 0.22 } else { 0.13 }),
    );
    widgets::icon_at(
        ui,
        icon_rect.center(),
        glyph,
        23.0,
        if selected { accent } else { theme::text_dim() },
    );
    painter.text(
        egui::pos2(icon_rect.right() + 11.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        theme::semibold(14.0),
        if selected {
            theme::text()
        } else {
            theme::text_dim()
        },
    );
    if selected {
        painter.circle_filled(
            egui::pos2(rect.right() - 13.0, rect.top() + 13.0),
            3.0,
            accent,
        );
    }
    response
}

fn feature_panel(
    ui: &mut Ui,
    glyph: char,
    title: &str,
    description: &str,
    accent: Color32,
    body: impl FnOnce(&mut Ui),
) {
    egui::Frame::new()
        .fill(theme::glass_panel(0.06))
        .stroke(egui::Stroke::new(1.0, theme::glass_panel(0.08)))
        .corner_radius(18.0)
        .inner_margin(egui::Margin::same(18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (icon_rect, _) =
                    ui.allocate_exact_size(egui::vec2(48.0, 48.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(icon_rect, 14.0, accent.gamma_multiply(0.16));
                widgets::icon_at(ui, icon_rect.center(), glyph, 24.0, accent);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(title)
                            .strong()
                            .size(17.0)
                            .color(theme::text()),
                    );
                    widgets::note(ui, description, theme::regular(12.5), theme::text_dim());
                });
            });
            ui.add_space(14.0);
            let (rule, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
            ui.painter().rect_filled(rule, 1.0, theme::glass(0.10));
            ui.add_space(12.0);
            body(ui);
        });
}

fn avatar_url(user: &super::quest::UserInfo) -> String {
    if let Some(hash) = &user.avatar {
        format!(
            "https://cdn.discordapp.com/avatars/{}/{}.png?size=96",
            user.id, hash
        )
    } else {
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
    feature_panel(
        ui,
        icon::LIST_VIDEO,
        tr!("joker-quest-section"),
        tr!("joker-quest-description"),
        theme::RED,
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
                                task = task_label(kind),
                                done = format!("{done:.0}"),
                                needed = format!("{needed:.0}")
                            ))
                            .color(theme::text_dim())
                            .size(12.0),
                        );
                        ui.add_space(4.0);
                        progress_bar(ui, (done / needed.max(1.0)) as f32, 10.0, true);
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
                                .size(14.5),
                        )
                        .truncate(),
                    );
                    task_chip(ui, &quest.task_type);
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
                            format!(
                                "{} / {}",
                                clock(quest.done as u64),
                                clock(quest.needed as u64)
                            ),
                            theme::text_dim(),
                        )
                    };
                    ui.label(RichText::new(text).color(color).size(12.0));
                });
            });
            if quest.selectable() {
                ui.add_space(6.0);
                let fraction = if in_progress {
                    (quest.done / needed).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                };
                progress_bar(ui, fraction, 8.0, true);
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

fn clock(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn task_label(task: &str) -> String {
    let key = match task {
        "WATCH_VIDEO" => Some(tr!("joker-task-watch-video")),
        "WATCH_VIDEO_ON_MOBILE" => Some(tr!("joker-task-watch-video-mobile")),
        "PLAY_ON_DESKTOP" => Some(tr!("joker-task-play-desktop")),
        "PLAY_ON_XBOX" => Some(tr!("joker-task-play-xbox")),
        "PLAY_ON_PLAYSTATION" => Some(tr!("joker-task-play-playstation")),
        "STREAM_ON_DESKTOP" => Some(tr!("joker-task-stream-desktop")),
        "PLAY_ACTIVITY" => Some(tr!("joker-task-activity")),
        _ => None,
    };
    key.map_or_else(
        || task.replace('_', " ").to_lowercase(),
        std::borrow::ToOwned::to_owned,
    )
}

fn task_chip(ui: &mut Ui, task: &str) {
    egui::Frame::new()
        .fill(theme::glass(0.08))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(
                RichText::new(task_label(task))
                    .size(11.0)
                    .color(theme::text_dim()),
            );
        });
}

fn progress_bar(ui: &mut Ui, fraction: f32, height: f32, percent: bool) {
    let fraction = fraction.clamp(0.0, 1.0);
    let label_width = if percent { 44.0 } else { 0.0 };
    ui.horizontal(|ui| {
        let width = (ui.available_width() - label_width).max(40.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        let radius = height / 2.0;
        let painter = ui.painter();
        painter.rect_filled(rect, radius, theme::glass(0.12));
        if fraction > 0.0 {
            let fill = egui::Rect::from_min_size(
                rect.min,
                egui::vec2((rect.width() * fraction).max(height), height),
            );
            let (start, end) = (
                Color32::from_rgb(190, 28, 52),
                Color32::from_rgb(255, 120, 96),
            );
            painter.circle_filled(
                egui::pos2(fill.left() + radius, fill.center().y),
                radius,
                start,
            );
            painter.circle_filled(
                egui::pos2(fill.right() - radius, fill.center().y),
                radius,
                end,
            );
            let (inner_left, inner_right) = (fill.left() + radius, fill.right() - radius);
            if inner_right > inner_left {
                let mut mesh = egui::Mesh::default();
                let steps = 24;
                for i in 0..steps {
                    let (t0, t1) = (i as f32 / steps as f32, (i + 1) as f32 / steps as f32);
                    let (x0, x1) = (
                        inner_left + (inner_right - inner_left) * t0,
                        inner_left + (inner_right - inner_left) * t1,
                    );
                    let (c0, c1) = (start.lerp_to_gamma(end, t0), start.lerp_to_gamma(end, t1));
                    let base = mesh.vertices.len() as u32;
                    for (x, y, c) in [
                        (x0, fill.top(), c0),
                        (x1, fill.top(), c1),
                        (x1, fill.bottom(), c1),
                        (x0, fill.bottom(), c0),
                    ] {
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: egui::pos2(x, y),
                            uv: egui::epaint::WHITE_UV,
                            color: c,
                        });
                    }
                    mesh.indices.extend_from_slice(&[
                        base,
                        base + 1,
                        base + 2,
                        base,
                        base + 2,
                        base + 3,
                    ]);
                }
                painter.add(egui::Shape::mesh(mesh));
            }
        }
        if percent {
            ui.label(
                RichText::new(format!("{:.0}%", fraction * 100.0))
                    .size(11.5)
                    .strong()
                    .color(if fraction >= 1.0 {
                        Color32::from_rgb(92, 190, 130)
                    } else {
                        theme::text()
                    }),
            );
        }
    });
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

    feature_panel(
        ui,
        icon::CROWN,
        tr!("joker-badge-section"),
        tr!("joker-badge-description"),
        Color32::from_rgb(244, 190, 88),
        |ui| {
            ui.columns(2, |columns| {
                egui::Frame::new()
                    .fill(theme::glass(0.045))
                    .stroke(egui::Stroke::new(1.0, theme::glass(0.07)))
                    .corner_radius(12.0)
                    .inner_margin(egui::Margin::same(12))
                    .show(&mut columns[0], |ui| {
                        ui.label(
                            RichText::new(tr!("joker-time-milestone"))
                                .strong()
                                .size(12.5)
                                .color(theme::text_dim()),
                        );
                        ui.add_space(6.0);
                        egui::ComboBox::from_id_salt("joker-badge-time")
                            .width(ui.available_width())
                            .selected_text(badge::find_time(&state.badge_time_key).map_or_default(
                                |m| format!("{} · {}h", time_milestone_name(m.key), m.hours),
                            ))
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
                egui::Frame::new()
                    .fill(theme::glass(0.045))
                    .stroke(egui::Stroke::new(1.0, theme::glass(0.07)))
                    .corner_radius(12.0)
                    .inner_margin(egui::Margin::same(12))
                    .show(&mut columns[1], |ui| {
                        ui.label(
                            RichText::new(tr!("joker-game-milestone"))
                                .strong()
                                .size(12.5)
                                .color(theme::text_dim()),
                        );
                        ui.add_space(6.0);
                        egui::ComboBox::from_id_salt("joker-badge-count")
                            .width(ui.available_width())
                            .selected_text(badge::find_games(&state.badge_game_key).map_or_default(
                                |m| format!("{} · {}", game_milestone_name(m.key), m.games),
                            ))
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
            });
            if let (Some(time), Some(game)) = (
                badge::find_time(&state.badge_time_key),
                badge::find_games(&state.badge_game_key),
            ) {
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let (icon_rect, _) =
                        ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                    widgets::icon_at(
                        ui,
                        icon_rect.center(),
                        icon::CROWN,
                        15.0,
                        Color32::from_rgb(244, 190, 88),
                    );
                    ui.label(
                        RichText::new(tr!(
                            "joker-hours-per-game",
                            hours = format!("{:.2}", time.hours as f64 / game.games as f64)
                        ))
                        .color(theme::text_dim())
                        .size(12.5),
                    );
                });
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
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr!("joker-game-milestone"))
                    .color(theme::text_dim())
                    .size(12.0),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{have} / {needed}"))
                        .strong()
                        .size(12.5)
                        .color(if have >= needed {
                            Color32::from_rgb(92, 190, 130)
                        } else {
                            Color32::from_rgb(244, 190, 88)
                        }),
                );
            });
        });
        ui.add(
            egui::ProgressBar::new(if needed > 0 {
                (have as f32 / needed as f32).clamp(0.0, 1.0)
            } else {
                0.0
            })
            .desired_height(7.0),
        );
        ui.add_space(8.0);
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
    feature_panel(
        ui,
        icon::USERS,
        tr!("joker-hype-section"),
        tr!("joker-hype-description"),
        Color32::from_rgb(160, 137, 245),
        |ui| {
            let houses = [
                (
                    "bravery",
                    tr!("joker-house-bravery"),
                    tr!("joker-house-bravery-desc"),
                    Color32::from_rgb(156, 132, 239),
                ),
                (
                    "brilliance",
                    tr!("joker-house-brilliance"),
                    tr!("joker-house-brilliance-desc"),
                    Color32::from_rgb(244, 123, 103),
                ),
                (
                    "balance",
                    tr!("joker-house-balance"),
                    tr!("joker-house-balance-desc"),
                    Color32::from_rgb(69, 221, 192),
                ),
            ];
            let gap = 12.0;
            let card_width = ((ui.available_width() - gap * 2.0) / 3.0).clamp(150.0, 380.0);
            ui.add_enabled_ui(!state.hype_running, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
                    for (key, label, description, color) in houses {
                        let texture = house_texture(ui.ctx(), key);
                        if house_card(
                            ui,
                            texture.as_ref(),
                            label,
                            description,
                            color,
                            state.hype_house == key,
                            card_width,
                        )
                        .clicked()
                        {
                            state.hype_house = key.to_owned();
                        }
                    }
                });
            });
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!state.hype_running, |ui| {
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
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ready = state.hype_running || state.user.is_some();
                    let apply = ui
                        .add_enabled_ui(ready, |ui| {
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
                    if apply.clicked() && ready {
                        if state.hype_running {
                            state.stop_hype();
                        } else {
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
    description: &str,
    color: Color32,
    selected: bool,
    width: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 222.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let enabled = ui.is_enabled();
    let lift = ui.ctx().animate_bool_with_time(
        response.id.with("lift"),
        response.hovered() && enabled,
        0.14,
    );
    let rect = rect.translate(egui::vec2(0.0, -3.0 * lift));
    let painter = ui.painter();

    let base = theme::glass(0.05);
    let tint = color.gamma_multiply(if selected { 0.26 } else { 0.10 + 0.05 * lift });
    painter.rect_filled(rect, 18.0, theme::lerp_color(base, tint, 0.55));
    let glow_center = egui::pos2(rect.center().x, rect.top() + 94.0);
    painter.circle_filled(
        glow_center,
        74.0 + 6.0 * lift,
        color.gamma_multiply(if selected { 0.20 } else { 0.10 }),
    );
    painter.circle_filled(
        glow_center,
        50.0 + 4.0 * lift,
        color.gamma_multiply(if selected { 0.18 } else { 0.09 }),
    );
    painter.rect_stroke(
        rect,
        18.0,
        egui::Stroke::new(
            if selected { 2.0 } else { 1.0 },
            if selected {
                color
            } else {
                theme::glass(0.10 + 0.06 * lift)
            },
        ),
        egui::StrokeKind::Inside,
    );

    let dim = if enabled || selected { 1.0 } else { 0.5 };
    let image_size = (width * 0.42).clamp(84.0, 118.0) * (1.0 + 0.05 * lift);
    if let Some(texture) = texture {
        painter.image(
            texture.id(),
            egui::Rect::from_center_size(glow_center, egui::vec2(image_size, image_size)),
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE.gamma_multiply(dim),
        );
    } else {
        painter.circle_filled(glow_center, image_size * 0.4, color);
    }

    painter.text(
        egui::pos2(rect.center().x, rect.bottom() - 62.0),
        egui::Align2::CENTER_CENTER,
        label,
        theme::semibold(17.0),
        if selected { color } else { theme::text() },
    );
    let galley = painter.layout(
        description.to_owned(),
        theme::regular(12.0),
        theme::text_dim(),
        width - 28.0,
    );
    painter.galley(
        egui::pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.bottom() - 46.0,
        ),
        galley,
        theme::text_dim(),
    );
    if selected {
        let badge = egui::pos2(rect.right() - 20.0, rect.top() + 20.0);
        painter.circle_filled(badge, 11.0, color);
        painter.text(
            badge,
            egui::Align2::CENTER_CENTER,
            "✓",
            theme::semibold(13.0),
            Color32::WHITE,
        );
    }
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
