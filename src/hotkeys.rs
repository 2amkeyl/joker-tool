use std::fs;
use std::path::Path;

use crossbeam_channel::{Receiver, unbounded};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use serde::{Deserialize, Serialize};

const FILE: &str = "hotkeys.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    TogglePlay,
    Next,
    Prev,
    VolumeUp,
    VolumeDown,
    Recognize,
    MiniPlayer,
    MiniPill,
    Shuffle,
    Repeat,
    Mute,
}

impl Cmd {
    pub const ALL: [Cmd; 11] = [
        Self::TogglePlay,
        Self::Next,
        Self::Prev,
        Self::VolumeUp,
        Self::VolumeDown,
        Self::Recognize,
        Self::MiniPlayer,
        Self::MiniPill,
        Self::Shuffle,
        Self::Repeat,
        Self::Mute,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::TogglePlay => crate::tr!("settings-play-pause"),
            Self::Next => crate::tr!("player-next-song"),
            Self::Prev => crate::tr!("player-previous-song"),
            Self::VolumeUp => crate::tr!("window-keyboard-volume-up"),
            Self::VolumeDown => crate::tr!("window-keyboard-volume-down"),
            Self::Recognize => crate::tr!("recognize-song"),
            Self::MiniPlayer => crate::tr!("mini-title"),
            Self::MiniPill => crate::tr!("mini-pill-toggle"),
            Self::Shuffle => crate::tr!("ui-shuffle"),
            Self::Repeat => crate::tr!("ui-repeat"),
            Self::Mute => crate::tr!("mini-mute-toggle"),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct Bindings {
    play_pause: String,
    next: String,
    prev: String,
    volume_up: String,
    volume_down: String,
    recognize: String,
    mini_player: String,
    mini_pill: String,
    shuffle: String,
    repeat: String,
    mute: String,
}

impl Default for Bindings {
    fn default() -> Self {
        let combo = |key: &str| format!("shift+alt+{key}");
        Self {
            play_pause: combo("KeyP"),
            next: combo("KeyN"),
            prev: combo("KeyB"),
            volume_up: combo("Equal"),
            volume_down: combo("Minus"),

            recognize: String::new(),
            mini_player: String::new(),
            mini_pill: combo("KeyM"),
            shuffle: String::new(),
            repeat: String::new(),
            mute: String::new(),
        }
    }
}

impl Bindings {
    pub fn get(&self, cmd: Cmd) -> &str {
        match cmd {
            Cmd::TogglePlay => &self.play_pause,
            Cmd::Next => &self.next,
            Cmd::Prev => &self.prev,
            Cmd::VolumeUp => &self.volume_up,
            Cmd::VolumeDown => &self.volume_down,
            Cmd::Recognize => &self.recognize,
            Cmd::MiniPlayer => &self.mini_player,
            Cmd::MiniPill => &self.mini_pill,
            Cmd::Shuffle => &self.shuffle,
            Cmd::Repeat => &self.repeat,
            Cmd::Mute => &self.mute,
        }
    }

    pub fn set(&mut self, cmd: Cmd, combo: String) {
        let slot = match cmd {
            Cmd::TogglePlay => &mut self.play_pause,
            Cmd::Next => &mut self.next,
            Cmd::Prev => &mut self.prev,
            Cmd::VolumeUp => &mut self.volume_up,
            Cmd::VolumeDown => &mut self.volume_down,
            Cmd::Recognize => &mut self.recognize,
            Cmd::MiniPlayer => &mut self.mini_player,
            Cmd::MiniPill => &mut self.mini_pill,
            Cmd::Shuffle => &mut self.shuffle,
            Cmd::Repeat => &mut self.repeat,
            Cmd::Mute => &mut self.mute,
        };
        *slot = combo;
    }

    pub fn used_by(&self, hotkey: HotKey, except: Cmd) -> Option<Cmd> {
        Cmd::ALL.into_iter().find(|c| {
            *c != except
                && self
                    .get(*c)
                    .parse::<HotKey>()
                    .is_ok_and(|h| h.id() == hotkey.id())
        })
    }

    pub fn load(dir: &Path) -> Self {
        let path = dir.join(FILE);
        let Ok(text) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let mut bindings: Self = serde_json::from_str(&text).unwrap_or_else(|e| {
            log::warn!("ignoring unreadable {}: {e}", path.display());
            Self::default()
        });
        if matches!(
            bindings.mini_pill.as_str(),
            "control+KeyP" | "control+alt+KeyP"
        ) {
            bindings.mini_pill = Self::default().mini_pill;
        }
        bindings
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        fs::create_dir_all(dir)?;
        let path = dir.join(FILE);
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;

        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, text)?;
        fs::rename(&tmp, &path)
    }
}

pub fn safe_to_grab(mods: Modifiers) -> bool {
    mods.intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::META)
}

pub fn keycaps(combo: &str) -> Vec<String> {
    if combo.is_empty() {
        return Vec::new();
    }
    let Ok(hotkey) = combo.parse::<HotKey>() else {
        return vec![combo.to_owned()];
    };
    let mac = false;
    let meta = if mac { "Cmd" } else { "Win" };
    let mods = [
        (Modifiers::CONTROL, "Ctrl"),
        (Modifiers::ALT, if mac { "Option" } else { "Alt" }),
        (Modifiers::SHIFT, "Shift"),
        (Modifiers::META, meta),
    ];
    let mut caps: Vec<String> = mods
        .iter()
        .filter(|(m, _)| hotkey.mods.contains(*m))
        .map(|(_, name)| (*name).to_owned())
        .collect();
    caps.push(key_name(hotkey.key));
    caps
}

fn key_name(key: Code) -> String {
    let symbol = match key {
        Code::Equal => "=",
        Code::Minus => "-",
        Code::Comma => ",",
        Code::Period => ".",
        Code::Semicolon => ";",
        Code::Slash => "/",
        Code::Backslash => "\\",
        Code::BracketLeft => "[",
        Code::BracketRight => "]",
        Code::Backquote => "`",
        Code::ArrowUp => "↑",
        Code::ArrowDown => "↓",
        Code::ArrowLeft => "←",
        Code::ArrowRight => "→",
        _ => "",
    };
    if !symbol.is_empty() {
        return symbol.to_owned();
    }
    let name = key.to_string();
    name.strip_prefix("Key")
        .or_else(|| name.strip_prefix("Digit"))
        .unwrap_or(&name)
        .to_owned()
}

pub struct GlobalHotkeys {
    manager: GlobalHotKeyManager,
    events: Receiver<GlobalHotKeyEvent>,
    bound: Vec<(HotKey, Cmd)>,
    failed: Vec<Cmd>,
}

impl GlobalHotkeys {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Result<Self, global_hotkey::Error> {
        let manager = GlobalHotKeyManager::new()?;
        let (tx, events) = unbounded();
        GlobalHotKeyEvent::set_event_handler(Some(move |event| {
            let _ = tx.send(event);
            wake();
        }));
        Ok(Self {
            manager,
            events,
            bound: Vec::new(),
            failed: Vec::new(),
        })
    }

    pub fn register(&mut self, bindings: &Bindings) {
        self.unregister_all();
        for cmd in Cmd::ALL {
            let combo = bindings.get(cmd);

            if combo.is_empty() {
                continue;
            }
            let result = combo
                .parse::<HotKey>()
                .map_err(|e| e.to_string())
                .and_then(|hotkey| {
                    self.manager
                        .register(hotkey)
                        .map(|()| hotkey)
                        .map_err(|e| e.to_string())
                });
            match result {
                Ok(hotkey) => self.bound.push((hotkey, cmd)),
                Err(e) => {
                    log::warn!("could not register {combo} for {}: {e}", cmd.label());
                    self.failed.push(cmd);
                }
            }
        }
    }

    pub fn unregister_all(&mut self) {
        for (hotkey, _) in self.bound.drain(..) {
            if let Err(e) = self.manager.unregister(hotkey) {
                log::warn!("could not unregister {hotkey}: {e}");
            }
        }
        self.failed.clear();
        while self.events.try_recv().is_ok() {}
    }

    pub fn failed(&self, cmd: Cmd) -> bool {
        self.failed.contains(&cmd)
    }

    pub fn pressed(&self) -> Vec<Cmd> {
        self.events
            .try_iter()
            .filter(|e| e.state == HotKeyState::Pressed)
            .filter_map(|e| {
                self.bound
                    .iter()
                    .find(|(h, _)| h.id() == e.id)
                    .map(|(_, cmd)| *cmd)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
