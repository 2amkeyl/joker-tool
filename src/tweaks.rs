use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use egui::{Color32, RichText, Sense, Ui};

use crate::platform::tweaks as system;
use crate::theme;
use crate::ui::widgets;

const ADVANCED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const CONTENT: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";

struct Value(&'static str, &'static str, u32, u32);

const TWEAKS: &[(&str, &[Value])] = &[
    (
        "Tắt ID quảng cáo",
        &[Value(
            r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo",
            "Enabled",
            0,
            1,
        )],
    ),
    (
        "Tắt gợi ý trong Start",
        &[
            Value(CONTENT, "SystemPaneSuggestionsEnabled", 0, 1),
            Value(CONTENT, "SubscribedContent-338388Enabled", 0, 1),
        ],
    ),
    (
        "Tắt mẹo và gợi ý của Windows",
        &[Value(CONTENT, "SubscribedContent-338389Enabled", 0, 1)],
    ),
    (
        "Tắt đề xuất trong Cài đặt",
        &[
            Value(CONTENT, "SubscribedContent-338393Enabled", 0, 1),
            Value(CONTENT, "SubscribedContent-353694Enabled", 0, 1),
            Value(CONTENT, "SubscribedContent-353696Enabled", 0, 1),
        ],
    ),
    (
        "Tắt trải nghiệm cá nhân hoá từ dữ liệu chẩn đoán",
        &[Value(
            r"Software\Microsoft\Windows\CurrentVersion\Privacy",
            "TailoredExperiencesWithDiagnosticDataEnabled",
            0,
            1,
        )],
    ),
    (
        "Tắt theo dõi ứng dụng đã mở",
        &[Value(ADVANCED, "Start_TrackProgs", 0, 1)],
    ),
    (
        "Tắt tìm kiếm Bing trong Start",
        &[Value(
            r"Software\Microsoft\Windows\CurrentVersion\Search",
            "BingSearchEnabled",
            0,
            1,
        )],
    ),
    (
        "Tắt quay nền của Game Bar",
        &[Value(r"System\GameConfigStore", "GameDVR_Enabled", 0, 1)],
    ),
    (
        "Bật End Task khi bấm chuột phải",
        &[Value(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings",
            "TaskbarEndTask",
            1,
            0,
        )],
    ),
];

const ADVANCED_TWEAKS: &[(&str, &[Value])] = &[
    (
        "Tắt ứng dụng chạy nền",
        &[Value(
            r"Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications",
            "GlobalUserDisabled",
            1,
            0,
        )],
    ),
    (
        "Hiệu ứng: ưu tiên hiệu năng",
        &[Value(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\VisualEffects",
            "VisualFXSetting",
            2,
            0,
        )],
    ),
];

const PREFERENCES: &[(&str, &[Value])] = &[
    (
        "Giao diện tối",
        &[
            Value(PERSONALIZE, "AppsUseLightTheme", 0, 1),
            Value(PERSONALIZE, "SystemUsesLightTheme", 0, 1),
        ],
    ),
    ("Hiện đuôi file", &[Value(ADVANCED, "HideFileExt", 0, 1)]),
    ("Hiện file ẩn", &[Value(ADVANCED, "Hidden", 1, 2)]),
    ("Taskbar canh trái", &[Value(ADVANCED, "TaskbarAl", 0, 1)]),
    (
        "Ẩn nút Task View",
        &[Value(ADVANCED, "ShowTaskViewButton", 0, 1)],
    ),
    (
        "Ẩn ô tìm kiếm trên taskbar",
        &[Value(
            r"Software\Microsoft\Windows\CurrentVersion\Search",
            "SearchboxTaskbarMode",
            0,
            1,
        )],
    ),
    (
        "Hiện giây trên đồng hồ",
        &[Value(ADVANCED, "ShowSecondsInSystemClock", 1, 0)],
    ),
];

type Backup = BTreeMap<String, Option<u32>>;

pub struct State {
    backup: PathBuf,
    status: String,
    query: String,
    tweaks: BTreeSet<usize>,
}

impl State {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            backup: data_dir.join("tweaks-backup.json"),
            status: String::new(),
            query: String::new(),
            tweaks: BTreeSet::new(),
        }
    }

    fn set(&self, values: &[Value], on: bool) -> std::io::Result<()> {
        let mut backup: Backup = match std::fs::read(&self.backup) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Backup::new(),
            Err(error) => return Err(error),
        };
        let mut writes = Vec::new();
        for &Value(key, name, tweaked, default) in values {
            let id = format!(r"{key}\{name}");
            let target = if on {
                let current = system::read(key, name);
                if current != Some(tweaked) {
                    backup.insert(id, current);
                }
                Some(tweaked)
            } else {
                match backup.get(&id).copied() {
                    Some(previous) if previous != Some(tweaked) => previous,
                    _ => Some(default),
                }
            };
            writes.push((key, name, target));
        }
        std::fs::write(&self.backup, serde_json::to_vec_pretty(&backup)?)?;
        for (key, name, target) in writes {
            system::write(key, name, target)?;
        }
        Ok(())
    }
}

pub fn page(state: &mut State, ui: &mut Ui) {
    let available = ui.available_width();
    let width = available.min(1040.0);
    ui.horizontal_top(|ui| {
        ui.add_space((available - width) * 0.5);
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.heading("Tweaks");
            if !state.status.is_empty() {
                ui.label(&state.status);
            }
            ui.add_space(12.0);
            tweaks_tab(state, ui);
            ui.add_space(20.0);
        });
    });
}

fn is_on(values: &[Value]) -> bool {
    values
        .iter()
        .all(|&Value(key, name, tweaked, _)| system::read(key, name) == Some(tweaked))
}

fn all_tweaks() -> impl Iterator<Item = &'static (&'static str, &'static [Value])> {
    TWEAKS.iter().chain(ADVANCED_TWEAKS)
}

fn tweaks_tab(state: &mut State, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        let search = egui::TextEdit::singleline(&mut state.query)
            .hint_text("Tìm mục…")
            .align(egui::Align2::LEFT_CENTER);
        ui.add_sized([240.0, 38.0], search);
        let count = state.tweaks.len();
        ui.add_enabled_ui(count > 0, |ui| {
            if widgets::pill(ui, &format!("Chạy tweak ({count})"), None, true).clicked() {
                run(state, true);
            }
            if widgets::pill(ui, "Hoàn tác", None, false).clicked() {
                run(state, false);
            }
        });
    });
    ui.add_space(8.0);
    ui.label(RichText::new("Chọn nhanh").color(theme::text_dim()));
    ui.horizontal_wrapped(|ui| {
        let count = TWEAKS.len() + ADVANCED_TWEAKS.len();
        for (label, range) in [
            ("Tiêu chuẩn", 0..TWEAKS.len()),
            ("Tối thiểu", 0..4),
            ("Nâng cao", 0..count),
            ("Bỏ chọn", 0..0),
        ] {
            if ui
                .add_sized([150.0, 28.0], egui::Button::new(label))
                .clicked()
            {
                state.tweaks = range.collect();
            }
        }
        if ui
            .add_sized([150.0, 28.0], egui::Button::new("Mục đang bật"))
            .clicked()
        {
            state.tweaks = all_tweaks()
                .enumerate()
                .filter(|(_, (_, values))| is_on(values))
                .map(|(index, _)| index)
                .collect();
        }
    });
    ui.add_space(8.0);
    let columns = if ui.available_width() > 760.0 { 2 } else { 1 };
    ui.columns(columns, |cols| {
        card(&mut cols[0], "Tinh chỉnh cơ bản", |ui| {
            checklist(state, ui, 0, TWEAKS);
            ui.add_space(10.0);
            ui.label(RichText::new("Nâng cao, cẩn thận").strong());
            checklist(state, ui, TWEAKS.len(), ADVANCED_TWEAKS);
        });
        card(
            &mut cols[columns - 1],
            "Tuỳ chỉnh (áp dụng ngay)",
            |ui| {
                for &(title, values) in PREFERENCES {
                    if !matches(&state.query, title) {
                        continue;
                    }
                    let on = is_on(values);
                    if switch(ui, on, title) {
                        state.status = match state.set(values, !on) {
                            Ok(()) => format!("Đã cập nhật: {title}"),
                            Err(error) => format!("Không đổi được {title}: {error}"),
                        };
                    }
                }
            },
        );
    });
    ui.add_space(8.0);
    card(ui, "Lưu ý", |ui| {
        ui.label(
            "Nếu không chắc, chỉ dùng Tiêu chuẩn. \
             Một số mục cần khởi động lại mới có hiệu lực.",
        );
    });
}

fn checklist(state: &mut State, ui: &mut Ui, first: usize, list: &[(&str, &[Value])]) {
    for (offset, &(title, values)) in list.iter().enumerate() {
        if !matches(&state.query, title) {
            continue;
        }
        let index = first + offset;
        ui.horizontal(|ui| {
            let mut selected = state.tweaks.contains(&index);
            if ui
                .checkbox(&mut selected, title)
                .on_hover_text(hint(title))
                .changed()
            {
                if selected {
                    state.tweaks.insert(index);
                } else {
                    state.tweaks.remove(&index);
                }
            }
            if is_on(values) {
                ui.label(
                    RichText::new("đang bật")
                        .size(11.0)
                        .color(theme::text_dim()),
                );
            }
        });
    }
}

fn matches(query: &str, title: &str) -> bool {
    title.to_lowercase().contains(&query.trim().to_lowercase())
}

fn hint(title: &str) -> &'static str {
    match title {
        "Tắt ID quảng cáo" => "Ứng dụng không dùng ID để cá nhân hoá quảng cáo.",
        "Tắt gợi ý trong Start" => "Bớt ứng dụng được gợi ý trong menu Start.",
        "Tắt mẹo và gợi ý của Windows" => "Không hiện mẹo sử dụng dạng thông báo.",
        "Tắt đề xuất trong Cài đặt" => "Ẩn nội dung đề xuất trong app Cài đặt.",
        "Tắt trải nghiệm cá nhân hoá từ dữ liệu chẩn đoán" => {
            "Không dùng dữ liệu chẩn đoán để gợi ý riêng cho bạn."
        }
        "Tắt theo dõi ứng dụng đã mở" => "Start không ghi lại ứng dụng bạn hay mở.",
        "Tắt tìm kiếm Bing trong Start" => "Tìm trong Start bớt kết quả từ web.",
        "Tắt quay nền của Game Bar" => "Không ghi hình ngầm khi chơi game.",
        "Bật End Task khi bấm chuột phải" => {
            "Thêm End Task vào menu chuột phải trên taskbar."
        }
        "Tắt ứng dụng chạy nền" => "Có thể làm chậm thông báo của ứng dụng Store.",
        "Hiệu ứng: ưu tiên hiệu năng" => "Giảm hiệu ứng hình ảnh của Windows.",
        _ => "",
    }
}

fn switch(ui: &mut Ui, on: bool, label: &str) -> bool {
    ui.horizontal(|ui| {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(34.0, 18.0), Sense::click());
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
        let fill = if on {
            Color32::from_rgb(74, 141, 248)
        } else {
            theme::glass(0.15)
        };
        ui.painter().rect_filled(rect, 9.0, fill);
        let x = if on {
            rect.right() - 9.0
        } else {
            rect.left() + 9.0
        };
        ui.painter()
            .circle_filled(egui::pos2(x, rect.center().y), 6.0, Color32::WHITE);
        ui.label(label);
        response.clicked()
    })
    .inner
}

fn run(state: &mut State, on: bool) {
    let mut done = 0;
    for (index, &(title, values)) in all_tweaks().enumerate() {
        if !state.tweaks.contains(&index) {
            continue;
        }
        if let Err(error) = state.set(values, on) {
            state.status = format!("Không đổi được {title}: {error}");
            return;
        }
        done += 1;
    }
    let action = if on { "áp dụng" } else { "hoàn tác" };
    state.status = format!("Đã {action} {done} mục.");
}

fn card(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(theme::glass(0.04))
        .corner_radius(12.0)
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).strong());
            ui.add_space(8.0);
            add(ui);
        });
}
