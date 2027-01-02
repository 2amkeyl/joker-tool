#[test]
fn toasts_leave_request_urls_out() {
    let msg = "Home failed: error sending request for url (https://music.youtube.com/youtubei/v1/browse?prettyPrint=false)";
    assert_eq!(
        super::without_urls(msg.into()),
        "Home failed: error sending request"
    );

    let chain = "HTTP status server error (500 Internal Server Error) for url (https://a.example/x?q=(1)): retried for url (http://b.example/)";
    assert_eq!(
        super::without_urls(chain.into()),
        "HTTP status server error (500 Internal Server Error): retried"
    );
    for kept in [
        "Couldn't play “Song”: no data for 20 s",
        "Added to (my) playlist",
        "a for url (unclosed",
    ] {
        assert_eq!(super::without_urls(kept.into()), kept);
    }
}
