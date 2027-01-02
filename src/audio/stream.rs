use std::future::Future;
use std::io::{self, Read, Seek, SeekFrom};
use std::pin::Pin;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use bytes::Bytes;

const BLOCK: u64 = 256 * 1024;

const FIRST: u64 = 64 * 1024;
const WORKERS: usize = 2;
const WORKER_STAGGER: Duration = Duration::from_millis(350);

const RETRIES: u32 = 6;

const STALL: Duration = Duration::from_secs(20);

const MAX_REFRESHES: u32 = 2;

const HEAD_BLOCKS: usize = 2;

const WINDOWED_FROM: u64 = 40 * 1024 * 1024;
const AHEAD: usize = 40;
const BEHIND: usize = 8;

fn block_start(idx: usize) -> u64 {
    if idx == 0 {
        0
    } else {
        FIRST + (idx as u64 - 1) * BLOCK
    }
}

fn block_of(pos: u64) -> usize {
    if pos < FIRST {
        0
    } else {
        1 + ((pos - FIRST) / BLOCK) as usize
    }
}

fn block_count(total: u64) -> usize {
    if total == 0 {
        0
    } else {
        block_of(total - 1) + 1
    }
}

pub enum Media {
    File(String),
}

pub type Refresh =
    Arc<dyn Fn() -> Pin<Box<dyn Future<Output = anyhow::Result<Media>> + Send>> + Send + Sync>;

pub struct DownloadFailure {
    pub reason: String,
}

struct Inner {
    blocks: Vec<Option<Bytes>>,
    in_flight: Vec<bool>,
    want: usize,
    error: Option<String>,
    readers: usize,
    cancelled: bool,
    limit: usize,
    wants: Vec<(u64, usize)>,
    windowed: bool,
    ever: Vec<bool>,
    fetched: usize,
}

impl Inner {
    fn in_window(&self, i: usize) -> bool {
        !self.windowed
            || self.wants.is_empty()
            || self
                .wants
                .iter()
                .any(|&(_, w)| i + BEHIND >= w && i < w + AHEAD)
    }
}

enum Claim {
    Block(usize),
    Wait,
    Done,
}

pub static LIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl Drop for Shared {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}

pub struct Shared {
    inner: Mutex<Inner>,
    ready: Condvar,
    pub total: u64,
    pub duration_ms: u64,
    pub loudness_db: Option<f32>,
    pub opus: bool,
    pub feed: bool,
    done: tokio::sync::watch::Sender<bool>,
    changed: tokio::sync::Notify,
    failed: Arc<std::sync::atomic::AtomicBool>,
}

impl Shared {
    pub fn new(
        total: u64,
        duration_ms: u64,
        loudness_db: Option<f32>,
        opus: bool,
        head_only: bool,
    ) -> Arc<Self> {
        Self::build(
            block_count(total),
            total,
            total > WINDOWED_FROM,
            duration_ms,
            loudness_db,
            opus,
            false,
            head_only,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn build(
        n: usize,
        total: u64,
        windowed: bool,
        duration_ms: u64,
        loudness_db: Option<f32>,
        opus: bool,
        feed: bool,
        head_only: bool,
    ) -> Arc<Self> {
        let limit = if head_only { HEAD_BLOCKS.min(n) } else { n };
        LIVE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Arc::new(Self {
            inner: Mutex::new(Inner {
                blocks: vec![None; n],
                in_flight: vec![false; n],
                want: 0,
                error: None,
                readers: 0,
                cancelled: false,
                limit,
                wants: Vec::new(),
                windowed,
                ever: vec![false; n],
                fetched: 0,
            }),
            ready: Condvar::new(),
            total,
            duration_ms,
            loudness_db,
            opus,
            feed,
            done: tokio::sync::watch::Sender::new(false),
            changed: tokio::sync::Notify::new(),
            failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        })
    }

    pub fn is_complete(&self) -> bool {
        self.inner
            .lock()
            .unwrap()
            .blocks
            .iter()
            .all(Option::is_some)
    }

    pub fn head_in_memory(&self) -> Duration {
        let inner = self.inner.lock().unwrap();
        let n = inner.blocks.iter().take_while(|b| b.is_some()).count();
        let secs = if n == inner.blocks.len() {
            self.duration_ms as f64 / 1000.0
        } else {
            block_start(n) as f64 / self.total.max(1) as f64 * self.duration_ms as f64 / 1000.0
        };
        Duration::from_secs_f64(secs.max(0.0))
    }

    pub fn warm_head(&self, max_wait: Duration) {
        let deadline = std::time::Instant::now() + max_wait;
        let mut inner = self.inner.lock().unwrap();
        let need = HEAD_BLOCKS.min(inner.blocks.len());
        while !inner.cancelled
            && inner.error.is_none()
            && (0..need).any(|i| inner.blocks[i].is_none())
        {
            let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) else {
                break;
            };
            let (guard, res) = self.ready.wait_timeout(inner, left).unwrap();
            inner = guard;
            if res.timed_out() {
                break;
            }
        }
    }

    pub async fn finished(&self) {
        let _ = self.done.subscribe().wait_for(|d| *d).await;
    }

    pub fn error(&self) -> Option<String> {
        self.inner.lock().unwrap().error.clone()
    }

    pub fn failure(&self) -> Option<DownloadFailure> {
        let inner = self.inner.lock().unwrap();
        Some(DownloadFailure {
            reason: inner.error.as_ref()?.clone(),
        })
    }

    pub fn filling(&self) -> bool {
        let inner = self.inner.lock().unwrap();
        !inner.cancelled
            && inner.error.is_none()
            && (0..inner.limit).any(|i| inner.blocks[i].is_none() && inner.in_window(i))
    }

    pub fn cancel(&self) {
        self.inner.lock().unwrap().cancelled = true;
        self.ready.notify_all();
        self.changed.notify_waiters();
    }

    async fn stopped(&self) {
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            {
                let inner = self.inner.lock().unwrap();
                if inner.cancelled || inner.error.is_some() {
                    return;
                }
            }
            changed.await;
        }
    }

    fn claim(&self) -> Claim {
        let mut inner = self.inner.lock().unwrap();
        if inner.cancelled || inner.error.is_some() {
            return Claim::Done;
        }
        let n = inner.blocks.len();
        let start = inner.want.min(n.saturating_sub(1));
        let mut missing = false;
        for i in (start..n).chain(0..start) {
            if inner.blocks[i].is_some() || inner.in_flight[i] {
                continue;
            }
            missing = true;
            if i < inner.limit && inner.in_window(i) {
                inner.in_flight[i] = true;
                return Claim::Block(i);
            }
        }

        if missing || (inner.windowed && inner.readers > 0) {
            Claim::Wait
        } else {
            Claim::Done
        }
    }

    fn put(&self, idx: usize, data: Bytes) {
        let mut inner = self.inner.lock().unwrap();
        inner.blocks[idx] = Some(data);
        inner.in_flight[idx] = false;
        if !std::mem::replace(&mut inner.ever[idx], true) {
            inner.fetched += 1;
            if inner.fetched == inner.blocks.len() {
                self.done.send_replace(true);
            }
        }
        if inner.windowed && !inner.wants.is_empty() {
            for i in 0..inner.blocks.len() {
                if inner.blocks[i].is_some() && !inner.in_window(i) {
                    inner.blocks[i] = None;
                }
            }
        }
        self.ready.notify_all();
    }

    pub fn failed_flag(&self) -> Arc<std::sync::atomic::AtomicBool> {
        self.failed.clone()
    }

    fn fail(&self, err: String) {
        log::error!("download failed: {err}");
        FAIL_FROM.store(usize::MAX, std::sync::atomic::Ordering::Relaxed);
        self.failed
            .store(true, std::sync::atomic::Ordering::Release);
        let mut inner = self.inner.lock().unwrap();
        inner.error = Some(err);
        drop(inner);
        self.ready.notify_all();
        self.changed.notify_waiters();
    }

    fn range(&self, idx: usize) -> (u64, u64) {
        (block_start(idx), block_start(idx + 1).min(self.total) - 1)
    }
}

struct UrlSlot {
    url: tokio::sync::Mutex<(Media, u32)>,
    refresh: Option<Refresh>,
}

impl UrlSlot {
    async fn renew(&self, seen: u32) -> bool {
        let mut slot = self.url.lock().await;
        if slot.1 != seen {
            return true;
        }
        let Some(refresh) = self.refresh.as_ref() else {
            return false;
        };
        if slot.1 >= MAX_REFRESHES {
            log::warn!("stream URL still refused after {MAX_REFRESHES} refreshes");
            return false;
        }
        match refresh().await {
            Ok(media) => {
                log::info!("stream URL refreshed after 403");
                *slot = (media, slot.1 + 1);
                true
            }
            Err(e) => {
                log::warn!("stream URL refresh failed: {e:#}");
                false
            }
        }
    }

    async fn fall_back(&self, tried_host: &str) -> bool {
        let mut slot = self.url.lock().await;
        let Media::File(url) = &mut slot.0;
        let urls = std::slice::from_mut(url);
        if !urls.iter().any(|u| host_of(u) == Some(tried_host)) {
            return true;
        }

        let Some(next) = urls
            .iter()
            .map(|u| second_host(u))
            .collect::<Option<Vec<String>>>()
        else {
            return false;
        };
        log::warn!("stream host unreachable or not answering, trying the other one YouTube named");
        urls.clone_from_slice(&next);
        true
    }
}

fn host_of(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    rest.split(['/', ':', '?']).next()
}

pub(crate) fn second_host(url: &str) -> Option<String> {
    let host = host_of(url)?;
    if !host.ends_with(".googlevideo.com") {
        return None;
    }

    let param = |name: &str| {
        let query = url.split_once('?').map_or("", |(_, query)| query);
        query
            .split('&')
            .find_map(|p| p.strip_prefix(name)?.strip_prefix('='))
    };

    let mn = param("mn")?.replace("%2C", ",").replace("%2c", ",");
    let cluster = mn.split(',').nth(1)?;
    let server = param("fvip")?;
    let fits = |s: &str, ok: fn(char) -> bool| !s.is_empty() && s.chars().all(ok);
    if !cluster.starts_with("sn-")
        || !fits(cluster, |c| c.is_ascii_alphanumeric() || c == '-')
        || !fits(server, |c| c.is_ascii_digit())
    {
        return None;
    }
    let next = format!("rr{server}---{cluster}.googlevideo.com");
    (next != host).then(|| url.replacen(&format!("//{host}"), &format!("//{next}"), 1))
}

fn unresponsive(e: &anyhow::Error) -> bool {
    e.is::<Stalled>()
        || e.downcast_ref::<reqwest::Error>()
            .is_some_and(reqwest::Error::is_connect)
}

#[derive(Debug)]
struct Stalled;

impl std::fmt::Display for Stalled {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "no data for {} s", STALL.as_secs())
    }
}

impl std::error::Error for Stalled {}

pub type Ahead = Arc<dyn Fn() -> Option<Arc<Shared>> + Send + Sync>;

pub async fn download(
    http: reqwest::Client,
    media: Media,
    ua: String,
    shared: Arc<Shared>,
    refresh: Option<Refresh>,
) {
    download_behind(http, media, ua, shared, refresh, None).await;
}

pub async fn download_behind(
    http: reqwest::Client,
    media: Media,
    ua: String,
    shared: Arc<Shared>,
    refresh: Option<Refresh>,
    ahead: Option<Ahead>,
) {
    let slot = Arc::new(UrlSlot {
        url: tokio::sync::Mutex::new((media, 0)),
        refresh,
    });
    let mut set = tokio::task::JoinSet::new();
    for worker in 0..WORKERS {
        let (http, ua, shared, slot, ahead) = (
            http.clone(),
            ua.clone(),
            shared.clone(),
            slot.clone(),
            ahead.clone(),
        );
        set.spawn(async move {
            tokio::time::sleep(WORKER_STAGGER * worker as u32).await;
            loop {
                if let Some(ahead) = &ahead {
                    while ahead().is_some_and(|s| !Arc::ptr_eq(&s, &shared) && s.filling()) {
                        tokio::time::sleep(Duration::from_millis(250)).await;
                    }
                }

                let changed = shared.changed.notified();
                tokio::pin!(changed);
                changed.as_mut().enable();
                let idx = match shared.claim() {
                    Claim::Block(idx) => idx,
                    Claim::Wait => {
                        changed.await;
                        continue;
                    }
                    Claim::Done => break,
                };
                let (a, b) = shared.range(idx);
                let what = format!("range {a}-{b}");
                let mut attempt = 0;
                loop {
                    let (url, range, version) = {
                        let slot = slot.url.lock().await;
                        let Media::File(url) = &slot.0;
                        (format!("{url}&range={a}-{b}"), (a, b), slot.1)
                    };

                    let client = if version > 0 {
                        crate::proxy::http()
                    } else {
                        http.clone()
                    };
                    let res = if idx >= FAIL_FROM.load(std::sync::atomic::Ordering::Relaxed) {
                        Err(anyhow::anyhow!("simulated network failure"))
                    } else if idx >= REFUSE_FROM.load(std::sync::atomic::Ordering::Relaxed) {
                        Err(anyhow::Error::new(SimulatedRefusal))
                    } else {
                        fetch(&client, &url, &ua, range).await
                    };
                    match res {
                        Ok(data) => {
                            shared.put(idx, data);
                            break;
                        }
                        Err(e) if is_forbidden(&e) && slot.renew(version).await => {}

                        Err(e)
                            if unresponsive(&e)
                                && slot.fall_back(host_of(&url).unwrap_or_default()).await =>
                        {
                            log::warn!("{what}: {e:#}");
                        }
                        Err(e) if attempt < RETRIES && !is_forbidden(&e) => {
                            attempt += 1;
                            log::warn!("{what}: {e:#} (retry {attempt})");
                            tokio::time::sleep(Duration::from_millis(
                                400 * (attempt * attempt) as u64,
                            ))
                            .await;
                        }
                        Err(e) => {
                            let refreshed = slot.url.lock().await.1;
                            let refused = is_forbidden(&e);
                            let tail = if refused {
                                format!(" after {refreshed} URL refresh(es)")
                            } else {
                                String::new()
                            };
                            shared.fail(format!("{what}: {e:#}{tail}"));
                            return;
                        }
                    }
                }
            }
        });
    }
    let stopped = shared.stopped();
    tokio::pin!(stopped);
    loop {
        tokio::select! {
            _ = &mut stopped => {
                set.shutdown().await;
                break;
            }
            next = set.join_next() => {
                if next.is_none() {
                    break;
                }
            }
        }
    }
    shared.done.send_replace(true);
}

fn is_forbidden(e: &anyhow::Error) -> bool {
    e.is::<SimulatedRefusal>()
        || e.downcast_ref::<reqwest::Error>()
            .and_then(reqwest::Error::status)
            .is_some_and(|s| s == reqwest::StatusCode::FORBIDDEN)
}

#[derive(Debug)]
struct SimulatedRefusal;

impl std::fmt::Display for SimulatedRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("HTTP status client error (403 Forbidden) (simulated)")
    }
}

impl std::error::Error for SimulatedRefusal {}

static FAIL_FROM: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);

static REFUSE_FROM: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(usize::MAX);

pub fn init_dev_hooks() {
    if let Some(b) = std::env::var("YTM_STREAM_FAIL")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        FAIL_FROM.store(b, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(b) = std::env::var("YTM_STREAM_REFUSE")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        REFUSE_FROM.store(b, std::sync::atomic::Ordering::Relaxed);
    }
}

async fn fetch(
    http: &reqwest::Client,
    url: &str,
    ua: &str,
    range: (u64, u64),
) -> anyhow::Result<Bytes> {
    let stalled = || anyhow::Error::new(Stalled);
    let req = http.get(url).header("User-Agent", ua);

    let mut resp = tokio::time::timeout(STALL, req.send())
        .await
        .map_err(|_| stalled())?
        .and_then(reqwest::Response::error_for_status)
        .map_err(reqwest::Error::without_url)?;
    let expect = range.1 - range.0 + 1;
    let mut buf = bytes::BytesMut::with_capacity(expect as usize);
    while let Some(chunk) = tokio::time::timeout(STALL, resp.chunk())
        .await
        .map_err(|_| stalled())?
        .map_err(reqwest::Error::without_url)?
    {
        buf.extend_from_slice(&chunk);
    }
    anyhow::ensure!(
        buf.len() as u64 == expect,
        "short read: {} of {expect} bytes",
        buf.len()
    );
    Ok(buf.freeze())
}

pub struct StreamReader {
    shared: Arc<Shared>,
    pos: u64,
    id: u64,
    block: usize,
}

impl StreamReader {
    pub fn new(shared: Arc<Shared>) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        {
            let mut inner = shared.inner.lock().unwrap();
            inner.readers += 1;
            inner.limit = inner.blocks.len();
            inner.wants.push((id, 0));
        }
        shared.changed.notify_waiters();
        Self {
            shared,
            pos: 0,
            id,
            block: 0,
        }
    }
}

impl Drop for StreamReader {
    fn drop(&mut self) {
        let mut inner = self.shared.inner.lock().unwrap();
        inner.readers -= 1;
        inner.wants.retain(|&(id, _)| id != self.id);
        if inner.readers == 0 {
            inner.cancelled = true;
        }
        self.shared.changed.notify_waiters();
    }
}

impl StreamReader {
    pub fn block_at(&mut self, idx: usize) -> io::Result<Bytes> {
        let mut inner = self.shared.inner.lock().unwrap();
        inner.want = idx;
        if idx != self.block {
            self.block = idx;
            if let Some(w) = inner.wants.iter_mut().find(|(id, _)| *id == self.id) {
                w.1 = idx;
            }
            if inner.windowed {
                self.shared.changed.notify_waiters();
            }
        }
        loop {
            if let Some(b) = &inner.blocks[idx] {
                return Ok(b.clone());
            }
            if let Some(e) = &inner.error {
                return Err(io::Error::other(e.clone()));
            }
            if inner.cancelled {
                return Err(io::Error::other("download cancelled"));
            }
            inner = self.shared.ready.wait(inner).unwrap();
        }
    }
}

impl Read for StreamReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() || self.pos >= self.shared.total {
            return Ok(0);
        }
        let idx = block_of(self.pos);
        let block = self.block_at(idx)?;
        let off = (self.pos - block_start(idx)) as usize;
        let n = out.len().min(block.len() - off);
        out[..n].copy_from_slice(&block[off..off + n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for StreamReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let total = self.shared.total as i64;
        let new = match to {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::End(off) => total + off,
            SeekFrom::Current(off) => self.pos as i64 + off,
        };
        if new < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "seek before start",
            ));
        }
        self.pos = new as u64;
        Ok(self.pos)
    }
}

pub fn decoder(shared: Arc<Shared>, seekable: bool) -> anyhow::Result<TrackDecoder> {
    let size = shared.total;
    if shared.opus {
        let duration_ms = shared.duration_ms;
        return Ok(TrackDecoder::Opus(Box::new(crate::opus::OpusSource::new(
            StreamReader::new(shared),
            size,
            duration_ms,
        )?)));
    }
    let mut reader = StreamReader::new(shared);
    let elst = reader.block_at(0).ok().and_then(|b| parse_mp4_elst(&b));
    let dec = rodio::Decoder::builder()
        .with_data(reader)
        .with_byte_len(size)
        .with_seekable(seekable)
        .with_mime_type("audio/mp4")
        .with_hint("m4a")
        .build()?;
    Ok(TrackDecoder::Aac(Mp4Trim::new(dec, elst)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Mp4Elst {
    movie_timescale: u32,
    media_timescale: u32,
    segment_duration: u64,
    media_time: u64,
}

pub struct Mp4Trim<S> {
    inner: S,
    channels: usize,
    rate: u32,
    lead_samples: usize,
    total_samples: Option<usize>,
    skip: usize,
    remaining: Option<usize>,
}

impl<S: rodio::Source> Mp4Trim<S> {
    fn new(inner: S, elst: Option<Mp4Elst>) -> Self {
        let (channels, rate) = (inner.channels().get() as usize, inner.sample_rate().get());
        let scale =
            |v: u64, ts: u32| ((v as u128 * rate as u128 + ts as u128 / 2) / ts as u128) as usize;
        let (lead_samples, total_samples) = match elst {
            Some(e) if e.media_timescale > 0 && e.movie_timescale > 0 => {
                let lead = scale(e.media_time, e.media_timescale);

                if lead <= rate as usize {
                    let total = (e.segment_duration > 0)
                        .then(|| scale(e.segment_duration, e.movie_timescale) * channels);
                    (lead * channels, total)
                } else {
                    (0, None)
                }
            }
            _ => (0, None),
        };
        Self {
            inner,
            channels,
            rate,
            lead_samples,
            total_samples,
            skip: lead_samples,
            remaining: total_samples,
        }
    }

    fn samples_to_dur(&self, samples: usize) -> Duration {
        Duration::from_secs_f64(
            samples as f64 / (self.channels.max(1) as f64 * self.rate.max(1) as f64),
        )
    }
}

impl<S: rodio::Source> Iterator for Mp4Trim<S> {
    type Item = rodio::Sample;

    fn next(&mut self) -> Option<rodio::Sample> {
        while self.skip > 0 {
            self.inner.next()?;
            self.skip -= 1;
        }
        if let Some(rem) = &mut self.remaining {
            if *rem == 0 {
                return None;
            }
            *rem -= 1;
        }
        self.inner.next()
    }
}

impl<S: rodio::Source> rodio::Source for Mp4Trim<S> {
    fn current_span_len(&self) -> Option<usize> {
        match (self.inner.current_span_len(), self.remaining) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
    fn channels(&self) -> rodio::ChannelCount {
        self.inner.channels()
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.inner.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.total_samples
            .map(|s| self.samples_to_dur(s))
            .or_else(|| self.inner.total_duration())
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        if pos.is_zero() {
            self.inner.try_seek(Duration::ZERO)?;
            self.skip = self.lead_samples;
            self.remaining = self.total_samples;
            return Ok(());
        }
        self.inner
            .try_seek(pos + self.samples_to_dur(self.lead_samples))?;
        self.skip = 0;
        let at_samples = (pos.as_secs_f64() * self.rate as f64).round() as usize * self.channels;
        self.remaining = self.total_samples.map(|t| t.saturating_sub(at_samples));
        Ok(())
    }
}

fn mp4_timescale(body: &[u8]) -> Option<u32> {
    match *body.first()? {
        0 => crate::mp4::be32(body, 12),
        1 => crate::mp4::be32(body, 20),
        _ => None,
    }
}

fn mp4_elst_entry(body: &[u8]) -> Option<(u64, u64)> {
    if crate::mp4::be32(body, 4)? != 1 {
        return None;
    }
    let (dur, mt, rate_off) = match *body.first()? {
        0 => (
            crate::mp4::be32(body, 8)? as u64,
            crate::mp4::be32(body, 12)? as i32 as i64,
            16,
        ),
        1 => (
            crate::mp4::be64(body, 8)?,
            crate::mp4::be64(body, 16)? as i64,
            24,
        ),
        _ => return None,
    };
    (crate::mp4::be32(body, rate_off)? == 0x0001_0000 && mt >= 0).then_some((dur, mt as u64))
}

fn mp4_children_clipped(mut b: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let size = crate::mp4::be32(b, 0)? as usize;
        let kind = b.get(4..8)?;
        if size < 8 {
            return None;
        }
        let body = &b[8..size.min(b.len())];
        b = b.get(size..).unwrap_or_default();
        Some((kind, body))
    })
}

fn parse_mp4_elst(mut head: &[u8]) -> Option<Mp4Elst> {
    let moov = loop {
        let raw = crate::mp4::be32(head, 0)? as u64;
        let kind = head.get(4..8)?;
        let (hdr, size) = match raw {
            0 => (8, head.len() as u64),
            1 => (16, crate::mp4::be64(head, 8)?),
            n => (8, n),
        };
        if size < hdr as u64 {
            return None;
        }
        if kind == b"moov" {
            let end = usize::try_from(size).unwrap_or(head.len()).min(head.len());
            break &head[hdr..end];
        }
        head = head.get(usize::try_from(size).ok()?..)?;
    };
    let movie_timescale = mp4_timescale(crate::mp4::find(moov, &["mvhd"])?)?;
    fn child<'a>(b: &'a [u8], kind: &[u8]) -> Option<&'a [u8]> {
        mp4_children_clipped(b)
            .find(|(k, _)| *k == kind)
            .map(|(_, body)| body)
    }
    mp4_children_clipped(moov)
        .filter(|(k, _)| *k == b"trak")
        .find_map(|(_, trak)| {
            let (segment_duration, media_time) =
                mp4_elst_entry(crate::mp4::find(trak, &["edts", "elst"])?)?;
            let media_timescale = mp4_timescale(child(child(trak, b"mdia")?, b"mdhd")?)?;
            Some(Mp4Elst {
                movie_timescale,
                media_timescale,
                segment_duration,
                media_time,
            })
        })
}

pub enum TrackDecoder {
    Aac(Mp4Trim<rodio::Decoder<StreamReader>>),
    Opus(Box<crate::opus::OpusSource>),
}

impl Iterator for TrackDecoder {
    type Item = rodio::Sample;

    fn next(&mut self) -> Option<rodio::Sample> {
        match self {
            Self::Aac(d) => d.next(),
            Self::Opus(d) => d.next(),
        }
    }
}

impl rodio::Source for TrackDecoder {
    fn current_span_len(&self) -> Option<usize> {
        match self {
            Self::Aac(d) => d.current_span_len(),
            Self::Opus(d) => d.current_span_len(),
        }
    }
    fn channels(&self) -> rodio::ChannelCount {
        match self {
            Self::Aac(d) => d.channels(),
            Self::Opus(d) => d.channels(),
        }
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        match self {
            Self::Aac(d) => d.sample_rate(),
            Self::Opus(d) => d.sample_rate(),
        }
    }
    fn total_duration(&self) -> Option<Duration> {
        match self {
            Self::Aac(d) => d.total_duration(),
            Self::Opus(d) => d.total_duration(),
        }
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        match self {
            Self::Aac(d) => d.try_seek(pos),
            Self::Opus(d) => d.try_seek(pos),
        }
    }
}

#[cfg(test)]
impl Shared {
    pub fn from_bytes(data: Vec<u8>, duration_ms: u64, loudness_db: Option<f32>) -> Arc<Self> {
        let total = data.len() as u64;
        let data = Bytes::from(data);

        let opus = data.starts_with(b"OggS") || data.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]);
        let shared = Self::new(total, duration_ms, loudness_db, opus, false);
        let n = shared.inner.lock().unwrap().blocks.len();
        let blocks: Vec<Option<Bytes>> = (0..n)
            .map(|i| {
                Some(data.slice(block_start(i) as usize..block_start(i + 1).min(total) as usize))
            })
            .collect();
        {
            let mut inner = shared.inner.lock().unwrap();
            inner.blocks = blocks;
            inner.windowed = false;
            inner.ever = vec![true; n];
            inner.fetched = n;
        }
        shared.done.send_replace(true);
        shared
    }
}

#[cfg(test)]
impl Shared {
    pub fn bytes(&self) -> Option<Vec<u8>> {
        let inner = self.inner.lock().unwrap();
        let mut out = Vec::with_capacity(self.total as usize);
        for b in &inner.blocks {
            out.extend_from_slice(b.as_ref()?);
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests;
