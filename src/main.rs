#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
mod i18n;
mod appearance;
mod audio;
mod backend;
mod content;
mod discord;
mod hotkeys;
mod joker;
mod locale;
mod net;
mod platform;
mod recognize;
mod tft;
mod ui;
mod version;

// The modules keep their short paths, `crate::theme` and so on.
use appearance::{art, backdrop, bidi, icon, images, preset, renderer, shader, theme};
use audio::{mp4, opus, stream};
use content::{cache, destination, export, library, link, lyrics, lyrics_cache, model};
use net::{elsewhere, innertube, proxy, updater, ytm, ytmapi};
use platform::{
    autostart, awake, crash, deeplink, fullscreen, legacy_media, media, restart, rtss, tray, vault,
};

use std::sync::{Arc, OnceLock};

use crossbeam_channel::unbounded;

pub const DEFAULT_SIZE: [f32; 2] = [1200.0, 780.0];
pub const MIN_SIZE: [f32; 2] = [760.0, 480.0];

fn main() -> eframe::Result {
    restart::wait_for_predecessor();

    if deeplink::forward_show() {
        return Ok(());
    }
    init_logging();
    stream::init_dev_hooks();
    proxy::init(&data_dir());
    rtss::init(&data_dir());

    let background = std::env::var_os("YTM_BACKGROUND").is_some();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Joker Tool")
        .with_app_id("com.joker.tool")
        .with_inner_size(DEFAULT_SIZE)
        .with_min_inner_size(MIN_SIZE)
        .with_decorations(false)
        .with_icon(icon::window_icon().expect("bundled icon is a valid ICO"));
    if background {
        viewport = viewport
            .with_position([-4000.0, 0.0])
            .with_inner_size([1920.0, 1057.0])
            .with_active(false)
            .with_taskbar(false);
    }

    if autostart::launched() {
        viewport = viewport.with_active(false);
    }
    let renderer = renderer::init(&data_dir());

    if backdrop::init(&data_dir(), renderer) {
        viewport = viewport.with_transparent(true);
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: match renderer {
            renderer::Renderer::OpenGl => eframe::Renderer::Glow,
            renderer::Renderer::Wgpu => eframe::Renderer::Wgpu,
        },
        persist_window: !background,

        persistence_path: Some(data_dir().join("app.ron")),

        multisampling: 0,
        depth_buffer: 0,
        stencil_buffer: 0,

        glow_options: eframe::egui_glow::GlowConfiguration {
            vsync: std::env::var_os("YTM_FPS").is_none()
                && std::env::var_os("YTM_NO_VSYNC").is_none(),
            ..Default::default()
        },
        wgpu_options: renderer::wgpu_options(),
        ..Default::default()
    };

    let started = std::cell::Cell::new(false);
    let run = eframe::run_native(
        "Joker Tool",
        options,
        Box::new(|cc| {
            started.set(true);

            if renderer::retrying() && cc.wgpu_render_state.is_some() {
                log::info!(
                    "renderer: {} works where OpenGL didn't; keeping it",
                    renderer::api_name()
                );
                let _ = renderer::save(&data_dir(), renderer::Renderer::Wgpu);
            }
            i18n::init(Some("vi-VN"));

            let ctx = cc.egui_ctx.clone();
            theme::install_style(&ctx);
            theme::install_fonts(&ctx, "inter", &[]);
            theme::warm_fonts(&ctx);

            static CTX: OnceLock<egui::Context> = OnceLock::new();
            let _ = CTX.set(ctx.clone());
            let wake = || {
                if let Some(c) = CTX.get() {
                    c.request_repaint();
                }
            };

            deeplink::listen(wake);

            let volume = cc
                .storage
                .and_then(|s| s.get_string("volume"))
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.8f32);

            let log_setting = cc.storage.and_then(|s| s.get_string("log_volume"));
            let log_volume = log_setting.as_deref().is_none_or(|v| v == "1");
            let volume = if log_setting.is_none() {
                volume.cbrt()
            } else {
                volume
            };

            let volume = if std::env::var_os("YTM_MUTE").is_some() {
                0.0
            } else {
                volume
            };

            let saved_device = destination::Destination::parse(
                &cc.storage
                    .and_then(|s| s.get_string("output_device"))
                    .unwrap_or_default(),
            );

            let device = saved_device;

            let (audio_tx, audio_rx) = unbounded();
            let audio = audio::spawn(volume, log_volume, device, audio_tx, wake);

            let data_dir = data_dir();
            let (resp_tx, resp_rx) = unbounded();
            let backend = backend::Backend::new(data_dir, resp_tx, audio.clone(), Arc::new(wake))?;

            egui_extras::install_image_loaders(&ctx);
            ctx.add_bytes_loader(Arc::new(images::HttpImages::new(backend.clone())));

            let gl_vendor = cc.gl.as_ref().map(|gl| {
                use eframe::glow::HasContext;

                let (vendor, renderer, version) = unsafe {
                    (
                        gl.get_parameter_string(eframe::glow::VENDOR),
                        gl.get_parameter_string(eframe::glow::RENDERER),
                        gl.get_parameter_string(eframe::glow::VERSION),
                    )
                };
                log::info!("gl: {renderer} ({version}, {vendor})");
                vendor
            });

            let (media_tx, media_rx) = unbounded();
            if let Some(h) = hwnd(cc) {
                fullscreen::set_hwnd(h);
                tray::set_window(h);

                if let Some(window) = cc.winit_window().map(Arc::downgrade) {
                    fullscreen::set_drag(move || {
                        window
                            .upgrade()
                            .is_some_and(|w| w.has_focus() && w.drag_window().is_ok())
                    });
                }
                ui::set_titlebar_hwnd(h, gl_vendor.as_deref());
                backdrop::prepare(h);
            }
            let media =
                media::Media::new(hwnd(cc), media_tx, media::Direct::new(audio.clone()), wake);

            if let Some(rs) = &cc.wgpu_render_state {
                let info = rs.adapter.get_info();
                log::info!(
                    "wgpu: {} ({:?}, driver {} {})",
                    info.name,
                    info.backend,
                    info.driver,
                    info.driver_info
                );
            }

            let shader = std::env::var_os("YTM_NO_SHADER").is_none();
            if let Some(gl) = &cc.gl {
                shader::install_glass(gl);
            }
            let bg = match (&cc.gl, &cc.wgpu_render_state) {
                (Some(gl), _) if shader => shader::Background::new(gl)
                    .map_err(|e| log::warn!("background shader unavailable: {e:#}"))
                    .ok(),
                (_, Some(rs)) if shader => Some(shader::Background::new_wgpu(rs)),
                _ => None,
            };

            // The installer opens the app maximised. Sent here rather than set on the
            // window builder, which the saved window size would override.
            if std::env::args_os().any(|a| a == "--maximized") {
                cc.egui_ctx
                    .send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            }

            Ok(Box::new(ui::App::new(
                backend,
                audio,
                ui::Channels {
                    resp_rx,
                    audio_rx,
                    media_rx,
                },
                media,
                bg,
                cc.storage,
            )))
        }),
    );
    if let Err(error) = &run {
        match renderer {
            renderer::Renderer::Wgpu if renderer::retrying() => {
                log::error!(
                    "renderer: {} fallback failed: {error}",
                    renderer::api_name()
                );
            }

            renderer::Renderer::Wgpu => {
                log::error!(
                    "renderer: {} failed to start; switching back to OpenGL",
                    renderer::api_name()
                );
                let _ = renderer::save(&data_dir(), renderer::Renderer::OpenGl);
            }

            renderer::Renderer::OpenGl
                if !started.get()
                    && !renderer::retrying()
                    && matches!(
                        error,
                        eframe::Error::Glutin(_)
                            | eframe::Error::NoGlutinConfigs(..)
                            | eframe::Error::OpenGL(_)
                    )
                    && renderer::available() =>
            {
                log::warn!(
                    "renderer: OpenGL failed to start ({error}); trying {}",
                    renderer::api_name()
                );

                let args = renderer::retry_args(std::env::args_os().skip(1));
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                if let Ok(exe) = std::env::current_exe()
                    && restart::start_after_exit_with_args(&exe, &args)
                {
                    return Ok(());
                }
            }
            _ => {}
        }
    }
    run
}

fn hwnd(cc: &eframe::CreationContext) -> Option<*mut std::ffi::c_void> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match cc.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as *mut std::ffi::c_void),
        _ => None,
    }
}

fn init_logging() {
    let mut builder = env_logger::Builder::from_env(
        env_logger::Env::default()
            .default_filter_or(option_env!("YTM_DEFAULT_LOG").unwrap_or("warn,joker_tool=info")),
    );

    if let Some(path) = std::env::var_os("YTM_LOG") {
        if let Ok(file) = std::fs::File::create(path) {
            builder.target(env_logger::Target::Pipe(Box::new(file)));
        }
    } else if !cfg!(debug_assertions) {
        let dir = data_dir();
        let _ = std::fs::create_dir_all(&dir);

        let _ = std::fs::rename(dir.join("Joker Tool.log"), dir.join("Joker Tool.prev.log"));
        if let Ok(file) = std::fs::File::create(dir.join("Joker Tool.log")) {
            builder.target(env_logger::Target::Pipe(Box::new(file)));
        }
    }
    builder.init();
    crash::install();

    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!(
            "thread '{}' {info}",
            std::thread::current().name().unwrap_or("<unnamed>")
        );
        default(info);
    }));
}

pub fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

pub fn unix_secs() -> u64 {
    unix_ms() / 1000
}

pub fn data_dir() -> std::path::PathBuf {
    static DATA_DIR: OnceLock<std::path::PathBuf> = OnceLock::new();
    DATA_DIR
        .get_or_init(|| {
            let base = directories::BaseDirs::new().expect("no local data directory");
            let current = base.data_local_dir().join("Joker Tool");
            let legacy = base.data_local_dir().join("Keyl Music");
            let migrate = !current.exists() && legacy.exists();
            if migrate && std::fs::rename(&legacy, &current).is_err() {
                return legacy;
            }
            current
        })
        .clone()
}
