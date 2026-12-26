//! Saving settings and playlists to files, and reading settings back.

use std::collections::BTreeMap;

use super::App;
use crate::backend::Req;

const HOTKEYS: &str = "#hotkeys";
const FORMAT: &str = "joker-tool-settings";

#[derive(Default)]
struct MapStorage(BTreeMap<String, String>);

impl eframe::Storage for MapStorage {
    fn get_string(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }

    fn set_string(&mut self, key: &str, value: String) {
        self.0.insert(key.to_owned(), value);
    }

    fn remove_string(&mut self, key: &str) {
        self.0.remove(key);
    }

    fn flush(&mut self) {}
}

/// Left out of the file: they can hold a password, or belong to this computer alone.
fn private(key: &str) -> bool {
    key.contains("proxy") || key.contains("token") || key.contains("window") || key == "mini_pos"
}

pub(super) fn export_settings(app: &mut App) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("JSON", &["json"])
        .set_file_name("joker-tool-settings.json")
        .save_file()
    else {
        return;
    };
    let mut storage = MapStorage::default();
    eframe::App::save(app, &mut storage);
    let mut values = storage.0;
    values.retain(|k, _| !private(k));
    if let Ok(keys) = serde_json::to_string(&app.hotkeys.bindings) {
        values.insert(HOTKEYS.to_owned(), keys);
    }
    let file = serde_json::json!({"format": FORMAT, "values": values});
    match serde_json::to_string_pretty(&file)
        .map_err(std::io::Error::from)
        .and_then(|text| std::fs::write(path, text))
    {
        Ok(()) => app.toast(crate::tr!("transfer-saved")),
        Err(e) => {
            log::warn!("could not export the settings: {e}");
            app.toast(crate::tr!("transfer-failed"));
        }
    }
}

fn read(text: &str) -> Option<BTreeMap<String, String>> {
    let file: serde_json::Value = serde_json::from_str(text).ok()?;
    (file.get("format")?.as_str()? == FORMAT).then_some(())?;
    serde_json::from_value(file.get("values")?.clone()).ok()
}

/// Reads a settings file and restarts, so that everything is loaded the usual way.
pub(super) fn import_settings(app: &mut App, ctx: &egui::Context) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("JSON", &["json"])
        .pick_file()
    else {
        return;
    };
    let Some(mut values) = std::fs::read_to_string(path).ok().and_then(|t| read(&t)) else {
        app.toast(crate::tr!("transfer-failed"));
        return;
    };
    if let Some(bindings) = values
        .remove(HOTKEYS)
        .and_then(|keys| serde_json::from_str::<crate::hotkeys::Bindings>(&keys).ok())
        && let Err(e) = bindings.save(app.backend.data_dir())
    {
        log::warn!("could not save the imported shortcuts: {e}");
    }
    values.retain(|k, _| !private(k));
    app.imported = Some(values);
    app.restart(ctx);
}

/// Asks where to save, then writes the playlist there.
pub(super) fn export_playlist(app: &mut App, id: &str, name: &str) {
    let safe: String = name
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect();
    let Some(path) = rfd::FileDialog::new()
        .add_filter("CSV", &["csv"])
        .add_filter("JSON", &["json"])
        .set_file_name(format!("{safe}.csv"))
        .save_file()
    else {
        return;
    };
    if let Some(local) = app.local_library.playlist(id) {
        let done = crate::export::playlist(&path, &local.name, &local.tracks).is_ok();
        app.exported(done);
    } else {
        app.backend.request(Req::ExportPlaylist {
            id: id.to_owned(),
            path,
        });
    }
}
