//! What the user is told about reading messages over from the phone.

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
