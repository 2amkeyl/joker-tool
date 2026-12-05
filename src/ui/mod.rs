mod ab_loop;
mod actions;
mod arrive;
mod autoscroll;
mod bar_swipe;
mod collections;
mod colorpick;
mod dev;
mod dialogs;
mod file_picker;
mod find;
mod hotkeys;
mod integrations;
mod karaoke;
mod lists;
mod lyric_prefs;
mod notes;
mod nowplaying;
mod pace;
pub(crate) mod pages;
mod palette;
mod playback;
mod presence;
mod queue;
mod recognize;
mod responses;
mod resume;
mod row_drag;
mod seek;
mod seek_wheel;
mod shell;
mod shuffle;
mod titlebar;
pub use titlebar::set_hwnd as set_titlebar_hwnd;
mod undo;
mod vector;
mod video_playback;
mod wheel;
pub(crate) mod widgets;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::Receiver;
use egui::{Color32, Ui};
use souvlaki::MediaControlEvent;

use crate::audio::{AudioEvent, AudioHandle};
use crate::backend::{ArtistPage, Backend, Explore, Library, Req, Resp, SearchResults};
use crate::link::Link;
use crate::lyrics::LyricsSet;
use crate::media::Media;
use crate::model::{Card, Chip, Shelf, Target, Track};
use crate::shader::Background;
use crate::theme;
use crate::ytm::Scope;
use dev::dev_var;
use dialogs::text_field;
use lists::Lists;
use queue::Queue;
pub use queue::Repeat;
use shuffle::{shuffle, shuffle_to_play};

#[derive(Clone, PartialEq, Hash, Debug)]
pub enum Page {
    Home,
    Explore,

    Mood(String),
    Library(LibTab),
    Search(String),
    Album(String),
    Playlist(String),
    Artist(String),
    Settings,
    Quest,
    Badge,
    HypeSquad,
}

#[derive(Clone, Copy, PartialEq, Hash, Debug)]
pub enum LibTab {
    Playlists,
}

impl LibTab {
    pub(super) const ALL: [Self; 1] = [Self::Playlists];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Playlists => crate::tr!("nav-playlists"),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum NpTab {
    Lyrics,
    UpNext,

    Art,
}

pub(super) const START_PAGES: [(&str, Page); 3] = [
    ("home", Page::Home),
    ("explore", Page::Explore),
    ("library", Page::Library(LibTab::Playlists)),
];

fn start_page_label(page: &Page) -> String {
    match page {
        Page::Home => crate::tr!("settings-home").to_owned(),
        Page::Explore => crate::tr!("nav-explore").to_owned(),
        Page::Library(tab) => crate::tr!("nav-library-section", tab = tab.label()),
        Page::Mood(_)
        | Page::Search(_)
        | Page::Album(_)
        | Page::Playlist(_)
        | Page::Artist(_)
        | Page::Settings
        | Page::Quest
        | Page::Badge
        | Page::HypeSquad => crate::tr!("settings-home").to_owned(),
    }
}

fn start_choice(saved: &str) -> Page {
    START_PAGES
        .into_iter()
        .find(|(k, ..)| *k == saved)
        .map_or(Page::Home, |(.., p)| p)
}

fn start_page(choice: &Page) -> Page {
    choice.clone()
}

#[derive(Clone, Copy, PartialEq)]
pub enum AccentSource {
    Theme,

    System,

    File,
    Custom(Color32),
}

impl AccentSource {
    fn from_key(v: &str) -> Self {
        match v {
            "system" => Self::System,
            "file" => Self::File,
            v => crate::preset::hex(v).map_or(Self::Theme, Self::Custom),
        }
    }

    fn key(self) -> String {
        match self {
            Self::Theme => String::new(),
            Self::System => "system".into(),
            Self::File => "file".into(),
            Self::Custom(c) => egui::ecolor::HexColor::Hex6(c).to_string(),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Theme => crate::tr!("ui-theme"),
            Self::System => crate::tr!("ui-system"),
            Self::File => crate::tr!("ui-from-file"),
            Self::Custom(_) => crate::tr!("settings-custom"),
        }
    }
}

pub enum Action {
    Play(Vec<Track>, usize),

    PlayFound(Vec<Track>, usize),

    Shuffle(Vec<Track>),
    PlayCollection(Target, bool),

    Open(Target),

    OpenLink(Link, bool),
    PlayNext(Track),
    Enqueue(Track),
    Go(Page),
    QueueJump(usize),
    QueueRemove(usize),

    QueueClear,

    Undo,

    QueueMove { from: usize, gap: usize, id: String },

    QueueInsert { gap: usize, track: Track },
    Seek(f32),

    LoopStart(f32),
    LoopEnd(f32),
    LoopClear,

    Share(Target),

    Pin(String, bool),
    AddToPlaylist(Vec<Track>),

    RemoveFromPlaylist(Vec<usize>),

    PlaylistMove { from: usize, gap: usize },
    NewPlaylist(Vec<Track>),
    EditPlaylist,

    DeletePlaylist,

    HomeChip(Option<String>),
    OpenNowPlaying(bool),

    TogglePlay,
}

enum Dialog {
    PickPlaylist { tracks: Vec<Track>, query: String },
    NewPlaylist { title: String, tracks: Vec<Track> },

    EditPlaylist { id: String, title: String },
    ConfirmDelete { id: String, title: String },

    ConfirmClearCache,
}

#[derive(Default, PartialEq, Eq)]
enum BackupPrompt {
    #[default]
    Hidden,
    Open,
    Dismissed,
}

#[derive(Default)]
pub struct Selection {
    pub page: Option<Page>,

    pub rows: std::collections::BTreeSet<usize>,
    pub anchor: Option<usize>,

    pub active: bool,
}

impl Selection {
    pub fn on(&self, page: &Page) -> bool {
        self.page.as_ref() == Some(page) && (self.active || !self.rows.is_empty())
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn start(&mut self, page: &Page) {
        *self = Self {
            page: Some(page.clone()),
            active: true,
            ..Self::default()
        };
    }

    pub fn pick(&mut self, page: &Page, i: usize, range: bool, shown: Option<&[usize]>) {
        if self.page.as_ref() != Some(page) {
            *self = Self {
                page: Some(page.clone()),
                ..Self::default()
            };
        }
        match self.anchor.filter(|_| range) {
            Some(a) => self.rows.extend(find::run(shown, a, i)),
            None => {
                if !self.rows.remove(&i) {
                    self.rows.insert(i);
                }
                self.anchor = Some(i);
            }
        }
    }
}

pub struct HomeState {
    pub chips: Vec<Chip>,
    pub shelves: Vec<Shelf>,
    pub continuation: Option<String>,

    pub loading_more: Option<f64>,
}

pub struct Channels {
    pub resp_rx: Receiver<Resp>,
    pub audio_rx: Receiver<AudioEvent>,
    pub media_rx: Receiver<MediaControlEvent>,
}

type ProxyTest = Option<Option<(bool, String)>>;

pub struct App {
    backend: Backend,
    audio: AudioHandle,
    ch: Channels,
    media: Option<Media>,

    awake: Option<crate::awake::Awake>,

    resume_at: Option<Duration>,

    resume_counts: bool,

    listened_at: u64,

    queue_source: Option<Target>,

    played_title: Option<(Target, String)>,

    play_pending: Option<(Target, bool)>,

    link_pending: Option<Link>,

    link_preview: Option<(Link, Result<Track, String>)>,
    bg: Option<Background>,

    page: Page,
    joker: crate::joker::State,

    start_page: Page,
    back: Vec<Page>,
    forward: Vec<Page>,
    page_changed: f64,

    page_insets: [f32; 2],

    track_art: Option<crate::art::Art>,

    page_scrolled: f32,
    loading: bool,

    load_failed: bool,

    offline: bool,

    online_check: Option<f64>,

    online_wait: f64,
    search_text: String,

    suggestions: (String, Vec<crate::ytm::Suggestion>, Vec<Card>),

    suggest_sel: Option<usize>,

    suggest_round: u64,

    suggest_due: Option<f64>,

    home: Option<HomeState>,
    home_loading: bool,

    home_mood: bool,
    explore: Option<Explore>,

    mood: Option<crate::ytm::MoodPage>,
    search: Option<SearchResults>,

    search_all: Option<(String, Scope, crate::backend::SearchSection)>,

    lists: Lists,
    local_library: crate::library::LocalLibrary,

    sorting: HashMap<String, lists::SortWait>,
    artist: Option<ArtistPage>,

    library: Option<Library>,

    library_requested: std::time::Instant,

    selection: Selection,
    find: find::ListFind,

    sidebar_cache: Option<Vec<Card>>,

    pinned: Vec<String>,

    resume: resume::Points,

    left_from: Option<String>,

    picked: bool,
    queue: Queue,
    generation: u64,

    gen_counter: u64,

    staged: Option<StagedNext>,
    buffering: bool,

    skip_streak: u32,

    recoveries: u32,

    normalize: crate::audio::Normalize,
    log_volume: bool,

    pause_fade: bool,

    skip_silence: bool,

    keep_screen_on: bool,
    backup_stream: bool,

    backup_prompt: BackupPrompt,
    reveal_backup_setting: bool,
    backup_setting_highlight_until: f64,

    animated_covers: bool,

    cover_clip: Option<nowplaying::CoverClip>,

    clip_art: Option<(String, crate::art::Art)>,

    hide_explicit: bool,

    restricted_mode: bool,

    discord: Option<crate::discord::Discord>,

    discord_enabled: bool,

    discord_sent: Option<crate::discord::Card>,

    discord_prefs: crate::discord::Prefs,

    artist_pics: HashMap<String, Option<crate::discord::Badge>>,

    hotkeys: hotkeys::State,

    recognize: Arc<crate::recognize::Recognizer>,

    recognizing: recognize::Recognizing,

    locale: crate::locale::Locale,

    video_state: video_playback::State,

    destination: crate::destination::Destination,
    destination_name: String,
    output_devices: Vec<crate::audio::OutputDevice>,
    ended: bool,
    radio_pending: Option<u64>,
    radio_asks: u64,
    seek_drag: Option<f32>,

    seek_wheel: seek_wheel::SeekWheel,

    art_key: Option<String>,

    art_uncovered: bool,
    art_changed: f64,
    art_brightness: f32,
    accent: Color32,

    theme_id: String,

    chrome_applied: Option<String>,

    accent_source: AccentSource,

    accent_controls: bool,
    anim_bg: bool,

    bg_speed: f32,
    bg_brightness: f32,

    anim_speed: f32,

    flat_bg: bool,

    flat_color: Option<egui::Color32>,

    glass_on: bool,

    reactive_bg: bool,

    visualizer: bool,

    dim_bright: bool,

    smooth_scroll: bool,

    seek_knob_always: bool,

    centered_search_bar: bool,

    time_left: bool,

    sponsorblock: bool,

    gapless: bool,

    crossfade: bool,
    crossfade_secs: u32,

    crossfade_skips: bool,

    eq_on: bool,
    eq_gains: crate::audio::eq::Gains,
    eq_no_clip: bool,

    stereo: crate::audio::stereo::Settings,

    tempo_on: bool,
    speed: f32,

    keep_pitch: bool,

    transpose: i32,

    handoff: bool,

    sleep: Option<Sleep>,

    segments: Option<(String, Vec<crate::sponsorblock::Segment>)>,
    segment_skipped: f64,

    ab_loop: Option<ab_loop::AbLoop>,
    loop_sought: Option<std::time::Instant>,

    bg_time: f64,

    layer_time: f64,
    last_frame: f64,
    search_rect: Option<egui::Rect>,
    search_focused: bool,

    search_refocus: bool,

    wheel: wheel::Glide,

    autoscroll: autoscroll::Autoscroll,

    np_open: bool,
    np_tab: NpTab,
    queue_open: bool,

    queue_w: f32,

    queue_float: Option<egui::Rect>,

    row_drag: Option<row_drag::RowDrag>,

    settings_open: bool,
    settings_tab: pages::SettingsTab,
    settings_query: String,

    settings_page: bool,
    palette: palette::Palette,
    fullscreen: bool,

    lyrics: Option<(String, LyricsSet)>,

    lyrics_extras: Option<(String, String, String, crate::translate::Extras)>,

    extras_asked: Option<(String, String, String)>,
    show_roman: bool,
    show_trans: bool,

    quick_lyric_scroll: bool,

    lyrics_full_rate: bool,

    full_rate_frame: bool,
    lyric_prefs: lyric_prefs::Prefs,
    lyric_view: karaoke::View,
    lyric_clock: lyric_prefs::Clock,

    record_angle: f64,

    toast: Option<(String, f64)>,

    undo: Option<undo::Undo>,

    storage: crate::cache::Storage,

    proxy_saved: crate::proxy::Setting,
    proxy_mode: crate::proxy::Setting,
    proxy_url: String,
    proxy_error: Option<String>,
    proxy_test: Arc<std::sync::Mutex<ProxyTest>>,

    restart_app: bool,

    media_cover: Arc<std::sync::Mutex<Option<(String, String)>>>,

    autostart: crate::autostart::Start,

    autostart_error: Option<String>,

    start_minimized: bool,

    pub(super) wgpu_renderer: bool,

    pub(super) disable_rtss: bool,

    window_title: String,

    exiting: bool,

    window_hidden: bool,

    good_window: Option<String>,

    sidebar_collapsed: bool,
    actions: Vec<Action>,
    dialog: Option<Dialog>,
    share_pending: Option<String>,
    smoke: Option<String>,

    zoom: f32,
}

pub(super) const CROSSFADE_MAX: u32 = 12;

fn parse_gains(s: &str) -> Option<crate::audio::eq::Gains> {
    let mut out = [0.0; 10];
    let mut parts = s.split(',');
    for g in &mut out {
        *g = parts
            .next()?
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())?
            .clamp(-crate::audio::eq::MAX_DB, crate::audio::eq::MAX_DB);
    }
    parts.next().is_none().then_some(out)
}

impl App {
    pub fn new(
        backend: Backend,
        audio: AudioHandle,
        ch: Channels,
        media: Option<Media>,
        bg: Option<Background>,
        storage: Option<&dyn eframe::Storage>,
    ) -> Self {
        let get = |k: &str| storage.and_then(|s| s.get_string(k));

        theme::set_font_choice(
            &dev_var("YTM_FONT")
                .map(str::to_owned)
                .or_else(|| get("font"))
                .unwrap_or_default(),
        );
        let wgpu_renderer =
            crate::renderer::load(backend.data_dir()) == crate::renderer::Renderer::Wgpu;
        let disable_rtss = crate::rtss::load(backend.data_dir());

        crate::legacy_media::init(backend.data_dir());
        let local_library = crate::library::LocalLibrary::load(backend.data_dir());
        let local_lists = Lists::default();
        let local_cards = local_library.playlist_cards();

        let backup_stream = get("backup_stream").is_some_and(|v| v == "1");
        backend.set_backup_stream(backup_stream);
        let hide_explicit = get("hide_explicit").is_some_and(|v| v == "1");
        let restricted_mode = get("restricted_mode").is_some_and(|v| v == "1");
        backend.set_hide_explicit(hide_explicit, restricted_mode);
        let discord_enabled = get("discord_enabled").is_none_or(|v| v == "1");
        let hotkeys = hotkeys::State::new(backend.data_dir());
        let locale = crate::locale::Locale::from_codes(
            get("content_language").as_deref(),
            get("content_country").as_deref(),
        );
        backend.set_locale(locale);
        backend.request(Req::Home(None));
        let start_choice = start_choice(&get("start_page").unwrap_or_default());
        let start = start_page(&start_choice);

        let mut app = Self {
            backend,
            audio,
            ch,
            media,
            awake: crate::awake::Awake::spawn(),
            resume_at: None,
            resume_counts: false,
            listened_at: 0,
            queue_source: None,
            played_title: None,
            play_pending: None,
            link_pending: None,
            link_preview: None,
            bg,
            page: Page::Home,
            joker: crate::joker::State::new(),
            start_page: start_choice,
            back: Vec::new(),
            forward: Vec::new(),
            page_changed: 0.0,
            page_insets: [0.0, 0.0],
            page_scrolled: 0.0,
            track_art: None,
            loading: false,
            load_failed: false,
            offline: false,
            online_check: None,
            online_wait: ONLINE_WAIT_FIRST,
            search_text: String::new(),
            suggestions: Default::default(),
            suggest_sel: None,
            suggest_round: 0,
            suggest_due: None,
            home: None,
            home_loading: true,
            explore: None,
            mood: None,
            search: None,
            search_all: None,
            lists: local_lists,
            local_library,
            sorting: HashMap::new(),
            artist: None,
            library: Some(Library {
                playlists: local_cards,
                albums: Vec::new(),
                artists: Vec::new(),
                playlists_failed: false,
                albums_failed: false,
                artists_failed: false,
            }),
            library_requested: std::time::Instant::now(),
            selection: Selection::default(),
            find: Default::default(),
            sidebar_cache: None,
            pinned: get("pinned_playlists")
                .and_then(|j| serde_json::from_str(&j).ok())
                .unwrap_or_default(),
            resume: get("resume_points")
                .and_then(|j| serde_json::from_str(&j).ok())
                .unwrap_or_default(),
            left_from: None,
            picked: false,
            queue: Queue::new(match get("repeat").as_deref() {
                Some("all") => Repeat::All,
                Some("one") => Repeat::One,
                _ => Repeat::Off,
            }),
            generation: 0,
            gen_counter: 0,
            staged: None,
            buffering: false,
            skip_streak: 0,
            recoveries: 0,
            normalize: get("normalize")
                .map_or_else(Default::default, |v| crate::audio::Normalize::from_key(&v)),
            log_volume: get("log_volume").is_none_or(|v| v == "1"),
            pause_fade: get("pause_fade").is_none_or(|v| v == "1"),
            skip_silence: get("skip_silence").is_some_and(|v| v == "1"),
            keep_screen_on: get("keep_screen_on").is_some_and(|v| v == "1"),
            backup_stream,
            backup_prompt: BackupPrompt::default(),
            reveal_backup_setting: false,
            backup_setting_highlight_until: 0.0,
            animated_covers: true,
            cover_clip: None,
            clip_art: None,
            hide_explicit,
            discord: discord_enabled
                .then(crate::discord::Discord::spawn)
                .flatten(),
            discord_enabled,
            discord_sent: None,
            discord_prefs: get("discord")
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default(),
            artist_pics: HashMap::new(),
            hotkeys,
            recognize: crate::recognize::Recognizer::new(),
            recognizing: Default::default(),
            restricted_mode,
            locale,
            video_state: video_playback::State::default(),
            destination: crate::destination::Destination::parse(
                &get("output_device").unwrap_or_default(),
            ),
            destination_name: get("output_device_name").unwrap_or_default(),
            output_devices: Vec::new(),
            storage: Default::default(),
            autostart: crate::autostart::Start::from_key(&get("autostart").unwrap_or_default()),
            autostart_error: None,
            start_minimized: crate::autostart::launched()
                && crate::autostart::Start::from_key(&get("autostart").unwrap_or_default())
                    == crate::autostart::Start::Minimized,
            wgpu_renderer,
            disable_rtss,
            window_title: "YT Music".to_owned(),
            exiting: false,
            window_hidden: false,
            good_window: get("window"),
            sidebar_collapsed: get("sidebar_collapsed").is_none_or(|v| v == "1"),
            proxy_saved: crate::proxy::active().clone(),
            proxy_mode: crate::proxy::active().clone(),
            proxy_url: match crate::proxy::active() {
                crate::proxy::Setting::Custom(u) => u.clone(),
                _ => String::new(),
            },
            proxy_error: None,
            proxy_test: Default::default(),
            restart_app: false,
            media_cover: Default::default(),
            ended: false,
            radio_pending: None,
            radio_asks: 0,
            seek_drag: None,
            seek_wheel: seek_wheel::SeekWheel::default(),
            art_key: None,
            art_uncovered: false,
            art_changed: -10.0,
            art_brightness: 0.0,
            accent: theme::RED,

            theme_id: crate::preset::DEFAULT_ID.to_owned(),
            chrome_applied: None,

            accent_source: AccentSource::from_key(&get("custom_accent").unwrap_or_default()),
            accent_controls: get("accent_controls").is_some_and(|v| v == "1"),
            anim_bg: get("anim_bg").is_none_or(|v| v == "1"),
            bg_speed: shell::load_factor(get("bg_speed"), shell::BG_SPEED),
            bg_brightness: shell::load_factor(get("bg_brightness"), shell::BG_BRIGHTNESS),
            anim_speed: shell::load_anim_speed(get("anim_speed")),
            flat_bg: get("flat_bg").is_some_and(|v| v == "1"),
            flat_color: get("flat_color").as_deref().and_then(crate::preset::hex),
            glass_on: get("glass_on").is_none_or(|v| v == "1"),
            reactive_bg: get("reactive_bg").is_none_or(|v| v == "1"),
            visualizer: get("visualizer").is_some_and(|v| v == "1"),
            dim_bright: get("dim_bright").is_none_or(|v| v == "1"),
            smooth_scroll: get("smooth_scroll").is_none_or(|v| v == "1"),
            seek_knob_always: get("seek_knob_always").is_some_and(|v| v == "1"),
            centered_search_bar: get("centered_search_bar").is_some_and(|v| v == "1"),
            time_left: get("time_left").is_some_and(|v| v == "1"),
            sponsorblock: get("sponsorblock").is_some_and(|v| v == "1"),
            gapless: get("gapless").is_none_or(|v| v == "1"),
            crossfade: get("crossfade").is_some_and(|v| v == "1"),
            handoff: false,
            sleep: None,
            crossfade_skips: get("crossfade_skips").is_some_and(|v| v == "1"),
            crossfade_secs: get("crossfade_secs")
                .and_then(|v| v.parse().ok())
                .unwrap_or(5)
                .clamp(1, CROSSFADE_MAX),
            eq_on: get("eq").is_some_and(|v| v == "1"),
            eq_gains: get("eq_gains")
                .and_then(|v| parse_gains(&v))
                .unwrap_or_default(),
            eq_no_clip: get("eq_no_clip").is_none_or(|v| v == "1"),
            stereo: crate::audio::stereo::Settings {
                crossfeed: get("crossfeed")
                    .map(|v| crate::audio::stereo::Crossfeed::from_key(&v))
                    .unwrap_or_default(),
                mono: get("mono").is_some_and(|v| v == "1"),
                balance: get("balance")
                    .and_then(|v| v.parse::<i8>().ok())
                    .unwrap_or(0)
                    .clamp(-100, 100),
            },
            tempo_on: get("tempo").is_some_and(|v| v == "1"),
            speed: 1.0,
            keep_pitch: get("keep_pitch").is_none_or(|v| v == "1"),
            transpose: 0,
            segments: None,
            segment_skipped: f64::NEG_INFINITY,
            ab_loop: None,
            loop_sought: None,
            bg_time: 0.0,
            layer_time: 0.0,
            last_frame: 0.0,
            search_rect: None,
            search_focused: false,
            search_refocus: false,
            wheel: wheel::Glide::default(),
            autoscroll: autoscroll::Autoscroll::default(),
            np_open: false,
            np_tab: if get("np_art").is_some_and(|v| v == "1") {
                NpTab::Art
            } else {
                NpTab::Lyrics
            },
            queue_open: false,
            queue_w: shell::load_queue_w(get("queue_width")),
            queue_float: None,
            row_drag: None,
            settings_open: false,
            settings_tab: Default::default(),
            settings_query: String::new(),
            settings_page: false,
            palette: Default::default(),

            fullscreen: dev_var("YTM_FAKE_FULLSCREEN").is_some(),
            lyrics: None,
            lyrics_extras: None,
            extras_asked: None,
            show_roman: get("show_roman").is_none_or(|v| v == "1"),
            show_trans: get("show_trans").is_none_or(|v| v == "1"),
            quick_lyric_scroll: get("quick_lyric_scroll").is_some_and(|v| v == "1"),
            lyrics_full_rate: get("lyrics_full_rate").is_some_and(|v| v == "1"),
            full_rate_frame: false,
            lyric_prefs: lyric_prefs::Prefs::load(&get),
            lyric_view: Default::default(),
            lyric_clock: Default::default(),
            record_angle: 0.0,
            toast: None,
            undo: None,
            actions: Vec::new(),
            dialog: None,
            share_pending: None,
            smoke: None,
            zoom: 1.0,
            home_mood: false,
        };
        app.queue.hide_explicit = hide_explicit;
        app.find.hide_explicit = hide_explicit;
        app.find.sorts = get("list_sorts")
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default();

        if start != Page::Home {
            app.page = start;
            app.page_loaded();
            app.page_changed = 0.0;
        }

        if let Some(s) = get(PLAYBACK_STATE_KEY)
            .or_else(|| get("session"))
            .filter(|_| std::env::var_os("YTM_SMOKE").is_none())
        {
            app.restore_playback_state(&s);
        }
        let smoke = std::env::var("YTM_SMOKE").ok().filter(|q| !q.is_empty());
        if let Some(ids) = smoke.as_deref().and_then(|q| q.strip_prefix("id:")) {
            let track = |id: &str| Track {
                id: id.to_owned(),
                title: id.to_owned(),
                music_video: dev_var("YTM_VIDEO").is_some(),
                ..Default::default()
            };
            app.play_list(ids.split(',').map(track).collect(), 0);
        } else if let Some(q) = smoke {
            app.go(Page::Search(q.clone()));
            app.smoke = Some(q);
        } else if let Some(q) = std::env::var("YTM_SEARCH").ok().filter(|q| !q.is_empty()) {
            app.go(Page::Search(q));
        }
        match std::env::var("YTM_PAGE").as_deref() {
            Ok("home") => app.go(Page::Home),
            Ok("explore") => app.go(Page::Explore),
            Ok("library") => app.go(Page::Library(LibTab::Playlists)),
            Ok("settings") => app.go(Page::Settings),
            Ok(p) if p.starts_with("album:") => app.go(Page::Album(p[6..].to_owned())),
            Ok(p) if p.starts_with("mood:") => app.go(Page::Mood(p[5..].to_owned())),
            Ok(p) if p.starts_with("artist:") => app.go(Page::Artist(p[7..].to_owned())),
            Ok(p) if p.starts_with("playlist:") => app.go(Page::Playlist(p[9..].to_owned())),
            Ok(p) if p.starts_with("search:") => app.go(Page::Search(p[7..].to_owned())),
            _ => {}
        }

        if let Some(v) = dev_var("YTM_PROXY_INPUT") {
            app.settings_tab = pages::SettingsTab::Advanced;
            app.settings_page = true;
            app.proxy_mode = crate::proxy::Setting::Custom(String::new());
            app.proxy_url = v.to_owned();
        }
        if std::env::var("YTM_NOWPLAYING").is_ok() {
            app.np_open = true;
        }

        match std::env::var("YTM_NP_TAB").as_deref() {
            Ok("upnext") => app.np_tab = NpTab::UpNext,
            Ok("art") => app.np_tab = NpTab::Art,
            _ => {}
        }

        if let Some(c) = std::fs::read(app.backend.data_dir().join(HOME_CACHE))
            .ok()
            .and_then(|b| serde_json::from_slice::<HomeCache>(&b).ok())
            .filter(|c| c.hl == app.locale.hl && c.gl == app.locale.gl && !c.shelves.is_empty())
        {
            app.home = Some(HomeState {
                chips: c.chips,
                shelves: c.shelves,
                continuation: None,
                loading_more: None,
            });
        }

        if std::env::var_os("YTM_QUEUE").is_some() {
            app.queue_open = true;
        }
        app.audio.set_normalize(app.normalize);
        app.set_gapless();
        app.audio.set_spectrum(app.visualizer);
        app.set_crossfade();
        app.audio.set_pause_fade(app.pause_fade);
        app.audio.set_skip_silence(app.skip_silence);
        app.set_eq();
        app.audio.set_stereo(app.stereo);

        if app.autostart != crate::autostart::Start::Off
            && crate::autostart::supported()
            && let Err(e) = crate::autostart::set(true)
        {
            log::warn!("could not enable automatic startup: {e:#}");
            app.autostart_error = Some(crate::tr!(
                "settings-autostart-failed",
                error = format!("{e:#}")
            ));
        }

        if let Some(m) = &mut app.media {
            m.sync_modes(app.queue.shuffled(), app.queue.repeat);
        }
        app
    }

    fn go(&mut self, page: Page) {
        self.np_open = false;

        if page == Page::Settings {
            self.settings_open = true;
            self.settings_query.clear();
            return;
        }
        self.settings_open = false;
        if matches!(page, Page::Search(_)) {
            self.search_all = None;
        }
        if page == self.page {
            self.refresh();
            return;
        }
        let prev = std::mem::replace(&mut self.page, page);
        self.back.push(prev);
        self.forward.clear();
        self.page_loaded();
    }

    fn nav_back(&mut self, ctx: &egui::Context) {
        if self.fullscreen {
            self.set_fullscreen(ctx, false);
        } else if self.np_open {
            self.np_open = false;
        } else if self.settings_open {
            self.settings_open = false;
        } else if self.search_all_shown().is_some() {
            self.show_search_all(None);
        } else if let Some(p) = self.back.pop() {
            self.forward.push(std::mem::replace(&mut self.page, p));
            self.page_loaded();
        }
    }

    fn nav_forward(&mut self) {
        if let Some(p) = self.forward.pop() {
            self.back.push(std::mem::replace(&mut self.page, p));
            self.page_loaded();
        }
    }

    fn refresh(&mut self) {
        if let Some(id) = self.page_list().map(str::to_owned) {
            self.load_list(&id, matches!(self.page, Page::Album(_)), false);
        }

        if let Page::Search(q) = &self.page
            && self.search.as_ref().is_some_and(|s| &s.query == q)
        {
            self.backend.request(Req::Search(q.clone()));
        }
        let changed = self.page_changed;
        self.page_loaded();
        self.page_changed = changed;
    }

    fn reset_search(&mut self) {
        self.search_text = match &self.page {
            Page::Search(q) => q.clone(),
            _ => String::new(),
        };
        self.suggestions = Default::default();
        self.suggest_sel = None;
    }

    fn page_loaded(&mut self) {
        self.page_changed = -1.0;

        self.autoscroll.cancel();

        self.online_check = None;
        self.online_wait = ONLINE_WAIT_FIRST;
        self.reset_search();

        self.link_pending.take_if(|l| matches!(l, Link::Resolve(_)));
        self.settings_query.clear();
        if let Some(id) = self.page_list().map(str::to_owned) {
            self.lists.move_to_front(&id);
        }
        let req = match &self.page.clone() {
            Page::Home if !self.home_loading => {
                self.home_loading = true;
                self.home_mood = false;
                Some(Req::Home(None))
            }
            Page::Explore => Some(Req::Explore(self.preferred_artist_ids())),
            Page::Mood(p) if self.mood.as_ref().is_none_or(|m| &m.params != p) => {
                Some(Req::Mood(p.clone()))
            }
            Page::Search(q) if self.search.as_ref().is_none_or(|s| &s.query != q) => {
                Some(Req::Search(q.clone()))
            }
            Page::Home | Page::Mood(_) | Page::Search(_) => None,
            Page::Album(id) | Page::Playlist(id) => {
                self.visit_list(id, matches!(self.page, Page::Album(_)));
                None
            }
            Page::Artist(id) => Some(Req::Artist(id.clone())),
            Page::Library(LibTab::Playlists)
            | Page::Settings
            | Page::Quest
            | Page::Badge
            | Page::HypeSquad => None,
        };

        let cached = match &self.page {
            Page::Home => self.home.is_some(),
            Page::Explore => self.explore.is_some(),
            Page::Mood(p) => self.mood.as_ref().is_some_and(|m| &m.params == p),
            Page::Search(_) => false,
            Page::Album(id) | Page::Playlist(id) => self.opened(id).is_some(),
            Page::Artist(id) => self.artist.as_ref().is_some_and(|a| &a.id == id),
            Page::Library(_) => self.library.is_some(),
            Page::Settings | Page::Quest | Page::Badge | Page::HypeSquad => false,
        };
        let coming = self.page_list().is_some_and(|id| self.lists.loading(id));
        self.loading = (req.is_some() || coming) && !cached;
        self.load_failed = false;
        self.offline = false;
        if let Some(r) = req {
            self.backend.request(r)
        }
    }

    fn search_all_shown(&self) -> Option<crate::backend::SearchSection> {
        match (&self.page, &self.search_all) {
            (Page::Search(q), Some((on, scope, section)))
                if on == q && *scope == self.scope_for(q) =>
            {
                Some(*section)
            }
            _ => None,
        }
    }

    fn show_search_all(&mut self, section: Option<crate::backend::SearchSection>) {
        self.search_all = match (&self.page, section) {
            (Page::Search(q), Some(section)) => {
                self.forward.clear();
                Some((q.clone(), self.scope_for(q), section))
            }
            _ => None,
        };
        self.page_changed = -1.0;
    }

    fn scope_for(&self, _query: &str) -> Scope {
        Scope::Everywhere
    }

    fn page_list(&self) -> Option<&str> {
        match &self.page {
            Page::Album(id) | Page::Playlist(id) => Some(id),
            _ => None,
        }
    }

    fn accent_file(&self) -> std::path::PathBuf {
        self.backend.data_dir().join("accent.txt")
    }

    fn theme_file(&self) -> std::path::PathBuf {
        self.backend.data_dir().join("theme.conf")
    }

    fn file_theme(&self) -> theme::FileTheme {
        if self.accent_source == AccentSource::File {
            theme::file_theme(&self.theme_file())
        } else {
            theme::FileTheme::default()
        }
    }

    fn base_accent(&self) -> Color32 {
        match self.accent_source {
            AccentSource::Custom(c) => c,
            AccentSource::System => {
                theme::system_accent().unwrap_or_else(|| self.look().accent(self.accent))
            }
            AccentSource::File => (self.file_theme().accent)
                .or_else(|| theme::file_accent(&self.accent_file()))
                .unwrap_or_else(|| self.look().accent(self.accent)),
            AccentSource::Theme => self.look().accent(self.accent),
        }
    }

    fn accent_color(&self) -> Color32 {
        let c = self.base_accent();

        if theme::light() {
            theme::deepen(c, theme::bg(), 3.0)
        } else {
            c
        }
    }

    fn look(&self) -> &'static crate::preset::Preset {
        crate::preset::active()
    }

    fn sync_look(&self) {
        if crate::preset::active().id != self.theme_id {
            crate::preset::set_active(&self.theme_id);
        }
    }

    fn cover_colours(&self) -> Option<&crate::art::Art> {
        let id = self.current_id()?;
        self.cover_clip
            .as_ref()
            .filter(|c| c.id == id && c.showing())
            .and(self.clip_art.as_ref())
            .filter(|(clip, _)| clip == id)
            .map(|(_, art)| art)
            .or_else(|| {
                self.track_art
                    .as_ref()
                    .filter(|_| self.art_key.as_deref() == Some(id))
            })
    }

    fn show_cover_colours(&mut self, now: f64) {
        let Some(art) = self.cover_colours().cloned() else {
            return;
        };
        self.accent = art.accent;
        self.art_brightness = art.brightness;
        if let Some(bg) = &self.bg {
            bg.set_art(art);
        }
        self.art_changed = now;
    }

    fn drop_cover_clip(&mut self, now: f64) {
        if self.cover_clip.take().is_some_and(|c| {
            c.showing() && self.clip_art.as_ref().is_some_and(|(id, _)| *id == c.id)
        }) {
            self.show_cover_colours(now);
        }
    }

    fn bar_height(&self) -> f32 {
        let c = &self.look().chrome;
        if c.player_bar == crate::preset::PlayerBar::Floating {
            c.bar_height + c.bar_margin[1]
        } else {
            c.bar_height
        }
    }

    fn toast(&mut self, msg: impl Into<String>) {
        let msg = without_urls(msg.into());
        self.settle();
        self.toast = Some((msg, -1.0));
    }

    fn toast_hold(&self) -> f32 {
        let secs = self.look().app.toast_look.secs.max(1.5);
        if self.undo.is_some() {
            secs.max(7.0)
        } else {
            secs
        }
    }

    fn clear_cache(&mut self, ctx: &egui::Context) {
        self.storage.clear(ctx, self.backend.data_dir());
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.joker.stop_all();
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if crate::backdrop::active() != crate::backdrop::Backdrop::None {
            return [0.0; 4];
        }

        let [r, g, b, _] =
            Color32::from_rgba_unmultiplied(12, 12, 12, 180).to_normalized_gamma_f32();
        [r, g, b, 1.0]
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.joker.attach_runtime(&self.backend, ctx);
        pace::frame(ctx);

        theme::set_anim_speed(ctx, self.anim_speed);
        self.lyric_view.release_hidden(ctx.cumulative_pass_nr());
        let now = ctx.input(|i| i.time);
        self.sync_look();
        self.pump(ctx, now);
        self.joker.poll(ctx);
        self.sync_sleep();
        self.sync_staged();

        if let Some(t) = self
            .sorting
            .values()
            .filter_map(lists::SortWait::due)
            .reduce(f64::min)
        {
            ctx.request_repaint_after(Duration::from_secs_f64((t - now).max(0.0)));
        }
        self.skip_segments(ctx, now);
        self.keep_looping(ctx);
        hotkeys::poll(self, ctx);

        let playing = self.playing() || self.buffering;
        if let Some(m) = &mut self.media {
            m.set_direct(self.queue.index.is_some() && self.resume_at.is_none());

            if self.resume_at.is_none() {
                m.sync_length(self.audio.status.stream_duration(self.generation));
            }

            m.sync(
                playing,
                self.buffering,
                self.resume_at
                    .unwrap_or_else(|| self.audio.status.position()),
            );
            if let Some(wait) = m.sync_volume(self.audio.volume()) {
                ctx.request_repaint_after(wait);
            }
            m.sync_modes(self.queue.shuffled(), self.queue.repeat);
        }

        if let Some(a) = &mut self.awake {
            a.set(crate::awake::Keep::of(playing, self.keep_screen_on));
        }
        self.request_lyric_extras();

        if crate::deeplink::take_show() {
            self.start_minimized = false;
            self.show_window(ctx);
        }
        for a in std::mem::take(&mut self.actions) {
            self.apply(a);
        }
        self.seek_wheel_rest(ctx, now);
        if self.page_changed < 0.0 {
            self.page_changed = now;
        }

        if let Some(t) = dev_var("YTM_FAKE_FULLSCREEN").and_then(|v| v.parse::<f64>().ok()) {
            self.fullscreen = now >= t;
        }

        if let Some(v) = dev_var("YTM_NP_TOGGLE_AT") {
            let times: Vec<f64> = v.split(',').filter_map(|t| t.parse().ok()).collect();
            let id = egui::Id::unique("dev-np-toggles");
            let done: usize = ctx.data(|d| d.get_temp(id)).unwrap_or(0);
            if let Some(&t) = times.get(done) {
                if now >= t {
                    ctx.data_mut(|d| d.insert_temp(id, done + 1));
                    self.np_tab = if self.np_tab == NpTab::Lyrics {
                        NpTab::Art
                    } else {
                        NpTab::Lyrics
                    };
                } else {
                    ctx.request_repaint_after(Duration::from_secs_f64(t - now));
                }
            }
        }
        fit_window_to_monitor(ctx);

        self.start_window(ctx);
        self.sync_title(ctx);
        self.window_hidden = ctx.input(|i| i.viewport().minimized == Some(true));

        if self.window_hidden {
            self.drop_cover_clip(now);
        }

        self.sync_tempo();
        self.sync_discord(ctx);
        self.sync_server_queue();
        let np = widgets::NowPlaying {
            song: self.playing_song(),

            source: self
                .queue_source
                .clone()
                .filter(|_| !self.queue.plays_elsewhere()),
            playing: self.playing() || self.buffering,
        };
        ctx.data_mut(|d| d.insert_temp(widgets::NowPlaying::id(), np));
        let hold = f64::from(self.toast_hold()) + theme::secs(0.4);
        let toast_hovered = !self.window_hidden && shell::toast_hovered(ctx);
        if let Some((_, t)) = &mut self.toast {
            if *t < 0.0 {
                *t = now;
            } else if toast_hovered && now - *t > 0.25 {
                *t = now - 0.25;
            } else if now - *t > hold {
                self.toast = None;
            }
        }
        if self.toast.is_none() {
            self.settle();
        } else if self.undo.is_some() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }

        let playing = self.playing();
        if self.window_hidden {
            if playing || self.buffering {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        } else if self.np_open && playing {
            pace::repaint_after(ctx, Duration::from_millis(33));
        } else if playing && widgets::equalizer_shown(ctx) {
            pace::repaint_after(ctx, Duration::from_millis(16));
        } else if playing && self.anim_bg && !self.flat_bg && shell::pages_bg_moves(self.look()) {
            pace::repaint_after(ctx, Duration::from_millis(66));
        } else if playing || self.buffering {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.shortcuts(&ctx);

        if self.fullscreen
            && !(self.np_open && self.current().is_some())
            && dev_var("YTM_FAKE_FULLSCREEN").is_none()
        {
            self.set_fullscreen(&ctx, false);
        }
        crate::shader::set_glass_on(self.glass_on);
        let now = ctx.input(|i| i.time);
        recognize::popout(self, &ctx);
        recognize::tick(self, &ctx);

        if self.window_hidden {
            return;
        }
        let screen = ctx.content_rect();

        self.sync_look();
        let look = self.look();

        let np = theme::anim_bool_timed(
            &ctx,
            "np-open",
            self.np_open && self.current().is_some(),
            look.app.np_open_secs,
        )
        .min(1.0);

        theme::set_file_theme(&ctx, self.file_theme());
        let light = false;
        let bar_light = light && np < 0.5;
        theme::set_mode(&ctx, light);

        crate::backdrop::follow(crate::backdrop::shows(), light && np < 1.0);

        if self.chrome_applied.is_some() && theme::fonts_became_ready() {
            self.chrome_applied = Some(String::new());
        }

        let chrome = format!(
            "{}|{}",
            look.id,
            self.lyric_prefs.look.as_deref().unwrap_or_default()
        );
        if self.chrome_applied.as_deref() != Some(chrome.as_str()) {
            if self.chrome_applied.is_none() {
                ctx.add_texture_loader(Arc::new(crate::images::Textures::default()));
            }
            theme::apply_chrome(&ctx, look, self.lyric_prefs.style(look));
            self.chrome_applied = Some(chrome);
        }
        let accent = self.accent_color();
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("accent"), accent));

        if self.accent_source == AccentSource::File {
            ctx.request_repaint_after(Duration::from_secs(2));
        }
        let app_style = &look.app;

        let covered = !self.fullscreen && np >= 1.0;
        titlebar::set_fullscreen(&ctx, self.fullscreen);

        titlebar::sync(&ctx, Some(true));
        if np >= 1.0 {
            shell::background_clock(self, now);
        } else {
            shell::background(self, ui, screen, now);
        }
        if !self.fullscreen && !covered {
            titlebar::drag_area(
                ui,
                egui::Rect::from_min_size(screen.min, egui::vec2(screen.width(), titlebar::HEIGHT)),
                "main",
            );
        }
        let mut floating_slot = None;

        let over_np = (!self.fullscreen && np > 0.001).then(|| {
            let bar = egui::LayerId::new(egui::Order::Middle, egui::Id::unique("player-bar"));
            ctx.set_sublayer(nowplaying::layer(), bar);
            bar
        });
        if !self.fullscreen {
            let pages = theme::set_mode(&ctx, bar_light);
            let floating = look.chrome.player_bar == crate::preset::PlayerBar::Floating;
            let bar_alpha = app_style.bar_alpha.clamp(0.0, 1.0);
            let frame = if floating {
                let [x, y] = look.chrome.bar_margin;
                egui::Frame::new().inner_margin(egui::Margin {
                    left: x as i8,
                    right: x as i8,
                    top: 0,
                    bottom: y as i8,
                })
            } else {
                let fill = match look.chrome.bar_np_alpha.filter(|_| self.np_open) {
                    Some(a) => theme::shade(a),
                    None => shell::bar_fill(look, bar_alpha),
                };
                let mut f = egui::Frame::new().fill(fill);
                if (app_style.bar_border || look.chrome.bar_border_alpha.is_some())
                    && (look.chrome.bar_np_border || !self.np_open)
                    && !look.chrome.bar_edge_top
                {
                    f = f.stroke(egui::Stroke::new(
                        1.0,
                        theme::glass(look.chrome.bar_border_alpha.unwrap_or(0.1)),
                    ));
                }
                f
            };
            egui::Panel::bottom("player")
                .resizable(false)
                .exact_size(self.bar_height())
                .frame(if over_np.is_some() && !floating {
                    egui::Frame::new()
                } else {
                    frame
                })
                .show_separator_line(false)
                .show(ui, |ui| {
                    if bar_light != light {
                        ui.style_mut().visuals = ctx.global_style().visuals.clone();
                    }
                    if floating {
                        floating_slot = Some(ui.max_rect());
                        return;
                    }
                    match over_np {
                        Some(layer) => {
                            let r = ui.max_rect();
                            let mut bar =
                                ui.new_child(egui::UiBuilder::new().layer_id(layer).max_rect(r));
                            bar.painter().add(frame.paint(r));
                            bar_layer_state(&ctx, layer, r);
                            shell::player_bar(self, &mut bar, now)
                        }
                        None => shell::player_bar(self, ui, now),
                    }
                });
            theme::set_mode(&ctx, pages);
        }
        self.queue_float = None;
        if self.fullscreen || covered {
            shell::sidebar_resize_settle(self, &ctx);
        }
        if !self.fullscreen && !covered {
            use crate::preset::SidebarStyle;
            let side_alpha = app_style.sidebar_alpha.clamp(0.0, 1.0);

            let side_alpha = if app_style.nav_item.scroll_fill {
                side_alpha * (self.page_scrolled / 40.0).clamp(0.0, 1.0)
            } else {
                side_alpha
            };

            let side_margin = egui::Margin {
                left: 14,
                right: 14,
                top: titlebar::top_margin(32.0),
                bottom: 16,
            };
            let border = egui::Stroke::new(
                if app_style.sidebar_border > 0.0 {
                    1.0
                } else {
                    0.0
                },
                theme::glass(app_style.sidebar_border),
            );
            let side_frame = match app_style.sidebar {
                SidebarStyle::Glass => egui::Frame::new()
                    .fill(theme::panel(side_alpha))
                    .inner_margin(side_margin),
                SidebarStyle::Transparent => egui::Frame::new().inner_margin(side_margin),
                SidebarStyle::Solid => egui::Frame::new()
                    .fill(look.solid())
                    .stroke(border)
                    .inner_margin(side_margin),
                SidebarStyle::Floating => egui::Frame::new()
                    .fill(theme::panel(side_alpha.max(0.3)))
                    .stroke(egui::Stroke::new(1.0, theme::glass_panel(0.08)))
                    .corner_radius(egui::CornerRadius::same(theme::panel_radius().max(12)))
                    .outer_margin(egui::Margin {
                        left: 10,
                        right: 4,
                        top: 10,
                        bottom: 10,
                    })
                    .inner_margin(egui::Margin::symmetric(12, 14)),
            };

            let full_side = shell::sidebar_w(self, &ctx);
            let side_w =
                full_side - (full_side - shell::rail_w(self)) * shell::sidebar_collapse(self, &ctx);
            let side = egui::Panel::left("nav")
                .resizable(false)
                .exact_size(side_w)
                .frame(side_frame)
                .show_separator_line(false)
                .show(ui, |ui| {
                    if let (Some([a, px]), Some(bg)) = (
                        app_style
                            .nav_item
                            .cover_tint
                            .filter(|_| !light && !self.flat_bg),
                        self.bg.as_ref(),
                    ) {
                        let r = ui.max_rect().expand2(egui::vec2(14.0, 0.0));
                        let band = egui::Rect::from_min_size(
                            egui::pos2(r.left(), screen.top()),
                            egui::vec2(r.width(), px),
                        );
                        let b = &look.background;
                        bg.paint(
                            &ui.painter().with_clip_rect(band),
                            screen,
                            crate::shader::Params {
                                time: 0.0,
                                blend: 1.0,
                                intensity: 0.0,
                                saturation: b.saturation,
                                dim: a,
                                scale: b.scale,
                                contrast: 1.0,
                                dither: b.dither,
                                rotate: 0.0,
                                alpha: 1.0,
                            },
                        );
                        shell::vgradient(
                            ui.painter(),
                            band,
                            Color32::TRANSPARENT,
                            shell::base_color(self),
                        );
                    }
                    shell::sidebar(self, ui)
                });

            if shell::sidebar_collapse(self, &ctx) < 0.01
                && !shell::is_rail(self)
                && (np == 0.0 || shell::sidebar_resizing(&ctx))
            {
                shell::sidebar_resize_handle(
                    self,
                    &ctx,
                    side.response.rect - side_frame.outer_margin,
                );
            } else {
                shell::sidebar_resize_settle(self, &ctx);
            }
            let q = theme::anim_bool(&ctx, "queue-drawer", self.queue_open && !self.np_open, 0.25)
                .min(1.0);
            if q > 0.01 && screen.width() < 1000.0 {
                let w = shell::queue_w(self, (screen.width() - 40.0).min(shell::QUEUE_W.1));
                let r = egui::Rect::from_min_size(
                    egui::pos2(screen.right() - w * q, screen.top()),
                    egui::vec2(w, screen.height() - self.bar_height()),
                );
                self.queue_float = Some(r);
                egui::Area::new(egui::Id::unique("queue-float"))
                    .order(egui::Order::Middle)
                    .fixed_pos(r.min)
                    .show(&ctx, |ui| {
                        ui.allocate_rect(r, egui::Sense::click_and_drag());
                        ui.painter().rect_filled(r, 0.0, theme::panel(0.94));

                        titlebar::drag_area(
                            ui,
                            egui::Rect::from_min_size(
                                r.min,
                                egui::vec2(r.width(), titlebar::HEIGHT),
                            ),
                            "queue-float",
                        );
                        let mut inner = ui.new_child(
                            egui::UiBuilder::new().max_rect(r.shrink2(egui::vec2(14.0, 16.0))),
                        );
                        inner.set_clip_rect(r);
                        shell::queue_drawer(self, &mut inner);
                    });
            } else if q > 0.01 {
                let room = screen.width() - side_w - shell::QUEUE_PAGE_MIN;
                let w = shell::queue_w(self, room);
                let panel = egui::Panel::right("queue")
                    .resizable(false)
                    .exact_size(w * q)
                    .frame(
                        egui::Frame::new()
                            .fill(theme::panel(0.42))
                            .inner_margin(egui::Margin::symmetric(14, 16)),
                    )
                    .show_separator_line(false)
                    .show(ui, |ui| shell::queue_drawer(self, ui));

                if q >= 1.0 {
                    shell::queue_resize_handle(self, &ctx, panel.response.rect, room);
                }
            }
            let sheet = app_style.sheet.map_or((Color32::TRANSPARENT, 0), |[a, r]| {
                (theme::glass(a), r as u8)
            });
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::new()
                        .fill(sheet.0)
                        .corner_radius(egui::CornerRadius {
                            nw: sheet.1,
                            ne: 0,
                            sw: 0,
                            se: 0,
                        })
                        .inner_margin(egui::Margin {
                            left: 28,
                            right: 0,
                            top: titlebar::top_margin(42.0),
                            bottom: 0,
                        }),
                )
                .show(ui, |ui| {
                    let glass = crate::shader::glass_ready() && !light;
                    let under_top = glass && app_style.glass.top_bar.is_some();
                    let under_bar =
                        glass && app_style.glass.bar.is_some() && floating_slot.is_some();

                    let page_id = egui::Id::unique("main-page");
                    if !under_top && !under_bar {
                        self.page_insets = [0.0, 0.0];
                        shell::top_bar(self, ui);
                        ui.add_space(6.0);
                        ui.scope_builder(egui::UiBuilder::new().scope_id(page_id), |ui| {
                            pages::page(self, ui, now)
                        });
                        return;
                    }

                    let panel = ui.max_rect();
                    let row_h = app_style.search_look.height.max(42.0) + 6.0;
                    let top = if under_top {
                        screen.top()
                    } else {
                        panel.top() + row_h
                    };
                    let bottom = if under_bar {
                        screen.bottom()
                    } else {
                        panel.bottom()
                    };
                    let page_rect = egui::Rect::from_min_max(
                        egui::pos2(panel.left(), top),
                        egui::pos2(panel.right(), bottom),
                    );
                    self.page_insets = [
                        if under_top {
                            panel.top() + row_h - screen.top()
                        } else {
                            0.0
                        },
                        if under_bar { self.bar_height() } else { 0.0 },
                    ];
                    let mut page_ui =
                        ui.new_child(egui::UiBuilder::new().scope_id(page_id).max_rect(page_rect));
                    page_ui.set_clip_rect(page_rect);
                    pages::page(self, &mut page_ui, now);
                    if under_top {
                        titlebar::drag_area(
                            ui,
                            egui::Rect::from_min_size(
                                screen.min,
                                egui::vec2(screen.width(), titlebar::HEIGHT),
                            ),
                            "main-over",
                        );
                    }
                    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(panel));
                    row.set_clip_rect(egui::Rect::from_min_max(screen.min, panel.max));
                    shell::top_bar(self, &mut row);
                });
        }
        if let Some(r) = floating_slot {
            let mut builder = egui::UiBuilder::new().max_rect(r);
            if let Some(layer) = over_np {
                builder = builder.layer_id(layer);
                bar_layer_state(&ctx, layer, shell::floating_rect(self.look(), r));
            }
            let mut bar = ui.new_child(builder);
            bar.set_clip_rect(screen);
            let pages = theme::set_mode(&ctx, bar_light);
            if bar_light != light {
                bar.style_mut().visuals = ctx.global_style().visuals.clone();
            }
            shell::floating_bar(self, &mut bar, r, now);
            theme::set_mode(&ctx, pages);
        }

        if self.np_open {
            self.settings_open = false;
        }
        let under_bar = if self.fullscreen {
            0.0
        } else {
            self.bar_height()
        };
        pages::settings_sheet(self, &ctx, screen.with_max_y(screen.bottom() - under_bar));
        if np > 0.001 {
            theme::set_mode(&ctx, false);
            nowplaying::overlay(self, &ctx, now);
        } else if self.cover_clip.is_some() {
            self.drop_cover_clip(now);
        }
        theme::set_mode(&ctx, bar_light);
        self.draw_dialog(&ctx);
        palette::show(self, &ctx);
        hotkeys::capture_dialog(self, &ctx);
        if let Some(url) = self.share_pending.take() {
            ctx.copy_text(url);
        }
        shell::suggestions(self, &ctx);
        recognize::inline(self, &ctx);
        shell::toast(self, &ctx, now);

        titlebar::set_fullscreen(&ctx, self.fullscreen);
        titlebar::window_buttons(&ctx);
        titlebar::resize_edges(&ctx);

        self.autoscroll.after_frame(&ctx);

        theme::set_mode(&ctx, light);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.zoom = ctx.zoom_factor();
        row_drag::note_pointer(ctx, &raw.events);

        if dev_var("YTM_LOG_WHEEL").is_some() {
            for e in raw
                .events
                .iter()
                .filter(|e| matches!(e, egui::Event::MouseWheel { .. }))
            {
                log::info!("wheel t={:.3} {e:?}", raw.time.unwrap_or(0.0));
            }
        }

        if !self.autoscroll.active() {
            self.seek_by_wheel(ctx, &mut raw.events, raw.time.unwrap_or(0.0));
        }
        let viewport_h = raw.screen_rect.map_or(800.0, |r| r.height());
        self.wheel.smooth = self.smooth_scroll;
        if self.wheel.filter(
            &mut raw.events,
            raw.time.unwrap_or(0.0),
            raw.predicted_dt,
            viewport_h,
        ) {
            ctx.request_repaint();
        }

        self.autoscroll.smooth = self.smooth_scroll;
        if self
            .autoscroll
            .filter(&mut raw.events, raw.time, raw.predicted_dt)
        {
            ctx.request_repaint();
        }

        if self.autoscroll.active() {
            self.wheel.stop();
        }
        self.autoscroll.tell(ctx);
        frame_pace(raw, std::mem::take(&mut self.full_rate_frame));
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string("egui", format!("(options:(zoom_factor:{:?}))", self.zoom));
        if std::env::var_os("YTM_MUTE").is_none() {
            storage.set_string("volume", self.audio.own_volume().to_string());
        }
        let repeat = match self.queue.repeat {
            Repeat::Off => "off",
            Repeat::All => "all",
            Repeat::One => "one",
        };
        storage.set_string("repeat", repeat.into());
        let b = |v: bool| if v { "1" } else { "0" }.to_owned();
        storage.set_string("normalize", self.normalize.key().to_owned());
        storage.set_string("log_volume", b(self.log_volume));
        storage.set_string("pause_fade", b(self.pause_fade));
        storage.set_string("skip_silence", b(self.skip_silence));
        storage.set_string("keep_screen_on", b(self.keep_screen_on));
        storage.set_string("backup_stream", b(self.backup_stream));
        storage.set_string("hide_explicit", b(self.hide_explicit));
        storage.set_string("discord_enabled", b(self.discord_enabled));
        storage.set_string(
            "discord",
            serde_json::to_string(&self.discord_prefs).unwrap_or_default(),
        );
        storage.set_string(
            "list_sorts",
            serde_json::to_string(&self.find.sorts).unwrap_or_default(),
        );
        storage.set_string(
            "pinned_playlists",
            serde_json::to_string(&self.pinned).unwrap_or_default(),
        );
        storage.set_string("restricted_mode", b(self.restricted_mode));
        storage.set_string("content_language", self.locale.hl.to_owned());
        storage.set_string("content_country", self.locale.gl.to_owned());
        storage.set_string("output_device", self.destination.key());
        storage.set_string("output_device_name", self.destination_name.clone());

        if self.window_hidden {
            if let Some(w) = &self.good_window {
                storage.set_string("window", w.clone());
            }
        } else {
            self.good_window = storage.get_string("window");
        }

        storage.set_string("autostart", self.autostart.key().to_owned());
        let start = START_PAGES
            .iter()
            .find(|(.., p)| *p == self.start_page)
            .map_or("home", |(k, ..)| k);
        storage.set_string("start_page", start.to_owned());
        storage.set_string("sidebar_collapsed", b(self.sidebar_collapsed));

        storage.set_string("default_theme", b(false));
        storage.set_string("custom_accent", self.accent_source.key());
        if std::env::var_os("YTM_THEME").is_none() {
            storage.set_string("theme", crate::preset::DEFAULT_ID.to_owned());
        }
        if dev_var("YTM_FONT").is_none() {
            storage.set_string("font", theme::font_choice());
        }
        storage.set_string("accent_controls", b(self.accent_controls));
        storage.set_string("anim_bg", b(self.anim_bg));
        storage.set_string("queue_width", format!("{:.0}", self.queue_w));
        storage.set_string("bg_speed", format!("{:.2}", self.bg_speed));
        storage.set_string("bg_brightness", format!("{:.2}", self.bg_brightness));
        storage.set_string("anim_speed", shell::save_anim_speed(self.anim_speed));
        storage.set_string("flat_bg", b(self.flat_bg));
        if let Some(c) = self.flat_color {
            storage.set_string(
                "flat_color",
                format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b()),
            );
        }
        storage.set_string("glass_on", b(self.glass_on));
        storage.set_string("reactive_bg", b(self.reactive_bg));
        storage.set_string("visualizer", b(self.visualizer));
        storage.set_string("dim_bright", b(self.dim_bright));
        storage.set_string("smooth_scroll", b(self.smooth_scroll));
        storage.set_string("seek_knob_always", b(self.seek_knob_always));
        storage.set_string("centered_search_bar", b(self.centered_search_bar));
        storage.set_string("time_left", b(self.time_left));
        storage.set_string("sponsorblock", b(self.sponsorblock));
        storage.set_string("gapless", b(self.gapless));
        storage.set_string("crossfade", b(self.crossfade));
        storage.set_string("crossfade_secs", self.crossfade_secs.to_string());
        storage.set_string("crossfade_skips", b(self.crossfade_skips));
        storage.set_string("eq", b(self.eq_on));
        storage.set_string("eq_gains", self.eq_gains.map(|g| g.to_string()).join(","));
        storage.set_string("eq_no_clip", b(self.eq_no_clip));
        storage.set_string("crossfeed", self.stereo.crossfeed.key().to_owned());
        storage.set_string("mono", b(self.stereo.mono));
        storage.set_string("balance", self.stereo.balance.to_string());
        storage.set_string("tempo", b(self.tempo_on));
        storage.set_string("keep_pitch", b(self.keep_pitch));
        storage.set_string("show_roman", b(self.show_roman));
        storage.set_string("show_trans", b(self.show_trans));
        storage.set_string("quick_lyric_scroll", b(self.quick_lyric_scroll));
        storage.set_string("lyrics_full_rate", b(self.lyrics_full_rate));

        if std::env::var_os("YTM_BACKGROUND").is_none()
            || std::env::var_os("YTM_SAVE_SESSION").is_some()
        {
            self.lyric_prefs.save(storage);
        }
        storage.set_string("np_art", b(self.np_tab == NpTab::Art));

        let test_run = std::env::var_os("YTM_BACKGROUND").is_some()
            && std::env::var_os("YTM_SAVE_SESSION").is_none();
        if let Some(s) = self.playback_state_json().filter(|_| !test_run) {
            storage.set_string(PLAYBACK_STATE_KEY, s);
        }
        if !test_run {
            self.note_where_left();
            storage.set_string(
                "resume_points",
                serde_json::to_string(&self.resume).unwrap_or_default(),
            );
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.settle_now();
        if let (Some(bg), Some(gl)) = (&self.bg, gl) {
            bg.destroy(gl);
            crate::shader::destroy_glass(gl);
        }

        if self.restart_app {
            relaunch();
        }
    }
}

const PLAYBACK_STATE_KEY: &str = "playback_state";

fn frame_pace(raw: &egui::RawInput, full_rate: bool) {
    use egui::Event as E;
    struct State {
        last: Option<std::time::Instant>,
        geometry: Option<(Option<egui::Rect>, Option<egui::Rect>)>,
    }
    static STATE: std::sync::Mutex<State> = std::sync::Mutex::new(State {
        last: None,
        geometry: None,
    });
    let mut state = STATE.lock().unwrap();
    let geometry = (raw.screen_rect, raw.viewport().outer_rect);
    let geometry_changed = state
        .geometry
        .replace(geometry)
        .is_some_and(|g| g != geometry);
    let acting = full_rate
        || geometry_changed
        || raw.events.iter().any(|e| {
            matches!(
                e,
                E::PointerButton { .. }
                    | E::MouseWheel { .. }
                    | E::Key { .. }
                    | E::Text(_)
                    | E::Ime(_)
                    | E::Zoom(_)
                    | E::Touch { .. }
            )
        });
    if !acting
        && let Some(wait) = state
            .last
            .and_then(|l| Duration::from_millis(16).checked_sub(l.elapsed()))
    {
        std::thread::sleep(wait);
    }
    state.last = Some(std::time::Instant::now());
}

fn relaunch() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    log::info!("restarting");
    crate::restart::start_after_exit(&exe);
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct HomeCache {
    #[serde(default = "english")]
    pub hl: String,
    #[serde(default = "us")]
    pub gl: String,
    pub chips: Vec<crate::model::Chip>,
    pub shelves: Vec<crate::model::Shelf>,
}

fn english() -> String {
    crate::locale::ENGLISH.hl.to_owned()
}

fn us() -> String {
    crate::locale::ENGLISH.gl.to_owned()
}

impl HomeCache {
    pub(super) fn store(dir: &std::path::Path, cache: Option<Self>) {
        static STARTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        static WRITTEN: std::sync::Mutex<u64> = std::sync::Mutex::new(0);
        let n = STARTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let path = dir.join(HOME_CACHE);
        std::thread::spawn(move || {
            let mut written = WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
            if *written > n {
                return;
            }
            *written = n;
            match cache.and_then(|c| serde_json::to_vec(&c).ok()) {
                Some(json) => {
                    let tmp = path.with_extension("json.tmp");
                    let _ = std::fs::write(&tmp, json).and_then(|_| std::fs::rename(&tmp, &path));
                }
                None => {
                    let _ = std::fs::remove_file(&path);
                }
            }
        });
    }
}

const HOME_CACHE: &str = "home.json";

#[derive(serde::Serialize, serde::Deserialize)]
struct PlaybackSession {
    queue: Vec<Track>,
    index: usize,
    position_ms: u64,
    duration_ms: u64,
    #[serde(default)]
    listened_at: u64,

    #[serde(flatten)]
    video: video_playback::Saved,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    unshuffled: Option<Vec<String>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Sleep {
    At(std::time::Instant),
    SongEnd,
}

struct StagedNext {
    after: u64,
    generation: u64,
    repeat_one: bool,
    track: Track,
    video: video_playback::Staged,
}

fn fit_window_to_monitor(ctx: &egui::Context) {
    let done = egui::Id::unique("fit-window-checked");
    if ctx.data(|d| d.get_temp::<bool>(done).unwrap_or(false)) {
        return;
    }
    if std::env::var_os("YTM_BACKGROUND").is_some() {
        ctx.data_mut(|d| d.insert_temp(done, true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
            -4000.0, 0.0,
        )));

        let size = std::env::var("YTM_SIZE").ok().and_then(|v| {
            let (w, h) = v.split_once('x')?;
            Some(egui::vec2(w.parse().ok()?, h.parse().ok()?))
        });
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(
            size.unwrap_or(egui::vec2(1920.0, 1057.0)),
        ));
        return;
    }
    let (outer, monitor, maximized) = ctx.input(|i| {
        (
            i.viewport().outer_rect,
            i.viewport().monitor_size,
            i.viewport().maximized,
        )
    });
    let (Some(outer), Some(monitor)) = (outer, monitor) else {
        return;
    };
    ctx.data_mut(|d| d.insert_temp(done, true));

    let min = egui::Vec2::from(crate::MIN_SIZE);
    if maximized != Some(true) && (outer.width() < min.x || outer.height() < min.y) {
        let size = egui::Vec2::from(crate::DEFAULT_SIZE)
            .min(monitor * 0.9)
            .max(min);
        log::info!("window {outer:?} is below the minimum size; resetting to {size:?}");
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(
            ((monitor - size) / 2.0).max(egui::Vec2::ZERO).to_pos2(),
        ));
        return;
    }
    if maximized != Some(true) && too_big(outer.size(), monitor) {
        log::info!("window {outer:?} exceeds monitor {monitor:?}; maximizing");
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
    }
}

fn too_big(size: egui::Vec2, monitor: egui::Vec2) -> bool {
    size.x > monitor.x + 24.0 || size.y > monitor.y + 24.0
}

pub fn fmt_time(secs: u32) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

fn fmt_left(pos: f32, total: f32, left: bool) -> Option<String> {
    (left && total > 0.0)
        .then(|| format!("-{}", fmt_time((total as u32).saturating_sub(pos as u32))))
}

pub fn fmt_end(pos: f32, total: f32, left: bool) -> String {
    fmt_left(pos, total, left).unwrap_or_else(|| fmt_time(total as u32))
}

pub fn fmt_running(pos: f32, total: f32, left: bool) -> String {
    format!(
        "{} / {}",
        fmt_left(pos, total, left).unwrap_or_else(|| fmt_time(pos as u32)),
        fmt_time(total as u32)
    )
}

const ONLINE_WAIT_FIRST: f64 = 5.0;
const ONLINE_WAIT_MOST: f64 = 60.0;

fn offline_text() -> &'static str {
    if crate::proxy::in_use() {
        crate::tr!("backend-offline-proxy")
    } else {
        crate::tr!("backend-offline")
    }
}

fn without_urls(mut msg: String) -> String {
    const AT: &str = " for url (";
    while let Some(start) = msg.find(AT) {
        let open = start + AT.len() - 1;
        let mut depth = 0;
        let end = msg[open..].char_indices().find_map(|(i, c)| {
            depth += match c {
                '(' => 1,
                ')' => -1,
                _ => 0,
            };
            (depth == 0).then_some(open + i + 1)
        });
        let Some(end) = end else { break };
        msg.replace_range(start..end, "");
    }
    msg
}

#[cfg(test)]
mod toast_tests {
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
}

#[cfg(test)]
mod time_tests {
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
}

#[cfg(test)]
mod playback_state_tests {
    use super::*;

    #[test]
    fn playback_state_saved_before_song_versions_still_loads() {
        let old = r#"{"queue":[{"id":"a","title":"A","artists":[],"album":null,"duration":null,"thumbs":[],"track_nr":null,"plays":null}],"index":0,"position_ms":5000,"duration_ms":0}"#;
        let s: PlaybackSession = serde_json::from_str(old).unwrap();
        assert!(!s.queue[0].music_video && !s.queue[0].explicit && s.video.playing_as.is_none());

        let saved = serde_json::to_string(&s).unwrap();
        assert!(
            !saved.contains("music_video")
                && !saved.contains("explicit")
                && !saved.contains("playing_as"),
            "{saved}"
        );

        let listed = Track {
            id: "listed-video".into(),
            title: "Listed video".into(),
            ..Default::default()
        };
        let song = Track {
            id: "song-version".into(),
            title: "Song version".into(),
            ..Default::default()
        };
        let with_video = PlaybackSession {
            queue: vec![listed],
            index: 0,
            position_ms: 12_000,
            duration_ms: 180_000,
            listened_at: 0,
            video: super::video_playback::Saved {
                playing_as: Some(song),
            },
            unshuffled: None,
        };
        let saved_video = serde_json::to_string(&with_video).unwrap();
        assert!(saved_video.contains("\"playing_as\""), "{saved_video}");
        assert!(!saved_video.contains("\"video\""), "{saved_video}");
        let restored: PlaybackSession = serde_json::from_str(&saved_video).unwrap();
        assert_eq!(
            restored.video.playing_as.as_ref().map(|t| t.id.as_str()),
            Some("song-version")
        );

        let video = Track {
            music_video: true,
            explicit: true,
            ..s.queue[0].clone()
        };
        let back: Track = serde_json::from_str(&serde_json::to_string(&video).unwrap()).unwrap();
        assert!(back.music_video && back.explicit);

        assert!(!saved.contains("stands_for"), "{saved}");
        let stand_in = Track {
            stands_for: Some("u6Pr452s_2s".into()),
            ..s.queue[0].clone()
        };
        let back: Track = serde_json::from_str(&serde_json::to_string(&stand_in).unwrap()).unwrap();
        assert_eq!(back.stands_for.as_deref(), Some("u6Pr452s_2s"));
    }
}

#[cfg(test)]
mod window_tests {
    use super::too_big;
    use egui::vec2;

    #[test]
    fn only_a_window_larger_than_its_monitor_is_maximized_at_start() {
        let monitor = vec2(1920.0, 1080.0);

        assert!(!too_big(vec2(1216.0, 819.0), monitor));

        assert!(!too_big(vec2(1935.0, 1090.0), monitor));
        assert!(!too_big(vec2(1920.0, 1081.0), monitor));

        assert!(too_big(vec2(2576.0, 1408.0), monitor));
        assert!(too_big(vec2(1200.0, 1200.0), monitor));
    }
}

#[cfg(test)]
mod eq_tests {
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
}

#[cfg(test)]
mod start_page_tests {
    use super::*;

    #[test]
    fn opens_on_the_picked_page_or_home_when_it_cant_show() {
        for (key, page) in START_PAGES {
            assert_eq!(start_choice(key), page, "{key}");
        }
        assert_eq!(start_choice(""), Page::Home);
        assert_eq!(start_choice("nowhere"), Page::Home);
        let lib = |t| Page::Library(t);
        assert_eq!(start_page(&lib(LibTab::Playlists)), lib(LibTab::Playlists));
        assert_eq!(start_page(&Page::Explore), Page::Explore);
    }
}

fn bar_layer_state(ctx: &egui::Context, layer: egui::LayerId, rect: egui::Rect) {
    ctx.memory_mut(|m| {
        m.areas_mut().set_state(
            layer,
            egui::AreaState {
                pivot_pos: Some(rect.min),
                size: Some(rect.size()),
                interactable: true,
                ..Default::default()
            },
        )
    });
}
