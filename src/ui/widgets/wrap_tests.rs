use super::wrap_rows;

fn width(s: &str) -> f32 {
    s.chars().count() as f32
}

#[test]
fn rows_break_between_whole_words() {
    let text = "يُطبَّق بدءاً من الأغنية التالية";
    let rows = wrap_rows(text, 14.0, 9, width);
    assert_eq!(rows, ["يُطبَّق بدءاً", "من الأغنية", "التالية"]);
    assert!(rows.iter().all(|r| width(r) <= 14.0));
    assert_eq!(rows.join(" "), text);
}

#[test]
fn too_many_rows_end_in_an_ellipsis() {
    assert_eq!(
        wrap_rows("one two three four five", 9.0, 2, width),
        ["one two", "three…"]
    );
    assert_eq!(wrap_rows("a\nb\nc", 9.0, 2, width), ["a", "b…"]);
    assert_eq!(wrap_rows("a\nb", 9.0, 2, width), ["a", "b"]);
}

#[test]
fn a_long_word_has_a_row_to_itself() {
    assert_eq!(
        wrap_rows("hi extraordinarily so", 5.0, 9, width),
        ["hi", "extraordinarily", "so"]
    );
}
