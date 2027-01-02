#[test]
fn running_times_keep_their_width() {
    let ctx = egui::Context::default();

    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "inter".into(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../../../assets/fonts/Inter-Regular.ttf"
        ))),
    );
    fonts
        .families
        .insert(egui::FontFamily::Proportional, vec!["inter".into()]);
    ctx.set_fonts(fonts);

    ctx.run_ui(egui::RawInput::default(), |_| {})
        .textures_delta
        .clear();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let font = egui::FontId::proportional(13.0);
        let width = |s: &str| {
            super::time_galley(ui, s, font.clone(), egui::Color32::WHITE).rows[0]
                .row
                .size
                .x
        };

        let plain = |s: &str| {
            ui.painter()
                .layout_no_wrap(s.to_owned(), font.clone(), egui::Color32::WHITE)
                .size()
                .x
        };
        assert!((plain("1:11") - plain("0:00")).abs() > 0.5);
        for s in ["1:11", "0:00", "2:47", "9:58", "4:44 / 3:21"] {
            let base = if s.len() > 4 {
                width("0:00 / 0:00")
            } else {
                width("0:00")
            };
            assert!(
                (width(s) - base).abs() < 0.01,
                "{s}: {} vs {base}",
                width(s)
            );
        }
    });
    out.textures_delta.clear();
}

#[test]
fn elided_detects_single_and_multiline_truncation() {
    let ctx = egui::Context::default();
    ctx.run_ui(egui::RawInput::default(), |_| {})
        .textures_delta
        .clear();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let font = egui::FontId::proportional(13.0);
        let long =
            "A long setting description that cannot fit in a narrow column without being cut off";
        let cut = super::galley(ui, long, font.clone(), egui::Color32::WHITE, 80.0);
        assert!(super::is_elided(&cut, long));
        let fit = super::galley(ui, "Short", font.clone(), egui::Color32::WHITE, 200.0);
        assert!(!super::is_elided(&fit, "Short"));
        let literal = super::galley(ui, "Wait…", font.clone(), egui::Color32::WHITE, 200.0);
        assert!(!super::is_elided(&literal, "Wait…"));
        let wrap_cut = super::galley_wrapped(ui, long, font.clone(), egui::Color32::WHITE, 80.0, 2);
        assert!(super::is_elided(&wrap_cut, long));
        let wrap_fit =
            super::galley_wrapped(ui, "Short text", font, egui::Color32::WHITE, 200.0, 2);
        assert!(!super::is_elided(&wrap_fit, "Short text"));
    });
    out.textures_delta.clear();
}

#[test]
fn right_to_left_text_is_cut_at_its_end() {
    let ctx = egui::Context::default();
    ctx.run_ui(egui::RawInput::default(), |_| {})
        .textures_delta
        .clear();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let font = egui::FontId::proportional(20.0);
        let text = "التالي في الانتظار";
        let full = ui.fonts_mut(|f| {
            f.layout_job(crate::bidi::job(text, font.clone(), egui::Color32::WHITE))
                .size()
                .x
        });
        let cut = super::rtl_fit(ui, text, &font, full / 2.0);
        assert!(cut.starts_with("التالي") && cut.ends_with('…'), "{cut}");
    });
    out.textures_delta.clear();
}
