use super::{shelf_page_starts, shelf_page_target};

#[test]
fn a_squircle_has_only_real_points() {
    let pts = crate::ui::widgets::squircle(
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::splat(100.0)),
        20.0,
    );
    assert!(pts.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
}

#[test]
fn arrows_visit_aligned_pages_in_both_directions() {
    let pages = shelf_page_starts(14, 5);
    assert_eq!(pages, [0, 5, 9]);
    let mut target = 0.0;
    for direction in [1, 1, -1] {
        target = shelf_page_target(&pages, 198.0, target, direction);
    }
    assert_eq!(target, 5.0 * 198.0);
    assert_eq!(shelf_page_target(&pages, 198.0, 0.0, -1), 0.0);
}

#[test]
fn short_final_page_is_filled_without_overscrolling() {
    assert_eq!(shelf_page_starts(4, 3), [0, 1]);
    assert_eq!(shelf_page_starts(3, 3), [0]);
    assert_eq!(shelf_page_starts(1, 3), [0]);

    assert_eq!(
        shelf_page_target(&shelf_page_starts(11, 3), 436.0, 2.0 * 436.0, 1),
        3.0 * 436.0
    );
}
