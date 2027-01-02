use chrono::{DateTime, Utc};
use egui::{Align, Align2, Color32, Layout, RichText, Sense, Stroke, vec2};
use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::backend::Backend;
use crate::theme::{self, icon};
use crate::ui::widgets;

use super::{
    AssetKind, FetchError, Guide, State, TftLibrary, Unit, champion_icon_url, item_icon_url,
    value_api_name,
};

const TIERS: [&str; 5] = ["S", "A", "B", "C", "X"];
const TIERLIST_ID: &str = "tft-comps-tierlist";
const HEX_RADIUS: f32 = 44.0;
const HEX_GAP: f32 = 9.0;
const TIER_BADGE_WIDTH: f32 = 92.0;
const COLLAPSED_BASE: f32 = 86.0;
const STRIP_ICON: f32 = 52.0;
const STRIP_GAP: f32 = 6.0;
const CARD_GAP: f32 = 10.0;
const CONTENT_X_ID: &str = "tft-comps-content-x";
const SCROLL_TOP_ID: &str = "tft-comps-scroll-top";
const STICKY_AFTER: f32 = 260.0;
const SELECTED_GUIDE_ID: &str = "tft-comps-selected-guide";
const SEARCH_FILTER_ID: &str = "tft-comps-search";
const FAVORITES_FILTER_ID: &str = "tft-comps-favorites-only";
const DIFFICULTY_FILTER_ID: &str = "tft-comps-difficulty-filter";
const STYLE_FILTER_ID: &str = "tft-comps-style-filter";
const TRAIT_FILTER_ID: &str = "tft-comps-trait-filter";

pub fn page(state: &State, backend: &Backend, ui: &mut egui::Ui) {
    state.ensure_loaded(backend);
    let view = state.view();

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.heading(crate::tr!("tft-comps-title"));
        if view.loading {
            ui.add_space(4.0);
            ui.spinner();
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_enabled_ui(!view.loading, |ui| {
                if widgets::pill(
                    ui,
                    crate::tr!("tft-comps-reload"),
                    Some(icon::HISTORY),
                    false,
                )
                .clicked()
                {
                    state.reload(backend);
                }
            });
        });
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        if let Some(patch) = view.patch.as_deref() {
            let label = crate::tr!("tft-comps-source-patch", patch = patch);
            ui.label(RichText::new(label).size(12.0).color(theme::text_dim()));
        }
        if let Some(snapshot) = view.snapshot.as_deref()
            && let Some(updated) = latest_update_label(&snapshot.guides)
        {
            ui.label(
                RichText::new(crate::tr!("tft-comps-latest-update", when = updated))
                    .size(11.5)
                    .color(theme::text_faint()),
            );
        }
    });
    ui.add_space(10.0);

    if let Some(error) = &view.error {
        if view.snapshot.is_some() {
            stale_warning(ui, error);
            ui.add_space(10.0);
        } else if !view.loading {
            error_panel(ui, error, state, backend);
            ui.add_space(12.0);
        }
    }

    let Some(snapshot) = view.snapshot.as_deref() else {
        if view.loading || view.error.is_none() {
            loading_panel(ui);
        }
        ui.add_space(12.0);
        return;
    };

    let ctx = ui.ctx().clone();
    let column = (ui.max_rect().left(), ui.available_width());
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique(CONTENT_X_ID), column));
    let mut query = ctx
        .data(|data| data.get_temp::<String>(egui::Id::unique(SEARCH_FILTER_ID)))
        .unwrap_or_default();
    let favorite_count = snapshot
        .guides
        .iter()
        .filter(|guide| state.is_favorite(&super::guide_key(guide)))
        .count();
    let mut favorites_only = ctx
        .data(|data| data.get_temp::<bool>(egui::Id::unique(FAVORITES_FILTER_ID)))
        .unwrap_or(false);

    let favorites_label = format!("★ {} · {favorite_count}", crate::tr!("tft-comps-favorites"));
    let difficulties = available_difficulties(snapshot);
    let styles = available_styles(snapshot);
    let traits = available_traits(snapshot);
    let mut selected_difficulty = ctx
        .data(|data| data.get_temp::<Option<String>>(egui::Id::unique(DIFFICULTY_FILTER_ID)))
        .unwrap_or(None);
    let mut selected_style = ctx
        .data(|data| data.get_temp::<Option<String>>(egui::Id::unique(STYLE_FILTER_ID)))
        .unwrap_or(None);
    let mut selected_trait = ctx
        .data(|data| data.get_temp::<Option<String>>(egui::Id::unique(TRAIT_FILTER_ID)))
        .unwrap_or(None);
    if selected_difficulty
        .as_ref()
        .is_some_and(|selected| !difficulties.contains(selected))
    {
        selected_difficulty = None;
    }
    if selected_style
        .as_ref()
        .is_some_and(|selected| !styles.contains(selected))
    {
        selected_style = None;
    }
    if selected_trait
        .as_ref()
        .is_some_and(|selected| !traits.iter().any(|(key, _)| key == selected))
    {
        selected_trait = None;
    }
    let mut tierlist = ctx
        .data(|data| data.get_temp::<bool>(egui::Id::unique(TIERLIST_ID)))
        .unwrap_or(true);

    let combo_width = 132.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let favorites_width = ui.fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(
                    favorites_label.clone(),
                    theme::semibold(14.0),
                    Color32::PLACEHOLDER,
                )
                .size()
                .x
        }) + 36.0;
        let used = (combo_width + 8.0) * 3.0 + 84.0 + favorites_width + 16.0;
        let search_width = (ui.available_width() - used).max(150.0);
        ui.add_sized(
            vec2(search_width, 38.0),
            egui::TextEdit::singleline(&mut query)
                .hint_text(crate::tr!("tft-comps-search-hint"))
                .align(Align2::LEFT_CENTER),
        );
        compact_combo(
            ui,
            "tft-difficulty-combo",
            crate::tr!("tft-comps-filter-difficulty"),
            crate::tr!("tft-comps-filter-all"),
            &mut selected_difficulty,
            &difficulties
                .iter()
                .map(|value| (value.clone(), difficulty_label(value)))
                .collect::<Vec<_>>(),
            combo_width,
        );
        compact_combo(
            ui,
            "tft-style-combo",
            crate::tr!("tft-comps-filter-style"),
            crate::tr!("tft-comps-filter-all"),
            &mut selected_style,
            &styles
                .iter()
                .map(|value| (value.clone(), style_category_label(value)))
                .collect::<Vec<_>>(),
            combo_width,
        );
        compact_combo(
            ui,
            "tft-trait-combo",
            crate::tr!("tft-comps-filter-trait"),
            crate::tr!("tft-comps-filter-all"),
            &mut selected_trait,
            &traits,
            combo_width,
        );
        view_toggle(ui, &mut tierlist);
        if widgets::pill(ui, &favorites_label, None, favorites_only).clicked() {
            favorites_only = !favorites_only;
        }
    });
    ctx.data_mut(|data| {
        data.insert_temp(egui::Id::unique(SEARCH_FILTER_ID), query.clone());
        data.insert_temp(egui::Id::unique(FAVORITES_FILTER_ID), favorites_only);
        data.insert_temp(egui::Id::unique(TIERLIST_ID), tierlist);
    });
    let advanced_active =
        selected_difficulty.is_some() || selected_style.is_some() || selected_trait.is_some();

    let filtered: Vec<&Guide> = snapshot
        .guides
        .iter()
        .filter(|guide| {
            guide_matches_filters(
                guide,
                snapshot,
                state,
                favorites_only,
                selected_difficulty.as_deref(),
                selected_style.as_deref(),
                selected_trait.as_deref(),
                &query,
            )
        })
        .collect();

    let filtering = favorites_only || advanced_active || !query.trim().is_empty();
    let mut clear_filters = false;
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(crate::tr!(
                "tft-comps-results",
                shown = filtered.len(),
                total = snapshot.guides.len()
            ))
            .size(12.0)
            .color(theme::text_dim()),
        );
        if filtering
            && widgets::pill(ui, crate::tr!("tft-comps-clear-filters"), None, false).clicked()
        {
            clear_filters = true;
        }
    });
    if clear_filters {
        selected_difficulty = None;
        selected_style = None;
        selected_trait = None;
        ctx.data_mut(|data| {
            data.insert_temp(egui::Id::unique(SEARCH_FILTER_ID), String::new());
            data.insert_temp(egui::Id::unique(FAVORITES_FILTER_ID), false);
        });
        ctx.request_repaint();
    }
    ctx.data_mut(|data| {
        data.insert_temp(
            egui::Id::unique(DIFFICULTY_FILTER_ID),
            selected_difficulty.clone(),
        );
        data.insert_temp(egui::Id::unique(STYLE_FILTER_ID), selected_style.clone());
        data.insert_temp(egui::Id::unique(TRAIT_FILTER_ID), selected_trait.clone());
    });
    ui.add_space(8.0);

    if filtered.is_empty() {
        egui::Frame::new()
            .fill(theme::glass(0.035))
            .corner_radius(10.0)
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(crate::tr!("tft-comps-search-empty"))
                        .color(theme::text_faint())
                        .size(12.5),
                );
            });
    } else {
        for tier in TIERS {
            let has_guides = filtered.iter().any(|guide| {
                guide
                    .tier
                    .as_deref()
                    .is_some_and(|value| value.eq_ignore_ascii_case(tier))
            });
            if !has_guides {
                continue;
            }
            if tierlist {
                tier_row(ui, snapshot, state, tier, &filtered);
                ui.add_space(8.0);
            } else {
                tier_section(ui, snapshot, state, tier, &filtered);
                ui.add_space(12.0);
            }
        }
    }

    ui.add_space(4.0);
    show_selected_guide(ui.ctx(), snapshot, state);
}

fn strip_units<'a>(snapshot: &TftLibrary, guide: &'a Guide) -> Vec<(&'a str, u8)> {
    guide
        .final_comp
        .iter()
        .filter_map(|unit| Some((unit.api_name.as_deref()?, unit.stars.clamp(1, 3))))
        .filter(|(api_name, _)| {
            snapshot
                .champion(api_name)
                .and_then(|record| record.get("cost"))
                .and_then(serde_json::Value::as_u64)
                != Some(0)
        })
        .collect()
}

fn collapsed_height(snapshot: &TftLibrary, card_width: f32, guide: &Guide) -> f32 {
    let inner = (card_width - 24.0).max(STRIP_ICON);
    let per_row = (((inner + STRIP_GAP) / (STRIP_ICON + STRIP_GAP)).floor() as usize).max(1);
    let units = strip_units(snapshot, guide).len().max(1);
    let rows = units.div_ceil(per_row);
    COLLAPSED_BASE + rows as f32 * STRIP_ICON + (rows - 1) as f32 * STRIP_GAP
}

pub fn take_scroll_top(ctx: &egui::Context) -> bool {
    ctx.data_mut(|data| {
        let id = egui::Id::unique(SCROLL_TOP_ID);
        let was = data.get_temp::<bool>(id).unwrap_or(false);
        if was {
            data.insert_temp(id, false);
        }
        was
    })
}

pub fn overlay(ctx: &egui::Context, viewport: egui::Rect, top: f32, bottom: f32, offset: f32) {
    if offset < STICKY_AFTER
        || ctx
            .data(|data| data.get_temp::<String>(egui::Id::unique(SELECTED_GUIDE_ID)))
            .is_some()
    {
        return;
    }
    let (left, width) = ctx
        .data(|data| data.get_temp::<(f32, f32)>(egui::Id::unique(CONTENT_X_ID)))
        .unwrap_or((viewport.left() + 24.0, viewport.width() - 48.0));
    let width = width.max(200.0);

    let mut query = ctx
        .data(|data| data.get_temp::<String>(egui::Id::unique(SEARCH_FILTER_ID)))
        .unwrap_or_default();
    let before = query.clone();
    egui::Area::new(egui::Id::unique("tft-sticky-search"))
        .order(egui::Order::Foreground)
        .fixed_pos(egui::pos2(left, viewport.top() + top + 4.0))
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(width, 38.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 19.0, theme::bg());
            ui.painter().rect_filled(rect, 19.0, theme::glass(0.09));
            widgets::icon_at(
                ui,
                egui::pos2(rect.left() + 18.0, rect.center().y),
                icon::SEARCH,
                15.0,
                theme::text_dim(),
            );
            let inner = egui::Rect::from_min_max(
                egui::pos2(rect.left() + 34.0, rect.top() + 3.0),
                egui::pos2(rect.right() - 14.0, rect.bottom() - 3.0),
            );
            ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(inner)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            )
            .add(
                egui::TextEdit::singleline(&mut query)
                    .hint_text(
                        egui::RichText::new(crate::tr!("tft-comps-search-hint"))
                            .color(theme::text_faint()),
                    )
                    .font(theme::regular(14.0))
                    .frame(egui::Frame::NONE)
                    .align(Align2::LEFT_CENTER)
                    .desired_width(inner.width()),
            );
        });
    if query != before {
        ctx.data_mut(|data| data.insert_temp(egui::Id::unique(SEARCH_FILTER_ID), query));
        ctx.request_repaint();
    }

    egui::Area::new(egui::Id::unique("tft-scroll-top"))
        .order(egui::Order::Foreground)
        .fixed_pos(egui::pos2(
            viewport.right() - 72.0,
            viewport.bottom() - bottom - 64.0,
        ))
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(24, 24, 28, 238))
                .stroke(Stroke::new(1.0, theme::glass(0.2)))
                .corner_radius(24.0)
                .show(ui, |ui| {
                    if widgets::icon_button(
                        ui,
                        icon::CHEVRON_UP,
                        20.0,
                        crate::tr!("tft-comps-scroll-top"),
                        false,
                    )
                    .clicked()
                    {
                        ui.ctx().data_mut(|data| {
                            data.insert_temp(egui::Id::unique(SCROLL_TOP_ID), true)
                        });
                        ui.ctx().request_repaint();
                    }
                });
        });
}

fn compact_combo(
    ui: &mut egui::Ui,
    id: &'static str,
    title: &str,
    all_label: &str,
    selected: &mut Option<String>,
    options: &[(String, String)],
    width: f32,
) {
    let shown = selected
        .as_ref()
        .and_then(|value| options.iter().find(|(key, _)| key == value))
        .map_or(title, |(_, label)| label.as_str());
    let active = selected.is_some();
    ui.allocate_ui_with_layout(
        vec2(width, 38.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            if active {
                let visuals = ui.visuals_mut();
                visuals.widgets.inactive.weak_bg_fill = theme::RED.gamma_multiply(0.22);
                visuals.widgets.hovered.weak_bg_fill = theme::RED.gamma_multiply(0.30);
            }
            egui::ComboBox::from_id_salt(id)
                .selected_text(shown)
                .width(width - 8.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(selected, None, all_label);
                    for (value, option_label) in options {
                        ui.selectable_value(selected, Some(value.clone()), option_label.as_str());
                    }
                });
        },
    );
}

fn view_toggle(ui: &mut egui::Ui, tierlist: &mut bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(84.0, 38.0), Sense::hover());
    let half = vec2(rect.width() / 2.0, rect.height());
    let cells = [
        (egui::Rect::from_min_size(rect.min, half), true),
        (
            egui::Rect::from_min_size(rect.min + vec2(half.x, 0.0), half),
            false,
        ),
    ];
    ui.painter().rect_filled(rect, 19.0, theme::glass(0.07));
    for (cell, is_tierlist) in cells {
        let response = ui
            .interact(
                cell,
                ui.scope_id().with(("tft-view", is_tierlist)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if is_tierlist {
                crate::tr!("tft-comps-view-tierlist")
            } else {
                crate::tr!("tft-comps-view-cards")
            });
        let active = *tierlist == is_tierlist;
        if active {
            ui.painter()
                .rect_filled(cell.shrink(3.0), 16.0, theme::RED.gamma_multiply(0.85));
        }
        let color = if active {
            Color32::WHITE
        } else if response.hovered() {
            theme::text()
        } else {
            theme::text_dim()
        };
        let painter = ui.painter();
        let c = cell.center();
        if is_tierlist {
            for (dx, dy) in [(-4.5, -4.5), (4.5, -4.5), (-4.5, 4.5), (4.5, 4.5)] {
                painter.rect_filled(
                    egui::Rect::from_center_size(c + vec2(dx, dy), vec2(6.0, 6.0)),
                    1.5,
                    color,
                );
            }
        } else {
            for dy in [-5.5, 0.0, 5.5] {
                painter.rect_filled(
                    egui::Rect::from_center_size(c + vec2(0.0, dy), vec2(15.0, 3.2)),
                    1.6,
                    color,
                );
            }
        }
        if response.clicked() {
            *tierlist = is_tierlist;
        }
    }
}

const fn cost_color(cost: u64) -> Color32 {
    match cost {
        0 | 1 => Color32::from_rgb(150, 156, 166),
        2 => Color32::from_rgb(70, 196, 108),
        3 => Color32::from_rgb(64, 146, 245),
        4 => Color32::from_rgb(178, 98, 240),
        5 => Color32::from_rgb(246, 184, 48),
        _ => Color32::from_rgb(206, 232, 236),
    }
}

fn tier_block_color(tier: &str) -> Color32 {
    match tier.to_ascii_uppercase().as_str() {
        "S" => Color32::from_rgb(214, 64, 74),
        "A" => Color32::from_rgb(244, 124, 44),
        "B" => Color32::from_rgb(244, 204, 44),
        "C" => Color32::from_rgb(124, 220, 64),
        _ => Color32::from_rgb(52, 212, 224),
    }
}

fn hex_points(center: egui::Pos2, radius: f32) -> [egui::Pos2; 6] {
    std::array::from_fn(|i| {
        let angle = std::f32::consts::FRAC_PI_3 * i as f32 - std::f32::consts::FRAC_PI_2;
        center + vec2(angle.cos(), angle.sin()) * radius
    })
}

fn paint_hex_icon(ui: &egui::Ui, center: egui::Pos2, radius: f32, url: Option<&str>) {
    let painter = ui.painter();
    let points = hex_points(center, radius);
    painter.add(egui::Shape::convex_polygon(
        points.to_vec(),
        theme::glass(0.08),
        Stroke::NONE,
    ));
    let Some(url) = url else {
        return;
    };
    let side = radius * 2.0;
    let loaded = egui::Image::from_uri(url.to_owned()).load_for_size(ui.ctx(), vec2(side, side));
    if let Ok(egui::load::TexturePoll::Ready { texture }) = loaded {
        let mut mesh = egui::Mesh::with_texture(texture.id);
        let uv_of = |p: egui::Pos2| {
            egui::pos2(
                0.5 + (p.x - center.x) / side * 0.92,
                0.5 + (p.y - center.y) / side * 0.92,
            )
        };
        mesh.vertices.push(egui::epaint::Vertex {
            pos: center,
            uv: uv_of(center),
            color: Color32::WHITE,
        });
        for point in points {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: point,
                uv: uv_of(point),
                color: Color32::WHITE,
            });
        }
        for i in 0..6u32 {
            mesh.indices.extend_from_slice(&[0, 1 + i, 1 + (i + 1) % 6]);
        }
        painter.add(egui::Shape::mesh(mesh));
    }
}

fn tier_row(
    ui: &mut egui::Ui,
    snapshot: &TftLibrary,
    state: &State,
    tier: &str,
    filtered: &[&Guide],
) {
    let guides: Vec<&Guide> = filtered
        .iter()
        .copied()
        .filter(|guide| {
            guide
                .tier
                .as_deref()
                .is_some_and(|value| value.eq_ignore_ascii_case(tier))
        })
        .collect();
    let block = tier_block_color(tier);
    let cell_width = HEX_RADIUS * 3.0_f32.sqrt() + HEX_GAP;
    let cell_height = HEX_RADIUS * 2.0 + HEX_GAP;
    let padding = 14.0;
    let width = ui.available_width().max(260.0);
    let body_width = width - TIER_BADGE_WIDTH - 8.0;
    let per_row = (((body_width - padding * 2.0 + HEX_GAP) / cell_width).floor() as usize).max(1);
    let rows = guides.len().div_ceil(per_row).max(1);
    let height = rows as f32 * cell_height + padding * 2.0 - HEX_GAP + 8.0;

    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let badge = egui::Rect::from_min_size(rect.min, vec2(TIER_BADGE_WIDTH, height));
    let body = egui::Rect::from_min_max(
        egui::pos2(rect.left() + TIER_BADGE_WIDTH + 8.0, rect.top()),
        rect.max,
    );
    {
        let painter = ui.painter();
        painter.rect_filled(badge, 14.0, block);
        painter.text(
            badge.center() - vec2(0.0, 8.0),
            Align2::CENTER_CENTER,
            tier.to_ascii_uppercase(),
            theme::semibold(46.0),
            Color32::from_rgb(24, 12, 14),
        );
        painter.text(
            badge.center() + vec2(0.0, 28.0),
            Align2::CENTER_CENTER,
            format!("{tier} TIER · {}", guides.len()),
            theme::semibold(11.0),
            Color32::from_rgb(24, 12, 14).gamma_multiply(0.75),
        );
        painter.rect_filled(body, 14.0, theme::glass(0.035));
        painter.rect_stroke(
            body,
            14.0,
            Stroke::new(1.0, block.gamma_multiply(0.55)),
            egui::StrokeKind::Inside,
        );
    }

    for (index, guide) in guides.iter().enumerate() {
        let (column, row) = (index % per_row, index / per_row);
        let center = egui::pos2(
            body.left() + padding + HEX_RADIUS * 3.0_f32.sqrt() / 2.0 + column as f32 * cell_width,
            body.top() + padding + 4.0 + HEX_RADIUS + row as f32 * cell_height,
        );
        let hit = egui::Rect::from_center_size(
            center,
            vec2(HEX_RADIUS * 3.0_f32.sqrt(), HEX_RADIUS * 2.0),
        );
        let guide_id = super::guide_key(guide);
        let response = ui
            .interact(
                hit,
                ui.scope_id().with(("tft-hex", &guide_id)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let main = guide.main_champion.as_ref();
        let api_name = main.and_then(value_api_name);
        let cost = main
            .and_then(|value| value.get("cost"))
            .and_then(serde_json::Value::as_u64)
            .or_else(|| {
                api_name
                    .and_then(|name| snapshot.champion(name))
                    .and_then(|record| record.get("cost"))
                    .and_then(serde_json::Value::as_u64)
            })
            .unwrap_or(0);
        let lift =
            ui.ctx()
                .animate_bool_with_time(response.id.with("lift"), response.hovered(), 0.12);
        let radius = HEX_RADIUS * (1.0 + 0.07 * lift);
        let url = api_name.and_then(champion_icon_url);
        paint_hex_icon(ui, center, radius - 3.0, url.as_deref());
        let border = cost_color(cost);
        let painter = ui.painter();
        painter.add(egui::Shape::closed_line(
            hex_points(center, radius - 1.5).to_vec(),
            Stroke::new(2.6 + lift, border),
        ));
        if state.is_favorite(&guide_id) {
            painter.text(
                center + vec2(HEX_RADIUS * 0.62, -HEX_RADIUS * 0.66),
                Align2::CENTER_CENTER,
                "★",
                theme::semibold(15.0),
                Color32::from_rgb(245, 195, 85),
            );
        }
        let response = response.on_hover_ui(|ui| {
            let mut tooltip = guide_title(guide);
            if let Some(name) = api_name {
                tooltip.push_str(&format!("\n{}", snapshot.champion_name(name)));
                if cost > 0 {
                    tooltip.push_str(&format!(" · {cost}-cost"));
                }
            }
            if let Some(difficulty) = guide.difficulty.as_deref() {
                tooltip.push_str(&format!("\n{}", difficulty_label(difficulty)));
            }
            ui.label(tooltip);
        });
        if response.clicked() {
            ui.ctx().data_mut(|data| {
                data.insert_temp(egui::Id::unique(SELECTED_GUIDE_ID), guide_id.clone());
            });
        }
    }
}

fn available_difficulties(snapshot: &TftLibrary) -> Vec<String> {
    let mut values: Vec<String> = snapshot
        .guides
        .iter()
        .filter_map(|guide| guide.difficulty.as_deref())
        .map(str::to_ascii_uppercase)
        .collect();
    values.sort();
    values.dedup();
    values
}

fn available_styles(snapshot: &TftLibrary) -> Vec<String> {
    let mut values: Vec<String> = snapshot
        .guides
        .iter()
        .filter_map(|guide| guide.style.as_deref())
        .map(style_category)
        .collect();
    values.sort();
    values.dedup();
    values
}

fn available_traits(snapshot: &TftLibrary) -> Vec<(String, String)> {
    let mut values = BTreeMap::new();
    for guide in &snapshot.guides {
        for trait_info in snapshot.guide_trait_summary(guide) {
            values.insert(trait_info.api_name, trait_info.label);
        }
    }
    values.into_iter().collect()
}

fn style_category(style: &str) -> String {
    let style = style.to_ascii_lowercase();
    if style.contains("reroll") {
        "reroll".to_owned()
    } else if style.contains("fast 8") {
        "fast_8".to_owned()
    } else if style.contains("fast 9") {
        "fast_9".to_owned()
    } else if style.contains("level 7") {
        "level_7".to_owned()
    } else if style.contains("level 8") {
        "level_8".to_owned()
    } else {
        "other".to_owned()
    }
}

fn style_category_label(category: &str) -> String {
    match category {
        "reroll" => crate::tr!("tft-comps-style-reroll").to_owned(),
        "fast_8" => crate::tr!("tft-comps-style-fast8").to_owned(),
        "fast_9" => crate::tr!("tft-comps-style-fast9").to_owned(),
        "level_7" => crate::tr!("tft-comps-style-level7").to_owned(),
        "level_8" => crate::tr!("tft-comps-style-level8").to_owned(),
        _ => crate::tr!("tft-comps-style-other").to_owned(),
    }
}

#[allow(clippy::too_many_arguments)]
fn guide_matches_filters(
    guide: &Guide,
    snapshot: &TftLibrary,
    state: &State,
    favorites_only: bool,
    difficulty: Option<&str>,
    style: Option<&str>,
    trait_name: Option<&str>,
    query: &str,
) -> bool {
    if favorites_only && !state.is_favorite(&super::guide_key(guide)) {
        return false;
    }
    if difficulty.is_some_and(|selected| {
        !guide
            .difficulty
            .as_deref()
            .is_some_and(|value| value.eq_ignore_ascii_case(selected))
    }) {
        return false;
    }
    if style.is_some_and(|selected| {
        !guide
            .style
            .as_deref()
            .is_some_and(|value| style_category(value) == selected)
    }) {
        return false;
    }
    if trait_name.is_some_and(|selected| {
        !snapshot
            .guide_trait_summary(guide)
            .iter()
            .any(|value| value.api_name == selected)
    }) {
        return false;
    }
    query.trim().is_empty() || guide_matches_query(guide, snapshot, query)
}

fn fold(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn guide_matches_query(guide: &Guide, snapshot: &TftLibrary, query: &str) -> bool {
    let needle = fold(query);
    if needle.is_empty() {
        return true;
    }
    let mut names = Vec::new();
    if let Some(main) = &guide.main_champion {
        append_asset_search(&mut names, main, snapshot, AssetKind::Champion);
    }
    for unit in guide
        .final_comp
        .iter()
        .chain(&guide.early_comp)
        .chain(&guide.level_up_units)
        .chain(&guide.max_cap)
        .chain(&guide.alt_builds)
    {
        if let Some(api_name) = unit.api_name.as_deref() {
            names.push(api_name.to_owned());
            names.push(snapshot.champion_name(api_name));
        }
    }
    names.iter().any(|name| fold(name).contains(&needle))
}

fn append_asset_search(
    out: &mut Vec<String>,
    value: &serde_json::Value,
    library: &TftLibrary,
    kind: AssetKind,
) {
    if let Some(api_name) = value_api_name(value) {
        out.push(api_name.to_owned());
        out.push(library.asset_name(kind, api_name));
    }
    match value {
        serde_json::Value::String(value) => out.push(value.clone()),
        serde_json::Value::Array(values) => {
            for value in values {
                append_asset_search(out, value, library, kind);
            }
        }
        serde_json::Value::Object(values) => {
            for (key, value) in values {
                if matches!(
                    key.as_str(),
                    "name" | "displayName" | "localizedName" | "title"
                ) && let Some(label) = value.as_str()
                {
                    out.push(label.to_owned());
                } else if value.is_object() || value.is_array() {
                    append_asset_search(out, value, library, kind);
                }
            }
        }
        _ => {}
    }
}

fn loading_panel(ui: &mut egui::Ui) {
    egui::Frame::new()
        .fill(theme::glass(0.055))
        .corner_radius(12.0)
        .inner_margin(egui::Margin::same(18))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(crate::tr!("tft-comps-loading")).color(theme::text_dim()));
            });
        });
}

fn stale_warning(ui: &mut egui::Ui, error: &FetchError) {
    egui::Frame::new()
        .fill(Color32::from_rgb(155, 112, 42).gamma_multiply(0.14))
        .stroke(Stroke::new(
            1.0,
            Color32::from_rgb(205, 155, 72).gamma_multiply(0.42),
        ))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::tr!("tft-comps-stale")).strong());
                ui.label(
                    RichText::new(error.label())
                        .color(theme::text_dim())
                        .size(12.0),
                );
            });
        });
}

fn error_panel(ui: &mut egui::Ui, error: &FetchError, state: &State, backend: &Backend) {
    egui::Frame::new()
        .fill(theme::RED.gamma_multiply(0.07))
        .stroke(Stroke::new(1.0, theme::RED.gamma_multiply(0.28)))
        .corner_radius(12.0)
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(crate::tr!("tft-comps-error"))
                    .strong()
                    .color(theme::RED),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(error.label())
                    .color(theme::text_dim())
                    .size(12.5),
            );
            ui.add_space(10.0);
            if widgets::pill(
                ui,
                crate::tr!("tft-comps-try-again"),
                Some(icon::HISTORY),
                true,
            )
            .clicked()
            {
                state.reload(backend);
            }
        });
}

fn tier_section(
    ui: &mut egui::Ui,
    snapshot: &TftLibrary,
    state: &State,
    tier: &str,
    filtered: &[&Guide],
) {
    let guides: Vec<&Guide> = filtered
        .iter()
        .copied()
        .filter(|guide| {
            guide
                .tier
                .as_deref()
                .is_some_and(|value| value.eq_ignore_ascii_case(tier))
        })
        .collect();
    let accent = tier_color(tier);

    ui.horizontal(|ui| {
        egui::Frame::new()
            .fill(accent.gamma_multiply(0.18))
            .stroke(Stroke::new(1.0, accent.gamma_multiply(0.40)))
            .corner_radius(7.0)
            .inner_margin(egui::Margin::symmetric(11, 4))
            .show(ui, |ui| {
                ui.label(RichText::new(format!("{tier} TIER")).strong().color(accent));
            });
        ui.label(
            RichText::new(format!("{}", guides.len()))
                .size(12.0)
                .color(theme::text_faint()),
        );
        let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().line_segment(
            [line.left_center(), line.right_center()],
            Stroke::new(1.0, theme::glass(0.14)),
        );
    });
    ui.add_space(8.0);

    let available = ui.available_width().max(180.0);
    let columns = if available >= 790.0 { 2 } else { 1 };
    let card_width = (available - CARD_GAP * (columns - 1) as f32) / columns as f32;

    for row in guides.chunks(columns) {
        let height = row
            .iter()
            .map(|guide| collapsed_height(snapshot, card_width, guide))
            .fold(0.0, f32::max);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = CARD_GAP;
            for guide in row {
                comp_card(ui, snapshot, state, guide, card_width, height, accent);
            }
        });
        ui.add_space(CARD_GAP);
    }
}

#[allow(clippy::too_many_arguments)]
fn comp_card(
    ui: &mut egui::Ui,
    snapshot: &TftLibrary,
    state: &State,
    guide: &Guide,
    card_width: f32,
    height: f32,
    tier_accent: Color32,
) {
    let guide_id = super::guide_key(guide);
    let title = guide_title(guide);

    let card = ui.allocate_ui_with_layout(
        vec2(card_width, height),
        Layout::top_down(Align::Min),
        |ui| {
            egui::Frame::new()
                .fill(theme::glass(0.065))
                .stroke(Stroke::new(1.0, theme::glass(0.16)))
                .corner_radius(12.0)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width((card_width - 22.0).max(120.0));
                    ui.set_min_height(height - 22.0);
                    draw_card_contents(ui, snapshot, state, guide, tier_accent, &title, &guide_id);
                });
        },
    );

    let body_rect = egui::Rect::from_min_max(
        egui::pos2(card.response.rect.left(), card.response.rect.top() + 56.0),
        card.response.rect.right_bottom(),
    );
    let response = ui.interact(
        body_rect,
        ui.make_persistent_id(("tft-comp-body", guide_id.as_str())),
        Sense::click(),
    );
    if response.hovered() {
        ui.painter().rect_stroke(
            card.response.rect,
            12.0,
            Stroke::new(1.0, tier_accent.gamma_multiply(0.62)),
            egui::StrokeKind::Inside,
        );
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() {
        ui.ctx().data_mut(|data| {
            data.insert_temp(egui::Id::unique(SELECTED_GUIDE_ID), guide_id);
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_card_contents(
    ui: &mut egui::Ui,
    snapshot: &TftLibrary,
    state: &State,
    guide: &Guide,
    tier_accent: Color32,
    title: &str,
    guide_id: &str,
) {
    ui.horizontal(|ui| {
        tier_badge(ui, guide.tier.as_deref().unwrap_or_default(), tier_accent);
        let actions = 3.0 * 29.0 + 3.0 * ui.spacing().item_spacing.x + 2.0;
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - actions).max(100.0));
            ui.spacing_mut().item_spacing.y = 3.0;
            let name = RichText::new(title)
                .strong()
                .size(15.5)
                .color(theme::text());
            let title_response = ui.add(egui::Label::new(name).truncate().sense(Sense::click()));
            if title_response.clicked() {
                ui.ctx().data_mut(|data| {
                    data.insert_temp(egui::Id::unique(SELECTED_GUIDE_ID), guide_id.to_owned())
                });
            }
            ui.add(egui::Label::new(summary_line(snapshot, guide)).truncate());
        });
        card_actions(ui, snapshot, state, guide, guide_id);
    });

    ui.add_space(10.0);
    collapsed_strip(ui, snapshot, guide);
}

fn favorite_button(ui: &mut egui::Ui, favorite: bool) -> bool {
    let name = crate::tr!("tft-comps-toggle-favorite");
    let (rect, resp) = ui.allocate_exact_size(egui::Vec2::splat(29.0), Sense::click());
    let resp = widgets::named(resp, name)
        .on_hover_text(name)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.hovered() {
        ui.painter()
            .circle_filled(rect.center(), 14.5, theme::glass(0.10));
    }
    let center = rect.center();
    let points: Vec<egui::Pos2> = (0..10_u8)
        .map(|k| {
            let r = if k % 2 == 0 { 7.0 } else { 3.1 };
            let a = -std::f32::consts::FRAC_PI_2 + f32::from(k) * std::f32::consts::PI / 5.0;
            egui::pos2(center.x + r * a.cos(), center.y + r * a.sin())
        })
        .collect();
    if favorite {
        let gold = Color32::from_rgb(245, 195, 85);
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(center, gold);
        for point in &points {
            mesh.colored_vertex(*point, gold);
        }
        for k in 0..10 {
            mesh.add_triangle(0, k + 1, (k + 1) % 10 + 1);
        }
        ui.painter().add(egui::Shape::mesh(mesh));
    }
    let edge = if favorite {
        Color32::from_rgb(245, 195, 85)
    } else {
        theme::text_dim()
    };
    ui.painter()
        .add(egui::Shape::closed_line(points, Stroke::new(1.3, edge)));
    resp.clicked()
}

fn card_actions(
    ui: &mut egui::Ui,
    snapshot: &TftLibrary,
    state: &State,
    guide: &Guide,
    guide_id: &str,
) {
    ui.horizontal(|ui| {
        if favorite_button(ui, state.is_favorite(guide_id)) {
            state.toggle_favorite(guide_id);
        }
        let pinned = pinned_guide(ui.ctx()).as_deref() == Some(guide_id);
        let glyph = if pinned { icon::PIN_OFF } else { icon::PIN };
        let hint = if pinned {
            crate::tr!("tft-comps-unpin")
        } else {
            crate::tr!("tft-comps-pin")
        };
        if widgets::icon_button(ui, glyph, 13.0, hint, pinned).clicked() {
            set_pinned_guide(ui.ctx(), (!pinned).then(|| guide_id.to_owned()));
        }
        {
            let copied_id = egui::Id::unique(("tft-comps-card-copied", guide_id));
            let now = ui.input(|input| input.time);
            let just_copied = ui
                .data(|data| data.get_temp::<f64>(copied_id))
                .is_some_and(|at| now - at < 2.0);
            if just_copied {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(500));
            }
            let (glyph, hint) = if just_copied {
                (icon::CHECK, crate::tr!("tft-comps-copied"))
            } else {
                (icon::COPY, crate::tr!("tft-comps-copy-team"))
            };
            if widgets::icon_button(ui, glyph, 13.0, hint, just_copied).clicked() {
                ui.ctx().copy_text(team_clipboard(snapshot, guide));
                ui.data_mut(|data| data.insert_temp(copied_id, now));
            }
        }
    });
}

fn collapsed_strip(ui: &mut egui::Ui, snapshot: &TftLibrary, guide: &Guide) {
    let (size, gap) = (STRIP_ICON, STRIP_GAP);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        for (api_name, stars) in strip_units(snapshot, guide) {
            let Some(url) = champion_icon_url(api_name) else {
                continue;
            };
            let cost = snapshot
                .champion(api_name)
                .and_then(|record| record.get("cost"))
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(1);
            let response = ui
                .add(
                    egui::Image::from_uri(url)
                        .fit_to_exact_size(vec2(size, size))
                        .corner_radius(7.0),
                )
                .on_hover_text(format!("{} · {}★", snapshot.champion_name(api_name), stars));
            let rect = response.rect;
            let painter = ui.painter();
            painter.rect_stroke(
                rect,
                7.0,
                Stroke::new(1.8, cost_color(cost)),
                egui::StrokeKind::Inside,
            );
            if stars >= 3 {
                let badge = egui::Rect::from_center_size(
                    egui::pos2(rect.center().x, rect.bottom() - 1.0),
                    vec2(8.5 * f32::from(stars) + 10.0, 14.0),
                );
                painter.rect_filled(badge, 7.0, Color32::from_black_alpha(205));
                painter.text(
                    badge.center() + vec2(0.0, 0.5),
                    Align2::CENTER_CENTER,
                    "★".repeat(usize::from(stars)),
                    theme::semibold(9.5),
                    Color32::from_rgb(255, 205, 80),
                );
            }
        }
    });
}

fn tier_badge(ui: &mut egui::Ui, tier: &str, accent: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(38.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, 10.0, accent.gamma_multiply(0.22));
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        tier.to_ascii_uppercase(),
        theme::semibold(19.0),
        accent,
    );
}

fn summary_line(snapshot: &TftLibrary, guide: &Guide) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let mut add = |text: String, color: Color32| {
        if text.is_empty() {
            return;
        }
        let format = egui::TextFormat::simple(theme::regular(11.5), color);
        if !job.text.is_empty() {
            let dot = egui::TextFormat::simple(theme::regular(11.5), theme::text_faint());
            job.append("  •  ", 0.0, dot);
        }
        job.append(&text, 0.0, format);
    };
    let main = guide.main_champion.as_ref().and_then(value_api_name);
    if let Some(main) = main {
        add(snapshot.champion_name(main), theme::text());
    }
    add(guide.style.clone().unwrap_or_default(), theme::text_dim());
    let difficulty = guide.difficulty.as_deref().unwrap_or_default();
    let color = match difficulty.to_ascii_uppercase().as_str() {
        "EASY" => Color32::from_rgb(110, 200, 140),
        "MEDIUM" => Color32::from_rgb(230, 190, 90),
        "HARD" => Color32::from_rgb(235, 115, 115),
        _ => theme::text_dim(),
    };
    add(difficulty_label(difficulty), color);
    let updated = guide.updated.as_deref().and_then(relative_update);
    add(updated.unwrap_or_default(), theme::text_faint());
    job
}

fn three_star_badge(ui: &egui::Ui, portrait: egui::Rect, unit: &Unit) {
    if unit.stars < 3 {
        return;
    }
    let size = (portrait.width() * 0.24).clamp(7.0, 14.0);
    let top = portrait.top() + size * 0.55;
    // A shallow arc, with the middle star raised and a little larger.
    for (side, scale, drop) in [(-1.0, 0.86, 0.18), (1.0, 0.86, 0.18), (0.0, 1.1, 0.0)] {
        let center = egui::pos2(portrait.center().x + side * size * 0.86, top + size * drop);
        paint_star(ui.painter(), center, size * scale * 0.56);
    }
}

/// A star is concave, so it is filled as a fan around its centre.
fn paint_star(painter: &egui::Painter, center: egui::Pos2, radius: f32) {
    let points: Vec<egui::Pos2> = (0..10)
        .map(|k| {
            let r = if k % 2 == 0 { radius } else { radius * 0.48 };
            let angle = std::f32::consts::PI * (k as f32 / 5.0 - 0.5);
            center + vec2(angle.cos(), angle.sin()) * r
        })
        .collect();
    painter.add(egui::Shape::closed_line(
        points.clone(),
        Stroke::new(2.5, Color32::from_rgb(60, 34, 0)),
    ));
    let gold = Color32::from_rgb(255, 204, 51);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, gold);
    for &point in &points {
        mesh.colored_vertex(point, gold);
    }
    for i in 0..10 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % 10);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn show_selected_guide(ctx: &egui::Context, snapshot: &TftLibrary, state: &State) {
    let selected_id = egui::Id::unique(SELECTED_GUIDE_ID);
    let Some(selected) = ctx.data(|data| data.get_temp::<String>(selected_id)) else {
        return;
    };
    let Some(guide) = snapshot
        .guides
        .iter()
        .find(|guide| super::guide_key(guide) == selected)
    else {
        ctx.data_mut(|data| data.remove_temp::<String>(selected_id));
        return;
    };

    let modal_id = egui::Id::unique(("tft-comp-detail", selected.as_str()));
    widgets::modal_extras(ctx, modal_id);
    let screen = ctx.content_rect();
    let mut close = false;
    let modal = egui::Modal::new(modal_id)
        .frame(
            egui::Frame::new()
                .fill(theme::surface_fill())
                .stroke(Stroke::new(1.0, theme::glass(0.2)))
                .corner_radius(16.0)
                .inner_margin(egui::Margin::symmetric(36, 22)),
        )
        .backdrop_color(theme::shade(0.58))
        .show(ctx, |ui| {
            let board = board_width(board_radius(screen));
            let width = (board + 140.0).max(820.0);
            ui.set_width(width.min((screen.width() - 90.0).max(280.0)));
            ui.set_max_height((screen.height() - 52.0).max(280.0));
            ui.horizontal(|ui| {
                if let Some(tier) = guide.tier.as_deref() {
                    tier_badge(ui, tier, tier_color(tier));
                    ui.add_space(4.0);
                }
                let room = (ui.available_width() - 100.0).max(100.0);
                ui.vertical(|ui| {
                    ui.set_width(room);
                    let title = RichText::new(guide_title(guide))
                        .strong()
                        .size(20.0)
                        .color(theme::text());
                    ui.add(egui::Label::new(title).truncate());
                    ui.add(egui::Label::new(summary_line(snapshot, guide)).truncate());
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::pill(ui, crate::tr!("ui-close"), None, false).clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                let pinned = pinned_guide(ui.ctx()).as_deref() == Some(selected.as_str());
                let pin_label = if pinned {
                    crate::tr!("tft-comps-unpin")
                } else {
                    crate::tr!("tft-comps-pin")
                };
                if widgets::pill(ui, pin_label, None, pinned).clicked() {
                    set_pinned_guide(ui.ctx(), (!pinned).then(|| selected.clone()));
                }
                let favorite = state.is_favorite(&selected);
                let favorite_label = if favorite {
                    crate::tr!("tft-comps-favorited")
                } else {
                    crate::tr!("tft-comps-favorite")
                };
                if widgets::pill(ui, favorite_label, None, favorite).clicked() {
                    state.toggle_favorite(&selected);
                }
                copy_team_button(ui, snapshot, guide);
            });
            ui.add_space(12.0);
            egui::ScrollArea::vertical()
                .max_height((screen.height() - 200.0).max(180.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    detail_board_section(ui, snapshot, guide);
                    ui.add_space(28.0);
                    detail_information(ui, snapshot, guide);
                });
        });

    if close || modal.should_close() || ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
        ctx.data_mut(|data| {
            data.remove_temp::<String>(selected_id);
        });
    }
}

fn team_clipboard(snapshot: &TftLibrary, guide: &Guide) -> String {
    snapshot
        .team_code(guide)
        .unwrap_or_else(|| snapshot.team_names(guide))
}

fn copy_team_button(ui: &mut egui::Ui, snapshot: &TftLibrary, guide: &Guide) {
    let id = egui::Id::unique("tft-comps-copied-at");
    let now = ui.input(|input| input.time);
    let copied_at = ui.data(|data| data.get_temp::<f64>(id));
    let just_copied = copied_at.is_some_and(|at| now - at < 2.0);
    if just_copied {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
    }
    let code = snapshot.team_code(guide);
    let label = if just_copied {
        crate::tr!("tft-comps-copied")
    } else {
        crate::tr!("tft-comps-copy-team")
    };
    let hint = if code.is_some() {
        crate::tr!("tft-comps-copy-code-hint")
    } else {
        crate::tr!("tft-comps-copy-names-hint")
    };
    if widgets::pill(ui, label, None, just_copied)
        .on_hover_text(hint)
        .clicked()
    {
        ui.ctx().copy_text(team_clipboard(snapshot, guide));
        ui.data_mut(|data| data.insert_temp(id, now));
    }
}

const BOARD_GAP: f32 = 6.0;

fn board_radius(screen: egui::Rect) -> f32 {
    let by_width = (screen.width() - 100.0) / (7.5 * 3.0_f32.sqrt());
    let by_height = (screen.height() - 300.0) / 6.8;
    (by_width.min(by_height) * 0.8).clamp(24.0, 53.0)
}

fn board_width(radius: f32) -> f32 {
    (3.0_f32.sqrt() * radius + BOARD_GAP) * 7.5 - BOARD_GAP
}

fn hex_board(ui: &mut egui::Ui, snapshot: &TftLibrary, guide: &Guide) {
    let root3 = 3.0_f32.sqrt();
    let gap = BOARD_GAP;
    let by_width = (ui.available_width() - 8.0 * gap) / (7.5 * root3);
    let radius = board_radius(ui.ctx().content_rect()).min(by_width.max(14.0));
    let step = vec2(root3 * radius + gap, 1.5 * radius + gap);
    let size = vec2(step.x * 7.5 - gap, step.y * 3.0 + radius * 2.0);
    let width = ui.available_width().max(size.x);
    let (area, _) = ui.allocate_exact_size(vec2(width, size.y), Sense::hover());
    let origin = egui::pos2(area.center().x - size.x * 0.5, area.top());
    let center_of = |index: u8| {
        let (row, column) = (index / 7, index % 7);
        let shift = if row % 2 == 1 { step.x * 0.5 } else { 0.0 };
        origin
            + vec2(
                root3 * radius * 0.5 + f32::from(column) * step.x + shift,
                radius + f32::from(row) * step.y,
            )
    };
    for index in 0..28_u8 {
        let center = center_of(index);
        let unit = guide
            .final_comp
            .iter()
            .find(|unit| unit.board_index == Some(index));
        let Some((unit, api_name)) = unit.and_then(|u| Some((u, u.api_name.as_deref()?))) else {
            ui.painter().add(egui::Shape::convex_polygon(
                hex_points(center, radius).to_vec(),
                theme::glass(0.05),
                Stroke::new(1.0, theme::glass(0.09)),
            ));
            continue;
        };
        let cost = snapshot
            .champion(api_name)
            .and_then(|record| record.get("cost"))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(1);
        let url = champion_icon_url(api_name);
        paint_hex_icon(ui, center, radius - 3.0, url.as_deref());
        ui.painter().add(egui::Shape::closed_line(
            hex_points(center, radius - 2.0).to_vec(),
            Stroke::new((radius * 0.07).clamp(2.0, 5.0), cost_color(cost)),
        ));
        let cell = egui::Rect::from_center_size(center, vec2(root3 * radius, radius * 1.7));
        ui.interact(
            cell.shrink(radius * 0.2),
            egui::Id::unique(("tft-board", index)),
            Sense::hover(),
        )
        .on_hover_text(snapshot.champion_name(api_name));
        three_star_badge(ui, cell, unit);

        let item = (radius * 0.5).clamp(15.0, 36.0);
        let item_gap = 2.0;
        let count = unit.items.len().min(3);
        let left = center.x - (item * count as f32 + item_gap * (count as f32 - 1.0)) * 0.5;
        for (i, record) in unit.items.iter().take(3).enumerate() {
            let Some(item_name) = value_api_name(record) else {
                continue;
            };
            let Some(url) = item_icon_url(item_name) else {
                continue;
            };
            let rect = egui::Rect::from_min_size(
                egui::pos2(left + i as f32 * (item + item_gap), center.y + radius * 0.3),
                vec2(item, item),
            );
            egui::Image::from_uri(url)
                .corner_radius(3.0)
                .paint_at(ui, rect);
            ui.painter().rect_stroke(
                rect,
                3.0,
                Stroke::new(1.0, Color32::from_white_alpha(200)),
                egui::StrokeKind::Inside,
            );
            ui.painter().rect_stroke(
                rect,
                3.0,
                Stroke::new(1.0, Color32::BLACK),
                egui::StrokeKind::Outside,
            );
            ui.interact(
                rect,
                egui::Id::unique(("tft-board-item", index, i)),
                Sense::hover(),
            )
            .on_hover_text(snapshot.item_name(item_name));
        }
    }
}

fn detail_board_section(ui: &mut egui::Ui, snapshot: &TftLibrary, guide: &Guide) {
    section_heading(ui, crate::tr!("tft-comps-board-title"));
    ui.add_space(8.0);
    if guide.final_comp.is_empty() {
        ui.label(
            RichText::new(crate::tr!("tft-comps-no-units"))
                .color(theme::text_faint())
                .size(12.0),
        );
        return;
    }

    ui.add_space(18.0);
    hex_board(ui, snapshot, guide);

    let unpositioned: Vec<&Unit> = guide
        .final_comp
        .iter()
        .filter(|unit| unit.board_index.is_none_or(|index| index >= 28))
        .collect();
    if !unpositioned.is_empty() {
        ui.add_space(10.0);
        ui.label(
            RichText::new(crate::tr!("tft-comps-unpositioned"))
                .strong()
                .size(11.5)
                .color(theme::text_dim()),
        );
        unit_strip(ui, snapshot, &unpositioned);
    }
}

fn detail_information(ui: &mut egui::Ui, snapshot: &TftLibrary, guide: &Guide) {
    let mut has_section = false;
    if !guide.early_comp.is_empty() {
        if has_section {
            ui.add_space(12.0);
        }
        section_heading(ui, crate::tr!("tft-comps-early-board"));
        ui.add_space(6.0);
        unit_strip(ui, snapshot, &guide.early_comp.iter().collect::<Vec<_>>());
        has_section = true;
    }

    if !guide.level_up_units.is_empty() || !guide.max_cap.is_empty() {
        if has_section {
            ui.add_space(12.0);
        }
        if !guide.level_up_units.is_empty() {
            section_heading(ui, crate::tr!("tft-comps-level-up"));
            ui.add_space(6.0);
            unit_strip(
                ui,
                snapshot,
                &guide.level_up_units.iter().collect::<Vec<_>>(),
            );
        }
        if !guide.max_cap.is_empty() {
            ui.add_space(8.0);
            section_heading(ui, crate::tr!("tft-comps-max-cap"));
            ui.add_space(6.0);
            unit_strip(ui, snapshot, &guide.max_cap.iter().collect::<Vec<_>>());
        }
        has_section = true;
    }

    if !guide.alt_builds.is_empty() {
        if has_section {
            ui.add_space(12.0);
        }
        section_heading(ui, crate::tr!("tft-comps-alt-builds"));
        ui.add_space(6.0);
        unit_strip(ui, snapshot, &guide.alt_builds.iter().collect::<Vec<_>>());
        has_section = true;
    }

    if !guide.carousel.is_empty() {
        if has_section {
            ui.add_space(12.0);
        }
        section_heading(ui, crate::tr!("tft-comps-carousel"));
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for item in &guide.carousel {
                if let Some(api_name) = value_api_name(item) {
                    let label = snapshot.item_name(api_name);
                    if let Some(url) = item_icon_url(api_name) {
                        ui.add(
                            egui::Image::from_uri(url)
                                .fit_to_exact_size(vec2(30.0, 30.0))
                                .corner_radius(4.0),
                        )
                        .on_hover_text(label.clone());
                    }
                    ui.label(RichText::new(label).size(10.5).color(theme::text_dim()));
                    ui.add_space(6.0);
                }
            }
        });
        has_section = true;
    }

    if let Some(main_item) = guide.main_item.as_ref().and_then(value_api_name) {
        if has_section {
            ui.add_space(12.0);
        }
        section_heading(ui, crate::tr!("tft-comps-main-item"));
        ui.add_space(6.0);
        asset_chip(ui, snapshot, AssetKind::Item, main_item);
    }
}

fn unit_strip(ui: &mut egui::Ui, snapshot: &TftLibrary, units: &[&Unit]) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
        for (index, unit) in units.iter().enumerate() {
            let Some(api_name) = unit.api_name.as_deref() else {
                continue;
            };
            ui.vertical(|ui| {
                if let Some(url) = champion_icon_url(api_name) {
                    let portrait = ui.add(
                        egui::Image::from_uri(url)
                            .fit_to_exact_size(vec2(56.0, 56.0))
                            .corner_radius(6.0),
                    );
                    three_star_badge(ui, portrait.rect, unit);
                    portrait.on_hover_text(snapshot.champion_name(api_name));
                }
                if !unit.items.is_empty() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for item in unit.items.iter().take(3) {
                            if let Some(item_name) = value_api_name(item)
                                && let Some(url) = item_icon_url(item_name)
                            {
                                ui.add(
                                    egui::Image::from_uri(url)
                                        .fit_to_exact_size(vec2(20.0, 20.0))
                                        .corner_radius(2.0),
                                )
                                .on_hover_text(snapshot.item_name(item_name));
                            }
                        }
                    });
                }
            })
            .response
            .on_hover_text(format!(
                "{} · {}",
                snapshot.champion_name(api_name),
                index + 1
            ));
        }
    });
}

fn asset_chip(ui: &mut egui::Ui, library: &TftLibrary, kind: AssetKind, api_name: &str) {
    ui.horizontal(|ui| {
        if let Some(url) = item_icon_url(api_name) {
            ui.add(
                egui::Image::from_uri(url)
                    .fit_to_exact_size(vec2(24.0, 24.0))
                    .corner_radius(4.0),
            );
        }
        ui.label(
            RichText::new(library.asset_name(kind, api_name))
                .size(11.5)
                .color(theme::text_dim()),
        );
    });
}

fn section_heading(ui: &mut egui::Ui, title: impl Into<String>) {
    ui.label(
        RichText::new(title)
            .strong()
            .size(14.0)
            .color(theme::text()),
    );
}

const PINNED_ID: &str = "tft-comps-pinned";
const OPEN_COMPS: &str = "tft-pinned-open-comps";
const PIN_ICON: f32 = 48.0;
const PIN_STEP: f32 = 60.0;
const PIN_ROW: f32 = 144.0;
const PIN_HEADER: f32 = 46.0;

fn pinned_guide(ctx: &egui::Context) -> Option<String> {
    ctx.data(|data| data.get_temp::<Option<String>>(egui::Id::unique(PINNED_ID)))
        .flatten()
}

fn set_pinned_guide(ctx: &egui::Context, id: Option<String>) {
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique(PINNED_ID), id));
    ctx.request_repaint_of(egui::ViewportId::ROOT);
}

pub fn take_open_comps(ctx: &egui::Context) -> bool {
    ctx.data_mut(|data| data.remove_temp::<bool>(egui::Id::unique(OPEN_COMPS)))
        .is_some()
}

pub fn pinned_window(ctx: &egui::Context, state: &State, main_hidden: bool) {
    let placed = egui::Id::unique("tft-comps-pinned-placed");
    let framed = egui::Id::unique("tft-comps-pinned-framed");
    let snapshot = state.view().snapshot;
    let wanted = pinned_guide(ctx);
    if wanted.is_none() && main_hidden && ctx.data(|data| data.get_temp::<bool>(framed)).is_some() {
        let builder = egui::ViewportBuilder::default().with_visible(false);
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of(PINNED_ID),
            builder,
            |_, _| {},
        );
        return;
    }
    let pinned = wanted.zip(snapshot.as_deref());
    let Some((snapshot, guide)) = pinned.and_then(|(id, snapshot)| {
        let guide = snapshot.guides.iter().find(|g| super::guide_key(g) == id)?;
        Some((snapshot, guide))
    }) else {
        ctx.data_mut(|data| {
            data.remove::<bool>(placed);
            data.remove::<bool>(framed);
        });
        return;
    };

    let units: Vec<(&str, &Unit)> = guide
        .final_comp
        .iter()
        .filter_map(|unit| Some((unit.api_name.as_deref()?, unit)))
        .collect();
    let expanded_id = egui::Id::unique("tft-pinned-expanded");
    let expanded = ctx
        .data(|data| data.get_temp::<bool>(expanded_id))
        .unwrap_or(false);
    let width = (units.len() as f32 * PIN_STEP + 40.0).max(490.0);
    let size = vec2(width, if expanded { PIN_ROW + 256.0 } else { PIN_ROW });
    let title = crate::tr!("tft-comps-pinned-title");
    let mut builder = egui::ViewportBuilder::default()
        .with_title(title)
        .with_inner_size(size)
        .with_resizable(false)
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_visible(true)
        .with_taskbar(false);
    if ctx.data(|data| data.get_temp::<bool>(placed)).is_none()
        && let Some(monitor) = ctx.input(|i| i.viewport().monitor_size)
    {
        builder = builder.with_position(egui::pos2((monitor.x - size.x) / 2.0, 24.0));
        ctx.data_mut(|data| data.insert_temp(placed, true));
    }

    let mut close = false;
    ctx.show_viewport_immediate(
        egui::ViewportId::from_hash_of(PINNED_ID),
        builder,
        |ui, _| {
            let rect = ui.ctx().content_rect();
            if rect.width() < 1.0 || rect.height() < 1.0 {
                return;
            }
            ui.painter()
                .rect_filled(rect, 12.0, Color32::from_rgb(12, 14, 17));
            let drag = ui.interact(rect, egui::Id::unique("tft-pinned-drag"), Sense::drag());
            if drag.drag_started() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            close = ui
                .ctx()
                .input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape));

            let header = rect.top() + PIN_HEADER / 2.0;
            let button = |x: f32, width: f32| {
                egui::Rect::from_center_size(egui::pos2(x, header), vec2(width, 28.0))
            };
            let tier = guide.tier.as_deref().unwrap_or("?").to_ascii_uppercase();
            let badge = egui::pos2(rect.left() + 26.0, header);
            ui.painter().add(egui::Shape::convex_polygon(
                hex_points(badge, 14.0).to_vec(),
                tier_block_color(&tier),
                Stroke::NONE,
            ));
            ui.painter().text(
                badge,
                Align2::CENTER_CENTER,
                &tier,
                theme::semibold(14.0),
                Color32::BLACK,
            );
            let room = egui::Rect::from_min_max(
                egui::pos2(rect.left() + 48.0, rect.top()),
                egui::pos2(rect.right() - 262.0, rect.top() + PIN_HEADER),
            );
            ui.painter().with_clip_rect(room).text(
                room.left_center(),
                Align2::LEFT_CENTER,
                guide_title(guide),
                theme::semibold(16.0),
                Color32::WHITE,
            );

            let all = button(rect.right() - 170.0, 104.0);
            if pinned_button(ui, "all", all, "All Comps", "TFT Comps") {
                ui.data_mut(|data| data.insert_temp(egui::Id::unique(OPEN_COMPS), true));
                ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
            }
            let copied = egui::Id::unique("tft-pinned-copied");
            let now = ui.ctx().input(|i| i.time);
            let just_copied = ui
                .data(|data| data.get_temp::<f64>(copied))
                .is_some_and(|at| now - at < 2.0);
            if just_copied {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(500));
            }
            let (glyph, hint) = if just_copied {
                (icon::CHECK, crate::tr!("tft-comps-copied"))
            } else {
                (icon::COPY, crate::tr!("tft-comps-copy-team"))
            };
            let copy = button(rect.right() - 60.0, 30.0);
            if pinned_button(ui, "copy", copy, &glyph.to_string(), hint) {
                ui.ctx().copy_text(team_clipboard(snapshot, guide));
                ui.data_mut(|data| data.insert_temp(copied, now));
            }
            let exit = button(rect.right() - 24.0, 30.0);
            let hint = crate::tr!("mini-close");
            close |= pinned_button(ui, "close", exit, &icon::X.to_string(), hint);

            let row = rect.top() + PIN_HEADER + 38.0;
            let rule = Stroke::new(1.0, Color32::from_white_alpha(22));
            ui.painter()
                .hline(rect.x_range().shrink(12.0), rect.top() + PIN_HEADER, rule);
            let toggle = button(rect.right() - 96.0, 30.0);
            let chevron = if expanded {
                icon::CHEVRON_UP
            } else {
                icon::CHEVRON_DOWN
            };
            if pinned_button(ui, "board", toggle, &chevron.to_string(), "") {
                ui.data_mut(|data| data.insert_temp(expanded_id, !expanded));
            }
            for (i, &unit) in units.iter().enumerate() {
                let first = rect.center().x - (units.len() as f32 - 1.0) * PIN_STEP / 2.0;
                let center = egui::pos2(first + i as f32 * PIN_STEP, row);
                let id = egui::Id::unique(("tft-pinned-unit", i));
                pinned_portrait(ui, snapshot, center, PIN_ICON / 2.0, unit.0, id);
                pinned_extras(ui, center, PIN_ICON / 2.0, unit.1);
                let label = egui::Rect::from_center_size(
                    egui::pos2(center.x, row + 40.0),
                    vec2(PIN_STEP - 4.0, 16.0),
                );
                let name = snapshot.champion_name(unit.0);
                let galley = ui.painter().layout_no_wrap(
                    name.to_string(),
                    theme::semibold(11.0),
                    Color32::from_white_alpha(190),
                );
                let x = (label.center().x - galley.size().x / 2.0).max(label.left());
                ui.painter().with_clip_rect(label).galley(
                    egui::pos2(x, label.top()),
                    galley,
                    Color32::WHITE,
                );
            }
            if expanded {
                ui.painter()
                    .hline(rect.x_range().shrink(12.0), rect.top() + PIN_ROW, rule);
                let top = rect.top() + PIN_ROW + 16.0;
                pinned_board(ui, snapshot, &units, rect.center().x, top);
            }
        },
    );
    if ctx.data(|data| data.get_temp::<bool>(framed)).is_none() && crate::ui::remove_frame(title) {
        ctx.data_mut(|data| data.insert_temp(framed, true));
    }
    if close {
        set_pinned_guide(ctx, None);
    }
}

/// Draws the units where they stand, in the game's four staggered rows of seven.
fn pinned_board(
    ui: &mut egui::Ui,
    snapshot: &TftLibrary,
    units: &[(&str, &Unit)],
    middle: f32,
    top: f32,
) {
    const RADIUS: f32 = 32.0;
    const GAP: f32 = 4.0;
    let step = vec2(3.0_f32.sqrt() * RADIUS + GAP, 1.5 * RADIUS + GAP);
    let left = middle - (step.x * 7.5 - GAP) / 2.0;
    let center_of = |index: u8| {
        let (row, column) = (index / 7, index % 7);
        let shift = if row % 2 == 1 { step.x * 0.5 } else { 0.0 };
        egui::pos2(
            left + step.x * 0.5 + f32::from(column) * step.x + shift,
            top + RADIUS + f32::from(row) * step.y,
        )
    };
    for index in 0..28_u8 {
        ui.painter().add(egui::Shape::convex_polygon(
            hex_points(center_of(index), RADIUS).to_vec(),
            Color32::from_white_alpha(10),
            Stroke::new(1.0, Color32::from_white_alpha(32)),
        ));
    }
    let placed: Vec<(u8, &str, &Unit)> = units
        .iter()
        .filter_map(|&(name, unit)| {
            let index = unit.board_index.filter(|index| *index < 28)?;
            Some((index, name, unit))
        })
        .collect();
    for &(index, name, _) in &placed {
        let id = egui::Id::unique(("tft-pinned-cell", index));
        pinned_portrait(ui, snapshot, center_of(index), RADIUS - 1.0, name, id);
    }
    // Drawn last so that a neighbouring hex never covers stars or items.
    for &(index, _, unit) in &placed {
        pinned_extras(ui, center_of(index), RADIUS - 1.0, unit);
    }
}

fn pinned_portrait(
    ui: &mut egui::Ui,
    snapshot: &TftLibrary,
    center: egui::Pos2,
    radius: f32,
    name: &str,
    id: egui::Id,
) {
    let cost = snapshot
        .champion(name)
        .and_then(|record| record.get("cost"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(1);
    let url = crate::tft::champion_icon_url(name);
    paint_hex_icon(ui, center, radius, url.as_deref());
    ui.painter().add(egui::Shape::closed_line(
        hex_points(center, radius).to_vec(),
        Stroke::new(2.5, cost_color(cost)),
    ));
    let cell = egui::Rect::from_center_size(center, egui::Vec2::splat(radius * 2.0));
    ui.interact(cell, id, Sense::hover())
        .on_hover_text(snapshot.champion_name(name));
}

/// Stars sit above the hex and items below it, leaving the face clear.
fn pinned_extras(ui: &mut egui::Ui, center: egui::Pos2, radius: f32, unit: &Unit) {
    let cell = egui::Rect::from_center_size(center, egui::Vec2::splat(radius * 2.0));
    three_star_badge(ui, cell.translate(vec2(0.0, -5.0)), unit);

    let urls: Vec<String> = unit
        .items
        .iter()
        .take(3)
        .filter_map(|item| item_icon_url(value_api_name(item)?))
        .collect();
    const SIZE: f32 = 16.0;
    let left = center.x - urls.len() as f32 * SIZE / 2.0;
    for (slot, url) in urls.into_iter().enumerate() {
        let item = egui::Rect::from_min_size(
            egui::pos2(left + slot as f32 * SIZE, cell.bottom() - 8.0),
            egui::Vec2::splat(SIZE),
        );
        ui.painter()
            .rect_filled(item.expand(1.0), 4.0, Color32::from_rgb(12, 14, 17));
        egui::Image::from_uri(url)
            .corner_radius(3.0)
            .paint_at(ui, item);
    }
}

fn pinned_button(ui: &mut egui::Ui, id: &str, rect: egui::Rect, text: &str, hint: &str) -> bool {
    let mut response = ui.interact(
        rect,
        egui::Id::unique(("tft-pinned-button", id)),
        Sense::click(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    if !hint.is_empty() {
        response = response.on_hover_text(hint);
    }
    let fill = if response.hovered() { 40 } else { 14 };
    ui.painter()
        .rect_filled(rect, 14.0, Color32::from_white_alpha(fill));
    ui.painter().rect_stroke(
        rect,
        14.0,
        Stroke::new(1.0, Color32::from_white_alpha(45)),
        egui::StrokeKind::Inside,
    );
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(glyph), None) => widgets::icon_at(ui, rect.center(), glyph, 14.0, Color32::WHITE),
        _ => {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                text,
                theme::semibold(13.0),
                Color32::WHITE,
            );
        }
    }
    response.clicked()
}

fn guide_title(guide: &Guide) -> String {
    guide
        .title
        .as_deref()
        .filter(|value| !value.is_empty())
        .or(guide.meta_title.as_deref())
        .unwrap_or("TFT composition")
        .to_owned()
}

fn difficulty_label(difficulty: &str) -> String {
    match difficulty.to_ascii_uppercase().as_str() {
        "EASY" => crate::tr!("tft-comps-difficulty-easy").to_owned(),
        "MEDIUM" => crate::tr!("tft-comps-difficulty-medium").to_owned(),
        "HARD" => crate::tr!("tft-comps-difficulty-hard").to_owned(),
        _ => difficulty.to_owned(),
    }
}

fn latest_update_label(guides: &[Guide]) -> Option<String> {
    guides
        .iter()
        .filter_map(|guide| guide.updated.as_deref())
        .filter_map(|value| parse_update(value).map(|date| (date, value)))
        .max_by_key(|(date, _)| date.timestamp_millis())
        .and_then(|(_, value)| relative_update(value))
}

fn parse_update(value: &str) -> Option<DateTime<Utc>> {
    let normalized = value.replace(' ', "T");
    DateTime::parse_from_rfc3339(&normalized)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

fn relative_update(value: &str) -> Option<String> {
    let date = parse_update(value)?;
    let now = DateTime::<Utc>::from(SystemTime::now());
    let seconds = now.signed_duration_since(date).num_seconds().max(0);
    let label = if seconds < 60 {
        crate::tr!("tft-comps-updated-just-now").to_owned()
    } else if seconds < 3_600 {
        crate::tr!("tft-comps-updated-minutes", count = (seconds / 60).max(1))
    } else if seconds < 86_400 {
        crate::tr!("tft-comps-updated-hours", count = seconds / 3_600)
    } else if seconds < 7 * 86_400 {
        crate::tr!("tft-comps-updated-days", count = seconds / 86_400)
    } else {
        date.format("%Y-%m-%d").to_string()
    };
    Some(label)
}

fn tier_color(tier: &str) -> Color32 {
    match tier.to_ascii_uppercase().as_str() {
        "S" => Color32::from_rgb(229, 177, 76),
        "A" => Color32::from_rgb(219, 112, 112),
        "B" => Color32::from_rgb(100, 156, 220),
        "C" => Color32::from_rgb(126, 174, 142),
        _ => Color32::from_rgb(164, 132, 202),
    }
}

#[cfg(test)]
mod tests;
