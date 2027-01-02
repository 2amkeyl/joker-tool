use super::{
    BG_BRIGHTNESS, BG_SPEED, QUEUE_W, fitted_sidebar_w, load_anim_speed, load_factor, load_queue_w,
    parse_sidebar_w, save_anim_speed, search_box_layout,
};

#[test]
fn queue_width_loads_within_its_range() {
    assert_eq!(load_queue_w(None), QUEUE_W.1);
    assert_eq!(load_queue_w(Some("x".into())), QUEUE_W.1);
    assert_eq!(load_queue_w(Some("NaN".into())), QUEUE_W.1);
    assert_eq!(load_queue_w(Some("512".into())), 512.0);
    assert_eq!(load_queue_w(Some("10".into())), QUEUE_W.0);
    assert_eq!(load_queue_w(Some("5000".into())), QUEUE_W.2);
}

#[test]
fn a_saved_sidebar_width_keeps_to_its_range() {
    assert_eq!(parse_sidebar_w("240"), Some(240.0));
    assert_eq!(parse_sidebar_w(" 236\n"), Some(236.0));
    assert_eq!(parse_sidebar_w("10"), Some(200.0));
    assert_eq!(parse_sidebar_w("5000"), Some(300.0));
    assert_eq!(parse_sidebar_w("NaN"), None);
    assert_eq!(parse_sidebar_w(""), None);
    assert_eq!(parse_sidebar_w("wide"), None);
}

#[test]
fn a_dragged_sidebar_leaves_the_page_room() {
    assert_eq!(fitted_sidebar_w(None, 236.0, 100.0), 236.0);
    assert_eq!(fitted_sidebar_w(Some(290.0), 236.0, 1000.0), 290.0);
    assert_eq!(fitted_sidebar_w(Some(290.0), 236.0, 250.0), 250.0);
    assert_eq!(fitted_sidebar_w(Some(290.0), 236.0, 100.0), 236.0);
    assert_eq!(fitted_sidebar_w(Some(210.0), 236.0, 100.0), 210.0);
}

#[test]
fn background_factors_default_to_the_theme() {
    assert_eq!(load_factor(None, BG_SPEED), 1.0);
    assert_eq!(load_factor(Some("NaN".into()), BG_BRIGHTNESS), 1.0);
    assert_eq!(load_factor(Some("x".into()), BG_SPEED), 1.0);
    assert_eq!(load_factor(Some("1.50".into()), BG_SPEED), 1.5);
    assert_eq!(
        load_factor(Some("9".into()), BG_BRIGHTNESS),
        BG_BRIGHTNESS.1
    );
    assert_eq!(load_factor(Some("0".into()), BG_SPEED), BG_SPEED.0);

    assert_eq!(load_factor(Some("1.05".into()), BG_SPEED), 1.0);
    assert_eq!(load_factor(Some("0.93".into()), BG_BRIGHTNESS), 0.9);
}

#[test]
fn a_saved_animation_speed_loads_on_its_steps_and_in_range() {
    let load = |v: &str| load_factor(Some(v.to_owned()), crate::theme::ANIM_SPEED_RANGE);
    assert_eq!(load_factor(None, crate::theme::ANIM_SPEED_RANGE), 1.0);
    assert_eq!(load("2.00"), 2.0);
    assert_eq!(load("1.3"), 1.25);
    assert_eq!(load("0.5"), 1.0);
    assert_eq!(load("9"), 4.0);
    assert_eq!(load("0"), 1.0);
    assert_eq!(load("fast"), 1.0);
    assert_eq!(load("NaN"), 1.0);

    assert_eq!(
        load_anim_speed(Some(save_anim_speed(crate::theme::ANIM_OFF))),
        crate::theme::ANIM_OFF
    );
    assert_eq!(load_anim_speed(Some(save_anim_speed(2.5))), 2.5);
    assert_eq!(load_anim_speed(Some("1000".into())), 4.0);
    assert_eq!(load_anim_speed(None), 1.0);
}

#[test]
fn search_box_layout_defaults_to_left_aligned() {
    let row = egui::Rangef::new(28.0, 1228.0);
    let (lead, w) = search_box_layout(row, 168.0, 70.0, (240.0, 460.0), None, false);
    assert_eq!(lead, 0.0);
    assert_eq!(w, 460.0);

    let (lead, w) = search_box_layout(
        egui::Rangef::new(28.0, 528.0),
        168.0,
        70.0,
        (240.0, 460.0),
        None,
        false,
    );
    assert_eq!(lead, 0.0);
    assert_eq!(w, 290.0);
}

#[test]
fn centered_search_box_centers_when_wide_and_clamps_when_narrow() {
    let row = egui::Rangef::new(28.0, 1228.0);
    let left_edge = 168.0;
    let reserve = 70.0;
    let (lead, w) = search_box_layout(row, left_edge, reserve, (240.0, 460.0), None, true);
    let box_left = left_edge + lead;
    assert_eq!(w, 460.0);
    assert_eq!(box_left + w * 0.5, 628.0);
    assert!(box_left >= left_edge);
    assert!(box_left + w <= row.max - reserve);

    let narrow = egui::Rangef::new(0.0, 700.0);
    let (lead, w) = search_box_layout(narrow, 160.0, 70.0, (240.0, 460.0), None, true);
    assert_eq!(lead, 0.0);
    assert_eq!(w, 460.0);
    assert!(160.0 + lead + w <= narrow.max - 70.0);

    let row = egui::Rangef::new(0.0, 800.0);
    let (lead, w) = search_box_layout(row, 140.0, 280.0, (240.0, 300.0), None, true);
    let box_left = 140.0 + lead;
    assert_eq!(w, 300.0);
    assert!(box_left >= 140.0);
    assert_eq!(box_left + w, row.max - 280.0);

    let cramped = egui::Rangef::new(0.0, 360.0);
    let (lead, w) = search_box_layout(cramped, 140.0, 70.0, (240.0, 460.0), None, true);
    assert_eq!(lead, 0.0);
    assert_eq!(w, 240.0);
}

#[test]
fn centered_search_box_stays_within_capsule() {
    let row = egui::Rangef::new(28.0, 1828.0);
    let left_edge = 168.0;
    let (lead, w) = search_box_layout(row, left_edge, 70.0, (240.0, 460.0), Some(1400.0), true);
    let box_left = left_edge + lead;
    assert_eq!(w, 460.0);

    assert_eq!(box_left + w * 0.5, 728.0);
    assert!(box_left + w <= row.min + 1400.0 - 16.0);
}
