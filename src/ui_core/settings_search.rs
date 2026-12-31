//! Settings search by label and the settings save debouncer (P9b, U9). Pure logic, no UI framework
//! dependency, so `tests/settings_search_regressions.rs` can check it directly.

use super::lucide;
use crate::vn_search::fold_vn_search;

/// Page of the settings window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Account,
    Privacy,
    Sync,
    Backup,
    DataStorage,
    Appearance,
    Notifications,
    Messages,
    Utilities,
    Update,
}

/// One searchable settings row or section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsEntry {
    pub tab: SettingsTab,
    /// Text exactly as drawn in the settings window; also the scroll target.
    pub label: &'static str,
    /// Extra words that find the entry without appearing in its label.
    pub keywords: &'static str,
}

/// Placeholder of the search box at the top of the settings sidebar.
pub const SEARCH_HINT: &str = "Tìm trong Cài đặt…";
/// Shown in the sidebar when a query finds nothing.
pub const NO_MATCH_TEXT: &str = "Không tìm thấy cài đặt phù hợp.";
/// Most results the sidebar lists.
pub const SEARCH_LIMIT: usize = 12;

/// Sidebar name of `tab`.
pub fn tab_title(tab: SettingsTab) -> &'static str {
    match tab {
        SettingsTab::General => "Cài đặt chung",
        SettingsTab::Account => "Tài khoản",
        SettingsTab::Privacy => "Quyền riêng tư",
        SettingsTab::Sync => "Đồng bộ tin nhắn",
        SettingsTab::Backup => "Sao lưu",
        SettingsTab::DataStorage => "Dung lượng",
        SettingsTab::Appearance => "Giao diện",
        SettingsTab::Notifications => "Thông báo",
        SettingsTab::Messages => "Tin nhắn",
        SettingsTab::Utilities => "Tiện ích",
        SettingsTab::Update => "Cập nhật",
    }
}

/// Sidebar of the settings window: groups of pages with their icons.
pub const TAB_GROUPS: [&[(SettingsTab, &str)]; 3] = [
    &[
        (SettingsTab::General, lucide::SETTINGS),
        (SettingsTab::Account, lucide::USER),
        (SettingsTab::Privacy, lucide::LOCK),
    ],
    &[
        (SettingsTab::Appearance, lucide::PAINTBRUSH),
        (SettingsTab::Notifications, lucide::BELL),
        (SettingsTab::Messages, lucide::MESSAGE_SQUARE),
        (SettingsTab::Utilities, lucide::SLIDERS),
    ],
    &[
        (SettingsTab::Sync, lucide::REFRESH),
        (SettingsTab::Backup, lucide::SHIELD_CHECK),
        (SettingsTab::DataStorage, lucide::FOLDER_OPEN),
        (SettingsTab::Update, lucide::PACKAGE_CHECK),
    ],
];

/// Heading above the page of `tab`.
pub fn page_title(tab: SettingsTab) -> &'static str {
    match tab {
        SettingsTab::Account => "Quản lý tài khoản",
        tab => tab_title(tab),
    }
}

const fn entry(tab: SettingsTab, label: &'static str, keywords: &'static str) -> SettingsEntry {
    SettingsEntry { tab, label, keywords }
}

use SettingsTab as T;

/// Every searchable label, in tab order then drawing order.
pub const SETTINGS_INDEX: &[SettingsEntry] = &[
    entry(T::General, "Danh bạ", "contacts"),
    entry(T::General, "Hiển thị tất cả danh bạ", ""),
    entry(T::General, "Chỉ hiển thị bạn bè đang sử dụng Zalo", ""),
    entry(T::General, "Ưu tiên tên danh bạ", "google tên hiển thị contacts"),
    entry(T::General, "Ngôn ngữ & Dịch thuật", "language translate"),
    entry(T::General, "Khởi động & Lưu trữ", "startup tray"),
    entry(T::General, "Thu nhỏ xuống khay hệ thống khi đóng cửa sổ", "tray"),
    entry(T::General, "Ghi nhớ tài khoản đăng nhập lần trước", "đăng nhập"),
    entry(T::General, "Âm thanh & Video cuộc gọi", "micro mic camera loa"),
    entry(T::General, "Âm lượng thu âm", "micro mic"),
    entry(T::General, "Khử tiếng vọng", "echo vọng loa ngoài micro"),
    entry(T::General, "Tự động ghi âm cuộc gọi", "ghi âm thu âm record cuộc gọi"),
    entry(T::General, "Máy chủ Proxy", "proxy mạng"),
    entry(T::Account, "Tài khoản đang đăng nhập", "account đăng xuất"),
    entry(T::Account, "Thiết bị đang đăng nhập", "máy liên kết điện thoại đăng xuất lạ bảo mật"),
    entry(T::Account, "Mở nhiều cửa sổ độc lập", "nhiều tài khoản"),
    entry(T::Privacy, "Cá nhân", ""),
    entry(T::Privacy, "Hiển thị trạng thái truy cập", "online"),
    entry(T::Privacy, "Quyền riêng tư nâng cao", "privacy"),
    entry(T::Privacy, "Tự tải ảnh xem trước từ trang ngoài", "link liên kết preview ip"),
    entry(T::Privacy, "Tin nhắn & Cuộc gọi", "đã xem"),
    entry(T::Privacy, "Nguồn tìm kiếm & Kết bạn", "kết bạn"),
    entry(T::Privacy, "Cho phép tìm thấy qua số điện thoại", ""),
    entry(T::Privacy, "Qua mã QR của tôi", "qr"),
    entry(T::Privacy, "Qua nhóm chung", ""),
    entry(T::Privacy, "Qua danh thiếp Zalo", ""),
    entry(T::Privacy, "Khoá bảo mật ứng dụng", "khoá mật khẩu mã pin lock"),
    entry(T::Privacy, "Tự khoá khi máy ở chế độ ngủ", "khoá lock"),
    entry(T::Privacy, "Tự khoá khi không thao tác", "khoá lock"),
    entry(T::Privacy, "Ẩn nội dung thông báo khi đang khoá", "khoá lock"),
    entry(T::Sync, "Đồng bộ tin nhắn từ điện thoại", "sync điện thoại"),
    entry(T::Sync, "Đồng bộ lịch sử Nhóm & Cloud của tôi", "sync"),
    entry(T::Sync, "Nhập lịch sử tin nhắn", "import"),
    entry(T::Sync, "Nhập bản sao lưu Zalo Desktop (.zl.zip)", "import sao lưu backup"),
    entry(T::Backup, "Trạng thái sao lưu", "backup google drive cloud bảo vệ dữ liệu"),
    entry(T::Backup, "Chu kỳ sao lưu", "backup tự động hằng ngày hằng tuần hằng tháng lịch"),
    entry(T::Backup, "Nơi lưu bản sao lưu", "backup google drive onedrive thư mục usb cloud"),
    entry(T::Backup, "Mật khẩu sao lưu", "backup đổi mật khẩu mã hóa"),
    entry(T::Backup, "Giữ bản trên máy sau khi đã lên Drive", "xóa tệp dọn dung lượng máy 7 ngày 30 ngày"),
    entry(T::Backup, "Các bản sao lưu", "restore khôi phục backup chuyển máy tệp"),
    entry(T::DataStorage, "Tổng quan dung lượng", "quản lý dữ liệu bộ nhớ ổ đĩa storage"),
    entry(T::DataStorage, "Chi tiết dữ liệu lưu trên máy", "xoá dọn bộ nhớ đệm ảnh video tệp"),
    entry(T::DataStorage, "Dung lượng trên Drive", "quản lý kho tệp đầy xóa theo tháng google drive"),
    entry(T::Appearance, "Chế độ hiển thị", "sáng tối dark light theme"),
    entry(T::Appearance, "Kiểu giao diện", "theme style chiều sâu tiêu chuẩn"),
    entry(T::Appearance, "Phông chữ & Kích thước hiển thị", "font cỡ chữ"),
    entry(T::Appearance, "Tỷ lệ tùy chỉnh", "font cỡ chữ zoom"),
    entry(T::Appearance, "Hiệu ứng chuyển động", "animation"),
    entry(T::Appearance, "Bật hiệu ứng chuyển động", "animation"),
    entry(T::Appearance, "Tốc độ chuyển động", "animation"),
    entry(T::Appearance, "Tùy biến màu sắc giao diện & Tin nhắn", "màu theme"),
    entry(T::Appearance, "Hình nền trò chuyện", "wallpaper"),
    entry(T::Appearance, "Dùng ảnh đại diện làm hình nền trò chuyện", "wallpaper"),
    entry(T::Appearance, "Chủ đề & Bộ nhãn dán tùy chỉnh", "sticker"),
    entry(T::Notifications, "Quyền thông báo macOS", "notification"),
    entry(T::Notifications, "Thông báo tin nhắn mới", "notification"),
    entry(T::Notifications, "Âm thanh thông báo", "chuông sound"),
    entry(T::Notifications, "Phát âm thanh khi có tin nhắn mới", "chuông sound"),
    entry(T::Notifications, "Bong bóng chat ở khay hệ thống", "tray"),
    entry(T::Messages, "Tổ chức & Soạn thảo nhanh", ""),
    entry(T::Messages, "Tin nhắn nhanh", "quick message"),
    entry(T::Messages, "Chia mục Ưu tiên và Khác", "priority inbox"),
    entry(T::Messages, "Bật tính năng phản hồi nhanh", "reaction"),
    entry(T::Messages, "Thiết lập ẩn trò chuyện", "ẩn hội thoại mã pin"),
    entry(T::Messages, "Hiển thị nội dung file Excel", "excel xlsx"),
    entry(T::Messages, "Phím tắt gửi tin nhắn", "enter ctrl+enter"),
    entry(T::Messages, "Cài đặt soạn thảo & Cuộn", ""),
    entry(T::Messages, "Hỗ trợ định dạng văn bản Markdown", "markdown"),
    entry(T::Messages, "Nhấp đúp chuột vào tin nhắn để trả lời nhanh", "double click"),
    entry(T::Messages, "Hiển thị khi người khác đang soạn tin nhắn", "typing"),
    entry(T::Messages, "Tốc độ cuộn chuột", "scroll"),
    entry(T::Messages, "Tốc độ cuộn trackpad", "scroll touchpad bàn di chuột"),
    entry(T::Utilities, "Gợi ý nhãn dán", "sticker"),
    entry(T::Utilities, "Gợi ý nhãn dán phù hợp khi soạn tin nhắn", "sticker"),
    entry(T::Utilities, "Gợi ý khi soạn tin nhắn", ""),
    entry(T::Utilities, "Gợi ý nhắc tên", "mention @"),
    entry(T::Utilities, "Tìm kiếm ảnh động GIF", "gif"),
    entry(T::Utilities, "Tìm nhãn dán theo từ khóa", "sticker"),
    entry(T::Utilities, "Tự động trả lời & Tích hợp trợ lý AI", "auto reply bot"),
    entry(T::Utilities, "Cấu hình mô hình AI", "llm api key"),
    entry(T::Update, "Phiên bản ứng dụng", "version"),
    entry(T::Update, "Kênh cập nhật", "update beta"),
    entry(T::Update, "Tự động cập nhật", "tải nền auto update"),
    entry(T::Update, "Nhận bản cập nhật thử nghiệm", "beta"),
];

/// Entries matching `query`, best first, at most `limit`. Matching ignores case and Vietnamese
/// diacritics; every query word must appear in the label or its keywords. Labels starting with
/// the query rank first, then labels containing every word, then keyword-only matches; ties keep
/// index order. An empty query matches nothing.
pub fn search(query: &str, limit: usize) -> Vec<&'static SettingsEntry> {
    let q = fold_vn_search(query.trim());
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.is_empty() || limit == 0 {
        return Vec::new();
    }
    let mut scored: Vec<(u8, usize)> = SETTINGS_INDEX
        .iter()
        .enumerate()
        .filter_map(|(idx, e)| {
            let label = fold_vn_search(e.label);
            let keywords = fold_vn_search(e.keywords);
            if !words.iter().all(|w| label.contains(w) || keywords.contains(w)) {
                return None;
            }
            let rank = if label.starts_with(&q) {
                0
            } else if words.iter().all(|w| label.contains(w)) {
                1
            } else {
                2
            };
            Some((rank, idx))
        })
        .collect();
    scored.sort_by_key(|&(rank, idx)| (rank, idx));
    scored.into_iter().take(limit).map(|(_, idx)| &SETTINGS_INDEX[idx]).collect()
}

/// Coalesces settings file writes: due once changes have been quiet for [`Self::QUIET_SECS`], or
/// [`Self::MAX_WAIT_SECS`] after the first unsaved change so a long slider drag still saves.
/// Times are seconds on the input clock of the frontend.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SaveDebouncer {
    first: Option<f64>,
    last: Option<f64>,
}

impl SaveDebouncer {
    pub const QUIET_SECS: f64 = 0.3;
    pub const MAX_WAIT_SECS: f64 = 1.0;

    /// Record an unsaved change at `now`.
    pub fn mark(&mut self, now: f64) {
        self.first.get_or_insert(now);
        self.last = Some(now);
    }

    /// Whether a change is waiting to be written.
    pub fn is_pending(&self) -> bool {
        self.last.is_some()
    }

    /// Whether the pending change should be written at `now`. A clock that went backwards
    /// counts as due, so a pending change is never stuck.
    pub fn due(&self, now: f64) -> bool {
        self.delay_until_due(now).is_some_and(|d| d <= 0.0)
    }

    /// Seconds until [`Self::due`], `Some(0.0)` when already due, `None` when nothing waits.
    pub fn delay_until_due(&self, now: f64) -> Option<f64> {
        let (first, last) = (self.first?, self.last?);
        if now < last {
            return Some(0.0);
        }
        let quiet = last + Self::QUIET_SECS;
        let cap = first + Self::MAX_WAIT_SECS;
        Some((quiet.min(cap) - now).max(0.0))
    }

    /// Clear the pending flag; `true` when a change was waiting.
    pub fn take(&mut self) -> bool {
        let pending = self.is_pending();
        *self = Self::default();
        pending
    }
}
