use super::{parse_update, style_category};

#[test]
fn parses_api_utc_timestamp_with_space_separator() {
    let updated = parse_update("2026-12-06 15:21:10.086Z").expect("valid API timestamp");
    assert_eq!(updated.format("%Y-%m-%d").to_string(), "2026-12-06");
}

#[test]
fn parses_rfc3339_timestamp() {
    let updated = parse_update("2026-12-06T15:21:10.086Z").expect("valid RFC3339 timestamp");
    assert_eq!(updated.format("%Y-%m-%d").to_string(), "2026-12-06");
}

#[test]
fn categorizes_real_guide_styles_for_advanced_filters() {
    assert_eq!(style_category("4-Cost Fast 8"), "fast_8");
    assert_eq!(style_category("1-Cost Reroll"), "reroll");
    assert_eq!(style_category("Fast 9"), "fast_9");
    assert_eq!(style_category("Flexible"), "other");
}
