//! What the user is told about history brought in from files.

use std::path::Path;

use crate::backup::BackupImportSummary;
use crate::history_import::HistoryImportOutcome;

pub const BUSY: &str = "Đang nhập lịch sử, vui lòng chờ lần nhập trước xong";
pub const WIPING: &str = "Đang xoá dữ liệu cục bộ; hãy chờ xoá xong rồi nhập lịch sử.";
pub const NO_ACCOUNT: &str = "⚠️ Lỗi nhập lịch sử: Thiếu mã tài khoản hiện tại";
/// Length of the internal id that opens a backup of Zalo Desktop.
pub const BACKUP_KEY_LEN: usize = 32;

pub fn started(from: &Path) -> String {
    format!("Đang nhập lịch sử từ {}… Bạn vẫn có thể dùng ứng dụng trong lúc chờ.", from.display())
}

/// `current`: the account that asked for the import is still the one in use.
pub fn finished(outcome: &HistoryImportOutcome, current: bool) -> String {
    let (messages, threads) = (outcome.report.messages_imported, outcome.report.threads_imported);
    let end = match (current, outcome.refreshed) {
        (false, _) => " vào tài khoản đã chọn lúc bắt đầu nhập",
        (true, true) => "",
        (true, false) => " · Chưa làm mới được danh sách, hãy mở lại ứng dụng",
    };
    format!("✅ Đã nhập {messages} tin nhắn từ {threads} hội thoại{end}")
}

pub fn backup_finished(summary: &BackupImportSummary, refreshed: bool) -> String {
    let end = if refreshed { "" } else { " · Không thể làm mới hội thoại, hãy mở lại ứng dụng" };
    format!(
        "Đã nhập {} tin nhắn · {} tệp · {} loại chưa hỗ trợ · {} tệp không có trong sao lưu{end}",
        summary.messages_added, summary.media_added, summary.unsupported_records, summary.missing_media
    )
}
