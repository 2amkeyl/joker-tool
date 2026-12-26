use anyhow::Context;

#[tokio::test]
async fn no_connection_is_unreachable_and_a_servers_error_isnt() {
    let http = reqwest::Client::builder().no_proxy().build().unwrap();

    let closed = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap()
        .local_addr()
        .unwrap();
    let refused = http
        .get(format!("http://{closed}/"))
        .send()
        .await
        .unwrap_err();
    assert!(super::unreachable(
        &anyhow::Error::new(refused).context("Home")
    ));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (mut socket, _) = listener.accept().await.unwrap();
        let _ = socket.read(&mut [0; 1024]).await;
        let _ = socket
            .write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n")
            .await;
    });
    let status = http
        .get(format!("http://{addr}/"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap_err();
    assert!(!super::unreachable(&anyhow::Error::new(status)));
    assert!(!super::unreachable(
        &Err::<(), _>(anyhow::anyhow!("no songs"))
            .context("Search")
            .unwrap_err()
    ));

    for answer in ["407 Proxy Authentication Required", "502 Bad Gateway"] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let (mut socket, _) = listener.accept().await.unwrap();
            let _ = socket.read(&mut [0; 1024]).await;
            let _ = socket
                .write_all(
                    format!(
                        "HTTP/1.1 {answer}
Content-Length: 0

"
                    )
                    .as_bytes(),
                )
                .await;
        });
        let http = reqwest::Client::builder()
            .proxy(reqwest::Proxy::all(format!("http://{addr}")).unwrap())
            .build()
            .unwrap();
        let refused = http
            .get("https://music.youtube.com/")
            .send()
            .await
            .unwrap_err();
        assert!(
            !super::unreachable(&anyhow::Error::new(refused)),
            "{answer}"
        );
    }
}
