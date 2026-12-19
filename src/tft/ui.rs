use chrono::{DateTime, Utc};
use egui::{Align, Align2, Color32, Layout, RichText, Sense, Stroke, vec2};
use std::collections::{BTreeMap, BTreeSet};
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
const HEX_RADIUS: f32 = 31.0;
const HEX_GAP: f32 = 7.0;
const TIER_BADGE_WIDTH: f32 = 92.0;
const CARD_HEIGHT: f32 = 420.0;
const COLLAPSED_BASE: f32 = 122.0;
const STRIP_ICON: f32 = 44.0;
const STRIP_GAP: f32 = 5.0;
const CARD_GAP: f32 = 10.0;
const EXPANDED_ID: &str = "tft-comps-expanded";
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
        let source = match view.patch.as_deref() {
            Some(patch) => crate::tr!("tft-comps-source-patch", patch = patch),
            None => crate::tr!("tft-comps-source").to_owned(),
        };
        ui.label(RichText::new(source).size(12.0).color(theme::text_dim()));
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
        source_footer(ui);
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
        if !tierlist && !filtered.is_empty() {
            let expanded = expanded_set(&ctx);
            let all_collapsed = filtered
                .iter()
                .all(|guide| !expanded.contains(&super::guide_key(guide)));
            let (label, glyph) = if all_collapsed {
                (crate::tr!("tft-comps-expand-all"), icon::CHEVRON_DOWN)
            } else {
                (crate::tr!("tft-comps-collapse-all"), icon::CHEVRON_UP)
            };
            if widgets::pill(ui, label, Some(glyph), false).clicked() {
                let mut set = expanded;
                for guide in &filtered {
                    let key = super::guide_key(guide);
                    if all_collapsed {
                        set.insert(key);
                    } else {
                        set.remove(&key);
                    }
                }
                store_expanded(&ctx, set);
            }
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
    change_history_panel(ui, state);
    ui.add_space(10.0);
    show_selected_guide(ui.ctx(), snapshot, state);
    source_footer(ui);
}

fn expanded_set(ctx: &egui::Context) -> BTreeSet<String> {
    ctx.data(|data| data.get_temp::<BTreeSet<String>>(egui::Id::unique(EXPANDED_ID)))
        .unwrap_or_default()
}

fn store_expanded(ctx: &egui::Context, set: BTreeSet<String>) {
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique(EXPANDED_ID), set));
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

/// Switch between the compact tier list and the detailed cards.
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
        1 => Color32::from_rgb(150, 156, 166),
        2 => Color32::from_rgb(70, 196, 108),
        3 => Color32::from_rgb(64, 146, 245),
        4 => Color32::from_rgb(178, 98, 240),
        5 => Color32::from_rgb(246, 184, 48),
        _ => Color32::from_rgb(255, 84, 96),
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

/// One tier of the compact list: the big tier tile on the left and one hexagon
/// per comp, coloured by the cost of the comp's main champion.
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
        let response = response.on_hover_text(tooltip);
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

fn change_history_panel(ui: &mut egui::Ui, state: &State) {
    let changes = state.recent_changes();
    let title = if changes.is_empty() {
        crate::tr!("tft-comps-change-history-empty").to_owned()
    } else {
        crate::tr!("tft-comps-change-history", count = changes.len()).to_owned()
    };
    ui.collapsing(title, |ui| {
        if changes.is_empty() {
            ui.label(
                RichText::new(crate::tr!("tft-comps-change-baseline"))
                    .size(11.0)
                    .color(theme::text_faint()),
            );
            return;
        }
        for change in changes.iter().take(12) {
            ui.horizontal_wrapped(|ui| {
                let (label, color) = match change.kind.as_str() {
                    "added" => (
                        crate::tr!("tft-comps-change-added"),
                        Color32::from_rgb(105, 185, 130),
                    ),
                    "removed" => (
                        crate::tr!("tft-comps-change-removed"),
                        Color32::from_rgb(210, 105, 105),
                    ),
                    _ => (
                        crate::tr!("tft-comps-change-updated"),
                        Color32::from_rgb(215, 170, 85),
                    ),
                };
                metadata_chip_colored(ui, label, color);
                ui.label(RichText::new(&change.title).size(11.0).color(theme::text()));
                if !change.tier.is_empty() {
                    ui.label(
                        RichText::new(format!("{} TIER", change.tier))
                            .size(9.5)
                            .color(theme::text_faint()),
                    );
                }
                if let Some(updated) = change.guide_updated.as_deref().and_then(relative_update) {
                    ui.label(RichText::new(updated).size(9.5).color(theme::text_faint()));
                }
            });
        }
        if widgets::pill(ui, crate::tr!("tft-comps-change-clear"), None, false).clicked() {
            state.clear_changes();
        }
    });
}

fn metadata_chip_colored(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.13))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.32)))
        .corner_radius(5.0)
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(9.5).color(color));
        });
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

    let expanded = expanded_set(ui.ctx());
    for row in guides.chunks(columns) {
        let is_collapsed = |guide: &Guide| !expanded.contains(&super::guide_key(guide));
        let height = if row.iter().all(|guide| is_collapsed(guide)) {
            row.iter()
                .map(|guide| collapsed_height(snapshot, card_width, guide))
                .fold(0.0, f32::max)
        } else {
            CARD_HEIGHT
        };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = CARD_GAP;
            for guide in row {
                comp_card(
                    ui,
                    snapshot,
                    state,
                    guide,
                    card_width,
                    height,
                    is_collapsed(guide),
                    accent,
                );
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
    collapsed: bool,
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
                    draw_card_contents(
                        ui,
                        snapshot,
                        state,
                        guide,
                        tier_accent,
                        &title,
                        &guide_id,
                        collapsed,
                    );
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
    collapsed: bool,
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 112.0).max(100.0));
            let title_response = ui.add(
                egui::Label::new(
                    RichText::new(title)
                        .strong()
                        .size(14.0)
                        .color(theme::text()),
                )
                .wrap()
                .sense(Sense::click()),
            );
            if title_response.clicked() {
                ui.ctx().data_mut(|data| {
                    data.insert_temp(egui::Id::unique(SELECTED_GUIDE_ID), guide_id.to_owned())
                });
            }
            if let Some(main) = guide
                .main_champion
                .as_ref()
                .and_then(value_api_name)
                .map(|name| {
                    let cost = guide
                        .main_champion
                        .as_ref()
                        .and_then(|value| value.get("cost"))
                        .and_then(serde_json::Value::as_u64);
                    cost.map_or_else(
                        || snapshot.champion_name(name),
                        |cost| format!("{} · {cost}-cost", snapshot.champion_name(name)),
                    )
                })
            {
                ui.label(RichText::new(main).size(10.5).color(theme::text_dim()));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            ui.vertical(|ui| {
                card_actions(ui, snapshot, state, guide, guide_id, collapsed);
                tier_pill(ui, guide.tier.as_deref().unwrap_or_default(), tier_accent);
            });
        });
    });
    ui.add_space(3.0);
    ui.horizontal_wrapped(|ui| {
        let style = guide.style.as_deref().unwrap_or_default();
        let difficulty = guide.difficulty.as_deref().unwrap_or_default();
        if !style.is_empty() {
            metadata_chip(ui, style);
        }
        if !difficulty.is_empty() {
            metadata_chip(ui, &difficulty_label(difficulty));
        }
        if let Some(updated) = guide.updated.as_deref().and_then(relative_update) {
            metadata_chip(ui, &updated);
        }
    });

    ui.add_space(5.0);
    if collapsed {
        collapsed_strip(ui, snapshot, guide);
        return;
    }
    let cell_size = ((ui.available_width() - 19.5) / 7.5).clamp(18.0, 46.0);
    let board_width = cell_size * 7.5 + 18.0 + 1.5;
    ui.horizontal(|ui| {
        let inset = ((ui.available_width() - board_width) * 0.5).max(0.0);
        ui.add_space(inset);
        ui.vertical(|ui| {
            formation_board(ui, snapshot, guide, cell_size, guide_id, true);
        });
    });

    let _ = guide_id;
}

fn card_actions(
    ui: &mut egui::Ui,
    snapshot: &TftLibrary,
    state: &State,
    guide: &Guide,
    guide_id: &str,
    collapsed: bool,
) {
    ui.horizontal(|ui| {
        let favorite = state.is_favorite(guide_id);
        let favorite_label = if favorite { "★" } else { "☆" };
        let favorite_color = if favorite {
            Color32::from_rgb(245, 195, 85)
        } else {
            theme::text_faint()
        };
        let star = egui::Button::new(
            RichText::new(favorite_label)
                .size(17.0)
                .color(favorite_color),
        )
        .frame(false);
        if ui
            .add(star)
            .on_hover_text(crate::tr!("tft-comps-toggle-favorite"))
            .clicked()
        {
            state.toggle_favorite(guide_id);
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
        let (glyph, hint) = if collapsed {
            (icon::CHEVRON_DOWN, crate::tr!("tft-comps-expand-card"))
        } else {
            (icon::CHEVRON_UP, crate::tr!("tft-comps-collapse-card"))
        };
        if widgets::icon_button(ui, glyph, 13.0, hint, false).clicked() {
            let mut set = expanded_set(ui.ctx());
            if !set.remove(guide_id) {
                set.insert(guide_id.to_owned());
            }
            store_expanded(ui.ctx(), set);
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

fn tier_pill(ui: &mut egui::Ui, tier: &str, accent: Color32) {
    egui::Frame::new()
        .fill(accent.gamma_multiply(0.17))
        .stroke(Stroke::new(1.0, accent.gamma_multiply(0.38)))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(
                RichText::new(format!("{} TIER", tier.to_ascii_uppercase()))
                    .strong()
                    .size(9.5)
                    .color(accent),
            );
        });
}

fn metadata_chip(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .fill(theme::glass(0.08))
        .corner_radius(5.0)
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(9.5).color(theme::text_dim()));
        });
}

fn three_star_badge(ui: &egui::Ui, portrait: egui::Rect, unit: &Unit) {
    if unit.stars < 3 {
        return;
    }
    let size = (portrait.width() * 0.24).clamp(6.0, 13.0);
    let gap = size * 0.12;
    let width = size * 3.0 + gap * 2.0;
    let center = egui::pos2(portrait.center().x, portrait.top() + size * 0.62);
    let painter = ui.painter();
    painter.rect_filled(
        egui::Rect::from_center_size(center, vec2(width + 6.0, size + 3.0)),
        (size + 3.0) / 2.0,
        Color32::from_black_alpha(150),
    );
    let gold = Color32::from_rgb(255, 205, 64);
    for i in 0..3 {
        let c = egui::pos2(center.x - (size + gap) + i as f32 * (size + gap), center.y);
        let (outer, inner) = (size * 0.5, size * 0.21);
        let points: Vec<egui::Pos2> = (0..10)
            .map(|k| {
                let r = if k % 2 == 0 { outer } else { inner };
                let a = -std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::PI / 5.0;
                egui::pos2(c.x + r * a.cos(), c.y + r * a.sin())
            })
            .collect();
        painter.add(egui::Shape::convex_polygon(points, gold, Stroke::NONE));
    }
}

fn formation_board(
    ui: &mut egui::Ui,
    snapshot: &TftLibrary,
    guide: &Guide,
    cell_size: f32,
    _board_id: &str,
    compact: bool,
) {
    let gap = if compact { 3.0 } else { 5.0 };
    let icon_size = cell_size - if compact { 7.0 } else { 8.0 };
    for row in 0..4_u8 {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;

            if row % 2 == 1 {
                ui.add_space((cell_size + gap) * 0.5);
            }
            for column in 0..7_u8 {
                let index = row * 7 + column;
                let unit = guide
                    .final_comp
                    .iter()
                    .find(|unit| unit.board_index == Some(index));
                board_cell(ui, snapshot, unit, cell_size, icon_size, compact);
            }
        });
        if row < 3 {
            ui.add_space(gap);
        }
    }
}

fn board_cell(
    ui: &mut egui::Ui,
    snapshot: &TftLibrary,
    unit: Option<&Unit>,
    cell_size: f32,
    icon_size: f32,
    compact: bool,
) {
    let item_height = if compact { 18.0 } else { 26.0 };
    let (rect, response) =
        ui.allocate_exact_size(vec2(cell_size, cell_size + item_height), Sense::hover());
    let fill = if unit.is_some() {
        theme::glass(0.13)
    } else {
        theme::glass(0.045)
    };
    let stroke = if unit.is_some() {
        Stroke::new(1.0, theme::glass(0.24))
    } else {
        Stroke::new(1.0, theme::glass(0.075))
    };
    ui.painter()
        .rect(rect, 5.0, fill, stroke, egui::StrokeKind::Inside);

    if let Some(unit) = unit {
        if let Some(api_name) = unit.api_name.as_deref() {
            if let Some(url) = champion_icon_url(api_name) {
                let image_rect = egui::Rect::from_center_size(
                    egui::pos2(rect.center().x, rect.top() + icon_size * 0.52),
                    vec2(icon_size, icon_size),
                );
                egui::Image::from_uri(url)
                    .fit_to_exact_size(vec2(icon_size, icon_size))
                    .corner_radius(4.0)
                    .paint_at(ui, image_rect);
                three_star_badge(ui, image_rect, unit);
            }
            let item_size = if compact { 14.0 } else { 20.0 };
            let item_gap = 1.0;
            let item_count = unit.items.len().min(3);
            let items_width =
                item_count as f32 * item_size + item_count.saturating_sub(1) as f32 * item_gap;
            let item_start = rect.center().x - items_width * 0.5;
            for (item_index, item) in unit.items.iter().take(3).enumerate() {
                if let Some(item_name) = value_api_name(item)
                    && let Some(url) = item_icon_url(item_name)
                {
                    let item_rect = egui::Rect::from_min_size(
                        egui::pos2(
                            item_start + item_index as f32 * (item_size + item_gap),
                            rect.bottom() - item_size - 1.0,
                        ),
                        vec2(item_size, item_size),
                    );
                    egui::Image::from_uri(url)
                        .fit_to_exact_size(vec2(item_size, item_size))
                        .corner_radius(2.0)
                        .paint_at(ui, item_rect);
                }
            }
        }
        if !compact && let Some(api_name) = unit.api_name.as_deref() {
            response.on_hover_text(snapshot.champion_name(api_name));
        }
    }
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
                .inner_margin(egui::Margin::same(18)),
        )
        .backdrop_color(theme::shade(0.58))
        .show(ctx, |ui| {
            ui.set_width(820.0_f32.min((screen.width() - 40.0).max(280.0)));
            ui.set_max_height((screen.height() - 64.0).max(280.0));
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(guide_title(guide))
                            .strong()
                            .size(20.0)
                            .color(theme::text()),
                    );
                    ui.label(
                        RichText::new(crate::tr!("tft-comps-detail-subtitle"))
                            .size(11.5)
                            .color(theme::text_dim()),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::pill(ui, crate::tr!("ui-close"), None, false).clicked() {
                        close = true;
                    }
                    ui.add_space(4.0);
                    copy_team_button(ui, snapshot, guide);
                    ui.add_space(4.0);
                    let favorite_label = if state.is_favorite(&selected) {
                        crate::tr!("tft-comps-favorited")
                    } else {
                        crate::tr!("tft-comps-favorite")
                    };
                    if widgets::pill(ui, favorite_label, None, state.is_favorite(&selected))
                        .clicked()
                    {
                        state.toggle_favorite(&selected);
                    }
                    ui.add_space(4.0);
                    if let Some(tier) = guide.tier.as_deref() {
                        tier_pill(ui, tier, tier_color(tier));
                    }
                });
            });
            ui.add_space(12.0);
            egui::ScrollArea::vertical()
                .max_height((screen.height() - 150.0).max(180.0))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    detail_board_section(ui, snapshot, guide, &selected);
                    ui.add_space(14.0);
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

fn detail_board_section(ui: &mut egui::Ui, snapshot: &TftLibrary, guide: &Guide, id: &str) {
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

    let board_size = ((ui.available_width() - 32.5) / 7.5).clamp(22.0, 58.0);
    let board_width = board_size * 7.5 + 30.0 + 2.5;
    ui.horizontal(|ui| {
        ui.add_space(((ui.available_width() - board_width) * 0.5).max(0.0));
        ui.vertical(|ui| {
            formation_board(ui, snapshot, guide, board_size, id, false);
        });
    });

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
    if let Some(updated) = guide.updated.as_deref().and_then(relative_update) {
        section_heading(ui, crate::tr!("tft-comps-updated-label", when = updated));
        ui.add_space(6.0);
        has_section = true;
    }

    let meta = [
        guide.style.as_deref().filter(|value| !value.is_empty()),
        guide
            .difficulty
            .as_deref()
            .filter(|value| !value.is_empty()),
    ];
    if meta.iter().any(Option::is_some) {
        if has_section {
            ui.add_space(10.0);
        }
        ui.horizontal_wrapped(|ui| {
            for value in meta.into_iter().flatten() {
                let label = if matches!(
                    value.to_ascii_uppercase().as_str(),
                    "EASY" | "MEDIUM" | "HARD"
                ) {
                    difficulty_label(value)
                } else {
                    value.to_owned()
                };
                metadata_chip(ui, &label);
            }
        });
        has_section = true;
    }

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
        has_section = true;
    }

    if let Some(main_augment) = guide.main_augment.as_ref().and_then(value_api_name) {
        if has_section {
            ui.add_space(12.0);
        }
        section_heading(ui, crate::tr!("tft-comps-main-augment"));
        ui.add_space(6.0);
        asset_chip(ui, snapshot, AssetKind::Item, main_augment);
        has_section = true;
    }

    if !grouped_stage_tips(guide).is_empty() {
        if has_section {
            ui.add_space(12.0);
        }
        detail_tips_section(ui, guide);
        has_section = true;
    }

    if let Some(augment_tip) = guide
        .augments_tip
        .as_deref()
        .filter(|tip| !tip.trim().is_empty())
    {
        if has_section {
            ui.add_space(12.0);
        }
        section_heading(ui, crate::tr!("tft-comps-augment-notes"));
        ui.add_space(6.0);
        ui.add(
            egui::Label::new(
                RichText::new(augment_tip)
                    .size(11.5)
                    .color(theme::text_dim()),
            )
            .wrap(),
        );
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

fn detail_tips_section(ui: &mut egui::Ui, guide: &Guide) {
    let groups = grouped_stage_tips(guide);
    if groups.is_empty() {
        return;
    }

    section_heading(ui, crate::tr!("tft-comps-tips"));
    ui.add_space(7.0);

    for (stage, tips) in groups {
        egui::Frame::new()
            .fill(theme::glass(0.055))
            .stroke(Stroke::new(1.0, theme::glass(0.11)))
            .corner_radius(9.0)
            .inner_margin(egui::Margin::symmetric(11, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    metadata_chip_colored(ui, &stage, Color32::from_rgb(123, 160, 222));
                    ui.label(
                        RichText::new(crate::tr!("tft-comps-stage-guide"))
                            .size(10.0)
                            .color(theme::text_faint()),
                    );
                });
                ui.add_space(5.0);
                for (position, (_, text)) in tips.iter().enumerate() {
                    if position > 0 {
                        ui.add_space(5.0);
                        ui.separator();
                        ui.add_space(5.0);
                    }
                    ui.add(
                        egui::Label::new(RichText::new(*text).size(11.5).color(theme::text_dim()))
                            .wrap(),
                    );
                }
            });
        ui.add_space(6.0);
    }
}

fn grouped_stage_tips<'a>(guide: &'a Guide) -> Vec<(String, Vec<(usize, &'a str)>)> {
    let mut groups: Vec<(String, Vec<(usize, &'a str)>)> = Vec::new();
    for (index, tip) in guide.tips.iter().enumerate() {
        let (Some(stage), Some(text)) = (tip.stage.as_deref(), tip.tip.as_deref()) else {
            continue;
        };
        let stage = stage.trim();
        let text = text.trim();
        if stage.is_empty() || text.is_empty() {
            continue;
        }
        if let Some((_, entries)) = groups
            .iter_mut()
            .find(|(existing, _)| existing.eq_ignore_ascii_case(stage))
        {
            entries.push((index, text));
        } else {
            groups.push((stage.to_owned(), vec![(index, text)]));
        }
    }
    groups.sort_by_key(|(stage, _)| stage_sort_key(stage));
    groups
}

fn stage_sort_key(stage: &str) -> (u8, u32, u32, String) {
    let numbers: Vec<u32> = stage
        .split(|character: char| !character.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse().ok())
        .collect();
    match numbers.as_slice() {
        [major, minor, ..] => (0, *major, *minor, stage.to_ascii_lowercase()),
        [major] => (0, *major, 0, stage.to_ascii_lowercase()),
        _ => (1, u32::MAX, u32::MAX, stage.to_ascii_lowercase()),
    }
}

fn section_heading(ui: &mut egui::Ui, title: impl Into<String>) {
    ui.label(
        RichText::new(title)
            .strong()
            .size(12.0)
            .color(theme::text()),
    );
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
        crate::tr!("tft-comps-updated-minutes", count = (seconds / 60).max(1)).to_owned()
    } else if seconds < 86_400 {
        crate::tr!("tft-comps-updated-hours", count = seconds / 3_600).to_owned()
    } else if seconds < 7 * 86_400 {
        crate::tr!("tft-comps-updated-days", count = seconds / 86_400).to_owned()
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

fn source_footer(ui: &mut egui::Ui) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("TFT Academy")
                .size(11.0)
                .color(theme::text_faint()),
        );
        ui.label(
            RichText::new("· Set 19")
                .size(11.0)
                .color(theme::text_faint()),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::{grouped_stage_tips, parse_update, stage_sort_key, style_category};
    use crate::tft::{Guide, Tip};

    #[test]
    fn parses_api_utc_timestamp_with_space_separator() {
        let updated = parse_update("2026-12-06 15:21:10.086Z").expect("valid API timestamp");
        assert_eq!(updated.format("%Y-%m-%d").to_string(), "2026-12-06");
    }

    #[test]
    fn parses_rfc3339_timestamp() {
        let updated = parse_update("2026-12-06T15:21:10.086Z").expect("valid RFC3339 timestamp");
        assert_eq!(updated.format("%Y-%m-%d").to_string(), "2026-12-06");
    }

    #[test]
    fn groups_existing_tips_by_stage_and_skips_incomplete_records() {
        let guide = Guide {
            tips: vec![
                Tip {
                    stage: Some("4-2".to_owned()),
                    tip: Some("Roll down".to_owned()),
                },
                Tip {
                    stage: Some("2-1".to_owned()),
                    tip: Some("Buy units".to_owned()),
                },
                Tip {
                    stage: Some("2-1".to_owned()),
                    tip: Some("Keep pairs".to_owned()),
                },
                Tip {
                    stage: Some("3-2".to_owned()),
                    tip: Some("Level up".to_owned()),
                },
                Tip {
                    stage: None,
                    tip: Some("No stage".to_owned()),
                },
                Tip {
                    stage: Some("4-1".to_owned()),
                    tip: None,
                },
            ],
            ..Default::default()
        };
        let groups = grouped_stage_tips(&guide);
        assert_eq!(
            groups
                .iter()
                .map(|(stage, _)| stage.as_str())
                .collect::<Vec<_>>(),
            vec!["2-1", "3-2", "4-2"]
        );
        assert_eq!(groups[0].1.len(), 2);
        assert_eq!(groups[0].1[0].1, "Buy units");
        assert_eq!(groups[0].1[1].1, "Keep pairs");
    }

    #[test]
    fn stage_sort_keeps_numbered_stages_before_named_stages() {
        assert!(stage_sort_key("2-1") < stage_sort_key("3-2"));
        assert!(stage_sort_key("4-1") < stage_sort_key("4-2"));
        assert!(stage_sort_key("7") < stage_sort_key("Carousel"));
    }

    #[test]
    fn categorizes_real_guide_styles_for_advanced_filters() {
        assert_eq!(style_category("4-Cost Fast 8"), "fast_8");
        assert_eq!(style_category("1-Cost Reroll"), "reroll");
        assert_eq!(style_category("Fast 9"), "fast_9");
        assert_eq!(style_category("Flexible"), "other");
    }
}
