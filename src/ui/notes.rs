use crate::theme;
use egui::{Color32, Stroke};

pub(super) fn surface() -> egui::Frame {
    let look = &crate::preset::active().app;
    let wanted = look.menu_look.dialog_alpha.unwrap_or(look.menu_look.alpha);
    let alpha = if look.glass.dialog.is_some() && crate::shader::glass_ready() {
        wanted
    } else {
        theme::SURFACE_ALPHA
    };
    let dark = crate::preset::hex(&look.menu_color)
        .map_or(Color32::from_gray(28), |c| theme::with_alpha(c, alpha));
    egui::Frame::new()
        .fill(if theme::light() {
            theme::surface_fill()
        } else {
            dark
        })
        .stroke(if look.dialog_bottom_line {
            Stroke::NONE
        } else {
            Stroke::new(
                1.0,
                if theme::light() {
                    Color32::from_gray(222)
                } else {
                    Color32::from_gray(44)
                },
            )
        })
        .corner_radius(look.menu_radius.unwrap_or(16.0).clamp(0.0, 32.0) as u8)
        .shadow(egui::epaint::Shadow {
            offset: [0, 24],
            blur: 70,
            spread: 0,
            color: theme::shade(0.55),
        })
}
