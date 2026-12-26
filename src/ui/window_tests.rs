use super::too_big;
use egui::vec2;

#[test]
fn only_a_window_larger_than_its_monitor_is_maximized_at_start() {
    let monitor = vec2(1920.0, 1080.0);

    assert!(!too_big(vec2(1216.0, 819.0), monitor));

    assert!(!too_big(vec2(1935.0, 1090.0), monitor));
    assert!(!too_big(vec2(1920.0, 1081.0), monitor));

    assert!(too_big(vec2(2576.0, 1408.0), monitor));
    assert!(too_big(vec2(1200.0, 1200.0), monitor));
}
