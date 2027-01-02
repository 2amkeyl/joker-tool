use super::*;

#[test]
fn items_start_one_after_another_and_stop_at_the_cap() {
    let k = speed();
    assert_eq!(progress(0.0, 0, 0.0), 0.0);
    assert!(progress(0.0, 0, STEP * k) > 0.0);
    assert_eq!(progress(0.0, 1, STEP * k), 0.0);
    assert_eq!(progress(0.0, 0, FADE * k), 1.0);

    assert_eq!(progress(0.0, 20, 1.0), progress(0.0, MAX_SEQ, 1.0));
}

#[test]
fn a_wrapped_row_of_items_wraps_as_they_arrive_and_once_they_have() {
    let k = speed();
    for time in [0.1, FADE * k * 0.5, 10.0] {
        let ctx = egui::Context::default();
        let mut rects = Vec::new();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 2000.0))),
            time: Some(time),
            ..Default::default()
        };
        ctx.run_ui(raw, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(20.0, 22.0);
                for i in 0..12 {
                    rects.push(item(ui, Some(0.0), i, 16.0, |ui| {
                        ui.allocate_exact_size(vec2(180.0, 238.0), egui::Sense::click())
                            .0
                    }));
                }
            });
        })
        .textures_delta
        .clear();
        assert!(
            rects.iter().all(|r| r.right() <= 600.0),
            "at {time}: past the edge: {rects:?}"
        );
        let rows = rects
            .iter()
            .map(|r| r.top() as i32)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            rows.len(),
            4,
            "at {time}: three to a row, four rows: {rects:?}"
        );
    }
}

#[test]
fn a_press_as_it_arrives_clicks_once_it_has() {
    use egui::{Event, Modifiers, PointerButton, RawInput, pos2};
    let ctx = egui::Context::default();
    let button = std::cell::Cell::new(Rect::NOTHING);
    let clicked = std::cell::Cell::new(false);
    let frame = |time: f64, events: Vec<Event>| {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 300.0))),
            time: Some(time),
            events,
            ..Default::default()
        };
        ctx.run_ui(raw, |ui| {
            let r = item(ui, Some(0.0), 0, 20.0, |ui| ui.button("Open"));
            button.set(r.rect);
            clicked.set(clicked.get() || r.clicked());
        })
        .textures_delta
        .clear();
    };
    let k = speed();
    frame(0.0, vec![]);
    let at = button.get().center();
    let press = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };

    frame(FADE * k * 0.6, vec![Event::PointerMoved(at), press(true)]);
    frame(FADE * k * 0.6 + 0.1, vec![Event::PointerMoved(at)]);
    frame(FADE * k + 0.05, vec![press(false)]);
    frame(FADE * k + 0.1, vec![]);
    assert!(
        clicked.get(),
        "the press at {:?} was lost (button at {:?})",
        pos2(at.x, at.y),
        button.get()
    );
}
