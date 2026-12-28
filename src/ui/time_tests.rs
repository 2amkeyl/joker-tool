use super::{fmt_end, fmt_running};

#[test]
fn the_time_left_adds_up_to_the_length() {
    assert_eq!(fmt_end(36.7, 87.9, false), "1:27");
    assert_eq!(fmt_end(36.7, 87.9, true), "-0:51");
    assert_eq!(fmt_end(0.0, 3725.0, true), "-62:05");

    assert_eq!(fmt_end(87.9, 87.9, true), "-0:00");
    assert_eq!(fmt_end(90.0, 87.9, true), "-0:00");

    assert_eq!(fmt_end(0.2, 0.9, true), "-0:00");

    assert_eq!(fmt_end(12.0, 0.0, true), "0:00");
    assert_eq!(fmt_end(f32::NAN, f32::NAN, true), "0:00");
}

#[test]
fn one_label_counts_down_its_left_side() {
    assert_eq!(fmt_running(193.4, 236.2, false), "3:13 / 3:56");
    assert_eq!(fmt_running(193.4, 236.2, true), "-0:43 / 3:56");
    assert_eq!(fmt_running(240.0, 236.2, true), "-0:00 / 3:56");

    assert_eq!(fmt_running(12.0, 0.0, true), "0:12 / 0:00");
}
