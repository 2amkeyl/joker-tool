use super::parse_gains;

#[test]
fn stored_gains_read_back_or_fall_back_to_flat() {
    let g = [1.5, -2.25, 0.0, 12.0, -12.0, 0.1, 0.0, 3.0, 0.0, -0.5];
    assert_eq!(parse_gains(&g.map(|g| g.to_string()).join(",")), Some(g));
    assert_eq!(
        parse_gains("40,-40,0,0,0,0,0,0,0,0").map(|g| (g[0], g[1])),
        Some((12.0, -12.0))
    );
    for bad in [
        "",
        "0,0,0,0,0,0,0,0,0",
        "0,0,0,0,0,0,0,0,0,0,0",
        "NaN,0,0,0,0,0,0,0,0,0",
        "inf,0,0,0,0,0,0,0,0,0",
        "x,0,0,0,0,0,0,0,0,0",
    ] {
        assert_eq!(parse_gains(bad), None, "{bad}");
    }
}
