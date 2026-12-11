use std::sync::atomic::Ordering;

use crate::backend;

use super::App;

impl App {
    pub(super) fn set_discord_enabled(&mut self, enabled: bool) {
        self.discord_enabled = enabled;
        if enabled {
            if self.discord.is_none() {
                self.discord = crate::discord::Discord::spawn();
            }
        } else {
            if let Some(discord) = self.discord.take() {
                discord.set(None);
            }
            self.discord_sent = None;
        }
    }

    pub(super) fn discord_presence(&self) -> Option<crate::discord::Presence> {
        let t = self.playing_track()?;
        let now = crate::unix_ms() as i64;
        let speed = self.audio.status.speed() as f64;
        let start_ms = now - (self.audio.status.position().as_millis() as f64 / speed) as i64;
        let dur = (self.audio.status.duration_ms.load(Ordering::Relaxed) as f64 / speed) as i64;
        Some(crate::discord::Presence {
            video_id: t.id.clone(),
            title: t.title.clone(),
            artist: t.artist_line(),
            artist_id: t.first_artist_id().map(str::to_owned),
            album: t.album.as_ref().map(|a| a.name.clone()),
            album_id: t.album.as_ref().and_then(|a| a.id.clone()),
            art: backend::art_url(t),
            artist_pic: t
                .first_artist_id()
                .and_then(|id| self.artist_pics.get(id).cloned().flatten()),
            start_ms,
            end_ms: (dur > 0).then_some(start_ms + dur),
            paused: !self.playing() || self.buffering,
        })
    }

    pub(super) fn sync_discord(&mut self, ctx: &egui::Context) {
        if self.discord.is_none() {
            return;
        }
        self.want_artist_pic();
        let Some(d) = &self.discord else { return };
        let typing = ctx.memory(|m| m.has_focus(super::presence::name_id()));
        let prefs = &self.discord_prefs;
        let typed;
        let prefs = if typing {
            let name = self
                .discord_sent
                .as_ref()
                .and_then(|c| c.name.clone())
                .unwrap_or_default();
            typed = crate::discord::Prefs {
                app_name: name,
                ..prefs.clone()
            };
            &typed
        } else {
            prefs
        };
        let want = self
            .discord_presence()
            .filter(|p| !p.paused || prefs.when_paused)
            .map(|p| crate::discord::Card::new(&p, prefs));
        let same = match (&want, &self.discord_sent) {
            (Some(a), Some(b)) => a.same(b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if !same {
            d.set(want.clone());
            self.discord_sent = want;
        }
    }

    fn want_artist_pic(&mut self) {
        let p = &self.discord_prefs;
        if p.badge != crate::discord::BadgeShows::Artist || !p.art || p.hide_details {
            return;
        }
        let Some(a) = self
            .playing_track()
            .and_then(|t| t.artists.iter().find(|a| a.id.is_some()))
        else {
            return;
        };
        let id = a.id.clone().unwrap_or_default();
        if !self.artist_pics.contains_key(&id) {
            let name = a.name.clone();
            self.artist_pics.insert(id.clone(), None);
            self.backend
                .request(backend::Req::ArtistPicture { id, name });
        }
    }

    pub(super) fn sync_title(&mut self, ctx: &egui::Context) {
        let want = window_title(self.current().map(|t| (t.title.as_str(), t.artist_line())));
        if want != self.window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(want.clone()));
            self.window_title = want;
        }
    }

    pub(super) fn restart(&mut self, ctx: &egui::Context) {
        self.restart_app = true;
        self.quit(ctx);
    }

    pub(super) fn set_autostart(&mut self, start: crate::autostart::Start) {
        use crate::autostart::Start;
        match crate::autostart::set(start != Start::Off) {
            Ok(()) => {
                self.autostart = start;
                self.autostart_error = None;
            }
            Err(e) => {
                log::warn!("could not enable automatic startup: {e:#}");
                self.autostart_error = Some(crate::tr!(
                    "settings-autostart-failed",
                    error = format!("{e:#}")
                ));
            }
        }
    }

    pub(super) fn quit(&mut self, ctx: &egui::Context) {
        self.exiting = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    pub(super) fn start_window(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.start_minimized) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        if self.raise_frames > 0 {
            self.raise_frames -= 1;
            if self.raise_frames == 0 {
                crate::tray::bring_to_front();
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            } else {
                ctx.request_repaint();
            }
        }
    }

    pub(super) fn show_window(&mut self, ctx: &egui::Context) {
        crate::tray::show();
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    pub(super) fn fetch_media_cover(&self, video_id: String, url: String) {
        let (slot, b) = (self.media_cover.clone(), self.backend.clone());
        let dir = self.backend.data_dir().join("media-cover");
        self.backend.spawn(async move {
            let res = async {
                let bytes = b
                    .http()
                    .get(&url)
                    .send()
                    .await?
                    .error_for_status()?
                    .bytes()
                    .await?;

                let _ = std::fs::remove_dir_all(&dir);
                std::fs::create_dir_all(&dir)?;
                let path = dir.join(format!("{}.jpg", file_safe(&video_id)));
                std::fs::write(&path, &bytes)?;
                anyhow::Ok(path)
            }
            .await;
            match res {
                Ok(path) => {
                    *slot.lock().unwrap() = Some((video_id, format!("file://{}", path.display())));
                    b.wake();
                }
                Err(e) => log::debug!("media cover: {e:#}"),
            }
        });
    }
}

fn window_title(song: Option<(&str, String)>) -> String {
    match song {
        Some((title, artist)) if !artist.is_empty() => format!("{title} – {artist}"),
        Some((title, _)) if !title.is_empty() => title.to_owned(),
        _ => "Joker Tool".to_owned(),
    }
}

fn file_safe(id: &str) -> String {
    id.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .collect()
}

pub(super) fn raise_frames_at_start() -> u8 {
    let autostart = crate::autostart::launched();
    let background = std::env::var_os("YTM_BACKGROUND").is_some();
    if autostart || background { 0 } else { 5 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_title_is_the_song() {
        assert_eq!(
            window_title(Some(("Get Lucky", "Daft Punk".to_owned()))),
            "Get Lucky – Daft Punk"
        );
        assert_eq!(
            window_title(Some(("Get Lucky", String::new()))),
            "Get Lucky"
        );
        assert_eq!(window_title(Some(("", String::new()))), "Joker Tool");
        assert_eq!(window_title(None), "Joker Tool");
    }
}
