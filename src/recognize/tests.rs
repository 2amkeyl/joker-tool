use super::*;

#[tokio::test]
#[ignore]
async fn shazam_live() {
    let path = std::env::var("YTM_RECOGNIZE_FILE").unwrap_or_else(|_| {
        let list = std::env::var("APPDATA").unwrap() + r"\ytm-rs\data\downloads.json";
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(list).unwrap()).unwrap();
        v.as_object().unwrap().values().next().unwrap()["path"]
            .as_str()
            .unwrap()
            .to_owned()
    });
    let decoder = rodio::Decoder::try_from(std::fs::File::open(&path).unwrap()).unwrap();
    let mono: Vec<f32> = rodio::source::UniformSourceIterator::new(
        decoder,
        std::num::NonZero::<u16>::MIN,
        std::num::NonZero::new(SAMPLE_RATE).unwrap(),
    )
    .collect();
    let mid = mono.len() / 2;
    let clip = &mono[mid.saturating_sub(6 * 16_000)..(mid + 6 * 16_000).min(mono.len())];
    let sig = Signature::from_samples(clip);
    println!("{path}: {} samples, {} peaks", clip.len(), sig.peaks());
    let heard = shazam::identify(&crate::proxy::http(), &sig).await.unwrap();
    println!("Shazam heard: {heard:?}");
    let h = heard.unwrap();
    let api = crate::ytmapi::Api::new(&std::env::temp_dir().join("ytm-rs-recognize-test"));
    let song = crate::ytm::recognized_song(&api, &h.title, &h.artist)
        .await
        .unwrap();

    println!(
        "YouTube Music: {:?}",
        song.map(|t| (t.id, t.title))
            .map_err(|top| top.map(|t| (t.id, t.title)))
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn listen_live() {
    use rodio::Source;
    let sink = std::env::var("YTM_RECOGNIZE_FILE").ok().map(|path| {
        let sink = rodio::DeviceSinkBuilder::open_default_sink().unwrap();
        let song = rodio::Decoder::try_from(std::fs::File::open(&path).unwrap()).unwrap();
        let half = song.total_duration().unwrap_or_default() / 2;
        sink.mixer().add(song.skip_duration(half).amplify(0.3));
        sink
    });
    let r = Recognizer::default();
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let stop = Arc::new(AtomicBool::new(false));
    let recording = stop.clone();
    std::thread::spawn(move || capture::record(&recording, &tx));
    let api = crate::ytmapi::Api::new(&std::env::temp_dir().join("ytm-rs-recognize-test"));
    let t = Instant::now();
    let phase = r
        .listen(0, rx, Duration::ZERO, &stop, &api, &crate::proxy::http())
        .await;
    stop.store(true, Ordering::Relaxed);
    drop(sink);
    match phase {
        Phase::Found(t2) => println!(
            "after {:?}: YouTube Music {} {} by {}",
            t.elapsed(),
            t2.id,
            t2.title,
            t2.artist_line()
        ),
        Phase::Unsure(h, _) => println!(
            "after {:?}: Shazam heard {h:?}; no sure YouTube Music song",
            t.elapsed()
        ),
        Phase::Failed(p) => panic!("{p:?}"),
        _ => panic!("no match"),
    }
}

#[test]
fn resamples_to_16k() {
    let out = to_16k(vec![0.25; 48_000], 48_000);
    assert!((out.len() as i64 - 16_000).abs() < 10, "{}", out.len());
    assert_eq!(to_16k(vec![0.5; 100], 16_000).len(), 100);
}
