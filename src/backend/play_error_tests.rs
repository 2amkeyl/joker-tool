use super::friendly_play_error;

#[test]
fn play_errors_are_explained_in_plain_words() {
    let timeout = friendly_play_error(
        "range 0-65535: error sending request: client error (Connect): operation timed out".into(),
    );
    assert_eq!(timeout, crate::tr!("play-error-timeout"));
    assert_eq!(
        friendly_play_error("HTTP status client error (403 Forbidden)".into()),
        crate::tr!("play-error-forbidden")
    );
    assert_eq!(
        friendly_play_error("HTTP status client error (429 Too Many Requests)".into()),
        crate::tr!("play-error-rate-limited")
    );
    assert_eq!(
        friendly_play_error("tcp connect error: connection refused".into()),
        crate::tr!("play-error-network")
    );
    let age = "Sign in to confirm your age".to_owned();
    assert_eq!(friendly_play_error(age.clone()), age);
}
