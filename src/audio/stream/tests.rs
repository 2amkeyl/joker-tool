use std::time::Duration;

async fn serve(
    response: &'static [u8],
) -> (
    String,
    tokio::sync::oneshot::Receiver<()>,
    tokio::task::JoinHandle<()>,
) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/audio?test=1", listener.local_addr().unwrap());
    let (started, waiting) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            let mut chunk = [0; 1024];
            let n = socket.read(&mut chunk).await.unwrap();
            assert!(
                n > 0,
                "connection closed before the request headers arrived"
            );
            request.extend_from_slice(&chunk[..n]);
        }
        socket.write_all(response).await.unwrap();
        let _ = started.send(());
        std::future::pending::<()>().await;
    });
    (url, waiting, server)
}

#[test]
fn a_googlevideo_url_has_a_second_host() {
    let url = "https://rr1---sn-u15hn5-5n.googlevideo.com/videoplayback?expire=1&mvi=1&mn=sn-u15hn5-5n%2Csn-oj5hn5-5g&fvip=3&sig=AB";
    let next = "https://rr3---sn-oj5hn5-5g.googlevideo.com/videoplayback?expire=1&mvi=1&mn=sn-u15hn5-5n%2Csn-oj5hn5-5g&fvip=3&sig=AB";
    assert_eq!(super::second_host(url).as_deref(), Some(next));

    assert_eq!(super::second_host(next), None);
    assert_eq!(
        super::second_host(
            "http://rr4---sn-a.googlevideo.com:8080/videoplayback?mn=sn-a,sn-b&fvip=2"
        )
        .as_deref(),
        Some("http://rr2---sn-b.googlevideo.com:8080/videoplayback?mn=sn-a,sn-b&fvip=2")
    );
    for none in [
        "https://rr1---sn-a.googlevideo.com/videoplayback?mn=sn-a&fvip=3",
        "https://rr1---sn-a.googlevideo.com/videoplayback?mn=sn-a,sn-b",
        "https://example.com/videoplayback?mn=sn-a,sn-b&fvip=3",
        "https://rr1---sn-a.googlevideo.com/videoplayback?mn=sn-a,sn-b.evil.com/x&fvip=3",
        "https://rr1---sn-a.googlevideo.com/videoplayback?mn=sn-a,evil&fvip=3",
        "https://rr1---sn-a.googlevideo.com/videoplayback?mn=sn-a,sn-b&fvip=3@evil",
    ] {
        assert_eq!(super::second_host(none), None, "{none}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_host_that_sends_nothing_falls_back_to_the_second_one() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = silent.local_addr().unwrap().port();
    let answers = tokio::net::TcpListener::bind(("127.0.0.2", port))
        .await
        .unwrap();

    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let held = tokio::spawn({
        let asked = asked.clone();
        async move {
            let mut kept = Vec::new();
            while let Ok((socket, _)) = silent.accept().await {
                asked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                kept.push(socket);
            }
        }
    });
    let served = tokio::spawn(async move {
        loop {
            let (mut socket, _) = answers.accept().await.unwrap();
            let _ = socket.read(&mut [0; 4096]).await;
            let _ = socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nx")
                .await;
        }
    });
    let http = reqwest::Client::builder()
        .no_proxy()
        .resolve(
            "rr4---sn-first.googlevideo.com",
            "127.0.0.1:0".parse().unwrap(),
        )
        .resolve(
            "rr2---sn-second.googlevideo.com",
            "127.0.0.2:0".parse().unwrap(),
        )
        .build()
        .unwrap();
    let url = format!(
        "http://rr4---sn-first.googlevideo.com:{port}/videoplayback?mn=sn-first,sn-second&fvip=2"
    );
    let shared = super::Shared::new(1, 0, None, false, true);
    super::download(
        http,
        super::Media::File(url),
        String::new(),
        shared.clone(),
        None,
    )
    .await;
    held.abort();
    served.abort();
    assert_eq!(shared.error(), None);
    assert_eq!(shared.bytes().as_deref(), Some(&b"x"[..]));

    assert_eq!(asked.load(std::sync::atomic::Ordering::Relaxed), 1);
}

#[tokio::test]
async fn an_unreachable_host_falls_back_to_the_second_one() {
    let (served, _, server) = serve(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nx").await;
    let port = served
        .split(':')
        .nth(2)
        .and_then(|p| p.split('/').next())
        .unwrap()
        .to_owned();
    let shared = super::Shared::new(1, 0, None, false, true);

    let http = reqwest::Client::builder()
        .no_proxy()
        .resolve("rr4---sn-first.googlevideo.com", "[::1]:0".parse().unwrap())
        .resolve(
            "rr2---sn-second.googlevideo.com",
            "127.0.0.1:0".parse().unwrap(),
        )
        .build()
        .unwrap();
    let url = format!(
        "http://rr4---sn-first.googlevideo.com:{port}/videoplayback?mn=sn-first,sn-second&fvip=2"
    );
    let download = super::download(
        http,
        super::Media::File(url),
        String::new(),
        shared.clone(),
        None,
    );

    tokio::time::timeout(Duration::from_secs(10), download)
        .await
        .expect("the download hung");
    server.abort();
    assert_eq!(shared.error(), None);
    assert_eq!(shared.bytes().as_deref(), Some(&b"x"[..]));
}

#[tokio::test]
async fn dropping_last_reader_stops_a_stalled_download() {
    let (url, waiting, server) = serve(b"HTTP/1.1 200 OK\r\nContent-Length: 262144\r\n\r\nx").await;
    let shared = super::Shared::new(super::FIRST + super::BLOCK, 0, None, false, false);
    shared.put(0, bytes::Bytes::from(vec![0; super::FIRST as usize]));
    let reader = super::StreamReader::new(shared.clone());
    let weak = std::sync::Arc::downgrade(&shared);
    let mut download = tokio::spawn(super::download(
        reqwest::Client::builder().no_proxy().build().unwrap(),
        super::Media::File(url),
        String::new(),
        shared.clone(),
        None,
    ));
    tokio::time::timeout(Duration::from_secs(5), waiting)
        .await
        .unwrap()
        .unwrap();
    drop(reader);
    drop(shared);
    let stopped = tokio::time::timeout(Duration::from_secs(1), &mut download).await;
    server.abort();
    if stopped.is_err() {
        download.abort();
    }
    stopped
        .expect("a skipped song kept its stalled download alive")
        .unwrap();
    assert!(
        weak.upgrade().is_none(),
        "the old song's buffer is still held"
    );
}

#[tokio::test]
async fn cancelling_a_prefetch_interrupts_url_refresh() {
    use std::sync::Arc;

    let (url, _, server) = serve(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n").await;
    let entered = Arc::new(tokio::sync::Notify::new());
    let refresh: super::Refresh = Arc::new({
        let entered = entered.clone();
        move || {
            entered.notify_one();
            Box::pin(std::future::pending())
        }
    });
    let shared = super::Shared::new(1, 0, None, false, true);
    let weak = Arc::downgrade(&shared);
    let mut download = tokio::spawn(super::download(
        reqwest::Client::builder().no_proxy().build().unwrap(),
        super::Media::File(url),
        String::new(),
        shared.clone(),
        Some(refresh),
    ));
    tokio::time::timeout(Duration::from_secs(5), entered.notified())
        .await
        .unwrap();
    shared.cancel();
    drop(shared);
    let stopped = tokio::time::timeout(Duration::from_secs(1), &mut download).await;
    server.abort();
    if stopped.is_err() {
        download.abort();
    }
    stopped
        .expect("a cancelled prefetch kept refreshing its URL")
        .unwrap();
    assert!(
        weak.upgrade().is_none(),
        "the prefetch buffer is still held"
    );
}

#[tokio::test]
async fn cancelled_background_download_stops_waiting_for_playback() {
    use std::sync::Arc;

    let playing = super::Shared::new(1, 0, None, false, false);
    let shared = super::Shared::new(1, 0, None, false, true);
    let entered = Arc::new(tokio::sync::Notify::new());
    let ahead: super::Ahead = Arc::new({
        let entered = entered.clone();
        move || {
            entered.notify_one();
            Some(playing.clone())
        }
    });
    let weak = Arc::downgrade(&shared);
    let mut download = tokio::spawn(super::download_behind(
        reqwest::Client::new(),
        super::Media::File(String::new()),
        String::new(),
        shared.clone(),
        None,
        Some(ahead),
    ));
    tokio::time::timeout(Duration::from_secs(5), entered.notified())
        .await
        .unwrap();
    shared.cancel();
    drop(shared);
    let stopped = tokio::time::timeout(Duration::from_secs(1), &mut download).await;
    if stopped.is_err() {
        download.abort();
    }
    stopped
        .expect("a cancelled download kept waiting for the playing song")
        .unwrap();
    assert!(
        weak.upgrade().is_none(),
        "the cancelled buffer is still held"
    );
}

#[tokio::test]
async fn failure_stops_workers_waiting_on_the_prefetch_limit() {
    let shared = super::Shared::new(super::FIRST + 2 * super::BLOCK, 0, None, false, true);
    shared.put(0, bytes::Bytes::from_static(b"head"));
    shared.put(1, bytes::Bytes::from_static(b"head"));
    let mut download = tokio::spawn(super::download(
        reqwest::Client::new(),
        super::Media::File(String::new()),
        String::new(),
        shared.clone(),
        None,
    ));

    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut download)
            .await
            .is_err()
    );
    shared.fail("test download failed".into());
    tokio::time::timeout(Duration::from_secs(1), download)
        .await
        .expect("workers slept through failure")
        .unwrap();
    shared.finished().await;
    assert_eq!(shared.error().as_deref(), Some("test download failed"));
}

#[tokio::test]
async fn stopping_before_download_starts_is_not_missed() {
    let playing = super::Shared::new(1, 0, None, false, false);
    let ahead: super::Ahead = std::sync::Arc::new(move || Some(playing.clone()));
    for fail in [false, true] {
        let shared = super::Shared::new(1, 0, None, false, true);
        if fail {
            shared.fail("test download failed".into());
        } else {
            shared.cancel();
        }
        tokio::time::timeout(
            Duration::from_secs(1),
            super::download_behind(
                reqwest::Client::new(),
                super::Media::File(String::new()),
                String::new(),
                shared.clone(),
                None,
                Some(ahead.clone()),
            ),
        )
        .await
        .expect("a stop before registration was missed");
        shared.finished().await;
        assert_eq!(shared.error().is_some(), fail);
    }
}

#[tokio::test]
async fn completed_download_can_be_read_again() {
    let (url, _, server) = serve(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nx").await;
    let shared = super::Shared::new(1, 0, None, false, false);
    tokio::time::timeout(
        Duration::from_secs(5),
        super::download(
            reqwest::Client::builder().no_proxy().build().unwrap(),
            super::Media::File(url),
            String::new(),
            shared.clone(),
            None,
        ),
    )
    .await
    .expect("a successful download didn't finish");
    server.abort();
    assert!(shared.is_complete());
    assert!(shared.error().is_none());
    for _ in 0..2 {
        assert_eq!(
            super::StreamReader::new(shared.clone())
                .block_at(0)
                .unwrap(),
            b"x"[..]
        );
    }
}

#[tokio::test]
async fn windowed_download_keeps_workers_until_last_reader_leaves() {
    let shared = super::Shared::build(1, 1, true, 0, None, false, false, false);
    let reader = super::StreamReader::new(shared.clone());
    shared.put(0, bytes::Bytes::from_static(b"x"));

    shared.finished().await;
    let mut download = tokio::spawn(super::download(
        reqwest::Client::new(),
        super::Media::File(String::new()),
        String::new(),
        shared.clone(),
        None,
    ));
    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut download)
            .await
            .is_err()
    );
    drop(reader);
    tokio::time::timeout(Duration::from_secs(1), download)
        .await
        .expect("the windowed download stayed alive")
        .unwrap();
    assert!(shared.error().is_none());
}

#[test]
fn mp4_elst_parses_and_trims_leading_and_trailing_padding() {
    use std::num::NonZero;
    fn box_bytes(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    let mut mvhd = vec![0u8; 20];
    mvhd[12..16].copy_from_slice(&44_100u32.to_be_bytes());
    let mut mdhd = vec![0u8; 20];
    mdhd[12..16].copy_from_slice(&44_100u32.to_be_bytes());
    let mut elst = vec![0u8; 20];
    elst[4..8].copy_from_slice(&1u32.to_be_bytes());
    elst[8..12].copy_from_slice(&100u32.to_be_bytes());
    elst[12..16].copy_from_slice(&16u32.to_be_bytes());
    elst[16..18].copy_from_slice(&1i16.to_be_bytes());
    let edts = box_bytes(b"edts", &box_bytes(b"elst", &elst));
    let mdia = box_bytes(b"mdia", &box_bytes(b"mdhd", &mdhd));
    let mut trak_body = edts;
    trak_body.extend_from_slice(&mdia);
    let mut moov_body = box_bytes(b"mvhd", &mvhd);
    moov_body.extend_from_slice(&box_bytes(b"trak", &trak_body));
    let mut mp4 = box_bytes(b"ftyp", b"dash\0\0\0\0");
    mp4.extend_from_slice(&box_bytes(b"moov", &moov_body));

    let parsed = super::parse_mp4_elst(&mp4).unwrap();
    assert_eq!(
        parsed,
        super::Mp4Elst {
            movie_timescale: 44_100,
            media_timescale: 44_100,
            segment_duration: 100,
            media_time: 16
        }
    );

    let mut big_moov_body = moov_body;
    big_moov_body.extend_from_slice(&box_bytes(b"udta", &vec![0u8; 80_000]));
    let mut big_mp4 = box_bytes(b"ftyp", b"dash\0\0\0\0");
    big_mp4.extend_from_slice(&box_bytes(b"moov", &big_moov_body));
    assert_eq!(super::parse_mp4_elst(&big_mp4[..65_536]), Some(parsed));

    let mdia = box_bytes(
        b"mdia",
        &[
            box_bytes(b"mdhd", &mdhd),
            box_bytes(b"minf", &box_bytes(b"stbl", &vec![0u8; 80_000])),
        ]
        .concat(),
    );
    let trak = box_bytes(
        b"trak",
        &[box_bytes(b"edts", &box_bytes(b"elst", &elst)), mdia].concat(),
    );
    let long_mp4 = [
        box_bytes(b"ftyp", b"M4A \0\0\0\0"),
        box_bytes(b"moov", &[box_bytes(b"mvhd", &mvhd), trak].concat()),
    ]
    .concat();
    assert_eq!(super::parse_mp4_elst(&long_mp4[..65_536]), Some(parsed));

    let mut samples = vec![0.0f32; 16 * 2];
    samples.extend(std::iter::repeat_n(1.0f32, 100 * 2));
    samples.extend(std::iter::repeat_n(0.0f32, 24 * 2));
    let src = rodio::buffer::SamplesBuffer::new(
        NonZero::new(2).unwrap(),
        NonZero::new(44_100).unwrap(),
        samples,
    );
    let trimmed: Vec<f32> = super::Mp4Trim::new(src, Some(parsed)).collect();
    assert_eq!(trimmed.len(), 100 * 2);
    assert!(trimmed.iter().all(|&s| s == 1.0));
}
