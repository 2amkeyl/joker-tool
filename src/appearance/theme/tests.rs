use super::*;

#[test]
fn at_the_usual_animation_speed_transitions_run_as_they_always_have() {
    assert_eq!(anim_speed(), 1.0);
    assert_eq!(speed(), SPEED);
    assert_eq!(secs(0.32), 0.32);
    let mut s = egui::Style::default();
    egui_timings(&mut s);
    let d = egui::style::ScrollAnimation::default();
    assert_eq!(
        (
            s.scroll_animation.points_per_second,
            s.scroll_animation.duration
        ),
        (d.points_per_second, d.duration)
    );
}

#[test]
fn the_window_keeps_the_systems_theme() {
    let ctx = egui::Context::default();
    install_fonts(&ctx, "", &[]);
    install_style(&ctx);
    let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
    out.textures_delta.clear();
    let sent = out
        .viewport_output
        .values()
        .flat_map(|v| &v.commands)
        .any(|c| matches!(c, egui::ViewportCommand::SetTheme(_)));
    assert!(!sent);
}

fn pulled_past_top(styled: bool) -> f32 {
    use egui::{
        Event, Modifiers, PointerButton, Pos2, RawInput, Rect, TouchDeviceId, TouchId, TouchPhase,
        pos2, vec2,
    };
    let ctx = egui::Context::default();
    install_fonts(&ctx, "", &[]);
    if styled {
        install_style(&ctx);
    }
    let (mut time, mut past) = (0.0, 0.0_f32);
    let mut frame = |events: Vec<Event>| {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
            time: Some(time),
            predicted_dt: 1.0 / 60.0,
            events,
            ..Default::default()
        };
        time += 1.0 / 60.0;
        let mut out = ctx.run_ui(raw, |ui| {
            let area = egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| ui.allocate_space(vec2(700.0, 3000.0)));
            past = past.max(-area.state.overscroll().y);
        });
        out.textures_delta.clear();
    };
    let mut touch = |phase, p: Pos2| {
        let t = Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(1),
            phase,
            pos: p,
            force: None,
        };
        let press = |pressed| Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(match phase {
            TouchPhase::Start => vec![t, Event::PointerMoved(p), press(true)],
            TouchPhase::Move => vec![t, Event::PointerMoved(p)],
            _ => vec![t, press(false), Event::PointerGone],
        });
    };

    touch(TouchPhase::Start, pos2(400.0, 500.0));
    touch(TouchPhase::End, pos2(400.0, 500.0));
    touch(TouchPhase::Start, pos2(400.0, 100.0));
    for s in 1..=10 {
        touch(TouchPhase::Move, pos2(400.0, 100.0 + 30.0 * s as f32));
    }
    past
}

#[test]
fn a_finger_doesnt_pull_a_page_past_its_top() {
    assert_eq!(pulled_past_top(true), 0.0);

    assert!(pulled_past_top(false) > 10.0);
}

#[test]
fn glyphs_on_accents_take_the_better_contrast() {
    let dark = Color32::from_gray(15);
    assert_eq!(on_fill(Color32::from_rgb(0xff, 0xb0, 0x00)), dark);
    assert_eq!(on_fill(Color32::from_rgb(0x1d, 0xb9, 0x54)), dark);
    assert_eq!(on_fill(Color32::from_rgb(0x20, 0x20, 0x60)), Color32::WHITE);
}

#[test]
fn deepening_reaches_the_contrast_and_leaves_what_has_it() {
    let cyan = Color32::from_rgb(0x67, 0xd9, 0xff);
    let deep = deepen(cyan, BG_LIGHT, 3.0);
    assert!(contrast(deep, BG_LIGHT) >= 3.0);

    assert!(contrast(deep, BG_LIGHT) < 3.3);
    let dark = Color32::from_rgb(0x20, 0x20, 0x60);
    assert_eq!(deepen(dark, BG_LIGHT, 3.0), dark);
}

fn fixed(weight: f32) -> SysFace {
    SysFace {
        path: std::path::PathBuf::new(),
        index: 0,
        weight,
        wght: None,
        opsz: None,
    }
}

#[test]
fn extra_bold_takes_the_nearest_face_to_800() {
    let family = SysFamily {
        name: "Test".into(),
        faces: vec![fixed(400.0), fixed(700.0), fixed(800.0), fixed(900.0)],
    };
    assert_eq!(closest_face(&family, 800.0).unwrap().weight, 800.0);
    let lighter = SysFamily {
        name: "Test".into(),
        faces: vec![fixed(400.0), fixed(700.0)],
    };
    assert_eq!(closest_face(&lighter, 800.0).unwrap().weight, 700.0);

    let variable = SysFamily {
        name: "Test".into(),
        faces: vec![SysFace {
            wght: Some((100.0, 900.0)),
            ..fixed(400.0)
        }],
    };
    assert_eq!(
        closest_face(&variable, 800.0).unwrap().wght,
        Some((100.0, 900.0))
    );
}

#[test]
fn windows_cjk_fallback_prefers_the_active_scripts_font() {
    assert_eq!(
        cjk_order("zh-CN"),
        Some([WIN_ZH_CN, WIN_ZH_TW, WIN_JA, WIN_KO])
    );
    assert_eq!(
        cjk_order("zh-Hans-CN"),
        Some([WIN_ZH_CN, WIN_ZH_TW, WIN_JA, WIN_KO])
    );
    assert_eq!(
        cjk_order("zh-TW"),
        Some([WIN_ZH_TW, WIN_ZH_CN, WIN_JA, WIN_KO])
    );
    assert_eq!(
        cjk_order("zh-HK"),
        Some([WIN_ZH_TW, WIN_ZH_CN, WIN_JA, WIN_KO])
    );
    assert_eq!(
        cjk_order("zh-Hant"),
        Some([WIN_ZH_TW, WIN_ZH_CN, WIN_JA, WIN_KO])
    );
    assert_eq!(
        cjk_order("ja-JP"),
        Some([WIN_JA, WIN_ZH_CN, WIN_ZH_TW, WIN_KO])
    );
    assert_eq!(
        cjk_order("ko-KR"),
        Some([WIN_KO, WIN_JA, WIN_ZH_CN, WIN_ZH_TW])
    );
    assert_eq!(cjk_order("en-US"), None);
}
