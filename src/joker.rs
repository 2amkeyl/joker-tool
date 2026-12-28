//! The Discord tools page, closed for maintenance.

use std::path::Path;

use egui::{RichText, Ui};

use crate::theme;

/// Removes the secrets that earlier versions saved for this page.
pub fn forget_credentials(data_dir: &Path) {
    crate::vault::delete("discord_account_token", data_dir);
    crate::vault::delete("discord_cf_clearance", data_dir);
}

pub fn page(ui: &mut Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(120.0);
        ui.heading("Đang bảo trì");
        ui.add_space(6.0);
        ui.label(
            RichText::new("Tính năng Discord đang được bảo trì. Vui lòng quay lại sau.")
                .color(theme::text_dim()),
        );
    });
}
