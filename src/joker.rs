use egui::{RichText, Ui};

use crate::theme::{self, icon};
use crate::ui::widgets;

pub fn page(ui: &mut Ui) {
    ui.add_space(12.0);
    ui.heading(tr!("joker-tools-title"));
    ui.add_space(12.0);
    egui::Frame::new()
        .fill(theme::glass_panel(0.06))
        .stroke(egui::Stroke::new(1.0, theme::glass_panel(0.08)))
        .corner_radius(18.0)
        .inner_margin(egui::Margin::symmetric(18, 40))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(64.0, 64.0), egui::Sense::hover());
                widgets::icon_at(ui, rect.center(), icon::DISCORD, 40.0, theme::text_dim());
                ui.add_space(12.0);
                ui.label(
                    RichText::new(tr!("joker-maintenance-title"))
                        .strong()
                        .size(18.0)
                        .color(theme::text()),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(tr!("joker-maintenance-body"))
                        .size(12.5)
                        .color(theme::text_dim()),
                );
            });
        });
    ui.add_space(24.0);
}
