//! Reading messages over from the phone: how far it is, and what the user is told about it.

use crate::history_sync::{PhoneSyncProtocol, PhoneSyncReport};
use crate::sync_state::{SyncProgressSnapshot, SyncSessionRegistry, SyncSessionStep};

/// Said when the background thread cannot take a request.
pub const CANNOT_RESEND: &str = "⚠️ Tiến trình nền không khả dụng — không thể gửi lại yêu cầu đồng bộ";
pub const ALREADY_RUNNING: &str = "⚠️ Tiến trình đồng bộ điện thoại đang chạy";
pub const CHATS_RUNNING: &str = "⚠️ Tiến trình đồng bộ Nhóm & Cloud đang chạy";

/// What a line about the sync stands for, which decides its color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncTone {
    Plain,
    Working,
    Good,
    Warning,
    Failed,
}

/// The sync under way, or the last one.
#[derive(Default)]
pub struct PhoneSync {
    /// Part that is done, from 0 to 1.
    pub progress: f32,
    pub status: String,
    pub report: Option<PhoneSyncReport>,
}

impl PhoneSync {
    /// A request goes to the phone, for the first time or `again`. Returns what the user is told.
    pub fn asked(&mut self, again: bool) -> &'static str {
        let (status, told) = if again {
            (
                "📲 Đang gửi lại yêu cầu đồng bộ tin nhắn tới điện thoại…",
                "📲 Đang gửi lại yêu cầu đồng bộ tới điện thoại…",
            )
        } else {
            ("📲 Đang gửi yêu cầu đồng bộ tin nhắn tới điện thoại…", "📲 Đang yêu cầu đồng bộ tin nhắn từ điện thoại…")
        };
        *self = Self { progress: 0.05, status: status.into(), report: None };
        told
    }

    /// Part that is done, never less than a visible bit.
    pub fn shown_progress(&self) -> f32 {
        if self.progress.is_finite() {
            self.progress.clamp(0.05, 1.0)
        } else {
            0.05
        }
    }

    /// What the last sync came to.
    pub fn tone(&self) -> SyncTone {
        match &self.report {
            Some(report) if report.failure_reason.is_some() || report.error.is_some() => SyncTone::Failed,
            Some(report) if !report.warnings.is_empty() => SyncTone::Warning,
            Some(report) if matches!(report.protocol, PhoneSyncProtocol::V2 | PhoneSyncProtocol::V1) => SyncTone::Good,
            _ => SyncTone::Plain,
        }
    }
}

/// What the button of the sync in the navigation shows.
#[derive(Clone, Debug, PartialEq)]
pub struct SyncMark {
    pub label: String,
    pub hint: String,
    /// Color of the dot, which is there while a sync runs and after one with an issue.
    pub dot: Option<SyncTone>,
    /// Percent of the ring while the phone sends its messages.
    pub percent: Option<u8>,
}

/// What the button shows while `phone` or `chats` are read over, or after the `last` sync.
pub fn sync_mark(phone: bool, chats: bool, last: &PhoneSync, snapshot: Option<&SyncProgressSnapshot>) -> SyncMark {
    const CENTER: &str = "Trung tâm đồng bộ";
    let status = last.status.trim();
    if phone {
        let done = if last.progress.is_finite() { last.progress.clamp(0.0, 1.0) } else { 0.0 };
        let percent = (done * 100.0).round() as u8;
        let hint = match snapshot {
            Some(snapshot) => format!("{CENTER} · {percent}% · {}", short_step(snapshot)),
            None if status.is_empty() => format!("{CENTER} · Đang đồng bộ điện thoại ({percent}%)"),
            None => format!("{CENTER} · {percent}% · {status}"),
        };
        let label = format!("Đang đồng bộ {percent}%");
        return SyncMark { label, hint, dot: Some(SyncTone::Good), percent: Some(percent) };
    }
    if chats {
        let hint = format!("{CENTER} · Đang đồng bộ lịch sử Nhóm & Cloud…");
        return SyncMark { label: "Đang đồng bộ…".into(), hint, dot: Some(SyncTone::Good), percent: None };
    }
    let dot = Some(last.tone()).filter(|tone| matches!(tone, SyncTone::Failed | SyncTone::Warning));
    let about = match dot {
        Some(SyncTone::Failed) => "Đồng bộ gần nhất gặp lỗi",
        Some(_) => "Đồng bộ gần nhất có cảnh báo",
        None => CENTER,
    };
    let hint = if status.is_empty() {
        format!("{CENTER} (Điện thoại, Nhóm & Cloud)")
    } else {
        format!("{about} · {status} (Bấm để mở)")
    };
    SyncMark { label: "Đồng bộ".into(), hint, dot, percent: None }
}

fn short_step(snapshot: &SyncProgressSnapshot) -> String {
    let step = match &snapshot.step {
        SyncSessionStep::WaitingConfirm => "Đang chờ xác nhận trên điện thoại",
        SyncSessionStep::Preparing => "Điện thoại đang chuẩn bị dữ liệu",
        SyncSessionStep::ReceivingBackup => "Đang nhận dữ liệu",
        SyncSessionStep::Fulfilled => "Đang lưu vào cơ sở dữ liệu",
        SyncSessionStep::FallbackV1 => "Đang dùng Sync V1 dự phòng",
        _ => "Đang đồng bộ từ điện thoại",
    };
    let packages = match snapshot.total_batches {
        Some(total) if total > 0 => format!("Gói {}/{total}", snapshot.received_batches),
        _ if snapshot.received_batches > 0 => format!("{} gói", snapshot.received_batches),
        _ => "Đang chờ gói".to_owned(),
    };
    match snapshot.imported_messages {
        0 => format!("{step} ({packages})"),
        messages => format!("{step} ({packages} · +{messages} tin)"),
    }
}

/// The step of the running sync, as the phone tells it.
pub fn live_snapshot() -> Option<SyncProgressSnapshot> {
    let registry = SyncSessionRegistry::global();
    registry.active_sync_id().and_then(|id| registry.snapshot(&id))
}

/// Lines about the step of a running sync: the step, whether the phone rests, and how much came.
pub fn step_lines(snapshot: &SyncProgressSnapshot) -> Vec<(String, SyncTone)> {
    let (step, tone) = match &snapshot.step {
        SyncSessionStep::Idle | SyncSessionStep::Requested => {
            ("Đang gửi yêu cầu đồng bộ tới điện thoại…", SyncTone::Working)
        }
        SyncSessionStep::WaitingConfirm => {
            ("Đang chờ xác nhận trên điện thoại — mở Zalo và bấm 'Đồng bộ ngay'", SyncTone::Warning)
        }
        SyncSessionStep::Preparing => ("Điện thoại đã xác nhận — đang chuẩn bị dữ liệu đồng bộ…", SyncTone::Working),
        SyncSessionStep::ReceivingBackup => ("Đang nhận và giải mã gói tin nhắn từ điện thoại…", SyncTone::Good),
        SyncSessionStep::Fulfilled => ("Đã nhận đủ gói dữ liệu từ điện thoại — đang lưu trữ…", SyncTone::Good),
        SyncSessionStep::FallbackV1 => ("Đang chuyển sang đồng bộ dự phòng Sync V1…", SyncTone::Warning),
        SyncSessionStep::Cancelled => ("Đang hủy phiên đồng bộ…", SyncTone::Plain),
        SyncSessionStep::Rejected => ("Điện thoại đã từ chối yêu cầu đồng bộ.", SyncTone::Failed),
        SyncSessionStep::Failed(_) => ("", SyncTone::Failed),
        SyncSessionStep::Released => ("Đang hoàn tất phiên đồng bộ…", SyncTone::Plain),
    };
    let step = match &snapshot.step {
        SyncSessionStep::Failed(reason) => sync_failure_reason_label(reason),
        _ => step.to_owned(),
    };
    let mut lines = vec![(step, tone)];
    if snapshot.mobile_idle {
        let rests = "⏸ Điện thoại đang tạm nghỉ — giữ kết nối và tự tiếp tục khi điện thoại hoạt động lại…";
        lines.push((rests.to_owned(), SyncTone::Warning));
    } else if matches!(snapshot.step, SyncSessionStep::Preparing | SyncSessionStep::ReceivingBackup) {
        lines.push(("▶ Điện thoại đang hoạt động".to_owned(), SyncTone::Good));
    }
    let packages = match snapshot.total_batches {
        Some(total) if total > 0 => Some(format!("Gói dữ liệu: {}/{total}", snapshot.received_batches)),
        _ if snapshot.received_batches > 0 => Some(format!("Đã nhận {} gói dữ liệu", snapshot.received_batches)),
        _ => None,
    };
    let messages = (snapshot.imported_messages > 0).then(|| format!("Đã nhập {} tin nhắn", snapshot.imported_messages));
    let came: Vec<String> = packages.into_iter().chain(messages).collect();
    if !came.is_empty() {
        lines.push((came.join(" · "), SyncTone::Plain));
    }
    lines
}

/// Conversations whose history the server keeps: groups and "Cloud của tôi".
pub fn server_history(threads: &[crate::chat::Thread], cloud_id: &str) -> Vec<(String, String, bool)> {
    let kept = threads.iter().filter(|thread| {
        thread.is_group || crate::chat::is_cloud_thread(thread, cloud_id) || thread.name.contains("Cloud của tôi")
    });
    kept.map(|thread| (thread.id.clone(), thread.name.clone(), thread.is_group)).collect()
}

/// Maps a typed [`crate::sync_state::SyncFailureReason`] to a concise Vietnamese diagnostic string.
pub fn sync_failure_reason_label(reason: &crate::sync_state::SyncFailureReason) -> String {
    use crate::sync_state::SyncFailureReason;
    match reason {
        SyncFailureReason::ConnectTimeout => {
            "Hết thời gian chờ điện thoại kết nối và xác nhận yêu cầu đồng bộ.".to_string()
        }
        SyncFailureReason::BatchTimeout => "Hết thời gian chờ điện thoại gửi gói dữ liệu đồng bộ.".to_string(),
        SyncFailureReason::WakeupTimeout => "Hết thời gian chờ điện thoại thức dậy và tiếp tục đồng bộ.".to_string(),
        SyncFailureReason::SessionRecordTimeout => "Hết thời gian chờ khóa phiên giải mã từ điện thoại.".to_string(),
        SyncFailureReason::UserRejected => "Điện thoại đã từ chối yêu cầu đồng bộ.".to_string(),
        SyncFailureReason::UserCancelled => "Người dùng đã hủy yêu cầu đồng bộ.".to_string(),
        SyncFailureReason::MobileBusy => "Điện thoại đang bận đồng bộ hoặc khôi phục dữ liệu.".to_string(),
        SyncFailureReason::MobileLowStorage => {
            "Điện thoại không đủ dung lượng trống để chuẩn bị dữ liệu đồng bộ.".to_string()
        }
        SyncFailureReason::MobileLogout => "Zalo trên điện thoại đã đăng xuất.".to_string(),
        SyncFailureReason::SocketClosed => "Kết nối WebSocket bị ngắt trong quá trình đồng bộ.".to_string(),
        SyncFailureReason::ProtocolError(code) => {
            format!("Lỗi giao thức đồng bộ từ máy chủ Zalo (mã {code}).")
        }
        SyncFailureReason::CryptoError => "Lỗi giải mã hoặc xác thực gói dữ liệu đồng bộ.".to_string(),
    }
}

/// What the user is told once the history of groups and "Cloud của tôi" was read from the server.
pub fn chats_finished(threads: &[crate::chat::Thread], added: usize, errors: &[String], cancelled: bool) -> String {
    let mut told = if !cancelled && added == 0 && errors.is_empty() {
        let kept = threads.iter().filter(|thread| thread.is_group || thread.name.contains("Cloud của tôi"));
        let have: usize = kept.map(|thread| thread.messages.len()).sum();
        format!("Đồng bộ xong: đã có đầy đủ {have} tin nhắn Nhóm/Cloud mới nhất (0 tin cũ hơn trên máy chủ)")
    } else {
        let head = if cancelled { "Đã dừng đồng bộ" } else { "Đồng bộ xong" };
        format!("{head}: lưu thêm {added} tin cũ")
    };
    if let Some(first) = errors.first() {
        told.push_str(&format!(" · {} lỗi (vd. {first})", errors.len()));
    }
    told
}

/// Formats an accurate Vietnamese completion summary for a finished phone sync run.
pub fn phone_sync_completion_message(
    report: &crate::history_sync::PhoneSyncReport,
    cancelled: bool,
    phone_error: Option<&str>,
) -> String {
    use crate::history_sync::PhoneSyncProtocol;
    use crate::sync_state::SyncFailureReason;

    let discover_note = if report.conversations_discovered > 0 {
        format!(", phát hiện {} hội thoại", report.conversations_discovered)
    } else {
        String::new()
    };
    let warning_note = report
        .warnings
        .first()
        .map(|first| {
            format!(" · {} cảnh báo (vd. {})", report.warnings.len(), crate::history_sync::sanitize_sync_warning(first))
        })
        .unwrap_or_default();

    if cancelled || matches!(report.failure_reason, Some(SyncFailureReason::UserCancelled)) {
        if report.phone_added > 0 || report.cloud_added > 0 || report.added > 0 {
            let mut parts = Vec::new();
            if report.phone_added > 0 {
                parts.push(format!("{} tin từ điện thoại", report.phone_added));
            }
            if report.cloud_added > 0 {
                parts.push(format!("{} tin từ Cloud/Nhóm", report.cloud_added));
            }
            if parts.is_empty() {
                parts.push(format!("{} tin mới", report.added));
            }
            return format!(
                "Đã dừng đồng bộ (đã lưu {}; {} hội thoại{discover_note}).{warning_note}",
                parts.join(" và "),
                report.active_threads
            );
        }
        return "Đã hủy đồng bộ tin nhắn từ điện thoại.".to_string();
    }

    if let Some(reason) = report.failure_reason.as_ref() {
        let reason_text = sync_failure_reason_label(reason);
        if report.phone_added > 0 || report.cloud_added > 0 || report.added > 0 {
            let mut parts = Vec::new();
            if report.phone_added > 0 {
                parts.push(format!("{} tin từ điện thoại", report.phone_added));
            }
            if report.cloud_added > 0 {
                parts.push(format!("{} tin từ Cloud/Nhóm", report.cloud_added));
            }
            if parts.is_empty() {
                parts.push(format!("{} tin mới", report.added));
            }
            return format!(
                "⚠️ Đồng bộ chưa hoàn tất ({reason_text}) Đã lưu {} ({} hội thoại{discover_note}).{warning_note}",
                parts.join(" và "),
                report.active_threads
            );
        }
        return format!("⚠️ Đồng bộ điện thoại không thành công: {reason_text}{warning_note}");
    }

    match report.protocol {
        PhoneSyncProtocol::V2 | PhoneSyncProtocol::V1 => {
            let proto_label = match report.protocol {
                PhoneSyncProtocol::V2 => "Sync V2",
                PhoneSyncProtocol::V1 => "Sync V1",
                PhoneSyncProtocol::CloudOnly => "Cloud/Nhóm",
            };
            let prefix = if !report.warnings.is_empty() {
                "Đồng bộ chưa đầy đủ"
            } else {
                "Đã hoàn tất đồng bộ"
            };
            if report.phone_added > 0 {
                if report.cloud_added > 0 {
                    format!(
                        "{prefix} ({proto_label}): {} tin mới từ điện thoại và {} tin từ Cloud/Nhóm ({} hội thoại{discover_note}).{warning_note}",
                        report.phone_added, report.cloud_added, report.active_threads
                    )
                } else {
                    format!(
                        "{prefix} ({proto_label}): {} tin mới từ điện thoại ({} hội thoại{discover_note}).{warning_note}",
                        report.phone_added, report.active_threads
                    )
                }
            } else if report.cloud_added > 0 {
                format!(
                    "{prefix} ({proto_label}): điện thoại đã xác nhận, không có tin mới (đã cập nhật mới nhất) · {} tin mới từ Cloud/Nhóm ({} hội thoại{discover_note}).{warning_note}",
                    report.cloud_added, report.active_threads
                )
            } else {
                format!(
                    "{prefix} ({proto_label}): điện thoại đã xác nhận, không có tin nhắn mới (dữ liệu đã cập nhật mới nhất, {} hội thoại{discover_note}).{warning_note}",
                    report.active_threads
                )
            }
        }
        PhoneSyncProtocol::CloudOnly => {
            let err_detail = report.error.as_deref().or(phone_error);
            let cloud_count = report.cloud_added.max(report.added);
            if let Some(err) = err_detail {
                if cloud_count > 0 {
                    let prefix = if !report.warnings.is_empty() {
                        "Đồng bộ chưa đầy đủ"
                    } else {
                        "Đã hoàn tất Cloud/Nhóm"
                    };
                    format!(
                        "{prefix}: {cloud_count} tin mới từ Cloud/Nhóm ({} hội thoại{discover_note}). Không đồng bộ được từ điện thoại: {err}{warning_note}",
                        report.active_threads
                    )
                } else {
                    format!("⚠️ Đồng bộ thất bại: {err}{warning_note}")
                }
            } else {
                let prefix =
                    if !report.warnings.is_empty() { "Đồng bộ chưa đầy đủ" } else { "Đã hoàn tất" };
                format!(
                    "{prefix} đồng bộ Cloud/Nhóm: {cloud_count} tin mới ({} hội thoại{discover_note}).{warning_note}",
                    report.active_threads
                )
            }
        }
    }
}
