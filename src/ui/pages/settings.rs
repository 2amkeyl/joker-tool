use super::*;

pub(in crate::ui) fn settings_sheet(app: &mut App, ctx: &egui::Context, region: Rect) {
    let e = theme::anim_bool_linear(ctx, "settings-sheet", app.settings_open, 0.16);
    if e <= 0.001 {
        app.settings_page = false;
        return;
    }
    let words: Vec<String> = app
        .settings_query
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    FILTER.set(SettingsFilter {
        words,
        ..Default::default()
    });
    let narrow = region.width() < SETTINGS_NARROW;

    let top = 44.0;
    let sheet = if narrow {
        region.with_min_y(region.top() + top)
    } else {
        let room = Rect::from_min_max(
            pos2(region.left() + 32.0, region.top() + top),
            pos2(region.right() - 32.0, region.bottom() - 20.0),
        );
        Rect::from_center_size(room.center(), room.size().min(SETTINGS_MAX))
    };
    let sheet = sheet.translate(vec2(0.0, (1.0 - theme::ease_out(e)) * 14.0));

    ctx.move_to_top(egui::LayerId::new(
        egui::Order::Middle,
        egui::Id::unique("settings-sheet"),
    ));
    egui::Area::new(egui::Id::unique("settings-sheet"))
        .order(egui::Order::Middle)
        .fixed_pos(region.min)
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_clip_rect(region);

            let scrim = ui.allocate_rect(region, Sense::click());
            ui.painter()
                .rect_filled(region, 0.0, theme::shade(0.45 * e));
            crate::ui::titlebar::drag_area(
                ui,
                Rect::from_min_size(region.min, vec2(region.width(), top)),
                "settings-scrim",
            );
            ui.multiply_opacity(e);
            let frame = crate::ui::notes::surface();
            let [r, g, b, a] = frame.fill.to_srgba_unmultiplied();
            let radius = if narrow {
                egui::CornerRadius {
                    nw: frame.corner_radius.nw,
                    ne: frame.corner_radius.ne,
                    sw: 0,
                    se: 0,
                }
            } else {
                frame.corner_radius
            };
            let frame = frame
                .fill(Color32::from_rgba_unmultiplied(r, g, b, a))
                .corner_radius(radius);
            ui.painter().add(
                if narrow {
                    frame.shadow(egui::epaint::Shadow::NONE)
                } else {
                    frame
                }
                .paint(sheet),
            );

            ui.interact(sheet, ui.scope_id().with("sheet"), Sense::click());
            let line = egui::Stroke::new(1.0, theme::glass(0.07));
            if narrow {
                settings_header(
                    app,
                    ui,
                    Rect::from_min_size(sheet.min, vec2(sheet.width(), SETTINGS_HEAD)),
                    true,
                );
                ui.painter()
                    .hline(sheet.x_range(), sheet.top() + SETTINGS_HEAD, line);
                let below = sheet.with_min_y(sheet.top() + SETTINGS_HEAD + 1.0);
                if app.settings_page && !filtering() {
                    settings_body(app, ui, below);
                } else {
                    let mut search = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(below.shrink2(vec2(16.0, 12.0)))
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    settings_search(app, &mut search);
                    let rest = below.with_min_y(search.min_rect().bottom() + 6.0);
                    if filtering() {
                        settings_body(app, ui, rest);
                    } else {
                        settings_nav(
                            app,
                            &mut ui.new_child(
                                egui::UiBuilder::new().max_rect(rest.shrink2(vec2(10.0, 0.0))),
                            ),
                            true,
                        );
                    }
                }
            } else {
                let nav = sheet.with_max_x(sheet.left() + SETTINGS_NAV);
                let rr = egui::CornerRadius {
                    nw: radius.nw,
                    sw: radius.sw,
                    ne: 0,
                    se: 0,
                };
                ui.painter().rect_filled(nav, rr, theme::glass(0.03));
                ui.painter().vline(nav.right(), nav.y_range(), line);
                let mut side = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(nav.shrink2(vec2(12.0, 14.0)))
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                settings_search(app, &mut side);
                side.add_space(6.0);
                settings_nav(app, &mut side, false);
                let main = sheet.with_min_x(nav.right() + 1.0);
                settings_header(
                    app,
                    ui,
                    Rect::from_min_size(main.min, vec2(main.width(), SETTINGS_HEAD)),
                    false,
                );
                ui.painter()
                    .hline(main.x_range(), main.top() + SETTINGS_HEAD, line);
                settings_body(app, ui, main.with_min_y(main.top() + SETTINGS_HEAD + 1.0));
            }
            if scrim.clicked() {
                app.settings_open = false;
            }
        });
    FILTER.take();
}

pub(super) fn settings_header(app: &mut App, ui: &mut Ui, rect: Rect, narrow: bool) {
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(vec2(if narrow { 10.0 } else { 24.0 }, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let page = if filtering() {
        tr!("settings-search-results")
    } else {
        app.settings_tab.label()
    };
    if !narrow {
        row.label(
            RichText::new(tr!("settings-title"))
                .font(theme::regular(14.5))
                .color(theme::text_dim()),
        );
        widgets::icon_at(
            &row,
            pos2(row.cursor().left() + 11.0, rect.center().y),
            icon::CHEVRON_RIGHT,
            14.0,
            theme::text_faint(),
        );
        row.add_space(22.0);
        row.label(
            RichText::new(page)
                .font(theme::semibold(14.5))
                .color(theme::text()),
        );
    } else if app.settings_page && !filtering() {
        if widgets::icon_button(
            &mut row,
            icon::CHEVRON_LEFT,
            18.0,
            crate::tr!("nav-back"),
            false,
        )
        .clicked()
        {
            app.settings_page = false;
        }
        row.label(
            RichText::new(page)
                .font(theme::bold(17.0))
                .color(theme::text()),
        );
    } else {
        row.add_space(6.0);
        row.label(
            RichText::new(tr!("settings-title"))
                .font(theme::bold(19.0))
                .color(theme::text()),
        );
    }
    row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if widgets::icon_button(ui, icon::X, 16.0, crate::tr!("ui-close"), false).clicked() {
            app.settings_open = false;
        }
        let why = restart_reasons(app);
        if !why.is_empty() {
            ui.add_space(6.0);
            if pill(ui, tr!("settings-restart-to-apply"), None, true)
                .on_hover_text(why.join("\n\n"))
                .clicked()
            {
                app.restart(ui.ctx());
            }
        }
    });
}

pub(super) fn restart_reasons(app: &App) -> Vec<&'static str> {
    use crate::renderer::{self, Renderer};
    let dir = app.backend.data_dir();
    let opengl = renderer::active() == Renderer::OpenGl;
    let mut why = Vec::new();

    if app.wgpu_renderer != (renderer::active() == Renderer::Wgpu) {
        why.push(tr!("settings-renderer-restart-desc"));
    }
    if app.disable_rtss != crate::rtss::active() {
        why.push(tr!("settings-rtss-restart-desc"));
    }

    if opengl
        && crate::backdrop::supported()
        && crate::backdrop::load(dir) != crate::backdrop::active()
    {
        why.push(tr!("settings-window-material-restart-desc"));
    }
    if app.proxy_saved != *crate::proxy::active() {
        why.push(tr!("settings-proxy-restart-desc"));
    }
    why
}

pub(super) fn settings_body(app: &mut App, ui: &mut Ui, rect: Rect) {
    let mut area = egui::ScrollArea::vertical()
        .id_salt((
            "settings",
            if filtering() {
                None
            } else {
                Some(app.settings_tab.label())
            },
        ))
        .auto_shrink(false);

    if let Some(y) = crate::ui::dev_var("YTM_SCROLL").and_then(|v| v.parse::<f32>().ok()) {
        area = area.vertical_scroll_offset(y);
    }
    let mut column = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    column.set_clip_rect(rect.intersect(ui.clip_rect()));
    area.show_viewport(&mut column, |ui, viewport| {
        let w = ui.available_width();
        let col = (w - 48.0).clamp(0.0, SETTINGS_COLUMN);
        let side = ((w - col) / 2.0).min(127.0) as i8;
        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: side,
                right: side,
                top: 0,
                bottom: 0,
            })
            .show(ui, |ui| {
                ui.set_width(col);
                if filtering() {
                    for tab in SettingsTab::ALL {
                        FILTER.with_borrow_mut(|f| f.tab = tab.label());
                        settings_tab(app, ui, tab);
                    }
                    if FILTER.with_borrow(|f| f.total == 0) {
                        ui.add_space(40.0);
                        ui.label(
                            RichText::new(tr!(
                                "settings-no-match",
                                query = app.settings_query.trim()
                            ))
                            .font(theme::regular(14.0))
                            .color(theme::text_dim()),
                        );
                    }
                } else {
                    FILTER.with_borrow_mut(|f| f.tab = app.settings_tab.label());
                    settings_tab(app, ui, app.settings_tab);
                }
                ui.add_space(32.0);
            });

        if !filtering() {
            let h = ui.min_rect().height() + ui.spacing().item_spacing.y;
            let room = settle_room(
                ui.ctx(),
                viewport.bottom() - h,
                (viewport.height() - h).max(0.0),
                h,
            );
            if room > 0.0 {
                ui.add_space(room);
            }
        }
    });
}

pub(super) fn settle_room(ctx: &egui::Context, needed: f32, fill: f32, h: f32) -> f32 {
    #[derive(Clone, Copy, Default)]
    struct Settle {
        h: f32,

        scroll: f32,
        since: f64,
    }
    const SECS: f64 = 0.45;
    let id = egui::Id::unique("settings-settle");
    let now = ctx.input(|i| i.time);
    let mut s = ctx.data(|d| d.get_temp::<Settle>(id)).unwrap_or_default();
    let needed = needed.max(0.0);
    if h < s.h - 0.5 {
        s.scroll = (needed - fill).max(0.0);
        s.since = now;
    }
    s.h = h;
    ctx.data_mut(|d| d.insert_temp(id, s));
    let t = ((now - s.since) / theme::secs(SECS)) as f32;

    let room = (fill + s.scroll * (1.0 - theme::ease_in_out(t.clamp(0.0, 1.0)))).min(needed);
    if t < 1.0 && s.scroll > 0.0 {
        ctx.request_repaint();
    }
    room
}

pub(super) fn settings_open(app: &mut App, tab: SettingsTab) {
    app.settings_tab = tab;
    app.settings_query.clear();
    app.settings_page = true;
}

pub(super) fn settings_tab(app: &mut App, ui: &mut Ui, tab: SettingsTab) {
    match tab {
        SettingsTab::Playback => {
            settings_playback(app, ui);
            settings_content(app, ui);
            settings_tempo(app, ui);
        }
        SettingsTab::Sound => settings_sound(app, ui),
        SettingsTab::Equalizer => settings_equalizer(app, ui),
        SettingsTab::Lyrics => settings_lyrics(app, ui),
        SettingsTab::Discord => crate::ui::presence::settings(app, ui),
        SettingsTab::General => {
            settings_themes(app, ui);
            settings_appearance(app, ui);
            crate::ui::hotkeys::settings_section(app, ui);
            settings_song_info(app, ui);
            settings_window(app, ui);
        }
        SettingsTab::Advanced => {
            settings_advanced(app, ui);
            settings_section(ui, tr!("settings-network"), None, None, |ui| {
                network(app, ui)
            });

            settings_storage(app, ui);
        }
        SettingsTab::About => settings_about(app, ui),
    }
}

pub(super) fn settings_nav(app: &mut App, ui: &mut Ui, chevrons: bool) {
    let accent = app.accent_color();
    let mut pick = None;
    egui::ScrollArea::vertical()
        .id_salt("settings-nav")
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (i, (group, tabs)) in SettingsTab::groups().into_iter().enumerate() {
                let (rect, _) = ui.allocate_exact_size(
                    vec2(ui.available_width(), if i == 0 { 24.0 } else { 34.0 }),
                    Sense::hover(),
                );
                ui.painter().text(
                    pos2(rect.left() + 10.0, rect.bottom() - 7.0),
                    Align2::LEFT_BOTTOM,
                    group,
                    theme::semibold(12.0),
                    theme::text_faint(),
                );
                for &tab in tabs {
                    let selected = !chevrons && !filtering() && tab == app.settings_tab;
                    if settings_nav_row(ui, tab, selected, chevrons, accent).clicked() {
                        pick = Some(tab);
                    }
                }
            }
            ui.add_space(10.0);
        });
    if let Some(t) = pick {
        settings_open(app, t);
    }
}

pub(super) fn settings_nav_row(
    ui: &mut Ui,
    tab: SettingsTab,
    selected: bool,
    chevron: bool,
    accent: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(
        vec2(ui.available_width(), if chevron { 44.0 } else { 32.0 }),
        Sense::click(),
    );
    let resp = named(resp, tab.label()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
    let s = theme::anim_bool(ui.ctx(), resp.id.with("s"), selected, 0.15);
    if h + s > 0.0 {
        ui.painter()
            .rect_filled(rect, 8.0, theme::glass(0.05 * h + 0.09 * s));
    }
    let color = theme::lerp_color(theme::text_dim(), theme::text(), h.max(s));
    tab.paint_icon(
        ui,
        pos2(rect.left() + 20.0, rect.center().y),
        16.0,
        theme::lerp_color(color, accent, s),
    );
    let label = ui
        .painter()
        .with_clip_rect(rect.shrink(2.0).intersect(ui.clip_rect()));
    label.text(
        pos2(rect.left() + 40.0, rect.center().y),
        Align2::LEFT_CENTER,
        tab.label(),
        theme::semibold(13.5),
        color,
    );
    if chevron {
        widgets::icon_at(
            ui,
            pos2(rect.right() - 16.0, rect.center().y),
            icon::CHEVRON_RIGHT,
            15.0,
            theme::text_faint(),
        );
    }
    resp
}

pub(super) fn settings_search(app: &mut App, ui: &mut Ui) {
    let (rect, field) = ui.allocate_exact_size(
        vec2(ui.available_width(), SETTINGS_SEARCH_H),
        Sense::click(),
    );
    let field = field.on_hover_cursor(egui::CursorIcon::Text);
    ui.painter().rect_filled(rect, 9.0, theme::glass(0.07));
    widgets::icon_at(
        ui,
        pos2(rect.left() + 16.0, rect.center().y),
        icon::SEARCH,
        14.0,
        theme::text_dim(),
    );
    let clearable = !app.settings_query.is_empty();
    let end = rect.right() - if clearable { 32.0 } else { 34.0 };
    let inner = Rect::from_min_max(
        pos2(rect.left() + 31.0, rect.top() + 3.0),
        pos2(end, rect.bottom() - 3.0),
    );
    let edit = ui.put(
        inner,
        egui::TextEdit::singleline(&mut app.settings_query)
            .id(egui::Id::unique("settings-search"))
            .hint_text(widgets::ui_text(
                tr!("settings-search-box"),
                egui::TextStyle::Body.resolve(ui.style()),
                theme::text_faint(),
            ))
            .font(theme::regular(13.5))
            .frame(egui::Frame::NONE)
            .align(Align2::LEFT_CENTER)
            .desired_width(inner.width()),
    );
    if clearable {
        let x = Rect::from_center_size(
            pos2(rect.right() - 17.0, rect.center().y),
            Vec2::splat(24.0),
        );
        let resp = named(
            ui.interact(x, ui.scope_id().with("settings-clear"), Sense::click()),
            tr!("settings-clear"),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
        let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.15);
        if h > 0.0 {
            ui.painter()
                .circle_filled(x.center(), 12.0, theme::glass(0.10 * h));
        }
        widgets::icon_at(
            ui,
            x.center(),
            icon::X,
            13.0,
            theme::lerp_color(theme::text_dim(), theme::text(), h),
        );
        if resp.clicked() {
            app.settings_query.clear();
            edit.request_focus();
        }
    } else if !edit.has_focus() {
        let key =
            Rect::from_center_size(pos2(rect.right() - 17.0, rect.center().y), vec2(18.0, 18.0));
        ui.painter().rect_stroke(
            key,
            4.0,
            egui::Stroke::new(1.0, theme::glass(0.16)),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            key.center(),
            Align2::CENTER_CENTER,
            "/",
            theme::semibold(11.0),
            theme::text_faint(),
        );
    }
    if field.clicked()
        || (!ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(egui::Key::Slash)))
    {
        edit.request_focus();
    }

    if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.settings_query.clear();
    }
}

pub(super) fn settings_playback(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("settings-playback"), None, None, |ui| {
        ui.add_enabled_ui(!app.crossfade, |ui| {
            setting_row(
                ui,
                tr!("settings-gapless-playback"),
                Some(tr!("settings-gapless-playback-desc")),
                |ui| {
                    let mut on = app.gapless;
                    if toggle(ui, &mut on, tr!("settings-gapless-playback")).changed() {
                        app.gapless = on;
                        app.set_gapless();
                    }
                },
            );
        });
        divider(ui);
        setting_row(
            ui,
            tr!("settings-crossfade-songs"),
            Some(tr!("settings-crossfade-songs-desc")),
            |ui| {
                if toggle(ui, &mut app.crossfade, tr!("settings-crossfade-songs")).changed() {
                    app.set_crossfade();
                }
            },
        );
        if app.crossfade {
            divider(ui);
            setting_row_wide(ui, tr!("settings-crossfade-length"), None, SLIDER_W, |ui| {
                if seconds_slider(
                    ui,
                    &mut app.crossfade_secs,
                    1..=crate::ui::CROSSFADE_MAX,
                    tr!("settings-crossfade-length"),
                )
                .changed()
                {
                    app.set_crossfade();
                }
            });
            divider(ui);
            setting_row(
                ui,
                tr!("settings-crossfade-when-skipping"),
                Some(tr!("settings-crossfade-when-skipping-desc")),
                |ui| {
                    toggle(
                        ui,
                        &mut app.crossfade_skips,
                        tr!("settings-crossfade-when-skipping"),
                    );
                },
            );
        }
        divider(ui);
        setting_row(
            ui,
            tr!("settings-skip-silence"),
            Some(tr!("settings-skip-silence-desc")),
            |ui| {
                if toggle(ui, &mut app.skip_silence, tr!("settings-skip-silence")).changed() {
                    app.audio.set_skip_silence(app.skip_silence);
                }
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-keep-screen-on"),
            Some(tr!("settings-keep-screen-on-desc")),
            |ui| {
                toggle(ui, &mut app.keep_screen_on, tr!("settings-keep-screen-on"));
            },
        );
    });
}

pub(super) fn settings_content(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("settings-content"), None, None, |ui| {
        setting_row(
            ui,
            tr!("settings-hide-explicit-songs"),
            Some(tr!("settings-hide-explicit-songs-desc")),
            |ui| {
                if toggle(
                    ui,
                    &mut app.hide_explicit,
                    tr!("settings-hide-explicit-songs"),
                )
                .changed()
                {
                    app.set_hide_explicit();
                }
            },
        );
        divider(ui);
        ui.add_enabled_ui(app.hide_explicit, |ui| {
            setting_row(
                ui,
                tr!("settings-use-youtubes-restricted-mode"),
                Some(tr!("settings-use-youtubes-restricted-mode-desc")),
                |ui| {
                    let mut on = app.hide_explicit && app.restricted_mode;
                    if toggle(ui, &mut on, tr!("settings-use-youtubes-restricted-mode")).changed() {
                        app.restricted_mode = on;
                        app.set_hide_explicit();
                    }
                },
            );
        });
    });
}

pub(super) fn settings_sound(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("settings-sound"), None, None, |ui| {
        let desc = normalization_desc(app);
        setting_row(
            ui,
            tr!("settings-volume-normalization"),
            Some(&desc),
            |ui| {
                use crate::audio::Normalize;
                let btn = dropdown_button(
                    ui,
                    app.normalize.label(),
                    120.0,
                    tr!("settings-volume-normalization"),
                );
                widgets::menu_popup(&btn).show(|ui| {
                    widgets::menu_body(ui, 120.0);
                    for level in Normalize::ALL {
                        if option_row(ui, level.label(), level == app.normalize).clicked() {
                            app.normalize = level;
                            app.audio.set_normalize(level);
                            ui.close();
                        }
                    }
                });
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-logarithmic-volume"),
            Some(tr!("settings-logarithmic-volume-desc")),
            |ui| {
                if toggle(ui, &mut app.log_volume, tr!("settings-logarithmic-volume")).changed() {
                    app.audio.set_log_volume(app.log_volume);
                }
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-fade-when-pausing"),
            Some(tr!("settings-fade-when-pausing-desc")),
            |ui| {
                if toggle(ui, &mut app.pause_fade, tr!("settings-fade-when-pausing")).changed() {
                    app.audio.set_pause_fade(app.pause_fade);
                }
            },
        );
        divider(ui);
        stereo_settings(app, ui);
        divider(ui);
        let desc = { tr!("settings-output-device-desc") };
        setting_row(ui, tr!("settings-output-device"), Some(desc), |ui| {
            play_on_picker(app, ui);
        });
    });
}

pub(super) fn settings_storage(app: &mut App, ui: &mut Ui) {
    if let Some(freed) = app.storage.take_freed() {
        app.toast(tr!(
            "settings-cache-cleared",
            size = crate::cache::size_text(freed)
        ));
    }
    let now = ui.input(|i| i.time);
    let size = app.storage.size(ui.ctx(), app.backend.data_dir(), now);
    let clearing = app.storage.clearing();
    settings_section(ui, tr!("settings-storage"), None, None, |ui| {
        let desc = match size {
            _ if clearing => tr!("settings-clearing").to_owned(),
            Some(n) => crate::cache::size_text(n),
            None => tr!("settings-measuring").to_owned(),
        };
        setting_row(ui, tr!("settings-cache"), Some(&desc), |ui| {
            if pill(ui, tr!("settings-clear-cache"), None, false).clicked() && !clearing {
                app.dialog = Some(crate::ui::Dialog::ConfirmClearCache);
            }
        });
    });
}

pub(super) fn settings_lyrics(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("settings-lyrics"), None, None, |ui| {
        setting_row(
            ui,
            tr!("settings-text-size"),
            Some(tr!("settings-text-size-desc")),
            |ui| {
                percent_stepper(
                    ui,
                    &mut app.lyric_prefs.text_scale,
                    crate::ui::lyric_prefs::TEXT_SCALE,
                    tr!("settings-larger"),
                    tr!("settings-smaller"),
                );
            },
        );
        divider(ui);
        use crate::preset::Weight;
        let weight_name = |w: Option<Weight>| match w {
            None => tr!("settings-theme-default"),
            Some(Weight::Light) => tr!("settings-weight-light"),
            Some(Weight::Regular) => tr!("settings-weight-regular"),
            Some(Weight::Medium) => tr!("settings-weight-medium"),
            Some(Weight::Semibold) => tr!("settings-weight-semibold"),
            Some(Weight::Bold) => tr!("settings-weight-bold"),
            Some(Weight::ExtraBold) => tr!("settings-weight-extra-bold"),
        };
        setting_row(
            ui,
            tr!("settings-line-weight"),
            Some(tr!("settings-line-weight-desc")),
            |ui| {
                let now = app.lyric_prefs.weight;
                let btn = dropdown_button(ui, weight_name(now), 160.0, tr!("settings-line-weight"));
                widgets::menu_popup(&btn).show(|ui| {
                    widgets::menu_body(ui, 160.0);
                    for w in std::iter::once(None).chain(Weight::ALL.map(Some)) {
                        if option_row(ui, weight_name(w), w == now).clicked() {
                            app.lyric_prefs.weight = w;
                            ui.close();
                        }
                    }
                });
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-quick-line-changes"),
            Some(tr!("settings-quick-line-changes-desc")),
            |ui| {
                toggle(
                    ui,
                    &mut app.quick_lyric_scroll,
                    tr!("settings-quick-line-changes"),
                );
            },
        );
    });
    settings_section(ui, tr!("settings-lyrics-timing"), None, None, |ui| {
        setting_row(
            ui,
            tr!("settings-timing-offset"),
            Some(tr!("settings-timing-offset-desc")),
            |ui| {
                let v = &mut app.lyric_prefs.global_offset;
                if ui
                    .add(egui::Button::new("+").min_size(vec2(28.0, 26.0)))
                    .on_hover_text(tr!("settings-later"))
                    .clicked()
                {
                    *v = ((*v + 0.1) * 10.0).round() / 10.0;
                }
                ui.label(
                    egui::RichText::new(format!("{:+.1} s", *v).replace("+0.0", "0.0"))
                        .font(theme::semibold(13.0)),
                );
                if ui
                    .add(egui::Button::new("−").min_size(vec2(28.0, 26.0)))
                    .on_hover_text(tr!("settings-earlier"))
                    .clicked()
                {
                    *v = ((*v - 0.1) * 10.0).round() / 10.0;
                }
            },
        );
    });
}

pub(super) fn percent_stepper(
    ui: &mut Ui,
    v: &mut f32,
    (min, max, step): (f32, f32, f32),
    more: &str,
    less: &str,
) {
    let snap = |x: f32| (x * 100.0).round() / 100.0;
    if ui
        .add_enabled(
            *v < max - 0.001,
            egui::Button::new("+").min_size(vec2(28.0, 26.0)),
        )
        .on_hover_text(more)
        .clicked()
    {
        *v = snap(*v + step).min(max);
    }
    ui.label(egui::RichText::new(format!("{:.0}%", *v * 100.0)).font(theme::semibold(13.0)));
    if ui
        .add_enabled(
            *v > min + 0.001,
            egui::Button::new("−").min_size(vec2(28.0, 26.0)),
        )
        .on_hover_text(less)
        .clicked()
    {
        *v = snap(*v - step).max(min);
    }
}

pub(super) fn anim_speed_stepper(ui: &mut Ui, v: &mut f32) {
    let (min, max, step) = theme::ANIM_SPEED_RANGE;
    let snap = |x: f32| (x * 100.0).round() / 100.0;
    if ui
        .add_enabled(
            *v < theme::ANIM_OFF,
            egui::Button::new("+").min_size(vec2(28.0, 26.0)),
        )
        .on_hover_text(tr!("settings-faster"))
        .clicked()
    {
        *v = if *v >= max - 0.001 {
            theme::ANIM_OFF
        } else {
            snap(*v + step).min(max)
        };
    }

    let off = *v >= theme::ANIM_OFF;
    let shown = if off {
        tr!("ui-off").to_owned()
    } else {
        format!("{:.0}%", *v * 100.0)
    };
    ui.label(egui::RichText::new(shown).font(theme::semibold(13.0)));
    if ui
        .add_enabled(
            *v > min + 0.001,
            egui::Button::new("−").min_size(vec2(28.0, 26.0)),
        )
        .on_hover_text(tr!("settings-slower"))
        .clicked()
    {
        *v = if off { max } else { snap(*v - step).max(min) };
    }
}

pub(super) fn settings_themes(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("settings-colours"), None, None, |ui| {
        use crate::ui::AccentSource;
        let has_system = theme::system_accent().is_some();
        let desc = if app.accent_source == AccentSource::File {
            tr!("settings-accent-desc-file").to_owned()
        } else if has_system {
            tr!("settings-accent-desc-windows").to_owned()
        } else {
            tr!("settings-accent-desc").to_owned()
        };
        setting_row(ui, tr!("settings-accent-colour"), Some(&desc), |ui| {
            let btn = dropdown_button(
                ui,
                app.accent_source.label(),
                120.0,
                tr!("settings-accent-colour"),
            );
            let mut pick = None;
            widgets::menu_popup(&btn).show(|ui| {
                widgets::menu_body(ui, 120.0);
                let current = app.accent_source;
                let options = [
                    AccentSource::Theme,
                    AccentSource::System,
                    AccentSource::File,
                    AccentSource::Custom(app.base_accent()),
                ];
                for option in options
                    .into_iter()
                    .filter(|option| has_system || *option != AccentSource::System)
                {
                    let selected =
                        std::mem::discriminant(&option) == std::mem::discriminant(&current);
                    if option_row(ui, option.label(), selected).clicked() {
                        pick = (!selected).then_some(option);
                        ui.close();
                    }
                }
            });
            let mut edit = pick == Some(AccentSource::File);
            if let Some(selected) = pick {
                if selected == AccentSource::File
                    && let Err(error) =
                        theme::ensure_theme_file(&app.theme_file(), app.base_accent())
                {
                    log::warn!(
                        "theme file: couldn't write {}: {error}",
                        app.theme_file().display()
                    );
                }
                app.accent_source = selected;
            }
            if app.accent_source == AccentSource::File {
                ui.add_space(8.0);
                edit |= pill(ui, tr!("settings-edit-file"), None, false).clicked();
            }
            if edit {
                let file = app.theme_file();
                if let Err(error) = theme::ensure_theme_file(&file, app.base_accent()) {
                    log::warn!("theme file: couldn't write {}: {error}", file.display());
                }
                theme::open_in_editor(&file);
            }
            if let AccentSource::Custom(color) = &mut app.accent_source {
                ui.add_space(8.0);
                crate::ui::colorpick::button(ui, color, tr!("settings-custom-accent-colour"));
            }
        });
        divider(ui);
        setting_row(
            ui,
            tr!("settings-accent-coloured-controls"),
            Some(tr!("settings-accent-coloured-controls-desc")),
            |ui| {
                toggle(
                    ui,
                    &mut app.accent_controls,
                    tr!("settings-accent-coloured-controls"),
                );
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-mini"),
            Some(tr!("settings-mini-desc")),
            |ui| {
                toggle(ui, &mut app.mini, tr!("settings-mini"));
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-flat-background"),
            Some(tr!("settings-flat-background-desc")),
            |ui| {
                toggle(ui, &mut app.flat_bg, tr!("settings-flat-background"));

                if app.flat_bg {
                    ui.add_space(8.0);
                    let was = crate::ui::shell::base_color(app);
                    let mut c = was;
                    crate::ui::colorpick::button(
                        ui,
                        &mut c,
                        tr!("settings-flat-background-colour"),
                    );
                    if c != was {
                        app.flat_color = Some(c);
                    }
                }
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-dim-bright-covers"),
            Some(tr!("settings-dim-bright-covers-desc")),
            |ui| {
                toggle(ui, &mut app.dim_bright, tr!("settings-dim-bright-covers"));
            },
        );
    });
}

pub(super) fn settings_appearance(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("settings-appearance"), None, None, |ui| {
        setting_row(
            ui,
            tr!("settings-always-show-seek-knob"),
            Some(tr!("settings-always-show-seek-knob-desc")),
            |ui| {
                toggle(
                    ui,
                    &mut app.seek_knob_always,
                    tr!("settings-always-show-seek-knob"),
                );
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-centered-search-bar"),
            Some(tr!("settings-centered-search-bar-desc")),
            |ui| {
                toggle(
                    ui,
                    &mut app.centered_search_bar,
                    tr!("settings-centered-search-bar"),
                );
            },
        );
        if crate::backdrop::supported() {
            divider(ui);
            settings_backdrop(app, ui);
        }
        divider(ui);
        setting_row(
            ui,
            tr!("settings-background-speed"),
            Some(tr!("settings-background-speed-desc")),
            |ui| {
                percent_stepper(
                    ui,
                    &mut app.bg_speed,
                    crate::ui::shell::BG_SPEED,
                    tr!("settings-faster"),
                    tr!("settings-slower"),
                );
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-background-brightness"),
            Some(tr!("settings-background-brightness-desc")),
            |ui| {
                percent_stepper(
                    ui,
                    &mut app.bg_brightness,
                    crate::ui::shell::BG_BRIGHTNESS,
                    tr!("settings-brighter"),
                    tr!("settings-darker"),
                );
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-frosted-glass"),
            Some(tr!("settings-frosted-glass-desc")),
            |ui| {
                toggle(ui, &mut app.glass_on, tr!("settings-frosted-glass"));
            },
        );

        divider(ui);
        setting_row(
            ui,
            tr!("settings-pulse-with-the-music"),
            Some(tr!("settings-pulse-with-the-music-desc")),
            |ui| {
                toggle(
                    ui,
                    &mut app.reactive_bg,
                    tr!("settings-pulse-with-the-music"),
                );
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-visualizer"),
            Some(tr!("settings-visualizer-desc")),
            |ui| {
                if toggle(ui, &mut app.visualizer, tr!("settings-visualizer")).changed() {
                    app.apply_visualizer();
                }
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-font"),
            Some(tr!("settings-font-desc")),
            |ui| {
                if let Some(name) = font_picker(ui) {
                    theme::set_font_choice(&name);

                    app.chrome_applied = Some(String::new());
                }
            },
        );
        divider(ui);
        settings_zoom(ui);
        divider(ui);
        setting_row(
            ui,
            tr!("settings-animation-speed"),
            Some(tr!("settings-animation-speed-desc")),
            |ui| {
                anim_speed_stepper(ui, &mut app.anim_speed);
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-smooth-scrolling"),
            Some(tr!("settings-smooth-scrolling-desc")),
            |ui| {
                toggle(ui, &mut app.smooth_scroll, tr!("settings-smooth-scrolling"));
            },
        );
    });
}

pub(super) fn settings_zoom(ui: &mut Ui) {
    const STEPS: [f32; 9] = [0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];
    let pct = |z: f32| format!("{}%", (z * 100.0).round() as i32);
    let zoom = ui.ctx().zoom_factor();
    let mut pick = None;
    setting_row(
        ui,
        tr!("settings-zoom"),
        Some(tr!("settings-zoom-desc")),
        |ui| {
            let btn = dropdown_button(ui, &pct(zoom), 120.0, tr!("settings-zoom"));
            widgets::menu_popup(&btn).show(|ui| {
                widgets::menu_body(ui, 120.0);
                for z in STEPS {
                    if option_row(ui, &pct(z), (z - zoom).abs() < 0.005).clicked() {
                        pick = Some(z);
                        ui.close();
                    }
                }
            });
        },
    );
    if let Some(z) = pick {
        ui.ctx().set_zoom_factor(z);
    }
}

pub(super) fn settings_song_info(app: &mut App, ui: &mut Ui) {
    use crate::locale::{self, COUNTRIES};
    let mut pick = app.locale;
    settings_section(ui, tr!("settings-song-info"), None, None, |ui| {
        setting_row(
            ui,
            tr!("settings-song-info-language"),
            Some(tr!("settings-song-info-language-desc")),
            |ui| {
                ui.label(
                    RichText::new(locale::language(locale::CONTENT_LANGUAGE).map_or_else(
                        || locale::CONTENT_LANGUAGE.to_owned(),
                        locale::language_label,
                    ))
                    .font(theme::regular(14.0))
                    .color(theme::text_dim()),
                );
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-song-info-country"),
            Some(tr!("settings-song-info-country-desc")),
            |ui| {
                let current = crate::i18n::country_name(pick.gl);
                let btn = dropdown_button(ui, &current, 210.0, tr!("settings-song-info-country"));
                widgets::menu_popup(&btn).show(|ui| {
                    widgets::menu_body(ui, 260.0);
                    dropdown_list(ui, 320.0, |ui| {
                        for c in COUNTRIES {
                            if option_row(ui, &crate::i18n::country_name(c.0), c.0 == pick.gl)
                                .clicked()
                            {
                                pick.gl = c.0;
                                ui.close();
                            }
                        }
                    });
                });
            },
        );
    });
    if pick != app.locale {
        app.locale = pick;
        app.set_locale();
    }
}

pub(super) fn settings_window(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("settings-window"), None, None, |ui| {
        setting_row(
            ui,
            tr!("settings-open-on"),
            Some(tr!("settings-open-on-desc")),
            |ui| {
                let current = crate::ui::start_page_label(&app.start_page);
                let btn = dropdown_button(ui, &current, 200.0, tr!("settings-open-on"));
                widgets::menu_popup(&btn).show(|ui| {
                    widgets::menu_body(ui, 200.0);
                    for (_, page) in crate::ui::START_PAGES {
                        if option_row(
                            ui,
                            &crate::ui::start_page_label(&page),
                            page == app.start_page,
                        )
                        .clicked()
                        {
                            app.start_page = page;
                            ui.close();
                        }
                    }
                });
            },
        );
        divider(ui);

        if crate::autostart::supported() {
            use crate::autostart::Start;
            let label = |s: Start| match s {
                Start::Off => tr!("settings-autostart-off"),
                Start::Window => tr!("settings-autostart-window"),
                Start::Minimized => tr!("settings-autostart-minimized"),
            };
            setting_row(
                ui,
                tr!("settings-autostart"),
                Some(tr!("settings-autostart-desc")),
                |ui| {
                    let btn =
                        dropdown_button(ui, label(app.autostart), 200.0, tr!("settings-autostart"));
                    widgets::menu_popup(&btn).show(|ui| {
                        widgets::menu_body(ui, 200.0);
                        for s in Start::ALL {
                            if option_row(ui, label(s), s == app.autostart).clicked() {
                                app.set_autostart(s);
                                ui.close();
                            }
                        }
                    });
                },
            );
            if let Some(e) = &app.autostart_error {
                ui.label(
                    RichText::new(e)
                        .font(theme::regular(12.5))
                        .color(theme::RED),
                );
                ui.add_space(8.0);
            }
        }
        divider(ui);
        setting_row(
            ui,
            tr!("settings-minimize-to-tray"),
            Some(tr!("settings-minimize-to-tray-desc")),
            |ui| {
                if toggle(
                    ui,
                    &mut app.minimize_to_tray,
                    tr!("settings-minimize-to-tray"),
                )
                .changed()
                {
                    crate::tray::set_enabled(app.minimize_to_tray);
                }
            },
        );
        divider(ui);
        setting_row(
            ui,
            tr!("settings-collapse-sidebar"),
            Some(tr!("settings-collapse-sidebar-desc")),
            |ui| {
                let mut collapsed = crate::ui::shell::is_rail(app);
                if toggle(ui, &mut collapsed, tr!("settings-collapse-sidebar")).changed() {
                    app.sidebar_collapsed = !app.sidebar_collapsed;
                }
            },
        );
    });
}

pub(super) fn settings_advanced(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("settings-advanced"), None, None, |ui| {
        let api = crate::renderer::api_name();
        let title = tr!("settings-draw-with", api = api);
        let desc = tr!("extra-renderer-desc", api = api);
        setting_row(ui, &title, Some(&desc), |ui| {
            if toggle(ui, &mut app.wgpu_renderer, &title).changed() {
                use crate::renderer::Renderer;
                let r = if app.wgpu_renderer {
                    Renderer::Wgpu
                } else {
                    Renderer::OpenGl
                };
                if let Err(e) = crate::renderer::save(app.backend.data_dir(), r) {
                    log::warn!("renderer: couldn't save the setting: {e}");
                }
            }
        });
        {
            divider(ui);
            let title = tr!("settings-disable-rtss");
            let desc = tr!("settings-disable-rtss-desc");
            setting_row(ui, title, Some(desc), |ui| {
                if toggle(ui, &mut app.disable_rtss, title).changed()
                    && let Err(e) = crate::rtss::save(app.backend.data_dir(), app.disable_rtss)
                {
                    log::warn!("rtss: couldn't save the setting: {e}");
                }
            });
        }
    });
}

pub(super) fn settings_backdrop(app: &mut App, ui: &mut Ui) {
    use crate::backdrop::{self, Backdrop};
    let saved = backdrop::load(app.backend.data_dir());
    let opengl = crate::renderer::active() == crate::renderer::Renderer::OpenGl;
    let desc = if opengl {
        tr!("settings-window-material-desc")
    } else {
        tr!("settings-window-material-desc-needs-opengl")
    };
    let mut pick = None;
    ui.add_enabled_ui(opengl, |ui| {
        setting_row(ui, tr!("settings-window-material"), Some(desc), |ui| {
            let btn = dropdown_button(ui, saved.label(), 160.0, tr!("settings-window-material"));
            widgets::menu_popup(&btn).show(|ui| {
                widgets::menu_body(ui, 160.0);
                for b in Backdrop::ALL {
                    if option_row(ui, b.label(), b == saved).clicked() {
                        pick = Some(b);
                        ui.close();
                    }
                }
            });
        });
    });
    if let Some(b) = pick
        && let Err(e) = backdrop::save(app.backend.data_dir(), b)
    {
        log::warn!("backdrop: couldn't save the setting: {e}");
    }
}

pub(super) fn settings_about(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("settings-about"), None, None, |ui| {
        update_row(app, ui);
        divider(ui);
        setting_row(
            ui,
            tr!("settings-log-files"),
            Some(tr!("settings-log-files-desc")),
            |ui| {
                if pill(ui, tr!("settings-open"), Some(icon::FOLDER_OPEN), false).clicked() {
                    crate::legacy_media::open_dir(&crate::data_dir());
                }
            },
        );
        divider(ui);
        let mut export = false;
        let mut import = false;
        setting_row(
            ui,
            tr!("transfer-settings"),
            Some(tr!("transfer-settings-desc")),
            |ui| {
                export = pill(ui, tr!("transfer-export"), None, false).clicked();
                import = pill(ui, tr!("transfer-import"), None, false).clicked();
            },
        );
        if export {
            crate::ui::transfer::export_settings(app);
        }
        if import {
            let ctx = ui.ctx().clone();
            crate::ui::transfer::import_settings(app, &ctx);
        }
        if !app.queue.hidden.is_empty() {
            divider(ui);
            let count = format!(
                "{}: {}",
                tr!("transfer-hidden-songs"),
                app.queue.hidden.len()
            );
            setting_row(ui, tr!("transfer-unhide"), Some(&count), |ui| {
                if pill(ui, tr!("transfer-unhide"), None, false).clicked() {
                    app.queue.hidden.clear();
                }
            });
        }
    });
    settings_section(ui, tr!("transfer-credits"), None, None, |ui| {
        for (name, what) in CREDITS {
            setting_row(ui, name, Some(what), |_| {});
        }
    });
}

/// Names and licences of the work the app is built on.
const CREDITS: [(&str, &str); 9] = [
    ("Inter", "Font · SIL Open Font License 1.1"),
    ("DM Sans", "Font · SIL Open Font License 1.1"),
    ("Figtree", "Font · SIL Open Font License 1.1"),
    ("Google Sans Flex", "Font · SIL Open Font License 1.1"),
    ("Instrument Sans", "Font · SIL Open Font License 1.1"),
    ("Lucide", "Icons · ISC License"),
    (
        "ytm-rs",
        "Theme and player base · github.com/grapedjuice/ytm-rs · GPL-3.0",
    ),
    ("TFT Academy", "Team comps data · tftacademy.com"),
    (
        "Teamfight Tactics",
        "© Riot Games. Joker Tool is not endorsed by Riot Games.",
    ),
];

pub(super) fn update_row(app: &mut App, ui: &mut Ui) {
    use crate::updater::Status;
    let status = app.updater.status();
    let desc: String = match &status {
        Status::Idle => tr!("settings-update-desc").to_owned(),
        Status::Checking => tr!("settings-update-checking").to_owned(),
        Status::UpToDate => tr!("settings-update-latest").to_owned(),
        Status::Available { version, .. } => {
            tr!("settings-update-available", version = version.as_str())
        }
        Status::Downloading(version) => {
            tr!("settings-update-downloading", version = version.as_str())
        }
        Status::Launched => tr!("settings-update-launching").to_owned(),
        Status::Failed(error) => tr!("settings-update-failed", error = error.as_str()),
    };
    let (mut check, mut install) = (false, false);
    let title = format!("Joker Tool {}", crate::version::build_version());
    setting_row(
        ui,
        title.as_str(),
        Some(desc.as_str()),
        |ui| match &status {
            Status::Available { version, .. } => {
                let label = tr!("settings-update-install", version = version.as_str());
                install = pill(ui, label.as_str(), Some(icon::HISTORY), true).clicked();
            }
            Status::Checking | Status::Downloading(_) | Status::Launched => {
                ui.spinner();
            }
            _ => {
                check =
                    pill(ui, tr!("settings-update-check"), Some(icon::HISTORY), false).clicked();
            }
        },
    );
    if check {
        app.updater.check(&app.backend, ui.ctx(), false);
    }
    if install {
        app.updater.install(&app.backend, ui.ctx());
    }
    if status == Status::Launched {
        app.quit(ui.ctx());
    }
}

pub(super) fn network(app: &mut App, ui: &mut Ui) {
    use crate::proxy::{self, Setting};
    let same = |a: &Setting, b: &Setting| std::mem::discriminant(a) == std::mem::discriminant(b);
    let mut pick = None;
    setting_row(
        ui,
        tr!("settings-proxy"),
        Some(tr!("settings-proxy-desc")),
        |ui| {
            let btn = dropdown_button(ui, app.proxy_mode.label(), 220.0, tr!("settings-proxy"));
            widgets::menu_popup(&btn).show(|ui| {
                widgets::menu_body(ui, 220.0);
                for s in [
                    Setting::System,
                    Setting::Off,
                    Setting::Custom(String::new()),
                ] {
                    if option_row(ui, s.label(), same(&s, &app.proxy_mode)).clicked() {
                        pick = Some(s);
                        ui.close();
                    }
                }
            });
        },
    );
    if let Some(s) = pick {
        app.proxy_error = None;
        *app.proxy_test.lock().unwrap() = None;
        app.proxy_mode = s.clone();

        if !matches!(s, Setting::Custom(_)) {
            match proxy::save(app.backend.data_dir(), &s) {
                Ok(()) => app.proxy_saved = s,
                Err(e) => app.proxy_error = Some(format!("{e:#}")),
            }
        }
    }
    match &app.proxy_mode {
        Setting::System => {
            divider(ui);

            let now = ui.input(|i| i.time);
            let id = egui::Id::unique("windows-proxy-desc");
            let cached = ui
                .data(|d| d.get_temp::<(f64, String)>(id))
                .filter(|(at, _)| now - at < 2.0);
            let desc = if let Some((_, desc)) = cached {
                desc
            } else {
                let desc = match (proxy::system(), true) {
                    (Some(p), true) => {
                        tr!("settings-proxy-windows-uses", proxy = proxy::redact(&p))
                    }
                    (None, true) => tr!("settings-proxy-windows-none").to_owned(),
                    (Some(p), false) => {
                        tr!("settings-proxy-environment-sets", proxy = proxy::redact(&p))
                    }
                    (None, false) => tr!("settings-proxy-environment-none").to_owned(),
                };
                ui.data_mut(|d| d.insert_temp(id, (now, desc.clone())));
                desc
            };
            setting_row(ui, { tr!("settings-windows-proxy") }, Some(&desc), |_| {});
        }
        Setting::Custom(_) if !filter_hit(tr!("settings-proxy-address")) => {}
        Setting::Custom(_) => {
            divider(ui);
            ui.add_space(12.0);
            crate::ui::text_field(
                ui,
                tr!("settings-address"),
                &mut app.proxy_url,
                false,
                "http://127.0.0.1:8080 or socks5://user:pass@host:1080",
            );
            ui.add_space(10.0);
            let custom = Setting::Custom(app.proxy_url.trim().to_owned());
            let saved = app.proxy_saved == custom;
            let mut save = false;
            ui.horizontal(|ui| {
                save = pill(
                    ui,
                    if saved {
                        tr!("settings-saved")
                    } else {
                        tr!("settings-save")
                    },
                    None,
                    !saved,
                )
                .clicked()
                    && !saved;
                ui.add_space(8.0);
                let note = { tr!("settings-proxy-password-note") };
                widgets::note(ui, note, theme::regular(12.5), theme::text_dim());
            });
            if save {
                match proxy::save(app.backend.data_dir(), &custom) {
                    Ok(()) => {
                        app.proxy_saved = custom;
                        app.proxy_error = None;
                    }
                    Err(e) => app.proxy_error = Some(format!("{e:#}")),
                }
            }
            ui.add_space(12.0);
        }
        Setting::Off => {}
    }
    if let Some(e) = &app.proxy_error {
        ui.label(
            RichText::new(e)
                .font(theme::regular(12.5))
                .color(theme::RED),
        );
        ui.add_space(8.0);
    }
    divider(ui);
    let result = app.proxy_test.lock().unwrap().clone();
    let desc = match &result {
        Some(Some((_, msg))) => msg.clone(),
        Some(None) => tr!("settings-checking").to_owned(),
        None => tr!("settings-proxy-test-desc").to_owned(),
    };
    setting_row(ui, tr!("settings-test-connection"), Some(&desc), |ui| {
        if matches!(result, Some(None)) {
            widgets::loader(ui);
        } else if pill(ui, tr!("settings-test"), None, false).clicked() {
            let s = match &app.proxy_mode {
                Setting::Custom(_) => Setting::Custom(app.proxy_url.trim().to_owned()),
                other => other.clone(),
            };
            let (slot, b) = (app.proxy_test.clone(), app.backend.clone());
            *slot.lock().unwrap() = Some(None);
            app.backend.spawn(async move {
                let out = match proxy::test(&s).await {
                    Ok(t) => (
                        true,
                        tr!("settings-test-working", ms = t.as_millis() as u64),
                    ),
                    Err(e) => (false, tr!("settings-test-failed", error = format!("{e:#}"))),
                };
                *slot.lock().unwrap() = Some(Some(out));
                b.wake();
            });
        }
    });
}

pub(super) fn font_picker(ui: &mut Ui) -> Option<String> {
    let current = theme::font_choice();
    let btn = dropdown_button(
        ui,
        if current.is_empty() {
            tr!("settings-themes-font")
        } else {
            &current
        },
        220.0,
        tr!("settings-font"),
    );
    let just_opened = btn.clicked();
    let mut picked = None;
    widgets::menu_popup(&btn).show(|ui| {
        widgets::menu_body(ui, 220.0);
        dropdown_list(ui, 360.0, |ui| {
            let mut row = |ui: &mut Ui, label: &str, value: &str| {
                let on = current.eq_ignore_ascii_case(value);
                let r = option_row(ui, label, on);
                if on && just_opened {
                    r.scroll_to_me(Some(egui::Align::Center));
                }
                if r.clicked() {
                    picked = Some(value.to_owned());
                    ui.close();
                }
            };
            row(ui, tr!("settings-themes-font"), "");
            for name in theme::BUNDLED_FONTS {
                row(ui, name, name);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                widgets::note(
                    ui,
                    tr!("settings-installed-on-this-pc"),
                    theme::semibold(12.0),
                    theme::text_faint(),
                );
            });
            ui.add_space(4.0);
            let ctx = ui.ctx().clone();
            match theme::installed_fonts(move || ctx.request_repaint()) {
                Some(fonts) => {
                    for f in fonts {
                        row(ui, &f.name, &f.name);
                    }
                }
                None => {
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        widgets::note(
                            ui,
                            tr!("settings-looking-for-fonts"),
                            theme::regular(13.0),
                            theme::text_dim(),
                        );
                    });
                }
            }
        });
    });
    picked.filter(|p| *p != current)
}

pub(super) fn system_default() -> &'static str {
    tr!("settings-windows-default")
}

pub(in crate::ui) fn destination_label(app: &App) -> String {
    use crate::destination::Destination;
    match &app.destination {
        Destination::LocalDefault => system_default().to_owned(),
        Destination::LocalDevice(id) => match app.output_devices.iter().find(|d| &d.id == id) {
            Some(d) => d.name.clone(),
            None if app.output_devices.is_empty() => app.destination_name.clone(),
            None => system_default().to_owned(),
        },
    }
}

pub(super) fn play_on_picker(app: &mut App, ui: &mut Ui) {
    let btn = dropdown_button(
        ui,
        &destination_label(app),
        210.0,
        tr!("settings-output-device"),
    );
    let popup = widgets::menu_popup(&btn);
    play_on_menu(app, btn.clicked(), popup, 340.0);
}

pub(in crate::ui) fn play_on_menu(app: &mut App, opened: bool, popup: egui::Popup, width: f32) {
    use crate::destination::Destination;

    if opened {
        let card = match &app.destination {
            Destination::LocalDefault => None,
            Destination::LocalDevice(id) => Some(id.as_str()),
        };
        app.output_devices = crate::audio::output_devices(card);
    }
    let mut pick: Option<(Destination, String)> = None;

    popup
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            widgets::menu_body(ui, width);
            let room = ui.ctx().content_rect().height() - 40.0;
            dropdown_list(ui, room.max(160.0), |ui| {
                crate::ui::nowplaying::menu_caption(ui, tr!("settings-this-computer"));
                let speaker = Some(theme::icon::MONITOR_SPEAKER);

                if option_row_marked(
                    ui,
                    system_default(),
                    speaker,
                    app.destination == Destination::LocalDefault,
                )
                .clicked()
                {
                    pick = Some((Destination::LocalDefault, String::new()));
                    ui.close();
                }
                for d in &app.output_devices {
                    if option_row_marked(
                        ui,
                        &d.name,
                        speaker,
                        app.destination == Destination::LocalDevice(d.id.clone()),
                    )
                    .clicked()
                    {
                        pick = Some((Destination::LocalDevice(d.id.clone()), d.name.clone()));
                        ui.close();
                    }
                }
            });
        });
    if let Some((to, name)) = pick {
        app.audio
            .send(crate::audio::AudioCmd::SetDestination(to.clone()));
        app.destination = to;
        app.destination_name = name;
    }
}

pub(super) fn eq_preset_label(name: &'static str) -> &'static str {
    eq_preset_message(name).unwrap_or(name)
}

pub(super) fn eq_preset_message(name: &str) -> Option<&'static str> {
    Some(match name {
        "Flat" => tr!("settings-eq-flat"),
        "Bass boost" => tr!("settings-eq-bass-boost"),
        "Treble boost" => tr!("settings-eq-treble-boost"),
        "Vocal" => tr!("settings-eq-vocal"),
        "Rock" => tr!("settings-eq-rock"),
        "Pop" => tr!("settings-eq-pop"),
        "Electronic" => tr!("settings-eq-electronic"),
        "Acoustic" => tr!("settings-eq-acoustic"),
        "Classical" => tr!("settings-eq-classical"),
        "Late night" => tr!("settings-eq-late-night"),
        _ => return None,
    })
}

pub(super) fn settings_equalizer(app: &mut App, ui: &mut Ui) {
    use crate::audio::eq;
    settings_section(ui, tr!("settings-equalizer"), None, None, |ui| {
        setting_row(
            ui,
            tr!("settings-equalizer"),
            Some(tr!("settings-equalizer-desc")),
            |ui| {
                if toggle(ui, &mut app.eq_on, tr!("settings-equalizer")).changed() {
                    app.set_eq();
                }
            },
        );
        ui.add_enabled_ui(app.eq_on, |ui| {
            divider(ui);
            setting_row(ui, tr!("settings-preset"), None, |ui| {
                let btn = dropdown_button(
                    ui,
                    eq::preset_name(&app.eq_gains).map_or(tr!("settings-custom"), eq_preset_label),
                    180.0,
                    tr!("settings-equalizer-preset"),
                );
                let mut pick = None;
                widgets::menu_popup(&btn).show(|ui| {
                    widgets::menu_body(ui, 200.0);
                    dropdown_list(ui, 380.0, |ui| {
                        for (name, gains) in &eq::PRESETS {
                            if option_row(ui, eq_preset_label(name), app.eq_gains == *gains)
                                .clicked()
                            {
                                pick = Some(*gains);
                                ui.close();
                            }
                        }
                    });
                });
                if let Some(g) = pick {
                    app.eq_gains = g;
                    app.set_eq();
                }
            });
            if filter_show(ui, tr!("settings-equalizer-search-words")) {
                divider(ui);
                if eq_bands(ui, &mut app.eq_gains) {
                    app.set_eq();
                }
            }
            divider(ui);
            setting_row(
                ui,
                tr!("settings-prevent-clipping"),
                Some(tr!("settings-prevent-clipping-desc")),
                |ui| {
                    if toggle(ui, &mut app.eq_no_clip, tr!("settings-prevent-clipping")).changed() {
                        app.set_eq();
                    }
                },
            );
        });
    });
}

pub(super) fn settings_tempo(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("settings-playback-speed"), None, None, |ui| {
        setting_row(
            ui,
            tr!("settings-playback-speed"),
            Some(tr!("settings-playback-speed-desc")),
            |ui| {
                toggle(ui, &mut app.tempo_on, tr!("settings-playback-speed"));
            },
        );
        ui.add_enabled_ui(app.tempo_on, |ui| {
            use crate::audio::tempo::{MAX_SPEED, MIN_SPEED};
            divider(ui);
            setting_row_wide(ui, tr!("settings-speed"), None, SLIDER_W, |ui| {
                step_slider(
                    ui,
                    &mut app.speed,
                    (MIN_SPEED, MAX_SPEED, 0.05),
                    Some(1.0),
                    times,
                    tr!("settings-speed"),
                );
            });
            divider(ui);
            setting_row(
                ui,
                tr!("settings-keep-pitch"),
                Some(tr!("settings-keep-pitch-desc")),
                |ui| {
                    toggle(ui, &mut app.keep_pitch, tr!("settings-keep-pitch"));
                },
            );
            divider(ui);
            setting_row_wide(
                ui,
                tr!("settings-transpose"),
                Some(tr!("settings-transpose-desc")),
                SLIDER_W,
                |ui| {
                    let mut v = app.transpose as f32;
                    let max = crate::audio::tempo::MAX_SEMITONES as f32;
                    step_slider(
                        ui,
                        &mut v,
                        (-max, max, 1.0),
                        Some(0.0),
                        |v| semitones(v.round() as i32),
                        tr!("settings-transpose"),
                    );
                    app.transpose = v.round() as i32;
                },
            );
        });
    });
}

pub(in crate::ui) fn times(v: f32) -> String {
    format!("{}×", (v * 100.0).round() / 100.0)
}

pub(in crate::ui) fn semitones(n: i32) -> String {
    match n {
        0 => "0".to_owned(),
        n if n > 0 => format!("+{n}"),
        n => format!("\u{2212}{}", -n),
    }
}

pub(super) fn eq_bands(ui: &mut Ui, gains: &mut crate::audio::eq::Gains) -> bool {
    use crate::audio::eq::{BANDS, MAX_DB, response};
    const LABELS: [&str; 10] = [
        "31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k",
    ];
    const NAMES: [&str; 10] = [
        "31 Hz", "62 Hz", "125 Hz", "250 Hz", "500 Hz", "1 kHz", "2 kHz", "4 kHz", "8 kHz",
        "16 kHz",
    ];
    const GUTTER: f32 = 34.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 210.0), Sense::hover());
    let fade = if ui.is_enabled() { 1.0 } else { 0.45 };
    let accent = ui
        .ctx()
        .data(|d| d.get_temp::<Color32>(egui::Id::unique("accent")))
        .unwrap_or(theme::RED);
    let p = ui.painter();
    let top = rect.top() + 26.0;
    let bottom = rect.bottom() - 30.0;
    let mid = (top + bottom) / 2.0;
    let y_of = |db: f32| mid - db / MAX_DB * (bottom - top) / 2.0;
    let col_w = (rect.width() - GUTTER) / BANDS.len() as f32;
    let x_of = |i: f32| rect.left() + GUTTER + col_w * (i + 0.5);
    for (db, text) in [(MAX_DB, "+12"), (0.0, "0"), (-MAX_DB, "−12")] {
        p.text(
            pos2(rect.left(), y_of(db)),
            Align2::LEFT_CENTER,
            text,
            theme::regular(11.5),
            theme::with_alpha(theme::text_dim(), fade),
        );
    }
    p.line_segment(
        [pos2(x_of(-0.5), mid), pos2(x_of(9.5), mid)],
        egui::Stroke::new(1.0, theme::glass(0.10 * fade)),
    );

    let db_at = response(gains);
    let curve: Vec<egui::Pos2> = (0..=180)
        .map(|k| {
            let i = 9.0 * k as f32 / 180.0;
            pos2(x_of(i), y_of(db_at(BANDS[0] * 2f32.powf(i))))
        })
        .collect();
    ui.painter_at(rect).add(egui::Shape::line(
        curve,
        egui::Stroke::new(2.0, theme::with_alpha(accent, 0.55 * fade)),
    ));
    let mut changed = false;
    for (i, g) in gains.iter_mut().enumerate() {
        let x = x_of(i as f32);

        let col = Rect::from_min_max(
            pos2(x - col_w / 2.0, top - 8.0),
            pos2(x + col_w / 2.0, bottom + 8.0),
        );
        let mut resp = ui.interact(
            col,
            ui.scope_id().with(("eq-band", i)),
            Sense::click_and_drag(),
        );
        let name = NAMES[i];
        let old = *g;
        if resp.double_clicked() {
            *g = 0.0;
        } else if let Some(pos) = resp.interact_pointer_pos()
            && (resp.dragged() || resp.clicked())
        {
            *g = (((mid - pos.y) / ((bottom - top) / 2.0) * MAX_DB * 2.0).round() / 2.0)
                .clamp(-MAX_DB, MAX_DB);
        }
        if *g != old {
            changed = true;
            resp.mark_changed();
        }
        let value = *g;
        resp.widget_info(|| egui::WidgetInfo::slider(ui.is_enabled(), value as f64, name));
        let resp = resp.on_hover_cursor(egui::CursorIcon::ResizeVertical);
        let h = theme::anim_bool(
            ui.ctx(),
            resp.id.with("h"),
            resp.hovered() || resp.dragged() || resp.has_focus(),
            0.12,
        );
        let track = Rect::from_center_size(pos2(x, mid), vec2(4.0, bottom - top));
        p.rect_filled(track, 2.0, theme::glass(0.15 * fade));
        let knob = pos2(x, y_of(value));
        p.rect_filled(
            Rect::from_two_pos(pos2(x - 2.0, mid), pos2(x + 2.0, knob.y)),
            2.0,
            theme::with_alpha(accent, fade),
        );
        p.circle_filled(knob + vec2(0.0, 1.0), 7.0 + h, theme::shade(0.25 * fade));
        p.circle_filled(knob, 7.0 + h, theme::with_alpha(Color32::WHITE, fade));
        if h > 0.0 {
            let text = match value {
                0.0 => tr!("settings-0-db").to_owned(),
                v if v > 0.0 => format!("+{v} dB"),
                v => format!("−{} dB", -v),
            };
            p.text(
                pos2(x, rect.top() + 9.0),
                Align2::CENTER_CENTER,
                text,
                theme::semibold(12.0),
                theme::with_alpha(theme::text(), h * fade),
            );
        }
        p.text(
            pos2(x, rect.bottom() - 12.0),
            Align2::CENTER_CENTER,
            LABELS[i],
            theme::regular(12.0),
            theme::with_alpha(theme::text_dim(), fade),
        );
    }
    changed
}

pub(super) fn normalization_desc(app: &App) -> String {
    use crate::audio::Normalize;
    let what = match app.normalize {
        Normalize::Off => return tr!("settings-normalization-off-desc").to_owned(),
        Normalize::Normal => tr!("settings-normalization-normal-desc"),
        Normalize::Quiet => tr!("settings-normalization-quiet-desc"),
    };
    match (
        app.current().is_some(),
        crate::ui::shell::normalization_note(app),
    ) {
        (true, Some(note)) => format!("{what} {note}"),
        _ => what.to_owned(),
    }
}

pub(super) fn stereo_settings(app: &mut App, ui: &mut Ui) {
    use crate::audio::stereo::Crossfeed;
    let before = app.stereo;

    ui.add_enabled_ui(!app.stereo.mono, |ui| {
        setting_row(
            ui,
            tr!("settings-headphone-crossfeed"),
            Some(tr!("settings-headphone-crossfeed-desc")),
            |ui| {
                let shown = if app.stereo.mono {
                    Crossfeed::Off
                } else {
                    app.stereo.crossfeed
                };
                let btn = dropdown_button(
                    ui,
                    shown.label(),
                    120.0,
                    tr!("settings-headphone-crossfeed"),
                );
                widgets::menu_popup(&btn).show(|ui| {
                    widgets::menu_body(ui, 120.0);
                    for c in Crossfeed::ALL {
                        if option_row(ui, c.label(), c == app.stereo.crossfeed).clicked() {
                            app.stereo.crossfeed = c;
                            ui.close();
                        }
                    }
                });
            },
        );
    });
    divider(ui);
    setting_row(
        ui,
        tr!("settings-mono-audio"),
        Some(tr!("settings-mono-audio-desc")),
        |ui| {
            toggle(ui, &mut app.stereo.mono, tr!("settings-mono-audio"));
        },
    );
    divider(ui);
    setting_row_wide(
        ui,
        tr!("settings-balance"),
        Some(tr!("settings-balance-desc")),
        SLIDER_W,
        |ui| {
            let mut b = app.stereo.balance as f32;
            let side = |v: f32| match v {
                0.0 => tr!("settings-centre").to_owned(),
                v if v < 0.0 => format!("L {}", -v),
                v => format!("R {v}"),
            };
            if step_slider(
                ui,
                &mut b,
                (-100.0, 100.0, 5.0),
                Some(0.0),
                side,
                tr!("settings-balance"),
            )
            .changed()
            {
                app.stereo.balance = b as i8;
            }
        },
    );
    if app.stereo != before {
        app.audio.set_stereo(app.stereo);
    }
}

pub(in crate::ui) fn dropdown_button(
    ui: &mut Ui,
    value: &str,
    width: f32,
    name: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    let resp = widgets::named(resp, name).on_hover_cursor(egui::CursorIcon::PointingHand);
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered() || open, 0.12);
    ui.painter()
        .rect_filled(rect, 10.0, theme::glass(0.08 + 0.05 * h));
    widgets::text_at(
        ui,
        pos2(rect.left() + 14.0, rect.center().y - 9.0),
        value,
        theme::regular(14.0),
        theme::text(),
        rect.width() - 44.0,
    );
    let glyph = if open {
        theme::icon::CHEVRON_UP
    } else {
        theme::icon::CHEVRON_DOWN
    };
    widgets::icon_at(
        ui,
        pos2(rect.right() - 18.0, rect.center().y),
        glyph,
        15.0,
        theme::lerp_color(theme::text_dim(), theme::text(), h),
    );
    resp
}

pub(super) fn dropdown_list(ui: &mut Ui, max_height: f32, add: impl FnOnce(&mut Ui)) {
    let key = ui.scope_id().with("overflows");
    let overflows = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    let scroll = &mut ui.spacing_mut().scroll;
    scroll.bar_width = 6.0;
    let gutter = scroll.bar_width + scroll.bar_outer_margin + 2.0;
    let out = egui::ScrollArea::vertical()
        .max_height(max_height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if overflows {
                ui.set_max_width(ui.available_width() - gutter);
            }
            add(ui);
        });
    ui.data_mut(|d| d.insert_temp(key, out.content_size.y > out.inner_rect.height() + 0.5));
}

pub(in crate::ui) fn option_row(ui: &mut Ui, label: &str, selected: bool) -> egui::Response {
    option_row_marked(ui, label, None, selected)
}

pub(super) fn option_row_marked(
    ui: &mut Ui,
    label: &str,
    mark: Option<char>,
    selected: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    let resp = widgets::named(resp, label).on_hover_cursor(egui::CursorIcon::PointingHand);
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
    if h > 0.0 || selected {
        ui.painter().rect_filled(
            rect,
            theme::menu_item_radius(),
            theme::glass(0.05 * selected as u8 as f32 + 0.08 * h),
        );
    }
    let font = if selected {
        theme::semibold(14.0)
    } else {
        theme::regular(14.0)
    };
    let mut x = rect.left() + 12.0;
    if let Some(m) = mark {
        widgets::icon_at(
            ui,
            pos2(x + 8.0, rect.center().y),
            m,
            15.0,
            theme::text_dim(),
        );
        x += 26.0;
    }
    widgets::text_at(
        ui,
        pos2(x, rect.center().y - 9.0),
        label,
        font,
        theme::text(),
        rect.right() - 32.0 - x,
    );
    if selected {
        widgets::icon_at(
            ui,
            pos2(rect.right() - 16.0, rect.center().y),
            theme::icon::CHECK,
            15.0,
            theme::text(),
        );
    }
    resp
}

pub(in crate::ui) fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub(in crate::ui) fn section_label(ui: &mut Ui, title: &str, value: Option<&str>) {
    ui.add_space(30.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    section_heading(ui, rect, title, value);
    ui.add_space(10.0);
}

pub(super) fn section_heading(ui: &Ui, rect: Rect, title: &str, value: Option<&str>) {
    ui.painter().text(
        pos2(rect.left() + 2.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        theme::bold(17.0),
        theme::text(),
    );
    if let Some(v) = value {
        ui.painter().text(
            pos2(rect.right() - 2.0, rect.center().y),
            Align2::RIGHT_CENTER,
            v,
            theme::semibold(13.0),
            theme::text_dim(),
        );
    }
}

pub(super) fn settings_value(value: Option<&str>) -> Option<String> {
    FILTER.with_borrow(|f| {
        if f.words.is_empty() {
            value.map(str::to_owned)
        } else {
            Some(f.tab.to_owned())
        }
    })
}

pub(super) fn settings_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::glass_panel(0.06))
        .stroke(egui::Stroke::new(1.0, theme::glass_panel(0.05)))
        .corner_radius(theme::panel_radius())
        .inner_margin(egui::Margin::symmetric(20, 6))
}

pub(in crate::ui) fn settings_card(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    settings_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        body(ui);
    });
}

pub(crate) fn settings_section(
    ui: &mut Ui,
    title: &str,
    value: Option<&str>,
    note: Option<&str>,
    body: impl FnOnce(&mut Ui),
) {
    if !filtering() {
        if FILTER.with_borrow(|f| f.tab == title) {
            ui.add_space(24.0);
        } else {
            section_label(ui, title, value);
        }
        if let Some(n) = note {
            widgets::note(ui, n, theme::regular(13.0), theme::text_dim());
            ui.add_space(12.0);
        }
        settings_card(ui, body);
        return;
    }
    FILTER.with_borrow_mut(|f| {
        f.section = title.to_owned();
        f.in_section = 0;
    });

    const HEADING: f32 = 60.0;
    let area = ui.available_rect_before_wrap();
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("settings-section", title))
            .max_rect(area)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.add_space(HEADING);
    let mut card = settings_frame().begin(&mut child);
    let w = card.content_ui.available_width();
    card.content_ui.set_width(w);
    body(&mut card.content_ui);
    if FILTER.with_borrow(|f| f.in_section > 0) {
        card.end(&mut child);
        let heading = Rect::from_min_size(
            pos2(area.left(), area.top() + 30.0),
            vec2(area.width(), 20.0),
        );
        section_heading(
            ui,
            heading,
            title,
            settings_value(value).as_deref().filter(|v| *v != title),
        );
        ui.advance_cursor_after_rect(child.min_rect());
    }
}

pub(crate) fn setting_row(
    ui: &mut Ui,
    title: &str,
    desc: Option<&str>,
    control: impl FnOnce(&mut Ui),
) {
    setting_row_wide(ui, title, desc, 210.0, control);
}

pub(crate) fn setting_row_wide(
    ui: &mut Ui,
    title: &str,
    desc: Option<&str>,
    control_w: f32,
    control: impl FnOnce(&mut Ui),
) {
    setting_row_response(ui, title, desc, control_w, control);
}

pub(super) fn setting_row_response(
    ui: &mut Ui,
    title: &str,
    desc: Option<&str>,
    control_w: f32,
    control: impl FnOnce(&mut Ui),
) -> Option<egui::Response> {
    if !filter_show(ui, &format!("{title} {}", desc.unwrap_or_default())) {
        return None;
    }
    let w = ui.available_width();

    let drawn = ui.scope_id().with(("setting-control", title));
    let control_w = control_w.max(ui.data(|d| d.get_temp::<f32>(drawn)).unwrap_or(0.0));
    let text_w = (w - control_w - 20.0).max(200.0);
    let base = widgets::ui_base();
    let title_g = widgets::galley_based(
        ui,
        title,
        theme::semibold(14.5),
        theme::text(),
        text_w,
        base,
    );

    let desc_g = desc.map(|d| {
        widgets::galley_wrapped_based(
            ui,
            d,
            theme::regular(12.5),
            theme::text_dim(),
            text_w,
            3 * (1 + d.matches('\n').count()),
            base,
        )
    });
    let text_h = title_g.size().y + desc_g.as_ref().map_or(0.0, |g| g.size().y + 3.0);
    let h = (text_h + 26.0).max(58.0);
    let (rect, row) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let fade = if ui.is_enabled() { 1.0 } else { 0.45 };
    let top = rect.center().y - text_h / 2.0;

    let x = |g: &egui::Galley| {
        if base.is_some() {
            rect.left() + text_w - g.size().x
        } else {
            rect.left()
        }
    };
    let title_pos = pos2(x(&title_g), top);
    widgets::galley_tipped(
        ui,
        title_pos,
        title_g.clone(),
        theme::with_alpha(theme::text(), fade),
        title,
    );
    if let (Some(d), Some(g)) = (desc, desc_g) {
        let desc_pos = pos2(x(&g), top + title_g.size().y + 3.0);
        widgets::galley_tipped(
            ui,
            desc_pos,
            g,
            theme::with_alpha(theme::text_dim(), fade),
            d,
        );
    }
    let ctl = Rect::from_min_max(pos2(rect.left() + text_w + 20.0, rect.top()), rect.max);
    let mut cui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(ctl)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    control(&mut cui);
    let used = cui.min_rect().width();
    if used > control_w + 0.5 {
        ui.data_mut(|d| d.insert_temp(drawn, used));
        ui.ctx().request_repaint();
    }
    Some(row)
}

pub(in crate::ui) fn divider(ui: &mut Ui) {
    if !filtering() {
        divider_line(ui);
    }
}

pub(super) fn divider_line(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, 0.0, theme::glass_panel(0.07));
}

pub(crate) fn toggle(ui: &mut Ui, on: &mut bool, name: &str) -> egui::Response {
    let tl = crate::preset::active().app.toggle_look;
    let [tw, th] = tl.size.unwrap_or([44.0, 26.0]);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(tw, th), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let value = *on;
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), value, name)
    });
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let t = theme::anim_bool(ui.ctx(), resp.id.with("t"), value, 0.16);
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
    let accent = ui
        .ctx()
        .data(|d| d.get_temp::<Color32>(egui::Id::unique("accent")))
        .unwrap_or(theme::RED);
    let fade = if ui.is_enabled() { 1.0 } else { 0.4 };
    let off = theme::glass(0.16 + 0.06 * h);
    let off = if tl.outline {
        Color32::TRANSPARENT
    } else {
        off
    };
    ui.painter().rect_filled(
        rect,
        th / 2.0,
        theme::with_alpha(theme::lerp_color(off, accent, t), fade),
    );
    if tl.outline && t < 1.0 {
        let line = match tl.off_outline {
            Some([px, a]) => egui::Stroke::new(
                px,
                theme::with_alpha(
                    if theme::light() {
                        Color32::BLACK
                    } else {
                        Color32::WHITE
                    },
                    a * (1.0 - t) * fade,
                ),
            ),
            None => egui::Stroke::new(1.5, theme::with_alpha(theme::text_dim(), (1.0 - t) * fade)),
        };
        ui.painter()
            .rect_stroke(rect, th / 2.0, line, egui::StrokeKind::Inside);
    }
    if tl.on_outline && t > 0.0 {
        ui.painter().rect_filled(
            rect,
            th / 2.0,
            theme::with_alpha(theme::shade(1.0), t * fade),
        );
        ui.painter().rect_stroke(
            rect,
            th / 2.0,
            egui::Stroke::new(2.0, theme::with_alpha(Color32::WHITE, t * fade)),
            egui::StrokeKind::Inside,
        );
    }
    let knob_r = tl.knob.unwrap_or(20.0) / 2.0;
    let knob = pos2(
        egui::lerp(rect.left() + th / 2.0..=rect.right() - th / 2.0, t),
        rect.center().y,
    );
    ui.painter()
        .circle_filled(knob + vec2(0.0, 1.0), knob_r, theme::shade(0.25 * fade));

    let pale = accent.r() as u32 + accent.g() as u32 + accent.b() as u32 > 620 && !tl.on_outline;
    let on_knob = if pale {
        Color32::from_gray(24)
    } else {
        Color32::WHITE
    };
    ui.painter().circle_filled(
        knob,
        knob_r,
        theme::with_alpha(
            if tl.outline && t < 0.5 {
                theme::text_dim()
            } else if t < 0.5 {
                Color32::WHITE
            } else {
                on_knob
            },
            fade,
        ),
    );
    resp
}

pub(super) fn seconds_slider(
    ui: &mut Ui,
    v: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    name: &str,
) -> egui::Response {
    let mut f = *v as f32;
    let resp = step_slider(
        ui,
        &mut f,
        (*range.start() as f32, *range.end() as f32, 1.0),
        None,
        |v| format!("{v} s"),
        name,
    );
    *v = f as u32;
    resp
}

pub(super) fn step_slider(
    ui: &mut Ui,
    v: &mut f32,
    range: (f32, f32, f32),
    from: Option<f32>,
    text: impl Fn(f32) -> String,
    name: &str,
) -> egui::Response {
    step_slider_home(ui, v, range, from, from, text, name)
}

pub(super) fn step_slider_home(
    ui: &mut Ui,
    v: &mut f32,
    (lo, hi, step): (f32, f32, f32),
    fill_from: Option<f32>,
    home: Option<f32>,
    text: impl Fn(f32) -> String,
    name: &str,
) -> egui::Response {
    let label = |ui: &mut Ui, g: std::sync::Arc<egui::Galley>, w: Option<f32>, color: Color32| {
        let (rect, _) = ui.allocate_exact_size(vec2(w.unwrap_or(g.size().x), 26.0), Sense::hover());
        ui.painter().galley(
            pos2(
                rect.right() - g.size().x,
                rect.center().y - g.size().y / 2.0,
            ),
            g,
            color,
        );
    };
    let end = |ui: &Ui, v: f32| {
        widgets::galley(ui, &text(v), theme::regular(12.0), theme::text_dim(), 60.0)
    };
    let (hi_g, lo_g) = (end(ui, hi), end(ui, lo));
    label(
        ui,
        widgets::galley(ui, &text(*v), theme::semibold(13.0), theme::text(), 60.0),
        Some(40.0),
        theme::text(),
    );
    ui.add_space(6.0);
    label(ui, hi_g, None, theme::text_dim());

    let width = (ui.available_width() - lo_g.size().x - 2.0 * ui.spacing().item_spacing.x)
        .clamp(60.0, 170.0);
    let resp = slider_track_home(ui, v, (lo, hi, step), fill_from, home, width, name);
    label(ui, lo_g, None, theme::text_dim());
    resp
}

pub(super) const SLIDER_W: f32 = 310.0;

pub(in crate::ui) fn slider_track(
    ui: &mut Ui,
    v: &mut f32,
    range: (f32, f32, f32),
    from: Option<f32>,
    width: f32,
    name: &str,
) -> egui::Response {
    slider_track_home(ui, v, range, from, from, width, name)
}

pub(in crate::ui) fn slider_track_home(
    ui: &mut Ui,
    v: &mut f32,
    (lo, hi, step): (f32, f32, f32),
    fill_from: Option<f32>,
    home: Option<f32>,
    width: f32,
    name: &str,
) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width, 26.0), Sense::click_and_drag());
    let track = Rect::from_center_size(rect.center(), vec2(rect.width() - 16.0, 4.0));
    let old = *v;

    if let Some(home) = home.filter(|_| resp.double_clicked()) {
        *v = home;
    } else if let Some(p) = resp.interact_pointer_pos()
        && (resp.dragged() || resp.clicked())
    {
        let t = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
        *v = (((lo + t * (hi - lo)) / step).round() * step).clamp(lo, hi);
    }
    if *v != old {
        resp.mark_changed();
    }
    let value = *v;
    resp.widget_info(|| egui::WidgetInfo::slider(ui.is_enabled(), value as f64, name));
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let h = theme::anim_bool(
        ui.ctx(),
        resp.id.with("h"),
        resp.hovered() || resp.dragged(),
        0.12,
    );
    let accent = ui
        .ctx()
        .data(|d| d.get_temp::<Color32>(egui::Id::unique("accent")))
        .unwrap_or(theme::RED);
    let x = |v: f32| egui::lerp(track.left()..=track.right(), (v - lo) / (hi - lo));
    let knob = pos2(x(value), track.center().y);
    let from = x(fill_from.unwrap_or(lo));
    ui.painter().rect_filled(track, 2.0, theme::glass(0.15));
    ui.painter().rect_filled(
        Rect::from_min_max(
            pos2(from.min(knob.x), track.min.y),
            pos2(from.max(knob.x), track.max.y),
        ),
        2.0,
        accent,
    );
    ui.painter()
        .circle_filled(knob + vec2(0.0, 1.0), 7.0 + h, theme::shade(0.25));
    ui.painter().circle_filled(knob, 7.0 + h, Color32::WHITE);
    resp
}

pub(in crate::ui) fn keycap(ui: &Ui, right: egui::Pos2, key: &str) -> f32 {
    let g = widgets::galley(ui, key, theme::semibold(12.5), theme::text(), 200.0);
    let size = vec2((g.size().x + 18.0).max(30.0), 26.0);
    let rect = Rect::from_min_size(pos2(right.x - size.x, right.y - size.y / 2.0), size);
    ui.painter().rect_filled(rect, 7.0, theme::glass(0.08));
    ui.painter().rect_stroke(
        rect,
        7.0,
        egui::Stroke::new(1.0, theme::glass(0.12)),
        egui::StrokeKind::Inside,
    );
    ui.painter().rect_filled(
        Rect::from_min_max(
            pos2(rect.left() + 2.0, rect.bottom() - 2.0),
            pos2(rect.right() - 2.0, rect.bottom()),
        ),
        2.0,
        theme::shade(0.25),
    );
    ui.painter()
        .galley(rect.center() - g.size() / 2.0, g, theme::text());
    rect.left()
}
