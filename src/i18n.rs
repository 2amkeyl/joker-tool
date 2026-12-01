use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::LazyLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Vi,
    En,
}

impl Lang {
    pub fn from_code(code: &str) -> Self {
        if code.eq_ignore_ascii_case("en") { Lang::En } else { Lang::Vi }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::Vi => "vi",
            Lang::En => "en",
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set_lang(l: Lang) {
    CURRENT.store(if l == Lang::En { 1 } else { 0 }, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    if CURRENT.load(Ordering::Relaxed) == 1 { Lang::En } else { Lang::Vi }
}

static TABLE: LazyLock<HashMap<&'static str, (&'static str, &'static str)>> =
    LazyLock::new(|| ENTRIES.iter().map(|(k, vi, en)| (*k, (*vi, *en))).collect());

pub fn t(key: &'static str) -> &'static str {
    match TABLE.get(key) {
        Some((vi, en)) => if lang() == Lang::En { en } else { vi },
        None => key,
    }
}

pub fn tf(key: &'static str, args: &[&str]) -> String {
    let mut out = t(key).to_string();
    for (i, a) in args.iter().enumerate() {
        out = out.replace(&format!("{{{}}}", i), a);
    }
    out
}

const ENTRIES: &[(&str, &str, &str)] = &[
    ("activity.badge", "Đang buff badge", "Buffing badge"),
    ("activity.hype", "Đang đổi HypeSquad", "Switching HypeSquad"),
    ("activity.quest", "Đang cày quest", "Running quests"),
    ("badge.adv_sub", "Chỉ cần khi muốn dùng fingerprint riêng.", "Only needed if you want a custom fingerprint."),
    ("badge.adv_title", "Nâng cao: Fingerprint", "Advanced: Fingerprint"),
    ("badge.chip_games", "SỐ GAME", "GAMES"),
    ("badge.chip_hours", "TỔNG GIỜ", "TOTAL HOURS"),
    ("badge.chip_per", "MỖI GAME", "PER GAME"),
    ("badge.cookie_hint", "Dán cookie Discord vào đây", "Paste the Discord cookie here"),
    ("badge.done", "Hoàn tất {0}/{1} game", "Finished {0}/{1} games"),
    ("badge.fail", "Buff badge lỗi: {0}", "Badge boost failed: {0}"),
    ("badge.fix_fp", "Hãy sửa fingerprint trong mục Nâng cao trước.", "Fix the fingerprint in the Advanced section first."),
    ("badge.fp_bad", "Fingerprint không đúng định dạng.", "Fingerprint format is invalid."),
    ("badge.fp_busy", "Đang tạo...", "Generating..."),
    ("badge.fp_drop", "Mẹo: kéo thả file .exe của game vào cửa sổ để tạo nhanh.", "Tip: drag a game's .exe into the window to generate quickly."),
    ("badge.fp_pick", "Chọn file .exe", "Choose .exe"),
    ("badge.fp_tip", "Chọn file .exe của game để tự sinh fingerprint (cần đăng nhập)", "Pick a game's .exe to generate a fingerprint (login required)"),
    ("badge.games", "{0} game", "{0} games"),
    ("badge.games_sub", "Số game khác nhau cần chơi.", "How many different games to play."),
    ("badge.games_title", "Số game", "Game variety"),
    ("badge.hours", "{0} giờ", "{0} hours"),
    ("badge.optional", "Không bắt buộc", "Optional"),
    ("badge.progress", "{0}/{1} game  ·  lỗi: {2}", "{0}/{1} games  ·  errors: {2}"),
    ("badge.starting", "Đang khởi động...", "Starting..."),
    ("badge.subtitle", "Chọn mốc giờ chơi và số game để mở khoá huy hiệu Discord.", "Pick play-time and game-variety tiers to unlock Discord badges."),
    ("badge.tier", "Mốc {0}", "Tier {0}"),
    ("badge.time_sub", "Tổng số giờ chơi game bạn muốn đạt.", "Total play time you want to reach."),
    ("badge.time_title", "Giờ chơi", "Play time"),
    ("close.body", "Đang có tác vụ chạy. Thoát bây giờ sẽ dừng toàn bộ tiến trình.", "A task is still running. Quitting now will stop everything."),
    ("close.leave", "Thoát", "Quit"),
    ("close.stay", "Ở lại", "Stay"),
    ("close.title", "Thoát Joker Tool?", "Quit Joker Tool?"),
    ("common.back", "Quay lại", "Back"),
    ("common.error", "Lỗi", "Errors"),
    ("common.next", "Tiếp", "Next"),
    ("common.start", "BẮT ĐẦU", "START"),
    ("common.stop", "DỪNG", "STOP"),
    ("drop.sub", "Joker Tool sẽ tạo fingerprint từ file này", "Joker Tool will generate a fingerprint from this file"),
    ("drop.title", "Thả file .exe của game vào đây", "Drop a game's .exe here"),
    ("fp.cancelled", "Đã huỷ chọn file.", "File selection cancelled."),
    ("fp.dialog_title", "Chọn file .exe của game", "Choose a game's .exe"),
    ("fp.login_first", "Hãy đăng nhập trước khi tạo fingerprint", "Log in before generating a fingerprint"),
    ("fp.only_exe", "Chỉ nhận file .exe của game", "Only a game's .exe is accepted"),
    ("fp.runtime_err", "Lỗi tạo runtime.", "Failed to create runtime."),
    ("fp.stop_badge_first", "Hãy dừng buff badge trước", "Stop the badge boost first"),
    ("fp.unknown_game", "File '{0}' không khớp với game nào Discord hỗ trợ. Hãy chọn file exe của game (VD: cs2.exe)!", "File '{0}' doesn't match any game Discord supports. Choose a game's exe (e.g. cs2.exe)!"),
    ("hint.login_first", "Đăng nhập bằng token ở thanh phía trên để bắt đầu.", "Log in with a token in the top bar to get started."),
    ("hype.balance", "Balance", "Balance"),
    ("hype.bravery", "Bravery", "Bravery"),
    ("hype.brilliance", "Brilliance", "Brilliance"),
    ("hype.bravery_desc", "Đề cao lòng can đảm và tinh thần dám thử thách.", "For people who value courage and adventure."),
    ("hype.brilliance_desc", "Đề cao trí tò mò và sự sáng tạo.", "For curious and creative minds."),
    ("hype.balance_desc", "Đề cao sự hài hòa và cân bằng.", "For people who value harmony and balance."),
    ("hype.pick_title", "Chọn nhà HypeSquad", "Choose your HypeSquad house"),
    ("hype.pick_hint", "Chọn một thẻ bên dưới, sau đó nhấn Áp dụng.", "Select a card below, then apply your choice."),
    ("hype.selected", "ĐANG CHỌN", "SELECTED"),
    ("hype.btn_apply", "ÁP DỤNG", "APPLY"),
    ("hype.btn_leave", "GỠ HYPESQUAD", "LEAVE HYPESQUAD"),
    ("hype.leave", "Gỡ HypeSquad", "Leave HypeSquad"),
    ("hype.leave_sub", "Rời khỏi nhà hiện tại", "Leave your current house"),
    ("hype.subtitle", "Đổi nhà HypeSquad để nhận huy hiệu.", "Switch HypeSquad house to earn its badge."),
    ("hype.working", "ĐANG XỬ LÝ...", "WORKING..."),
    ("log.all", "Tất cả {0}", "All {0}"),
    ("log.autoscroll", "Tự cuộn", "Auto-scroll"),
    ("log.clear", "Xoá", "Clear"),
    ("log.collapse", "Thu gọn", "Collapse"),
    ("log.copy", "Sao chép", "Copy"),
    ("log.empty", "Chưa có hoạt động nào.", "No activity yet."),
    ("log.errors", "Lỗi {0}", "Errors {0}"),
    ("log.errors_short", "{0} lỗi", "{0} errors"),
    ("log.expand", "Mở rộng", "Expand"),
    ("log.fp_ok", "Đã tạo fingerprint từ file game", "Generated a fingerprint from the game file"),
    ("log.login_ok", "Đăng nhập thành công: {0}", "Logged in: {0}"),
    ("log.no_errors", "Không có lỗi nào.", "No errors."),
    ("log.scan_ok", "Quét xong: {0} quest, {1} quest có thể chạy", "Scan done: {0} quests, {1} runnable"),
    ("log.title", "NHẬT KÝ", "LOG"),
    ("log.update_available", "Có bản mới {0}", "New version available: {0}"),
    ("log.update_check_fail", "Không kiểm tra được cập nhật: {0}", "Couldn't check for updates: {0}"),
    ("log.update_done", "Cập nhật xong, đang khởi động lại...", "Update installed, restarting..."),
    ("log.update_downloading", "Đang tải bản {0}...", "Downloading version {0}..."),
    ("log.update_fail", "Cập nhật thất bại: {0}", "Update failed: {0}"),
    ("login.button", "Đăng nhập", "Log in"),
    ("login.checking", "Đang kiểm tra token...", "Checking token..."),
    ("login.hint", "Dán token Discord rồi nhấn Enter...", "Paste your Discord token and press Enter..."),
    ("login.remember", "Ghi nhớ", "Remember"),
    ("login.show", "Hiện", "Show"),
    ("notify.badge_done", "Buff badge xong: {0}/{1} game", "Badge boost done: {0}/{1} games"),
    ("notify.badge_fail", "Buff badge gặp lỗi, mở app để xem chi tiết", "Badge boost hit an error, open the app for details"),
    ("notify.hype_done", "Đã đổi HypeSquad thành công", "HypeSquad changed successfully"),
    ("notify.quest_done", "Cày quest xong: {0} thành công, {1} lỗi", "Quests finished: {0} done, {1} failed"),
    ("onb.language", "Ngôn ngữ", "Language"),
    ("onb.login_1", "Dán User Token vào ô ở thanh trên rồi nhấn Enter để đăng nhập.", "Paste your User Token in the top bar and press Enter to log in."),
    ("onb.login_2", "Tick \"Ghi nhớ\" nếu muốn tự đăng nhập lần sau. Token chỉ được lưu trên máy bạn.", "Tick \"Remember\" to log in automatically next time. The token is stored only on your computer."),
    ("onb.login_3", "Token chỉ được gửi tới discord.com. Mỗi lần ứng dụng chỉ đăng nhập một tài khoản.", "The token is only sent to discord.com. The app signs in to one account at a time."),
    ("onb.login_title", "Đăng nhập", "Logging in"),
    ("onb.risk_ack", "Tôi hiểu rủi ro và tự chịu trách nhiệm", "I understand the risks and accept responsibility"),
    ("onb.risk_body", "Dùng token để tự động hoá tài khoản vi phạm Điều khoản dịch vụ của Discord và có thể khiến tài khoản bị khoá. Hãy dùng tài khoản phụ, không chia sẻ token cho ai. Dự án không liên kết với Discord.", "Automating an account with a token violates Discord's Terms of Service and can get the account banned. Use an alternate account and never share your token. This project is not affiliated with Discord."),
    ("onb.risk_title", "Lưu ý quan trọng", "Important notice"),
    ("onb.start", "Bắt đầu", "Get started"),
    ("onb.step", "Bước {0}/{1}", "Step {0}/{1}"),
    ("onb.welcome_body", "Joker Tool giúp bạn quản lý Quest, Badge, HypeSquad và xem thống kê.", "Joker Tool helps manage Quests, Badges, HypeSquad and view statistics."),
    ("onb.welcome_title", "Chào mừng đến Joker Tool", "Welcome to Joker Tool"),
    ("quest.chip_done", "HOÀN THÀNH", "COMPLETED"),
    ("quest.chip_fail", "LỖI", "FAILED"),
    ("quest.empty_body", "Bấm QUÉT QUEST để xem danh sách trước khi chạy.", "Press SCAN QUESTS to preview the list before running."),
    ("quest.empty_title", "Chưa có tiến trình nào", "Nothing running yet"),
    ("quest.found", "Tìm thấy {0} quest", "Found {0} quests"),
    ("quest.none_body", "Hiện chưa có quest nào cho tài khoản này.", "There are no quests for this account right now."),
    ("quest.none_title", "Không có quest", "No quests"),
    ("quest.remaining", "Còn khoảng {0}", "About {0} left"),
    ("quest.rescan", "Quét lại", "Rescan"),
    ("quest.results", "Kết quả phiên này", "This session"),
    ("quest.run_all", "Chạy nhanh tất cả, bỏ qua xem trước", "Run everything now, skip the preview"),
    ("quest.scan", "QUÉT QUEST", "SCAN QUESTS"),
    ("quest.scan_err", "Không quét được quest: {0}", "Couldn't scan quests: {0}"),
    ("quest.scan_network", "lỗi kết nối mạng", "network error"),
    ("quest.scanning", "ĐANG QUÉT...", "SCANNING..."),
    ("quest.scanning_list", "Đang lấy danh sách quest...", "Fetching your quests..."),
    ("quest.scanning_run", "Đang quét danh sách quest...", "Scanning the quest list..."),
    ("quest.select_all", "Chọn hết", "Select all"),
    ("quest.select_none", "Bỏ chọn", "Select none"),
    ("quest.start_n", "BẮT ĐẦU · {0} quest", "START · {0} quests"),
    ("quest.subtitle", "Quét, chọn và hoàn thành quest Discord của bạn.", "Scan, pick and complete your Discord quests."),
    ("settings.app", "Ứng dụng", "Application"),
    ("settings.data_folder", "Thư mục dữ liệu", "Data folder"),
    ("settings.data_folder_sub", "Cấu hình, nhật ký và thống kê lưu trên máy", "Config, logs and statistics are stored locally"),
    ("settings.general", "Chung", "General"),
    ("settings.github", "Trang GitHub", "GitHub page"),
    ("settings.guide", "Hướng dẫn chào mừng", "Welcome guide"),
    ("settings.guide_btn", "Xem lại", "Show again"),
    ("settings.guide_sub", "Mở lại phần giới thiệu ban đầu", "Reopen the first-run introduction"),
    ("settings.kofi", "Ủng hộ trên Ko-fi", "Support on Ko-fi"),
    ("settings.language", "Ngôn ngữ", "Language"),
    ("settings.note", "Lưu ý", "Notice"),
    ("settings.note_body", "Dùng token để tự động hoá tài khoản vi phạm Điều khoản dịch vụ của Discord và có thể bị khoá. Hãy dùng tài khoản phụ và không chia sẻ token cho ai.", "Automating an account with a token violates Discord's Terms of Service and may get it banned. Use an alternate account and never share your token."),
    ("settings.notify", "Thông báo Windows", "Windows notifications"),
    ("settings.notify_sub", "Báo khi tác vụ xong lúc cửa sổ không được mở", "Notify when a task finishes while the window isn't focused"),
    ("settings.open_folder", "Mở thư mục", "Open folder"),
    ("settings.sc_drop", "Tạo fingerprint từ file game", "Generate a fingerprint from a game file"),
    ("settings.sc_drop_key", "Kéo thả .exe", "Drop .exe"),
    ("settings.sc_enter", "Đăng nhập khi đang nhập token", "Log in while typing a token"),
    ("settings.sc_tabs", "Chuyển giữa các tab", "Switch tabs"),
    ("settings.shortcuts", "Phím tắt", "Shortcuts"),
    ("settings.subtitle", "Giao diện, ngôn ngữ và thông tin ứng dụng.", "Appearance, language and app information."),
    ("settings.support", "Ủng hộ và liên kết", "Support and links"),
    ("settings.support_sub", "Joker Tool miễn phí. Nếu thấy hữu ích, bạn có thể mời mình một ly cà phê.", "Joker Tool is free. If it helps you, consider buying me a coffee."),
    ("settings.update_available", "Đã có bản mới", "A new version is available"),
    ("settings.update_hint", "Bấm để kiểm tra bản mới", "Click to check for a new version"),
    ("settings.uptodate", "Bạn đang dùng bản mới nhất", "You're on the latest version"),
    ("settings.version", "Phiên bản v{0}", "Version v{0}"),
    ("settings.version_beta", "Phiên bản v{0} (thử nghiệm)", "Version v{0} (beta)"),
    ("stats.chip_games", "GAME ĐÃ BUFF", "GAMES BOOSTED"),
    ("stats.chip_quests", "QUEST XONG", "QUESTS DONE"),
    ("stats.chip_time", "TỔNG THỜI GIAN", "TOTAL TIME"),
    ("stats.clear", "Xoá thống kê", "Clear statistics"),
    ("stats.clear_confirm", "Bấm lần nữa để xác nhận xoá", "Click again to confirm"),
    ("stats.cleared", "Đã xoá thống kê", "Statistics cleared"),
    ("tab.badge", "Buff Badge", "Badge Boost"),
    ("tab.hype", "HypeSquad", "HypeSquad"),
    ("tab.quest", "Cày Quest", "Quests"),
    ("tab.settings", "Cài đặt", "Settings"),
    ("task.other", "Nhiệm vụ", "Task"),
    ("task.play_activity", "Chơi Activity", "Play an Activity"),
    ("task.play_desktop", "Chơi game trên máy tính", "Play a game on desktop"),
    ("task.stream_desktop", "Stream game", "Stream a game"),
    ("task.watch_video", "Xem video", "Watch a video"),
    ("task.watch_video_mobile", "Xem video (di động)", "Watch a video (mobile)"),
    ("toast.fp_ok", "Đã tạo fingerprint", "Fingerprint generated"),
    ("toast.hello", "Xin chào, {0}", "Hello, {0}"),
    ("toast.log_copied", "Đã sao chép nhật ký", "Log copied"),
    ("toast.logged_out", "Đã đăng xuất và xoá thông tin đăng nhập đã lưu", "Logged out and cleared saved sign-in data"),
    ("toast.quest_all_ok", "Hoàn thành {0} quest", "Completed {0} quests"),
    ("toast.quest_mixed", "Xong: {0} thành công, {1} lỗi", "Finished: {0} done, {1} failed"),
    ("toast.save_fail", "Không lưu được cấu hình", "Couldn't save settings"),
    ("toast.stop_first", "Hãy dừng tác vụ đang chạy trước", "Stop the running task first"),
    ("toast.update_available", "Có bản mới {0} — bấm \"Cập nhật ngay\"", "New version {0} — click \"Update now\""),
    ("toast.update_check_fail", "Không kiểm tra được cập nhật", "Couldn't check for updates"),
    ("toast.update_fail", "Cập nhật thất bại, xem nhật ký", "Update failed, see the log"),
    ("toast.uptodate", "Bạn đang dùng bản mới nhất", "You're on the latest version"),
    ("update.check", "Kiểm tra cập nhật", "Check for updates"),
    ("update.checking", "Đang kiểm tra cập nhật...", "Checking for updates..."),
    ("update.installing", "Đang cập nhật...", "Updating..."),
    ("update.new", "Có bản mới", "Update available"),
    ("update.now", "Cập nhật ngay", "Update now"),
    ("update.stop_first", "Hãy dừng tác vụ đang chạy trước khi cập nhật", "Stop the running task before updating"),
    ("update.using", "{0}  (đang dùng v{1})", "{0}  (you have v{1})"),
    ("accent.amber", "Cam hổ phách", "Amber"),
    ("accent.auto", "Tự động theo tab", "Auto (per tab)"),
    ("accent.blue", "Xanh dương", "Blue"),
    ("accent.pink", "Hồng", "Pink"),
    ("accent.purple", "Tím", "Purple"),
    ("accent.red", "Đỏ Joker", "Joker red"),
    ("accent.teal", "Xanh ngọc", "Teal"),
    ("log.new_quests", "Có {0} quest mới: {1}", "{0} new quest(s): {1}"),
    ("notify.new_quests", "Có {0} quest mới: {1}", "{0} new quest(s): {1}"),
    ("pal.accent", "Màu chủ đạo: {0}", "Accent color: {0}"),
    ("pal.dark", "Chuyển sang giao diện tối", "Switch to dark theme"),
    ("pal.diag", "Sao chép thông tin chẩn đoán", "Copy diagnostics"),
    ("pal.footer", "Phím lên/xuống để chọn  ·  Enter chạy  ·  Esc đóng", "Up/Down to select  ·  Enter run  ·  Esc close"),
    ("pal.go_tab", "Đi tới {0}", "Go to {0}"),
    ("pal.hint", "Gõ lệnh, ví dụ: quet, sang, english...", "Type a command, e.g. scan, light, tieng viet..."),
    ("pal.lang_en", "Đổi ngôn ngữ sang English", "Switch language to English"),
    ("pal.lang_vi", "Đổi ngôn ngữ sang Tiếng Việt", "Switch language to Tiếng Việt"),
    ("pal.light", "Chuyển sang giao diện sáng", "Switch to light theme"),
    ("pal.none", "Không có lệnh phù hợp.", "No matching command."),
    ("pal.scan", "Quét quest", "Scan quests"),
    ("pal.stop", "Dừng tác vụ đang chạy", "Stop running task"),
    ("rate.sub", "Discord đang giới hạn tốc độ. App tự chờ rồi chạy tiếp, bạn không cần làm gì.", "Discord is rate limiting requests. The app waits and resumes automatically."),
    ("rate.waiting", "Đang chờ giới hạn tốc độ · còn {0}", "Waiting for rate limit · {0} left"),
    ("settings.accent", "Màu chủ đạo", "Accent color"),
    ("settings.appearance", "Giao diện", "Appearance"),
    ("settings.diag", "Thông tin chẩn đoán", "Diagnostics"),
    ("settings.diag_btn", "Sao chép", "Copy"),
    ("settings.diag_sub", "Phiên bản, hệ điều hành và nhật ký gần đây (đã ẩn token) để dán vào Issue", "Version, OS and recent log (token redacted) to paste into an Issue"),
    ("settings.mode", "Chế độ", "Mode"),
    ("settings.mode_dark", "Tối", "Dark"),
    ("settings.mode_dark_sub", "Dùng giao diện tối cố định.", "Always use the dark theme."),
    ("settings.mode_light", "Sáng", "Light"),
    ("settings.mode_light_sub", "Dùng giao diện sáng cố định.", "Always use the light theme."),
    ("settings.watch", "Báo khi có quest mới", "Notify about new quests"),
    ("settings.watch_sub", "Kiểm tra ngầm mỗi 30 phút khi ứng dụng đang mở.", "Checks in the background every 30 minutes while the app is open."),
    ("toast.diag_copied", "Đã sao chép thông tin chẩn đoán", "Diagnostics copied"),
    ("toast.new_quests", "Có {0} quest mới: {1}", "{0} new quest(s): {1}"),
    ("badge.cookie_title", "Cookie Discord", "Discord cookie"),
    ("badge.cookie_sub", "Dán cookie Discord của tài khoản đang đăng nhập. App chỉ lưu trên máy bạn.", "Paste the Discord cookie of the logged-in account. It is only stored on your computer."),
    ("badge.cookie_required", "Cần nhập cookie Discord để bắt đầu.", "Enter the Discord cookie to start."),
    ("common.required", "BẮT BUỘC", "REQUIRED"),
    ("quest.group_done", "Đã hoàn thành ({0})", "Completed ({0})"),
    ("quest.group_unsupported", "Không hỗ trợ ({0})", "Unsupported ({0})"),
    ("quest.group_expired", "Đã hết hạn ({0})", "Expired ({0})"),
    ("brand.credit", "Thiết kế bởi Keyl", "Designed by Keyl"),
    ("settings.mode_system", "Theo hệ thống", "System"),
    ("settings.mode_system_sub", "Tự đổi theo giao diện Windows.", "Follows the Windows theme."),
    ("pal.theme_system", "Giao diện theo hệ thống", "Follow system theme"),
    ("status.guest", "Chưa đăng nhập", "Not signed in"),
    ("status.rate", "Rate limit {0}", "Rate limit {0}"),
    ("quest.search", "Tìm quest...", "Search quests..."),
    ("quest.sort_expiry", "Sắp hết hạn", "Ending soon"),
    ("quest.sort_name", "Tên", "Name"),
    ("quest.queue_title", "Hàng đợi cày ({0})", "Run queue ({0})"),
    ("quest.queue_hint", "Kéo thả, bấm nút lên/xuống hoặc nhấn Alt + phím mũi tên để đổi thứ tự — quest được cày từ trên xuống.", "Drag, use the up/down buttons or press Alt + an arrow key to reorder — quests run top to bottom."),
    ("quest.move_up", "Đưa lên", "Move up"),
    ("quest.move_down", "Đưa xuống", "Move down"),
    ("quest.queue_row", "Vị trí {0}/{1}: {2}", "Position {0} of {1}: {2}"),
    ("quest.left_d", "còn {0}n {1}g", "{0}d {1}h left"),
    ("quest.left_h", "còn {0}g {1}p", "{0}h {1}m left"),
    ("quest.left_m", "còn {0} phút", "{0} min left"),
    ("quest.ended", "đã hết hạn", "expired"),
    ("quest.no_match", "Không có quest nào khớp.", "No quests match."),
    ("badge.guide_cookie", "Cách lấy cookie Discord", "How to get the Discord cookie"),
    ("badge.guide_cookie_sub", "4 bước trên trình duyệt", "4 steps in your browser"),
    ("badge.guide_fp", "Cách tạo fingerprint (không bắt buộc)", "How to create a fingerprint (optional)"),
    ("badge.guide_fp_sub", "3 bước, dùng file .exe của một game", "3 steps using a game's .exe"),
    ("guide.ck1", "Mở discord.com/app trên trình duyệt và đăng nhập đúng tài khoản này.", "Open discord.com/app in your browser, signed in to this account."),
    ("guide.ck2", "Nhấn F12, chọn tab Network (Mạng), rồi tải lại trang bằng F5.", "Press F12, open the Network tab, then reload the page with F5."),
    ("guide.ck3", "Bấm vào một request bất kỳ tới discord.com/api, mở Headers > Request Headers.", "Click any request to discord.com/api and open Headers > Request Headers."),
    ("guide.ck4", "Sao chép toàn bộ giá trị của dòng cookie và dán vào ô Cookie bên dưới.", "Copy the whole value of the cookie line and paste it into the Cookie box below."),
    ("guide.ck_warn", "Cookie cho phép truy cập tài khoản của bạn — đừng gửi cho ai. App chỉ lưu bản mã hoá trên máy này.", "The cookie grants access to your account — never share it. The app only stores an encrypted copy on this PC."),
    ("guide.fp1", "Đăng nhập bằng token ở thanh phía trên.", "Sign in with your token in the bar above."),
    ("guide.fp2", "Bấm Chọn file .exe, hoặc kéo thả file .exe của một game vào cửa sổ.", "Click Choose .exe, or drag a game's .exe into the window."),
    ("guide.fp3", "App tính chuỗi fingerprint và tự điền vào ô. Bỏ trống nếu không cần.", "The app computes the fingerprint and fills the box. Leave it empty if not needed."),
    ("badge.explain", "Mốc thời gian: {0} giờ · Mốc game: {1} game · ~{2} giờ mỗi game", "Playtime tier: {0} h · Game tier: {1} games · ~{2} h per game"),
    ("badge.risk_low", "Mức khai báo: thấp", "Claimed activity: low"),
    ("badge.risk_mid", "Mức khai báo: trung bình", "Claimed activity: medium"),
    ("badge.risk_high", "Mức khai báo: cao", "Claimed activity: high"),
    ("badge.risk_note", "Mốc càng cao càng dễ bị Discord để ý. Cân nhắc dùng tài khoản phụ.", "Higher tiers are more noticeable to Discord. Consider a spare account."),
    ("settings.motion", "Tốc độ chuyển động", "Animation frame rate"),
    ("settings.motion_sub", "Chọn FPS mục tiêu cho hiệu ứng. Tốc độ thực tế còn phụ thuộc màn hình và GPU.", "Choose a target FPS for UI animations. Actual frame rate also depends on your display and GPU."),
    ("profile.signed_in", "Đã đăng nhập", "Signed in"),
    ("profile.signed_out", "Chưa đăng nhập", "Signed out"),
    ("profile.guest", "Khách", "Guest"),
    ("profile.copy_id", "Sao chép ID", "Copy ID"),
    ("profile.logout", "Đăng xuất", "Sign out"),
    ("toast.id_copied", "Đã sao chép ID", "ID copied"),
    ("settings.data", "Dữ liệu", "Data"),
    ("settings.stats_sub", "Xoá số quest, thời gian và lịch sử phiên đã lưu trên máy.", "Delete the quest counts, time and session history stored on this PC."),
    ("account.settings", "Cài đặt", "Settings"),
    ("account.hint_out", "Nhập token ở thanh phía trên để đăng nhập.", "Enter a token in the top bar to sign in."),
    ("account.stats", "Hoạt động của bạn", "Your activity"),
    ("notify.token_rejected", "Discord đã từ chối token (hết hạn hoặc bị thu hồi). Đã đăng xuất, hãy đăng nhập lại.", "Discord rejected the token (expired or revoked). You were signed out, please sign in again."),
    ("log.save", "Lưu", "Save"),
    ("log.save_hint", "Lưu nhật ký ra file .txt (đã che token, ID, email và tên tài khoản)", "Save the log as a .txt file (token, IDs, e-mail and account name are masked)"),
    ("log.save_dialog", "Lưu nhật ký", "Save log"),
    ("toast.log_saved", "Đã lưu nhật ký: {0}", "Log saved: {0}"),
    ("toast.log_save_failed", "Không lưu được nhật ký: {0}", "Couldn't save the log: {0}"),
];

#[cfg(test)]
mod tests {
    use super::ENTRIES;
    use eframe::egui::{Context, FontFamily, FontId, RawInput};

    /// A character missing from the UI fonts is drawn as an empty box, which is easy to miss in review
    /// (arrows and check marks are not in the bundled fonts, for example).
    #[test]
    fn every_translated_character_exists_in_the_ui_fonts() {
        let ctx = Context::default();
        crate::setup_custom_fonts(&ctx);
        let mut missing: Vec<String> = Vec::new();
        let _ = ctx.run(RawInput::default(), |ctx| {
            ctx.fonts(|fonts| {
                for (key, vi, en) in ENTRIES {
                    for (lang, text) in [("vi", vi), ("en", en)] {
                        // egui uses '?' itself as the stand-in for missing glyphs, so has_glyph('?') is always false
                        // for the bold family even though the font does contain it.
                        for c in text.chars().filter(|c| !c.is_whitespace() && *c != '?') {
                            for family in [FontFamily::Proportional, crate::ui::theme::bold()] {
                                if !fonts.has_glyph(&FontId::new(14.0, family.clone()), c) {
                                    missing.push(format!("{key} [{lang}] {c:?} ({family:?})"));
                                }
                            }
                        }
                    }
                }
            });
        });
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "characters without a glyph:\n{}", missing.join("\n"));
    }
}
