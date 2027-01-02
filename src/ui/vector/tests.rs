use super::*;

#[test]
fn the_pencil_is_its_body_and_a_line() {
    let polys = flatten(PENCIL);
    assert_eq!(polys.len(), 2, "{polys:?}");
    assert!(
        polys
            .iter()
            .flatten()
            .all(|p| (0.0..=24.0).contains(&p[0]) && (0.0..=24.0).contains(&p[1]))
    );

    let line = &polys[1];
    assert!(
        (line[0][0] - 15.0).abs() < 0.01 && (line[0][1] - 5.0).abs() < 0.01,
        "{line:?}"
    );
    assert!(
        (line[line.len() - 1][0] - 19.0).abs() < 0.01
            && (line[line.len() - 1][1] - 9.0).abs() < 0.01,
        "{line:?}"
    );
}

fn icon(d: &str) -> crate::preset::VectorIcon {
    crate::preset::VectorIcon {
        view: [10.0, 10.0],
        origin: [0.0, 0.0],
        d: d.into(),
        flip: false,
        stroke: 0.0,
    }
}

#[test]
fn compact_numbers_and_implicit_lines_parse() {
    let polys = flatten("M1-1.5.5 2zm1 1h1v1z");
    assert_eq!(polys.len(), 2);
    assert_eq!(polys[0], vec![[1.0, -1.5], [0.5, 2.0]]);
    assert_eq!(polys[0].len(), 2);
}

#[test]
fn a_filled_square_covers_what_it_should() {
    let img = rasterize(&icon("M0 0H5V10H0Z"), 10);
    assert_eq!(img.pixels[0].a(), 255);
    assert_eq!(img.pixels[4].a(), 255);
    assert_eq!(img.pixels[5].a(), 0);
}

#[test]
fn an_opposite_winding_hole_stays_filled_only_when_it_should() {
    let same = rasterize(&icon("M0 0H10V10H0ZM3 3H7V7H3Z"), 10);
    let hole = rasterize(&icon("M0 0H10V10H0ZM3 3V7H7V3Z"), 10);
    assert_eq!(same.pixels[55].a(), 255);
    assert_eq!(hole.pixels[55].a(), 0);
}

#[test]
fn a_stroke_draws_the_line_and_keeps_its_overlaps() {
    let img = rasterize(
        &crate::preset::VectorIcon {
            stroke: 2.0,
            ..icon("M2 5H8M5 2V8")
        },
        10,
    );

    assert_eq!(img.pixels[5 * 10 + 3].a(), 255);
    assert_eq!(img.pixels[3 * 10 + 5].a(), 255);
    assert_eq!(img.pixels[5 * 10 + 5].a(), 255);

    assert!(img.pixels[5 * 10 + 1].a() > 100);
    assert_eq!(img.pixels[0].a(), 0);
}

#[test]
fn a_stroke_goes_all_the_way_round_a_closed_path() {
    let img = rasterize(
        &crate::preset::VectorIcon {
            stroke: 1.0,
            ..icon("M2 2H8V8H2Z")
        },
        10,
    );

    assert!(img.pixels[5 * 10 + 2].a() > 100);
    assert_eq!(img.pixels[5 * 10 + 5].a(), 0);
}

#[test]
fn arcs_end_where_they_say() {
    let polys = flatten("M0 5A5 5 0 0 1 10 5Z");
    let last = polys[0].last().unwrap();
    assert!((last[0] - 10.0).abs() < 0.01 && (last[1] - 5.0).abs() < 0.01);

    assert!(polys[0].iter().any(|p| p[1] < 0.5));
}
