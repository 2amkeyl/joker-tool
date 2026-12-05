use egui::{Color32, Ui};

use crate::model::Target;
use crate::theme;
use crate::ytm::Duplicates;

use super::{Action, App, BackupPrompt, Dialog, Page, notes, pages, widgets};

impl App {
    pub(super) fn draw_dialog(&mut self, ctx: &egui::Context) {
        if self.dialog.is_none() && self.backup_prompt == BackupPrompt::Open {
            if self.backup_stream {
                self.backup_prompt = BackupPrompt::Hidden;
            } else {
                self.backup_stream_dialog(ctx);
                return;
            }
        }
        if let Some(Dialog::ConfirmClearCache) = &self.dialog {
            let body = match self.storage.known() {
                Some(n) => crate::tr!("dialog-cache-freed-size", size = crate::cache::size_text(n)),
                None => crate::tr!("dialog-cache-frees-space").to_owned(),
            };
            match confirm(
                ctx,
                crate::tr!("dialog-clear-cache-title"),
                &body,
                crate::tr!("settings-clear"),
                crate::tr!("settings-clear-cache"),
            ) {
                Some(true) => {
                    self.clear_cache(ctx);
                    self.dialog = None;
                }
                Some(false) => self.dialog = None,
                None => {}
            }
            return;
        }
        if let Some(Dialog::ConfirmDelete { id, title }) = &self.dialog {
            let (id, title) = (id.clone(), title.clone());
            let body = crate::tr!("dialog-delete-playlist-body", title = title.as_str());
            match confirm(
                ctx,
                crate::tr!("dialog-delete-playlist-title"),
                &body,
                crate::tr!("ui-delete"),
                crate::tr!("dialog-delete-playlist"),
            ) {
                Some(true) => {
                    self.dialog = None;
                    if let Some(local_id) = id.strip_prefix(crate::library::PLAYLIST_PREFIX)
                        && self.local_library.delete_playlist(local_id)
                    {
                        self.persist_local_library();
                        self.sync_local_library();
                        self.go(Page::Library(super::LibTab::Playlists));
                    }
                }
                Some(false) => self.dialog = None,
                None => {}
            }
            return;
        }
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let accent = self.accent_color();
        let mut done = false;
        let heading = match &dialog {
            Dialog::PickPlaylist { .. } => crate::tr!("ui-add-playlist"),
            Dialog::NewPlaylist { .. } => crate::tr!("ui-new-playlist"),
            Dialog::EditPlaylist { .. } => crate::tr!("dialog-edit-playlist"),
            Dialog::ConfirmDelete { .. } => crate::tr!("dialog-delete-playlist"),
            Dialog::ConfirmClearCache => crate::tr!("settings-clear-cache"),
        };

        let modal_id = egui::Id::unique((
            "playlist-dialog",
            match &dialog {
                Dialog::PickPlaylist { .. } => 0,
                Dialog::NewPlaylist { .. } => 1,
                Dialog::EditPlaylist { .. } => 2,
                Dialog::ConfirmDelete { .. } | Dialog::ConfirmClearCache => 6,
            },
        ));

        widgets::modal_extras(ctx, modal_id);
        let modal = egui::Modal::new(modal_id)
            .frame(notes::surface())
            .backdrop_color(theme::shade(0.55))
            .show(ctx, |ui| {
                ui.set_width(440.0_f32.min(ctx.content_rect().width() - 48.0));
                egui::Frame::new()
                    .inner_margin(egui::Margin {
                        left: 26,
                        right: 26,
                        top: 24,
                        bottom: 22,
                    })
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                        ui.label(
                            egui::RichText::new(heading)
                                .font(theme::bold(22.0))
                                .color(theme::text()),
                        );
                        ui.add_space(18.0);
                        match &mut dialog {
                            Dialog::PickPlaylist { tracks, query } => {
                                if dialog_row(
                                    ui,
                                    None,
                                    Some(theme::icon::LIST_PLUS),
                                    crate::tr!("ui-new-playlist"),
                                ) {
                                    self.actions.push(Action::NewPlaylist(tracks.clone()));
                                    done = true;
                                }
                                ui.add_space(6.0);
                                pages::divider(ui);
                                ui.add_space(6.0);
                                let cards = self
                                    .library
                                    .as_ref()
                                    .map(|l| l.playlists.clone())
                                    .unwrap_or_default();
                                let order = super::collections::pinned_first(
                                    &self.pinned,
                                    &cards,
                                    0..cards.len(),
                                );
                                let changed = search_field(ui, query);
                                ui.add_space(6.0);
                                let mut shown = 0;

                                let mut list = egui::ScrollArea::vertical()
                                    .max_height(340.0)
                                    .min_scrolled_height(340.0)
                                    .auto_shrink([false, true]);
                                if changed {
                                    list = list.vertical_scroll_offset(0.0);
                                }
                                list.show(ui, |ui| {
                                    for card in order.into_iter().map(|i| &cards[i]) {
                                        if let Target::Playlist(id) = &card.target {
                                            if !id.starts_with(crate::library::PLAYLIST_PREFIX)
                                                || !(query.trim().is_empty()
                                                    || super::find::has_words(&card.title, query))
                                            {
                                                continue;
                                            }
                                            shown += 1;

                                            if ui
                                                .push_id(id, |ui| {
                                                    dialog_row(
                                                        ui,
                                                        Some(&card.thumbs),
                                                        None,
                                                        &card.title,
                                                    )
                                                })
                                                .inner
                                            {
                                                self.add_to_playlist(
                                                    id.clone(),
                                                    tracks,
                                                    Duplicates::Ask,
                                                );
                                                done = true;
                                            }
                                        }
                                    }
                                });
                                if shown == 0 && !query.trim().is_empty() {
                                    ui.add_space(10.0);
                                    ui.label(
                                        egui::RichText::new(crate::tr!("nav-no-results"))
                                            .font(theme::regular(14.0))
                                            .color(theme::text_dim()),
                                    );
                                }
                            }
                            Dialog::NewPlaylist { title, tracks } => {
                                let name = text_field(
                                    ui,
                                    crate::tr!("dialog-name"),
                                    title,
                                    false,
                                    crate::tr!("dialog-my-playlist"),
                                );
                                if ui.memory(|m| m.focused().is_none()) {
                                    name.request_focus();
                                }
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(crate::tr!("dialog-private-desc"))
                                        .font(theme::regular(12.5))
                                        .color(theme::text_faint()),
                                );
                                ui.add_space(24.0);
                                let enter = name.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                let (ok, _, cancel) = dialog_buttons(
                                    ui,
                                    crate::tr!("ui-create"),
                                    None,
                                    !title.trim().is_empty(),
                                    accent,
                                );
                                if (ok || enter) && !title.trim().is_empty() {
                                    let local_id =
                                        self.local_library.create_playlist(title, tracks.clone());
                                    self.persist_local_library();
                                    self.sync_local_library();
                                    self.toast("Đã tạo playlist".to_owned());
                                    self.go(Page::Playlist(format!(
                                        "{}{}",
                                        crate::library::PLAYLIST_PREFIX,
                                        local_id
                                    )));
                                    done = true;
                                }
                                done |= cancel;
                            }
                            Dialog::EditPlaylist { id, title, .. } => {
                                text_field(
                                    ui,
                                    crate::tr!("dialog-name"),
                                    title,
                                    false,
                                    crate::tr!("dialog-playlist-name"),
                                );
                                ui.add_space(24.0);
                                let (ok, _, cancel) = dialog_buttons(
                                    ui,
                                    crate::tr!("settings-save"),
                                    None,
                                    !title.trim().is_empty(),
                                    accent,
                                );
                                if ok {
                                    if let Some(local_id) =
                                        id.strip_prefix(crate::library::PLAYLIST_PREFIX)
                                    {
                                        match self.local_library.rename_playlist(local_id, title) {
                                            Ok(()) => {
                                                self.persist_local_library();
                                                self.sync_local_library();
                                                self.toast("Đã đổi tên playlist".to_owned());
                                            }
                                            Err(error) => self.toast(format!(
                                                "Không thể đổi tên playlist: {error}"
                                            )),
                                        }
                                    }
                                    done = true;
                                }
                                done |= cancel;
                            }
                            Dialog::ConfirmDelete { .. } | Dialog::ConfirmClearCache => {
                                unreachable!("drawn by confirm")
                            }
                        }
                    });
            });
        let dismissed = modal.should_close() || ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if !done && !dismissed {
            self.dialog = Some(dialog);
        }
    }

    fn backup_stream_dialog(&mut self, ctx: &egui::Context) {
        let id = egui::Id::unique("backup-stream-dialog");
        widgets::modal_extras(ctx, id);
        let modal = egui::Modal::new(id)
            .frame(notes::surface())
            .backdrop_color(theme::shade(0.55))
            .show(ctx, |ui| {
                ui.set_width(400.0_f32.min(ctx.content_rect().width() - 48.0));
                egui::Frame::new()
                    .inner_margin(egui::Margin {
                        left: 26,
                        right: 26,
                        top: 24,
                        bottom: 22,
                    })
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(tr!("settings-backup-stream-prompt-title"))
                                .font(theme::bold(22.0))
                                .color(theme::text()),
                        );
                        ui.add_space(10.0);
                        let body = tr!("settings-backup-stream-prompt-body");
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(body)
                                    .font(theme::regular(14.0))
                                    .color(theme::text_dim()),
                            )
                            .wrap(),
                        );
                        ui.add_space(22.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let enable = widgets::pill(
                                ui,
                                tr!("settings-backup-stream-prompt-enable"),
                                None,
                                true,
                            )
                            .clicked();
                            let open = widgets::pill(
                                ui,
                                tr!("settings-backup-stream-prompt-settings"),
                                None,
                                false,
                            )
                            .clicked();
                            let dismiss = widgets::pill(
                                ui,
                                tr!("settings-backup-stream-prompt-dismiss"),
                                None,
                                false,
                            )
                            .clicked();
                            (enable, open, dismiss)
                        })
                        .inner
                    })
                    .inner
            });
        let (enable, open, dismiss) = modal.inner;
        let pressed_outside = modal.is_top_modal && ctx.input(|input| {
            input.events.iter().any(|event| {
                matches!(event, egui::Event::PointerButton { pos, pressed: true, .. } if !modal.response.rect.contains(*pos))
            })
        });
        if enable || open || dismiss || pressed_outside || modal.should_close() {
            self.backup_prompt = BackupPrompt::Dismissed;
        }
        if enable {
            self.backup_stream = true;
            self.backend.set_backup_stream(true);

            if let Some(at) = self.resume_at {
                self.play_current_at(at, false);
            }
        }
        if open {
            self.settings_query.clear();
            self.settings_tab = pages::SettingsTab::Advanced;
            self.settings_page = true;
            self.reveal_backup_setting = true;
            self.go(Page::Settings);
        }
    }
}

fn field_label(ui: &mut Ui, label: &str) {
    ui.label(
        egui::RichText::new(label)
            .font(theme::semibold(13.0))
            .color(theme::text_dim()),
    );
    ui.add_space(8.0);
}

fn search_field(ui: &mut Ui, query: &mut String) -> bool {
    use egui::{Sense, pos2, vec2};
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    ui.painter().rect_filled(rect, 19.0, theme::glass(0.08));
    widgets::icon_at(
        ui,
        pos2(rect.left() + 18.0, rect.center().y),
        theme::icon::SEARCH,
        15.0,
        theme::text_dim(),
    );
    let inner = egui::Rect::from_min_max(
        pos2(rect.left() + 34.0, rect.top() + 3.0),
        pos2(rect.right() - 12.0, rect.bottom() - 3.0),
    );
    let edit = ui.put(
        inner,
        egui::TextEdit::singleline(query)
            .hint_text(
                egui::RichText::new(crate::tr!("dialog-search-playlists"))
                    .color(theme::text_faint()),
            )
            .font(theme::regular(14.0))
            .frame(egui::Frame::NONE)
            .align(egui::Align2::LEFT_CENTER)
            .desired_width(inner.width()),
    );
    if ui.memory(|m| m.focused().is_none()) {
        edit.request_focus();
    }
    edit.changed()
}

pub(super) fn text_field(
    ui: &mut Ui,
    label: &str,
    text: &mut String,
    multiline: bool,
    hint: &str,
) -> egui::Response {
    use egui::{Sense, vec2};
    field_label(ui, label);
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), if multiline { 96.0 } else { 42.0 }),
        Sense::hover(),
    );

    let bg = ui.painter().add(egui::Shape::Noop);
    let inner = rect.shrink2(vec2(14.0, if multiline { 10.0 } else { 4.0 }));
    let edit = if multiline {
        egui::TextEdit::multiline(text).desired_rows(4)
    } else {
        egui::TextEdit::singleline(text).align(egui::Align2::LEFT_CENTER)
    };
    let resp = ui.put(
        inner,
        edit.hint_text(egui::RichText::new(hint).color(theme::text_faint()))
            .font(theme::regular(14.0))
            .frame(egui::Frame::NONE)
            .desired_width(inner.width()),
    );
    let focus = theme::anim_bool(ui.ctx(), resp.id.with("focus"), resp.has_focus(), 0.15);
    ui.painter().set(
        bg,
        egui::Shape::Vec(vec![
            egui::Shape::rect_filled(rect, 10.0, theme::glass(0.08 + 0.03 * focus)),
            egui::Shape::rect_stroke(
                rect,
                10.0,
                egui::Stroke::new(1.0, theme::glass(0.06 + 0.18 * focus)),
                egui::StrokeKind::Inside,
            ),
        ]),
    );
    resp
}

fn dialog_buttons(
    ui: &mut Ui,
    primary: &str,
    middle: Option<&str>,
    enabled: bool,
    accent: Color32,
) -> (bool, bool, bool) {
    use egui::{Sense, vec2};
    let (mut ok, mut middle_clicked, mut cancel) = (false, false, false);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let fg = theme::on_fill(accent);
        let g = ui
            .painter()
            .layout_no_wrap(primary.to_owned(), theme::semibold(14.0), fg);
        let (rect, resp) = ui.allocate_exact_size(
            vec2(g.size().x + 40.0, 38.0),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let resp = widgets::named(resp, primary);
        let resp = if enabled {
            resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            resp
        };
        let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered() && enabled, 0.15);
        let fill = theme::lerp_color(accent, Color32::WHITE, 0.12 * h);
        ui.painter().rect_filled(
            rect,
            19.0,
            theme::with_alpha(fill, if enabled { 1.0 } else { 0.35 }),
        );
        ui.painter().galley_with_override_text_color(
            rect.center() - g.size() / 2.0,
            g,
            theme::with_alpha(fg, if enabled { 1.0 } else { 0.6 }),
        );
        ok = resp.clicked();
        if let Some(pill) = middle {
            middle_clicked = widgets::pill(ui, pill, None, false).clicked();
        }
        cancel = widgets::pill(ui, crate::tr!("ui-cancel"), None, false).clicked();
    });
    (ok, middle_clicked, cancel)
}

fn dialog_row(
    ui: &mut Ui,
    thumbs: Option<&[crate::model::Thumb]>,
    glyph: Option<char>,
    label: &str,
) -> bool {
    use egui::{Sense, pos2, vec2};
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
    let resp = widgets::named(resp, label).on_hover_cursor(egui::CursorIcon::PointingHand);
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
    if h > 0.0 {
        ui.painter().rect_filled(rect, 10.0, theme::glass(0.08 * h));
    }
    let art =
        egui::Rect::from_center_size(pos2(rect.left() + 28.0, rect.center().y), vec2(40.0, 40.0));
    match (thumbs, glyph) {
        (Some(t), _) => widgets::paint_cover(ui, art, t, 6.0, 1.0),
        (None, Some(g)) => {
            ui.painter().rect_filled(art, 6.0, theme::glass_panel(0.1));
            widgets::icon_at(ui, art.center(), g, 18.0, theme::text());
        }
        _ => {}
    }
    let x = art.right() + 14.0;
    widgets::text_at(
        ui,
        pos2(x, rect.center().y - 9.0),
        label,
        theme::semibold(14.0),
        theme::text(),
        rect.right() - x - 10.0,
    );
    resp.clicked()
}

fn confirm(
    ctx: &egui::Context,
    heading: &str,
    body: &str,
    label: &str,
    name: &str,
) -> Option<bool> {
    let mut answer = None;
    widgets::modal_extras(ctx, egui::Id::unique("confirm-delete"));
    let modal = egui::Modal::new(egui::Id::unique("confirm-delete"))
        .frame(notes::surface())
        .backdrop_color(theme::shade(0.55))
        .show(ctx, |ui| {
            ui.set_width(400.0_f32.min(ctx.content_rect().width() - 48.0));
            egui::Frame::new()
                .inner_margin(egui::Margin {
                    left: 26,
                    right: 26,
                    top: 24,
                    bottom: 22,
                })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                    ui.label(
                        egui::RichText::new(heading)
                            .font(theme::bold(22.0))
                            .color(theme::text()),
                    );
                    ui.add_space(10.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(body)
                                .font(theme::regular(14.0))
                                .color(theme::text_dim()),
                        )
                        .wrap(),
                    );
                    ui.add_space(22.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;

                        let g = ui.painter().layout_no_wrap(
                            label.to_owned(),
                            theme::semibold(14.0),
                            Color32::WHITE,
                        );
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(g.size().x + 40.0, 38.0),
                            egui::Sense::click(),
                        );
                        let resp = widgets::named(resp, name)
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.15);
                        ui.painter().rect_filled(
                            rect,
                            19.0,
                            theme::lerp_color(
                                Color32::from_rgb(214, 40, 57),
                                Color32::from_rgb(236, 56, 72),
                                h,
                            ),
                        );
                        ui.painter()
                            .galley(rect.center() - g.size() / 2.0, g, Color32::WHITE);
                        if resp.clicked() {
                            answer = Some(true);
                        }
                        if widgets::pill(ui, crate::tr!("ui-cancel"), None, false).clicked() {
                            answer = Some(false);
                        }
                    });
                });
        });
    if answer.is_none() && (modal.should_close() || ctx.input(|i| i.key_pressed(egui::Key::Escape)))
    {
        answer = Some(false);
    }
    answer
}
