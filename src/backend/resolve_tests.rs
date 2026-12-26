use super::*;

fn refused(status: &str, reason: &str) -> anyhow::Error {
    innertube::Refused {
        status: status.into(),
        reason: reason.into(),
    }
    .into()
}

#[test]
fn anonymous_stream_fallback_handles_unavailable_videos() {
    assert!(not_available(&refused(
        "ERROR",
        "This video is not available"
    )));
    assert!(not_available(&refused(
        "UNPLAYABLE",
        "This video is unavailable"
    )));
    assert!(not_available(
        &refused("ERROR", "x").context("visionOS player")
    ));

    assert!(!not_available(&refused(
        "LOGIN_REQUIRED",
        "Sign in to confirm your age"
    )));
    assert!(anonymous_player_refused(&refused(
        "LOGIN_REQUIRED",
        "Sign in to confirm your age"
    )));
    assert!(!anonymous_player_refused(&refused(
        "ERROR",
        "This video is not available"
    )));

    let region = refused(
        "UNPLAYABLE",
        "The uploader has not made this video available in your country",
    );
    assert!(not_available(&region) && !anonymous_player_refused(&region));

    assert!(!not_available(&anyhow::anyhow!(
        "ERROR: This video is not available"
    )));
}
