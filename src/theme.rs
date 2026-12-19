use std::sync::Arc;

use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId};

const BG: Color32 = Color32::from_rgb(12, 10, 14);
pub const TEXT: Color32 = Color32::from_rgb(242, 240, 245);
const TEXT_DIM: Color32 = Color32::from_rgb(178, 172, 186);
const TEXT_FAINT: Color32 = Color32::from_rgb(130, 124, 140);

const BG_LIGHT: Color32 = Color32::from_rgb(246, 244, 248);
const TEXT_LIGHT: Color32 = Color32::from_rgb(22, 20, 26);
const TEXT_DIM_LIGHT: Color32 = Color32::from_rgb(86, 82, 94);

pub const RED: Color32 = Color32::from_rgb(255, 48, 72);

pub fn light() -> bool {
    false
}

pub fn set_mode(ctx: &egui::Context, _light: bool) -> bool {
    ctx.global_style_mut(|s| s.visuals = visuals());
    false
}

pub fn text() -> Color32 {
    if let Some(c) = filed(F_TEXT) {
        return c;
    }

    match TEXT_OVER.load(std::sync::atomic::Ordering::Relaxed) {
        0 => TEXT,
        v => {
            let [r, g, b, a] = v.to_le_bytes();
            Color32::from_rgba_premultiplied(r, g, b, a)
        }
    }
}

static TEXT_OVER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static FADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);

fn fade() -> f32 {
    f32::from_bits(FADE.load(std::sync::atomic::Ordering::Relaxed))
}

pub fn motion() -> f32 {
    speed() * fade()
}

pub fn on_text() -> Color32 {
    match filed(F_TEXT) {
        Some(t) => {
            if luma(t) > 140.0 {
                Color32::from_gray(15)
            } else {
                Color32::WHITE
            }
        }
        None => Color32::from_gray(15),
    }
}

pub fn text_faint() -> Color32 {
    filed(F_TEXT_FAINT).unwrap_or(TEXT_FAINT)
}

pub fn bg() -> Color32 {
    filed(F_BACKGROUND).unwrap_or(BG)
}

/// Opacity of dialogs, the settings window and menus when there is no glass shader:
/// see-through enough to show the app behind, solid enough to read the text.
pub const SURFACE_ALPHA: f32 = 0.78;

pub fn menu_fill() -> Color32 {
    if let Some(c) = filed(F_MENU) {
        return c;
    }
    let look = &crate::preset::active().app;

    let alpha = if look.glass.menu.is_some() && crate::shader::glass_ready() {
        look.menu_look.alpha
    } else {
        SURFACE_ALPHA
    };
    let color = crate::preset::hex(&look.menu_color)
        .filter(|c| {
            alpha >= look.menu_look.alpha.max(0.6)
                || c.r() as u32 + c.g() as u32 + c.b() as u32 <= 380
        })
        .unwrap_or(Color32::from_rgb(38, 34, 42));
    with_alpha(color, alpha)
}

pub fn menu_fill_solid() -> Color32 {
    if let Some(c) = filed(F_MENU) {
        return c;
    }
    let look = &crate::preset::active().app;
    let color = crate::preset::hex(&look.menu_color).unwrap_or(Color32::from_rgb(38, 34, 42));
    with_alpha(color, look.menu_look.alpha.max(0.85))
}

pub fn menu_frame(style: &egui::Style) -> egui::Frame {
    egui::Frame::popup(style).fill(menu_fill())
}

pub fn surface_fill() -> Color32 {
    filed(F_SURFACE).unwrap_or(Color32::from_rgb(28, 24, 32))
}

fn luma(c: Color32) -> f32 {
    0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct FileTheme {
    pub accent: Option<Color32>,
    pub background: Option<Color32>,
    pub surface: Option<Color32>,
    pub menu: Option<Color32>,
    pub text: Option<Color32>,
    pub text_dim: Option<Color32>,
    pub text_faint: Option<Color32>,
}

impl FileTheme {
    fn parse(s: &str) -> Self {
        let mut t = Self::default();
        for line in s
            .lines()
            .map(|l| l.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}'))
        {
            if line.starts_with('#') || line.starts_with("//") || line.starts_with(';') {
                continue;
            }
            let Some((name, value)) = line.split_once(['=', ':']) else {
                continue;
            };
            let Some(c) = parse_accent(value.trim().trim_matches(['"', '\'', ',', ';'])) else {
                continue;
            };
            let slot = match name
                .trim()
                .trim_matches(['"', '\''])
                .to_ascii_lowercase()
                .replace('_', "-")
                .as_str()
            {
                "accent" => &mut t.accent,
                "background" | "bg" => &mut t.background,
                "surface" => &mut t.surface,
                "menu" => &mut t.menu,
                "text" | "foreground" | "fg" => &mut t.text,
                "text-dim" | "aux-foreground" | "secondary" => &mut t.text_dim,
                "text-faint" | "faint" => &mut t.text_faint,
                _ => continue,
            };
            *slot = Some(c);
        }
        t
    }

    fn filled(mut self) -> Self {
        if let Some(bg) = self.background {
            let ink = self
                .text
                .unwrap_or(if luma(bg) > 140.0 { TEXT_LIGHT } else { TEXT });
            self.text = Some(ink);
            self.surface = self.surface.or(Some(lerp_color(bg, ink, 0.06)));
            self.menu = self.menu.or(Some(lerp_color(bg, ink, 0.11)));
            self.text_dim = self.text_dim.or(Some(lerp_color(ink, bg, 0.28)));
            self.text_faint = self.text_faint.or(Some(lerp_color(ink, bg, 0.5)));
        } else if let Some(ink) = self.text {
            let bg = if luma(ink) > 140.0 { BG } else { BG_LIGHT };
            self.text_dim = self.text_dim.or(Some(lerp_color(ink, bg, 0.28)));
            self.text_faint = self.text_faint.or(Some(lerp_color(ink, bg, 0.5)));
        }
        self
    }
}

pub fn theme_template(accent: Color32) -> String {
    let hex = |c: Color32| egui::ecolor::HexColor::Hex6(c).to_string();
    format!(
        "# Joker Tool colours. One \"name = #rrggbb\" on each line.\n\
         # Save the file and the app follows within a couple of seconds: no restart.\n\
         # Lines starting with # are ignored. Remove the # to use one.\n\
         \n\
         accent = {}\n\
         \n\
         text = {}\n\
         text-dim = {}\n\
         text-faint = {}\n\
         \n\
         # With a background, pages are that flat colour instead of the album art.\n\
         # Surfaces are dialogs and cards; menus are menus and popups.\n\
         # background = {}\n\
         # surface = {}\n\
         # menu = {}\n",
        hex(accent),
        hex(TEXT),
        hex(TEXT_DIM),
        hex(TEXT_FAINT),
        hex(BG),
        hex(Color32::from_rgb(28, 24, 32)),
        hex(Color32::from_rgb(38, 34, 42)),
    )
}

pub fn ensure_theme_file(path: &std::path::Path, accent: Color32) -> std::io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    std::fs::write(path, theme_template(accent))
}

pub fn open_in_editor(path: &std::path::Path) {
    let cmd = std::process::Command::new("notepad").arg(path).spawn();
    if let Err(e) = cmd {
        log::warn!("theme file: couldn't open {}: {e}", path.display());
    }
}

const F_BACKGROUND: usize = 0;
const F_SURFACE: usize = 1;
const F_MENU: usize = 2;
const F_TEXT: usize = 3;
const F_TEXT_DIM: usize = 4;
const F_TEXT_FAINT: usize = 5;

static FILED: [std::sync::atomic::AtomicU32; 6] =
    [const { std::sync::atomic::AtomicU32::new(0) }; 6];

static FILED_MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn filed(slot: usize) -> Option<Color32> {
    use std::sync::atomic::Ordering::Relaxed;
    let v = FILED[slot].load(Relaxed);
    if v == 0 {
        return None;
    }
    let mode = FILED_MODE.load(Relaxed);
    if mode != 0 && (mode == 2) != light() {
        return None;
    }
    let [r, g, b, _] = v.to_le_bytes();
    Some(Color32::from_rgb(r, g, b))
}

pub fn set_file_theme(ctx: &egui::Context, t: FileTheme) {
    use std::sync::atomic::Ordering::Relaxed;
    let t = t.filled();
    let slots = [None, t.surface, t.menu, t.text, t.text_dim, t.text_faint];
    let mode = 0;
    let mut changed = FILED_MODE.swap(mode, Relaxed) != mode;
    for (slot, c) in FILED.iter().zip(slots) {
        let v = c.map_or(0, |c| u32::from_le_bytes([c.r(), c.g(), c.b(), 255]));
        changed |= slot.swap(v, Relaxed) != v;
    }
    if changed {
        ctx.global_style_mut(|s| s.visuals = visuals());
    }
}

pub fn file_background() -> Option<Color32> {
    filed(F_BACKGROUND)
}

pub fn file_theme(path: &std::path::Path) -> FileTheme {
    use std::time::{Duration, Instant};
    static THEME: std::sync::Mutex<Option<(Instant, FileTheme)>> = std::sync::Mutex::new(None);
    let mut cached = THEME.lock().unwrap();
    match *cached {
        Some((at, t)) if at.elapsed() < Duration::from_secs(2) => t,
        _ => {
            let t = std::fs::read(path).map_or_default(|b| FileTheme::parse(&decode_text(&b)));
            *cached = Some((Instant::now(), t));
            t
        }
    }
}

#[test]
fn theme_files_name_their_colours() {
    let rgb = |v: u32| Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8));
    let t = FileTheme::parse(
        "# from wallust\naccent = #e0af68\nbackground: \"#1a1b26\"\nforeground = c0caf5\naux_foreground = #a9b1d6\nnonsense = #ffffff\ntext-faint = nope\n#565f89\n",
    );
    assert_eq!(
        (t.accent, t.background, t.text, t.text_dim),
        (rgb(0xe0af68), rgb(0x1a1b26), rgb(0xc0caf5), rgb(0xa9b1d6))
    );
    assert_eq!((t.text_faint, t.surface, t.menu), (None, None, None));
    assert_eq!(t.light(), Some(false));

    let f = t.filled();
    assert!(f.surface.is_some() && f.menu.is_some() && f.text_faint.is_some());
    assert_eq!(f.text_dim, rgb(0xa9b1d6));

    let l = FileTheme::parse("background = #fafafa").filled();
    assert_eq!((l.light(), l.text), (Some(true), Some(TEXT_LIGHT)));

    let ink = FileTheme::parse("text = #f2f0f5");
    assert_eq!((ink.light(), ink.mode()), (None, Some(false)));

    let start = FileTheme::parse(&theme_template(Color32::from_rgb(0xe0, 0xaf, 0x68)));
    assert_eq!(
        start,
        FileTheme {
            accent: rgb(0xe0af68),
            text: Some(TEXT),
            text_dim: Some(TEXT_DIM),
            text_faint: Some(TEXT_FAINT),
            ..Default::default()
        }
    );

    assert_eq!(
        FileTheme::parse("accent=#ff00aa").filled(),
        FileTheme {
            accent: rgb(0xff00aa),
            ..Default::default()
        }
    );
    assert_eq!(FileTheme::parse(""), FileTheme::default());
}

static GLASS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);

pub fn glass(a: f32) -> Color32 {
    glass_at(a * glass_scale().max(1.0))
}

pub fn glass_panel(a: f32) -> Color32 {
    glass_at(a * glass_scale())
}

fn glass_scale() -> f32 {
    f32::from_bits(GLASS.load(std::sync::atomic::Ordering::Relaxed))
}

fn glass_at(a: f32) -> Color32 {
    let a = (a.min(1.0) * 255.0) as u8;
    Color32::from_white_alpha(a)
}

pub fn panel(a: f32) -> Color32 {
    shade(a)
}

static DIM: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(u32::from_le_bytes(TEXT_DIM.to_array()));

pub fn text_dim() -> Color32 {
    if let Some(c) = filed(F_TEXT_DIM) {
        return c;
    }
    if light() {
        return TEXT_DIM_LIGHT;
    }
    let [r, g, b, a] = DIM.load(std::sync::atomic::Ordering::Relaxed).to_le_bytes();
    Color32::from_rgba_premultiplied(r, g, b, a)
}

pub fn system_accent() -> Option<Color32> {
    use std::time::{Duration, Instant};
    type Shades = Option<[Color32; 2]>;
    static ACCENT: std::sync::Mutex<Option<(Instant, Shades)>> = std::sync::Mutex::new(None);
    let mut cached = ACCENT.lock().unwrap();
    let shades = match *cached {
        Some((at, c)) if at.elapsed() < Duration::from_secs(2) => c,
        _ => {
            let c = read_system_accent();
            *cached = Some((Instant::now(), c));
            c
        }
    };
    shades.map(|[dark, _light_shade]| dark)
}

pub fn file_accent(path: &std::path::Path) -> Option<Color32> {
    use std::time::{Duration, Instant};
    static ACCENT: std::sync::Mutex<Option<(Instant, Option<Color32>)>> =
        std::sync::Mutex::new(None);
    let mut cached = ACCENT.lock().unwrap();
    match *cached {
        Some((at, c)) if at.elapsed() < Duration::from_secs(2) => c,
        _ => {
            let c = std::fs::read(path)
                .ok()
                .and_then(|b| parse_accent(&decode_text(&b)));
            *cached = Some((Instant::now(), c));
            c
        }
    }
}

fn decode_text(bytes: &[u8]) -> String {
    match bytes {
        [0xff, 0xfe, rest @ ..] => String::from_utf16_lossy(
            &rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect::<Vec<_>>(),
        ),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn parse_accent(s: &str) -> Option<Color32> {
    crate::preset::hex(&format!(
        "#{}",
        s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
            .trim_start_matches('#')
    ))
}

#[test]
fn accent_files_hold_one_colour() {
    let pink = Some(Color32::from_rgb(0xff, 0x00, 0xaa));
    assert_eq!(parse_accent("#ff00aa\n"), pink);
    assert_eq!(parse_accent("  ff00aa "), pink);
    assert_eq!(parse_accent(&decode_text(b"\xef\xbb\xbf#ff00aa\r\n")), pink);
    let utf16: Vec<u8> = [0xfeffu16]
        .into_iter()
        .chain("#ff00aa\r\n".encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    assert_eq!(parse_accent(&decode_text(&utf16)), pink);
    assert_eq!(parse_accent("#ff00"), None);
    assert_eq!(parse_accent("not a colour"), None);
}

fn read_system_accent() -> Option<[Color32; 2]> {
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RegGetValueW,
    };
    use windows::core::w;

    unsafe {
        let mut palette = [0u8; 32];
        let mut size = palette.len() as u32;
        let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent");
        if RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            w!("AccentPalette"),
            RRF_RT_REG_BINARY,
            None,
            Some(palette.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
        .is_ok()
            && size >= 20
        {
            return Some([
                Color32::from_rgb(palette[4], palette[5], palette[6]),
                Color32::from_rgb(palette[16], palette[17], palette[18]),
            ]);
        }

        let mut abgr = 0u32;
        let mut size = 4u32;
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\DWM"),
            w!("AccentColor"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut abgr as *mut u32 as *mut _),
            Some(&mut size),
        )
        .is_ok()
        .then(|| [Color32::from_rgb(abgr as u8, (abgr >> 8) as u8, (abgr >> 16) as u8); 2])
    }
}

pub fn card_radius() -> f32 {
    crate::preset::active().app.card_radius.clamp(0.0, 40.0)
}

pub fn thumb_radius() -> f32 {
    crate::preset::active().app.thumb_radius.clamp(0.0, 20.0)
}

pub fn panel_radius() -> u8 {
    crate::preset::active().app.panel_radius.clamp(0.0, 32.0) as u8
}

pub const MENU_INSET: i8 = 6;

pub fn menu_item_radius() -> f32 {
    (panel_radius() as f32 - MENU_INSET as f32).max(0.0)
}

pub fn hover_k() -> f32 {
    crate::preset::active().app.hover.clamp(0.0, 2.5)
}

pub fn shade(a: f32) -> Color32 {
    Color32::from_black_alpha((a * 255.0) as u8)
}

pub fn with_alpha(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

pub fn over(fg: Color32, bg: Color32) -> Color32 {
    let k = 1.0 - fg.a() as f32 / 255.0;
    let c = |f: u8, b: u8| (f as f32 + b as f32 * k).round().min(255.0) as u8;
    Color32::from_rgb(c(fg.r(), bg.r()), c(fg.g(), bg.g()), c(fg.b(), bg.b()))
}

fn luminance(c: Color32) -> f32 {
    let lin = |v: u8| {
        let s = v as f32 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub fn on_fill(fill: Color32) -> Color32 {
    let dark = Color32::from_gray(15);
    if contrast(dark, fill) > contrast(Color32::WHITE, fill) {
        dark
    } else {
        Color32::WHITE
    }
}

pub fn deepen(c: Color32, bg: Color32, ratio: f32) -> Color32 {
    if contrast(c, bg) >= ratio {
        return c;
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..8 {
        let mid = (lo + hi) / 2.0;
        if contrast(lerp_color(c, Color32::BLACK, mid), bg) >= ratio {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    lerp_color(c, Color32::BLACK, hi)
}

pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

const SPEED: f32 = 0.65;

static ANIM_SPEED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);

pub const ANIM_SPEED_RANGE: (f32, f32, f32) = (1.0, 4.0, 0.25);

pub const ANIM_OFF: f32 = 1000.0;

pub fn anim_speed() -> f32 {
    f32::from_bits(ANIM_SPEED.load(std::sync::atomic::Ordering::Relaxed))
}

pub fn anim_off() -> bool {
    anim_speed() >= ANIM_OFF
}

pub fn speed() -> f32 {
    SPEED / anim_speed()
}

pub fn set_anim_speed(ctx: &egui::Context, factor: f32) {
    let factor = if factor >= ANIM_OFF {
        ANIM_OFF
    } else {
        factor.clamp(ANIM_SPEED_RANGE.0, ANIM_SPEED_RANGE.1)
    };
    if ANIM_SPEED.swap(factor.to_bits(), std::sync::atomic::Ordering::Relaxed) != factor.to_bits() {
        ctx.global_style_mut(egui_timings);
    }
}

pub fn secs(written: f64) -> f64 {
    written / f64::from(anim_speed())
}

fn egui_timings(s: &mut egui::Style) {
    s.animation_time = 0.18 * speed() * fade();
    let d = egui::style::ScrollAnimation::default();
    let k = anim_speed();
    s.scroll_animation = egui::style::ScrollAnimation {
        points_per_second: d.points_per_second * k,
        duration: egui::Rangef::new(d.duration.min / k, d.duration.max / k),
    };
}

pub fn anim_bool(
    ctx: &egui::Context,
    id: impl std::hash::Hash + std::fmt::Debug,
    on: bool,
    secs: f32,
) -> f32 {
    eased(anim_bool_linear(ctx, id, on, secs))
}

pub fn anim_bool_linear(
    ctx: &egui::Context,
    id: impl std::hash::Hash + std::fmt::Debug,
    on: bool,
    secs: f32,
) -> f32 {
    ctx.animate_bool_with_time(egui::Id::unique(id), on, secs * speed() * fade())
}

pub fn anim_bool_soft(
    ctx: &egui::Context,
    id: impl std::hash::Hash + std::fmt::Debug,
    on: bool,
    secs: f32,
) -> f32 {
    ease_in_out(ctx.animate_bool_with_time(egui::Id::unique(id), on, secs * speed() * fade()))
}

pub fn anim_bool_song(
    ctx: &egui::Context,
    id: impl std::hash::Hash + std::fmt::Debug,
    on: bool,
    secs: f32,
) -> f32 {
    eased(ctx.animate_bool_with_time(egui::Id::unique(id), on, secs * SPEED * fade()))
}

pub fn anim_song(
    ctx: &egui::Context,
    id: impl std::hash::Hash + std::fmt::Debug,
    target: f32,
    secs: f32,
) -> f32 {
    ctx.animate_value_with_time(egui::Id::unique(id), target, secs * SPEED * fade())
}

pub fn anim_bool_timed(
    ctx: &egui::Context,
    id: impl std::hash::Hash + std::fmt::Debug,
    on: bool,
    secs: f32,
) -> f32 {
    eased(ctx.animate_bool_with_time(egui::Id::unique(id), on, secs * speed()))
}

fn eased(t: f32) -> f32 {
    if crate::preset::active().app.controls.spring {
        ease_back(t)
    } else {
        ease_out(t)
    }
}

fn ease_back(t: f32) -> f32 {
    const C: f32 = 1.70158;
    let u = t.clamp(0.0, 1.0) - 1.0;
    1.0 + (C + 1.0) * u * u * u + C * u * u
}

pub fn regular(size: f32) -> FontId {
    if crate::preset::active().app.all_bold {
        return bold(size);
    }
    FontId::proportional(size)
}

static SEMIBOLD: std::sync::LazyLock<FontFamily> =
    std::sync::LazyLock::new(|| FontFamily::Name("semibold".into()));
static BOLD: std::sync::LazyLock<FontFamily> =
    std::sync::LazyLock::new(|| FontFamily::Name("bold".into()));
static MEDIUM: std::sync::LazyLock<FontFamily> =
    std::sync::LazyLock::new(|| FontFamily::Name("medium".into()));
static LIGHT_FACE: std::sync::LazyLock<FontFamily> =
    std::sync::LazyLock::new(|| FontFamily::Name("light".into()));
static EXTRA_BOLD: std::sync::LazyLock<FontFamily> =
    std::sync::LazyLock::new(|| FontFamily::Name("extrabold".into()));
static ICONS: std::sync::LazyLock<FontFamily> =
    std::sync::LazyLock::new(|| FontFamily::Name("icons".into()));

pub fn semibold(size: f32) -> FontId {
    if crate::preset::active().app.all_bold {
        return bold(size);
    }
    FontId::new(size, SEMIBOLD.clone())
}

pub fn weighted(w: crate::preset::Weight, size: f32) -> FontId {
    match w {
        crate::preset::Weight::ExtraBold => FontId::new(size, EXTRA_BOLD.clone()),
        crate::preset::Weight::Regular => regular(size),
        crate::preset::Weight::Semibold => semibold(size),
        crate::preset::Weight::Bold => bold(size),
        crate::preset::Weight::Medium if !crate::preset::active().app.all_bold => {
            FontId::new(size, MEDIUM.clone())
        }
        crate::preset::Weight::Light if !crate::preset::active().app.all_bold => {
            FontId::new(size, LIGHT_FACE.clone())
        }
        _ => bold(size),
    }
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, BOLD.clone())
}
pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, ICONS.clone())
}

pub mod icon {
    pub const HOUSE: char = '\u{e0f5}';
    pub const COMPASS: char = '\u{e09b}';
    pub const LIBRARY: char = '\u{e100}';
    pub const SEARCH: char = '\u{e151}';
    pub const CHEVRON_LEFT: char = '\u{e06e}';
    pub const CHEVRON_RIGHT: char = '\u{e06f}';
    pub const CHEVRON_UP: char = '\u{e070}';
    pub const CHEVRON_DOWN: char = '\u{e06d}';
    pub const PLAY: char = '\u{e13c}';
    pub const PAUSE: char = '\u{e12e}';
    pub const SKIP_BACK: char = '\u{e15f}';
    pub const SKIP_FORWARD: char = '\u{e160}';
    pub const SHUFFLE: char = '\u{e15e}';
    pub const REPEAT: char = '\u{e146}';
    pub const REPEAT_1: char = '\u{e1fd}';
    pub const VOLUME_2: char = '\u{e1ab}';
    pub const VOLUME_1: char = '\u{e1aa}';
    pub const VOLUME_X: char = '\u{e1ac}';
    pub const LIST_MUSIC: char = '\u{e2e0}';

    pub const MONITOR_SPEAKER: char = '\u{e210}';
    pub const MIC_VOCAL: char = '\u{e349}';
    pub const X: char = '\u{e1b2}';
    pub const HISTORY: char = '\u{e1f5}';
    pub const TRASH_2: char = '\u{e18e}';
    pub const ELLIPSIS_VERTICAL: char = '\u{e0b7}';
    pub const LIST_PLUS: char = '\u{e23f}';
    pub const LIST_MINUS: char = '\u{e23e}';
    pub const LIST_CHECKS: char = '\u{e1d0}';
    pub const LIST_VIDEO: char = '\u{e2e2}';
    pub const CROWN: char = '\u{e1d6}';
    pub const USERS: char = '\u{e1a4}';
    pub const DISC_3: char = '\u{e494}';
    pub const USER: char = '\u{e19f}';
    pub const SETTINGS: char = '\u{e154}';
    pub const MUSIC: char = '\u{e122}';
    pub const CHECK: char = '\u{e06c}';
    pub const EXPAND: char = '\u{e21a}';
    pub const SHRINK: char = '\u{e220}';
    pub const COPY: char = '\u{e09e}';
    pub const LINK: char = '\u{e102}';
    pub const HEADPHONES: char = '\u{e0f1}';
    pub const FOLDER_OPEN: char = '\u{e247}';
    pub const PIN: char = '\u{e259}';
    pub const PIN_OFF: char = '\u{e2b6}';

    pub const DISCORD: char = '\u{f0001}';
    pub const TFT: char = '\u{f0002}';
}

const INTER: [&[u8]; 5] = [
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../assets/fonts/Inter-ExtraBold.ttf"),
    include_bytes!("../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../assets/fonts/Inter-Light.ttf"),
];
const LUCIDE: &[u8] = include_bytes!("../assets/fonts/lucide.ttf");

const LYRIC_FONTS: &[(&str, [&[u8]; 5])] = &[
    (
        "dmsans",
        [
            include_bytes!("../assets/fonts/DMSans-Regular.ttf"),
            include_bytes!("../assets/fonts/DMSans-SemiBold.ttf"),
            include_bytes!("../assets/fonts/DMSans-Bold.ttf"),
            include_bytes!("../assets/fonts/DMSans-Medium.ttf"),
            include_bytes!("../assets/fonts/DMSans-Regular.ttf"),
        ],
    ),
    (
        "googlesansflex",
        [
            include_bytes!("../assets/fonts/GoogleSansFlex-Regular.ttf"),
            include_bytes!("../assets/fonts/GoogleSansFlex-SemiBold.ttf"),
            include_bytes!("../assets/fonts/GoogleSansFlex-Bold.ttf"),
            include_bytes!("../assets/fonts/GoogleSansFlex-Medium.ttf"),
            include_bytes!("../assets/fonts/GoogleSansFlex-Regular.ttf"),
        ],
    ),
    (
        "figtree",
        [
            include_bytes!("../assets/fonts/Figtree-Regular.ttf"),
            include_bytes!("../assets/fonts/Figtree-SemiBold.ttf"),
            include_bytes!("../assets/fonts/Figtree-ExtraBold.ttf"),
            include_bytes!("../assets/fonts/Figtree-Medium.ttf"),
            include_bytes!("../assets/fonts/Figtree-Regular.ttf"),
        ],
    ),
    (
        "instrumentsans",
        [
            include_bytes!("../assets/fonts/InstrumentSans-Regular.ttf"),
            include_bytes!("../assets/fonts/InstrumentSans-SemiBold.ttf"),
            include_bytes!("../assets/fonts/InstrumentSans-SemiBold.ttf"),
            include_bytes!("../assets/fonts/InstrumentSans-Medium.ttf"),
            include_bytes!("../assets/fonts/InstrumentSans-Regular.ttf"),
        ],
    ),
];

pub const BUNDLED_FONTS: &[&str] = &[
    "Inter",
    "DM Sans",
    "Figtree",
    "Google Sans Flex",
    "Instrument Sans",
];

fn lyric_key(name: &str) -> Option<&'static str> {
    Some(match name.to_ascii_lowercase().replace(' ', "").as_str() {
        "dmsans" => "dmsans",
        "googlesansflex" | "googlesans" => "googlesansflex",
        "figtree" | "spotifymixuititle" | "spotifymix" | "circular" => "figtree",
        "switzer" | "instrumentsans" => "instrumentsans",
        _ => return None,
    })
}

static FONT_CHOICE: std::sync::RwLock<String> = std::sync::RwLock::new(String::new());

static CHOICE: std::sync::RwLock<Option<Chosen>> = std::sync::RwLock::new(None);

static EXTRAS: std::sync::RwLock<Vec<Chosen>> = std::sync::RwLock::new(Vec::new());
const EXTRA_KEYS: [&str; 3] = ["extra0", "extra1", "extra2"];

static FONTS_GENERATION: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn fonts_generation() -> u32 {
    FONTS_GENERATION.load(std::sync::atomic::Ordering::Relaxed)
}

struct Chosen {
    name: String,
    faces: [Face; 5],
    extra_bold: Face,
}

#[derive(Clone, Copy)]
struct Face {
    bytes: &'static [u8],
    index: u32,
    wght: Option<f32>,
    opsz: Option<f32>,
}

impl Face {
    const fn of(bytes: &'static [u8]) -> Self {
        Self {
            bytes,
            index: 0,
            wght: None,
            opsz: None,
        }
    }
}

pub fn set_font_choice(name: &str) {
    *FONT_CHOICE.write().unwrap() = name.to_owned();
}

pub fn font_choice() -> String {
    FONT_CHOICE.read().unwrap().clone()
}

pub fn font_choice_is(name: &str) -> bool {
    *FONT_CHOICE.read().unwrap() == name
}

pub fn effective_font(theme_font: &str) -> String {
    let choice = FONT_CHOICE.read().unwrap();
    if choice.is_empty() {
        theme_font.to_owned()
    } else {
        choice.clone()
    }
}

fn font_key(name: &str) -> &'static str {
    let name = effective_font(name);
    if let Some(k) = lyric_key(&name) {
        return k;
    }
    let named = |c: &Chosen| c.name.eq_ignore_ascii_case(&name);
    if CHOICE.read().unwrap().as_ref().is_some_and(named) {
        return "choice";
    }
    EXTRAS
        .read()
        .unwrap()
        .iter()
        .position(named)
        .map_or("inter", |i| EXTRA_KEYS[i])
}

fn family(key: &str, weight: crate::preset::Weight, size: f32) -> FontId {
    use crate::preset::Weight;
    let w = match weight {
        Weight::Regular => 0,
        Weight::Semibold => 1,
        Weight::Bold => 2,
        Weight::Medium => 3,
        Weight::Light => 4,
        Weight::ExtraBold => 5,
    };
    FontId::new(size, FontFamily::Name(format!("{key}-{w}").into()))
}

pub fn lyric_font(name: &str, weight: crate::preset::Weight, size: f32) -> FontId {
    family(font_key(name), weight, size)
}

pub fn lyric_font_for(name: &str, weight: crate::preset::Weight, size: f32, text: &str) -> FontId {
    let key = font_key(name);
    let key = if key != "inter" && lacks_letters(key, text) {
        "inter"
    } else {
        key
    };
    family(key, weight, size)
}

fn lacks_letters(key: &str, text: &str) -> bool {
    use skrifa::MetadataProvider;
    let face = match key {
        "choice" => match CHOICE.read().unwrap().as_ref() {
            Some(c) => c.faces[0],
            None => return false,
        },
        k if EXTRA_KEYS.contains(&k) => match EXTRA_KEYS
            .iter()
            .position(|e| *e == k)
            .and_then(|i| EXTRAS.read().unwrap().get(i).map(|c| c.faces[0]))
        {
            Some(f) => f,
            None => return false,
        },
        k => match LYRIC_FONTS.iter().find(|(n, _)| *n == k) {
            Some((_, w)) => Face::of(w[0]),
            None => return false,
        },
    };
    let (Ok(font), Ok(inter)) = (
        skrifa::FontRef::from_index(face.bytes, face.index),
        skrifa::FontRef::new(INTER[0]),
    ) else {
        return false;
    };
    let (has, inter) = (font.charmap(), inter.charmap());
    text.chars()
        .any(|c| c.is_alphabetic() && has.map(c).is_none() && inter.map(c).is_some())
}

pub struct SysFamily {
    pub name: String,
    faces: Vec<SysFace>,
}

struct SysFace {
    path: std::path::PathBuf,
    index: u32,
    weight: f32,
    wght: Option<(f32, f32)>,
    opsz: Option<(f32, f32)>,
}

static INSTALLED_FONTS: std::sync::OnceLock<Vec<SysFamily>> = std::sync::OnceLock::new();
static SCANNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SCANNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn warm_fonts(ctx: &egui::Context) {
    let ctx = ctx.clone();
    let _ = installed_fonts(move || ctx.request_repaint());
}

pub fn fonts_became_ready() -> bool {
    SCANNED.swap(false, std::sync::atomic::Ordering::Relaxed)
}

pub fn installed_fonts(done: impl FnOnce() + Send + 'static) -> Option<&'static [SysFamily]> {
    if let Some(v) = INSTALLED_FONTS.get() {
        return Some(v);
    }
    if !SCANNING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        std::thread::spawn(move || {
            let _ = INSTALLED_FONTS.set(scan_fonts());
            SCANNED.store(true, std::sync::atomic::Ordering::Relaxed);
            done();
        });
    }
    None
}

fn font_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs = Vec::new();
    {
        let windir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
        dirs.push(std::path::PathBuf::from(windir).join("Fonts"));
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(std::path::PathBuf::from(local).join("Microsoft\\Windows\\Fonts"));
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(std::path::PathBuf::from(home).join(".local/share/fonts"));
    }
    dirs
}

fn scan_fonts() -> Vec<SysFamily> {
    use skrifa::{MetadataProvider, attribute::Style, string::StringId};
    let mut files = Vec::new();
    let mut dirs = font_dirs();
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let path = e.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().and_then(|x| x.to_str()).is_some_and(|x| {
                matches!(
                    x.to_ascii_lowercase().as_str(),
                    "ttf" | "otf" | "ttc" | "otc"
                )
            }) {
                files.push(path);
            }
        }
    }
    let mut families: std::collections::BTreeMap<String, SysFamily> =
        std::collections::BTreeMap::new();
    for path in files {
        let Ok(file) = std::fs::File::open(&path) else {
            continue;
        };

        let Ok(data) = (unsafe { memmap2::Mmap::map(&file) }) else {
            continue;
        };
        let Ok(fonts) = skrifa::raw::FileRef::new(&data) else {
            continue;
        };
        for (index, font) in fonts.fonts().enumerate() {
            let Ok(font) = font else { continue };
            let cmap = font.charmap();
            if cmap.is_symbol() || cmap.map('a').is_none() || cmap.map('Z').is_none() {
                continue;
            }
            let attrs = font.attributes();
            if attrs.style != Style::Normal || (attrs.stretch.ratio() - 1.0).abs() > 0.01 {
                continue;
            }
            let name = [StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME]
                .into_iter()
                .find_map(|id| font.localized_strings(id).english_or_first())
                .map(|s| s.to_string().trim().to_owned());

            let Some(name) = name.filter(|n| {
                !n.is_empty()
                    && !n.starts_with('@')
                    && lyric_key(n).is_none()
                    && !n.eq_ignore_ascii_case("inter")
            }) else {
                continue;
            };
            let wght = font
                .axes()
                .iter()
                .find(|a| a.tag() == skrifa::Tag::new(b"wght"))
                .map(|a| (a.min_value(), a.max_value()));
            let opsz = font
                .axes()
                .iter()
                .find(|a| a.tag() == skrifa::Tag::new(b"opsz"))
                .map(|a| (a.min_value(), a.max_value()));
            let face = SysFace {
                path: path.clone(),
                index: index as u32,
                weight: attrs.weight.value(),
                wght,
                opsz,
            };
            families
                .entry(name.to_lowercase())
                .or_insert_with(|| SysFamily {
                    name,
                    faces: Vec::new(),
                })
                .faces
                .push(face);
        }
    }
    families.into_values().collect()
}

fn choose_faces(family: &SysFamily) -> Option<[Face; 5]> {
    let mut faces = Vec::new();
    for target in [400.0, 600.0, 750.0, 500.0, 250.0] {
        faces.push(face_near(family, target)?);
    }
    faces.try_into().ok()
}

fn closest_face(family: &SysFamily, target: f32) -> Option<&SysFace> {
    family.faces.iter().min_by_key(|f| match f.wght {
        Some((lo, hi)) if (lo..=hi).contains(&target) => 0,
        Some((lo, hi)) => (target - target.clamp(lo, hi)).abs() as i32,
        None => (f.weight - target).abs() as i32,
    })
}

fn face_near(family: &SysFamily, target: f32) -> Option<Face> {
    let best = closest_face(family, target)?;
    let bytes = map(&best.path)?;

    Some(Face {
        bytes,
        index: best.index,
        wght: best.wght.map(|(lo, hi)| target.clamp(lo, hi)),
        opsz: best.opsz.map(|(lo, hi)| 14.0f32.clamp(lo, hi)),
    })
}

fn load_choice(ui_font: &str, others: &[&str]) {
    let wanted =
        |n: &str| !n.is_empty() && lyric_key(n).is_none() && !n.eq_ignore_ascii_case("inter");
    let ui_name = effective_font(ui_font);
    let mut extras: Vec<String> = Vec::new();
    for other in others {
        let n = effective_font(other);
        if wanted(&n)
            && !n.eq_ignore_ascii_case(&ui_name)
            && !extras.iter().any(|e| e.eq_ignore_ascii_case(&n))
        {
            extras.push(n);
        }
    }
    extras.truncate(EXTRA_KEYS.len());
    let name = wanted(&ui_name).then_some(ui_name);
    if CHOICE.read().unwrap().as_ref().map(|c| &c.name) == name.as_ref()
        && EXTRAS
            .read()
            .unwrap()
            .iter()
            .map(|c| &c.name)
            .eq(extras.iter())
    {
        return;
    }
    let scan = if name.is_some() || !extras.is_empty() {
        installed_fonts(|| {})
    } else {
        None
    };
    let Some(all) = scan else {
        *CHOICE.write().unwrap() = None;
        EXTRAS.write().unwrap().clear();
        return;
    };
    *CHOICE.write().unwrap() = name.and_then(|n| load_installed(all, n));
    *EXTRAS.write().unwrap() = extras
        .into_iter()
        .filter_map(|n| load_installed(all, n))
        .collect();
}

fn load_installed(all: &[SysFamily], name: String) -> Option<Chosen> {
    let faces = name.split(',').map(str::trim).find_map(|n| {
        all.iter()
            .find(|f| f.name.eq_ignore_ascii_case(n))
            .and_then(|f| Some((choose_faces(f)?, face_near(f, 800.0)?)))
    });
    if faces.is_none() {
        log::warn!("font {name:?} isn't installed; using Inter");
    }
    faces.map(|(faces, extra_bold)| Chosen {
        name,
        faces,
        extra_bold,
    })
}

const WIN_JA: (&str, u32) = ("C:\\Windows\\Fonts\\YuGothM.ttc", 0);
const WIN_ZH_CN: (&str, u32) = ("C:\\Windows\\Fonts\\msyh.ttc", 0);
const WIN_ZH_TW: (&str, u32) = ("C:\\Windows\\Fonts\\msjh.ttc", 0);
const WIN_KO: (&str, u32) = ("C:\\Windows\\Fonts\\malgun.ttf", 0);

fn cjk_order(locale: &str) -> Option<[(&'static str, u32); 4]> {
    let lower = locale.to_ascii_lowercase();
    let tag = lower.as_str();

    if tag.starts_with("zh-tw")
        || tag.starts_with("zh-hk")
        || tag.starts_with("zh-mo")
        || tag.starts_with("zh-hant")
    {
        Some([WIN_ZH_TW, WIN_ZH_CN, WIN_JA, WIN_KO])
    } else if tag == "zh" || tag.starts_with("zh-") {
        Some([WIN_ZH_CN, WIN_ZH_TW, WIN_JA, WIN_KO])
    } else if tag == "ja" || tag.starts_with("ja-") {
        Some([WIN_JA, WIN_ZH_CN, WIN_ZH_TW, WIN_KO])
    } else if tag == "ko" || tag.starts_with("ko-") {
        Some([WIN_KO, WIN_JA, WIN_ZH_CN, WIN_ZH_TW])
    } else {
        None
    }
}

fn windows_candidates() -> Vec<(&'static str, u32)> {
    let cjk = cjk_order(&crate::i18n::current()).unwrap_or([WIN_JA, WIN_ZH_CN, WIN_ZH_TW, WIN_KO]);
    let mut out = vec![
        ("C:\\Windows\\Fonts\\segoeui.ttf", 0),
        ("C:\\Windows\\Fonts\\seguisym.ttf", 0),
    ];
    out.extend(cjk);
    out.extend([
        ("C:\\Windows\\Fonts\\Nirmala.ttc", 0),
        ("C:\\Windows\\Fonts\\Nirmala.ttf", 0),
        ("C:\\Windows\\Fonts\\LeelawUI.ttf", 0),
        ("C:\\Windows\\Fonts\\ebrima.ttf", 0),
        ("C:\\Windows\\Fonts\\seguiemj.ttf", 0),
    ]);
    out
}

const HEAVIER: &[(&str, [(&str, u32); 2])] = &[
    (
        "C:\\Windows\\Fonts\\segoeui.ttf",
        [
            ("C:\\Windows\\Fonts\\seguisb.ttf", 0),
            ("C:\\Windows\\Fonts\\segoeuib.ttf", 0),
        ],
    ),
    (
        "C:\\Windows\\Fonts\\YuGothM.ttc",
        [
            ("C:\\Windows\\Fonts\\YuGothB.ttc", 0),
            ("C:\\Windows\\Fonts\\YuGothB.ttc", 0),
        ],
    ),
    (
        "C:\\Windows\\Fonts\\msyh.ttc",
        [
            ("C:\\Windows\\Fonts\\msyhbd.ttc", 0),
            ("C:\\Windows\\Fonts\\msyhbd.ttc", 0),
        ],
    ),
    (
        "C:\\Windows\\Fonts\\msjh.ttc",
        [
            ("C:\\Windows\\Fonts\\msjhbd.ttc", 0),
            ("C:\\Windows\\Fonts\\msjhbd.ttc", 0),
        ],
    ),
    (
        "C:\\Windows\\Fonts\\malgun.ttf",
        [
            ("C:\\Windows\\Fonts\\malgunbd.ttf", 0),
            ("C:\\Windows\\Fonts\\malgunbd.ttf", 0),
        ],
    ),
    (
        "C:\\Windows\\Fonts\\Nirmala.ttc",
        [
            ("C:\\Windows\\Fonts\\Nirmala.ttc", 1),
            ("C:\\Windows\\Fonts\\Nirmala.ttc", 1),
        ],
    ),
    (
        "C:\\Windows\\Fonts\\LeelawUI.ttf",
        [
            ("C:\\Windows\\Fonts\\LeelaUIb.ttf", 0),
            ("C:\\Windows\\Fonts\\LeelaUIb.ttf", 0),
        ],
    ),
    (
        "C:\\Windows\\Fonts\\ebrima.ttf",
        [
            ("C:\\Windows\\Fonts\\ebrimabd.ttf", 0),
            ("C:\\Windows\\Fonts\\ebrimabd.ttf", 0),
        ],
    ),
];

fn em_metrics(bytes: &[u8], index: u32) -> Option<(f32, f32)> {
    use skrifa::MetadataProvider;
    let font = skrifa::FontRef::from_index(bytes, index).ok()?;
    let m = font.metrics(
        skrifa::instance::Size::unscaled(),
        skrifa::instance::LocationRef::default(),
    );
    let upem = m.units_per_em.max(1) as f32;
    Some((m.ascent / upem, (m.ascent - m.descent + m.leading) / upem))
}

fn font_data(face: Face, y_offset_factor: f32) -> FontData {
    let mut tweak = egui::FontTweak {
        y_offset_factor,
        ..Default::default()
    };
    if let Some(w) = face.wght {
        tweak.coords.push(b"wght", w);
    }
    if let Some(o) = face.opsz {
        tweak.coords.push(b"opsz", o);
    }
    FontData {
        index: face.index,
        ..FontData::from_static(face.bytes)
    }
    .tweak(tweak)
}

pub fn install_fonts(ctx: &egui::Context, ui_font: &str, others: &[&str]) {
    load_choice(ui_font, others);
    let ui_key = font_key(ui_font);

    static INSTALLED: std::sync::Mutex<Option<(&'static str, String, Vec<String>)>> =
        std::sync::Mutex::new(None);
    let loaded = CHOICE
        .read()
        .unwrap()
        .as_ref()
        .map_or_default(|c| c.name.clone());
    let extras = EXTRAS
        .read()
        .unwrap()
        .iter()
        .map(|c| c.name.clone())
        .collect();
    let state = Some((ui_key, loaded, extras));
    {
        let mut installed = INSTALLED.lock().unwrap();
        if *installed == state {
            return;
        }
        *installed = state;
    }
    FONTS_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut defs = FontDefinitions::default();
    let egui_default = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    defs.font_data.insert(
        "lucide".into(),
        Arc::new(FontData::from_static(LUCIDE).tweak(egui::FontTweak {
            y_offset_factor: 0.0,
            ..Default::default()
        })),
    );
    defs.families
        .insert(FontFamily::Name("icons".into()), vec!["lucide".to_owned()]);

    type Fallbacks = [Vec<(String, Face)>; 3];

    let fallback_w = |w: usize| if w > 2 { 0 } else { w };
    static SYSTEM: std::sync::OnceLock<Fallbacks> = std::sync::OnceLock::new();
    let system = SYSTEM.get_or_init(|| {
        let candidates = windows_candidates();
        std::array::from_fn(|w| {
            candidates
                .iter()
                .filter_map(|&(path, index)| {
                    let heavy = (w > 0)
                        .then(|| HEAVIER.iter().find(|(base, _)| *base == path))
                        .flatten()
                        .map(|(_, v)| v[w - 1]);
                    let mapped = |(p, i): (&str, u32)| {
                        map(p).map(|bytes| {
                            (
                                format!("sys:{p}#{i}"),
                                Face {
                                    bytes,
                                    index: i,
                                    wght: None,
                                    opsz: None,
                                },
                            )
                        })
                    };
                    heavy.and_then(mapped).or_else(|| mapped((path, index)))
                })
                .collect()
        })
    });

    let mut groups: Vec<(&str, [Face; 5], Option<Face>)> =
        vec![("inter", INTER.map(Face::of), None)];
    groups.extend(LYRIC_FONTS.iter().map(|(k, w)| (*k, w.map(Face::of), None)));
    groups.extend(
        CHOICE
            .read()
            .unwrap()
            .as_ref()
            .map(|c| ("choice", c.faces, Some(c.extra_bold))),
    );
    groups.extend(
        EXTRAS
            .read()
            .unwrap()
            .iter()
            .zip(EXTRA_KEYS)
            .map(|(c, key)| (key, c.faces, Some(c.extra_bold))),
    );
    for (key, faces, _) in &groups {
        let (asc_p, h_p) = em_metrics(faces[0].bytes, faces[0].index).unwrap_or((0.97, 1.21));
        for (w, face) in faces.iter().enumerate() {
            let name = format!("{key}-{w}");
            defs.font_data
                .insert(name.clone(), Arc::new(font_data(*face, 0.0)));
            let mut chain = vec![name.clone()];
            let inter = (*key != "inter").then(|| ("inter".to_owned(), Face::of(INTER[w])));
            for (fallback, f) in inter.iter().chain(&system[fallback_w(w)]) {
                let Some((asc_f, h_f)) = em_metrics(f.bytes, f.index) else {
                    continue;
                };
                let shift = asc_p - (asc_f + 0.5 * (h_p - h_f));
                let id = format!("{fallback}-{w}@{key}");
                if !defs.font_data.contains_key(&id) {
                    defs.font_data
                        .insert(id.clone(), Arc::new(font_data(*f, shift)));
                }
                chain.push(id);
            }
            if *key == "inter"
                && w == 0
                && let Some(mono) = defs.families.get_mut(&FontFamily::Monospace)
            {
                mono.extend(chain[1..].iter().cloned());
            }

            chain.extend(
                egui_default
                    .iter()
                    .filter(|n| n.as_str() != "Ubuntu-Light")
                    .cloned(),
            );
            defs.families
                .insert(FontFamily::Name(name.clone().into()), chain.clone());
            if *key == ui_key {
                let family = match w {
                    0 => FontFamily::Proportional,
                    1 => FontFamily::Name("semibold".into()),
                    2 => FontFamily::Name("bold".into()),
                    3 => FontFamily::Name("medium".into()),
                    _ => FontFamily::Name("light".into()),
                };
                defs.families.insert(family, chain);
            }
        }
    }

    for (key, _, extra_bold) in &groups {
        let mut chain = defs.families[&FontFamily::Name(format!("{key}-2").into())].clone();
        if let Some(face) = extra_bold {
            defs.font_data
                .insert(format!("{key}-5"), Arc::new(font_data(*face, 0.0)));
            chain[0] = format!("{key}-5");
        }
        if *key == ui_key {
            defs.families
                .insert(FontFamily::Name("extrabold".into()), chain.clone());
        }
        defs.families
            .insert(FontFamily::Name(format!("{key}-5").into()), chain);
    }

    for slot in std::iter::once("choice").chain(EXTRA_KEYS) {
        if groups.iter().any(|(key, ..)| *key == slot) {
            continue;
        }
        for w in 0..6 {
            let inter = defs.families[&FontFamily::Name(format!("inter-{w}").into())].clone();
            defs.families
                .insert(FontFamily::Name(format!("{slot}-{w}").into()), inter);
        }
    }

    for data in defs.font_data.values_mut() {
        let font = shared_bytes(&data.font);
        if !Arc::ptr_eq(&font, &data.font) {
            *data = Arc::new(FontData {
                font,
                ..(**data).clone()
            });
        }
    }
    ctx.set_fonts(defs);
}

fn shared_bytes(blob: &egui::epaint::text::Blob) -> egui::epaint::text::Blob {
    static SEEN: std::sync::Mutex<Vec<egui::epaint::text::Blob>> =
        std::sync::Mutex::new(Vec::new());
    let bytes = (**blob).as_ref();
    let mut seen = SEEN.lock().unwrap();
    if let Some(b) = seen.iter().find(|b| std::ptr::eq((***b).as_ref(), bytes)) {
        return b.clone();
    }
    seen.push(blob.clone());
    blob.clone()
}

fn map(path: impl AsRef<std::path::Path>) -> Option<&'static [u8]> {
    static MAPPED: std::sync::Mutex<Vec<(std::path::PathBuf, &'static [u8])>> =
        std::sync::Mutex::new(Vec::new());
    let path = std::fs::canonicalize(path).ok()?;
    let mut mapped = MAPPED.lock().unwrap();
    if let Some((_, bytes)) = mapped.iter().find(|(p, _)| *p == path) {
        return Some(bytes);
    }
    let file = std::fs::File::open(&path).ok()?;

    let mmap = unsafe { memmap2::Mmap::map(&file) }.ok()?;
    let bytes: &'static [u8] = Box::leak(Box::new(mmap));
    mapped.push((path, bytes));
    Some(bytes)
}

pub fn apply_chrome(
    ctx: &egui::Context,
    p: &crate::preset::Preset,
    lyrics: &crate::preset::LyricStyle,
) {
    GLASS.store(
        p.chrome.glass.clamp(0.0, 2.5).to_bits(),
        std::sync::atomic::Ordering::Relaxed,
    );
    let dim = crate::preset::hex(&p.app.text_dim).unwrap_or(TEXT_DIM);
    DIM.store(
        u32::from_le_bytes(dim.to_array()),
        std::sync::atomic::Ordering::Relaxed,
    );
    TEXT_OVER.store(
        crate::preset::hex(&p.app.text_color).map_or(0, |c| u32::from_le_bytes(c.to_array())),
        std::sync::atomic::Ordering::Relaxed,
    );
    FADE.store(
        p.app
            .ui_fade_secs
            .map_or(1.0, |s| (s / 0.18).clamp(0.3, 3.0))
            .to_bits(),
        std::sync::atomic::Ordering::Relaxed,
    );
    install_style(ctx);
    install_fonts(ctx, &p.app.font, &[&p.lyrics.font, &lyrics.font]);
}

#[allow(dead_code)]
pub fn sync_window_theme(ctx: &egui::Context, _light: bool) {
    let id = egui::Id::unique("window-theme-light");
    if ctx.data(|d| d.get_temp::<bool>(id)) != Some(false) {
        ctx.data_mut(|d| d.insert_temp(id, false));
        ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(egui::SystemTheme::Dark));
    }
}

pub fn install_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);

    ctx.options_mut(|o| o.sync_window_theme = false);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(14.0, 7.0);
        s.spacing.menu_margin = egui::Margin::same(MENU_INSET);
        s.spacing.scroll = egui::style::ScrollStyle::floating();

        s.spacing.scroll.fade.strength = 0.0;

        s.spacing.scroll.kinetic.rubber_band = false;
        if crate::preset::active().app.hide_scrollbars {
            let bar = &mut s.spacing.scroll;
            (
                bar.dormant_handle_opacity,
                bar.active_handle_opacity,
                bar.interact_handle_opacity,
            ) = (0.0, 0.0, 0.0);
            (
                bar.dormant_background_opacity,
                bar.active_background_opacity,
                bar.interact_background_opacity,
            ) = (0.0, 0.0, 0.0);
        }
        if let Some([w, a]) = crate::preset::active().app.scrollbar {
            let bar = &mut s.spacing.scroll;
            bar.bar_width = w;
            (
                bar.dormant_handle_opacity,
                bar.active_handle_opacity,
                bar.interact_handle_opacity,
            ) = (a * 0.6, a, (a * 2.0).min(1.0));
        }

        s.text_styles.insert(egui::TextStyle::Body, regular(14.0));
        s.text_styles
            .insert(egui::TextStyle::Button, semibold(14.0));
        s.text_styles.insert(egui::TextStyle::Heading, bold(22.0));
        s.text_styles.insert(egui::TextStyle::Small, regular(12.0));
        s.visuals = visuals();
        s.interaction.selectable_labels = false;
        egui_timings(s);
    });
}

fn visuals() -> egui::Visuals {
    let p = crate::preset::active();
    let mut v = egui::Visuals::dark();
    v.panel_fill = bg();
    v.window_fill = with_alpha(surface_fill(), SURFACE_ALPHA);
    v.extreme_bg_color = glass(0.08);
    v.override_text_color = Some(text());
    v.selection.bg_fill = with_alpha(RED, 0.5);
    v.hyperlink_color = text();
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);
    let pr = egui::CornerRadius::same(p.app.panel_radius.clamp(0.0, 32.0) as u8);
    v.window_corner_radius = pr;
    v.menu_corner_radius = p
        .app
        .menu_radius
        .map_or(pr, |r| egui::CornerRadius::same(r.clamp(0.0, 32.0) as u8));
    v.window_stroke = egui::Stroke::new(
        1.0,
        if p.app.menu_border > 0.0 {
            with_alpha(Color32::WHITE, p.app.menu_border)
        } else {
            glass(0.08)
        },
    );
    v.popup_shadow = egui::epaint::Shadow {
        offset: [0, 8],
        blur: 28,
        spread: 0,
        color: shade(if light() { 0.16 } else { 0.5 }),
    };
    if let Some([y, blur, a]) = p.app.menu_look.shadow {
        v.popup_shadow = egui::epaint::Shadow {
            offset: [0, y as i8],
            blur: blur.min(255.0) as u8,
            spread: 0,
            color: shade(a),
        };
    }
    let r = egui::CornerRadius::same(p.chrome.radius.clamp(2.0, 28.0) as u8);
    for (w, fill) in [
        (&mut v.widgets.inactive, glass(0.08)),
        (&mut v.widgets.hovered, glass(0.14)),
        (&mut v.widgets.active, glass(0.2)),
        (&mut v.widgets.open, glass(0.14)),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = egui::Stroke::NONE;
        w.corner_radius = r;
        w.fg_stroke.color = text();
    }
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, glass(0.08));
    if let Some(c) = crate::preset::hex(&p.app.scrollbar_color).filter(|_| !light()) {
        v.widgets.inactive.fg_stroke.color = c;
        v.widgets.hovered.fg_stroke.color = c;
        v.widgets.active.fg_stroke.color = c;
    }
    if let Some(i) = p.app.input {
        v.extreme_bg_color = glass(i.fill);
        v.text_edit_bg_color = Some(glass(i.fill));
        v.widgets.inactive.corner_radius =
            egui::CornerRadius::same(i.radius.clamp(0.0, 28.0) as u8);
        if i.focus_px > 0.0 {
            v.selection.stroke = egui::Stroke::new(
                i.focus_px,
                i.focus_white
                    .filter(|_| !light())
                    .map_or(p.accent(RED), |a| with_alpha(Color32::WHITE, a)),
            );
        }
    }
    v
}

#[cfg(test)]
impl FileTheme {
    fn light(&self) -> Option<bool> {
        self.background.map(|bg| luma(bg) > 140.0)
    }
    fn mode(&self) -> Option<bool> {
        self.light().or(self.text.map(|t| luma(t) <= 140.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_the_usual_animation_speed_transitions_run_as_they_always_have() {
        assert_eq!(anim_speed(), 1.0);
        assert_eq!(speed(), SPEED);
        assert_eq!(secs(0.32), 0.32);
        let mut s = egui::Style::default();
        egui_timings(&mut s);
        let d = egui::style::ScrollAnimation::default();
        assert_eq!(
            (
                s.scroll_animation.points_per_second,
                s.scroll_animation.duration
            ),
            (d.points_per_second, d.duration)
        );
    }

    #[test]
    fn the_window_keeps_the_systems_theme() {
        let ctx = egui::Context::default();
        install_fonts(&ctx, "", &[]);
        install_style(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();
        let sent = out
            .viewport_output
            .values()
            .flat_map(|v| &v.commands)
            .any(|c| matches!(c, egui::ViewportCommand::SetTheme(_)));
        assert!(!sent);
    }

    #[test]
    fn the_window_is_always_told_to_use_dark_mode_once() {
        let ctx = egui::Context::default();
        install_fonts(&ctx, "", &[]);
        install_style(&ctx);
        let sent = |light: bool| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                sync_window_theme(ui.ctx(), light)
            });
            out.textures_delta.clear();
            out.viewport_output
                .values()
                .flat_map(|v| &v.commands)
                .filter_map(|c| {
                    if let egui::ViewportCommand::SetTheme(t) = c {
                        Some(*t)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(sent(false), [egui::SystemTheme::Dark]);
        assert_eq!(sent(false), []);
        assert_eq!(sent(true), []);
        assert_eq!(sent(true), []);
    }

    fn pulled_past_top(styled: bool) -> f32 {
        use egui::{
            Event, Modifiers, PointerButton, Pos2, RawInput, Rect, TouchDeviceId, TouchId,
            TouchPhase, pos2, vec2,
        };
        let ctx = egui::Context::default();
        install_fonts(&ctx, "", &[]);
        if styled {
            install_style(&ctx);
        }
        let (mut time, mut past) = (0.0, 0.0_f32);
        let mut frame = |events: Vec<Event>| {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                time: Some(time),
                predicted_dt: 1.0 / 60.0,
                events,
                ..Default::default()
            };
            time += 1.0 / 60.0;
            let mut out = ctx.run_ui(raw, |ui| {
                let area = egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| ui.allocate_space(vec2(700.0, 3000.0)));
                past = past.max(-area.state.overscroll().y);
            });
            out.textures_delta.clear();
        };
        let mut touch = |phase, p: Pos2| {
            let t = Event::Touch {
                device_id: TouchDeviceId(1),
                id: TouchId(1),
                phase,
                pos: p,
                force: None,
            };
            let press = |pressed| Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(match phase {
                TouchPhase::Start => vec![t, Event::PointerMoved(p), press(true)],
                TouchPhase::Move => vec![t, Event::PointerMoved(p)],
                _ => vec![t, press(false), Event::PointerGone],
            });
        };

        touch(TouchPhase::Start, pos2(400.0, 500.0));
        touch(TouchPhase::End, pos2(400.0, 500.0));
        touch(TouchPhase::Start, pos2(400.0, 100.0));
        for s in 1..=10 {
            touch(TouchPhase::Move, pos2(400.0, 100.0 + 30.0 * s as f32));
        }
        past
    }

    #[test]
    fn a_finger_doesnt_pull_a_page_past_its_top() {
        assert_eq!(pulled_past_top(true), 0.0);

        assert!(pulled_past_top(false) > 10.0);
    }

    #[test]
    fn glyphs_on_accents_take_the_better_contrast() {
        let dark = Color32::from_gray(15);
        assert_eq!(on_fill(Color32::from_rgb(0xff, 0xb0, 0x00)), dark);
        assert_eq!(on_fill(Color32::from_rgb(0x1d, 0xb9, 0x54)), dark);
        assert_eq!(on_fill(Color32::from_rgb(0x20, 0x20, 0x60)), Color32::WHITE);
    }

    #[test]
    fn deepening_reaches_the_contrast_and_leaves_what_has_it() {
        let cyan = Color32::from_rgb(0x67, 0xd9, 0xff);
        let deep = deepen(cyan, BG_LIGHT, 3.0);
        assert!(contrast(deep, BG_LIGHT) >= 3.0);

        assert!(contrast(deep, BG_LIGHT) < 3.3);
        let dark = Color32::from_rgb(0x20, 0x20, 0x60);
        assert_eq!(deepen(dark, BG_LIGHT, 3.0), dark);
    }

    fn fixed(weight: f32) -> SysFace {
        SysFace {
            path: std::path::PathBuf::new(),
            index: 0,
            weight,
            wght: None,
            opsz: None,
        }
    }

    #[test]
    fn extra_bold_takes_the_nearest_face_to_800() {
        let family = SysFamily {
            name: "Test".into(),
            faces: vec![fixed(400.0), fixed(700.0), fixed(800.0), fixed(900.0)],
        };
        assert_eq!(closest_face(&family, 800.0).unwrap().weight, 800.0);
        let lighter = SysFamily {
            name: "Test".into(),
            faces: vec![fixed(400.0), fixed(700.0)],
        };
        assert_eq!(closest_face(&lighter, 800.0).unwrap().weight, 700.0);

        let variable = SysFamily {
            name: "Test".into(),
            faces: vec![SysFace {
                wght: Some((100.0, 900.0)),
                ..fixed(400.0)
            }],
        };
        assert_eq!(
            closest_face(&variable, 800.0).unwrap().wght,
            Some((100.0, 900.0))
        );
    }

    #[test]
    fn windows_cjk_fallback_prefers_the_active_scripts_font() {
        assert_eq!(
            cjk_order("zh-CN"),
            Some([WIN_ZH_CN, WIN_ZH_TW, WIN_JA, WIN_KO])
        );
        assert_eq!(
            cjk_order("zh-Hans-CN"),
            Some([WIN_ZH_CN, WIN_ZH_TW, WIN_JA, WIN_KO])
        );
        assert_eq!(
            cjk_order("zh-TW"),
            Some([WIN_ZH_TW, WIN_ZH_CN, WIN_JA, WIN_KO])
        );
        assert_eq!(
            cjk_order("zh-HK"),
            Some([WIN_ZH_TW, WIN_ZH_CN, WIN_JA, WIN_KO])
        );
        assert_eq!(
            cjk_order("zh-Hant"),
            Some([WIN_ZH_TW, WIN_ZH_CN, WIN_JA, WIN_KO])
        );
        assert_eq!(
            cjk_order("ja-JP"),
            Some([WIN_JA, WIN_ZH_CN, WIN_ZH_TW, WIN_KO])
        );
        assert_eq!(
            cjk_order("ko-KR"),
            Some([WIN_KO, WIN_JA, WIN_ZH_CN, WIN_ZH_TW])
        );
        assert_eq!(cjk_order("en-US"), None);
    }
}
