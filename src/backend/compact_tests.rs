use super::compact;

#[test]
fn counts_round_into_the_next_unit() {
    assert_eq!(compact(999), "999");
    assert_eq!(compact(1_000), "1K");
    assert_eq!(compact(1_260), "1.3K");
    assert_eq!(compact(99_960), "100K");
    assert_eq!(compact(123_456), "123K");
    assert_eq!(compact(999_499), "999K");
    assert_eq!(compact(999_500), "1M");
    assert_eq!(compact(999_950), "1M");
    assert_eq!(compact(6_000_000), "6M");
    assert_eq!(compact(999_960_000), "1B");
    assert_eq!(compact(3_600_000_000), "3.6B");
    assert_eq!(compact(1_234_000_000_000), "1234B");
}
