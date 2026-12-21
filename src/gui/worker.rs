type PersistedMessageFingerprint = (String, String, String, String, String, i64, bool, String);

type KnownThreadSnapshot = (String, u64, Vec<(String, String, bool)>);

use super::*;
use crate::login_attempt::ATTEMPTS as LOGIN_ATTEMPTS;

pub(super) static KNOWN_THREADS: std::sync::Mutex<KnownThreadSnapshot> =
    std::sync::Mutex::new((String::new(), 0, Vec::new()));

pub(super) static VANISH_THREADS: std::sync::Mutex<(String, u64, Vec<String>)> =
    std::sync::Mutex::new((String::new(), 0, Vec::new()));

static RECEIVE_BETA_UPDATES: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(crate) fn set_receive_beta_updates(enabled: bool) {
    RECEIVE_BETA_UPDATES.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn receive_beta_updates() -> bool {
    RECEIVE_BETA_UPDATES.load(std::sync::atomic::Ordering::Relaxed)
}

/// True when `s` belongs to the currently active account in `account_manager::active_uin()`.
pub(super) fn session_matches_active(s: &Session) -> bool {
    let uin = s.login.as_ref().map(|l| l.uin.as_str()).unwrap_or_default();
    !uin.is_empty() && uin == crate::account_manager::active_uin()
}

/// Download, decrypt, and import a single Sync V2 message batch (`batchType == 1`),
/// releasing `inflight` before emitting UI updates.
async fn process_sync_v2_msg_batch(
    s: &Session,
    uin: &str,
    sync_id: &str,
    url: &str,
    is_last: bool,
    (gui_tx, ctx): (&GuiTx, &egui::Context),
    inflight: Option<crate::history_sync::SyncV2InflightGuard>,
) {
    let note = "📥 Đang tải và giải mã gói tin nhắn từ điện thoại…".to_string();
    if session_matches_active(s) {
        let _ = gui_tx.send(GuiEvent::StatusUpdate(note));
        ctx.request_repaint();
    }

    crate::logger::log_sync(&format!("batch msg về: sync={} last={}", sync_id, is_last));
    match crate::history_sync::import_sync_v2_messages_inner(s, url, Some(sync_id), is_last).await {
        Ok(count) => {
            let total = inflight.as_ref().map_or_else(
                || crate::history_sync::add_sync_v2_imported_count(count),
                |g| g.record_imported(count),
            );
            crate::logger::log_sync(&format!(
                "msg OK: sync={} count={} total={} last={}",
                sync_id, count, total, is_last
            ));
            if is_last {
                crate::history_sync::mark_sync_v2_last_seen();
            }
            drop(inflight);
            let fin = format!(
                "📥 Đã giải mã {total} tin nhắn (+{count} tin) từ điện thoại…"
            );
            if session_matches_active(s) {
                let epoch = crate::account_manager::account_epoch();
                let _ = gui_tx.send(GuiEvent::StatusUpdate(fin));
                let updated = load_hydrated_threads_for_account(uin, 50);
                if session_matches_activation(s, uin, epoch) {
                    let _ = gui_tx.send(GuiEvent::SyncThreadsUpdated {
                        account: uin.to_string(),
                        epoch,
                        threads: updated,
                    });
                }
            }
        }
        Err(e) => {
            let err_str = e.to_string();
            let err_lower = err_str.to_lowercase();
            let reason = if err_lower.contains("metadata")
                || err_lower.contains("session record")
                || err_lower.contains("khóa phiên")
            {
                crate::sync_state::SyncFailureReason::SessionRecordTimeout
            } else if err_lower.contains("http")
                || err_lower.contains("timeout")
                || err_lower.contains("tải")
                || err_lower.contains("connect")
                || err_lower.contains("dns")
            {
                crate::sync_state::SyncFailureReason::BatchTimeout
            } else {
                crate::sync_state::SyncFailureReason::CryptoError
            };
            let _ = crate::sync_state::SyncSessionRegistry::global().with_session_mut(
                sync_id,
                |st| {
                    st.record_batch_import_failure(reason);
                },
            );
            drop(inflight);
            crate::logger::log_sync(&format!("msg FAIL: sync={} err={}", sync_id, err_str));
            let err = format!("⚠️ Lỗi giải mã tin nhắn Sync v2 ({sync_id}): {err_str}");
            if session_matches_active(s) {
                let _ = gui_tx.send(GuiEvent::StatusUpdate(err));
            }
        }
    }
    ctx.request_repaint();
}

/// Route typed [`crate::chat::SyncControlEventV2`] control events into [`crate::sync_state::SyncSessionRegistry`],
/// process `batchType == 2` (`MetadataEmbedded`) before `batchType == 1` (`Message`),
/// and wire `BackupReady.checksum` for V1 fallback.
pub(super) async fn handle_mobile_sync_controls(
    mut events: Vec<crate::chat::SyncControlEventV2>,
    s: Session,
    gui_tx: GuiTx,
    ctx: egui::Context,
    trigger_sync_on_login: bool,
) {
    use crate::chat::SyncControlEventV2;
    use crate::sync_state::SyncSessionRegistry;

    if events.is_empty() || !session_matches_active(&s) {
        return;
    }
    let uin = s
        .login
        .as_ref()
        .map(|l| l.uin.as_str())
        .unwrap_or_default()
        .to_string();

    events.sort_by_key(|ev| match ev {
        SyncControlEventV2::SyncV2Batch {
            batch_type: 2,
            idx,
            ..
        } => (0u8, idx.unwrap_or(0)),
        SyncControlEventV2::SyncV2Batch {
            batch_type: 1,
            idx,
            ..
        } => (2u8, idx.unwrap_or(u32::MAX)),
        SyncControlEventV2::SyncV2EmptyDone { .. } => (3u8, u32::MAX),
        _ => (1u8, 0u32),
    });

    for sync_ev in events {
        if !session_matches_active(&s) {
            return;
        }
        let _batch_inflight_pre = matches!(
            sync_ev,
            SyncControlEventV2::SyncV2Batch {
                batch_type: 1 | 2,
                ..
            }
        )
        .then(crate::history_sync::SyncV2InflightGuard::enter);
        let (duplicate_v2_error, had_prior_502) = match &sync_ev {
            SyncControlEventV2::SyncV2Error {
                sync_id,
                idx,
                is_last,
                ..
            } if !sync_id.is_empty() => SyncSessionRegistry::global()
                .with_session(sync_id, |st| {
                    let dup = st.step().is_terminal()
                        || idx.is_some_and(|batch_idx| {
                            st.responsed_batch_ids().contains(&batch_idx)
                                && (!*is_last || st.total_batches().is_some())
                        });
                    let prior_502 = st.last_error_code() == Some(502);
                    (dup, prior_502)
                })
                .unwrap_or((false, false)),
            _ => (false, false),
        };
        let _ = SyncSessionRegistry::global().apply_control_event(&sync_ev);

        match sync_ev {
            SyncControlEventV2::TransferAfterLogin { temp_key } => {
                crate::history_sync::set_latest_mobile_temp_key(&temp_key);
                if trigger_sync_on_login {
                    let known = crate::chat::load_threads_cache_for(&uin);
                    let origin = crate::account_manager::active_stamp();
                    if let (Some(wtx), true) = (WORKER_TX.get(), origin.uin == uin) {
                        let _ = wtx.send(WorkerCmd::SyncPhoneMessages {
                            origin,
                            threads: known,
                            send_phone_prompt: false,
                        });
                    }
                }
            }
            SyncControlEventV2::WaitingConfirmOnPhone { sync_id } => {
                if !sync_id.is_empty()
                    && crate::history_sync::active_v2_sync_id().as_deref()
                        != Some(sync_id.as_str())
                {
                    crate::logger::log_sync(&format!(
                        "bỏ qua WaitingConfirmOnPhone session cũ: sync={sync_id}"
                    ));
                    continue;
                }
                let note = "📲 Đang chờ bạn bấm 'Đồng bộ' trên màn hình Zalo điện thoại…".to_string();
                if session_matches_active(&s) {
                    let _ = gui_tx.send(GuiEvent::StatusUpdate(note));
                    ctx.request_repaint();
                }
            }
            SyncControlEventV2::SyncV2MobileActive { sync_id } => {
                if !sync_id.is_empty()
                    && crate::history_sync::active_v2_sync_id().as_deref()
                        != Some(sync_id.as_str())
                {
                    continue;
                }
                crate::logger::log_sync(&format!("phone active (status=1): sync={sync_id}"));
                let note = "📱 Zalo trên điện thoại đã tiếp tục đồng bộ tin nhắn…".to_string();
                if session_matches_active(&s) {
                    let _ = gui_tx.send(GuiEvent::StatusUpdate(note));
                    ctx.request_repaint();
                }
            }
            SyncControlEventV2::MobileBusyRestoring { sync_id } => {
                if let Some(ref sid) = sync_id {
                    let active = crate::history_sync::active_v2_sync_id();
                    if active.is_none() || (!sid.is_empty() && active.as_deref() != Some(sid.as_str())) {
                        continue;
                    }
                }
                let note = if trigger_sync_on_login {
                    "⚠️ Điện thoại đang bận sao lưu/khôi phục phiên trước — hãy mở Zalo trên điện thoại xác nhận hoặc thử lại sau ít phút".to_string()
                } else {
                    "⏳ Điện thoại đang nén và chuẩn bị dữ liệu tin nhắn…".to_string()
                };
                if sync_id.is_none()
                    && crate::history_sync::PHONE_SYNC_V1_REQUESTED
                        .load(std::sync::atomic::Ordering::Acquire)
                {
                    crate::history_sync::set_last_mobile_sync_status(Some(note.clone()));
                }
                if session_matches_active(&s) {
                    let _ = gui_tx.send(GuiEvent::StatusUpdate(note));
                    ctx.request_repaint();
                }
            }
            SyncControlEventV2::UserConfirmed { sync_id, .. } => {
                if let Some(ref sid) = sync_id {
                    let active = crate::history_sync::active_v2_sync_id();
                    if active.is_none() || (!sid.is_empty() && active.as_deref() != Some(sid.as_str())) {
                        continue;
                    }
                }
                let note = "📲 Điện thoại đã xác nhận đồng bộ — đang nén và đóng gói tin nhắn…".to_string();
                if sync_id.is_none()
                    && crate::history_sync::PHONE_SYNC_V1_REQUESTED
                        .load(std::sync::atomic::Ordering::Acquire)
                {
                    crate::history_sync::set_last_mobile_sync_status(Some(note.clone()));
                }
                if session_matches_active(&s) {
                    let _ = gui_tx.send(GuiEvent::StatusUpdate(note));
                    ctx.request_repaint();
                }
            }
            SyncControlEventV2::UserRejected { sync_id } => {
                if let Some(ref sid) = sync_id {
                    let active = crate::history_sync::active_v2_sync_id();
                    if active.is_none() || (!sid.is_empty() && active.as_deref() != Some(sid.as_str())) {
                        continue;
                    }
                }
                let note = "⚠️ Bạn đã từ chối yêu cầu đồng bộ tin nhắn trên điện thoại".to_string();
                if sync_id.is_none()
                    && crate::history_sync::PHONE_SYNC_V1_REQUESTED
                        .load(std::sync::atomic::Ordering::Acquire)
                {
                    crate::history_sync::set_last_mobile_sync_status(Some(note.clone()));
                }
                if session_matches_active(&s) {
                    let _ = gui_tx.send(GuiEvent::StatusUpdate(note));
                    ctx.request_repaint();
                }
            }
            SyncControlEventV2::UserCancelled { sync_id } => {
                if let Some(ref sid) = sync_id {
                    let active = crate::history_sync::active_v2_sync_id();
                    if active.is_none() || (!sid.is_empty() && active.as_deref() != Some(sid.as_str())) {
                        continue;
                    }
                }
                let note = "Đã hủy đồng bộ tin nhắn trên điện thoại".to_string();
                if sync_id.is_none()
                    && crate::history_sync::PHONE_SYNC_V1_REQUESTED
                        .load(std::sync::atomic::Ordering::Acquire)
                {
                    crate::history_sync::set_last_mobile_sync_status(Some(note.clone()));
                }
                if session_matches_active(&s) {
                    let _ = gui_tx.send(GuiEvent::StatusUpdate(note));
                    ctx.request_repaint();
                }
            }
            SyncControlEventV2::MobileLowStorage { sync_id } => {
                if (!sync_id.is_empty()
                    && crate::history_sync::active_v2_sync_id().as_deref()
                        != Some(sync_id.as_str()))
                    || (sync_id.is_empty()
                        && !crate::history_sync::PHONE_SYNC_RUNNING
                            .load(std::sync::atomic::Ordering::Relaxed))
                {
                    continue;
                }
                crate::logger::log_sync(&format!("mobile low storage (status=9): sync={sync_id}"));
                let note = "⚠️ Điện thoại không đủ dung lượng trống để đóng gói tin nhắn".to_string();
                if session_matches_active(&s) {
                    let _ = gui_tx.send(GuiEvent::StatusUpdate(note));
                    ctx.request_repaint();
                }
            }
            SyncControlEventV2::MobileLogout { sync_id } => {
                if (!sync_id.is_empty()
                    && crate::history_sync::active_v2_sync_id().as_deref()
                        != Some(sync_id.as_str()))
                    || (sync_id.is_empty()
                        && !crate::history_sync::PHONE_SYNC_RUNNING
                            .load(std::sync::atomic::Ordering::Relaxed))
                {
                    continue;
                }
                crate::logger::log_sync(&format!("mobile logout (status=10): sync={sync_id}"));
                let note = "⚠️ Zalo trên điện thoại đã đăng xuất trong khi đồng bộ".to_string();
                if session_matches_active(&s) {
                    let _ = gui_tx.send(GuiEvent::StatusUpdate(note));
                    ctx.request_repaint();
                }
            }
            SyncControlEventV2::BackupReady {
                url,
                file_name,
                encrypted_key,
                checksum,
            } => {
                if !crate::history_sync::mark_backup_url_seen(&url) {
                    crate::logger::log_sync(&format!("bỏ qua BackupReady trùng: {file_name}"));
                    continue;
                }
                let status_dl = format!("📥 Đang tải và giải mã gói đồng bộ tin nhắn ({file_name})…");
                crate::history_sync::set_last_mobile_sync_status(Some(status_dl.clone()));
                if session_matches_active(&s) {
                    let _ = gui_tx.send(GuiEvent::StatusUpdate(status_dl));
                    ctx.request_repaint();
                }

                let v1_guard = crate::history_sync::SyncV2InflightGuard::enter();
                let checksum_opt = (!checksum.trim().is_empty()).then_some(checksum.as_str());
                match crate::history_sync::import_mobile_backup_container_with_checksum(
                    &s,
                    &url,
                    &encrypted_key,
                    checksum_opt,
                )
                .await
                {
                    Ok(count) => {
                        if v1_guard.is_current_run() {
                            let total = v1_guard.record_imported(count);
                            let note = format!("🎉 Đã giải mã & đồng bộ thành công {total} tin nhắn từ điện thoại vào ứng dụng!");
                            crate::history_sync::set_last_mobile_sync_status(Some(note.clone()));
                            if session_matches_active(&s) {
                                let epoch = crate::account_manager::account_epoch();
                                let _ = gui_tx.send(GuiEvent::StatusUpdate(note));
                                let updated = load_hydrated_threads_for_account(&uin, 50);
                                if session_matches_activation(&s, &uin, epoch) {
                                    let _ = gui_tx.send(GuiEvent::SyncThreadsUpdated {
                                        account: uin.clone(),
                                        epoch,
                                        threads: updated,
                                    });
                                }
                            }
                        }
                    }
                    Err(e) => {
                        if v1_guard.is_current_run() {
                            let err_note = format!("⚠️ Không thể giải mã gói đồng bộ ({file_name}): {e}");
                            crate::history_sync::set_last_mobile_sync_status(Some(err_note.clone()));
                            if session_matches_active(&s) {
                                let _ = gui_tx.send(GuiEvent::StatusUpdate(err_note));
                            }
                        }
                    }
                }
                ctx.request_repaint();
            }
            SyncControlEventV2::SyncV2Batch {
                url,
                sync_id,
                batch_type,
                idx: _,
                is_last,
            } => {
                if crate::history_sync::active_v2_sync_id().as_deref() != Some(sync_id.as_str()) {
                    if crate::history_sync::mark_stale_sync_v2_disposed(&sync_id) {
                        crate::logger::log_sync(&format!(
                            "bỏ qua + dọn 591 batch cũ: sync={} type={}",
                            sync_id, batch_type
                        ));
                        crate::socket::send_sync_ack_delete(
                            &sync_id,
                            crate::socket::SYNC_DISPOSE_OUTDATED,
                        );
                    }
                    continue;
                }

                if !crate::history_sync::mark_sync_v2_batch_seen(&sync_id, batch_type, &url) {
                    crate::logger::log_sync(&format!(
                        "bỏ qua batch trùng: sync={} type={}",
                        sync_id, batch_type
                    ));
                    continue;
                }

                let _ = SyncSessionRegistry::global()
                    .with_session_mut(&sync_id, |st| st.mark_batch_consumed(&url));

                if batch_type == 2 {
                    let inflight = crate::history_sync::SyncV2InflightGuard::enter();
                    let note = "📥 Đang giải mã thông tin phiên đồng bộ từ điện thoại…".to_string();
                    if session_matches_active(&s) {
                        let _ = gui_tx.send(GuiEvent::StatusUpdate(note));
                        ctx.request_repaint();
                    }
                    crate::logger::log_sync(&format!("batch meta về: sync={}", sync_id));
                    match crate::history_sync::import_sync_v2_meta_for_session(
                        &s,
                        Some(&sync_id),
                        &url,
                    )
                    .await
                    {
                        Ok((meta, embedded_imported)) => {
                            crate::history_sync::record_sync_v2_session(&sync_id, &meta.session_id);
                            if embedded_imported > 0 {
                                let total = inflight.record_imported(embedded_imported);
                                if session_matches_active(&s) {
                                    let epoch = crate::account_manager::account_epoch();
                                    let updated = load_hydrated_threads_for_account(&uin, 50);
                                    if session_matches_activation(&s, &uin, epoch) {
                                        let _ = gui_tx.send(GuiEvent::SyncThreadsUpdated {
                                            account: uin.clone(),
                                            epoch,
                                            threads: updated,
                                        });
                                        let _ = gui_tx.send(GuiEvent::StatusUpdate(format!(
                                            "📥 Đã giải mã {total} tin nhắn (+{embedded_imported} tin từ gói khóa phiên)…"
                                        )));
                                    }
                                }
                            } else if session_matches_active(&s) {
                                let _ = gui_tx.send(GuiEvent::StatusUpdate(
                                    "📲 Đã giải mã thông tin phiên từ điện thoại — đang chờ gói tin nhắn…".to_string(),
                                ));
                            }
                            if is_last {
                                crate::history_sync::mark_sync_v2_last_seen();
                            }
                            crate::logger::log_sync(&format!(
                                "meta OK: sync={} session={} embedded_msgs={}",
                                sync_id, meta.session_id, embedded_imported
                            ));
                            drop(inflight);
                        }
                        Err(e) => {
                            drop(inflight);
                            let _ = SyncSessionRegistry::global().with_session_mut(&sync_id, |st| {
                                st.fail_session_record(crate::sync_state::SyncFailureReason::CryptoError);
                            });
                            let err = format!("⚠️ Lỗi giải mã phiên Sync v2 ({sync_id}): {e}");
                            crate::logger::log_sync(&format!("meta FAIL: sync={} err={}", sync_id, e));
                            if session_matches_active(&s) {
                                let _ = gui_tx.send(GuiEvent::StatusUpdate(err));
                            }
                        }
                    }
                    ctx.request_repaint();
                } else if batch_type == 1 {
                    let inflight = crate::history_sync::SyncV2InflightGuard::enter();
                    let s_batch = s.clone();
                    let uin_batch = uin.clone();
                    let gui_tx_batch = gui_tx.clone();
                    let ctx_batch = ctx.clone();
                    tokio::spawn(async move {
                        process_sync_v2_msg_batch(
                            &s_batch,
                            &uin_batch,
                            &sync_id,
                            &url,
                            is_last,
                            (&gui_tx_batch, &ctx_batch),
                            Some(inflight),
                        )
                        .await;
                    });
                } else {
                    crate::logger::log_sync(&format!(
                        "batch unknown type: sync={} type={} last={}",
                        sync_id, batch_type, is_last
                    ));
                }
            }
            SyncControlEventV2::SyncV2EmptyDone { sync_id, .. } => {
                if !sync_id.is_empty()
                    && crate::history_sync::active_v2_sync_id().as_deref() != Some(sync_id.as_str())
                {
                    continue;
                }
                crate::logger::log_sync(&format!(
                    "sync v2 empty done (isLast=1, no url): sync={sync_id}"
                ));
                crate::history_sync::mark_sync_v2_last_seen();
                let fin = "🎉 Đã đồng bộ thành công (không có tin nhắn mới cần tải thêm từ điện thoại)!".to_string();
                if session_matches_active(&s) {
                    let _ = gui_tx.send(GuiEvent::StatusUpdate(fin));
                    ctx.request_repaint();
                }
            }
            SyncControlEventV2::SyncV2MobileIdle { sync_id } => {
                if !sync_id.is_empty()
                    && crate::history_sync::active_v2_sync_id().as_deref() != Some(sync_id.as_str())
                {
                    continue;
                }
                if !sync_id.is_empty() {
                    let sid_wake = sync_id.clone();
                    let _ = SyncSessionRegistry::global()
                        .with_session_mut(&sid_wake, |st| st.mark_wakeup_sent());
                    tokio::spawn(async move {
                        let res = crate::socket::send_mobile_wakeup_and_wait(&sid_wake).await;
                        crate::logger::log_sync(&format!(
                            "phone idle (status=2): sync={sid_wake} wakeup_592_ok={}",
                            res.is_ok()
                        ));
                    });
                }
                let note = "📱 Zalo trên điện thoại đang tạm nghỉ (nền) — hãy giữ màn hình Zalo trên điện thoại mở để tiếp tục gửi tin nhắn…".to_string();
                if session_matches_active(&s) {
                    let _ = gui_tx.send(GuiEvent::StatusUpdate(note));
                    ctx.request_repaint();
                }
            }
            SyncControlEventV2::SyncV1Status {
                pc_name,
                public_key,
                status,
            } => {
                use crate::chat::MobileSyncV1Status;

                if !crate::history_sync::PHONE_SYNC_V1_REQUESTED
                    .load(std::sync::atomic::Ordering::Acquire)
                    || pc_name != s.computer_name
                    || crate::history_sync::get_sync_public_key().as_deref()
                        != Some(public_key.as_str())
                {
                    continue;
                }
                crate::logger::log_sync(&format!("V1 phone status: {status:?}"));
                if let MobileSyncV1Status::Failed(code) = status {
                    let note = format!("⚠️ Lỗi đồng bộ V1 từ điện thoại (mã {code})");
                    crate::history_sync::set_last_mobile_sync_status(Some(note.clone()));
                    if session_matches_active(&s) {
                        let _ = gui_tx.send(GuiEvent::StatusUpdate(note));
                        ctx.request_repaint();
                    }
                }
            }
            SyncControlEventV2::SyncV2Error {
                sync_id,
                idx,
                err,
                message,
                is_last,
            } => {
                if !sync_id.is_empty()
                    && crate::history_sync::active_v2_sync_id().as_deref() != Some(sync_id.as_str())
                {
                    if is_last || idx.is_none() || matches!(idx, Some(0 | 1)) {
                        crate::logger::log_sync(&format!(
                            "bỏ qua SyncV2Error session cũ: sync={sync_id} idx={idx:?} err={err} last={is_last}"
                        ));
                    }
                    continue;
                }
                if sync_id.is_empty()
                    && !crate::history_sync::PHONE_SYNC_RUNNING
                        .load(std::sync::atomic::Ordering::Relaxed)
                {
                    continue;
                }
                if duplicate_v2_error {
                    continue;
                }
                if err != 502 || !had_prior_502 || is_last {
                    crate::logger::log_sync(&format!(
                        "sync v2 error: sync={sync_id} idx={idx:?} err={err} last={is_last} msg={message}"
                    ));
                }
                let sync_running = crate::history_sync::PHONE_SYNC_RUNNING
                    .load(std::sync::atomic::Ordering::Relaxed);
                let total = crate::history_sync::sync_v2_imported_count();
                if let Some(note) = crate::history_sync::v2_error_status_note(
                    err,
                    is_last,
                    total,
                    sync_running,
                    had_prior_502,
                    &message,
                )
                .filter(|_| session_matches_active(&s))
                {
                    let _ = gui_tx.send(GuiEvent::StatusUpdate(note));
                    ctx.request_repaint();
                }
            }
        }
    }
}

/// A batch is written only while its account is still the active one.
fn persist_batch_is_active(batch: &crate::persist_queue::PersistBatch) -> bool {
    crate::account_manager::is_safe_uin(&batch.uin)
        && batch.uin == crate::account_manager::active_uin()
        && batch.epoch == crate::account_manager::account_epoch()
}

pub enum WorkerCmd {
    /// "Thử lại" on the connection banner: reconnect the active socket at once if it is still
    /// waiting out the backoff `ticket` names (see [`crate::connection_state::retry_applies`]).
    ReconnectNow {
        ticket: crate::connection_state::RetryTicket,
    },
    /// Select a Desktop backup without blocking the GUI.
    PickDesktopBackup {
        operation: std::sync::Arc<BackupOperation>,
    },
    /// Recover a verified key from the locally signed-in Zalo app.
    RecoverDesktopBackupKey {
        path: std::path::PathBuf,
        operation: std::sync::Arc<BackupOperation>,
    },
    /// Import a Desktop backup for the active account.
    ImportDesktopBackup {
        path: std::path::PathBuf,
        key: zeroize::Zeroizing<String>,
        operation: std::sync::Arc<BackupOperation>,
    },
    /// Read OS authorization without prompting.
    ReadNotificationAuthorization {
        request_id: u64,
    },
    /// Request OS authorization following an explicit Settings click.
    RequestNotificationAuthorization {
        request_id: u64,
    },
    RequestQr,
    /// Start a QR login after `origin`'s session expired; dropped when another activation took
    /// over meanwhile, or a QR login is already running.
    ReloginAfterExpiry {
        origin: crate::account_manager::AccountStamp,
    },
    LoginPassword {
        phone: String,
        pass: String,
    },
    RefreshThreads,
    RefreshThreadsManual,
    PollMessages {
        account_uin: String,
        epoch: u64,
        known_threads: Vec<(String, String, bool)>,
    },
    LoadLocalHistory(LocalHistoryRequest),
    /// Load the stored block joining a message that is not in RAM to the GUI's rows (4c.2).
    LoadAroundMessage {
        request: crate::history_jump::JumpRequest,
        /// Storage ids of the GUI's oldest dated messages, oldest first.
        anchors: Vec<String>,
    },
    LoadGroupHistory {
        group_id: String,
        is_group: bool,
        /// Messages the GUI already holds. SQLite is read `have + 300` deep, so each
        /// "Tải thêm" reaches further back instead of re-reading the same newest 500.
        have: usize,
        /// `true` when triggered by an explicit user click ("Tải thêm" / "Đồng bộ"),
        /// `false` for background auto-hydration on thread open.
        user_initiated: bool,
    },
    /// Page group / Cloud history back from the server into SQLite: (id, name, is_group).
    SyncHistory {
        threads: Vec<(String, String, bool)>,
    },
    /// Report sends of `origin` that were in flight when the app last stopped (E5): those
    /// already stored are dropped, the rest, and earlier failures the GUI has not acknowledged,
    /// come back as `SendFailed` and are never resent.
    ReconcileOutbox {
        origin: crate::account_manager::AccountStamp,
    },
    SendMessage {
        origin: crate::account_manager::AccountStamp,
        /// Client ID of the local echo, `None` when the sender shows none.
        client_id: Option<u64>,
        to_id: String,
        text: String,
        is_group: bool,
    },
    /// An auto-reply (E6): always the plain text send (never a link card, whatever the text
    /// holds), with no local echo, and a failure is only logged, never restored into a composer
    /// or draft.
    SendAutoReply {
        origin: crate::account_manager::AccountStamp,
        turn: PollGen,
        to_id: String,
        text: String,
        is_group: bool,
    },
    SendQuote {
        origin: crate::account_manager::AccountStamp,
        client_id: u64,
        to_id: String,
        text: String,
        quoted: ChatMessage,
        is_group: bool,
    },
    Forward {
        origin: crate::account_manager::AccountStamp,
        target_id: String,
        target_is_group: bool,
        msg: ChatMessage,
        target_name: String,
    },
    React {
        origin: crate::account_manager::AccountStamp,
        to_id: String,
        is_group: bool,
        msg: ChatMessage,
        reaction: String,
    },
    DeleteForMe {
        origin: crate::account_manager::AccountStamp,
        to_id: String,
        is_group: bool,
        msg: ChatMessage,
    },
    RecallMessage {
        origin: crate::account_manager::AccountStamp,
        to_id: String,
        is_group: bool,
        msg: ChatMessage,
    },
    /// Sửa tin (WaveA3): recall tin cũ rồi gửi tin mới; worker báo
    /// `GuiEvent::MessageEdited` để GUI gắn cờ + lưu bản cũ.
    EditMessageCommit {
        origin: crate::account_manager::AccountStamp,
        to_id: String,
        is_group: bool,
        old_msg: ChatMessage,
        new_text: String,
    },
    SendSticker {
        origin: crate::account_manager::AccountStamp,
        to_id: String,
        sticker_id: u64,
        cate_id: u64,
        sticker_type: u32,
        is_group: bool,
    },
    /// Open a native picker and queue the chosen files in the composer.
    PickAttachments {
        origin: crate::account_manager::AccountStamp,
        mode: super::attachments::PickMode,
    },
    NoteHistory {
        request: crate::note_history::HistoryRequest,
        job: crate::note_history::HistoryJob,
    },
    PersonalTask {
        request: crate::task_work::TaskRequest,
        job: crate::task_work::TaskJob,
    },
    NoteReminder {
        request: crate::note_reminder_work::ReminderRequest,
        job: crate::note_reminder_work::ReminderJob,
    },
    ResolveNoteFile {
        task: bool,
        permit: crate::note_image_work::ImagePermit,
        account: String,
        nonce: u64,
        relative: String,
    },
    LoadNoteImage {
        task: bool,
        permit: crate::note_image_work::ImagePermit,
        account: String,
        nonce: u64,
        relative: String,
    },
    LoadNotePreviews {
        task: bool,
        permit: crate::note_image_work::ImagePermit,
        account: String,
        nonce: u64,
        paths: Vec<String>,
    },
    PickNoteAttachments {
        task: bool,
        account: String,
        nonce: u64,
        mode: super::attachments::PickMode,
        paths: Option<Vec<std::path::PathBuf>>,
        clipboard_image: bool,
    },
    /// Decode previews for already-known paths (clipboard file list, drag-and-drop).
    PrepareAttachments {
        origin: crate::account_manager::AccountStamp,
        paths: Vec<std::path::PathBuf>,
    },
    /// Upload and send queued files one after another. Still photos are moved together to
    /// the first photo's position (see `attachments::album_send_order`) so they form one
    /// album; everything else keeps its order. `caption` goes on the first photo, or, when
    /// the queue has no photo, is sent as a text message after the files.
    SendAttachments {
        origin: crate::account_manager::AccountStamp,
        to_id: String,
        is_group: bool,
        paths: Vec<std::path::PathBuf>,
        caption: String,
        original_hd: bool,
    },
    TriggerScreenshot {
        origin: crate::account_manager::AccountStamp,
    },
    SendVoice {
        origin: crate::account_manager::AccountStamp,
        to_id: String,
        is_group: bool,
        voice_path: std::path::PathBuf,
        voice_dir: Option<std::path::PathBuf>,
        mime: String,
        duration_secs: u64,
    },
    SendTyping {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        is_group: bool,
    },
    FetchStickerImage {
        /// Media scope of the GUI that asked: the account whose folders receive the image.
        scope: std::sync::Arc<BackupMediaScope>,
        key: String,
        url: String,
    },
    /// Decode a restored image for the originating account's cache generation.
    FetchBackupImage {
        scope: std::sync::Arc<BackupMediaScope>,
        key: String,
        media_id: String,
    },
    FetchZInstantCard {
        msg_id: String,
        url: String,
        base_card: crate::chat::OaRichCard,
    },
    /// Fetch and stitch a cookieless OpenStreetMap raster preview centered on `(lat, lon)`.
    FetchMapPreview {
        key: String,
        lat: f64,
        lon: f64,
        zoom: u8,
        width: u32,
        height: u32,
    },
    FetchStickerStore,
    FetchStickerPack {
        cate_id: u64,
        name: String,
    },
    SearchStickers {
        keyword: String,
    },
    SuggestComposerStickers {
        keyword: String,
    },
    ParseLinkPreview {
        origin: crate::account_manager::AccountStamp,
        url: String,
    },
    TranslateMessage {
        thread_id: String,
        msg_id: String,
        text: String,
        target_lang: String,
        /// Nguồn do user chọn ("auto" = heuristic), đi kèm để worker báo đúng.
        source_lang: String,
        /// Generation do GUI cấp, tăng mỗi lần bấm Dịch trên cùng tin.
        generation: u64,
    },
    LookupPhone {
        phone: String,
    },
    StartCall {
        origin: crate::account_manager::AccountStamp,
        partner_id: String,
        partner_name: String,
        partner_avatar: Option<String>,
        is_video: bool,
        is_group: bool,
    },
    AnswerCall {
        origin: crate::account_manager::AccountStamp,
        /// The engine call id shown on screen; `None` answers whatever call is ringing.
        call_id: Option<i64>,
        accept: bool,
        cam_start_off: bool,
    },
    SetCallMediaState {
        origin: crate::account_manager::AccountStamp,
        is_on_mic: bool,
        is_on_cam: bool,
    },
    InviteGroupCallMembers {
        origin: crate::account_manager::AccountStamp,
        user_ids: Vec<String>,
    },
    EndCall,
    AddFriend {
        origin: crate::account_manager::AccountStamp,
        user_id: String,
        user_name: String,
    },
    CheckFriendStatus {
        origin: crate::account_manager::AccountStamp,
        user_id: String,
    },
    AcceptFriend {
        origin: crate::account_manager::AccountStamp,
        user_id: String,
        user_name: String,
    },
    RejectFriend {
        origin: crate::account_manager::AccountStamp,
        user_id: String,
        user_name: String,
    },
    UndoFriend {
        origin: crate::account_manager::AccountStamp,
        user_id: String,
        user_name: String,
    },
    PersistThreads(crate::persist_queue::PersistBatch),
    /// The GUI showed these message reminders of `origin`: remove them (E7/W3).
    AckReminders {
        origin: crate::account_manager::AccountStamp,
        ids: Vec<i64>,
    },
    CheckForUpdates {
        silent: bool,
    },
    DownloadAndApplyUpdate {
        release_notes: crate::release_notes::CachedRelease,
        download_url: String,
        asset_name: String,
        target_version: String,
        expected_sha256: Option<String>,
    },
    Logout,
    /// Clear active credentials, `app_lock.json`, and all multi-account session snapshots,
    /// then sign out without preserving credentials (`Forgot passcode` flow).
    ForgetLockAndSignOutAll,
    /// Delete local message data (`zalo_history.db` + `threads_cache.json`) without
    /// touching credentials. Separate from [`WorkerCmd::Logout`] by design (#21).
    WipeLocalData,
    PinThread {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        is_group: bool,
        pin: bool,
    },
    /// Reload pinned board items for one conversation (server is the source of truth).
    RefreshBoardPins {
        thread_id: String,
        is_group: bool,
    },
    /// Fetch one group poll (`/api/poll/detail`); answered by `GuiEvent::PollDetailLoaded`.
    FetchPoll {
        origin: crate::account_manager::AccountStamp,
        poll_id: String,
    },
    /// Submit the full new selection for a poll, then re-read it. Answered by
    /// `GuiEvent::PollVoted`, followed by `GuiEvent::PollDetailLoaded` when the vote succeeded.
    VotePoll {
        origin: crate::account_manager::AccountStamp,
        poll_id: String,
        option_ids: Vec<i64>,
    },
    /// Pin/unpin a single chat message through the group-board API (#119 follow-up).
    PinMessage {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        is_group: bool,
        msg: crate::chat::ChatMessage,
        pin: bool,
        /// Board topic id, required to unpin a previously pinned message.
        topic_id: String,
        /// Call number echoed in [`GuiEvent::MessagePinResult`].
        seq: u64,
    },
    MarkThreadUnread {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        is_group: bool,
        unread: bool,
    },
    MuteThread {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        is_group: bool,
        duration_sec: i64,
        mute: bool,
    },
    HideThread {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        is_group: bool,
        hide: bool,
    },
    /// Toggle `archivedChatStatus` (`split_priority_inbox`) via `/api/setting/update`.
    SetSplitPriorityInbox {
        uin: String,
        activation_gen: u64,
        enabled: bool,
        previous: bool,
        op_seq: u64,
    },
    /// Move a conversation between "Ưu tiên" and "Khác" via `/api/archivedchat/update`.
    UpdateArchivedThread {
        uin: String,
        activation_gen: u64,
        thread_id: String,
        is_group: bool,
        archive: bool,
        previous_archived: bool,
        version: i64,
        op_seq: u64,
    },
    /// Bật/tắt tin nhắn tự xoá local-only (`duration_sec <= 0` = tắt).
    SetThreadVanish {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        duration_sec: i64,
    },
    /// Delete a conversation's local data through the persistence queue; the result comes back
    /// as `GuiEvent::LocalThreadDeleted`.
    DeleteThreadLocal(crate::persist_queue::DeleteJob),
    /// Clear a conversation's local messages (history clear, left group) through the
    /// persistence queue; the result comes back as `GuiEvent::LocalThreadCleared`.
    ClearThreadLocal(crate::persist_queue::ClearJob),
    DeleteThread {
        origin: crate::account_manager::AccountStamp,
        op_id: u64,
        thread_id: String,
        is_group: bool,
        last_cli_msg_id: String,
    },
    /// Rời nhóm Zalo (endpoint `/api/group/leave`, cmd 11189)
    LeaveGroup {
        uin: String,
        activation_gen: u64,
        group_id: String,
        silent: bool,
    },
    FetchSocialProfile {
        permit: feed_lifecycle::FeedPermit,
        target_uid: String,
    },
    FetchGroupMembers {
        group_id: String,
    },
    FetchMySocialAvatars {
        permit: feed_lifecycle::FeedPermit,
        page: u32,
        count: u32,
    },
    FetchTimelineFeed {
        permit: feed_lifecycle::FeedPermit,
        friend_uids: Vec<String>,
        shared_media_by_uid: std::collections::HashMap<String, Vec<crate::feed::FeedMedia>>,
    },
    SyncPhoneMessages {
        origin: crate::account_manager::AccountStamp,
        threads: Vec<Thread>,
        send_phone_prompt: bool,
    },
    /// Confirm or decline a sync message session (`POST /api/syncmsg/confirm`, cmd `12111`).
    ConfirmSyncMsg {
        origin: crate::account_manager::AccountStamp,
        sync_id: String,
        confirmed: bool,
    },
    /// Cancel any active phone sync attempt and resend a fresh Sync V2/V1 request (`RESEND_REQUEST_SYNC`).
    ResendPhoneSyncRequest {
        origin: crate::account_manager::AccountStamp,
        threads: Vec<Thread>,
    },
    SetProxy {
        proxy_url: String,
    },
    /// Answer with the proxy applied to the live session (`None` = direct), for short-lived
    /// clients started outside the worker.
    QueryAppliedProxy {
        reply: std::sync::mpsc::SyncSender<Option<String>>,
    },
    /// Download an attachment for the account `origin` (checked against the live session
    /// before the transfer starts).
    DownloadFile {
        origin: crate::account_manager::AccountStamp,
        url: String,
        file_name: String,
        download_dir: String,
        backup_scope: std::sync::Arc<BackupMediaScope>,
    },
    /// Stop the attachment download `id` (from `GuiEvent::DownloadStarted`) and remove its
    /// partial file.
    CancelDownload {
        id: u64,
    },
    /// Save a photo or video into the configured user download directory
    /// (falling back to [`crate::account_manager::os_downloads_dir`]);
    /// answered with `GuiEvent::MediaSaved`.
    SaveMedia {
        url: String,
        /// Display name or title; used as the file name when it looks like one.
        file_name: String,
        download_dir: String,
        cached_path: Option<std::path::PathBuf>,
        backup_scope: std::sync::Arc<BackupMediaScope>,
    },
    /// Fetch full-resolution image bytes, decode preview, and enumerate OS printers.
    LoadPrintPreview {
        request_id: u64,
        url: String,
        fallback_url: Option<String>,
        backup_scope: std::sync::Arc<BackupMediaScope>,
    },
    /// Send decoded image payload to the OS printer off the UI thread.
    ExecuteImagePrint {
        request_id: u64,
        image_bytes: std::sync::Arc<Vec<u8>>,
        doc_name: String,
        options: crate::image_print::PrintOptions,
    },
    /// Compose the configured print page to a PNG file inside the user download directory.
    ExportPrintPagePng {
        request_id: u64,
        image_bytes: std::sync::Arc<Vec<u8>>,
        doc_name: String,
        options: crate::image_print::PrintOptions,
        download_dir: String,
    },
    /// Tải bytes tài liệu (giới hạn 10MB) + trích text xem trước trong app.
    FetchDocPreview {
        msg_id: String,
        url: String,
        file_name: String,
    },
    FetchVideoThumbnail {
        /// Media scope of the GUI that asked: the account whose cache receives the thumbnail.
        scope: std::sync::Arc<BackupMediaScope>,
        key: String,
        url: String,
    },
    SendSeen {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        is_group: bool,
        last_msg_id: String,
    },
    SwitchAccount {
        target_uin: String,
        /// Number from [`crate::account_bind::raise_switch`], echoed back to end this switch.
        seq: u64,
    },
}

static BACKUP_RUNNING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(super) static WORKER_TX: std::sync::OnceLock<tokio::sync::mpsc::UnboundedSender<WorkerCmd>> =
    std::sync::OnceLock::new();

/// The proxy applied to the live session (`Some(None)` = direct), asked from the worker.
/// `None` when the worker does not answer in time: the caller must then not connect at all.
/// Blocks; call it only from a background thread, never from the UI thread.
pub(super) fn applied_proxy_blocking() -> Option<Option<String>> {
    let (reply, answer) = std::sync::mpsc::sync_channel(1);
    WORKER_TX
        .get()?
        .send(WorkerCmd::QueryAppliedProxy { reply })
        .ok()?;
    answer.recv_timeout(Duration::from_secs(10)).ok()
}

static QR_LOGIN_ACTIVE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Cached idle auto-lock timeout in seconds (`0` suppresses non-wake watchdog repaints).
static IDLE_LOCK_TIMEOUT_SECS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

/// Update the worker watchdog's cached idle auto-lock timeout (`0` disables idle ticks).
pub(super) fn set_idle_lock_timeout_secs(secs: u64) {
    IDLE_LOCK_TIMEOUT_SECS.store(secs, std::sync::atomic::Ordering::Relaxed);
}

/// Message long-poll cursors of the current account generation.
static POLL_STATE: std::sync::LazyLock<crate::generation_cell::GenerationCell<crate::chat::PollState>> =
    std::sync::LazyLock::new(crate::generation_cell::GenerationCell::default);

/// Control long-poll cursors of the current account generation.
static CTRL_POLL_STATE: std::sync::LazyLock<crate::generation_cell::GenerationCell<crate::call::CtrlPollState>> =
    std::sync::LazyLock::new(crate::generation_cell::GenerationCell::default);

/// Start a new account generation for both long-poll cursors without waiting for a poll that
/// still holds the old ones. Call it inside the session-lock section that installs or clears
/// the session, before the new identity is published. Attachment downloads of the old
/// session are cancelled too.
fn replace_poll_generation() {
    cancel_all_downloads();
    POLL_STATE.replace(crate::chat::PollState::default());
    CTRL_POLL_STATE.replace(crate::call::CtrlPollState::default());
    crate::socket::revoke_active_owner();
}

type PollGen = std::sync::Arc<tokio::sync::Mutex<crate::chat::PollState>>;

/// Persist a poll or refresh result of `uin` (messages and the thread-list file) only while
/// its turn, the activation `(uin, epoch)` and the poll generation `gen`, is still current,
/// checked under the account storage lock (F-T7-2). Returns whether it was written.
fn persist_poll_result_if_current(gen: &PollGen, uin: &str, epoch: u64, list: &[crate::chat::Thread]) -> bool {
    let written = crate::turn::write_if_current(
        || {
            POLL_STATE.is_current(gen)
                && crate::turn::stamp_is_active(
                    &crate::account_manager::AccountStamp::new(uin, epoch),
                    &crate::account_manager::active_stamp(),
                )
        },
        || crate::chat::persist_account_threads_and_summary(uin, list, false),
    );
    match written {
        Some(Ok(_)) => true,
        Some(Err(e)) => {
            crate::logger::log_error("poll::persist", &e.to_string());
            false
        }
        None => {
            crate::logger::log_sync("poll: dropped the write of a superseded turn");
            false
        }
    }
}

/// Publish an authenticated session if `ticket` is still the newest login attempt. In one
/// session-lock section it installs the session, saves it, replaces both poll generations,
/// activates the account, resets the per-account caches, records the account snapshot and
/// sends `LoginSuccess`, so a newer login always publishes after an older one. Nothing in the
/// section awaits. Returns the account, its activation epoch and the new poll generation, or
/// `None` when the attempt was superseded (nothing changed, nothing sent).
async fn install_login(
    session: &tokio::sync::Mutex<Session>,
    ticket: crate::login_attempt::LoginTicket,
    fresh: Session,
    gui_tx: &GuiTx,
    ctx: &egui::Context,
) -> Option<(String, u64, PollGen)> {
    crate::login_attempt::publish_if_current(session, &LOGIN_ATTEMPTS, ticket, fresh, |s| {
        let _ = s.save_to_file("session.json");
        replace_poll_generation();
        let gen = POLL_STATE.current();
        let uin = active_session_uin(s);
        crate::account_manager::set_active_uin(&uin);
        reset_archived_chat_version();
        bump_mute_sync_epoch();
        crate::history_sync::reset_for_account_switch();
        if let Ok(mut kt) = KNOWN_THREADS.lock() {
            *kt = (String::new(), 0, Vec::new());
        }
        if let Ok(mut vt) = VANISH_THREADS.lock() {
            *vt = (String::new(), 0, Vec::new());
        }
        if let Err(e) = crate::account_manager::clear_expiry_after_login_in(std::path::Path::new("."), &uin) {
            crate::logger::log_error("worker::login", &format!("expiry marker not cleared: {e}"));
        }
        let _ = crate::account_manager::save_current_account_snapshot(&uin);
        crate::background_accounts::request_reconcile();
        let (name, avatar) = s
            .login
            .as_ref()
            .map(|l| (l.display_name.clone(), Some(l.avatar.clone()).filter(|a| !a.is_empty())))
            .unwrap_or_default();
        let _ = gui_tx.send(GuiEvent::ForLoginAttempt {
            attempt: ticket,
            event: Box::new(GuiEvent::LoginSuccess { name, uin: uin.clone(), avatar }),
        });
        ctx.request_repaint();
        (uin, crate::account_manager::account_epoch(), gen)
    })
    .await
}

/// Send a login progress or failure event only while `ticket` is the newest attempt, so a
/// superseded attempt cannot reset a newer one's progress or show its stale QR state. The
/// event carries the ticket, so the GUI drops it if the attempt is replaced while it is queued.
fn send_login_event(
    ticket: crate::login_attempt::LoginTicket,
    gui_tx: &GuiTx,
    ctx: &egui::Context,
    event: GuiEvent,
) {
    if LOGIN_ATTEMPTS.is_current(ticket) {
        let _ = gui_tx.send(GuiEvent::ForLoginAttempt { attempt: ticket, event: Box::new(event) });
        ctx.request_repaint();
    }
}

/// Password authentication succeeded but `getLoginInfo` failed or returned no `data`: end the
/// attempt with a fixed message (no server text). The shared session and poll generation are
/// untouched. A superseded attempt stays silent so it cannot end a newer one's progress.
fn report_login_info_missing(
    ticket: crate::login_attempt::LoginTicket,
    gui_tx: &GuiTx,
    ctx: &egui::Context,
) {
    crate::logger::log_error("gui::login_password", "login info unavailable after authentication");
    send_login_event(
        ticket,
        gui_tx,
        ctx,
        GuiEvent::LoginFailed(
            "Không lấy được thông tin tài khoản từ máy chủ. Vui lòng thử đăng nhập lại.".into(),
        ),
    );
}

/// True while the login that installed poll generation `gen` for `uin` at `epoch` still owns
/// the shared session. Generations change only under the session lock, so both are read there.
async fn login_still_current(
    session: &tokio::sync::Mutex<Session>,
    gen: &PollGen,
    uin: &str,
    epoch: u64,
) -> bool {
    let s = session.lock().await;
    POLL_STATE.is_current(gen) && session_matches_activation(&s, uin, epoch)
}

static QR_COOLDOWN_UNTIL: std::sync::OnceLock<std::sync::Mutex<Option<std::time::Instant>>> =
    std::sync::OnceLock::new();

fn qr_cooldown_remaining_secs() -> Option<u64> {
    let lock = QR_COOLDOWN_UNTIL.get_or_init(|| std::sync::Mutex::new(None));
    let mut guard = lock.lock().ok()?;
    let until = (*guard)?;
    let now = std::time::Instant::now();
    if until > now {
        Some((until - now).as_secs().max(1))
    } else {
        *guard = None;
        None
    }
}

fn set_qr_cooldown(secs: u64) {
    let lock = QR_COOLDOWN_UNTIL.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut guard) = lock.lock() {
        *guard = Some(std::time::Instant::now() + std::time::Duration::from_secs(secs.max(1)));
    }
}

fn build_qr_color_image(q: &crate::qr::QrLogin) -> Option<egui::ColorImage> {
    if let Some(payload) = q.payload() {
        if let Ok(code) = qrcode::QrCode::new(payload.as_bytes()) {
            let w = code.width();
            let quiet_zone = 4;
            let total_w = w + quiet_zone * 2;
            let mut pixels = Vec::with_capacity(total_w * total_w * 4);
            for y in 0..total_w {
                for x in 0..total_w {
                    let in_qr = x >= quiet_zone
                        && x < quiet_zone + w
                        && y >= quiet_zone
                        && y < quiet_zone + w;
                    let dark = in_qr
                        && (code[(x - quiet_zone, y - quiet_zone)] == qrcode::Color::Dark);
                    let c = if dark {
                        [15, 23, 42, 255]
                    } else {
                        [255, 255, 255, 255]
                    };
                    pixels.extend_from_slice(&c);
                }
            }
            return Some(egui::ColorImage::from_rgba_unmultiplied(
                [total_w, total_w],
                &pixels,
            ));
        }
    }
    if let Some(b64_raw) = q.base64_png.as_deref() {
        use base64::{engine::general_purpose::STANDARD as B64, Engine};
        let b64 = b64_raw
            .trim()
            .strip_prefix("data:image/png;base64,")
            .unwrap_or(b64_raw.trim());
        if let Ok(bytes) = B64.decode(b64) {
            if let Ok(dyn_img) = image::load_from_memory(&bytes) {
                let rgba = dyn_img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                return Some(egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()));
            }
        }
    }
    None
}

pub(super) fn extract_msg_id(resp: &serde_json::Value) -> String {
    resp.get("data")
        .and_then(|d| d.get("msgId"))
        .and_then(|v| match v {
            serde_json::Value::String(s) => Some(s.clone()),
            serde_json::Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
        .unwrap_or_default()
}

/// The one incoming-message hook of auto-reply, for socket and HTTP poll alike (E6): every
/// reply the gate allows is queued as a plain-text auto-reply send of `origin`.
fn auto_reply_incoming(origin: &crate::account_manager::AccountStamp, turn: &PollGen, threads: &[Thread]) {
    if SWITCH_IN_PROGRESS.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let rules = crate::auto_reply::load_rules_for(&origin.uin);
    if !rules.iter().any(|r| r.enabled) {
        return;
    }
    let now_ms = crate::login::unix_now().saturating_mul(1000);
    let mut queued = Vec::new();
    let mut gate = crate::auto_reply::gate().lock().unwrap_or_else(|e| e.into_inner());
    for t in threads {
        for m in &t.messages {
            if let Some(reply) = gate.decide_message(&origin.uin, t, m, &rules, now_ms) {
                queued.push((t.id.clone(), t.is_group, reply));
            }
        }
    }
    drop(gate);
    for (to_id, is_group, text) in queued {
        crate::logger::log_sync("auto-reply queued");
        if let Some(tx) = WORKER_TX.get() {
            let _ = tx.send(WorkerCmd::SendAutoReply { origin: origin.clone(), turn: turn.clone(), to_id, text, is_group });
        }
    }
}

/// Longest wait for a link preview inside a send when none was fetched while composing.
const LINK_PREVIEW_SEND_BUDGET: std::time::Duration = std::time::Duration::from_secs(3);

/// Shown for a send whose outcome was never seen before the app stopped.
pub(crate) const OUTBOX_UNKNOWN_TEXT: &str =
    "Ứng dụng đã tắt khi tin này đang gửi; không rõ người nhận đã nhận chưa. Nội dung được đưa lại vào ô soạn, kiểm tra rồi gửi lại nếu cần.";

/// Shown again for a failed send the GUI has not taken yet (another account was active).
pub(crate) const OUTBOX_FAILED_AGAIN_TEXT: &str =
    "Tin này chưa gửi được. Nội dung được đưa lại vào ô soạn để gửi lại nếu cần.";

/// Shown again for a send of unknown fate the GUI has not taken yet.
pub(crate) const OUTBOX_UNKNOWN_AGAIN_TEXT: &str =
    "Không rõ người nhận đã nhận tin này chưa. Nội dung được đưa lại vào ô soạn, kiểm tra rồi gửi lại nếu cần.";

/// Shown when a send could not be recorded in the outbox, so it was not sent.
pub(crate) const OUTBOX_RECORD_FAILED_TEXT: &str =
    "Không lưu được tin vào hộp thư đi nên tin chưa được gửi. Nội dung được giữ lại, thử gửi lại sau.";

/// Start writing the outbox row of a send of `origin` off the async threads; the send waits for
/// it and goes out only when the row is on disk.
fn begin_outbox(
    origin: &crate::account_manager::AccountStamp,
    client_id: u64,
    thread_id: &str,
    is_group: bool,
    text: &str,
) -> tokio::task::JoinHandle<anyhow::Result<crate::outbox::LiveSend>> {
    let db_path = crate::store::db_path_for_account(&origin.uin);
    let (uin, cid, tid, body) = (origin.uin.clone(), client_id.to_string(), thread_id.to_owned(), text.to_owned());
    tokio::task::spawn_blocking(move || {
        let store = crate::store::MessageStore::open(&db_path)?;
        crate::outbox::begin(&store.conn, &uin, &cid, &tid, is_group, &body, crate::login::unix_now())
    })
}

/// Close the outbox row of a send whose outcome is known, before the GUI hears of it: deleted
/// when the server accepted it (`failure` is `None`), otherwise kept as reported until the GUI
/// acknowledges the failure.
async fn finish_outbox(
    origin: &crate::account_manager::AccountStamp,
    entry: crate::outbox::LiveSend,
    failure: Option<crate::message_model::DeliveryState>,
) {
    let db_path = crate::store::db_path_for_account(&origin.uin);
    let done = tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        let store = crate::store::MessageStore::open(&db_path)?;
        match failure {
            None => entry.settle(&store.conn),
            Some(crate::message_model::DeliveryState::Failed) => {
                entry.report(&store.conn, crate::outbox::RowState::Failed)
            }
            Some(_) => entry.report(&store.conn, crate::outbox::RowState::Unknown),
        }
    })
    .await;
    if !matches!(done, Ok(Ok(()))) {
        crate::logger::log_error("worker::outbox", "outbox row not updated after the send");
    }
}

/// Keep the text of a send refused before it was queued (its account was not active) as a
/// `failed` outbox row of that account, so it is offered back even if the GUI, now showing
/// another account, drops the failure event.
async fn keep_dropped_send(
    origin: &crate::account_manager::AccountStamp,
    client_id: u64,
    thread_id: &str,
    is_group: bool,
    text: &str,
) {
    let db_path = crate::store::db_path_for_account(&origin.uin);
    let (cid, tid, body) = (client_id.to_string(), thread_id.to_owned(), text.to_owned());
    let kept = tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        let store = crate::store::MessageStore::open(&db_path)?;
        crate::outbox::record_failed(&store.conn, &cid, &tid, is_group, &body, crate::login::unix_now())
    })
    .await;
    if !matches!(kept, Ok(Ok(()))) {
        crate::logger::log_error("worker::outbox", "dropped send not kept in the outbox");
    }
}

/// The session to send with when a send of `origin` may still go out: the same account and
/// activation, no switch under way, and the poll generation captured with the command still
/// current (credentials not replaced meanwhile). Checked right before the request.
async fn session_for_send(
    session: &std::sync::Arc<tokio::sync::Mutex<Session>>,
    origin: &crate::account_manager::AccountStamp,
    gen: &std::sync::Arc<tokio::sync::Mutex<crate::chat::PollState>>,
) -> Option<Session> {
    let s = session.lock().await;
    if !POLL_STATE.is_current(gen) {
        crate::logger::log_error("worker::stale_account", "warning: dropped text send: session replaced");
        return None;
    }
    if stale_origin(&s, origin, "text send") {
        return None;
    }
    Some(s.clone())
}

/// What the GUI is told about an unresolved outbox row found by a reconcile.
fn outbox_report(origin: &crate::account_manager::AccountStamp, row: crate::outbox::Unresolved) -> GuiEvent {
    let (delivery, error) = match (row.state, row.interrupted) {
        (crate::outbox::RowState::Failed, _) => (crate::message_model::DeliveryState::Failed, OUTBOX_FAILED_AGAIN_TEXT),
        (_, true) => (crate::message_model::DeliveryState::DeliveryUnknown, OUTBOX_UNKNOWN_TEXT),
        (_, false) => (crate::message_model::DeliveryState::DeliveryUnknown, OUTBOX_UNKNOWN_AGAIN_TEXT),
    };
    GuiEvent::SendFailed {
        origin: origin.clone(),
        client_message_id: row.client_id,
        delivery,
        thread_id: row.thread_id,
        text: row.text,
        error: error.into(),
    }
}

/// Save `text` as the draft of `thread_id` in the account of `origin` when that thread has no
/// draft yet, so text whose send was stopped by a switch is still there when the account returns.
async fn keep_unsent_as_draft(origin: &crate::account_manager::AccountStamp, thread_id: &str, text: &str) {
    let db_path = crate::store::db_path_for_account(&origin.uin);
    let (tid, text) = (thread_id.to_owned(), text.to_owned());
    let saved = tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        let mut store = crate::store::MessageStore::open(&db_path)?;
        store.set_draft_if_blank(&tid, &text, crate::login::unix_now()).map(|_| ())
    })
    .await;
    if !matches!(saved, Ok(Ok(()))) {
        crate::logger::log_error("worker::edit", "could not keep the stopped edit text as a draft");
    }
}

/// Record a successful recall of `msg`: mark it recalled in the account DB (outgoing only) and
/// tell the GUI. Returns false when the session is no longer the active one (GUI not told).
async fn apply_recalled(origin: &crate::account_manager::AccountStamp, s: &crate::session::Session, to_id: &str, msg: &ChatMessage, gui_tx: &GuiTx) -> bool {
    if msg.is_outgoing {
        let uin = s.login.as_ref().map(|l| l.uin.as_str()).unwrap_or_default();
        let db_path = crate::store::db_path_for_account(uin);
        let (tid, mid, ts) = (to_id.to_owned(), msg.storage_message_id().to_owned(), msg.ts);
        let _ = tokio::task::spawn_blocking(move || {
            if let Ok(mut store) = crate::store::MessageStore::open(&db_path) {
                let _ = store.mark_outgoing_recalled(&tid, &mid, ts);
            }
        })
        .await;
    }
    if !session_matches_active(s) {
        return false;
    }
    let _ = gui_tx.send(GuiEvent::MessageRecalled {
        origin: origin.clone(),
        thread_id: to_id.to_owned(),
        msg_id: if msg.id.is_empty() { msg.storage_message_id().to_owned() } else { msg.id.clone() },
        ts: msg.ts,
    });
    true
}

pub(super) use crate::account_bind::SWITCH_IN_PROGRESS;

/// A new, independent session (own HTTP clients and cookie jar) with `cur`'s runtime options.
/// The running proxy carries over, as it did when the old session was reloaded in place.
fn fresh_session_like(cur: &Session) -> anyhow::Result<Session> {
    let mut fresh = Session::new(cur.verbose, cur.dump, cur.dump_raw)?;
    match cur.proxy_url.as_deref() {
        Some(p) => {
            if fresh.restore_proxy(p).is_err() {
                crate::logger::log_sync("account switch: proxy unusable, connections stay blocked");
            }
        }
        None => {
            fresh.set_proxy(None)?;
        }
    }
    Ok(fresh)
}

/// Stage a switch and load the target into `fresh`, validating it. Changes nothing live.
fn stage_and_load_switch(
    cur_uin: &str,
    target_uin: &str,
    mut fresh: Session,
) -> anyhow::Result<(crate::account_manager::StagedSwitch, Session)> {
    let staged = crate::account_manager::stage_switch_in(std::path::Path::new("."), cur_uin, target_uin)?;
    fresh.load_from_str(staged.raw(), None)?;
    crate::account_manager::validate_staged(&fresh, target_uin)?;
    Ok((staged, fresh))
}

/// The failure to report for a send dropped because its account is not active: it settles the
/// local echo if that account comes back (for instance after a failed switch).
fn dropped_send_failure(cmd: &WorkerCmd) -> Option<GuiEvent> {
    let (origin, client_id, thread_id, text) = match cmd {
        WorkerCmd::SendMessage { origin, client_id, to_id, text, .. } => {
            (origin, client_id.unwrap_or_else(crate::chat::next_client_message_id), to_id, text)
        }
        WorkerCmd::SendQuote { origin, client_id, to_id, text, .. } => (origin, *client_id, to_id, text),
        WorkerCmd::PinMessage { origin, thread_id, msg, pin, topic_id, seq, .. } => {
            return Some(GuiEvent::MessagePinResult {
                origin: origin.clone(),
                thread_id: thread_id.clone(),
                msg_id: msg.id.clone(),
                pin: *pin,
                topic_id: topic_id.clone(),
                error: Some("Tài khoản đã đổi.".into()),
                seq: *seq,
            });
        }
        WorkerCmd::VotePoll { origin, poll_id, .. } => {
            return Some(GuiEvent::PollVoted {
                origin: origin.clone(),
                poll_id: poll_id.clone(),
                result: Err("Tài khoản đã đổi.".into()),
            });
        }
        WorkerCmd::EditMessageCommit { origin, to_id, old_msg, new_text, .. } => {
            return Some(GuiEvent::EditFailed {
                origin: origin.clone(),
                thread_id: to_id.clone(),
                old_msg_id: old_msg.id.clone(),
                new_text: new_text.clone(),
                stage: crate::message_edit::EditFailStage::RecallFailed,
                reason: "account changed before the edit started".into(),
            });
        }
        WorkerCmd::SyncPhoneMessages { origin, .. } | WorkerCmd::ResendPhoneSyncRequest { origin, .. } | WorkerCmd::ConfirmSyncMsg { origin, .. } | WorkerCmd::SetThreadVanish { origin, .. } | WorkerCmd::PinThread { origin, .. } | WorkerCmd::MarkThreadUnread { origin, .. } | WorkerCmd::MuteThread { origin, .. } | WorkerCmd::HideThread { origin, .. } | WorkerCmd::AddFriend { origin, .. } | WorkerCmd::AcceptFriend { origin, .. } | WorkerCmd::RejectFriend { origin, .. } | WorkerCmd::UndoFriend { origin, .. } => {
            return Some(GuiEvent::SendProgress {
                origin: origin.clone(),
                text: "Thao tác chưa được thực hiện vì tài khoản đã đổi.".into(),
            });
        }
        WorkerCmd::DeleteThread { origin, op_id, thread_id, .. } => {
            return Some(GuiEvent::ThreadServerDeleteFailed {
                origin: origin.clone(),
                op_id: *op_id,
                thread_id: thread_id.clone(),
            });
        }
        _ => return None,
    };
    Some(stale_send_failure(origin, client_id, thread_id, text))
}

/// The failure that settles the local echo of a send refused because its account is not active.
fn stale_send_failure(origin: &crate::account_manager::AccountStamp, client_id: u64, thread_id: &str, text: &str) -> GuiEvent {
    GuiEvent::SendFailed {
        origin: origin.clone(),
        client_message_id: client_id.to_string(),
        delivery: crate::message_model::DeliveryState::Failed,
        thread_id: thread_id.to_string(),
        text: text.to_string(),
        error: "Tài khoản đã đổi, tin chưa được gửi.".into(),
    }
}

/// The account a send command was issued for, or `None` for commands that send nothing.
fn send_origin(cmd: &WorkerCmd) -> Option<&crate::account_manager::AccountStamp> {
    match cmd {
        WorkerCmd::SendMessage { origin, .. }
        | WorkerCmd::SendAutoReply { origin, .. }
        | WorkerCmd::SendQuote { origin, .. }
        | WorkerCmd::Forward { origin, .. }
        | WorkerCmd::SendSticker { origin, .. }
        | WorkerCmd::PrepareAttachments { origin, .. }
        | WorkerCmd::SendAttachments { origin, .. }
        | WorkerCmd::SendVoice { origin, .. }
        | WorkerCmd::React { origin, .. }
        | WorkerCmd::DeleteForMe { origin, .. }
        | WorkerCmd::RecallMessage { origin, .. }
        | WorkerCmd::EditMessageCommit { origin, .. }
        | WorkerCmd::PinMessage { origin, .. }
        | WorkerCmd::VotePoll { origin, .. }
        | WorkerCmd::SendTyping { origin, .. }
        | WorkerCmd::SendSeen { origin, .. }
        | WorkerCmd::SyncPhoneMessages { origin, .. }
        | WorkerCmd::ResendPhoneSyncRequest { origin, .. }
        | WorkerCmd::ConfirmSyncMsg { origin, .. }
        | WorkerCmd::SetThreadVanish { origin, .. }
        | WorkerCmd::PinThread { origin, .. }
        | WorkerCmd::MarkThreadUnread { origin, .. }
        | WorkerCmd::MuteThread { origin, .. }
        | WorkerCmd::HideThread { origin, .. }
        | WorkerCmd::DeleteThread { origin, .. }
        | WorkerCmd::AddFriend { origin, .. }
        | WorkerCmd::AcceptFriend { origin, .. }
        | WorkerCmd::RejectFriend { origin, .. }
        | WorkerCmd::UndoFriend { origin, .. }
        | WorkerCmd::CheckFriendStatus { origin, .. } => Some(origin),
        _ => None,
    }
}

/// Retry presses forwarded from the command loop to the `zpw_ws` supervisor.
static WS_RETRY_TX: std::sync::OnceLock<
    tokio::sync::mpsc::Sender<crate::connection_state::RetryTicket>,
> = std::sync::OnceLock::new();

/// The live sign-in generation (the poll generation id a GUI socket is started for); the
/// connection banner only shows the snapshot of this generation.
pub(super) fn live_link_generation() -> u64 {
    POLL_STATE.current_with_id().0
}

/// The GUI's running `zpw_ws` socket and the identity it was started for.
struct WsLink {
    rx: tokio::sync::mpsc::UnboundedReceiver<crate::socket::WsEvent>,
    status: tokio::sync::watch::Receiver<crate::socket::LinkStatus>,
    /// False once the socket task dropped its status sender (stop waiting on changes).
    status_open: bool,
    retry: std::sync::Arc<crate::socket::ReconnectSignal>,
    identity: crate::ws_supervisor::LinkIdentity,
    gen: std::sync::Arc<tokio::sync::Mutex<crate::chat::PollState>>,
}

/// How many 250 ms waits a confirmed socket rejection gives an account switch to settle in
/// the GUI before the verdict is dropped (one minute).
const SWITCH_SETTLE_POLLS: u32 = 240;

/// Confirm over HTTP a session the socket refused, and sign out only while that same
/// session (account, cookie and poll generation) is still the live one and no switch is
/// still being applied. The verdict reaches the connection banner only while `rejection` is
/// still the board's latest observation (see
/// [`crate::connection_state::ConnectionBoard::resolve_rejection`]).
async fn confirm_ws_rejection(
    session: std::sync::Arc<tokio::sync::Mutex<Session>>,
    identity: crate::ws_supervisor::LinkIdentity,
    gen: std::sync::Arc<tokio::sync::Mutex<crate::chat::PollState>>,
    rejection: Option<u64>,
    gui_tx: GuiTx,
    ctx: egui::Context,
) {
    let resolve = |ev: crate::connection_state::ConnEvent| {
        rejection.and_then(|token| {
            crate::connection_state::board().resolve_rejection_now(
                &identity.stamp(),
                identity.generation,
                token,
                &ev,
            )
        })
    };
    let still_current = |s: &Session| {
        let sek = s.zpw_sek.clone().unwrap_or_default();
        POLL_STATE.is_current(&gen)
            && session_matches_stamp(s, &identity.stamp())
            && crate::ws_supervisor::LinkIdentity::new(
                active_session_uin(s),
                identity.epoch,
                identity.generation,
                &sek,
            )
            .with_proxy(s.proxy_url.as_deref())
                == identity
    };
    let snapshot = {
        let g = session.lock().await;
        still_current(&g).then(|| g.clone())
    };
    let Some(snapshot) = snapshot else {
        return;
    };
    let verdict = snapshot.session_status().await;
    let mut action = crate::ws_supervisor::RejectionAction::Discard;
    for _ in 0..SWITCH_SETTLE_POLLS {
        let now_current = {
            let g = session.lock().await;
            still_current(&g)
        };
        action = crate::ws_supervisor::rejection_action(
            verdict,
            now_current,
            SWITCH_IN_PROGRESS.load(std::sync::atomic::Ordering::SeqCst),
        );
        if action != crate::ws_supervisor::RejectionAction::Defer {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    match action {
        crate::ws_supervisor::RejectionAction::Discard => {
            crate::logger::log_sync("WS auth rejection: account changed during the HTTP check, ignored");
        }
        crate::ws_supervisor::RejectionAction::Defer => {
            crate::logger::log_sync("WS auth rejection: account switch still pending after one minute, ignored");
        }
        crate::ws_supervisor::RejectionAction::Cooldown => {
            crate::logger::log_sync(&format!(
                "WS auth rejection not confirmed over HTTP ({verdict:?}), retrying after cooldown"
            ));
            if resolve(crate::connection_state::ConnEvent::Unavailable).is_some() {
                ctx.request_repaint();
            }
        }
        crate::ws_supervisor::RejectionAction::Expire => {
            if QR_LOGIN_ACTIVE.load(std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            let origin = identity.stamp();
            if expire_if_current_gen(&session, &origin, &gen).await {
                let _ = resolve(crate::connection_state::ConnEvent::SessionExpired);
                let _ = gui_tx.send(GuiEvent::SessionExpired {
                    origin: origin.clone(),
                    reason: "Máy chủ Zalo từ chối phiên đăng nhập (zpw_sek đã hết hạn)".into(),
                });
                ctx.request_repaint();
                if let Some(tx) = WORKER_TX.get() {
                    let _ = tx.send(WorkerCmd::ReloginAfterExpiry { origin });
                }
            }
        }
    }
}

/// Mark the live session expired and log out, but only while it still belongs to `origin` and
/// `gen` is still the live poll generation, both checked under the session lock: a failure of
/// account A never signs out account B, and a verdict about earlier credentials of the same
/// account never signs out credentials installed after the request started. Also marks A's
/// saved snapshot expired.
pub(super) async fn expire_if_current_gen(
    session: &std::sync::Arc<tokio::sync::Mutex<Session>>,
    origin: &crate::account_manager::AccountStamp,
    gen: &std::sync::Arc<tokio::sync::Mutex<crate::chat::PollState>>,
) -> bool {
    let mut sl = session.lock().await;
    if !POLL_STATE.is_current(gen) || SWITCH_IN_PROGRESS.load(std::sync::atomic::Ordering::SeqCst) {
        return false;
    }
    let live = sl.login.as_ref().map(|l| l.uin.as_str());
    if !crate::account_bind::may_act(origin, live, &crate::account_manager::active_stamp()) {
        return false;
    }
    sl.mark_expired();
    if let Some(at) = sl.expired_at {
        if let Err(e) = crate::account_manager::record_expiry_in(std::path::Path::new("."), &origin.uin, at) {
            crate::logger::log_error("worker::expire", &format!("expiry not fully recorded: {e}"));
        }
    }
    let _ = sl.save_to_file("session.json");
    LOGIN_ATTEMPTS.clear_installed(&mut sl);
    sl.logout();
    replace_poll_generation();
    true
}

/// A2 (F-T7-5): a clone of the live session for an action of the turn `turn`, or `None` when
/// that turn is over. The generation is compared in the same session-lock section the clone is
/// taken in, so a same-UIN relogin (which replaces the generation under this lock) cannot slip
/// between the check and the clone.
pub(super) async fn session_for_turn(
    session: &tokio::sync::Mutex<Session>,
    origin: &crate::account_manager::AccountStamp,
    turn: &PollGen,
    what: &str,
) -> Option<Session> {
    let sl = session.lock().await;
    if !POLL_STATE.is_current(turn) {
        crate::logger::log_error("worker::stale_turn", &format!("warning: dropped {what}: session replaced"));
        return None;
    }
    let s = sl.clone();
    drop(sl);
    (!stale_origin(&s, origin, what)).then_some(s)
}

/// True when an action stamped `origin` must not run with `s`: logs one warning naming only
/// the kind of action.
pub(super) fn stale_origin(s: &Session, origin: &crate::account_manager::AccountStamp, what: &str) -> bool {
    let session_uin = s.login.as_ref().map(|l| l.uin.as_str());
    let ok = crate::account_bind::may_act(origin, session_uin, &crate::account_manager::active_stamp())
        && !SWITCH_IN_PROGRESS.load(std::sync::atomic::Ordering::SeqCst);
    if !ok {
        crate::logger::log_error("worker::stale_account", &format!("warning: dropped {what}: account changed"));
    }
    !ok
}

pub(super) fn resp_error_code(resp: &serde_json::Value) -> Option<i64> {
    resp.get("error_code")
        .and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        })
        .filter(|c| *c != 0)
}

static MUTE_SYNC_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn bump_mute_sync_epoch() -> u64 {
    MUTE_SYNC_EPOCH.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1
}

/// Fetch `/api/social/profile/getmute`, merge into `threads`, and emit `MuteSnapshotSynced`
/// only when `getmute` succeeds (`error_code == 0`) for the currently active account and, when
/// `gen` is given, while that poll generation is still current.
pub(super) async fn sync_mute_snapshot_for_session(
    s: &Session,
    threads: &mut [crate::chat::Thread],
    gui_tx: &GuiTx,
    gen: Option<&PollGen>,
    activation_gen: u64,
) {
    let uin = s
        .login
        .as_ref()
        .map(|l| l.uin.clone())
        .unwrap_or_default();
    let mute_epoch = MUTE_SYNC_EPOCH.load(std::sync::atomic::Ordering::SeqCst);
    match crate::chat::get_mute_conversations(s).await {
        Ok(mute_resp) => {
            if let Some(code) = resp_error_code(&mute_resp) {
                crate::logger::log_error("gui::mute_sync", &format!("getmute error_code={code}"));
                return;
            }
            if MUTE_SYNC_EPOCH.load(std::sync::atomic::Ordering::SeqCst) != mute_epoch {
                return;
            }
            crate::unread::merge_mute_metadata(threads, &mute_resp);
            if session_matches_activation(s, &uin, activation_gen)
                && gen.is_none_or(|g| POLL_STATE.is_current(g))
                && MUTE_SYNC_EPOCH.load(std::sync::atomic::Ordering::SeqCst) == mute_epoch
            {
                match crate::unread::extract_mute_map(&mute_resp, crate::login::unix_now()) {
                    Some(mute_map) => {
                        let _ = gui_tx.send(GuiEvent::MuteSnapshotSynced {
                            account: uin,
                            epoch: activation_gen,
                            mute_map,
                        });
                    }
                    None => {
                        crate::logger::log_error(
                            "gui::mute_sync",
                            "getmute response missing chatEntries/groupChatEntries",
                        );
                    }
                }
            }
        }
        Err(err) => {
            crate::logger::log_error("gui::mute_sync", &format!("getmute failed: {err}"));
        }
    }
}

async fn sync_mute_snapshot_only_for_session(
    s: &Session,
    uin: &str,
    activation_gen: u64,
    gui_tx: &GuiTx,
    ctx: &egui::Context,
) -> bool {
    let mute_epoch = MUTE_SYNC_EPOCH.load(std::sync::atomic::Ordering::SeqCst);
    match crate::chat::get_mute_conversations(s).await {
        Ok(mute_resp) => {
            if let Some(code) = resp_error_code(&mute_resp) {
                crate::logger::log_error("gui::mute_sync", &format!("getmute error_code={code}"));
                return false;
            }
            if !session_matches_activation(s, uin, activation_gen) {
                return true;
            }
            if MUTE_SYNC_EPOCH.load(std::sync::atomic::Ordering::SeqCst) != mute_epoch {
                return false;
            }
            match crate::unread::extract_mute_map(&mute_resp, crate::login::unix_now()) {
                Some(mute_map) => {
                    let _ = gui_tx.send(GuiEvent::MuteSnapshotSynced {
                        account: uin.to_owned(),
                        epoch: activation_gen,
                        mute_map,
                    });
                    ctx.request_repaint();
                    true
                }
                None => {
                    crate::logger::log_error(
                        "gui::mute_sync",
                        "getmute response missing chatEntries/groupChatEntries",
                    );
                    false
                }
            }
        }
        Err(err) => {
            crate::logger::log_error("gui::mute_sync", &format!("getmute failed: {err}"));
            false
        }
    }
}

async fn resync_mute_snapshot_with_retry(
    s: &Session,
    uin: &str,
    activation_gen: u64,
    gui_tx: &GuiTx,
    ctx: &egui::Context,
) {
    for backoff_secs in [0u64, 2, 4] {
        if backoff_secs > 0 {
            tokio::time::sleep(std::time::Duration::from_secs(backoff_secs)).await;
        }
        if !session_matches_activation(s, uin, activation_gen) {
            return;
        }
        if sync_mute_snapshot_only_for_session(s, uin, activation_gen, gui_tx, ctx).await {
            return;
        }
    }
}

static ARCHIVED_CHAT_VERSION: std::sync::atomic::AtomicI64 =
    std::sync::atomic::AtomicI64::new(0);
static ARCHIVED_STATUS_EPOCH: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);
static ARCHIVED_LIST_EPOCH: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);
struct ArchivedResyncController {
    state: crate::chat::ArchivedResyncState,
    retry_abort: Option<tokio::task::AbortHandle>,
}

impl ArchivedResyncController {
    const fn new() -> Self {
        Self {
            state: crate::chat::ArchivedResyncState::new(),
            retry_abort: None,
        }
    }

    fn complete_external_snapshot(&mut self, activation_gen: u64, snapshot_version: i64) -> bool {
        let completed = self
            .state
            .complete_with_snapshot(activation_gen, snapshot_version, true);
        if completed {
            if let Some(handle) = self.retry_abort.take() {
                handle.abort();
            }
            self.state.cancel_active_retry(activation_gen);
        }
        completed
    }

    fn reset_for_activation(&mut self, activation_gen: u64) {
        if let Some(handle) = self.retry_abort.take() {
            handle.abort();
        }
        self.state.reset_for_activation(activation_gen);
    }
}

static ARCHIVED_RESYNC_CTRL: std::sync::Mutex<ArchivedResyncController> =
    std::sync::Mutex::new(ArchivedResyncController::new());

struct ArchivedStatusMutationCmd {
    uin: String,
    activation_gen: u64,
    enabled: bool,
    previous: bool,
    op_seq: u64,
}

struct ArchivedThreadMutationCmd {
    uin: String,
    activation_gen: u64,
    thread_id: String,
    is_group: bool,
    archive: bool,
    previous_archived: bool,
    version: i64,
    op_seq: u64,
}

fn reset_archived_chat_version() {
    ARCHIVED_STATUS_EPOCH.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    ARCHIVED_LIST_EPOCH.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if let Ok(mut ctrl) = ARCHIVED_RESYNC_CTRL.lock() {
        ARCHIVED_CHAT_VERSION.store(0, std::sync::atomic::Ordering::SeqCst);
        ctrl.reset_for_activation(crate::account_manager::account_epoch());
    } else {
        ARCHIVED_CHAT_VERSION.store(0, std::sync::atomic::Ordering::SeqCst);
    }
}

fn active_session_uin(s: &Session) -> String {
    s.login
        .as_ref()
        .map(|l| l.uin.clone())
        .unwrap_or_default()
}

fn session_matches_activation(s: &Session, expected_uin: &str, expected_gen: u64) -> bool {
    session_matches_stamp(s, &crate::account_manager::AccountStamp::new(expected_uin, expected_gen))
}

/// True when `s` belongs to the stamped account and that activation is still the active one.
fn session_matches_stamp(s: &Session, stamp: &crate::account_manager::AccountStamp) -> bool {
    let active = crate::account_manager::active_stamp();
    active_session_uin(s) == stamp.uin && stamp.matches(&active.uin, active.epoch)
}

async fn sync_archived_chat_status_for_session(
    s: &Session,
    gui_tx: &GuiTx,
    ctx: &egui::Context,
    gen: Option<&PollGen>,
    activation_gen: u64,
) {
    let uin = active_session_uin(s);
    if !session_matches_activation(s, &uin, activation_gen) {
        return;
    }
    let start_epoch = ARCHIVED_STATUS_EPOCH.load(std::sync::atomic::Ordering::SeqCst);
    let status_res = tokio::time::timeout(
        Duration::from_secs(15),
        crate::chat::get_archived_chat_status(s),
    )
    .await;
    match status_res {
        Ok(Ok(Some(enabled))) => {
            let current_epoch = ARCHIVED_STATUS_EPOCH.load(std::sync::atomic::Ordering::SeqCst);
            if session_matches_activation(s, &uin, activation_gen)
                && gen.is_none_or(|g| POLL_STATE.is_current(g))
                && crate::chat::is_archived_status_epoch_current(start_epoch, current_epoch)
            {
                let _ = gui_tx.send(GuiEvent::ArchivedChatStatusSynced {
                    uin,
                    activation_gen,
                    enabled,
                });
                ctx.request_repaint();
            }
        }
        Ok(Ok(None)) => {}
        Ok(Err(e)) => {
            crate::logger::log_error("gui::archived_status_sync", &e.to_string());
        }
        Err(_) => {
            crate::logger::log_error("gui::archived_status_sync", "request timed out");
        }
    }
}

async fn sync_archived_chat_list_for_session(
    s: &Session,
    gui_tx: &GuiTx,
    ctx: &egui::Context,
    gen: Option<&PollGen>,
    activation_gen: u64,
) {
    let uin = active_session_uin(s);
    if !session_matches_activation(s, &uin, activation_gen) {
        return;
    }
    let start_epoch = ARCHIVED_LIST_EPOCH.load(std::sync::atomic::Ordering::SeqCst);
    let res = tokio::time::timeout(
        Duration::from_secs(15),
        crate::chat::get_archived_chat_list(s, 0),
    )
    .await;
    match res {
        Ok(Ok(snap)) => {
            let has_items = snap.items.is_some();
            let should_emit = {
                let Ok(mut ctrl) = ARCHIVED_RESYNC_CTRL.lock() else {
                    return;
                };
                if !session_matches_activation(s, &uin, activation_gen)
                    || !gen.is_none_or(|g| POLL_STATE.is_current(g))
                    || ARCHIVED_LIST_EPOCH.load(std::sync::atomic::Ordering::SeqCst) != start_epoch
                {
                    false
                } else {
                    let cur_ver = ARCHIVED_CHAT_VERSION.load(std::sync::atomic::Ordering::SeqCst);
                    let pending_ver = ctrl.state.pending_version(activation_gen);
                    if !crate::chat::should_emit_archived_list_sync(
                        cur_ver,
                        pending_ver,
                        snap.version,
                        has_items,
                    ) {
                        false
                    } else {
                        ARCHIVED_CHAT_VERSION.fetch_max(
                            snap.version.max(0),
                            std::sync::atomic::Ordering::SeqCst,
                        );
                        if has_items {
                            ctrl.complete_external_snapshot(activation_gen, snap.version);
                        }
                        true
                    }
                }
            };
            if !should_emit {
                return;
            }
            let _ = gui_tx.send(GuiEvent::ArchivedChatListSynced {
                uin,
                activation_gen,
                items: snap.items,
                version: snap.version,
            });
            ctx.request_repaint();
        }
        Ok(Err(e)) => {
            crate::logger::log_error("gui::archived_list_sync", &e.to_string());
        }
        Err(_) => {
            crate::logger::log_error("gui::archived_list_sync", "request timed out");
        }
    }
}

fn schedule_archived_resync_retry(
    s: &Session,
    uin: &str,
    activation_gen: u64,
    required_version: i64,
    gui_tx: &GuiTx,
    ctx: &egui::Context,
) {
    let retry_id = ARCHIVED_RESYNC_CTRL.lock().ok().and_then(|mut ctrl| {
        if !session_matches_activation(s, uin, activation_gen) {
            return None;
        }
        ctrl.state.mark_pending(required_version, activation_gen)
    });
    let Some(retry_id) = retry_id else {
        return;
    };
    let s_clone = s.clone();
    let uin_clone = uin.to_string();
    let gui_tx_clone = gui_tx.clone();
    let ctx_clone = ctx.clone();
    let handle = tokio::spawn(async move {
        let delays = [1u64, 2, 4, 8, 15];
        for delay_secs in delays {
            tokio::time::sleep(Duration::from_secs(delay_secs)).await;
            if !session_matches_activation(&s_clone, &uin_clone, activation_gen) {
                break;
            }
            let still_pending = ARCHIVED_RESYNC_CTRL
                .lock()
                .ok()
                .and_then(|ctrl| ctrl.state.pending_version(activation_gen))
                .is_some();
            if !still_pending {
                break;
            }
            let start_epoch = ARCHIVED_LIST_EPOCH.load(std::sync::atomic::Ordering::SeqCst);
            let res = tokio::time::timeout(
                Duration::from_secs(15),
                crate::chat::get_archived_chat_list(&s_clone, 0),
            )
            .await;
            if let Ok(Ok(snap)) = res {
                enum RetryOutcome {
                    Break,
                    Continue,
                    Emit {
                        items: Vec<crate::chat::ArchivedChatItem>,
                        snapshot_version: i64,
                        completed: bool,
                    },
                }
                let outcome = {
                    let Ok(mut ctrl) = ARCHIVED_RESYNC_CTRL.lock() else {
                        break;
                    };
                    if !session_matches_activation(&s_clone, &uin_clone, activation_gen) {
                        RetryOutcome::Break
                    } else if ARCHIVED_LIST_EPOCH.load(std::sync::atomic::Ordering::SeqCst)
                        != start_epoch
                    {
                        RetryOutcome::Continue
                    } else if let Some(cur_pending) = ctrl.state.pending_version(activation_gen) {
                        let min_ver = cur_pending.max(
                            ARCHIVED_CHAT_VERSION.load(std::sync::atomic::Ordering::SeqCst),
                        );
                        match crate::chat::evaluate_archived_resync_snapshot(min_ver, snap) {
                            crate::chat::ArchivedResyncEval::Apply {
                                items,
                                snapshot_version,
                            } => {
                                ARCHIVED_CHAT_VERSION.fetch_max(
                                    snapshot_version.max(0),
                                    std::sync::atomic::Ordering::SeqCst,
                                );
                                let completed = ctrl.state.complete_with_snapshot(
                                    activation_gen,
                                    snapshot_version,
                                    true,
                                );
                                RetryOutcome::Emit {
                                    items,
                                    snapshot_version,
                                    completed,
                                }
                            }
                            crate::chat::ArchivedResyncEval::StillPending => RetryOutcome::Continue,
                        }
                    } else {
                        RetryOutcome::Break
                    }
                };
                match outcome {
                    RetryOutcome::Break => break,
                    RetryOutcome::Continue => continue,
                    RetryOutcome::Emit {
                        items,
                        snapshot_version,
                        completed,
                    } => {
                        let _ = gui_tx_clone.send(GuiEvent::ArchivedChatListSynced {
                            uin: uin_clone.clone(),
                            activation_gen,
                            items: Some(items),
                            version: snapshot_version,
                        });
                        ctx_clone.request_repaint();
                        if completed {
                            break;
                        }
                    }
                }
            } else if !session_matches_activation(&s_clone, &uin_clone, activation_gen) {
                break;
            }
        }
        if let Ok(mut ctrl) = ARCHIVED_RESYNC_CTRL.lock() {
            if ctrl.state.finish_retry_loop(activation_gen, retry_id) {
                ctrl.retry_abort = None;
            }
        }
    });
    if let Ok(mut ctrl) = ARCHIVED_RESYNC_CTRL.lock() {
        if ctrl.state.active_retry_id(activation_gen) == Some(retry_id) {
            ctrl.retry_abort = Some(handle.abort_handle());
        } else {
            handle.abort();
        }
    }
}

/// Sync archived-chat status and list in the background for the activation `activation_gen`
/// the caller captured (never the one current when the task first runs); with `gen`, results
/// are dropped once that poll generation is superseded.
fn spawn_archived_chat_sync_for_session(
    s: &Session,
    gui_tx: &GuiTx,
    ctx: &egui::Context,
    gen: Option<PollGen>,
    activation_gen: u64,
) {
    let s_clone = s.clone();
    let gui_tx_clone = gui_tx.clone();
    let ctx_clone = ctx.clone();
    tokio::spawn(async move {
        tokio::join!(
            sync_archived_chat_status_for_session(&s_clone, &gui_tx_clone, &ctx_clone, gen.as_ref(), activation_gen),
            sync_archived_chat_list_for_session(&s_clone, &gui_tx_clone, &ctx_clone, gen.as_ref(), activation_gen),
        );
    });
}

fn dispatch_archived_control_events(
    archived_evs: Vec<crate::chat::ArchivedChatControlEvent>,
    status_evs: Vec<crate::chat::ArchivedChatStatusEvent>,
    s_snap: &Session,
    activation_gen: u64,
    gui_tx: &GuiTx,
    ctx: &egui::Context,
) {
    let uin = active_session_uin(s_snap);
    if !session_matches_activation(s_snap, &uin, activation_gen) {
        return;
    }
    let mut needs_list_sync = false;
    if let Some(last_status) = status_evs.last() {
        ARCHIVED_STATUS_EPOCH.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let _ = gui_tx.send(GuiEvent::ArchivedChatStatusSynced {
            uin,
            activation_gen,
            enabled: last_status.enabled,
        });
        ctx.request_repaint();
        if last_status.enabled {
            needs_list_sync = true;
        }
    }
    if !archived_evs.is_empty() {
        let max_ver = archived_evs.iter().map(|e| e.version).max().unwrap_or(0);
        let local_ver = ARCHIVED_CHAT_VERSION.load(std::sync::atomic::Ordering::SeqCst);
        let resync_pending = ARCHIVED_RESYNC_CTRL
            .lock()
            .ok()
            .and_then(|ctrl| ctrl.state.pending_version(activation_gen))
            .is_some();
        if max_ver > local_ver || local_ver == 0 || max_ver == 0 || resync_pending {
            needs_list_sync = true;
        }
    }
    if needs_list_sync {
        let s_clone = s_snap.clone();
        let gui_tx_clone = gui_tx.clone();
        let ctx_clone = ctx.clone();
        tokio::spawn(async move {
            sync_archived_chat_list_for_session(&s_clone, &gui_tx_clone, &ctx_clone, None, activation_gen).await;
        });
    }
}

/// Immediately decode any disk-cached sticker thumbnails (`<media cache>/stk_{cid}_{sid}.png`)
/// and push `GuiEvent::StickerImageReady` *before* sending sticker list metadata, returning any
/// missing `(key, url, cache_path)` entries for concurrent network prefetching.
///
/// Reads and writes only the cache of `owner_uin`; when that uin is empty or unsafe as a folder
/// name nothing touches the disk and nothing is returned (the grid then loads lazily).
pub(super) fn preload_disk_sticker_thumbnails(
    items: &[crate::chat::StickerItem],
    gui_tx: &GuiTx,
    limit: usize,
    owner_uin: &str,
) -> Vec<(String, String, std::path::PathBuf)> {
    let Some(cache_dir) = crate::account_manager::ensure_media_cache_dir_for(owner_uin) else {
        return Vec::new();
    };

    let mut missing = Vec::new();
    for item in items.iter().take(limit) {
        let key = format!("stk_{}_{}", item.cate_id, item.sticker_id);
        let cache_path = cache_dir.join(format!("{key}.png"));
        if let Ok(disk_bytes) = std::fs::read(&cache_path) {
            if let Ok(dyn_img) = image::load_from_memory(&disk_bytes) {
                let rgba = dyn_img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let pixels = rgba.as_flat_samples();
                let color_img = egui::ColorImage::from_rgba_unmultiplied(size, pixels.as_slice());
                let _ = gui_tx.send(GuiEvent::StickerImageReady {
                    key,
                    image: color_img,
                });
                continue;
            } else {
                let _ = std::fs::remove_file(&cache_path);
            }
        }
        let url = if item.cate_id == 0 && (1..=30).contains(&item.sticker_id) {
            format!(
                "https://stc-chat.zdn.vn/images/stickers/default/thumb/{}.png",
                item.sticker_id
            )
        } else {
            format!(
                "https://api.zaloapp.com/api/emoticon/sticker/webpc?eid={}&size=130",
                item.sticker_id
            )
        };
        missing.push((key, url, cache_path));
    }
    missing
}

/// Concurrently download, cache, and decode missing sticker thumbnails so the popover and search
/// grid render smoothly without waiting for frame-by-frame lazy requests.
async fn prefetch_missing_sticker_thumbnails(
    http: &reqwest::Client,
    missing: Vec<(String, String, std::path::PathBuf)>,
    gui_tx: &GuiTx,
    egui_ctx: &egui::Context,
) {
    if missing.is_empty() {
        return;
    }
    let futs = missing.into_iter().map(|(key, url, cache_path)| {
        let client = http.clone();
        let tx = gui_tx.clone();
        let ctx = egui_ctx.clone();
        async move {
            if let Ok(resp) = client.get(&url).send().await {
                if resp.status().is_success() {
                    if let Ok(b) = resp.bytes().await {
                        let vec = b.to_vec();
                        if let Ok(dyn_img) = image::load_from_memory(&vec) {
                            let _ = std::fs::write(&cache_path, &vec);
                            let rgba = dyn_img.to_rgba8();
                            let size = [rgba.width() as usize, rgba.height() as usize];
                            let pixels = rgba.as_flat_samples();
                            let color_img =
                                egui::ColorImage::from_rgba_unmultiplied(size, pixels.as_slice());
                            let _ = tx.send(GuiEvent::StickerImageReady {
                                key,
                                image: color_img,
                            });
                            ctx.request_repaint();
                        }
                    }
                }
            }
        }
    });
    futures_util::future::join_all(futs).await;
}

/// Abort any in-flight QR or password login background task. Aborting is not synchronous, so
/// the attempt generation is advanced first: a task still running can no longer publish.
fn abort_pending_login_tasks(
    current_qr_task: &mut Option<tokio::task::JoinHandle<()>>,
    current_password_task: &mut Option<tokio::task::JoinHandle<()>>,
) {
    LOGIN_ATTEMPTS.invalidate();
    if let Some(task) = current_qr_task.take() {
        task.abort();
    }
    if let Some(task) = current_password_task.take() {
        task.abort();
    }
}

/// Clear in-memory thread caches, history sync state, and legacy root caches under `data_dir`.
fn clear_thread_and_legacy_caches_in(data_dir: &std::path::Path) {
    if let Ok(mut kt) = KNOWN_THREADS.lock() {
        *kt = (String::new(), 0, Vec::new());
    }
    if let Ok(mut vt) = VANISH_THREADS.lock() {
        *vt = (String::new(), 0, Vec::new());
    }
    crate::history_sync::reset_for_account_switch();
    crate::account_manager::remove_legacy_shared_caches_in(data_dir);
}

/// Reset worker session state and poll cursors (one new generation), cached thread lists, and
/// legacy root caches.
async fn reset_worker_session_state(session: &tokio::sync::Mutex<Session>) {
    reset_archived_chat_version();
    {
        let mut s = session.lock().await;
        LOGIN_ATTEMPTS.clear_installed(&mut s);
        s.logout();
        replace_poll_generation();
    }
    clear_thread_and_legacy_caches_in(std::path::Path::new("."));
}

/// Clear call session, caches, active identity, memory session, and disk credentials under
/// `data_dir`, then emit `GuiEvent::ForgotLockSignedOut` immediately without waiting on
/// 35-second HTTP long-poll mutexes.
#[allow(clippy::too_many_arguments)]
async fn forget_lock_and_sign_out_all_in(
    data_dir: &std::path::Path,
    current_qr_task: &mut Option<tokio::task::JoinHandle<()>>,
    current_password_task: &mut Option<tokio::task::JoinHandle<()>>,
    call_bridge: &crate::call::CallBridge,
    session: &tokio::sync::Mutex<Session>,
    gui_tx: &GuiTx,
    egui_ctx: &egui::Context,
) {
    QR_LOGIN_ACTIVE.store(false, std::sync::atomic::Ordering::SeqCst);
    abort_pending_login_tasks(current_qr_task, current_password_task);
    clear_thread_and_legacy_caches_in(data_dir);
    call_bridge.end_call();
    crate::account_manager::set_active_uin("");
    reset_archived_chat_version();
    {
        let mut s = session.lock().await;
        LOGIN_ATTEMPTS.clear_installed(&mut s);
        s.logout();
        replace_poll_generation();
    }
    let _ = crate::account_manager::wipe_all_saved_session_credentials_in(data_dir);
    crate::background_accounts::request_reconcile();

    let _ = gui_tx.send(GuiEvent::ForgotLockSignedOut);
    egui_ctx.request_repaint();
}

/// Clear active call, caches, identity, in-memory session, and disk credentials, then emit
/// `GuiEvent::ForgotLockSignedOut` without blocking behind long-poll mutexes.
#[allow(clippy::too_many_arguments)]
async fn forget_lock_and_sign_out_all(
    current_qr_task: &mut Option<tokio::task::JoinHandle<()>>,
    current_password_task: &mut Option<tokio::task::JoinHandle<()>>,
    call_bridge: &crate::call::CallBridge,
    session: &tokio::sync::Mutex<Session>,
    gui_tx: &GuiTx,
    egui_ctx: &egui::Context,
) {
    forget_lock_and_sign_out_all_in(
        std::path::Path::new("."),
        current_qr_task,
        current_password_task,
        call_bridge,
        session,
        gui_tx,
        egui_ctx,
    )
    .await;
}

#[cfg(windows)]
pub enum SettingsRequest {
    Save(String),
    Flush,
}

#[cfg(windows)]
static SETTINGS_TX: std::sync::OnceLock<std::sync::mpsc::Sender<SettingsRequest>> =
    std::sync::OnceLock::new();

#[cfg(windows)]
pub fn save_app_settings_with(
    slot: &std::sync::OnceLock<std::sync::mpsc::Sender<SettingsRequest>>,
    json: String,
    fallback_path: &std::path::Path,
) {
    let mut unsent_json = Some(json);
    if let Some(tx) = slot.get() {
        if let Some(payload) = unsent_json.take() {
            match tx.send(SettingsRequest::Save(payload)) {
                Ok(()) => return,
                Err(std::sync::mpsc::SendError(SettingsRequest::Save(returned))) => {
                    unsent_json = Some(returned);
                }
                Err(_) => {}
            }
        }
    }
    if let Some(payload) = unsent_json {
        if let Err(err) = crate::data_dir::write_private_atomic(fallback_path, payload.as_bytes()) {
            crate::logger::log_error("gui::save_app_settings", &err.to_string());
        }
    }
}

/// Queue a complete settings snapshot for ordered persistence on Windows.
#[cfg(windows)]
pub(super) fn save_app_settings(json: String) {
    save_app_settings_with(&SETTINGS_TX, json, std::path::Path::new("app_settings.json"));
}

#[cfg(windows)]
pub fn flush_app_settings_with(
    slot: &std::sync::OnceLock<std::sync::mpsc::Sender<SettingsRequest>>,
) -> bool {
    slot.get()
        .is_some_and(|tx| tx.send(SettingsRequest::Flush).is_ok())
}

/// Request an acknowledgment after the settings writer drains its queued saves.
#[cfg(windows)]
pub(super) fn flush_app_settings() -> bool {
    flush_app_settings_with(&SETTINGS_TX)
}

#[cfg(windows)]
pub fn write_app_settings(
    requests: std::sync::mpsc::Receiver<SettingsRequest>,
    gui_tx: GuiTx,
    path: &std::path::Path,
) {
    for request in requests {
        match request {
            SettingsRequest::Save(json) => {
                if crate::data_dir::write_private_atomic(path, json.as_bytes()).is_err() {
                    crate::logger::log_error("gui::save_app_settings", "Could not persist settings");
                    let _ = gui_tx.send(GuiEvent::SettingsSaveFailed);
                }
            }
            SettingsRequest::Flush => {
                let _ = gui_tx.send(GuiEvent::SettingsFlushed);
                break;
            }
        }
    }
}

#[cfg(windows)]
pub fn start_settings_writer_with(
    slot: &std::sync::OnceLock<std::sync::mpsc::Sender<SettingsRequest>>,
    gui_tx: &GuiTx,
    path: std::path::PathBuf,
) {
    if slot.get().is_some() {
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let writer_tx = gui_tx.clone();
    match std::thread::Builder::new()
        .name("zalo-settings".into())
        .spawn(move || write_app_settings(rx, writer_tx, &path))
    {
        Ok(_) => {
            let _ = slot.set(tx);
        }
        Err(err) => {
            crate::logger::log_error("gui::start_settings_writer", &err.to_string());
            let _ = gui_tx.send(GuiEvent::SettingsSaveFailed);
        }
    }
}

/// Start the Windows settings writer once at GUI startup; subsequent calls are no-ops.
#[cfg(windows)]
pub(super) fn start_settings_writer(gui_tx: &GuiTx) {
    start_settings_writer_with(
        &SETTINGS_TX,
        gui_tx,
        std::path::PathBuf::from("app_settings.json"),
    );
}

/// Run the schema ladder of `uin`'s database once at account activation, on the calling worker
/// thread (see [`crate::store_migration`]). A failure is logged and reported; every later open
/// retries the ladder.
fn prepare_account_storage(uin: &str, gui_tx: &GuiTx) {
    if let Err(e) = crate::store_migration::prepare_account_db(uin) {
        crate::logger::log_error("worker::prepare_account_db", &format!("{e:#}"));
        let _ = gui_tx.send(GuiEvent::StatusUpdate(
            "⚠️ Không nâng cấp được dữ liệu của tài khoản này; lịch sử có thể chưa hiện đủ.".to_string(),
        ));
    }
}

fn load_available_gui_threads(uin: &str, cloud_id: &str, gui_tx: &GuiTx) -> Vec<Thread> {
    match crate::chat::load_gui_thread_summaries(uin, cloud_id) {
        Ok(threads) => threads,
        Err(_) => {
            let _ = gui_tx.send(GuiEvent::StatusUpdate(
                "Không đọc được bản lưu hội thoại. Đang dùng lịch sử SQLite.".to_string(),
            ));
            let mut threads = Vec::new();
            crate::chat::with_account_storage_lock(|| {
                let path = crate::store::db_path_for_account(uin);
                if let Ok(mut store) = crate::store::MessageStore::open(&path) {
                    if store.ensure_storage_owner(uin).is_ok() {
                        let _ = store.hydrate_gui_thread_summaries(&mut threads, cloud_id);
                    }
                }
            });
            threads
        }
    }
}

fn load_hydrated_threads_for_account(uin: &str, limit_per_thread: usize) -> Vec<Thread> {
    if !crate::account_manager::is_safe_uin(uin) {
        return Vec::new();
    }
    crate::chat::with_account_storage_lock(|| {
        let mut threads = crate::chat::load_threads_cache_for(uin);
        let path = crate::store::db_path_for_account(uin);
        if let Ok(mut store) = crate::store::MessageStore::open(&path) {
            if store.ensure_storage_owner(uin).is_ok() {
                let _ = store.hydrate_threads(&mut threads, limit_per_thread);
            }
        }
        threads
    })
}

pub(super) fn spawn_session_worker(session: Session, gui_tx: GuiTx, egui_ctx: egui::Context) {
    let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel::<WorkerCmd>();
    let _ = WORKER_TX.set(cmd_tx);
    #[cfg(windows)]
    start_settings_writer(&gui_tx);

    let session = std::sync::Arc::new(tokio::sync::Mutex::new(session));
    let map_http_client = crate::location::build_map_http_client().ok();
    let map_tile_sem = std::sync::Arc::new(tokio::sync::Semaphore::new(
        crate::media_resources::ACTIVE_JOBS,
    ));

    let gui_tx_spawn_err = gui_tx.clone();
    if let Err(err) = std::thread::Builder::new()
        .name("zalo-worker".into())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(err) => {
                    let _ = gui_tx.send(GuiEvent::StatusUpdate(format!(
                        "Không thể khởi tạo runtime nền: {err}"
                    )));
                    return;
                }
            };

            rt.block_on(async move {
                let (archived_status_tx, archived_status_rx) =
                    tokio::sync::mpsc::unbounded_channel::<ArchivedStatusMutationCmd>();
                let (archived_update_tx, archived_update_rx) =
                    tokio::sync::mpsc::unbounded_channel::<ArchivedThreadMutationCmd>();
                {
                    let session_status = session.clone();
                    let gui_tx_status = gui_tx.clone();
                    let ctx_status = egui_ctx.clone();
                    tokio::spawn(crate::chat::process_fifo_channel(
                        archived_status_rx,
                        move |cmd| {
                            let session_clone = session_status.clone();
                            let gui_tx_clone = gui_tx_status.clone();
                            let ctx_clone = ctx_status.clone();
                            async move {
                                let s = session_clone.lock().await.clone();
                                if !session_matches_activation(&s, &cmd.uin, cmd.activation_gen) {
                                    return;
                                }
                                let res = tokio::time::timeout(
                                    Duration::from_secs(20),
                                    crate::chat::update_archived_chat_status(&s, cmd.enabled),
                                )
                                .await
                                .unwrap_or_else(|_| Err(anyhow::anyhow!("hết thời gian chờ")));
                                if !session_matches_activation(&s, &cmd.uin, cmd.activation_gen) {
                                    return;
                                }
                                match res {
                                    Ok(()) => {
                                        ARCHIVED_STATUS_EPOCH
                                            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                                        let _ = gui_tx_clone.send(
                                            GuiEvent::ArchivedChatStatusUpdated {
                                                uin: cmd.uin,
                                                activation_gen: cmd.activation_gen,
                                                enabled: cmd.enabled,
                                                previous: cmd.previous,
                                                op_seq: cmd.op_seq,
                                                error: None,
                                            },
                                        );
                                        ctx_clone.request_repaint();
                                        if cmd.enabled {
                                            tokio::spawn(async move {
                                                sync_archived_chat_list_for_session(
                                                    &s,
                                                    &gui_tx_clone,
                                                    &ctx_clone,
                                                    None,
                                                    cmd.activation_gen,
                                                )
                                                .await;
                                            });
                                        }
                                    }
                                    Err(err) => {
                                        crate::logger::log_error(
                                            "gui::archived_status_update",
                                            &err.to_string(),
                                        );
                                        let _ = gui_tx_clone.send(
                                            GuiEvent::ArchivedChatStatusUpdated {
                                                uin: cmd.uin,
                                                activation_gen: cmd.activation_gen,
                                                enabled: cmd.enabled,
                                                previous: cmd.previous,
                                                op_seq: cmd.op_seq,
                                                error: Some(err.to_string()),
                                            },
                                        );
                                        ctx_clone.request_repaint();
                                    }
                                }
                            }
                        },
                    ));
                }
                {
                    let session_upd = session.clone();
                    let gui_tx_upd = gui_tx.clone();
                    let ctx_upd = egui_ctx.clone();
                    tokio::spawn(crate::chat::process_fifo_channel(
                        archived_update_rx,
                        move |cmd| {
                            let session_clone = session_upd.clone();
                            let gui_tx_clone = gui_tx_upd.clone();
                            let ctx_clone = ctx_upd.clone();
                            async move {
                                let s = session_clone.lock().await.clone();
                                if !session_matches_activation(&s, &cmd.uin, cmd.activation_gen) {
                                    return;
                                }
                                let req_ver = ARCHIVED_CHAT_VERSION
                                    .load(std::sync::atomic::Ordering::SeqCst)
                                    .max(cmd.version);
                                let res = tokio::time::timeout(
                                    Duration::from_secs(20),
                                    crate::chat::update_archived_chat_list(
                                        &s,
                                        &cmd.thread_id,
                                        cmd.is_group,
                                        cmd.archive,
                                        req_ver,
                                    ),
                                )
                                .await
                                .unwrap_or_else(|_| Err(anyhow::anyhow!("hết thời gian chờ")));
                                if !session_matches_activation(&s, &cmd.uin, cmd.activation_gen) {
                                    return;
                                }
                                match res {
                                    Ok(upd) => {
                                        let ack_ver = upd.version.max(req_ver);
                                        {
                                            let Ok(mut ctrl) = ARCHIVED_RESYNC_CTRL.lock() else {
                                                return;
                                            };
                                            if !session_matches_activation(
                                                &s,
                                                &cmd.uin,
                                                cmd.activation_gen,
                                            ) {
                                                return;
                                            }
                                            if upd.need_sync {
                                                ctrl.state
                                                    .record_pending(ack_ver, cmd.activation_gen);
                                            }
                                            if ack_ver > 0 {
                                                ARCHIVED_CHAT_VERSION.fetch_max(
                                                    ack_ver,
                                                    std::sync::atomic::Ordering::SeqCst,
                                                );
                                            }
                                        }
                                        let mut synced_snapshot = None;
                                        let mut needs_retry = false;
                                        if upd.need_sync {
                                            let follow_res = tokio::time::timeout(
                                                Duration::from_secs(15),
                                                crate::chat::get_archived_chat_list(&s, 0),
                                            )
                                            .await;
                                            match follow_res {
                                                Ok(Ok(snap)) => {
                                                    let Ok(mut ctrl) = ARCHIVED_RESYNC_CTRL.lock()
                                                    else {
                                                        return;
                                                    };
                                                    if !session_matches_activation(
                                                        &s,
                                                        &cmd.uin,
                                                        cmd.activation_gen,
                                                    ) {
                                                        return;
                                                    }
                                                    if let Some(pending_ver) = ctrl
                                                        .state
                                                        .pending_version(cmd.activation_gen)
                                                    {
                                                        let min_ver = ack_ver.max(pending_ver).max(
                                                            ARCHIVED_CHAT_VERSION.load(
                                                                std::sync::atomic::Ordering::SeqCst,
                                                            ),
                                                        );
                                                        match crate::chat::evaluate_archived_resync_snapshot(
                                                            min_ver, snap,
                                                        ) {
                                                            crate::chat::ArchivedResyncEval::Apply {
                                                                items,
                                                                snapshot_version,
                                                            } => {
                                                                ARCHIVED_CHAT_VERSION.fetch_max(
                                                                    snapshot_version.max(0),
                                                                    std::sync::atomic::Ordering::SeqCst,
                                                                );
                                                                let completed = ctrl
                                                                    .complete_external_snapshot(
                                                                        cmd.activation_gen,
                                                                        snapshot_version,
                                                                    );
                                                                if !completed {
                                                                    needs_retry = true;
                                                                }
                                                                synced_snapshot = Some((
                                                                    items,
                                                                    snapshot_version,
                                                                ));
                                                            }
                                                            crate::chat::ArchivedResyncEval::StillPending => {
                                                                needs_retry = true;
                                                            }
                                                        }
                                                    }
                                                }
                                                Ok(Err(err)) => {
                                                    if !session_matches_activation(
                                                        &s,
                                                        &cmd.uin,
                                                        cmd.activation_gen,
                                                    ) {
                                                        return;
                                                    }
                                                    crate::logger::log_error(
                                                        "gui::archived_thread_resync",
                                                        &err.to_string(),
                                                    );
                                                    needs_retry = ARCHIVED_RESYNC_CTRL
                                                        .lock()
                                                        .ok()
                                                        .and_then(|ctrl| {
                                                            ctrl.state
                                                                .pending_version(cmd.activation_gen)
                                                        })
                                                        .is_some();
                                                }
                                                Err(_) => {
                                                    if !session_matches_activation(
                                                        &s,
                                                        &cmd.uin,
                                                        cmd.activation_gen,
                                                    ) {
                                                        return;
                                                    }
                                                    crate::logger::log_error(
                                                        "gui::archived_thread_resync",
                                                        "request timed out",
                                                    );
                                                    needs_retry = ARCHIVED_RESYNC_CTRL
                                                        .lock()
                                                        .ok()
                                                        .and_then(|ctrl| {
                                                            ctrl.state
                                                                .pending_version(cmd.activation_gen)
                                                        })
                                                        .is_some();
                                                }
                                            }
                                        }
                                        ARCHIVED_LIST_EPOCH
                                            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                                        let _ = gui_tx_clone.send(
                                            GuiEvent::ArchivedThreadUpdated {
                                                uin: cmd.uin.clone(),
                                                activation_gen: cmd.activation_gen,
                                                thread_id: cmd.thread_id,
                                                is_group: cmd.is_group,
                                                archived: cmd.archive,
                                                previous_archived: cmd.previous_archived,
                                                op_seq: cmd.op_seq,
                                                version: ack_ver,
                                                synced_snapshot,
                                                error: None,
                                            },
                                        );
                                        ctx_clone.request_repaint();
                                        if needs_retry {
                                            schedule_archived_resync_retry(
                                                &s,
                                                &cmd.uin,
                                                cmd.activation_gen,
                                                ack_ver,
                                                &gui_tx_clone,
                                                &ctx_clone,
                                            );
                                        }
                                    }
                                    Err(err) => {
                                        crate::logger::log_error(
                                            "gui::archived_thread_update",
                                            &err.to_string(),
                                        );
                                        let _ = gui_tx_clone.send(
                                            GuiEvent::ArchivedThreadUpdated {
                                                uin: cmd.uin,
                                                activation_gen: cmd.activation_gen,
                                                thread_id: cmd.thread_id,
                                                is_group: cmd.is_group,
                                                archived: cmd.archive,
                                                previous_archived: cmd.previous_archived,
                                                op_seq: cmd.op_seq,
                                                version: req_ver,
                                                synced_snapshot: None,
                                                error: Some(err.to_string()),
                                            },
                                        );
                                        ctx_clone.request_repaint();
                                    }
                                }
                            }
                        },
                    ));
                }
                {
                    let s = session.lock().await.clone();
                    if let Some(li) = s.login.as_ref() {
                        if !li.uin.is_empty() {
                            crate::account_manager::set_active_uin(&li.uin);
                            let account = li.uin.clone();
                            let cloud_id = li.send2me_id.clone();
                            let epoch = crate::account_manager::account_epoch();
                            let gui_tx_startup = gui_tx.clone();
                            if let Ok(threads) = tokio::task::spawn_blocking(move || {
                                prepare_account_storage(&account, &gui_tx_startup);
                                load_available_gui_threads(&account, &cloud_id, &gui_tx_startup)
                            })
                            .await
                            {
                                let _ = gui_tx.send(GuiEvent::StartupThreadsLoaded {
                                    account: li.uin.clone(),
                                    epoch,
                                    threads,
                                });
                                egui_ctx.request_repaint();
                            }
                        }
                    }
                    let _ = crate::login::get_server_info(&s).await;
                }
                // Message poll timer (HTTP `lp_chat` fallback). Match Zalo PC native behavior:
                // when the real-time `zpw_ws` WebSocket is connected & authenticated, let WS
                // carry live/offline pushes instead of hammering HTTP `lp_chat` every 1.2 s.
                tokio::spawn(async {
                    let mut tick = tokio::time::interval(Duration::from_millis(1200));
                    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                    loop {
                        tick.tick().await;
                        if crate::socket::is_connected() {
                            continue;
                        }
                        let known_entry = KNOWN_THREADS.lock().map(|k| k.clone()).ok();
                        if let Some((account_uin, epoch, known_threads)) = known_entry {
                            if crate::account_manager::is_safe_uin(&account_uin)
                                && account_uin == crate::account_manager::active_uin()
                                && epoch == crate::account_manager::account_epoch()
                            {
                                if let Some(tx) = WORKER_TX.get() {
                                    let _ = tx.send(WorkerCmd::PollMessages {
                                        account_uin,
                                        epoch,
                                        known_threads,
                                    });
                                }
                            }
                        }
                    }
                });

                // Scheduled messages worker (#38) + optional HTTP REST API server (#35)
                if let Ok(port_str) = std::env::var("CTDOZLITE_API_PORT") {
                    if let Ok(port) = port_str.parse::<u16>() {
                        if port > 0 {
                            let s_api = session.clone();
                            tokio::spawn(async move {
                                let _ = crate::api_mcp::run_local_http_server(
                                    s_api,
                                    port,
                                    String::new(),
                                )
                                .await;
                            });
                        }
                    }
                }
                {
                    let s_sched = session.clone();
                    let gui_tx_sched = gui_tx.clone();
                    let ctx_sched = egui_ctx.clone();
                    tokio::spawn(async move {
                        let mut tick = tokio::time::interval(Duration::from_secs(2));
                        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                        let mut recovered_dbs = std::collections::HashSet::<String>::new();
                        let mut unreleased: Vec<(String, Vec<i64>)> = Vec::new();
                        let mut unmarked: Vec<(crate::account_manager::AccountStamp, String, i64, Option<String>)> = Vec::new();
                        loop {
                            tick.tick().await;
                            unreleased.retain(|(db, ids)| {
                                crate::scheduler::release_claimed_in(db, ids).is_err()
                            });
                            let mut settled = Vec::new();
                            unmarked.retain(|(stamp, db, id, failure)| {
                                let pending = match failure {
                                    None => crate::scheduler::mark_scheduled_sent(db, *id).is_err(),
                                    Some(reason) => crate::scheduler::mark_scheduled_failed(db, *id, reason).is_err(),
                                };
                                if !pending && !settled.contains(stamp) {
                                    settled.push(stamp.clone());
                                }
                                pending
                            });
                            for origin in settled {
                                let _ = gui_tx_sched.send(GuiEvent::ScheduledListUpdated { origin });
                                ctx_sched.request_repaint();
                            }
                            let origin = crate::account_manager::active_stamp();
                            if origin.uin.is_empty()
                                || SWITCH_IN_PROGRESS.load(std::sync::atomic::Ordering::SeqCst)
                            {
                                continue;
                            }
                            let s = s_sched.lock().await.clone();
                            if s.login.is_none() || stale_origin(&s, &origin, "scheduled tick") {
                                continue;
                            }
                            let db_path = crate::store::db_path_for_account(&origin.uin);
                            if recovered_dbs.insert(db_path.clone())
                                && crate::scheduler::recover_stale_sending_messages(&db_path)
                                    .unwrap_or(0)
                                    > 0
                            {
                                let _ = gui_tx_sched.send(GuiEvent::ScheduledListUpdated { origin: origin.clone() });
                                ctx_sched.request_repaint();
                            }
                            let now_ts = crate::login::unix_now();
                            let due = crate::scheduler::claim_due_scheduled_messages(
                                &db_path,
                                now_ts,
                            )
                            .unwrap_or_default();
                            if due.is_empty() {
                                continue;
                            }
                            let due_ids: Vec<i64> = due.iter().map(|m| m.id).collect();
                            for (index, item) in due.into_iter().enumerate() {
                                match crate::scheduler::begin_send(&db_path, item.id) {
                                    Ok(true) => {}
                                    Ok(false) => continue,
                                    Err(e) => {
                                        crate::logger::log_error("worker::scheduler", &format!("claim check failed: {e}"));
                                        let rest = due_ids[index..].to_vec();
                                        if crate::scheduler::release_claimed_in(&db_path, &rest).is_err() {
                                            unreleased.push((db_path.clone(), rest));
                                        }
                                        break;
                                    }
                                }
                                let s = s_sched.lock().await.clone();
                                if SWITCH_IN_PROGRESS.load(std::sync::atomic::Ordering::SeqCst)
                                    || s.login.is_none()
                                    || stale_origin(&s, &origin, "scheduled send")
                                {
                                    let rest = due_ids[index..].to_vec();
                                    if let Err(e) = crate::scheduler::release_claimed_in(&db_path, &rest) {
                                        crate::logger::log_error("worker::scheduler", &format!("release failed: {e}"));
                                        unreleased.push((db_path.clone(), rest));
                                    }
                                    break;
                                }
                                let client_id = crate::chat::next_client_message_id();
                                let send_res = if item.is_group {
                                    crate::chat::send_group_message_with_client_id(&s, &item.thread_id, &item.text, client_id)
                                        .await
                                } else {
                                    crate::chat::send_message_with_client_id(&s, &item.thread_id, &item.text, client_id).await
                                };
                                match send_res {
                                    Ok(resp) => {
                                        if let Some(code) = resp_error_code(&resp) {
                                            let reason = format!("Mã lỗi Zalo {code}");
                                            if crate::scheduler::mark_scheduled_failed(&db_path, item.id, &reason).is_err() {
                                                unmarked.push((origin.clone(), db_path.clone(), item.id, Some(reason)));
                                            }
                                        } else {
                                            let msg_id = extract_msg_id(&resp);
                                            if crate::scheduler::mark_scheduled_sent(&db_path, item.id).is_err() {
                                                crate::logger::log_error("worker::scheduler", "sent but not marked; retrying");
                                                unmarked.push((origin.clone(), db_path.clone(), item.id, None));
                                            }
                                            let _ = gui_tx_sched.send(GuiEvent::MessageSent {
                                                origin: origin.clone(),
                                                client_message_id: client_id.to_string(),
                                                thread_id: item.thread_id.clone(),
                                                text: item.text.clone(),
                                                msg_id,
                                            });
                                        }
                                    }
                                    Err(e) => {
                                        let reason = e.to_string();
                                        if crate::scheduler::mark_scheduled_failed(&db_path, item.id, &reason).is_err() {
                                            unmarked.push((origin.clone(), db_path.clone(), item.id, Some(reason)));
                                        }
                                    }
                                }
                            }
                            let _ = gui_tx_sched.send(GuiEvent::ScheduledListUpdated { origin: origin.clone() });
                            ctx_sched.request_repaint();
                        }
                    });
                }
                {
                    // Vanish sweep (tin nhắn tự xoá local-only): nhịp tick 2s riêng.
                    // RẺ: early-return ngay khi `VANISH_THREADS` rỗng (cache memory, không
                    // query DB mỗi tick). Chỉ thread có vanish mới đọc SQLite + gửi event.
                    let gui_tx_vanish = gui_tx.clone();
                    let ctx_vanish = egui_ctx.clone();
                    tokio::spawn(async move {
                        let mut tick = tokio::time::interval(Duration::from_secs(2));
                        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                        let mut db_compact_ticks: u32 = 0;
                        loop {
                            tick.tick().await;
                            let cur_uin = crate::account_manager::active_uin();
                            let cur_epoch = crate::account_manager::account_epoch();
                            if cur_uin.is_empty() {
                                continue;
                            }
                            db_compact_ticks = db_compact_ticks.wrapping_add(1);
                            if db_compact_ticks.is_multiple_of(900) {
                                let compact_db = crate::store::db_path_for_account(&cur_uin);
                                let _ = tokio::task::spawn_blocking(move || {
                                    crate::chat::with_account_storage_lock(|| {
                                        if let Ok(store) =
                                            crate::store::MessageStore::open(&compact_db)
                                        {
                                            let _ = store.maintenance_compact();
                                        }
                                    });
                                })
                                .await;
                            }
                            let watch: Vec<String> = VANISH_THREADS
                                .lock()
                                .ok()
                                .filter(|v| v.0 == cur_uin && v.1 == cur_epoch)
                                .map(|v| v.2.clone())
                                .unwrap_or_default();
                            if watch.is_empty() {
                                continue;
                            }
                            let db_path = crate::store::db_path_for_account(&cur_uin);
                            let sweep_uin = cur_uin.clone();
                            let now_ms = crate::login::unix_now().saturating_mul(1000);
                            let swept: Vec<(String, Vec<String>)> =
                                tokio::task::spawn_blocking(move || {
                                    crate::chat::with_account_storage_lock(|| {
                                        let mut out = Vec::new();
                                        let Ok(mut store) =
                                            crate::store::MessageStore::open(&db_path)
                                        else {
                                            return out;
                                        };
                                        if store.ensure_storage_owner(&sweep_uin).is_err() {
                                            return out;
                                        }
                                        for tid in watch {
                                            let Ok(msgs) = store.messages_for(&tid, 500) else {
                                                continue;
                                            };
                                            if msgs.is_empty() {
                                                continue;
                                            }
                                            let Some((dur, start)) =
                                                store.load_thread_vanish(&tid)
                                            else {
                                                continue;
                                            };
                                            let setting = crate::chat::VanishSetting {
                                                duration_sec: dur,
                                                started_at_sec: start,
                                            };
                                            let dur_ms = dur.saturating_mul(1000);
                                            let start_ms = start.saturating_mul(1000);
                                            let mut expired_ids = Vec::new();
                                            for sm in msgs {
                                                if sm.text.trim()
                                                    == crate::chat::VANISH_EXPIRED_TEXT
                                                    || sm.raw_json.trim()
                                                        == crate::store::VANISH_TOMBSTONE_JSON
                                                {
                                                    continue;
                                                }
                                                let ts =
                                                    crate::clock::normalize_ts_ms(sm.ts);
                                                if ts < start_ms {
                                                    continue;
                                                }
                                                if now_ms.saturating_sub(ts) >= dur_ms
                                                    && setting.is_expired(ts, now_ms)
                                                {
                                                    expired_ids.push(sm.msg_id.clone());
                                                }
                                            }
                                            if !expired_ids.is_empty() {
                                                out.push((tid, expired_ids));
                                            }
                                        }
                                        out
                                    })
                                })
                                .await
                                .unwrap_or_default();
                            if swept.is_empty()
                                || crate::account_manager::active_uin() != cur_uin
                                || crate::account_manager::account_epoch() != cur_epoch
                            {
                                continue;
                            }
                            for (tid, ids) in swept {
                                let _ = gui_tx_vanish.send(GuiEvent::VanishExpired {
                                    thread_id: tid,
                                    expired_ids: ids,
                                });
                            }
                            ctx_vanish.request_repaint();
                        }
                    });
                }
                {
                    // Reminder tick (WaveA1): ké nhịp 2s của vanish sweep — claim
                    // message_reminders tới hạn qua mọi DB acc rồi bắn ReminderDue 1 lần.
                    // Không early-return theo VANISH_THREADS (reminder độc lập vanish).
                    let gui_tx_rem = gui_tx.clone();
                    let ctx_rem = egui_ctx.clone();
                    tokio::spawn(async move {
                        let mut tick = tokio::time::interval(Duration::from_secs(2));
                        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                        loop {
                            tick.tick().await;
                            let origin = crate::account_manager::active_stamp();
                            let cur_uin = origin.uin.clone();
                            if cur_uin.is_empty() {
                                continue;
                            }
                            let now_sec = crate::login::unix_now();
                            let _ = gui_tx_rem.send(GuiEvent::NoteReminderTick {
                                account: cur_uin.clone(),
                                epoch: crate::account_manager::account_epoch(),
                            });
                            ctx_rem.request_repaint();
                            let due: Vec<crate::store::ReminderItem> =
                                tokio::task::spawn_blocking(move || {
                                    let mut out = Vec::new();
                                    let db = crate::store::db_path_for_account(&cur_uin);
                                    match crate::store::MessageStore::open(&db)
                                        .and_then(|mut store| store.claim_due_reminders(now_sec))
                                    {
                                        Ok(items) => out.extend(items),
                                        Err(e) => crate::logger::log_error("worker::reminders", &format!("claim failed: {e}")),
                                    }
                                    out.sort_by_key(|r| r.due_at);
                                    out
                                })
                                .await
                                .unwrap_or_default();
                            if due.is_empty() {
                                continue;
                            }
                            let _ = gui_tx_rem.send(GuiEvent::ReminderDue { origin, items: due });
                            ctx_rem.request_repaint();
                        }
                    });
                }
                {
                    // Script per-thread trigger on_interval: nhịp 60s, chỉ DB acc đang dùng.
                    // RẺ: mở DB 1 lần/tick, chỉ chạy script tới hạn; outbox drain qua SendMessage.
                    let gui_tx_script = gui_tx.clone();
                    let ctx_script = egui_ctx.clone();
                    tokio::spawn(async move {
                        let mut tick = tokio::time::interval(Duration::from_secs(60));
                        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                        loop {
                            tick.tick().await;
                            let origin = crate::account_manager::active_stamp();
                            if origin.uin.is_empty()
                                || SWITCH_IN_PROGRESS.load(std::sync::atomic::Ordering::SeqCst)
                            {
                                continue;
                            }
                            let login_uin = origin.uin.clone();
                            let now_sec = crate::login::unix_now();
                            let due: Vec<(
                                String,
                                String,
                                Vec<crate::chat::Thread>,
                                Vec<crate::thread_script::ThreadScript>,
                            )> = tokio::task::spawn_blocking({
                                let login_uin = login_uin.clone();
                                move || {
                                    let mut out = Vec::new();
                                    // DB của acc đang dùng (per-acc path).
                                    let db = crate::store::db_path_for_account(&login_uin);
                                    {
                                        let store = match crate::store::MessageStore::open(&db) {
                                            Ok(s) => s,
                                            Err(_) => return out,
                                        };
                                        let enabled = store.all_enabled_scripts();
                                        if enabled.is_empty() {
                                            return out;
                                        }
                                        let threads =
                                            load_hydrated_threads_for_account(&login_uin, 20);
                                        // Gom theo thread: chỉ script interval + tới hạn.
                                        let mut by_thread: std::collections::HashMap<
                                            String,
                                            Vec<crate::thread_script::ThreadScript>,
                                        > = std::collections::HashMap::new();
                                        for s in enabled {
                                            if let crate::thread_script::TriggerKind::OnInterval(
                                                every,
                                            ) = crate::thread_script::parse_trigger(
                                                &s.trigger,
                                                &s.trigger_arg,
                                            ) {
                                                let last: i64 = store
                                                    .thread_kv_get(
                                                        &s.thread_id,
                                                        &crate::thread_script::last_run_key(s.id),
                                                    )
                                                    .and_then(|v| v.parse().ok())
                                                    .unwrap_or(0);
                                                if crate::thread_script::interval_due(
                                                    last, every, now_sec,
                                                ) {
                                                    by_thread
                                                        .entry(s.thread_id.clone())
                                                        .or_default()
                                                        .push(s);
                                                }
                                            }
                                        }
                                        for (tid, scripts) in by_thread {
                                            out.push((db.clone(), tid, threads.clone(), scripts));
                                        }
                                    }
                                    out
                                }
                            })
                            .await
                            .unwrap_or_default();
                            for (db, tid, snapshot, scripts) in due {
                                let ev = crate::thread_script::ScriptEvent::interval();
                                for s in &scripts {
                                    if SWITCH_IN_PROGRESS.load(std::sync::atomic::Ordering::SeqCst)
                                        || crate::account_manager::active_stamp() != origin
                                    {
                                        break;
                                    }
                                    match crate::thread_script::run_script(
                                        &db, &snapshot, &tid, s, &ev,
                                    ) {
                                        Ok(res) => {
                                            for o in res.outbox {
                                                if SWITCH_IN_PROGRESS.load(std::sync::atomic::Ordering::SeqCst)
                                                    || crate::account_manager::active_stamp() != origin
                                                {
                                                    break;
                                                }
                                                if let Some(wtx) = WORKER_TX.get() {
                                                    let is_group = snapshot
                                                        .iter()
                                                        .find(|t| t.id == o.thread_id)
                                                        .map(|t| t.is_group)
                                                        .unwrap_or(false);
                                                    // Drain outbox qua SendMessage có sẵn.
                                                    let _ = wtx.send(WorkerCmd::SendMessage {
                                                        origin: origin.clone(),
                                                        client_id: None,
                                                        to_id: o.thread_id.clone(),
                                                        text: o.text.clone(),
                                                        is_group,
                                                    });
                                                }
                                            }
                                            for t in res.toasts {
                                                let _ = gui_tx_script.send(
                                                    GuiEvent::ScriptToast {
                                                        thread_id: tid.clone(),
                                                        message: t,
                                                    },
                                                );
                                            }
                                            let _ = gui_tx_script.send(
                                                GuiEvent::ScriptLogsUpdated { thread_id: tid.clone() },
                                            );
                                            ctx_script.request_repaint();
                                        }
                                        Err(e) => {
                                            crate::thread_script::persist_error_log(
                                                &db,
                                                &tid,
                                                &s.name,
                                                &e.to_string(),
                                            );
                                            let _ = gui_tx_script.send(
                                                GuiEvent::ScriptLogsUpdated { thread_id: tid.clone() },
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    });
                }
                {
                    let s_kw = session.clone();
                    let gui_tx_kw = gui_tx.clone();
                    let ctx_kw = egui_ctx.clone();
                    tokio::spawn(async move {
                        let s = s_kw.lock().await.clone();
                        if s.login.is_some() {
                            if let Some(tx) = WORKER_TX.get() {
                                let _ = tx.send(WorkerCmd::RefreshThreads);
                            }
                            if let Ok(kws) = crate::chat::fetch_sticker_suggest_keywords(&s).await {
                                if !kws.is_empty() {
                                    let _ = gui_tx_kw
                                        .send(GuiEvent::StickerSuggestKeywordsLoaded(kws));
                                    ctx_kw.request_repaint();
                                }
                            }
                        }
                    });
                }

                let call_bridge = std::sync::Arc::new(crate::call::CallBridge::spawn(
                    session.clone(),
                    gui_tx.clone(),
                    egui_ctx.clone(),
                    live_link_generation,
                ));

                // 1) Real-time `zpw_ws` WebSocket loop for instant chat messages + VoIP events
                {
                    let s_ws = session.clone();
                    let cb = call_bridge.clone();
                    let gui_tx_ws = gui_tx.clone();
                    let ctx_ws = egui_ctx.clone();
                    tokio::spawn(async move {
                        let mut link: Option<WsLink> = None;
                        let mut cooldown: Option<crate::ws_supervisor::Cooldown> = None;
                        let (retry_tx, mut retry_rx) = tokio::sync::mpsc::channel(4);
                        let _ = WS_RETRY_TX.set(retry_tx);
                        let mut shown: Option<crate::connection_state::Snapshot> = None;
                        loop {
                            let (s_snap, wanted, wanted_gen, spawn_owner) = {
                                let g = s_ws.lock().await;
                                let stamp = crate::account_manager::active_stamp();
                                let (gen_id, wanted_gen) = POLL_STATE.current_with_id();
                                let wanted = crate::ws_supervisor::wanted_identity(
                                    g.login.as_ref().map(|l| l.uin.as_str()),
                                    g.zpw_sek.as_deref().unwrap_or_default(),
                                    &stamp,
                                    gen_id,
                                )
                                .map(|w| w.with_proxy(g.proxy_url.as_deref()));
                                let spawn_owner = wanted
                                    .as_ref()
                                    .filter(|w| {
                                        crate::ws_supervisor::should_spawn(
                                            link.as_ref().map(|l| &l.identity),
                                            w,
                                            cooldown.as_ref(),
                                            tokio::time::Instant::now(),
                                        )
                                    })
                                    .map(|_| crate::socket::reserve_active_owner())
                                    .filter(|_| {
                                        let still = crate::account_manager::active_stamp() == stamp;
                                        if !still {
                                            crate::socket::revoke_active_owner();
                                        }
                                        still
                                    });
                                (g.clone(), wanted, wanted_gen, spawn_owner)
                            };
                            if let Some(wanted) = wanted {
                                if let Some(owner) = spawn_owner {
                                    let handle =
                                        crate::socket::spawn_reserved_with_retry(s_snap.clone(), owner);
                                    let snap = crate::connection_state::board().record_now(
                                        &wanted.stamp(),
                                        wanted.generation,
                                        &crate::connection_state::ConnEvent::Link(handle.status.borrow().clone()),
                                    );
                                    if shown.as_ref() != Some(&snap) {
                                        ctx_ws.request_repaint();
                                    }
                                    shown = Some(snap);
                                    link = Some(WsLink {
                                        rx: handle.events,
                                        status: handle.status,
                                        status_open: true,
                                        retry: handle.retry,
                                        identity: wanted,
                                        gen: wanted_gen,
                                    });
                                } else if link.as_ref().is_some_and(|l| l.identity != wanted) {
                                    link = None;
                                }
                                if let Some(l) = link.as_mut() {
                                    let ws_uin = l.identity.uin.clone();
                                    let ws_gen = l.identity.epoch;
                                    let ws_turn = l.gen.clone();
                                    let ws_link_gen = l.identity.generation;
                                    let mut ended = false;
                                    let woke = tokio::select! {
                                        ev = l.rx.recv() => Ok(ev),
                                        changed = l.status.changed(), if l.status_open => {
                                            l.status_open = changed.is_ok();
                                            Err(())
                                        }
                                        Some(ticket) = retry_rx.recv() => {
                                            let stamp = l.identity.stamp();
                                            let status = l.status.borrow().clone();
                                            if crate::connection_state::retry_applies(
                                                &ticket,
                                                &crate::account_manager::active_stamp(),
                                                SWITCH_IN_PROGRESS.load(std::sync::atomic::Ordering::SeqCst),
                                                live_link_generation(),
                                                &crate::connection_state::RunningLink {
                                                    stamp: &stamp,
                                                    generation: l.identity.generation,
                                                    status: &status,
                                                },
                                            ) {
                                                l.retry.request(ticket.wait);
                                            }
                                            Err(())
                                        }
                                        _ = tokio::time::sleep(Duration::from_millis(1500)) => Err(()),
                                    };
                                    match woke {
                                        Ok(Some(ev)) => {
                                            if !session_matches_activation(&s_snap, &ws_uin, ws_gen)
                                                || !POLL_STATE.is_current(&l.gen)
                                            {
                                                continue;
                                            }
                                            if ev.cmd == crate::socket::CMD_AUTHEN {
                                                cooldown = None;
                                            }
                                            crate::reactions::trace_ws_payload(
                                                ev.cmd,
                                                ev.sub_cmd,
                                                &ev.payload,
                                            );
                                            let data_node = ev
                                                .payload
                                                .get("data")
                                                .unwrap_or(&ev.payload);
                                            for voip_ev in
                                                crate::call::extract_voip_controls(data_node)
                                            {
                                                cb.handle_control_event(
                                                    crate::account_manager::AccountStamp::new(ws_uin.clone(), ws_gen),
                                                    ws_link_gen,
                                                    voip_ev,
                                                );
                                            }
                                            crate::chat::dispatch_file_done_controls(
                                                &crate::account_manager::AccountStamp::new(ws_uin.clone(), ws_gen),
                                                data_node,
                                            );
                                            let mute_evs = crate::chat::extract_mute_controls(
                                                data_node,
                                                crate::login::unix_now(),
                                            );
                                            if !mute_evs.is_empty()
                                                && session_matches_activation(
                                                    &s_snap, &ws_uin, ws_gen,
                                                )
                                            {
                                                bump_mute_sync_epoch();
                                                let _ = gui_tx_ws.send(
                                                    GuiEvent::MuteEventsReceived {
                                                        account: ws_uin.clone(),
                                                        epoch: ws_gen,
                                                        events: mute_evs,
                                                    },
                                                );
                                                ctx_ws.request_repaint();
                                            }
                                            let (typing_evs, seen_evs) =
                                                crate::chat::extract_typing_and_seen_controls(data_node);
                                            if !typing_evs.is_empty() {
                                                let _ = gui_tx_ws.send(GuiEvent::TypingEventsReceived {
                                                    origin: crate::account_manager::AccountStamp::new(ws_uin.clone(), ws_gen),
                                                    events: typing_evs,
                                                });
                                                ctx_ws.request_repaint();
                                            }
                                            if !seen_evs.is_empty() {
                                                let _ = gui_tx_ws.send(GuiEvent::SeenEventsReceived {
                                                    origin: crate::account_manager::AccountStamp::new(ws_uin.clone(), ws_gen),
                                                    events: seen_evs,
                                                });
                                                ctx_ws.request_repaint();
                                            }
                                            let react_evs =
                                                crate::reactions::parse_reaction_events(data_node);
                                            if !react_evs.is_empty() {
                                                let _ = gui_tx_ws
                                                    .send(GuiEvent::ReactionEventsReceived(react_evs));
                                                ctx_ws.request_repaint();
                                            }
                                            let archived_evs =
                                                crate::chat::extract_archived_chat_controls(data_node);
                                            let archived_status_evs =
                                                crate::chat::extract_archived_chat_status_controls(
                                                    data_node,
                                                );
                                            if !archived_evs.is_empty()
                                                || !archived_status_evs.is_empty()
                                            {
                                                dispatch_archived_control_events(
                                                    archived_evs,
                                                    archived_status_evs,
                                                    &s_snap,
                                                    ws_gen,
                                                    &gui_tx_ws,
                                                    &ctx_ws,
                                                );
                                            }

                                            let sync_evs =
                                                crate::chat::extract_sync_control_events_v2(data_node);
                                            if !sync_evs.is_empty() {
                                                let s_sync = s_snap.clone();
                                                let gui_tx_sync = gui_tx_ws.clone();
                                                let ctx_sync = ctx_ws.clone();
                                                tokio::spawn(async move {
                                                    handle_mobile_sync_controls(
                                                        sync_evs,
                                                        s_sync,
                                                        gui_tx_sync,
                                                        ctx_sync,
                                                        true,
                                                    )
                                                    .await;
                                                });
                                            }
                                            if ev.is_chat_ish() {
                                                let mut ws_threads = Vec::new();
                                                if let Some(li) = s_snap.login.as_ref() {
                                                    if !li.send2me_id.is_empty() {
                                                        ws_threads.push(Thread {
                                                            presentation: Default::default(),
                                                            unread: Default::default(),
                                                            id: li.send2me_id.clone(),
                                                            name: "Cloud của tôi (Lưu trữ)"
                                                                .into(),
                                                            preview: String::new(),
                                                            time: String::new(),
                                                            avatar: None,
                                                            is_group: false,
                                                            messages: Vec::new(),
                                                            vanish: None,
                                                        });
                                                    }
                                                }
                                                if let Ok(known) = KNOWN_THREADS.lock() {
                                                    if known.0 == ws_uin && known.1 == ws_gen {
                                                        for (id, name, is_group) in known.2.iter() {
                                                            if !ws_threads.iter().any(|t| &t.id == id) {
                                                                ws_threads.push(Thread {
                                                                    presentation: Default::default(),
                                                                    unread: Default::default(),
                                                                    id: id.clone(),
                                                                    name: name.clone(),
                                                                    preview: String::new(),
                                                                    time: String::new(),
                                                                    avatar: None,
                                                                    is_group: *is_group,
                                                                    messages: Vec::new(),
                                                                    vanish: None,
                                                                });
                                                            }
                                                        }
                                                    }
                                                }
                                                crate::chat::merge_previews_for_account(
                                                    &mut ws_threads,
                                                    &ev.payload,
                                                    Some(&ws_uin),
                                                );
                                                ws_threads.retain(|t| !t.messages.is_empty());
                                                if !ws_threads.is_empty()
                                                    && session_matches_activation(
                                                        &s_snap, &ws_uin, ws_gen,
                                                    )
                                                {
                                                    let _ = gui_tx_ws.send(
                                                        GuiEvent::LiveThreadsUpdated {
                                                            account: ws_uin.clone(),
                                                            epoch: ws_gen,
                                                            threads: ws_threads.clone(),
                                                        },
                                                    );
                                                    ctx_ws.request_repaint();
                                                    auto_reply_incoming(
                                                        &crate::account_manager::AccountStamp::new(ws_uin.clone(), ws_gen),
                                                        &ws_turn,
                                                        &ws_threads,
                                                    );
                                                    let needs_resolve = ws_threads.iter().any(|t| {
                                                        !t.presentation.contact_name
                                                            && (t.name.is_empty()
                                                                || crate::chat::is_placeholder_thread_name(&t.name, &t.id)
                                                                || crate::chat::is_generic_thread_name(&t.name))
                                                    });
                                                    if needs_resolve {
                                                        let s_bg = s_snap.clone();
                                                        let uin_bg = ws_uin.clone();
                                                        let gui_tx_bg = gui_tx_ws.clone();
                                                        let ctx_bg = ctx_ws.clone();
                                                        tokio::spawn(async move {
                                                            let mut resolved = ws_threads;
                                                            crate::chat::resolve_thread_names(
                                                                &s_bg,
                                                                &mut resolved,
                                                            )
                                                            .await;
                                                            if session_matches_activation(
                                                                &s_bg, &uin_bg, ws_gen,
                                                            ) {
                                                                let _ = gui_tx_bg.send(
                                                                    GuiEvent::ThreadsUpdated {
                                                                        account: uin_bg,
                                                                        epoch: ws_gen,
                                                                        threads: resolved,
                                                                    },
                                                                );
                                                                ctx_bg.request_repaint();
                                                            }
                                                        });
                                                    }
                                                }
                                            }
                                        }
                                        Ok(None) => ended = true,
                                        Err(()) => {}
                                    }
                                    let status = l.status.borrow().clone();
                                    let snap = crate::connection_state::board().record_now(
                                        &l.identity.stamp(),
                                        l.identity.generation,
                                        &crate::connection_state::ConnEvent::Link(status.clone()),
                                    );
                                    if shown.as_ref() != Some(&snap) {
                                        ctx_ws.request_repaint();
                                    }
                                    shown = Some(snap);
                                    if status == crate::socket::LinkStatus::Online {
                                        cooldown = None;
                                    }
                                    if ended {
                                        let ended_link = link.take();
                                        match (ended_link, status) {
                                            (
                                                Some(ended_link),
                                                crate::socket::LinkStatus::AuthRejected { .. },
                                            ) => {
                                                cooldown = Some(crate::ws_supervisor::next_cooldown(
                                                    cooldown.as_ref(),
                                                    &ended_link.identity,
                                                    tokio::time::Instant::now(),
                                                ));
                                                let rejection = crate::connection_state::board().pending_rejection(
                                                    &ended_link.identity.stamp(),
                                                    ended_link.identity.generation,
                                                );
                                                tokio::spawn(confirm_ws_rejection(
                                                    s_ws.clone(),
                                                    ended_link.identity,
                                                    ended_link.gen,
                                                    rejection,
                                                    gui_tx_ws.clone(),
                                                    ctx_ws.clone(),
                                                ));
                                            }
                                            _ => tokio::time::sleep(Duration::from_millis(500)).await,
                                        }
                                    }
                                } else {
                                    tokio::time::sleep(Duration::from_secs(2)).await;
                                }
                            } else {
                                link = None;
                                crate::connection_state::board().clear();
                                shown = None;
                                tokio::time::sleep(Duration::from_secs(3)).await;
                            }
                        }
                    });
                }

                // 2) Background HTTP long-poll fallback for VoIP & mute control events (`lp_control`)
                {
                    let s_ctrl = session.clone();
                    let cb = call_bridge.clone();
                    let gui_tx_ctrl = gui_tx.clone();
                    let ctx_ctrl = egui_ctx.clone();
                    tokio::spawn(async move {
                        loop {
                            let (s_snap, poll_stamp, gen, ctrl_turn) = {
                                let g = s_ctrl.lock().await;
                                (
                                    g.clone(),
                                    crate::account_manager::active_stamp(),
                                    CTRL_POLL_STATE.current(),
                                    live_link_generation(),
                                )
                            };
                            if s_snap.login.is_some() {
                                let cur_uin = s_snap
                                    .login
                                    .as_ref()
                                    .map(|l| l.uin.as_str())
                                    .unwrap_or_default()
                                    .to_string();
                                if poll_stamp.uin != cur_uin {
                                    tokio::time::sleep(Duration::from_secs(3)).await;
                                    continue;
                                }
                                let poll_gen = poll_stamp.epoch;
                                let ctrl_res = {
                                    let mut st = gen.lock().await;
                                    tokio::select! {
                                        res = crate::call::poll_control_events_raw(&s_snap, &mut st) => res,
                                        () = crate::poll_slot::until_ended(|| {
                                            crate::account_manager::active_stamp() == poll_stamp
                                                && CTRL_POLL_STATE.is_current(&gen)
                                        }) => continue,
                                    }
                                };
                                if let Ok(raw) = ctrl_res {
                                    if !crate::generation_cell::batch_applies(&CTRL_POLL_STATE, &gen, &poll_stamp, &crate::account_manager::active_stamp()) {
                                        continue;
                                    }
                                    let batch = raw.apply(&poll_stamp);
                                    for ev in batch.voip {
                                        cb.handle_control_event(
                                            crate::account_manager::AccountStamp::new(cur_uin.clone(), poll_gen),
                                            ctrl_turn,
                                            ev,
                                        );
                                    }
                                    if !batch.mute.is_empty()
                                        && session_matches_activation(&s_snap, &cur_uin, poll_gen)
                                    {
                                        bump_mute_sync_epoch();
                                        let _ = gui_tx_ctrl.send(GuiEvent::MuteEventsReceived {
                                            account: cur_uin.clone(),
                                            epoch: poll_gen,
                                            events: batch.mute,
                                        });
                                        ctx_ctrl.request_repaint();
                                    }
                                    if batch.mute_needs_resync
                                        && session_matches_activation(&s_snap, &cur_uin, poll_gen)
                                    {
                                        let s_mute = s_snap.clone();
                                        let uin_mute = cur_uin.clone();
                                        let gui_tx_mute = gui_tx_ctrl.clone();
                                        let ctx_mute = ctx_ctrl.clone();
                                        tokio::spawn(async move {
                                            resync_mute_snapshot_with_retry(
                                                &s_mute,
                                                &uin_mute,
                                                poll_gen,
                                                &gui_tx_mute,
                                                &ctx_mute,
                                            )
                                            .await;
                                        });
                                    }
                                    if !batch.typing.is_empty() && session_matches_active(&s_snap) {
                                        let _ = gui_tx_ctrl
                                            .send(GuiEvent::TypingEventsReceived {
                                                origin: crate::account_manager::AccountStamp::new(cur_uin.clone(), poll_gen),
                                                events: batch.typing,
                                            });
                                        ctx_ctrl.request_repaint();
                                    }
                                    if !batch.seen.is_empty() && session_matches_active(&s_snap) {
                                        let _ = gui_tx_ctrl
                                            .send(GuiEvent::SeenEventsReceived {
                                                origin: crate::account_manager::AccountStamp::new(cur_uin.clone(), poll_gen),
                                                events: batch.seen,
                                            });
                                        ctx_ctrl.request_repaint();
                                    }
                                    if !batch.archived_chat.is_empty()
                                        || !batch.archived_chat_status.is_empty()
                                    {
                                        dispatch_archived_control_events(
                                            batch.archived_chat,
                                            batch.archived_chat_status,
                                            &s_snap,
                                            poll_gen,
                                            &gui_tx_ctrl,
                                            &ctx_ctrl,
                                        );
                                    }
                                    if batch.archived_status_needs_resync
                                        && session_matches_activation(&s_snap, &cur_uin, poll_gen)
                                    {
                                        let s_status = s_snap.clone();
                                        let gui_tx_status = gui_tx_ctrl.clone();
                                        let ctx_status = ctx_ctrl.clone();
                                        tokio::spawn(async move {
                                            sync_archived_chat_status_for_session(
                                                &s_status,
                                                &gui_tx_status,
                                                &ctx_status,
                                                None,
                                                poll_gen,
                                            )
                                            .await;
                                        });
                                    }
                                    if !batch.sync.is_empty() && session_matches_active(&s_snap) {
                                        let s_sync = s_snap.clone();
                                        let gui_tx_sync = gui_tx_ctrl.clone();
                                        let ctx_sync = ctx_ctrl.clone();
                                        let sync_evs = batch.sync;
                                        tokio::spawn(async move {
                                            handle_mobile_sync_controls(
                                                sync_evs,
                                                s_sync,
                                                gui_tx_sync,
                                                ctx_sync,
                                                false,
                                            )
                                            .await;
                                        });
                                    }
                                } else {
                                    tokio::time::sleep(Duration::from_secs(5)).await;
                                }
                            } else {
                                tokio::time::sleep(Duration::from_secs(3)).await;
                            }
                        }
                    });
                }

                // 3) Periodic GitHub Releases API update checker (polls every 30 minutes)
                {
                    let gui_tx_upd = gui_tx.clone();
                    let ctx_upd = egui_ctx.clone();
                    tokio::spawn(async move {
                        let mut ticker = tokio::time::interval(Duration::from_secs(30 * 60));
                        // First tick fires immediately; skip it because ZaloGuiApp::new already
                        // dispatches an initial CheckForUpdates on startup.
                        ticker.tick().await;
                        loop {
                            ticker.tick().await;
                            let res = fetch_github_latest_release(receive_beta_updates()).await;
                            let _ = gui_tx_upd.send(GuiEvent::UpdateCheckFinished {
                                result: res,
                                silent: true,
                            });
                            ctx_upd.request_repaint();
                        }
                    });
                }

                // Inactive accounts keep a passive socket so they still notify (multi-account).
                {
                    let gui_tx_bg = gui_tx.clone();
                    let ctx_bg = egui_ctx.clone();
                    let sink: crate::background_accounts::ActivitySink =
                        std::sync::Arc::new(move |activity| {
                            // A closed UI channel means the app is shutting down.
                            let _ = gui_tx_bg.send(GuiEvent::BackgroundAccountActivity(activity));
                            ctx_bg.request_repaint();
                        });
                    tokio::spawn(crate::background_accounts::supervise(session.clone(), sink));
                }

                {
                    let gui_tx_lock = gui_tx.clone();
                    let ctx_lock = egui_ctx.clone();
                    tokio::spawn(async move {
                        let mut tick = tokio::time::interval(Duration::from_secs(5));
                        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                        tick.tick().await;
                        let mut last_wall = crate::login::unix_now();
                        loop {
                            tick.tick().await;
                            let now_wall = crate::login::unix_now();
                            if let Some(jump_secs) =
                                crate::app_lock::classify_sleep_jump(last_wall, now_wall, true)
                            {
                                let _ = gui_tx_lock.send(GuiEvent::SystemWakeDetected { jump_secs });
                                ctx_lock.request_repaint();
                            } else if IDLE_LOCK_TIMEOUT_SECS
                                .load(std::sync::atomic::Ordering::Relaxed)
                                > 0
                            {
                                let _ = gui_tx_lock.send(GuiEvent::LockWatchdogTick);
                                ctx_lock.request_repaint();
                            }
                            last_wall = now_wall;
                        }
                    });
                }

                let mut current_qr_task: Option<tokio::task::JoinHandle<()>> = None;
                let mut current_password_task: Option<tokio::task::JoinHandle<()>> = None;
                let mut backup_operation: Option<std::sync::Arc<BackupOperation>> = None;

                let media_decode_sem = std::sync::Arc::new(tokio::sync::Semaphore::new(
                    crate::media_resources::ACTIVE_JOBS,
                ));
                let media_fetch_sem = std::sync::Arc::new(tokio::sync::Semaphore::new(16));
                let video_thumb_sem = std::sync::Arc::new(tokio::sync::Semaphore::new(2));
                #[derive(Clone, Copy)]
                struct HistoryLoadRequest {
                    is_group: bool,
                    have: usize,
                    user_initiated: bool,
                }
                struct HistoryLoadInflightEntry {
                    owner_id: u64,
                    followup_explicit: Option<HistoryLoadRequest>,
                    followup_refresh: Option<HistoryLoadRequest>,
                }
                let history_load_seq =
                    std::sync::Arc::new(std::sync::atomic::AtomicU64::new(1));
                let history_wipe_gen =
                    std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
                let history_wipe_gate = std::sync::Arc::new(std::sync::Mutex::new(()));
                // Tier 4 locks for LoadGroupHistory coalescing, DB window, cloud resume, and pending writes.
                let history_load_inflight = std::sync::Arc::new(std::sync::Mutex::new(
                    std::collections::HashMap::<(u64, u64, String), HistoryLoadInflightEntry>::new(),
                ));
                let history_db_min_window = std::sync::Arc::new(std::sync::Mutex::new(
                    std::collections::HashMap::<(u64, u64, String), usize>::new(),
                ));
                let history_cloud_resume = std::sync::Arc::new(std::sync::Mutex::new(
                    std::collections::HashMap::<(u64, u64, String), (String, bool)>::new(),
                ));
                let history_db_cursor = std::sync::Arc::new(std::sync::Mutex::new(
                    std::collections::HashMap::<
                        (u64, u64, String),
                        crate::history_sync::HistoryCursorState,
                    >::new(),
                ));
                let history_pending_persist = std::sync::Arc::new(std::sync::Mutex::new(
                    std::collections::HashMap::<(u64, u64, String), Thread>::new(),
                ));
                let backup_image_sem = std::sync::Arc::new(tokio::sync::Semaphore::new(2));
                let (persist_tx, persist_rx) =
                    std::sync::mpsc::channel::<crate::persist_queue::PersistJob>();
                let gui_tx_persist = gui_tx.clone();
                let ctx_persist = egui_ctx.clone();
                let wipe_gen_persist = std::sync::Arc::clone(&history_wipe_gen);
                let _ = std::thread::Builder::new()
                    .name("persist-threads".into())
                    .spawn(move || {
                        let mut summaries = crate::persist_queue::SummaryCache::default();
                        let mut retry = crate::persist_queue::RetryQueue::default();
                        let run = |job: crate::persist_queue::PersistJob,
                                       summaries: &mut crate::persist_queue::SummaryCache,
                                       retry: &mut crate::persist_queue::RetryQueue| {
                            match job {
                                crate::persist_queue::PersistJob::Write(batch) => {
                                    let tickets = batch.tickets;
                                    if persist_batch_is_active(&batch) {
                                        let generation = wipe_gen_persist.load(std::sync::atomic::Ordering::SeqCst);
                                        let mut slot = Some(retry.merge(batch, generation));
                                        match crate::persist_queue::write_from(&mut slot, summaries) {
                                            Ok(_) => retry.written(),
                                            Err(e) => crate::logger::log_error("persist_threads", &e.to_string()),
                                        }
                                        if let Some(failed) = slot {
                                            retry.keep(failed, generation);
                                        }
                                    }
                                    crate::persist_queue::note_settled(tickets);
                                }
                                crate::persist_queue::PersistJob::Clear(job) => {
                                    retry.forget_thread(&job.thread_id);
                                    let marked = if job.origin == crate::account_manager::active_stamp() {
                                        crate::persist_queue::clear(&job).map_err(|_| {
                                            crate::logger::log_error("persist_threads::clear", "local clear failed and was rolled back");
                                            "không ghi được dữ liệu trên máy".to_string()
                                        })
                                    } else {
                                        crate::logger::log_error("persist_threads::clear", "account changed before the clear ran");
                                        Err("tài khoản đã đổi".to_string())
                                    };
                                    let (result, tombstone) = match marked {
                                        Ok(record) => (Ok(()), record),
                                        Err(e) => (Err(e), crate::tombstone::TombstoneRecord::default()),
                                    };
                                    let _ = gui_tx_persist.send(GuiEvent::LocalThreadCleared {
                                        origin: job.origin,
                                        op_id: job.op_id,
                                        kind: job.kind,
                                        result,
                                        tombstone,
                                    });
                                    ctx_persist.request_repaint();
                                }
                                crate::persist_queue::PersistJob::Delete(job) => {
                                    retry.forget_thread(&job.thread_id);
                                    let marked = if job.origin == crate::account_manager::active_stamp() {
                                        crate::persist_queue::delete(&job, summaries).map_err(|_| {
                                            crate::logger::log_error("persist_threads::delete", "local delete failed and was rolled back");
                                            "không ghi được dữ liệu trên máy".to_string()
                                        })
                                    } else {
                                        crate::logger::log_error("persist_threads::delete", "account changed before the delete ran");
                                        Err("tài khoản đã đổi".to_string())
                                    };
                                    let (result, tombstone) = match marked {
                                        Ok((cancelled, record)) => (Ok(cancelled), record),
                                        Err(e) => (Err(e), crate::tombstone::TombstoneRecord::default()),
                                    };
                                    let _ = gui_tx_persist.send(GuiEvent::LocalThreadDeleted {
                                        origin: job.origin,
                                        op_id: job.op_id,
                                        result,
                                        tombstone,
                                    });
                                    ctx_persist.request_repaint();
                                }
                            }
                        };
                        while let Ok(first) = persist_rx.recv() {
                            crate::persist_queue::drain(
                                first,
                                || persist_rx.try_recv().ok(),
                                |job| run(job, &mut summaries, &mut retry),
                            );
                        }
                    });
                while let Some(cmd) = cmd_rx.recv().await {
                    let cmd = match cmd {
                        WorkerCmd::ReloginAfterExpiry { origin } => {
                            if crate::account_manager::active_stamp() == origin
                                && !QR_LOGIN_ACTIVE.load(std::sync::atomic::Ordering::SeqCst)
                            {
                                WorkerCmd::RequestQr
                            } else {
                                continue;
                            }
                        }
                        WorkerCmd::SendMessage { origin, client_id: None, to_id, text, is_group } => WorkerCmd::SendMessage {
                            origin,
                            client_id: Some(crate::chat::next_client_message_id()),
                            to_id,
                            text,
                            is_group,
                        },
                        other => other,
                    };
                    if let Some(origin) = send_origin(&cmd) {
                        if *origin != crate::account_manager::active_stamp()
                            || SWITCH_IN_PROGRESS.load(std::sync::atomic::Ordering::SeqCst)
                        {
                            crate::logger::log_error("worker::stale_account", "warning: dropped send: account changed");
                            if let WorkerCmd::SendMessage { origin, client_id: Some(id), to_id, text, is_group } = &cmd {
                                keep_dropped_send(origin, *id, to_id, *is_group, text).await;
                            }
                            if let Some(failed) = dropped_send_failure(&cmd) {
                                let _ = gui_tx.send(failed);
                                egui_ctx.request_repaint();
                            }
                            if let WorkerCmd::SendVoice { voice_path, voice_dir, .. } = &cmd {
                                let _ = std::fs::remove_file(voice_path);
                                if let Some(d) = voice_dir.as_ref() {
                                    let _ = std::fs::remove_dir(d);
                                }
                            }
                            continue;
                        }
                    }
                    match cmd {
                        WorkerCmd::ReloginAfterExpiry { .. } => {}
                        WorkerCmd::PickDesktopBackup { operation } => {
                            backup_operation = Some(operation.clone());
                            let tx = gui_tx.clone();
                            let ctx = egui_ctx.clone();
                            tokio::task::spawn_blocking(move || {
                                let path = if operation.is_cancelled() {
                                    None
                                } else {
                                    super::attachments::pick_single_file()
                                };
                                let _ = tx.send(GuiEvent::BackupFileSelected { operation, path });
                                ctx.request_repaint();
                            });
                        }
                        WorkerCmd::RecoverDesktopBackupKey { path, operation } => {
                            backup_operation = Some(operation.clone());
                            let tx = gui_tx.clone();
                            let ctx = egui_ctx.clone();
                            let session = session.clone();
                            tokio::spawn(async move {
                                let valid = session.lock().await.login.as_ref()
                                    .is_some_and(|login| login.uin == operation.account_id);
                                let result = if valid && !operation.is_cancelled() {
                                    crate::backup_recovery::recover(path, &operation.cancelled).await
                                } else {
                                    Err("Đã hủy tìm khóa".into())
                                };
                                let _ = tx.send(GuiEvent::BackupKeyRecovered { operation, result });
                                ctx.request_repaint();
                            });
                        }
                        WorkerCmd::ImportDesktopBackup { path, key, operation } => {
                            use std::sync::atomic::Ordering;
                            if BACKUP_RUNNING.swap(true, Ordering::SeqCst) {
                                let _ = gui_tx.send(GuiEvent::BackupImportFinished {
                                    operation,
                                    result: Err("Đang có bản sao lưu khác được nhập".into()),
                                });
                                egui_ctx.request_repaint();
                                continue;
                            }

                            backup_operation = Some(operation.clone());
                            let tx = gui_tx.clone();
                            let ctx = egui_ctx.clone();
                            let session_clone = session.clone();
                            tokio::spawn(async move {
                                let valid = session_clone.lock().await.login.as_ref()
                                    .is_some_and(|login| login.uin == operation.account_id);
                                let result = if !valid {
                                    Err("Tài khoản đã thay đổi".into())
                                } else {
                                    let task = operation.clone();
                                    let progress_tx = tx.clone();
                                    let progress_ctx = ctx.clone();
                                    tokio::task::spawn_blocking(move || {
                                        if task.is_cancelled() {
                                            return Err("Đã hủy nhập bản sao lưu".into());
                                        }
                                        let file = std::fs::File::open(path).map_err(|_| "Không thể mở tệp sao lưu".to_string())?;
                                        let mut store = crate::store::MessageStore::open_for_backup_account(&task.account_id)
                                            .map_err(|_| "Không thể mở dữ liệu cục bộ".to_string())?;
                                        let report = crate::backup::import_encrypted_backup_with_progress(
                                            file, &key, &task.account_id, &mut store, &task.cancelled, &|phase| {
                                                let _ = progress_tx.send(GuiEvent::BackupProgress {
                                                    operation: task.clone(),
                                                    phase: phase.to_owned(),
                                                });
                                                progress_ctx.request_repaint();
                                            },
                                        ).map_err(|e| e.to_string())?;
                                        let mut threads = Vec::new();
                                        let refreshed = store.hydrate_threads(&mut threads, crate::store::MessageStore::PRELOAD_MSGS).is_ok();
                                        Ok((report, threads, refreshed))
                                    }).await.unwrap_or_else(|_| Err("Tác vụ nhập kết thúc ngoài dự kiến".into()))
                                };
                                // Wipe must see the import's terminal event before publishing its own.
                                let _ = tx.send(GuiEvent::BackupImportFinished { operation, result });
                                BACKUP_RUNNING.store(false, Ordering::SeqCst);
                                ctx.request_repaint();
                            });
                        }
                        WorkerCmd::ReadNotificationAuthorization { request_id }
                        | WorkerCmd::RequestNotificationAuthorization { request_id } => {
                            let request = matches!(
                                cmd, WorkerCmd::RequestNotificationAuthorization { .. }
                            );
                            let tx = gui_tx.clone();
                            tokio::spawn(async move {
                                let result = if request {
                                    crate::native_notifications::request_if_user_action(true).await
                                } else {
                                    crate::native_notifications::status().await
                                };
                                // Closing the UI receiver is normal during shutdown.
                                let _ = tx.send(GuiEvent::NotificationAuthorization {
                                    request_id, result,
                                });
                            });
                        }
                        WorkerCmd::AckReminders { origin, ids } => {
                            tokio::task::spawn_blocking(move || {
                                let db = crate::store::db_path_for_account(&origin.uin);
                                let acked = crate::store::MessageStore::open(&db)
                                    .and_then(|mut store| store.acknowledge_reminders(&ids));
                                if let Err(e) = acked {
                                    crate::logger::log_error("worker::reminders", &format!("ack failed: {e}"));
                                }
                            });
                        }
                        WorkerCmd::PersistThreads(batch) => {
                            let tickets = batch.tickets;
                            if !persist_batch_is_active(&batch) {
                                crate::persist_queue::note_settled(tickets);
                                continue;
                            }
                            if persist_tx.send(crate::persist_queue::PersistJob::Write(batch)).is_err() {
                                crate::persist_queue::note_settled(tickets);
                            }
                        }
                        WorkerCmd::ClearThreadLocal(job) => {
                            let (origin, op_id, kind) = (job.origin.clone(), job.op_id, job.kind);
                            if persist_tx.send(crate::persist_queue::PersistJob::Clear(job)).is_err() {
                                let _ = gui_tx.send(GuiEvent::LocalThreadCleared {
                                    origin,
                                    op_id,
                                    kind,
                                    result: Err("hàng đợi lưu dữ liệu đã dừng".to_string()),
                                    tombstone: crate::tombstone::TombstoneRecord::default(),
                                });
                                egui_ctx.request_repaint();
                            }
                        }
                        WorkerCmd::DeleteThreadLocal(job) => {
                            let origin = job.origin.clone();
                            let op_id = job.op_id;
                            if persist_tx.send(crate::persist_queue::PersistJob::Delete(job)).is_err() {
                                let _ = gui_tx.send(GuiEvent::LocalThreadDeleted {
                                    origin,
                                    op_id,
                                    result: Err("hàng đợi lưu dữ liệu đã dừng".to_string()),
                                    tombstone: crate::tombstone::TombstoneRecord::default(),
                                });
                                egui_ctx.request_repaint();
                            }
                        }
                        WorkerCmd::Logout => {
                            if let Some(operation) = backup_operation.take() {
                                operation.cancel();
                            }
                            abort_pending_login_tasks(
                                &mut current_qr_task,
                                &mut current_password_task,
                            );
                            let cur_uin = {
                                let s = session.lock().await;
                                s.login.as_ref().map(|l| l.uin.clone()).unwrap_or_default()
                            };
                            if !cur_uin.is_empty() {
                                // Snapshot acc cũ vào accounts/ trước khi QR acc mới đè session.json (#1008).
                                let _ = crate::account_manager::save_current_account_snapshot(&cur_uin);
                            }
                            let _ = std::fs::remove_file("session.json");
                            crate::account_manager::set_active_uin("");
                            call_bridge.drop_stale_call();
                            reset_worker_session_state(&session).await;
                            let _ = gui_tx.send(GuiEvent::LoggedOut);
                            egui_ctx.request_repaint();
                        }
                        WorkerCmd::ForgetLockAndSignOutAll => {
                            if let Some(operation) = backup_operation.take() {
                                operation.cancel();
                            }
                            forget_lock_and_sign_out_all(
                                &mut current_qr_task,
                                &mut current_password_task,
                                &call_bridge,
                                &session,
                                &gui_tx,
                                &egui_ctx,
                            )
                            .await;
                        }
                        WorkerCmd::ReconnectNow { ticket } => {
                            if let Some(tx) = WS_RETRY_TX.get() {
                                let _ = tx.try_send(ticket);
                            }
                        }
                                                WorkerCmd::SwitchAccount { target_uin, seq } => {
                            if let Some(operation) = backup_operation.take() {
                                operation.cancel();
                            }
                            // A login left pending by "add account" must not sign in
                            // after the user went back to an existing account.
                            QR_LOGIN_ACTIVE.store(false, std::sync::atomic::Ordering::SeqCst);
                            abort_pending_login_tasks(
                                &mut current_qr_task,
                                &mut current_password_task,
                            );
                            let persisted = tokio::task::spawn_blocking(|| {
                                crate::persist_queue::wait_settled(std::time::Duration::from_secs(5))
                            })
                            .await
                            .unwrap_or(false);
                            if !persisted {
                                crate::logger::log_error("worker::switch", "thread writes of the old account not settled in 5 s");
                            }
                            let (cur_uin, fresh) = {
                                let s = session.lock().await;
                                let cur_uin = s.login.as_ref().map(|l| l.uin.clone()).unwrap_or_default();
                                (cur_uin, fresh_session_like(&s))
                            };
                            let staged = fresh.and_then(|fresh| {
                                stage_and_load_switch(&cur_uin, &target_uin, fresh)
                            });
                            let committed = match staged {
                                Ok((staged, fresh)) => {
                                    let mut s = session.lock().await;
                                    match crate::account_manager::commit_switch_in(
                                        std::path::Path::new("."),
                                        &staged,
                                    ) {
                                        Ok(()) => {
                                            LOGIN_ATTEMPTS.clear_installed(&mut s);
                                            *s = fresh;
                                            replace_poll_generation();
                                            if let Ok(mut kt) = KNOWN_THREADS.lock() {
                                                *kt = (String::new(), 0, Vec::new());
                                            }
                                            if let Ok(mut vt) = VANISH_THREADS.lock() {
                                                *vt = (String::new(), 0, Vec::new());
                                            }
                                            reset_archived_chat_version();
                                            crate::history_sync::reset_for_account_switch();
                                            let login = s.login.clone().unwrap_or_default();
                                            crate::account_manager::set_active_uin(&login.uin);
                                            Ok((login, crate::account_manager::account_epoch()))
                                        }
                                        Err(e) => Err(e),
                                    }
                                }
                                Err(e) => Err(e),
                            };
                            match committed {
                                Err(e) => {
                                    crate::account_bind::finish_switch(seq);
                                    crate::logger::log_error("worker::switch_account", &format!("{e:#}"));
                                    let _ = gui_tx.send(GuiEvent::AccountSwitchFailed {
                                        message: format!(
                                            "⚠️ Lỗi chuyển tài khoản: {}",
                                            crate::account_manager::switch_error_text(&e)
                                        ),
                                        current: crate::account_manager::active_stamp(),
                                    });
                                    egui_ctx.request_repaint();
                                }
                                Ok((login, epoch)) => {
                                    call_bridge.drop_stale_call();
                                    crate::account_manager::remove_legacy_shared_caches();
                                    let uin = login.uin.clone();
                                    let name = login.display_name.clone();
                                    let ava = if login.avatar.is_empty() { None } else { Some(login.avatar.clone()) };
                                    let send2me_id = login.send2me_id.clone();
                                    crate::background_accounts::request_reconcile();
                                    let threads = tokio::task::spawn_blocking({
                                        let uin = uin.clone();
                                        let send2me_id = send2me_id.clone();
                                        let gui_tx = gui_tx.clone();
                                        move || {
                                            prepare_account_storage(&uin, &gui_tx);
                                            crate::chat::with_account_storage_lock(|| {
                                                let mut list = load_available_gui_threads(
                                                    &uin,
                                                    &send2me_id,
                                                    &gui_tx,
                                                );
                                                let db_path = crate::store::db_path_for_account(&uin);
                                                if let Ok(mut store) =
                                                    crate::store::MessageStore::open(&db_path)
                                                {
                                                    if store.ensure_storage_owner(&uin).is_ok() {
                                                        let _ = store.hydrate_threads(&mut list, 50);
                                                    }
                                                }
                                                list
                                            })
                                        }
                                    })
                                    .await
                                    .unwrap_or_default();
                                    let _ = gui_tx.send(GuiEvent::AccountSwitched {
                                        uin,
                                        epoch,
                                        name,
                                        avatar: ava,
                                        send2me_id,
                                        threads,
                                        seq,
                                    });
                                    if session.lock().await.proxy_blocked() {
                                        let _ = gui_tx.send(GuiEvent::ProxyUpdated(Err(
                                            crate::session::PROXY_BLOCKED_NOTICE.to_string(),
                                        )));
                                    }
                                    egui_ctx.request_repaint();
                                }
                            }
                        }
                        WorkerCmd::WipeLocalData => {
                            let drained = tokio::task::spawn_blocking(|| {
                                crate::store_jobs::shared().flush(std::time::Duration::from_secs(5))
                            })
                            .await
                            .unwrap_or(false);
                            if !drained {
                                crate::logger::log_error(
                                    "worker::wipe_local_data",
                                    "store writer did not drain; wipe skipped",
                                );
                                let _ = gui_tx.send(GuiEvent::LocalDataWipeFailed(
                                    "store writer did not drain before the wipe".into(),
                                ));
                            } else {
                                if let Some(operation) = backup_operation.take() {
                                    operation.cancel();
                                }
                                LOGIN_ATTEMPTS.invalidate();
                                while BACKUP_RUNNING.load(std::sync::atomic::Ordering::SeqCst) {
                                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                                }
                                crate::history_sync::PHONE_SYNC_CANCEL
                                    .store(true, std::sync::atomic::Ordering::SeqCst);
                                if let Some(active_sid) = crate::history_sync::active_v2_sync_id() {
                                    let _ = crate::sync_state::SyncSessionRegistry::global()
                                        .remove_session(&active_sid);
                                    crate::history_sync::remove_sync_v2_session(&active_sid);
                                    crate::history_sync::set_active_v2_sync_id(None);
                                    if crate::history_sync::mark_stale_sync_v2_disposed(&active_sid) {
                                        crate::socket::send_sync_ack_delete(
                                            &active_sid,
                                            crate::socket::SYNC_DISPOSE_USER_CANCEL,
                                        );
                                    }
                                }
                                for _ in 0..50 {
                                    if !crate::history_sync::PHONE_SYNC_RUNNING
                                        .load(std::sync::atomic::Ordering::SeqCst)
                                    {
                                        break;
                                    }
                                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                                }
                                crate::history_sync::reset_for_account_switch();
                                let _batch_guard =
                                    crate::history_sync::sync_v2_batch_lock().lock().await;
                                let drained_again = tokio::task::spawn_blocking(|| {
                                    crate::store_jobs::shared().flush(std::time::Duration::from_secs(5))
                                })
                                .await
                                .unwrap_or(false);
                                if !drained_again {
                                    crate::logger::log_error(
                                        "worker::wipe_local_data",
                                        "store writer did not drain right before deleting files",
                                    );
                                }
                                let cur_uin = {
                                    let s = session.lock().await;
                                    s.login.as_ref().map(|l| l.uin.clone()).unwrap_or_default()
                                };
                                {
                                    let _wipe_lock = history_wipe_gate
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner());
                                    history_wipe_gen
                                        .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                                    if crate::account_manager::is_safe_uin(&cur_uin) {
                                        let db = crate::store::db_path_for_account(&cur_uin);
                                        let _ = std::fs::remove_file(&db);
                                        let _ = std::fs::remove_file(format!("{db}-wal"));
                                        let _ = std::fs::remove_file(format!("{db}-shm"));
                                        if let Err(e) = crate::store_migration::remove_backups_for(
                                            std::path::Path::new(&db),
                                        ) {
                                            crate::logger::log_error(
                                                "worker::wipe_local_data",
                                                &format!("upgrade backups not removed: {e:#}"),
                                            );
                                        }
                                        let _ = std::fs::remove_file(
                                            crate::account_manager::threads_snapshot_path(&cur_uin),
                                        );
                                        let _ = std::fs::remove_file(
                                            crate::account_manager::pending_threads_snapshot_path(
                                                &cur_uin,
                                            ),
                                        );
                                    }
                                    crate::account_manager::remove_legacy_shared_caches();
                                    history_cloud_resume
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .clear();
                                    history_db_min_window
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .clear();
                                    history_db_cursor
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .clear();
                                    history_pending_persist
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .clear();
                                    let _ = gui_tx.send(GuiEvent::LocalDataWiped);
                                }
                            }
                            egui_ctx.request_repaint();
                        }
                        WorkerCmd::RefreshBoardPins {
                            thread_id,
                            is_group,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                let result =
                                    crate::chat::list_board_topics(&s, &thread_id, is_group).await;
                                let (topics, error) = match result {
                                    Ok(list) => (list, None),
                                    Err(e) => (Vec::new(), Some(e.to_string())),
                                };
                                let _ = gui_tx_clone.send(GuiEvent::BoardPinsUpdated {
                                    thread_id,
                                    topics,
                                    error,
                                });
                            });
                        }
                        WorkerCmd::FetchPoll { origin, poll_id } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "poll detail") {
                                    let _ = gui_tx_clone.send(GuiEvent::PollDetailLoaded {
                                        origin,
                                        poll_id,
                                        result: Err("Tài khoản đã đổi.".into()),
                                    });
                                    ctx.request_repaint();
                                    return;
                                }
                                let result = tokio::time::timeout(
                                    Duration::from_secs(20),
                                    crate::chat::get_poll_detail(&s, &poll_id),
                                )
                                .await
                                .unwrap_or_else(|_| Err(anyhow::anyhow!("hết thời gian chờ")))
                                .map_err(|e| e.to_string());
                                let _ =
                                    gui_tx_clone.send(GuiEvent::PollDetailLoaded { origin, poll_id, result });
                                ctx.request_repaint();
                            });
                        }
                        WorkerCmd::VotePoll {
                            origin,
                            poll_id,
                            option_ids,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "poll vote") {
                                    let _ = gui_tx_clone.send(GuiEvent::PollVoted {
                                        origin: origin.clone(),
                                        poll_id,
                                        result: Err("Tài khoản đã đổi.".into()),
                                    });
                                    return;
                                }
                                // A vote is not retried: resending after a timeout could
                                // apply a selection the user has since changed.
                                let result = tokio::time::timeout(
                                    Duration::from_secs(20),
                                    crate::chat::vote_poll(&s, &poll_id, &option_ids),
                                )
                                .await
                                .unwrap_or_else(|_| Err(anyhow::anyhow!("hết thời gian chờ")))
                                .map_err(|e| e.to_string());
                                let voted = result.is_ok();
                                let _ = gui_tx_clone.send(GuiEvent::PollVoted {
                                    origin: origin.clone(),
                                    poll_id: poll_id.clone(),
                                    result,
                                });
                                ctx.request_repaint();
                                if voted && !stale_origin(&s, &origin, "poll refresh") {
                                    let result = tokio::time::timeout(
                                        Duration::from_secs(20),
                                        crate::chat::get_poll_detail(&s, &poll_id),
                                    )
                                    .await
                                    .unwrap_or_else(|_| Err(anyhow::anyhow!("hết thời gian chờ")))
                                    .map_err(|e| e.to_string());
                                    let _ = gui_tx_clone
                                        .send(GuiEvent::PollDetailLoaded { origin, poll_id, result });
                                    ctx.request_repaint();
                                }
                            });
                        }
                        WorkerCmd::PinMessage {
                            origin,
                            thread_id,
                            is_group,
                            msg,
                            pin,
                            topic_id,
                            seq,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "pin message") {
                                    let _ = gui_tx_clone.send(GuiEvent::MessagePinResult {
                                        origin: origin.clone(),
                                        thread_id,
                                        msg_id: msg.id.clone(),
                                        pin,
                                        topic_id,
                                        error: Some("Tài khoản đã đổi.".into()),
                                        seq,
                                    });
                                    return;
                                }
                                let result = if pin {
                                    crate::chat::pin_message(&s, &thread_id, is_group, &msg).await
                                } else {
                                    crate::chat::unpin_message(&s, &thread_id, is_group, &topic_id)
                                        .await
                                };
                                match result {
                                    Ok(v) => {
                                        // The server answers with the board topic; keep its id so a
                                        // later unpin targets the right item. `data` may be a JSON
                                        // object or a JSON string, depending on the endpoint.
                                        let data = match v.get("data") {
                                            Some(serde_json::Value::String(txt)) => {
                                                serde_json::from_str::<serde_json::Value>(txt)
                                                    .unwrap_or(serde_json::Value::Null)
                                            }
                                            Some(other) => other.clone(),
                                            None => serde_json::Value::Null,
                                        };
                                        let pick = |val: &serde_json::Value| {
                                            val.as_str()
                                                .map(str::to_string)
                                                .or_else(|| val.as_i64().map(|n| n.to_string()))
                                        };
                                        let topic = pick(&data)
                                            .or_else(|| data.pointer("/topic/id").and_then(pick))
                                            .or_else(|| data.pointer("/id").and_then(pick))
                                            .or_else(|| data.pointer("/topicId").and_then(pick))
                                            .unwrap_or_default();
                                        let _ = gui_tx_clone.send(GuiEvent::MessagePinResult {
                                            origin: origin.clone(),
                                            thread_id,
                                            msg_id: msg.id.clone(),
                                            pin,
                                            topic_id: topic,
                                            error: None,
                                            seq,
                                        });
                                    }
                                    Err(e) => {
                                        let _ = gui_tx_clone.send(GuiEvent::MessagePinResult {
                                            origin: origin.clone(),
                                            thread_id,
                                            msg_id: msg.id.clone(),
                                            pin,
                                            topic_id: String::new(),
                                            error: Some(e.to_string()),
                                            seq,
                                        });
                                    }
                                }
                            });
                        }
                        WorkerCmd::PinThread {
                            origin,
                            thread_id,
                            is_group,
                            pin,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "pin thread") {
                                    let _ = gui_tx_clone.send(GuiEvent::SendProgress {
                                        origin: origin.clone(),
                                        text: "Thao tác chưa được thực hiện vì tài khoản đã đổi.".into(),
                                    });
                                    return;
                                }
                                let _ = crate::chat::update_pinned_conversation(
                                    &s, &thread_id, is_group, pin,
                                )
                                .await;
                            });
                        }
                        WorkerCmd::MarkThreadUnread {
                            origin,
                            thread_id,
                            is_group,
                            unread,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "mark thread unread") {
                                    let _ = gui_tx_clone.send(GuiEvent::SendProgress {
                                        origin: origin.clone(),
                                        text: "Thao tác chưa được thực hiện vì tài khoản đã đổi.".into(),
                                    });
                                    return;
                                }
                                let _ =
                                    crate::chat::set_unread_mark(&s, &thread_id, is_group, unread)
                                        .await;
                            });
                        }
                        WorkerCmd::MuteThread {
                            origin,
                            thread_id,
                            is_group,
                            duration_sec,
                            mute,
                        } => {
                            bump_mute_sync_epoch();
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "mute thread") {
                                    let _ = gui_tx_clone.send(GuiEvent::SendProgress {
                                        origin: origin.clone(),
                                        text: "Thao tác chưa được thực hiện vì tài khoản đã đổi.".into(),
                                    });
                                    return;
                                }
                                let action_epoch = crate::account_manager::account_epoch();
                                let action_uin = s
                                    .login
                                    .as_ref()
                                    .map(|l| l.uin.clone())
                                    .unwrap_or_default();
                                let action_now = crate::login::unix_now();
                                let set_ok = match crate::chat::set_mute_conversation(
                                    &s,
                                    &thread_id,
                                    is_group,
                                    duration_sec,
                                    mute,
                                )
                                .await
                                {
                                    Ok(resp) => {
                                        if let Some(code) = resp_error_code(&resp) {
                                            let msg = format!(
                                                "Cập nhật thông báo thất bại (mã {code})"
                                            );
                                            crate::logger::log_error("gui::mute", &msg);
                                            let _ = gui_tx_clone
                                                .send(GuiEvent::SendProgress { origin: origin.clone(), text: msg });
                                            ctx_clone.request_repaint();
                                            false
                                        } else {
                                            true
                                        }
                                    }
                                    Err(err) => {
                                        let msg = format!("Cập nhật thông báo thất bại: {err}");
                                        crate::logger::log_error("gui::mute", &msg);
                                        let _ = gui_tx_clone.send(GuiEvent::SendProgress { origin: origin.clone(), text: msg });
                                        ctx_clone.request_repaint();
                                        false
                                    }
                                };
                                let post_write_epoch = bump_mute_sync_epoch();
                                if let Ok(mute_resp) = crate::chat::get_mute_conversations(&s).await
                                {
                                    if resp_error_code(&mute_resp).is_none()
                                        && session_matches_activation(
                                            &s, &action_uin, action_epoch,
                                        )
                                        && MUTE_SYNC_EPOCH
                                            .load(std::sync::atomic::Ordering::SeqCst)
                                            == post_write_epoch
                                    {
                                        let sync_now = crate::login::unix_now();
                                        if let Some(mut mute_map) = crate::unread::extract_mute_map(
                                            &mute_resp,
                                            sync_now,
                                        ) {
                                            if set_ok {
                                                crate::unread::reconcile_post_setmute_snapshot(
                                                    &mut mute_map,
                                                    &thread_id,
                                                    is_group,
                                                    mute,
                                                    duration_sec,
                                                    action_now,
                                                );
                                            }
                                            let _ = gui_tx_clone.send(GuiEvent::MuteSnapshotSynced {
                                                account: action_uin,
                                                epoch: action_epoch,
                                                mute_map,
                                            });
                                            ctx_clone.request_repaint();
                                        }
                                    }
                                }
                            });
                        }
                        WorkerCmd::HideThread {
                            origin,
                            thread_id,
                            is_group,
                            hide,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "hide thread") {
                                    let _ = gui_tx_clone.send(GuiEvent::SendProgress {
                                        origin: origin.clone(),
                                        text: "Thao tác chưa được thực hiện vì tài khoản đã đổi.".into(),
                                    });
                                    return;
                                }
                                let _ = crate::chat::set_hidden_conversation(
                                    &s, &thread_id, is_group, hide,
                                )
                                .await;
                            });
                        }
                        WorkerCmd::SetSplitPriorityInbox {
                            uin,
                            activation_gen,
                            enabled,
                            previous,
                            op_seq,
                        } => {
                            ARCHIVED_STATUS_EPOCH
                                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                            let _ = archived_status_tx.send(ArchivedStatusMutationCmd {
                                uin,
                                activation_gen,
                                enabled,
                                previous,
                                op_seq,
                            });
                        }
                        WorkerCmd::UpdateArchivedThread {
                            uin,
                            activation_gen,
                            thread_id,
                            is_group,
                            archive,
                            previous_archived,
                            version,
                            op_seq,
                        } => {
                            ARCHIVED_LIST_EPOCH.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                            let _ = archived_update_tx.send(ArchivedThreadMutationCmd {
                                uin,
                                activation_gen,
                                thread_id,
                                is_group,
                                archive,
                                previous_archived,
                                version,
                                op_seq,
                            });
                        }
                        WorkerCmd::SetThreadVanish {
                            origin,
                            thread_id,
                            duration_sec,
                        } => {
                            // Vanish là local-only: không gọi server, chỉ persist SQLite + báo GUI
                            // để apply ngay vào thread đang hiển thị. Ghi vào BOTH DB:
                            // account DB (theo uin, nguồn thật cho sweep/hydrate) VÀ
                            // active `zalo_history.db` (worker sweep/hydrate đọc path này;
                            // chỉ ghi history DB thì sweep skip vì active DB không có
                            // setting → tin đủ hạn vẫn hiển thị, #1156). Lỗi persist
                            // chỉ log, GUI vẫn giữ trạng thái RAM.
                            let db_path = crate::store::db_path_for_account(&origin.uin);
                            let now_sec = crate::login::unix_now();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::task::spawn_blocking(move || {
                                if let Ok(mut store) =
                                    crate::store::MessageStore::open(&db_path)
                                {
                                    if duration_sec > 0 {
                                        let _ = store.upsert_thread_vanish(
                                            &thread_id,
                                            duration_sec,
                                            now_sec,
                                        );
                                    } else {
                                        let _ = store
                                            .upsert_thread_vanish(&thread_id, 0, 0);
                                    }
                                }
                                let _ = gui_tx_clone.send(GuiEvent::VanishSettingChanged {
                                    origin,
                                    thread_id,
                                    duration_sec,
                                    started_at_sec: if duration_sec > 0 {
                                        now_sec
                                    } else {
                                        0
                                    },
                                });
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::DeleteThread {
                            origin,
                            op_id,
                            thread_id,
                            is_group,
                            last_cli_msg_id,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "delete thread") {
                                    let _ = gui_tx_clone.send(GuiEvent::ThreadServerDeleteFailed {
                                        origin,
                                        op_id,
                                        thread_id,
                                    });
                                    return;
                                }
                                let response = crate::chat::delete_conversation(
                                    &s,
                                    &thread_id,
                                    is_group,
                                    &last_cli_msg_id,
                                )
                                .await
                                .map_err(|e| e.to_string());
                                if let Err(reason) = crate::thread_delete::server_outcome(&response) {
                                    crate::logger::log_error("worker::delete_thread", &reason);
                                    let _ = gui_tx_clone.send(GuiEvent::ThreadServerDeleteFailed {
                                        origin,
                                        op_id,
                                        thread_id,
                                    });
                                }
                            });
                        }
                        WorkerCmd::LeaveGroup {
                            uin,
                            activation_gen,
                            group_id,
                            silent,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let egui_ctx_clone = egui_ctx.clone();
                            let gid = group_id.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if !session_matches_activation(&s, &uin, activation_gen) {
                                    return;
                                }
                                let res = crate::chat::leave_group(&s, &gid, silent).await;
                                if !session_matches_activation(&s, &uin, activation_gen) {
                                    return;
                                }
                                match res {
                                    Ok(_) => {
                                        let _ = gui_tx_clone.send(GuiEvent::GroupLeft {
                                            uin,
                                            activation_gen,
                                            group_id: gid,
                                            success: true,
                                            error: None,
                                        });
                                        egui_ctx_clone.request_repaint();
                                    }
                                    Err(e) => {
                                        let _ = gui_tx_clone.send(GuiEvent::GroupLeft {
                                            uin,
                                            activation_gen,
                                            group_id: gid,
                                            success: false,
                                            error: Some(e.to_string()),
                                        });
                                        egui_ctx_clone.request_repaint();
                                    }
                                }
                            });
                        }
                        WorkerCmd::RequestQr => {
                            if let Some(rem) = qr_cooldown_remaining_secs() {
                                let _ = gui_tx.send(GuiEvent::QrFailed(format!(
                                    "Zalo đang giới hạn tạo mã QR — vui lòng đợi {rem} giây rồi thử lại (18012)"
                                )));
                                egui_ctx.request_repaint();
                                continue;
                            }
                            QR_LOGIN_ACTIVE.store(true, std::sync::atomic::Ordering::SeqCst);
                            crate::account_manager::set_active_uin("");
                            cancel_all_downloads();
                            call_bridge.drop_stale_call();
                            reset_archived_chat_version();
                            if let Some(task) = current_qr_task.take() {
                                task.abort();
                            }
                            let ticket = LOGIN_ATTEMPTS.begin();
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();

                            let handle = tokio::spawn(async move {
                                {
                                    let mut s = session_clone.lock().await;
                                    LOGIN_ATTEMPTS.clear_installed(&mut s);
                                    s.logout();
                                    replace_poll_generation();
                                }
                                send_login_event(
                                    ticket,
                                    &gui_tx_clone,
                                    &ctx_clone,
                                    GuiEvent::StatusUpdate("Đang xin mã QR mới…".into()),
                                );

                                let s_snap = { session_clone.lock().await.clone() };
                                let q_res = crate::qr::request_qr(&s_snap, "vi").await;

                                match q_res {
                                    Ok(q) => {
                                        let Some(img) = build_qr_color_image(&q) else {
                                            send_login_event(
                                                ticket,
                                                &gui_tx_clone,
                                                &ctx_clone,
                                                GuiEvent::QrFailed("Không thể tạo ảnh mã QR từ phản hồi máy chủ".into()),
                                            );
                                            return;
                                        };
                                        send_login_event(
                                            ticket,
                                            &gui_tx_clone,
                                            &ctx_clone,
                                            GuiEvent::QrReady { qr_login: q.clone(), qr_image: img },
                                        );

                                        match crate::qr::wait_for_scan(&s_snap, &q).await {
                                            Ok(scanned) => {
                                                let scanned_name = scanned
                                                    .get("display_name")
                                                    .or_else(|| scanned.get("displayName"))
                                                    .and_then(|v| v.as_str())
                                                    .map(str::trim)
                                                    .unwrap_or_default()
                                                    .to_string();
                                                let scanned_avatar = scanned
                                                    .get("avatar")
                                                    .and_then(|v| v.as_str())
                                                    .map(str::trim)
                                                    .unwrap_or_default()
                                                    .to_string();
                                                let name = if scanned_name.is_empty() {
                                                    "Zalo User"
                                                } else {
                                                    scanned_name.as_str()
                                                };
                                                send_login_event(
                                                    ticket,
                                                    &gui_tx_clone,
                                                    &ctx_clone,
                                                    GuiEvent::QrScanned { name: name.to_string() },
                                                );

                                                match crate::qr::confirm(&s_snap, &q).await {
                                                    Ok(resp) => {
                                                        QR_LOGIN_ACTIVE.store(false, std::sync::atomic::Ordering::SeqCst);
                                                        let mut s = session_clone.lock().await.clone();
                                                        if let Some(sek) =
                                                            crate::qr::extract_zpw_sek(&resp)
                                                        {
                                                            s.set_zpw_sek(sek);
                                                        }
                                                        if let Some(data) = resp.get("data") {
                                                            crate::login::apply_login_config(
                                                                &mut s, data,
                                                            );
                                                        }

                                                        if let Ok(info) =
                                                            crate::login::get_login_info(&s).await
                                                        {
                                                            if let Some(cfg) = crate::login::login_info_data(&info) {
                                                                crate::login::apply_login_config(
                                                                    &mut s, cfg,
                                                                );
                                                                s.apply_server_info(cfg);
                                                            }
                                                        }
                                                        let _ = s.sync_profile_me().await;
                                                        // name; the scan result already named the
                                                        // account, so keep it rather than leaving
                                                        // the account labelled by its id.
                                                        if let Some(ref mut li) = s.login {
                                                            if li.display_name.trim().is_empty() {
                                                                li.display_name = scanned_name.clone();
                                                            }
                                                            if li.avatar.trim().is_empty() {
                                                                li.avatar = scanned_avatar.clone();
                                                            }
                                                        }
                                                        let Some((uin, login_epoch, poll_gen)) =
                                                            install_login(&session_clone, ticket, s.clone(), &gui_tx_clone, &ctx_clone).await
                                                        else {
                                                            return;
                                                        };
                                                        let _ = tokio::task::spawn_blocking({
                                                            let uin = uin.clone();
                                                            let gui_tx = gui_tx_clone.clone();
                                                            move || prepare_account_storage(&uin, &gui_tx)
                                                        })
                                                        .await;

                                                        let mut list: Vec<Thread> = Vec::new();
                                                        if let Ok(friends) =
                                                            crate::chat::get_friends(&s).await
                                                        {
                                                            let friend_ids: std::collections::HashSet<String> = friends
                                                                .iter()
                                                                .filter(|ft| ft.presentation.is_friend == Some(true))
                                                                .map(|ft| ft.id.clone())
                                                                .collect();
                                                            for ft in friends {
                                                                if let Some(ex) = list
                                                                    .iter_mut()
                                                                    .find(|t| t.id == ft.id)
                                                                {
                                                                    crate::chat::adopt_thread_name(
                                                                        ex,
                                                                        ft.name,
                                                                        ft.presentation.contact_name,
                                                                    );
                                                                    if crate::chat::should_replace_avatar(
                                                                        ex.avatar.as_deref(),
                                                                        ft.avatar.as_deref(),
                                                                    ) {
                                                                        ex.avatar = ft.avatar;
                                                                    }
                                                                    ex.is_group =
                                                                        ex.is_group || ft.is_group;
                                                                    if ft.presentation.is_friend.is_some() {
                                                                        ex.presentation.is_friend = ft.presentation.is_friend;
                                                                    }
                                                                } else {
                                                                    list.push(ft);
                                                                }
                                                            }
                                                            if !friend_ids.is_empty() {
                                                                let s2m = s.login.as_ref().map(|l| l.send2me_id.as_str()).unwrap_or_default();
                                                                for t in &mut list {
                                                                    if !t.is_group && !crate::chat::is_cloud_thread(t, s2m) && !crate::chat::is_oa_or_system_thread(t) {
                                                                        t.presentation.is_friend = Some(friend_ids.contains(&t.id));
                                                                    }
                                                                }
                                                                if login_still_current(&session_clone, &poll_gen, &uin, login_epoch).await {
                                                                    let _ = gui_tx_clone.send(GuiEvent::FriendsLoaded {
                                                                        account: uin.clone(),
                                                                        epoch: login_epoch,
                                                                        ids: friend_ids,
                                                                    });
                                                                }
                                                            }
                                                        }
                                                        if let Ok(groups) =
                                                            crate::chat::get_groups(&s).await
                                                        {
                                                            for gt in groups {
                                                                if let Some(ex) = list
                                                                    .iter_mut()
                                                                    .find(|t| t.id == gt.id)
                                                                {
                                                                    if !gt.name.is_empty() {
                                                                        ex.name = gt.name;
                                                                    }
                                                                    if crate::chat::should_replace_avatar(
                                                                        ex.avatar.as_deref(),
                                                                        gt.avatar.as_deref(),
                                                                    ) {
                                                                        ex.avatar = gt.avatar;
                                                                    }
                                                                    ex.presentation.posting_restricted = gt.presentation.posting_restricted;
                                                                    ex.is_group = true;
                                                                } else {
                                                                    list.push(gt);
                                                                }
                                                            }
                                                        }
                                                        let db_path = crate::store::db_path_for_account(&uin);
                                                        crate::store::load_history_into_threads(
                                                            &db_path,
                                                            &mut list,
                                                            crate::store::MessageStore::PRELOAD_MSGS,
                                                        );
                                                        if login_still_current(&session_clone, &poll_gen, &uin, login_epoch).await {
                                                            let mut ps = poll_gen.lock().await;
                                                            if crate::chat::poll_new_messages_without_saving(
                                                                &s, &mut ps, &mut list,
                                                            )
                                                            .await
                                                            .is_ok()
                                                            {
                                                                persist_poll_result_if_current(&poll_gen, &uin, login_epoch, &list);
                                                            }
                                                        }
                                                        sync_mute_snapshot_for_session(
                                                            &s,
                                                            &mut list,
                                                            &gui_tx_clone,
                                                            Some(&poll_gen),
                                                            login_epoch,
                                                        )
                                                        .await;
                                                        if let Ok(pinned_resp) = crate::chat::get_pinned(&s).await {
                                                            if let Some(pids) = crate::chat::parse_pinned_conversations_checked(&pinned_resp) {
                                                                crate::chat::apply_pinned_threads(&mut list, &pids);
                                                                if login_still_current(&session_clone, &poll_gen, &uin, login_epoch).await {
                                                                    let _ = gui_tx_clone.send(GuiEvent::PinnedSnapshotSynced {
                                                                        account: uin.clone(),
                                                                        epoch: login_epoch,
                                                                        pinned_ids: pids,
                                                                    });
                                                                }
                                                            }
                                                        }
                                                        spawn_archived_chat_sync_for_session(
                                                            &s,
                                                            &gui_tx_clone,
                                                            &ctx_clone,
                                                            Some(poll_gen.clone()),
                                                            login_epoch,
                                                        );
                                                        let sync_snapshot = list.clone();
                                                        if login_still_current(&session_clone, &poll_gen, &uin, login_epoch).await {
                                                            let _ = gui_tx_clone
                                                                .send(GuiEvent::ThreadsUpdated {
                                                                    account: uin.clone(),
                                                                    epoch: login_epoch,
                                                                    threads: list,
                                                                });
                                                            ctx_clone.request_repaint();

                                                            // Automatically sync Cloud/Group messages upon login without spamming phone prompt (#73)
                                                            if let Some(wtx) = WORKER_TX.get() {
                                                                let _ = wtx.send(
                                                                    WorkerCmd::SyncPhoneMessages {
                                                                        origin: crate::account_manager::AccountStamp::new(uin.clone(), login_epoch),
                                                                        threads: sync_snapshot,
                                                                        send_phone_prompt: false,
                                                                    },
                                                                );
                                                            }
                                                        }

                                                        let s_kw = s.clone();
                                                        let tx_kw = gui_tx_clone.clone();
                                                        let ctx_kw = ctx_clone.clone();
                                                        tokio::spawn(async move {
                                                            if let Ok(kws) = crate::chat::fetch_sticker_suggest_keywords(&s_kw).await {
                                                                if !kws.is_empty() {
                                                                    let _ = tx_kw.send(GuiEvent::StickerSuggestKeywordsLoaded(kws));
                                                                    ctx_kw.request_repaint();
                                                                }
                                                            }
                                                        });
                                                    }
                                                    Err(e) => {
                                                        send_login_event(
                                                            ticket,
                                                            &gui_tx_clone,
                                                            &ctx_clone,
                                                            GuiEvent::QrFailed(format!("Xác nhận đăng nhập QR thất bại: {e}")),
                                                        );
                                                    }
                                                }
                                            }
                                            Err(e) => {
                                                send_login_event(
                                                    ticket,
                                                    &gui_tx_clone,
                                                    &ctx_clone,
                                                    GuiEvent::QrFailed(format!("Quét QR thất bại hoặc hết hạn: {e}")),
                                                );
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        let err_str = e.to_string();
                                        if let Some(secs) = crate::qr::parse_rate_limit_wait_secs(&err_str) {
                                            set_qr_cooldown(secs);
                                        }
                                        send_login_event(ticket, &gui_tx_clone, &ctx_clone, GuiEvent::QrFailed(err_str));
                                    }
                                }
                            });
                            current_qr_task = Some(handle);
                        }
                        ref cmd @ (WorkerCmd::RefreshThreads | WorkerCmd::RefreshThreadsManual) => {
                            let manual = matches!(cmd, WorkerCmd::RefreshThreadsManual);
                            let req_epoch = crate::account_manager::account_epoch();
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let (mut s, gen) = {
                                    let g = session_clone.lock().await;
                                    (g.clone(), POLL_STATE.current())
                                };
                                let expected_uin = s
                                    .login
                                    .as_ref()
                                    .map(|l| l.uin.clone())
                                    .unwrap_or_default();
                                if s.login.is_some()
                                    && session_matches_activation(&s, &expected_uin, req_epoch)
                                {
                                    match s.session_status().await {
                                        crate::session::SessionStatus::Valid => {}
                                        crate::session::SessionStatus::Expired => {
                                            if QR_LOGIN_ACTIVE.load(std::sync::atomic::Ordering::SeqCst)
                                                || !session_matches_activation(&s, &expected_uin, req_epoch)
                                            {
                                                return;
                                            }
                                            let origin = crate::account_manager::AccountStamp::new(
                                                expected_uin.clone(),
                                                req_epoch,
                                            );
                                            if expire_if_current_gen(&session_clone, &origin, &gen).await {
                                                let _ = gui_tx_clone.send(GuiEvent::SessionExpired {
                                                    origin: origin.clone(),
                                                    reason: "Phiên đăng nhập (zpw_sek) đã hết hạn trên máy chủ Zalo".into(),
                                                });
                                                ctx_clone.request_repaint();
                                                if let Some(tx) = WORKER_TX.get() {
                                                    let _ = tx.send(WorkerCmd::ReloginAfterExpiry { origin });
                                                }
                                            }
                                            return;
                                        }
                                        crate::session::SessionStatus::Unreachable => {
                                            if !session_matches_activation(&s, &expected_uin, req_epoch) {
                                                return;
                                            }
                                            crate::logger::log_error(
                                                "gui::refresh_threads",
                                                "không kết nối được máy chủ Zalo",
                                            );
                                            let _ = gui_tx_clone.send(GuiEvent::SessionUnreachable {
                                                origin: crate::account_manager::AccountStamp::new(expected_uin.clone(), req_epoch),
                                                reason: "Không kết nối được máy chủ Zalo".into(),
                                            });
                                            ctx_clone.request_repaint();
                                            return;
                                        }
                                    }
                                    if !session_matches_activation(&s, &expected_uin, req_epoch) {
                                        return;
                                    }
                                    if let Some((uid, name)) = s.sync_profile_me().await {
                                        if crate::account_manager::account_epoch() != req_epoch
                                            || !session_matches_active(&s)
                                        {
                                            return;
                                        }
                                        let synced = s.login.clone().unwrap_or_default();
                                        {
                                            let mut sl = session_clone.lock().await;
                                            if !sl.login.as_ref().is_some_and(|l| {
                                                l.uin == expected_uin || l.uin == uid
                                            }) || crate::account_manager::account_epoch()
                                                != req_epoch
                                            {
                                                return;
                                            }
                                            if let Some(ref mut li) = sl.login {
                                                li.uin = uid.clone();
                                                if !name.is_empty() {
                                                    li.display_name = name.clone();
                                                }
                                                if !synced.avatar.is_empty() {
                                                    li.avatar = synced.avatar.clone();
                                                }
                                                if !synced.phone.is_empty() {
                                                    li.phone = synced.phone.clone();
                                                }
                                            }
                                            let _ = sl.save_to_file("session.json");
                                        }
                                        let name = if name.is_empty() {
                                            synced.display_name.clone()
                                        } else {
                                            name
                                        };
                                        let u_ava = s
                                            .login
                                            .as_ref()
                                            .map(|l| l.avatar.clone())
                                            .filter(|a| !a.is_empty());
                                        let _ = gui_tx_clone.send(GuiEvent::SessionRefreshed {
                                            origin: crate::account_manager::AccountStamp::new(
                                                expected_uin.clone(),
                                                req_epoch,
                                            ),
                                            name,
                                            uin: uid,
                                            avatar: u_ava,
                                        });
                                    }
                                    let refresh_uin = s
                                        .login
                                        .as_ref()
                                        .map(|l| l.uin.as_str())
                                        .unwrap_or_default()
                                        .to_string();
                                    if !session_matches_activation(&s, &refresh_uin, req_epoch) {
                                        return;
                                    }
                                    let _ = gui_tx_clone.send(GuiEvent::StatusUpdate(
                                        "⏳ Đang làm mới danh bạ & nhóm từ máy chủ Zalo (1/3)…".into(),
                                    ));
                                    ctx_clone.request_repaint();
                                    let mut list = crate::chat::load_threads_cache_for(&refresh_uin);
                                    for thread in &mut list {
                                        thread.messages = Vec::new();
                                    }
                                    let mut errors = Vec::new();
                                    match crate::chat::get_friends(&s).await {
                                        Ok(friends) => {
                                            let friend_ids: std::collections::HashSet<String> = friends
                                                .iter()
                                                .filter(|ft| ft.presentation.is_friend == Some(true))
                                                .map(|ft| ft.id.clone())
                                                .collect();
                                            for ft in friends {
                                                if let Some(ex) = list.iter_mut().find(|t| t.id == ft.id) {
                                                    crate::chat::adopt_thread_name(
                                                        ex,
                                                        ft.name,
                                                        ft.presentation.contact_name,
                                                    );
                                                    if crate::chat::should_replace_avatar(
                                                        ex.avatar.as_deref(),
                                                        ft.avatar.as_deref(),
                                                    ) {
                                                        ex.avatar = ft.avatar;
                                                    }
                                                    ex.is_group = ex.is_group || ft.is_group;
                                                    if ft.presentation.is_friend.is_some() {
                                                        ex.presentation.is_friend = ft.presentation.is_friend;
                                                    }
                                                } else {
                                                    list.push(ft);
                                                }
                                            }
                                            if !friend_ids.is_empty() {
                                                let s2m = s.login.as_ref().map(|l| l.send2me_id.as_str()).unwrap_or_default();
                                                for t in &mut list {
                                                    if !t.is_group && !crate::chat::is_cloud_thread(t, s2m) && !crate::chat::is_oa_or_system_thread(t) {
                                                        t.presentation.is_friend = Some(friend_ids.contains(&t.id));
                                                    }
                                                }
                                                if session_matches_activation(&s, &refresh_uin, req_epoch) {
                                                    let _ = gui_tx_clone.send(GuiEvent::FriendsLoaded {
                                                        account: refresh_uin.clone(),
                                                        epoch: req_epoch,
                                                        ids: friend_ids,
                                                    });
                                                }
                                            }
                                        }
                                        Err(e) => {
                                            crate::logger::log_error("gui::refresh_friends", &e.to_string());
                                            errors.push(format!("Danh bạ: {e}"));
                                        }
                                    }
                                    let _ = gui_tx_clone.send(GuiEvent::StatusUpdate(
                                        "⏳ Đang tải danh sách nhóm Zalo (2/3)…".into(),
                                    ));
                                    ctx_clone.request_repaint();
                                    match crate::chat::get_groups(&s).await {
                                        Ok(groups) => {
                                            for gt in groups {
                                                if let Some(ex) = list.iter_mut().find(|t| t.id == gt.id) {
                                                    if !gt.name.is_empty() {
                                                        ex.name = gt.name;
                                                    }
                                                    if crate::chat::should_replace_avatar(
                                                        ex.avatar.as_deref(),
                                                        gt.avatar.as_deref(),
                                                    ) {
                                                        ex.avatar = gt.avatar;
                                                    }
                                                    ex.presentation.posting_restricted = gt.presentation.posting_restricted;
                                                    ex.is_group = true;
                                                } else {
                                                    list.push(gt);
                                                }
                                            }
                                        }
                                        Err(e) => {
                                            crate::logger::log_error("gui::refresh_groups", &e.to_string());
                                            errors.push(format!("Nhóm: {e}"));
                                        }
                                    }
                                    crate::chat::with_account_storage_lock(|| {
                                        let db_path = crate::store::db_path_for_account(&refresh_uin);
                                        if let Ok(mut store) = crate::store::MessageStore::open(&db_path) {
                                            if store.ensure_storage_owner(&refresh_uin).is_ok() {
                                                let _ = store.hydrate_thread_summaries(&mut list);
                                            }
                                        }
                                    });
                                    if !session_matches_activation(&s, &refresh_uin, req_epoch) {
                                        return;
                                    }
                                    let _ = gui_tx_clone.send(GuiEvent::StatusUpdate(
                                        format!("⏳ Đang làm mới tin nhắn cho {} hội thoại (3/3)…", list.len()),
                                    ));
                                    ctx_clone.request_repaint();
                                    let poll_snapshot = crate::chat::PollState::snapshot_if_idle(&gen);
                                    let mut fresh_ps = crate::chat::PollState::default();
                                    let polled = crate::chat::poll_gui_messages_without_saving(&s, &mut fresh_ps, &mut list).await;
                                    if let Err(e) = &polled {
                                        crate::logger::log_error("gui::refresh_poll", &e.to_string());
                                        errors.push(format!("Tin nhắn: {e}"));
                                    }
                                    if !session_matches_activation(&s, &refresh_uin, req_epoch) {
                                        return;
                                    }
                                    {
                                        let mut ps = gen.lock().await;
                                        if !session_matches_activation(&s, &refresh_uin, req_epoch)
                                            || !POLL_STATE.is_current(&gen)
                                        {
                                            return;
                                        }
                                        if !ps.install_refreshed(poll_snapshot.as_ref(), fresh_ps) {
                                            crate::logger::log_sync(
                                                "refresh: kept live poll cursor; it moved during refresh",
                                            );
                                        }
                                    }
                                    if polled.is_ok() {
                                        persist_poll_result_if_current(&gen, &refresh_uin, req_epoch, &list);
                                    }
                                    sync_mute_snapshot_for_session(
                                        &s,
                                        &mut list,
                                        &gui_tx_clone,
                                        Some(&gen),
                                        req_epoch,
                                    )
                                    .await;
                                    if let Ok(pinned_resp) = crate::chat::get_pinned(&s).await {
                                        if let Some(pids) = crate::chat::parse_pinned_conversations_checked(&pinned_resp) {
                                            crate::chat::apply_pinned_threads(&mut list, &pids);
                                            if session_matches_activation(&s, &refresh_uin, req_epoch) {
                                                let _ = gui_tx_clone.send(GuiEvent::PinnedSnapshotSynced {
                                                    account: refresh_uin.clone(),
                                                    epoch: req_epoch,
                                                    pinned_ids: pids,
                                                });
                                            }
                                        }
                                    }
                                    if session_matches_activation(&s, &refresh_uin, req_epoch) {
                                        spawn_archived_chat_sync_for_session(&s, &gui_tx_clone, &ctx_clone, Some(gen.clone()), req_epoch);
                                    }
                                    let total_msgs: usize =
                                        list.iter().map(|t| t.messages.len()).sum();
                                    let n_threads = list.len();
                                    let refresh_uin_for_result = refresh_uin.clone();
                                    if session_matches_activation(&s, &refresh_uin, req_epoch) {
                                        let _ = gui_tx_clone.send(GuiEvent::ThreadsUpdated {
                                            account: refresh_uin,
                                            epoch: req_epoch,
                                            threads: list,
                                        });
                                        let _ = gui_tx_clone.send(GuiEvent::RefreshFinished {
                                            origin: crate::account_manager::AccountStamp::new(
                                                refresh_uin_for_result.clone(),
                                                req_epoch,
                                            ),
                                            threads: n_threads,
                                            messages: total_msgs,
                                            errors,
                                            manual,
                                        });
                                        ctx_clone.request_repaint();
                                    }
                                }
                            });
                        }
                        WorkerCmd::PollMessages {
                            account_uin,
                            epoch: poll_epoch,
                            known_threads,
                        } => {
                            static MESSAGE_POLL: crate::poll_slot::PollSlot<(crate::account_manager::AccountStamp, u64)> =
                                crate::poll_slot::PollSlot::new();
                            let turn = crate::account_manager::AccountStamp::new(account_uin.clone(), poll_epoch);
                            let (gen_id, gen) = POLL_STATE.current_with_id();
                            let Some(poll_turn) = MESSAGE_POLL.try_take(
                                &(turn.clone(), gen_id),
                                &(crate::account_manager::active_stamp(), gen_id),
                            ) else {
                                continue;
                            };

                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let _poll_turn = poll_turn;
                                let s = {
                                    let g = session_clone.lock().await;
                                    if !POLL_STATE.is_current(&gen) {
                                        return;
                                    }
                                    g.clone()
                                };
                                let turn_live = || {
                                    crate::account_manager::active_stamp() == turn && POLL_STATE.is_current(&gen)
                                };
                                if s.login.is_some()
                                    && session_matches_activation(&s, &account_uin, poll_epoch)
                                {
                                    let mut temp_threads: Vec<Thread> = known_threads
                                        .into_iter()
                                        .map(|(id, name, is_group)| Thread {
                                            presentation: Default::default(),
                                            unread: Default::default(),
                                            id,
                                            name,
                                            preview: String::new(),
                                            time: String::new(),
                                            avatar: None,
                                            is_group,
                                            messages: Vec::new(),
                                            vanish: None,
                                        })
                                        .collect();

                                    let mut poll_err: Option<anyhow::Error> = None;
                                    for _ in 0..3 {
                                        if !session_matches_activation(&s, &account_uin, poll_epoch)
                                        {
                                            break;
                                        }
                                        let poll_res = {
                                            let mut ps = gen.lock().await;
                                            tokio::select! {
                                                res = crate::chat::get_chat_from_polling(&s, &mut ps) => res,
                                                () = crate::poll_slot::until_ended(turn_live) => break,
                                            }
                                        };
                                        match poll_res {
                                            Ok(lp_resp) => {
                                                if !POLL_STATE.is_current(&gen)
                                                    || !session_matches_activation(
                                                        &s, &account_uin, poll_epoch,
                                                    )
                                                {
                                                    break;
                                                }
                                                crate::chat::merge_previews_for_account(
                                                    &mut temp_threads,
                                                    &lp_resp,
                                                    Some(&account_uin),
                                                );
                                                let data_node =
                                                    lp_resp.get("data").unwrap_or(&lp_resp);
                                                let sync_evs =
                                                    crate::chat::extract_sync_control_events_v2(
                                                        data_node,
                                                    );
                                                if !sync_evs.is_empty() {
                                                    let s_sync = s.clone();
                                                    let gui_tx_sync = gui_tx_clone.clone();
                                                    let ctx_sync = ctx_clone.clone();
                                                    tokio::spawn(async move {
                                                        handle_mobile_sync_controls(
                                                            sync_evs,
                                                            s_sync,
                                                            gui_tx_sync,
                                                            ctx_sync,
                                                            false,
                                                        )
                                                        .await;
                                                    });
                                                }
                                                let more = data_node
                                                    .get("more")
                                                    .and_then(serde_json::Value::as_i64)
                                                    .unwrap_or(0);
                                                let has_reset = data_node
                                                    .get("resetLastActionId")
                                                    .and_then(serde_json::Value::as_str)
                                                    .map(|r| r != "0" && !r.is_empty())
                                                    .unwrap_or(false);
                                                if more == 0 && !has_reset {
                                                    break;
                                                }
                                            }
                                            Err(e) => {
                                                poll_err = Some(e);
                                                break;
                                            }
                                        }
                                    }

                                    match poll_err {
                                        Some(e) => {
                                            if !session_matches_active(&s)
                                                || crate::account_manager::account_epoch() != poll_epoch
                                            {
                                                return;
                                            }
                                            if crate::session::SessionStatus::from_error(&e)
                                                == crate::session::SessionStatus::Expired
                                            {
                                                if QR_LOGIN_ACTIVE.load(std::sync::atomic::Ordering::SeqCst)
                                                    || !session_matches_active(&s)
                                                {
                                                    return;
                                                }
                                                let origin = crate::account_manager::AccountStamp::new(
                                                    account_uin.clone(),
                                                    poll_epoch,
                                                );
                                                if expire_if_current_gen(&session_clone, &origin, &gen).await {
                                                    let _ = gui_tx_clone.send(GuiEvent::SessionExpired {
                                                        origin: origin.clone(),
                                                        reason: "Phiên đăng nhập (zpw_sek) đã hết hạn".into(),
                                                    });
                                                    ctx_clone.request_repaint();
                                                    if let Some(tx) = WORKER_TX.get() {
                                                        let _ = tx.send(WorkerCmd::ReloginAfterExpiry { origin });
                                                    }
                                                }
                                            } else {
                                                // The session is untouched: report and retry on
                                                // the next poll instead of logging the user out.
                                                crate::logger::log_error(
                                                    "gui::poll_messages",
                                                    &e.to_string(),
                                                );
                                                let _ = gui_tx_clone.send(GuiEvent::SessionUnreachable {
                                                    origin: crate::account_manager::AccountStamp::new(account_uin.clone(), poll_epoch),
                                                    reason: e.to_string(),
                                                });
                                                ctx_clone.request_repaint();
                                            }
                                        }
                                        None => {
                                            if !session_matches_activation(
                                                &s, &account_uin, poll_epoch,
                                            ) || !POLL_STATE.is_current(&gen)
                                            {
                                                return;
                                            }
                                            temp_threads.retain(|t| !t.messages.is_empty());
                                            if !temp_threads.is_empty() {
                                                let fingerprint = |ts: &[Thread]| -> u64 {
                                                    use std::hash::{Hash, Hasher};
                                                    let mut h = std::collections::hash_map::DefaultHasher::new();
                                                    for th in ts {
                                                        th.id.hash(&mut h);
                                                        th.preview.hash(&mut h);
                                                        th.messages.len().hash(&mut h);
                                                        th.messages
                                                            .last()
                                                            .map(|m| m.id.clone())
                                                            .unwrap_or_default()
                                                            .hash(&mut h);
                                                        th.unread.last_seen_id.hash(&mut h);
                                                        th.unread.unread_ids.len().hash(&mut h);
                                                        th.unread.marked_unread.hash(&mut h);
                                                        for m in &th.messages {
                                                            if let Some(ref loc) = m.location {
                                                                m.id.hash(&mut h);
                                                                loc.lat.to_bits().hash(&mut h);
                                                                loc.lon.to_bits().hash(&mut h);
                                                                loc.label.hash(&mut h);
                                                                loc.address.hash(&mut h);
                                                                loc.map_url.hash(&mut h);
                                                                loc.is_live.hash(&mut h);
                                                            }
                                                        }
                                                    }
                                                    h.finish()
                                                };
                                                static LAST_SENT: std::sync::Mutex<(u64, u64)> =
                                                    std::sync::Mutex::new((0, 0));
                                                let fp = fingerprint(&temp_threads);
                                                let is_fresh = match LAST_SENT.lock() {
                                                    Ok(mut g) => {
                                                        if *g == (poll_epoch, fp) {
                                                            false
                                                        } else {
                                                            *g = (poll_epoch, fp);
                                                            true
                                                        }
                                                    }
                                                    Err(_) => true,
                                                };
                                                if is_fresh
                                                    && session_matches_activation(
                                                        &s, &account_uin, poll_epoch,
                                                    )
                                                {
                                                    let _ = gui_tx_clone.send(
                                                        GuiEvent::LiveThreadsUpdated {
                                                            account: account_uin.clone(),
                                                            epoch: poll_epoch,
                                                            threads: temp_threads.clone(),
                                                        },
                                                    );
                                                    ctx_clone.request_repaint();
                                                }
                                                let needs_resolve = temp_threads.iter().any(|t| {
                                                    !t.presentation.contact_name
                                                        && (t.name.is_empty()
                                                            || crate::chat::is_placeholder_thread_name(&t.name, &t.id)
                                                            || crate::chat::is_generic_thread_name(&t.name))
                                                });
                                                if needs_resolve {
                                                    crate::chat::resolve_thread_names(
                                                        &s,
                                                        &mut temp_threads,
                                                    )
                                                    .await;
                                                    if session_matches_activation(
                                                        &s, &account_uin, poll_epoch,
                                                    ) {
                                                        let _ = gui_tx_clone.send(
                                                            GuiEvent::ThreadsUpdated {
                                                                account: account_uin.clone(),
                                                                epoch: poll_epoch,
                                                                threads: temp_threads.clone(),
                                                            },
                                                        );
                                                        ctx_clone.request_repaint();
                                                    }
                                                }
                                                if session_matches_activation(&s, &account_uin, poll_epoch) {
                                                    auto_reply_incoming(
                                                        &crate::account_manager::AccountStamp::new(account_uin.clone(), poll_epoch),
                                                        &gen,
                                                        &temp_threads,
                                                    );
                                                }
                                            }
                                        }
                                    }
                                }
                            });
                        }
                        WorkerCmd::SyncHistory { threads } => {
                            use std::sync::atomic::Ordering;
                            if crate::history_sync::RUNNING.swap(true, Ordering::SeqCst) {
                                continue;
                            }
                            crate::history_sync::CANCEL.store(false, Ordering::Relaxed);
                            let sync_epoch = crate::account_manager::account_epoch();
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                let uin = s
                                    .login
                                    .as_ref()
                                    .map(|l| l.uin.as_str())
                                    .unwrap_or_default()
                                    .to_string();
                                if !session_matches_activation(&s, &uin, sync_epoch) {
                                    crate::history_sync::RUNNING.store(false, Ordering::SeqCst);
                                    return;
                                }
                                let total = threads.len();
                                let mut added = 0;
                                let mut errors = Vec::new();
                                let mut synced_threads = Vec::with_capacity(total);
                                for (i, (id, name, is_group)) in threads.into_iter().enumerate() {
                                    if crate::history_sync::CANCEL.load(Ordering::Relaxed) {
                                        break;
                                    }
                                    let _ = gui_tx_clone.send(GuiEvent::StatusUpdate(format!(
                                        "Đang đồng bộ {}/{total} · {name}",
                                        i + 1
                                    )));
                                    ctx_clone.request_repaint();
                                    let mut t = Thread {
                                        id,
                                        name,
                                        preview: String::new(),
                                        time: String::new(),
                                        avatar: None,
                                        is_group,
                                        messages: Vec::new(),
                                        ..Default::default()
                                    };
                                    match crate::history_sync::sync_thread(&s, &mut t).await {
                                        Ok(n) => {
                                            added += n;
                                            if !t.messages.is_empty() {
                                                synced_threads.push(t);
                                            }
                                        }
                                        Err(e) => errors.push(format!("{}: {e}", t.name)),
                                    }
                                }
                                let uin_cache = uin.clone();
                                if let Ok(updated_threads) = tokio::task::spawn_blocking(move || {
                                    crate::chat::with_account_storage_lock(|| {
                                        let mut updated_threads =
                                            load_hydrated_threads_for_account(
                                                &uin_cache,
                                                crate::store::MessageStore::PRELOAD_MSGS,
                                            );
                                        for synced in synced_threads {
                                            if let Some(existing) =
                                                updated_threads.iter_mut().find(|x| x.id == synced.id)
                                            {
                                                crate::chat::merge_thread_into(existing, synced, false);
                                            } else {
                                                updated_threads.push(synced);
                                            }
                                        }
                                        crate::chat::save_threads_cache_for(&uin_cache, &updated_threads);
                                        updated_threads
                                    })
                                })
                                .await
                                {
                                    if session_matches_activation(&s, &uin, sync_epoch) {
                                        let _ = gui_tx_clone.send(GuiEvent::ThreadsUpdated {
                                            account: uin.clone(),
                                            epoch: sync_epoch,
                                            threads: updated_threads,
                                        });
                                    }
                                }
                                if session_matches_activation(&s, &uin, sync_epoch) {
                                    let _ = gui_tx_clone.send(GuiEvent::SyncFinished {
                                        added,
                                        errors,
                                        cancelled: crate::history_sync::CANCEL.load(Ordering::Relaxed),
                                    });
                                    ctx_clone.request_repaint();
                                }
                                crate::history_sync::RUNNING.store(false, Ordering::SeqCst);
                            });
                        }
                        WorkerCmd::LoadLocalHistory(request) => {
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            let wipe_gen_clone = std::sync::Arc::clone(&history_wipe_gen);
                            let admission_wipe_gen =
                                wipe_gen_clone.load(std::sync::atomic::Ordering::SeqCst);
                            let wipe_gate_clone = std::sync::Arc::clone(&history_wipe_gate);
                            tokio::spawn(async move {
                                let req_clone = request.clone();
                                let wipe_gen_inner = std::sync::Arc::clone(&wipe_gen_clone);
                                enum LocalPageOutcome {
                                    Loaded(Box<Option<Thread>>),
                                    Stale,
                                }
                                let outcome = tokio::task::spawn_blocking(move || {
                                    let _wipe_guard = wipe_gate_clone
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner());
                                    if wipe_gen_inner.load(std::sync::atomic::Ordering::SeqCst)
                                        != admission_wipe_gen
                                        || crate::account_manager::account_epoch()
                                            != req_clone.epoch()
                                    {
                                        return LocalPageOutcome::Stale;
                                    }
                                    let db_path =
                                        crate::store::db_path_for_account(req_clone.account());
                                    let loaded = crate::store::MessageStore::open(&db_path)
                                        .ok()
                                        .and_then(|store| {
                                            let mut thread = Thread {
                                                id: req_clone.thread_id().to_string(),
                                                ..Default::default()
                                            };
                                            store
                                                .hydrate_thread_page(
                                                    &mut thread,
                                                    crate::store::MessageStore::PRELOAD_MSGS,
                                                )
                                                .ok()
                                                .map(|_| thread)
                                        });
                                    LocalPageOutcome::Loaded(Box::new(loaded))
                                })
                                .await;
                                let Ok(LocalPageOutcome::Loaded(thread)) = outcome else {
                                    if outcome.is_err() {
                                        let _ = gui_tx_clone.send(GuiEvent::LocalHistoryLoaded {
                                            request,
                                            thread: None,
                                        });
                                        ctx_clone.request_repaint();
                                    }
                                    return;
                                };
                                if wipe_gen_clone.load(std::sync::atomic::Ordering::SeqCst)
                                    != admission_wipe_gen
                                    || crate::account_manager::account_epoch() != request.epoch()
                                {
                                    return;
                                }
                                let _ = gui_tx_clone.send(GuiEvent::LocalHistoryLoaded {
                                    request,
                                    thread: *thread,
                                });
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::LoadAroundMessage { request, anchors } => {
                            let gui_tx_clone = gui_tx.clone();
                            let wipe_gen_clone = std::sync::Arc::clone(&history_wipe_gen);
                            let admission_wipe_gen =
                                wipe_gen_clone.load(std::sync::atomic::Ordering::SeqCst);
                            let wipe_gate_clone = std::sync::Arc::clone(&history_wipe_gate);
                            tokio::spawn(async move {
                                let req_clone = request.clone();
                                let outcome = tokio::task::spawn_blocking(move || {
                                    let _wipe_guard = wipe_gate_clone
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner());
                                    if wipe_gen_clone.load(std::sync::atomic::Ordering::SeqCst)
                                        != admission_wipe_gen
                                        || crate::account_manager::account_epoch()
                                            != req_clone.epoch
                                    {
                                        return None;
                                    }
                                    let db_path =
                                        crate::store::db_path_for_account(&req_clone.account);
                                    Some(match crate::store::MessageStore::open(&db_path) {
                                        Ok(store) => crate::history_jump::load_around(
                                            &store,
                                            &req_clone.thread_id,
                                            &req_clone.reference,
                                            &anchors,
                                        ),
                                        Err(e) => {
                                            crate::logger::log_error(
                                                "history_jump",
                                                &format!("open store failed: {e}"),
                                            );
                                            crate::history_jump::JumpOutcome::Failed
                                        }
                                    })
                                })
                                .await
                                .unwrap_or(Some(crate::history_jump::JumpOutcome::Failed));
                                if let Some(outcome) = outcome {
                                    let _ = gui_tx_clone
                                        .send(GuiEvent::AroundMessageLoaded { request, outcome });
                                }
                            });
                        }
                        WorkerCmd::LoadGroupHistory {
                            group_id,
                            is_group,
                            have,
                            user_initiated,
                        } => {
                            let poll_epoch = crate::account_manager::account_epoch();
                            let admission_wipe_gen =
                                history_wipe_gen.load(std::sync::atomic::Ordering::SeqCst);
                            let inflight_key =
                                (poll_epoch, admission_wipe_gen, group_id.clone());
                            let initial_req = HistoryLoadRequest {
                                is_group,
                                have,
                                user_initiated,
                            };
                            let owner_id = history_load_seq
                                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            {
                                let mut map = history_load_inflight
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner());
                                if let Some(entry) = map.get_mut(&inflight_key) {
                                    if user_initiated {
                                        entry.followup_explicit = Some(initial_req);
                                    } else {
                                        entry.followup_refresh = Some(initial_req);
                                    }
                                    continue;
                                }
                                map.insert(
                                    inflight_key.clone(),
                                    HistoryLoadInflightEntry {
                                        owner_id,
                                        followup_explicit: None,
                                        followup_refresh: None,
                                    },
                                );
                            }
                            type HistoryLoadMap = std::sync::Arc<std::sync::Mutex<std::collections::HashMap<(u64, u64, String), HistoryLoadInflightEntry>>>;
                            struct HistoryLoadInflightGuard {
                                map: HistoryLoadMap,
                                key: (u64, u64, String),
                                owner_id: u64,
                            }
                            impl Drop for HistoryLoadInflightGuard {
                                fn drop(&mut self) {
                                    let mut map = self
                                        .map
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner());
                                    if map
                                        .get(&self.key)
                                        .is_some_and(|entry| entry.owner_id == self.owner_id)
                                    {
                                        map.remove(&self.key);
                                    }
                                }
                            }
                            let inflight_guard = HistoryLoadInflightGuard {
                                map: std::sync::Arc::clone(&history_load_inflight),
                                key: inflight_key.clone(),
                                owner_id,
                            };
                            let inflight_map_clone = std::sync::Arc::clone(&history_load_inflight);
                            let db_window_map_clone = std::sync::Arc::clone(&history_db_min_window);
                            let db_cursor_map_clone = std::sync::Arc::clone(&history_db_cursor);
                            let cloud_resume_map_clone =
                                std::sync::Arc::clone(&history_cloud_resume);
                            let pending_persist_map_clone =
                                std::sync::Arc::clone(&history_pending_persist);
                            let wipe_gen_clone = std::sync::Arc::clone(&history_wipe_gen);
                            let wipe_gate_clone = std::sync::Arc::clone(&history_wipe_gate);
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let _inflight_guard = inflight_guard;
                                let mut current_req = initial_req;
                                let mut delivered_count = current_req.have;
                                loop {
                                    let mut performed_open_refresh = false;
                                    let s = session_clone.lock().await.clone();
                                    let account_still_active = s.login.is_some()
                                        && session_matches_active(&s)
                                        && crate::account_manager::account_epoch() == poll_epoch
                                        && wipe_gen_clone.load(std::sync::atomic::Ordering::SeqCst)
                                            == admission_wipe_gen;
                                    if account_still_active {
                                        let is_send2me = s
                                            .login
                                            .as_ref()
                                            .map(|l| {
                                                !l.send2me_id.is_empty()
                                                    && l.send2me_id == group_id
                                            })
                                            .unwrap_or(false);
                                        let uin = s
                                            .login
                                            .as_ref()
                                            .map(|l| l.uin.clone())
                                            .unwrap_or_default();
                                        let db_path = crate::store::db_path_for_account(&uin);
                                        let min_window = db_window_map_clone
                                            .lock()
                                            .unwrap_or_else(|e| e.into_inner())
                                            .get(&inflight_key)
                                            .copied()
                                            .unwrap_or(0);
                                        let prev_cursor = db_cursor_map_clone
                                            .lock()
                                            .unwrap_or_else(|e| e.into_inner())
                                            .get(&inflight_key)
                                            .cloned();
                                        let coverage =
                                            crate::history_coverage::generation(&group_id);
                                        let db_read = crate::history_sync::plan_history_db_read(
                                            crate::history_sync::HISTORY_CURSOR_PAGES,
                                            current_req.user_initiated,
                                            current_req.have,
                                            coverage,
                                            min_window,
                                            prev_cursor.as_ref(),
                                        );
                                        let load_limit = db_read.limit();
                                        let page_mode = db_read.is_page();
                                        let have_eff = if page_mode { 0 } else { current_req.have };
                                        let db_read_task = db_read.clone();
                                        let gid_db = group_id.clone();
                                        let db_path_read = db_path.clone();
                                        let req_is_group = current_req.is_group;
                                        let db_join = tokio::task::spawn_blocking(move || {
                                            let mut thread = Thread {
                                                presentation: Default::default(),
                                                unread: Default::default(),
                                                id: gid_db.clone(),
                                                name: String::new(),
                                                preview: String::new(),
                                                time: String::new(),
                                                avatar: None,
                                                is_group: req_is_group && !is_send2me,
                                                messages: Vec::new(),
                                                vanish: None,
                                            };
                                            let store =
                                                crate::store::MessageStore::open(&db_path_read)
                                                    .map_err(|e| e.to_string())?;
                                            let page = if crate::history_sync::HISTORY_CURSOR_PAGES {
                                                let before = match &db_read_task {
                                                    crate::history_sync::HistoryDbRead::Page {
                                                        before,
                                                        ..
                                                    } => Some(before),
                                                    crate::history_sync::HistoryDbRead::Window {
                                                        ..
                                                    } => None,
                                                };
                                                store
                                                    .hydrate_history_page(
                                                        &mut thread,
                                                        before,
                                                        load_limit,
                                                    )
                                                    .map_err(|e| e.to_string())?
                                            } else {
                                                crate::store::HydratedHistoryPage {
                                                    dated_rows: store
                                                        .hydrate_single_thread(
                                                            &mut thread,
                                                            load_limit,
                                                        )
                                                        .map_err(|e| e.to_string())?,
                                                    ..Default::default()
                                                }
                                            };
                                            let oldest = store.oldest_msg_id(&gid_db);
                                            Ok::<
                                                (
                                                    Thread,
                                                    crate::store::HydratedHistoryPage,
                                                    Option<String>,
                                                ),
                                                String,
                                            >((thread, page, oldest))
                                        })
                                        .await;

                                        let mut join_failed = false;
                                        let mut read_page = crate::store::HydratedHistoryPage::default();
                                        let (mut t, raw_db_rows, db_oldest, db_read_ok, local_db_err) =
                                            match db_join {
                                                Ok(Ok((thread, page, oldest))) => {
                                                    let raw_rows = page.dated_rows;
                                                    read_page = page;
                                                    (thread, raw_rows, oldest, true, None)
                                                }
                                                Ok(Err(db_err)) => (
                                                    Thread {
                                                        id: group_id.clone(),
                                                        is_group: current_req.is_group
                                                            && !is_send2me,
                                                        ..Default::default()
                                                    },
                                                    0,
                                                    None,
                                                    false,
                                                    Some(db_err),
                                                ),
                                                Err(je) => {
                                                    join_failed = true;
                                                    let _wipe_lock = wipe_gate_clone
                                                        .lock()
                                                        .unwrap_or_else(|e| e.into_inner());
                                                    if session_matches_active(&s)
                                                        && crate::account_manager::account_epoch()
                                                            == poll_epoch
                                                        && wipe_gen_clone.load(
                                                            std::sync::atomic::Ordering::SeqCst,
                                                        ) == admission_wipe_gen
                                                    {
                                                        if current_req.user_initiated {
                                                            let _ = gui_tx_clone.send(
                                                                GuiEvent::HistoryStatusUpdate {
                                                                    text: format!(
                                                                        "⚠️ Không thể đọc lịch sử trên máy ({je}) — bấm lại để thử lại"
                                                                    ),
                                                                    account_uin: uin.clone(),
                                                                },
                                                            );
                                                        }
                                                        let _ = gui_tx_clone.send(
                                                            GuiEvent::HistoryLoadFinished {
                                                                thread_id: group_id.clone(),
                                                                account_uin: uin.clone(),
                                                                completed: false,
                                                            },
                                                        );
                                                        ctx_clone.request_repaint();
                                                    }
                                                    (
                                                        Thread::default(),
                                                        0,
                                                        None,
                                                        false,
                                                        Some(je.to_string()),
                                                    )
                                                }
                                            };

                                        if !join_failed {
                                            let pending_unsaved = pending_persist_map_clone
                                                .lock()
                                                .unwrap_or_else(|e| e.into_inner())
                                                .get(&inflight_key)
                                                .cloned();
                                            let has_pending_unsaved = pending_unsaved.is_some();
                                            if let Some(pending_t) = pending_unsaved {
                                                crate::chat::merge_thread_into(
                                                    &mut t, pending_t, false,
                                                );
                                            }
                                            let loaded_from_db = t.messages.len();
                                            let persisted_fp = |msgs: &[crate::chat::ChatMessage]| -> Vec<PersistedMessageFingerprint> {
                                                msgs.iter()
                                                    .map(|m| {
                                                        let sm = crate::store::StoredMessage::from(m);
                                                        (
                                                            sm.msg_id,
                                                            sm.sender_id,
                                                            sm.sender_name,
                                                            sm.text,
                                                            sm.msg_type,
                                                            sm.ts,
                                                            sm.is_outgoing,
                                                            sm.raw_json,
                                                        )
                                                    })
                                                    .collect()
                                            };
                                            let before_remote_fp = persisted_fp(&t.messages);
                                            let mut api_error: Option<String> = None;
                                            let mut server_exhausted = false;
                                            let mut hit_page_cap_with_more = false;
                                            let mut ran_older_walk = false;
                                            let mut older_walk_changed = false;
                                            let mut pending_resume_checkpoint: Option<(String, bool)> =
                                                None;
                                            let is_cloud_backed =
                                                current_req.is_group || is_send2me;

                                            let cloud_open_refresh =
                                                is_cloud_backed && !current_req.user_initiated;
                                            if !is_cloud_backed
                                                && !current_req.user_initiated
                                                && db_read_ok
                                            {
                                                performed_open_refresh = true;
                                            }

                                            if loaded_from_db <= have_eff
                                                || cloud_open_refresh
                                            {
                                                if !is_cloud_backed
                                                    && current_req.user_initiated
                                                    && loaded_from_db <= have_eff
                                                {
                                                    let mut one_list = vec![t.clone()];
                                                    let mut any_ok = false;
                                                    let mut last_err: Option<String> = None;
                                                    match crate::chat::get_last_msgs(
                                                        &s,
                                                        std::slice::from_ref(&group_id),
                                                    )
                                                    .await
                                                    {
                                                        Ok(resp) => {
                                                            any_ok = true;
                                                            crate::chat::merge_previews_for_account(
                                                                &mut one_list,
                                                                &resp,
                                                                Some(&uin),
                                                            );
                                                        }
                                                        Err(e) => {
                                                            last_err = Some(e.to_string());
                                                        }
                                                    }
                                                    match crate::chat::get_last_msgs(&s, &[]).await
                                                    {
                                                        Ok(resp_all) => {
                                                            any_ok = true;
                                                            crate::chat::merge_previews_for_account(
                                                                &mut one_list,
                                                                &resp_all,
                                                                Some(&uin),
                                                            );
                                                        }
                                                        Err(e) => {
                                                            if last_err.is_none() {
                                                                last_err = Some(e.to_string());
                                                            }
                                                        }
                                                    }
                                                    if !any_ok {
                                                        api_error = last_err;
                                                    }
                                                    if let Some(updated) = one_list
                                                        .into_iter()
                                                        .find(|x| x.id == group_id)
                                                    {
                                                        t = updated;
                                                    }
                                                }
                                                if is_cloud_backed {
                                                    const MAX_CLOUD_PAGES: usize = 10;
                                                    let mut remaining_pages = MAX_CLOUD_PAGES;
                                                    let saved_resume = if wipe_gen_clone
                                                        .load(std::sync::atomic::Ordering::SeqCst)
                                                        == admission_wipe_gen
                                                    {
                                                        cloud_resume_map_clone
                                                            .lock()
                                                            .unwrap_or_else(|e| e.into_inner())
                                                            .get(&inflight_key)
                                                            .cloned()
                                                    } else {
                                                        None
                                                    };
                                                    let (mut cursor_id, mut is_old) =
                                                        if let Some((sc, sio)) = saved_resume {
                                                            (Some(sc), sio)
                                                        } else {
                                                            let cid = crate::history_sync::oldest_server_msg_id(
                                                                &t.messages,
                                                            )
                                                            .or_else(|| {
                                                                db_oldest.filter(|id| {
                                                                    crate::history_sync::is_server_msg_id(id)
                                                                })
                                                            });
                                                            (cid, false)
                                                        };
                                                    let had_local_cursor = cursor_id.is_some();
                                                    let mut can_walk_back = had_local_cursor
                                                        && loaded_from_db <= have_eff;

                                                    if cursor_id.is_none() || cloud_open_refresh {
                                                        remaining_pages =
                                                            remaining_pages.saturating_sub(1);
                                                        match crate::chat::get_cloud_messages(
                                                            &s,
                                                            &group_id,
                                                            "9223372036854775808",
                                                            false,
                                                            50,
                                                        )
                                                        .await
                                                        {
                                                            Ok(cm_resp) => {
                                                                performed_open_refresh = true;
                                                                crate::chat::merge_group_history(
                                                                    &mut t, &cm_resp,
                                                                );
                                                                let (
                                                                    has_more,
                                                                    next_is_old,
                                                                    server_cursor,
                                                                ) = crate::chat::parse_cloud_page_meta(
                                                                    &cm_resp,
                                                                );
                                                                if !had_local_cursor {
                                                                    is_old = next_is_old;
                                                                    cursor_id =
                                                                        crate::history_sync::oldest_server_msg_id(
                                                                            &t.messages,
                                                                        )
                                                                        .or_else(|| {
                                                                            server_cursor.filter(|id| {
                                                                                crate::history_sync::is_server_msg_id(id)
                                                                            })
                                                                        });
                                                                    can_walk_back = has_more
                                                                        && cursor_id.is_some();
                                                                    if !has_more {
                                                                        server_exhausted = true;
                                                                    } else if cursor_id.is_none() {
                                                                        api_error = Some(
                                                                            "Con trỏ phân trang từ máy chủ không hợp lệ"
                                                                                .into(),
                                                                        );
                                                                    }
                                                                } else if !has_more
                                                                    && loaded_from_db == 0
                                                                {
                                                                    server_exhausted = true;
                                                                    can_walk_back = false;
                                                                } else if t.messages.len()
                                                                    > have_eff
                                                                {
                                                                    can_walk_back = false;
                                                                }
                                                            }
                                                            Err(e)
                                                                if crate::chat::is_cloud_stop_retry(
                                                                    &e,
                                                                ) =>
                                                            {
                                                                performed_open_refresh = true;
                                                                if !had_local_cursor {
                                                                    server_exhausted = true;
                                                                }
                                                                can_walk_back = false;
                                                            }
                                                            Err(e) => {
                                                                api_error = Some(e.to_string());
                                                                can_walk_back = false;
                                                            }
                                                        }
                                                    }

                                                    if api_error.is_none()
                                                        && can_walk_back
                                                        && remaining_pages > 0
                                                    {
                                                        ran_older_walk = true;
                                                        let before_walk_fp =
                                                            persisted_fp(&t.messages);
                                                        let page_offset =
                                                            MAX_CLOUD_PAGES - remaining_pages;
                                                        let mut cursor = cursor_id.unwrap_or_else(
                                                            || "9223372036854775808".into(),
                                                        );
                                                        let mut walked_to_more = false;
                                                        for page in 1..=remaining_pages {
                                                            if !session_matches_active(&s)
                                                                || crate::account_manager::account_epoch()
                                                                    != poll_epoch
                                                                || wipe_gen_clone.load(
                                                                    std::sync::atomic::Ordering::SeqCst,
                                                                ) != admission_wipe_gen
                                                            {
                                                                walked_to_more = false;
                                                                break;
                                                            }
                                                            let prev_len = t.messages.len();
                                                            let cm_old =
                                                                match crate::chat::get_cloud_messages(
                                                                    &s,
                                                                    &group_id,
                                                                    &cursor,
                                                                    is_old,
                                                                    50,
                                                                )
                                                                .await
                                                                {
                                                                    Ok(resp) => resp,
                                                                    Err(e)
                                                                        if crate::chat::is_cloud_stop_retry(&e) =>
                                                                    {
                                                                        server_exhausted = true;
                                                                        walked_to_more = false;
                                                                        break;
                                                                    }
                                                                    Err(e) => {
                                                                        api_error =
                                                                            Some(e.to_string());
                                                                        walked_to_more = false;
                                                                        break;
                                                                    }
                                                                };
                                                            crate::chat::merge_group_history(
                                                                &mut t, &cm_old,
                                                            );
                                                            let new_len = t.messages.len();
                                                            {
                                                                let _wipe_lock = wipe_gate_clone
                                                                    .lock()
                                                                    .unwrap_or_else(|e| {
                                                                        e.into_inner()
                                                                    });
                                                                if session_matches_active(&s)
                                                                    && crate::account_manager::account_epoch()
                                                                        == poll_epoch
                                                                    && wipe_gen_clone.load(
                                                                        std::sync::atomic::Ordering::SeqCst,
                                                                    ) == admission_wipe_gen
                                                                {
                                                                    let display_page =
                                                                        page_offset + page;
                                                                    let _ = gui_tx_clone.send(
                                                                        GuiEvent::HistoryStatusUpdate {
                                                                            text: format!(
                                                                                "⏳ Đang đồng bộ lịch sử cũ (trang {display_page}/{MAX_CLOUD_PAGES} — {new_len} tin nhắn)…"
                                                                            ),
                                                                            account_uin: uin.clone(),
                                                                        },
                                                                    );
                                                                    ctx_clone.request_repaint();
                                                                }
                                                            }
                                                            let (
                                                                more_after,
                                                                next_is_old,
                                                                resp_cursor,
                                                            ) = crate::chat::parse_cloud_page_meta(
                                                                &cm_old,
                                                            );
                                                            let next_cursor = resp_cursor
                                                                .filter(|nc| {
                                                                    crate::history_sync::is_server_msg_id(nc)
                                                                        && nc != &cursor
                                                                })
                                                                .or_else(|| {
                                                                    crate::history_sync::oldest_server_msg_id(
                                                                        &t.messages,
                                                                    )
                                                                    .filter(|nc| nc != &cursor)
                                                                });
                                                            match crate::history_sync::next_cloud_page_action(
                                                                &cursor,
                                                                is_old,
                                                                prev_len,
                                                                new_len,
                                                                more_after,
                                                                next_is_old,
                                                                next_cursor,
                                                            ) {
                                                                crate::history_sync::CloudPageAction::SwitchToOldStorage => {
                                                                    is_old = true;
                                                                    walked_to_more = true;
                                                                }
                                                                crate::history_sync::CloudPageAction::Continue {
                                                                    next_cursor: nc,
                                                                    next_is_old: nio,
                                                                } => {
                                                                    cursor = nc;
                                                                    is_old = nio;
                                                                    walked_to_more = true;
                                                                }
                                                                crate::history_sync::CloudPageAction::Stalled => {
                                                                    api_error = Some(
                                                                        "Con trỏ phân trang từ máy chủ không tiến thêm"
                                                                            .into(),
                                                                    );
                                                                    walked_to_more = false;
                                                                    break;
                                                                }
                                                                crate::history_sync::CloudPageAction::Exhausted => {
                                                                    server_exhausted = true;
                                                                    walked_to_more = false;
                                                                    break;
                                                                }
                                                            }
                                                            tokio::time::sleep(
                                                                std::time::Duration::from_millis(
                                                                    150,
                                                                ),
                                                            )
                                                            .await;
                                                        }
                                                        older_walk_changed =
                                                            persisted_fp(&t.messages)
                                                                != before_walk_fp;
                                                        if walked_to_more {
                                                            hit_page_cap_with_more = true;
                                                            pending_resume_checkpoint =
                                                                Some((cursor, is_old));
                                                        }
                                                    }
                                                }
                                            }
                                            let mut metadata_resolved = false;
                                            if current_req.is_group
                                                && !is_send2me
                                                && (crate::chat::is_generic_thread_name(&t.name)
                                                    || t.avatar.as_deref().unwrap_or("").is_empty())
                                            {
                                                let before_name = t.name.clone();
                                                let before_avatar = t.avatar.clone();
                                                crate::chat::resolve_thread_names(
                                                    &s,
                                                    std::slice::from_mut(&mut t),
                                                )
                                                .await;
                                                metadata_resolved = t.name != before_name
                                                    || t.avatar != before_avatar;
                                            }
                                            let cnt = t.messages.len();
                                            let cnt_outcome = if page_mode && !is_cloud_backed {
                                                loaded_from_db
                                            } else {
                                                cnt
                                            };
                                            let has_thread_payload =
                                                !t.messages.is_empty() || !t.name.is_empty();
                                            let remote_msgs_changed =
                                                persisted_fp(&t.messages) != before_remote_fp;
                                            let needs_persist = has_thread_payload
                                                && (remote_msgs_changed
                                                    || metadata_resolved
                                                    || has_pending_unsaved);
                                            if !db_read_ok && cnt_outcome <= have_eff {
                                                api_error = api_error.or(local_db_err);
                                            }
                                            let mut persist_err: Option<String> = None;
                                            let mut walked_oldest: Option<crate::store::HistoryCursor> =
                                                None;
                                            if needs_persist {
                                                let want_walked_oldest = ran_older_walk
                                                    && older_walk_changed
                                                    && crate::history_sync::HISTORY_CURSOR_PAGES;
                                                let snapshot = t.clone();
                                                let db_path_write = db_path.clone();
                                                let wipe_gate_write =
                                                    std::sync::Arc::clone(&wipe_gate_clone);
                                                let wipe_gen_write =
                                                    std::sync::Arc::clone(&wipe_gen_clone);
                                                match tokio::task::spawn_blocking(move || {
                                                    let _wipe_lock = wipe_gate_write
                                                        .lock()
                                                        .unwrap_or_else(|e| e.into_inner());
                                                    if wipe_gen_write
                                                        .load(std::sync::atomic::Ordering::SeqCst)
                                                        != admission_wipe_gen
                                                    {
                                                        return Ok::<_, String>(None);
                                                    }
                                                    let mut store =
                                                        crate::store::MessageStore::open(
                                                            &db_path_write,
                                                        )
                                                        .map_err(|e| e.to_string())?;
                                                    crate::store::persist_received_messages(
                                                        &mut store,
                                                        std::slice::from_ref(&snapshot),
                                                    )
                                                    .map_err(|e| e.to_string())?;
                                                    let oldest = if want_walked_oldest {
                                                        store
                                                            .oldest_history_cursor(&snapshot.id)
                                                            .ok()
                                                            .flatten()
                                                    } else {
                                                        None
                                                    };
                                                    Ok::<_, String>(oldest)
                                                })
                                                .await
                                                {
                                                    Ok(Ok(oldest)) => walked_oldest = oldest,
                                                    Ok(Err(e)) => persist_err = Some(e),
                                                    Err(e) => persist_err = Some(e.to_string()),
                                                }
                                            }
                                            let _wipe_lock = wipe_gate_clone
                                                .lock()
                                                .unwrap_or_else(|e| e.into_inner());
                                            let wipe_still_unchanged = wipe_gen_clone
                                                .load(std::sync::atomic::Ordering::SeqCst)
                                                == admission_wipe_gen;
                                            if wipe_still_unchanged {
                                                if persist_err.is_some() {
                                                    let mut pending_map = pending_persist_map_clone
                                                        .lock()
                                                        .unwrap_or_else(|e| e.into_inner());
                                                    pending_map
                                                        .insert(inflight_key.clone(), t.clone());
                                                } else {
                                                    pending_persist_map_clone
                                                        .lock()
                                                        .unwrap_or_else(|e| e.into_inner())
                                                        .remove(&inflight_key);
                                                    {
                                                        let mut win_map = db_window_map_clone
                                                            .lock()
                                                            .unwrap_or_else(|e| e.into_inner());
                                                        if db_read_ok && !page_mode {
                                                            if let Some(next_win) =
                                                                crate::history_sync::next_escalated_db_window(
                                                                    load_limit,
                                                                    raw_db_rows,
                                                                    cnt,
                                                                    current_req.have,
                                                                )
                                                            {
                                                                win_map.insert(
                                                                    inflight_key.clone(),
                                                                    next_win,
                                                                );
                                                            } else {
                                                                win_map.remove(&inflight_key);
                                                            }
                                                        }
                                                    }
                                                    {
                                                        let mut resume_map = cloud_resume_map_clone
                                                            .lock()
                                                            .unwrap_or_else(|e| e.into_inner());
                                                        if let Some(cp) = pending_resume_checkpoint
                                                        {
                                                            resume_map
                                                                .insert(inflight_key.clone(), cp);
                                                        } else if server_exhausted
                                                            || (ran_older_walk
                                                                && older_walk_changed)
                                                        {
                                                            resume_map.remove(&inflight_key);
                                                        }
                                                    }
                                                }
                                                if session_matches_active(&s)
                                                    && crate::account_manager::account_epoch()
                                                        == poll_epoch
                                                {
                                                    if has_thread_payload {
                                                        delivered_count = delivered_count.max(
                                                            if page_mode {
                                                                current_req
                                                                    .have
                                                                    .saturating_add(cnt_outcome)
                                                            } else {
                                                                cnt
                                                            },
                                                        );
                                                        let window_edge_ts = if page_mode {
                                                            None
                                                        } else {
                                                            crate::history_sync::history_window_edge(
                                                                // 1-1 rows have no cloud copy: never trim them.
                                                                db_read_ok
                                                                    && (current_req.is_group
                                                                        || is_send2me),
                                                                raw_db_rows,
                                                                load_limit,
                                                                &t.messages,
                                                            )
                                                        };
                                                        if db_read_ok
                                                            && crate::history_sync::HISTORY_CURSOR_PAGES
                                                        {
                                                            let mut cursor_map = db_cursor_map_clone
                                                                .lock()
                                                                .unwrap_or_else(|e| e.into_inner());
                                                            let delivery =
                                                                crate::history_sync::HistoryReadDelivery {
                                                                    read: db_read.clone(),
                                                                    have: current_req.have,
                                                                    coverage,
                                                                    read_oldest: read_page.next_cursor,
                                                                    reached_start: read_page
                                                                        .reached_start,
                                                                    walked_oldest,
                                                                };
                                                            match crate::history_sync::next_history_cursor_state(
                                                                delivery,
                                                            ) {
                                                                Some(next) => {
                                                                    cursor_map.insert(
                                                                        inflight_key.clone(),
                                                                        next,
                                                                    );
                                                                }
                                                                None => {
                                                                    cursor_map.remove(&inflight_key);
                                                                }
                                                            }
                                                        }
                                                        let _ = gui_tx_clone.send(
                                                            GuiEvent::HistoryThreadsLoaded {
                                                                threads: vec![t],
                                                                account_uin: uin.clone(),
                                                                epoch: poll_epoch,
                                                                user_initiated: current_req
                                                                    .user_initiated,
                                                                window_edge_ts,
                                                            },
                                                        );
                                                    }
                                                    let effective_raw_rows = if db_read_ok {
                                                        raw_db_rows
                                                    } else {
                                                        load_limit
                                                    };
                                                    let completed_ok = api_error.is_none()
                                                        && persist_err.is_none()
                                                        && db_read_ok
                                                        && !(hit_page_cap_with_more
                                                            && cnt_outcome <= have_eff);
                                                    if let Some(err) = persist_err {
                                                        let _ = gui_tx_clone.send(
                                                            GuiEvent::HistoryStatusUpdate {
                                                                text: format!(
                                                                    "⚠️ Không thể lưu lịch sử vào máy ({err}) — bấm lại để thử lại"
                                                                ),
                                                                account_uin: uin.clone(),
                                                            },
                                                        );
                                                    } else if hit_page_cap_with_more
                                                        && cnt_outcome <= have_eff
                                                        && api_error.is_none()
                                                    {
                                                        let _ = gui_tx_clone.send(
                                                            GuiEvent::HistoryStatusUpdate {
                                                                text: "⏳ Vẫn còn tin nhắn cũ hơn phía sau — bấm 'Tải thêm' để tiếp tục quét"
                                                                    .into(),
                                                                account_uin: uin.clone(),
                                                            },
                                                        );
                                                    } else {
                                                        match crate::history_sync::decide_history_load_outcome(
                                                            is_cloud_backed,
                                                            current_req.user_initiated,
                                                            have_eff,
                                                            cnt_outcome,
                                                            effective_raw_rows,
                                                            load_limit,
                                                            server_exhausted,
                                                            api_error.is_some(),
                                                        ) {
                                                            crate::history_sync::HistoryLoadOutcome::LoadedMore {
                                                                added,
                                                            } => {
                                                                let total = if page_mode {
                                                                    current_req.have.saturating_add(added)
                                                                } else {
                                                                    cnt
                                                                };
                                                                let _ = gui_tx_clone.send(
                                                                    GuiEvent::HistoryStatusUpdate {
                                                                        text: format!(
                                                                            "✅ Đã tải thêm {added} tin nhắn cũ ({total} tin trong hội thoại)"
                                                                        ),
                                                                        account_uin: uin.clone(),
                                                                    },
                                                                );
                                                            }
                                                            crate::history_sync::HistoryLoadOutcome::TransientError => {
                                                                if let Some(err) = api_error {
                                                                    let _ = gui_tx_clone.send(
                                                                        GuiEvent::HistoryStatusUpdate {
                                                                            text: format!(
                                                                                "⚠️ Không thể tải thêm tin nhắn cũ ({err}) — bấm lại để thử lại"
                                                                            ),
                                                                            account_uin: uin.clone(),
                                                                        },
                                                                    );
                                                                }
                                                            }
                                                            crate::history_sync::HistoryLoadOutcome::ReachedStart => {
                                                                let _ = gui_tx_clone.send(
                                                                    GuiEvent::HistoryReachedStart {
                                                                        thread_id: group_id.clone(),
                                                                        account_uin: uin.clone(),
                                                                    },
                                                                );
                                                            }
                                                            crate::history_sync::HistoryLoadOutcome::DirectChatLocalExhausted => {
                                                                let _ = gui_tx_clone.send(
                                                                    GuiEvent::HistoryStatusUpdate {
                                                                        text: "ℹ️ Đã hiển thị toàn bộ tin nhắn 1-1 đã lưu trên máy. Dùng 'Đồng bộ tin nhắn từ điện thoại' trong Cài đặt để lấy thêm tin cũ."
                                                                            .into(),
                                                                        account_uin: uin.clone(),
                                                                    },
                                                                );
                                                            }
                                                            crate::history_sync::HistoryLoadOutcome::Silent => {}
                                                        }
                                                    }
                                                    let _ = gui_tx_clone.send(
                                                        GuiEvent::HistoryLoadFinished {
                                                            thread_id: group_id.clone(),
                                                            account_uin: uin,
                                                            completed: completed_ok,
                                                        },
                                                    );
                                                    ctx_clone.request_repaint();
                                                }
                                            }
                                        }
                                    }
                                    // Atomic handoff: pop same-generation follow-up or remove entry under one lock.
                                    let next_req = {
                                        let mut map = inflight_map_clone
                                            .lock()
                                            .unwrap_or_else(|e| e.into_inner());
                                        let same_gen = crate::account_manager::account_epoch()
                                            == poll_epoch
                                            && wipe_gen_clone
                                                .load(std::sync::atomic::Ordering::SeqCst)
                                                == admission_wipe_gen;
                                        let followup = if same_gen {
                                            map.get_mut(&inflight_key)
                                                .filter(|e| e.owner_id == owner_id)
                                                .and_then(|entry| {
                                                    if performed_open_refresh {
                                                        entry.followup_refresh = None;
                                                    }
                                                    entry
                                                        .followup_explicit
                                                        .take()
                                                        .or_else(|| entry.followup_refresh.take())
                                                })
                                        } else {
                                            None
                                        };
                                        if followup.is_none()
                                            && map
                                                .get(&inflight_key)
                                                .is_some_and(|e| e.owner_id == owner_id)
                                        {
                                            map.remove(&inflight_key);
                                        }
                                        followup
                                    };
                                    match next_req {
                                        Some(mut req) => {
                                            req.have = req.have.max(delivered_count);
                                            current_req = req;
                                        }
                                        None => break,
                                    }
                                }
                            });
                        }
                        WorkerCmd::SendMessage {
                            origin,
                            client_id,
                            to_id,
                            text,
                            is_group,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            let client_id = client_id.unwrap_or_else(crate::chat::next_client_message_id);
                            let gen = POLL_STATE.current();
                            let recording = begin_outbox(&origin, client_id, &to_id, is_group, &text);
                            let lane = crate::send_queue::LaneKey::new(&origin, &to_id);
                            crate::send_queue::lanes().submit(lane, Box::pin(async move {
                                let entry = match recording.await {
                                    Ok(Ok(entry)) => entry,
                                    _ => {
                                        crate::logger::log_error("worker::outbox", "send not recorded in the outbox; not sent");
                                        let _ = gui_tx_clone.send(GuiEvent::SendFailed {
                                            origin: origin.clone(),
                                            client_message_id: client_id.to_string(),
                                            delivery: crate::message_model::DeliveryState::Failed,
                                            thread_id: to_id,
                                            text,
                                            error: OUTBOX_RECORD_FAILED_TEXT.into(),
                                        });
                                        ctx_clone.request_repaint();
                                        return;
                                    }
                                };
                                let Some(s) = session_for_send(&session_clone, &origin, &gen).await else {
                                    finish_outbox(&origin, entry, Some(crate::message_model::DeliveryState::Failed)).await;
                                    let _ = gui_tx_clone.send(stale_send_failure(&origin, client_id, &to_id, &text));
                                    ctx_clone.request_repaint();
                                    return;
                                };
                                if let Some(found_url) = crate::chat::extract_first_url(&text) {
                                    let meta = match crate::chat::composed_link_metadata(&origin.uin, &found_url) {
                                        Some(meta) => meta,
                                        None => tokio::time::timeout(
                                            LINK_PREVIEW_SEND_BUDGET,
                                            crate::chat::parse_link_metadata(&s, &found_url),
                                        )
                                        .await
                                        .ok()
                                        .and_then(Result::ok)
                                        .unwrap_or_else(|| crate::chat::LinkMetadata {
                                            url: found_url.clone(),
                                            title: found_url.clone(),
                                            desc: String::new(),
                                            thumb: String::new(),
                                            src: "Liên kết".into(),
                                        }),
                                    };
                                    let _ =
                                        gui_tx_clone.send(GuiEvent::LinkPreviewReady { origin: origin.clone(), meta: meta.clone() });
                                    let Some(s) = session_for_send(&session_clone, &origin, &gen).await else {
                                        finish_outbox(&origin, entry, Some(crate::message_model::DeliveryState::Failed)).await;
                                        let _ = gui_tx_clone.send(stale_send_failure(&origin, client_id, &to_id, &text));
                                        ctx_clone.request_repaint();
                                        return;
                                    };
                                    let may_fall_back = || async {
                                        session_for_send(&session_clone, &origin, &gen).await.is_some()
                                    };
                                    match crate::chat::send_link_message_guarded(
                                        &s, &to_id, &text, &meta, is_group, client_id, may_fall_back)
                                    .await
                                    {
                                        Ok(resp) => {
                                            finish_outbox(&origin, entry, None).await;
                                            let msg_id = extract_msg_id(&resp);
                                            let now = crate::ui::clock();
                                            let final_id = if msg_id.is_empty() {
                                                format!("out_{client_id}")
                                            } else {
                                                msg_id
                                            };
                                            let msg = ChatMessage {
                                                id: final_id,
                                                client_message_id: client_id.to_string(),
                                                sender: "Tôi".into(),
                                                text,
                                                time: now,
                                                is_outgoing: true,
                                                ts: (crate::login::unix_now() * 1000),
                                                delivery: crate::message_model::DeliveryState::ServerAccepted,
                                                link_url: Some(meta.url),
                                                link_title: if meta.title.is_empty() {
                                                    None
                                                } else {
                                                    Some(meta.title)
                                                },
                                                link_desc: if meta.desc.is_empty() {
                                                    None
                                                } else {
                                                    Some(meta.desc)
                                                },
                                                link_thumb: if meta.thumb.is_empty() {
                                                    None
                                                } else {
                                                    Some(meta.thumb)
                                                },
                                                link_src: if meta.src.is_empty() {
                                                    None
                                                } else {
                                                    Some(meta.src)
                                                },
                                                ..Default::default()
                                            };
                                            let _ = gui_tx_clone.send(GuiEvent::AttachmentSent {
                                                origin: origin.clone(),
                                                thread_id: to_id,
                                                msg,
                                            });
                                            ctx_clone.request_repaint();
                                            return;
                                        }
                                        Err(e) => {
                                            let err_s = e.to_string();
                                            crate::logger::log_error("gui::send_link", &err_s);
                                            let delivery = crate::outgoing::failure_state(&e);
                                            finish_outbox(&origin, entry, Some(delivery)).await;
                                            let _ = gui_tx_clone.send(GuiEvent::SendFailed {
                                                origin: origin.clone(),
                                                client_message_id: client_id.to_string(),
                                                delivery,
                                                thread_id: to_id,
                                                text,
                                                error: err_s,
                                            });
                                            ctx_clone.request_repaint();
                                            return;
                                        }
                                    }
                                }

                                let res = if is_group {
                                    crate::chat::send_group_message_with_client_id(&s, &to_id, &text, client_id).await
                                } else {
                                    crate::chat::send_message_with_client_id(&s, &to_id, &text, client_id).await
                                };
                                match res {
                                    Ok(resp) => {
                                        finish_outbox(&origin, entry, None).await;
                                        let msg_id = extract_msg_id(&resp);
                                        let _ = gui_tx_clone.send(GuiEvent::MessageSent {
                                            origin: origin.clone(),
                                            client_message_id: client_id.to_string(),
                                            thread_id: to_id,
                                            text,
                                            msg_id,
                                        });
                                        ctx_clone.request_repaint();
                                    }
                                    Err(e) => {
                                        let err_s = e.to_string();
                                        crate::logger::log_error("gui::send_message", &err_s);
                                        let delivery = crate::outgoing::failure_state(&e);
                                        finish_outbox(&origin, entry, Some(delivery)).await;
                                        let _ = gui_tx_clone.send(GuiEvent::SendFailed {
                                            origin: origin.clone(),
                                            client_message_id: client_id.to_string(),
                                            delivery,
                                            thread_id: to_id,
                                            text,
                                            error: err_s.clone(),
                                        });
                                        if crate::session::SessionStatus::from_error(&e)
                                            == crate::session::SessionStatus::Expired
                                            && !QR_LOGIN_ACTIVE.load(std::sync::atomic::Ordering::SeqCst)
                                            && expire_if_current_gen(&session_clone, &origin, &gen).await
                                            {
                                                let _ = gui_tx_clone.send(GuiEvent::SessionExpired {
                                                    origin: origin.clone(),
                                                    reason: "Không thể gửi vì phiên zpw_sek đã hết hạn".into(),
                                                });
                                                if let Some(tx) = WORKER_TX.get() {
                                                    let _ = tx.send(WorkerCmd::ReloginAfterExpiry { origin: origin.clone() });
                                                }
                                            }
                                        ctx_clone.request_repaint();
                                    }
                                }
                            }));
                        }
                        WorkerCmd::ReconcileOutbox { origin } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let db_path = crate::store::db_path_for_account(&origin.uin);
                                let uin = origin.uin.clone();
                                let found = tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<crate::outbox::Unresolved>> {
                                    let store = crate::store::MessageStore::open(&db_path)?;
                                    crate::outbox::reconcile(&store.conn, &uin)
                                })
                                .await;
                                let rows = match found {
                                    Ok(Ok(rows)) => rows,
                                    _ => {
                                        crate::logger::log_error("worker::outbox", "could not reconcile the outbox");
                                        return;
                                    }
                                };
                                if rows.is_empty() {
                                    return;
                                }
                                {
                                    let s = session_clone.lock().await;
                                    if stale_origin(&s, &origin, "outbox report") {
                                        return;
                                    }
                                }
                                for row in rows {
                                    let _ = gui_tx_clone.send(outbox_report(&origin, row));
                                }
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::SendAutoReply { origin, turn, to_id, text, is_group } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let Some(s) = session_for_turn(&session_clone, &origin, &turn, "auto-reply send").await else {
                                    return;
                                };
                                let client_id = crate::chat::next_client_message_id();
                                let res = if is_group {
                                    crate::chat::send_group_message_with_client_id(&s, &to_id, &text, client_id).await
                                } else {
                                    crate::chat::send_message_with_client_id(&s, &to_id, &text, client_id).await
                                };
                                match res {
                                    Ok(resp) if resp_error_code(&resp).is_none() => {
                                        let _ = gui_tx_clone.send(GuiEvent::MessageSent {
                                            origin: origin.clone(),
                                            client_message_id: client_id.to_string(),
                                            thread_id: to_id,
                                            text,
                                            msg_id: extract_msg_id(&resp),
                                        });
                                        ctx_clone.request_repaint();
                                    }
                                    Ok(_) => crate::logger::log_error("gui::send_auto_reply", "server refused the auto-reply"),
                                    Err(e) => crate::logger::log_error("gui::send_auto_reply", &e.to_string()),
                                }
                            });
                        }
                        WorkerCmd::SendQuote {
                            origin,
                            client_id,
                            to_id,
                            text,
                            quoted,
                            is_group,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "quote send") {
                                    let _ = gui_tx_clone.send(stale_send_failure(&origin, client_id, &to_id, &text));
                                    ctx_clone.request_repaint();
                                    return;
                                }
                                match crate::chat::send_quote_message_with_client_id(
                                    &s, &to_id, &text, &quoted, is_group, client_id)
                                .await
                                {
                                    Ok(resp) => {
                                        let _ = gui_tx_clone.send(GuiEvent::QuoteSent {
                                            origin: origin.clone(),
                                            client_message_id: client_id.to_string(),
                                            thread_id: to_id,
                                            text,
                                            msg_id: extract_msg_id(&resp),
                                            quoted,
                                        });
                                    }
                                    Err(e) => {
                                        let err_s = e.to_string();
                                        crate::logger::log_error("gui::send_quote", &err_s);
                                        let _ = gui_tx_clone.send(GuiEvent::SendFailed {
                                            origin: origin.clone(),
                                            client_message_id: client_id.to_string(),
                                            delivery: crate::outgoing::failure_state(&e),
                                            thread_id: to_id,
                                            text,
                                            error: err_s,
                                        });
                                    }
                                }
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::Forward {
                            origin,
                            target_id,
                            target_is_group,
                            msg,
                            target_name,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "forward") {
                                    return;
                                }
                                let client_id = crate::chat::next_client_message_id();
                                let res = crate::chat::forward_message_with_client_id(
                                    &s,
                                    &target_id,
                                    target_is_group,
                                    &msg, client_id)
                                .await;
                                match res {
                                    Ok(resp) if resp_error_code(&resp).is_none() => {
                                        let msg_id = extract_msg_id(&resp);
                                        if let Some(sid) = msg.sticker_id.filter(|v| *v > 0) {
                                            let _ = gui_tx_clone.send(GuiEvent::StickerSent {
                                                origin: origin.clone(),
                                                client_message_id: client_id.to_string(),
                                                thread_id: target_id.clone(),
                                                msg_id,
                                                sticker_id: sid,
                                                cate_id: msg.sticker_cate_id.unwrap_or(0),
                                                sticker_type: msg.sticker_type.unwrap_or(7),
                                            });
                                        } else if msg.link_url.is_some() {
                                            let clean_text = if let Some(stripped) = msg.text.strip_prefix("[Đã thu hồi] ") {
                                                stripped
                                            } else {
                                                &msg.text
                                            };
                                            let out_msg = ChatMessage {
                                                id: if msg_id.is_empty() { format!("out_{client_id}") } else { msg_id },
                                                client_message_id: client_id.to_string(),
                                                sender: "Tôi".into(),
                                                text: clean_text.to_string(),
                                                time: crate::ui::clock(),
                                                is_outgoing: true,
                                                ts: (crate::login::unix_now() * 1000),
                                                delivery: crate::message_model::DeliveryState::ServerAccepted,
                                                link_url: msg.link_url.clone(),
                                                link_thumb: msg.link_thumb.clone(),
                                                link_src: msg.link_src.clone(),
                                                ..Default::default()
                                            };
                                            let _ = gui_tx_clone.send(GuiEvent::AttachmentSent {
                                                origin: origin.clone(),
                                                thread_id: target_id.clone(),
                                                msg: out_msg,
                                            });
                                        } else {
                                            let clean_text = if let Some(stripped) = msg.text.strip_prefix("[Đã thu hồi] ") {
                                                stripped
                                            } else {
                                                &msg.text
                                            };
                                            let _ = gui_tx_clone.send(GuiEvent::MessageSent {
                                                origin: origin.clone(),
                                                client_message_id: client_id.to_string(),
                                                thread_id: target_id.clone(),
                                                text: clean_text.to_string(),
                                                msg_id,
                                            });
                                        }
                                        let _ = gui_tx_clone.send(GuiEvent::ForwardFinished {
                                            origin: origin.clone(),
                                            target_name: target_name.clone(),
                                            error: None,
                                        });
                                    }
                                    Ok(resp) => {
                                        let err_s = format!(
                                            "server error {}",
                                            resp_error_code(&resp).unwrap_or(0)
                                        );
                                        crate::logger::log_error("gui::forward", &err_s);
                                        let _ = gui_tx_clone.send(GuiEvent::ForwardFinished {
                                            origin: origin.clone(),
                                            target_name,
                                            error: Some(err_s),
                                        });
                                    }
                                    Err(e) => {
                                        let err_s = e.to_string();
                                        crate::logger::log_error("gui::forward", &err_s);
                                        let _ = gui_tx_clone.send(GuiEvent::ForwardFinished {
                                            origin: origin.clone(),
                                            target_name,
                                            error: Some(err_s),
                                        });
                                    }
                                }
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::React {
                            origin,
                            to_id,
                            is_group,
                            msg,
                            reaction,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "reaction") {
                                    return;
                                }
                                let res = crate::chat::send_reaction(
                                    &s, &to_id, is_group, &msg, &reaction,
                                )
                                .await;
                                match res {
                                    Ok(resp) if resp_error_code(&resp).is_none() => {
                                        let _ = gui_tx_clone.send(GuiEvent::Reacted {
                                            origin: origin.clone(),
                                            thread_id: to_id,
                                            msg_id: msg.id.clone(),
                                            ts: msg.ts,
                                            reaction,
                                        });
                                    }
                                    Ok(resp) => {
                                        let err_s = format!(
                                            "server error {}",
                                            resp_error_code(&resp).unwrap_or(0)
                                        );
                                        crate::logger::log_error("gui::react", &err_s);
                                        let _ = gui_tx_clone.send(GuiEvent::SendProgress { origin: origin.clone(), text: format!(
                                            "Thả cảm xúc thất bại: {err_s}"
                                        ) });
                                    }
                                    Err(e) => {
                                        crate::logger::log_error("gui::react", &e.to_string());
                                        let _ = gui_tx_clone.send(GuiEvent::SendProgress { origin: origin.clone(), text: format!(
                                            "Thả cảm xúc thất bại: {e}"
                                        ) });
                                    }
                                }
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::DeleteForMe {
                            origin,
                            to_id,
                            is_group,
                            msg,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "delete for me") {
                                    return;
                                }
                                let is_restored = msg.is_restored();
                                let restored_without_server_id =
                                    is_restored && msg.action_message_id().is_err();
                                let local_only = if is_restored {
                                    restored_without_server_id
                                } else {
                                    msg.id.is_empty()
                                        || msg.id.starts_with("out_")
                                        || msg.id.starts_with("local_")
                                };
                                if restored_without_server_id && !session_matches_active(&s) {
                                    return;
                                }
                                let res: anyhow::Result<serde_json::Value> = if local_only {
                                    Ok(serde_json::json!({}))
                                } else {
                                    crate::chat::delete_message_for_me(&s, &to_id, is_group, &msg)
                                        .await
                                };
                                match res {
                                    Ok(resp) if resp_error_code(&resp).is_none() => {
                                        let uin = s.login.as_ref().map(|l| l.uin.as_str()).unwrap_or_default();
                                        let db_path = crate::store::db_path_for_account(uin);
                                        let (tid, mid, ts) =
                                            (to_id.clone(), msg.storage_message_id().to_owned(), msg.ts);
                                        let deleted = tokio::task::spawn_blocking(move || {
                                            anyhow::ensure!(
                                                !restored_without_server_id || !mid.trim().is_empty(),
                                                "Thiếu mã cục bộ của tin nhắn đã khôi phục"
                                            );
                                            let mut store = crate::store::MessageStore::open(&db_path)?;
                                            store.delete_message(&tid, &mid, ts)
                                        })
                                        .await;
                                        if session_matches_active(&s) {
                                            let event = if restored_without_server_id && !matches!(deleted, Ok(Ok(()))) {
                                                GuiEvent::SendProgress { origin: origin.clone(), text: "Không thể xóa tin nhắn đã khôi phục khỏi dữ liệu cục bộ".into() }
                                            } else {
                                                GuiEvent::MessageDeleted {
                                                    origin: origin.clone(),
                                                    thread_id: to_id,
                                                    msg_id: if restored_without_server_id || msg.id.is_empty() {
                                                        msg.storage_message_id().to_owned()
                                                    } else {
                                                        msg.id
                                                    },
                                                    ts: msg.ts,
                                                }
                                            };
                                            let _ = gui_tx_clone.send(event);
                                        }
                                    }
                                    Ok(resp) => {
                                        let err_s = format!(
                                            "server error {}",
                                            resp_error_code(&resp).unwrap_or(0)
                                        );
                                        crate::logger::log_error("gui::delete", &err_s);
                                        let _ = gui_tx_clone.send(GuiEvent::SendProgress { origin: origin.clone(), text: format!(
                                            "Xóa tin nhắn thất bại: {err_s}"
                                        ) });
                                    }
                                    Err(e) => {
                                        crate::logger::log_error("gui::delete", &e.to_string());
                                        let _ = gui_tx_clone.send(GuiEvent::SendProgress { origin: origin.clone(), text: format!(
                                            "Xóa tin nhắn thất bại: {e}"
                                        ) });
                                    }
                                }
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::RecallMessage {
                            origin,
                            to_id,
                            is_group,
                            msg,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "recall") {
                                    return;
                                }
                                let local_only = !msg.is_restored()
                                    && (msg.id.is_empty()
                                        || msg.id.starts_with("out_")
                                        || msg.id.starts_with("local_"));
                                if local_only {
                                    let _ = gui_tx_clone.send(GuiEvent::SendProgress { origin: origin.clone(), text: 
                                        "Không thể thu hồi: tin nhắn chưa có mã máy chủ, vui lòng thử lại sau vài giây"
                                            .into(),
                                     });
                                    ctx_clone.request_repaint();
                                    return;
                                }
                                match crate::chat::recall_message(&s, &to_id, is_group, &msg).await
                                {
                                    Ok(resp) if resp_error_code(&resp).is_none() => {
                                        if !apply_recalled(&origin, &s, &to_id, &msg, &gui_tx_clone).await {
                                            return;
                                        }
                                    }
                                    Ok(resp) => {
                                        let err_s = format!(
                                            "server error {}",
                                            resp_error_code(&resp).unwrap_or(-1)
                                        );
                                        crate::logger::log_error("gui::recall", &err_s);
                                        let _ = gui_tx_clone.send(GuiEvent::SendProgress { origin: origin.clone(), text: format!(
                                            "Thu hồi thất bại trên máy chủ: {err_s}"
                                        ) });
                                    }
                                    Err(e) => {
                                        let err_s = e.to_string();
                                        crate::logger::log_error("gui::recall", &err_s);
                                        let _ = gui_tx_clone.send(GuiEvent::SendProgress { origin: origin.clone(), text: format!(
                                            "Thu hồi thất bại trên máy chủ: {err_s}"
                                        ) });
                                    }
                                }
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::EditMessageCommit {
                            origin,
                            to_id,
                            is_group,
                            old_msg,
                            new_text,
                        } => {
                            use crate::message_edit::{next_step, EditFailStage, EditStep, RecallResult};
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                let old_id = old_msg.id.clone();
                                let old_text = old_msg.text.clone();
                                let failed = |stage: EditFailStage, reason: String| GuiEvent::EditFailed {
                                    origin: origin.clone(),
                                    thread_id: to_id.clone(),
                                    old_msg_id: old_id.clone(),
                                    new_text: new_text.clone(),
                                    stage,
                                    reason,
                                };
                                if !crate::outgoing::can_edit(&old_msg) {
                                    let _ = gui_tx_clone.send(failed(
                                        EditFailStage::NotEditable,
                                        "message has no confirmed server id".into(),
                                    ));
                                    ctx_clone.request_repaint();
                                    return;
                                }
                                if stale_origin(&s, &origin, "edit recall") {
                                    let _ = gui_tx_clone.send(failed(EditFailStage::RecallFailed, "account changed".into()));
                                    ctx_clone.request_repaint();
                                    return;
                                }
                                let (recall, recall_reason) =
                                    match crate::chat::recall_message(&s, &to_id, is_group, &old_msg).await {
                                        Ok(resp) => match crate::message_edit::classify_recall(&resp) {
                                            RecallResult::Ok => (RecallResult::Ok, String::new()),
                                            RecallResult::ServerError(code) => {
                                                (RecallResult::ServerError(code), format!("server error {code}"))
                                            }
                                            other => (other, "unrecognised recall response".to_string()),
                                        },
                                        Err(e) => (RecallResult::Transport, e.to_string()),
                                    };
                                if next_step(recall) == EditStep::Stop {
                                    let _ = gui_tx_clone.send(failed(EditFailStage::RecallFailed, recall_reason));
                                    ctx_clone.request_repaint();
                                    return;
                                }
                                if stale_origin(&s, &origin, "edit resend") {
                                    apply_recalled(&origin, &s, &to_id, &old_msg, &gui_tx_clone).await;
                                    keep_unsent_as_draft(&origin, &to_id, &new_text).await;
                                    let _ = gui_tx_clone.send(failed(EditFailStage::ResendFailed, "account changed".into()));
                                    ctx_clone.request_repaint();
                                    return;
                                }
                                let client_id = crate::chat::next_client_message_id();
                                let res = if is_group {
                                    crate::chat::send_group_message_with_client_id(
                                        &s, &to_id, &new_text, client_id,
                                    )
                                    .await
                                } else {
                                    crate::chat::send_message_with_client_id(
                                        &s, &to_id, &new_text, client_id,
                                    )
                                    .await
                                };
                                let resend_error = match res {
                                    Ok(resp) => match crate::message_edit::classify_recall(&resp) {
                                        RecallResult::Ok => {
                                            let msg_id = extract_msg_id(&resp);
                                            let final_id = if msg_id.is_empty() {
                                                format!("out_{client_id}")
                                            } else {
                                                msg_id
                                            };
                                            let _ = gui_tx_clone.send(GuiEvent::MessageEdited {
                                                origin: origin.clone(),
                                                thread_id: to_id.clone(),
                                                old_msg_id: old_id.clone(),
                                                old_text,
                                                new_text: new_text.clone(),
                                                new_msg_id: final_id,
                                                new_ts: (crate::login::unix_now() * 1000),
                                            });
                                            None
                                        }
                                        RecallResult::ServerError(code) => Some(format!("server error {code}")),
                                        _ => Some("unrecognised send response".to_string()),
                                    },
                                    Err(e) => Some(e.to_string()),
                                };
                                if let Some(err_s) = resend_error {
                                    // The old message is gone on the server: show it as recalled first.
                                    apply_recalled(&origin, &s, &to_id, &old_msg, &gui_tx_clone).await;
                                    let _ = gui_tx_clone.send(failed(EditFailStage::ResendFailed, err_s));
                                }
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::SendSticker {
                            origin,
                            to_id,
                            sticker_id,
                            cate_id,
                            sticker_type,
                            is_group,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            if cate_id == AMI_FAT_CAT_CATE_ID {
                                if let Some((_lbl, png_bytes, gif_bytes)) =
                                    get_ami_fat_cat_gif(sticker_id)
                                {
                                    tokio::spawn(async move {
                                        let idx = sticker_id.saturating_sub(999000);
                                        let Some(gif_dir) =
                                            crate::account_manager::ensure_media_cache_dir_for(&origin.uin)
                                        else {
                                            crate::logger::log_sync(
                                                "ami sticker send skipped: request has no usable account folder",
                                            );
                                            return;
                                        };
                                        let gif_path =
                                            gif_dir.join(format!("ami_fat_cat_{idx:02}.gif"));
                                        if !gif_path.exists() {
                                            let _ = std::fs::write(&gif_path, gif_bytes);
                                        }
                                        let key = format!("stk_{cate_id}_{sticker_id}");
                                        if let Ok(dyn_img) = image::load_from_memory(png_bytes) {
                                            let rgba = dyn_img.to_rgba8();
                                            let size =
                                                [rgba.width() as usize, rgba.height() as usize];
                                            let pixels = rgba.as_flat_samples();
                                            let color_img =
                                                egui::ColorImage::from_rgba_unmultiplied(
                                                    size,
                                                    pixels.as_slice(),
                                                );
                                            let _ = gui_tx_clone
                                                .send(GuiEvent::StickerImageReady {
                                                    key,
                                                    image: color_img,
                                                });
                                        }
                                        let s = session_clone.lock().await.clone();
                                        if stale_origin(&s, &origin, "ami sticker send") {
                                            return;
                                        }
                                        let client_id = crate::chat::next_client_message_id();
                                        let ami_tag = format!("#ami_fat_cat_{idx:02}");
                                        match crate::chat::send_attachment(
                                            &s, &to_id, is_group, &gif_path, &ami_tag,
                                        )
                                        .await
                                        {
                                            Ok((_resp, cm)) => {
                                                let _ = gui_tx_clone.send(GuiEvent::StickerSent {
                                                    origin: origin.clone(),
                                                    client_message_id: cm.client_message_id,
                                                    thread_id: to_id,
                                                    msg_id: cm.id,
                                                    sticker_id,
                                                    cate_id,
                                                    sticker_type,
                                                });
                                            }
                                            Err(e) => {
                                                let err_s = e.to_string();
                                                crate::logger::log_error(
                                                    "gui::send_ami_sticker",
                                                    &err_s,
                                                );
                                                let _ = gui_tx_clone.send(GuiEvent::StickerSent {
                                                    origin: origin.clone(),
                                                    client_message_id: client_id.to_string(),
                                                    thread_id: to_id,
                                                    msg_id: format!("out_{client_id}"),
                                                    sticker_id,
                                                    cate_id,
                                                    sticker_type,
                                                });
                                            }
                                        }
                                        ctx_clone.request_repaint();
                                    });
                                    continue;
                                }
                            }
                            tokio::spawn(async move {
                                let (s, gen) = {
                                    let g = session_clone.lock().await;
                                    (g.clone(), POLL_STATE.current())
                                };
                                if stale_origin(&s, &origin, "sticker send") {
                                    return;
                                }
                                let client_id = crate::chat::next_client_message_id();
                                let res = crate::chat::send_sticker_with_client_id(
                                    &s,
                                    &to_id,
                                    sticker_id,
                                    cate_id,
                                    sticker_type,
                                    is_group, client_id)
                                .await;
                                match res {
                                    Ok(resp) => {
                                        let msg_id = resp
                                            .get("data")
                                            .and_then(|d| d.get("msgId"))
                                            .and_then(|v| match v {
                                                serde_json::Value::String(s) => Some(s.clone()),
                                                serde_json::Value::Number(n) => Some(n.to_string()),
                                                _ => None,
                                            })
                                            .unwrap_or_default();
                                        let _ = gui_tx_clone.send(GuiEvent::StickerSent {
                                            origin: origin.clone(),
                                            client_message_id: client_id.to_string(),
                                            thread_id: to_id,
                                            msg_id,
                                            sticker_id,
                                            cate_id,
                                            sticker_type,
                                        });
                                        ctx_clone.request_repaint();
                                    }
                                    Err(e) => {
                                        let err_s = e.to_string();
                                        crate::logger::log_error("gui::send_sticker", &err_s);
                                        let _ = gui_tx_clone.send(GuiEvent::SendFailed {
                                            origin: origin.clone(),
                                            client_message_id: String::new(),
                                            delivery: crate::message_model::DeliveryState::Failed,
                                            thread_id: to_id,
                                            text: String::new(),
                                            error: err_s.clone(),
                                        });
                                        if crate::session::SessionStatus::from_error(&e)
                                            == crate::session::SessionStatus::Expired
                                            && !QR_LOGIN_ACTIVE.load(std::sync::atomic::Ordering::SeqCst)
                                            && expire_if_current_gen(&session_clone, &origin, &gen).await
                                            {
                                                let _ = gui_tx_clone.send(GuiEvent::SessionExpired {
                                                    origin: origin.clone(),
                                                    reason: "Không thể gửi nhãn dán vì phiên zpw_sek đã hết hạn"
                                                            .into(),
                                                });
                                                if let Some(tx) = WORKER_TX.get() {
                                                    let _ = tx.send(WorkerCmd::ReloginAfterExpiry { origin: origin.clone() });
                                                }
                                            }
                                        ctx_clone.request_repaint();
                                    }
                                }
                            });
                        }
                        WorkerCmd::FetchZInstantCard {
                            msg_id,
                            url,
                            base_card,
                        } => {
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            let session_clone = session.clone();
                            tokio::spawn(async move {
                                let proxy = session_clone.lock().await.proxy_url.clone();
                                let fetched = if crate::chat::is_allowed_zinstant_url(&url) {
                                    fetch_and_parse_zinstant_card(&url, &base_card, proxy.as_deref()).await
                                } else {
                                    None
                                };
                                if let Some(card) = fetched {
                                    let uin = crate::account_manager::active_uin();
                                    let db_path = crate::store::db_path_for_account(&uin);
                                    let msg_id_db = msg_id.clone();
                                    let card_db = card.clone();
                                    let _ = tokio::task::spawn_blocking(move || {
                                        if let Ok(store) = crate::store::MessageStore::open(&db_path) {
                                            let _ = store.update_message_oa_card(&msg_id_db, &card_db);
                                        }
                                    })
                                    .await;
                                    let _ = gui_tx_clone.send(GuiEvent::ZInstantCardLoaded {
                                        msg_id,
                                        card,
                                    });
                                } else {
                                    let _ = gui_tx_clone.send(GuiEvent::StickerImageFailed {
                                        key: format!("zinst_{msg_id}"),
                                        permanent: false,
                                    });
                                }
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::FetchBackupImage { scope, key, media_id } => {
                            let tx = gui_tx.clone();
                            let ctx = egui_ctx.clone();
                            let admission = backup_image_sem.clone();
                            tokio::spawn(async move {
                                let result = if !scope.is_current() {
                                    Err(BackupImageError::Stale)
                                } else if let Ok(permit) = admission.acquire_owned().await {
                                    let task_scope = scope.clone();
                                    let max_dim = ctx.input(|i| i.max_texture_side)
                                        .min(target_decode_max_dim(&key) as usize) as u32;
                                    tokio::task::spawn_blocking(move || {
                                        if !task_scope.is_current() {
                                            return Err(BackupImageError::Stale);
                                        }
                                        let image = load_backup_image(&task_scope.account_id, &media_id, max_dim)?;
                                        Ok((image, permit))
                                    }).await.unwrap_or(Err(BackupImageError::Transient))
                                } else {
                                    Err(BackupImageError::Transient)
                                };
                                let _ = tx.send(GuiEvent::BackupImageFetched { scope, key, result });
                                ctx.request_repaint();
                            });
                        }
                        WorkerCmd::FetchStickerImage { scope, key, url } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            let decode_sem = media_decode_sem.clone();
                            let fetch_sem = media_fetch_sem.clone();
                            if key.starts_with("stk_99901_") {
                                if let Some(sid) = key
                                    .strip_prefix("stk_99901_")
                                    .and_then(|s| s.parse::<u64>().ok())
                                {
                                    if let Some((_lbl, png_bytes, _gif)) = get_ami_fat_cat_gif(sid)
                                    {
                                        if let Ok(dyn_img) = image::load_from_memory(png_bytes) {
                                            let rgba = dyn_img.to_rgba8();
                                            let size =
                                                [rgba.width() as usize, rgba.height() as usize];
                                            let pixels = rgba.as_flat_samples();
                                            let color_img =
                                                egui::ColorImage::from_rgba_unmultiplied(
                                                    size,
                                                    pixels.as_slice(),
                                                );
                                            let _ = gui_tx.send(GuiEvent::StickerImageReady {
                                                key,
                                                image: color_img,
                                            });
                                            egui_ctx.request_repaint();
                                        }
                                        continue;
                                    }
                                }
                            }
                            tokio::spawn(async move {
                                let cache_path = crate::account_manager::ensure_owner_image_cache_path(
                                    &scope.account_id,
                                    &key,
                                );

                                let (bytes_opt, from_network, permanent_fail, decode_hint) =
                                    if let Some(Ok(disk_bytes)) =
                                        cache_path.as_ref().map(std::fs::read)
                                    {
                                        (Some(disk_bytes), false, false, url.clone())
                                    } else if !url.starts_with("http://")
                                        && !url.starts_with("https://")
                                    {
                                        let file_path = url.strip_prefix("local://").unwrap_or(&url);
                                        (std::fs::read(file_path).ok(), false, false, url.clone())
                                    } else {
                                        let Ok(_fetch_permit) = fetch_sem.acquire_owned().await else {
                                            return;
                                        };
                                        let client = { session_clone.lock().await.clone().http };
                                        let fetch_url = crate::store::jxl_to_jpg_url(&url);
                                        let photo_preview = key.starts_with("thumb_");
                                        let log_response = |status: reqwest::StatusCode| {
                                            if photo_preview {
                                                crate::logger::log_sync(&format!(
                                                    "image preview request failed: HTTP {}",
                                                    status.as_u16()
                                                ));
                                            }
                                        };
                                        let mut permanent = false;
                                        let mut hint = fetch_url.clone();
                                        let mut body = match client
                                            .get(&fetch_url)
                                            .timeout(std::time::Duration::from_secs(12))
                                            .header("Accept", "image/avif,image/webp,image/apng,image/*,*/*;q=0.8")
                                            .header("Referer", "https://chat.zalo.me/")
                                            .send()
                                            .await
                                        {
                                            Ok(resp) if resp.status().is_success() => {
                                                resp.bytes().await.ok()
                                            }
                                            Ok(resp) => {
                                                log_response(resp.status());
                                                if matches!(resp.status().as_u16(), 403 | 404 | 410) {
                                                    permanent = true;
                                                }
                                                None
                                            }
                                            Err(err) => {
                                                if photo_preview {
                                                    crate::logger::log_sync(if err.is_timeout() {
                                                        "image preview request timed out"
                                                    } else {
                                                        "image preview request failed before HTTP response"
                                                    });
                                                }
                                                None
                                            }
                                        };
                                        if body.is_none() && fetch_url != url {
                                            hint = url.clone();
                                            body = match client
                                                .get(&url)
                                                .timeout(std::time::Duration::from_secs(12))
                                                .header("Accept", "image/avif,image/webp,image/apng,image/*,*/*;q=0.8")
                                                .header("Referer", "https://chat.zalo.me/")
                                                .send()
                                                .await
                                            {
                                                Ok(resp) if resp.status().is_success() => {
                                                    permanent = false;
                                                    resp.bytes().await.ok()
                                                }
                                                Ok(resp) => {
                                                    log_response(resp.status());
                                                    if !matches!(resp.status().as_u16(), 403 | 404 | 410) {
                                                        permanent = false;
                                                    }
                                                    None
                                                }
                                                Err(_) => {
                                                    permanent = false;
                                                    None
                                                }
                                            };
                                        }
                                        (body.map(|b| b.to_vec()), true, permanent, hint)
                                    };
                                let Some(bytes) = bytes_opt else {
                                    let _ = gui_tx_clone.send(GuiEvent::StickerImageFailed {
                                        key,
                                        permanent: permanent_fail,
                                    });
                                    ctx_clone.request_repaint();
                                    return;
                                };

                                let Ok(_decode_permit) = decode_sem.acquire_owned().await else {
                                    let _ = gui_tx_clone.send(GuiEvent::StickerImageFailed {
                                        key,
                                        permanent: false,
                                    });
                                    ctx_clone.request_repaint();
                                    return;
                                };
                                let fail_tx = gui_tx_clone.clone();
                                let fail_ctx = ctx_clone.clone();
                                let fail_key = key.clone();
                                let join_res = tokio::task::spawn_blocking(move || {
                                    let _permit_guard = _decode_permit;
                                    let is_svg = bytes.len() >= 5
                                        && (bytes.starts_with(b"<svg")
                                            || bytes.starts_with(b"<?xml")
                                            || bytes.windows(5).any(|w| w == b"<svg "));
                                    if is_svg {
                                        // SVG không decode được bằng image crate: fail vĩnh viễn,
                                        // không xoá cache, bubble hiển thị link fallback (#5508).
                                        let _ = gui_tx_clone.send(GuiEvent::StickerImageFailed {
                                            key,
                                            permanent: true,
                                        });
                                        ctx_clone.request_repaint();
                                        return;
                                    }
                                    let decoded = decode_image_with_fallback(&bytes, &decode_hint);
                                    let Some((mut dyn_img, transcoded_png)) = decoded else {
                                        if key.starts_with("thumb_") {
                                            crate::logger::log_sync("image preview decode failed");
                                        }
                                        if !from_network {
                                            // Corrupt cache entry: drop it so the next request refetches.
                                            if let Some(path) = &cache_path {
                                                let _ = std::fs::remove_file(path);
                                            }
                                        }
                                        let _ = gui_tx_clone.send(GuiEvent::StickerImageFailed {
                                            key,
                                            permanent: false,
                                        });
                                        ctx_clone.request_repaint();
                                        return;
                                    };
                                    if let (true, Some(path)) = (from_network, &cache_path) {
                                        let to_cache = transcoded_png.as_deref().unwrap_or(&bytes);
                                        let _ = std::fs::write(path, to_cache);
                                    }
                                    let max_dim = target_decode_max_dim(&key);
                                    if !key.starts_with("ava_")
                                        && (dyn_img.width() > max_dim || dyn_img.height() > max_dim)
                                    {
                                        dyn_img = dyn_img.thumbnail(max_dim, max_dim);
                                    }
                                    {
                                        let mut rgba = dyn_img.to_rgba8();
                                        // Apply smooth anti-aliased circular alpha mask for avatar textures (`ava_*`)
                                        if key.starts_with("ava_") {
                                            let side = rgba.width().min(rgba.height()).clamp(32, 160);
                                            let x0 = (rgba.width() - side) / 2;
                                            let y0 = (rgba.height() - side) / 2;
                                            let cropped = image::imageops::crop_imm(
                                                &rgba, x0, y0, side, side,
                                            )
                                            .to_image();
                                            rgba = if side > 128 {
                                                image::imageops::resize(
                                                    &cropped,
                                                    128,
                                                    128,
                                                    image::imageops::FilterType::Triangle,
                                                )
                                            } else {
                                                cropped
                                            };
                                            let w = rgba.width() as f32;
                                            let h = rgba.height() as f32;
                                            let cx = (w - 1.0) * 0.5;
                                            let cy = (h - 1.0) * 0.5;
                                            let r = w.min(h) * 0.5;
                                            for (x, y, px) in rgba.enumerate_pixels_mut() {
                                                let dx = x as f32 - cx;
                                                let dy = y as f32 - cy;
                                                let dist = (dx * dx + dy * dy).sqrt();
                                                if dist > r {
                                                    px[3] = 0;
                                                } else if dist > r - 1.4 {
                                                    let cov = ((r - dist) / 1.4).clamp(0.0, 1.0);
                                                    px[3] = (px[3] as f32 * cov) as u8;
                                                }
                                            }
                                        }
                                        let size =
                                            [rgba.width() as usize, rgba.height() as usize];
                                        let pixels = rgba.as_flat_samples();
                                        let color_img = egui::ColorImage::from_rgba_unmultiplied(
                                            size,
                                            pixels.as_slice(),
                                        );
                                        let _ = gui_tx_clone.send(GuiEvent::StickerImageReady {
                                            key,
                                            image: color_img,
                                        });
                                        ctx_clone.request_repaint();
                                    }
                                })
                                .await;
                                if join_res.is_err() {
                                    let _ = fail_tx.send(GuiEvent::StickerImageFailed {
                                        key: fail_key,
                                        permanent: false,
                                    });
                                    fail_ctx.request_repaint();
                                }
                            });
                        }
                        WorkerCmd::FetchMapPreview {
                            key,
                            lat,
                            lon,
                            zoom,
                            width,
                            height,
                        } => {
                            let client_opt = map_http_client.clone();
                            let sem = map_tile_sem.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let Some(client) = client_opt else {
                                    let _ = gui_tx_clone.send(GuiEvent::MapImageFailed {
                                        key,
                                        error: "Không thể khởi tạo kết nối bản đồ".to_string(),
                                    });
                                    ctx_clone.request_repaint();
                                    return;
                                };
                                let Ok(_permit) = sem.acquire_owned().await else {
                                    let _ = gui_tx_clone.send(GuiEvent::MapImageFailed {
                                        key,
                                        error: "Hàng đợi tải bản đồ đã đóng".to_string(),
                                    });
                                    ctx_clone.request_repaint();
                                    return;
                                };
                                let cache_dir =
                                    crate::storage_manager::cache_root().join("map_tiles");
                                match crate::location::fetch_and_stitch_map_preview(
                                    &client,
                                    crate::endpoints::OSM_TILE_BASE,
                                    crate::location::MapPreviewRequest {
                                        lat,
                                        lon,
                                        zoom,
                                        width,
                                        height,
                                    },
                                    Some(cache_dir.as_path()),
                                )
                                .await
                                {
                                    Ok(rgba) => {
                                        let size =
                                            [rgba.width() as usize, rgba.height() as usize];
                                        let pixels = rgba.as_flat_samples();
                                        let color_img = egui::ColorImage::from_rgba_unmultiplied(
                                            size,
                                            pixels.as_slice(),
                                        );
                                        let _ = gui_tx_clone.send(GuiEvent::MapImageReady {
                                            key,
                                            image: color_img,
                                        });
                                    }
                                    Err(err) => {
                                        let msg = match err {
                                            crate::media_resources::MediaError::Timeout => {
                                                "Hết thời gian tải bản đồ"
                                            }
                                            crate::media_resources::MediaError::Http(429) => {
                                                "Máy chủ bản đồ tạm giới hạn truy cập"
                                            }
                                            crate::media_resources::MediaError::Decoder => {
                                                "Dữ liệu ảnh bản đồ không hợp lệ"
                                            }
                                            _ => "Không thể tải bản đồ (ngoại tuyến)",
                                        };
                                        let _ = gui_tx_clone.send(GuiEvent::MapImageFailed {
                                            key,
                                            error: msg.to_string(),
                                        });
                                    }
                                }
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::FetchStickerStore => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                match crate::chat::fetch_sticker_store_packs(&s).await {
                                    Ok(packs) => {
                                        let _ = gui_tx_clone
                                            .send(GuiEvent::StickerStoreLoaded(packs));
                                    }
                                    Err(e) => {
                                        crate::logger::log_error(
                                            "gui::fetch_sticker_store",
                                            &e.to_string(),
                                        );
                                        let _ = gui_tx_clone
                                            .send(GuiEvent::StickerStoreLoaded(Vec::new()));
                                        let _ = gui_tx_clone.send(GuiEvent::StatusUpdate(format!(
                                            "Không tải được kho nhãn dán: {e}"
                                        )));
                                    }
                                }
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::FetchStickerPack { cate_id, name } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                match crate::chat::fetch_sticker_pack_items(&s, cate_id, &name)
                                    .await
                                {
                                    Ok(items) => {
                                        let _ = gui_tx_clone.send(
                                            GuiEvent::StickerPackItemsLoaded {
                                                cate_id,
                                                name,
                                                items,
                                            },
                                        );
                                    }
                                    Err(e) => {
                                        crate::logger::log_error(
                                            "gui::fetch_sticker_pack",
                                            &e.to_string(),
                                        );
                                        let _ = gui_tx_clone.send(GuiEvent::StatusUpdate(format!(
                                            "Không tải được bộ nhãn \"{name}\": {e}"
                                        )));
                                    }
                                }
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::SearchStickers { keyword } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                match crate::chat::search_stickers_by_keyword(&s, &keyword).await {
                                    Ok(items) => {
                                        let missing = preload_disk_sticker_thumbnails(
                                            &items,
                                            &gui_tx_clone,
                                            24,
                                            crate::chat::media_owner_uin(&s),
                                        );
                                        let _ = gui_tx_clone.send(GuiEvent::StickerSearchResults {
                                            keyword,
                                            items,
                                        });
                                        ctx_clone.request_repaint();
                                        prefetch_missing_sticker_thumbnails(
                                            &s.http,
                                            missing,
                                            &gui_tx_clone,
                                            &ctx_clone,
                                        )
                                        .await;
                                    }
                                    Err(e) => {
                                        crate::logger::log_error(
                                            "gui::search_stickers",
                                            &e.to_string(),
                                        );
                                        let _ = gui_tx_clone.send(GuiEvent::StickerSearchResults {
                                            keyword,
                                            items: Vec::new(),
                                        });
                                        ctx_clone.request_repaint();
                                    }
                                }
                            });
                        }
                        WorkerCmd::SuggestComposerStickers { keyword } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                let items = crate::chat::search_stickers_by_keyword(&s, &keyword)
                                    .await
                                    .unwrap_or_default();
                                let missing =
                                    preload_disk_sticker_thumbnails(
                                        &items,
                                        &gui_tx_clone,
                                        16,
                                        crate::chat::media_owner_uin(&s),
                                    );
                                let _ =
                                    gui_tx_clone.send(GuiEvent::ComposerStickerSuggestions {
                                        keyword,
                                        items,
                                    });
                                ctx_clone.request_repaint();
                                prefetch_missing_sticker_thumbnails(
                                    &s.http,
                                    missing,
                                    &gui_tx_clone,
                                    &ctx_clone,
                                )
                                .await;
                            });
                        }
                        WorkerCmd::ParseLinkPreview { origin, url } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "link preview") {
                                    return;
                                }
                                if let Ok(meta) = crate::chat::parse_link_metadata(&s, &url).await {
                                    crate::chat::remember_composed_link_metadata(&origin.uin, &meta);
                                    let _ = gui_tx_clone.send(GuiEvent::LinkPreviewReady { origin, meta });
                                    ctx_clone.request_repaint();
                                }
                            });
                        }
                        WorkerCmd::TranslateMessage {
                            thread_id,
                            msg_id,
                            text,
                            target_lang,
                            source_lang,
                            generation,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                let target_norm = target_lang.trim();
                                let target_norm = if target_norm.is_empty() { "vi" } else { target_norm };
                                let manual_src = {
                                    let m = source_lang.trim();
                                    if m.is_empty() || m.eq_ignore_ascii_case("auto") {
                                        None
                                    } else {
                                        Some(m.to_ascii_lowercase())
                                    }
                                };
                                // Tách 2 nhánh để tránh Box::leak lifetime: manual dùng
                                // String sở hữu riêng, auto dùng &'static từ heuristic.
                                let send_result = if let Some(m) = manual_src {
                                    if m.eq_ignore_ascii_case(target_norm) {
                                        let _ = gui_tx_clone.send(GuiEvent::StatusUpdate(
                                            "Tin nhắn đã đúng ngôn ngữ đích, không cần dịch".into(),
                                        ));
                                        ctx_clone.request_repaint();
                                        return;
                                    }
                                    crate::chat::translate_via_mymemory(&s.http, &text, &m, target_norm).await
                                } else {
                                    let Some(source) = crate::chat::translate_source_for_target(&text, target_norm)
                                    else {
                                        let _ = gui_tx_clone.send(GuiEvent::StatusUpdate(
                                            "Tin nhắn đã đúng ngôn ngữ đích (hoặc quá ngắn), không cần dịch".into(),
                                        ));
                                        ctx_clone.request_repaint();
                                        return;
                                    };
                                    if source.eq_ignore_ascii_case(target_norm) {
                                        let _ = gui_tx_clone.send(GuiEvent::StatusUpdate(
                                            "Tin nhắn đã đúng ngôn ngữ đích, không cần dịch".into(),
                                        ));
                                        ctx_clone.request_repaint();
                                        return;
                                    }
                                    crate::chat::translate_via_mymemory(&s.http, &text, source, target_norm).await
                                };
                                match send_result {
                                    Ok(translated) => {
                                        let _ = gui_tx_clone.send(GuiEvent::MessageTranslated {
                                            thread_id,
                                            msg_id,
                                            text: translated,
                                            generation,
                                        });
                                    }
                                    Err(e) => {
                                        let _ = gui_tx_clone.send(GuiEvent::StatusUpdate(format!(
                                            "⚠️ Lỗi dịch: {e}"
                                        )));
                                    }
                                }
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::NoteReminder { request, job } => {
                            if request.permit.is_cancelled() { continue; }
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let read_request = request.clone();
                                let read_job = job.clone();
                                let result = request.permit.run(move |_| {
                                    crate::store::MessageStore::open_for_backup_account(&read_request.account)
                                        .and_then(|store| read_job.execute(&store, &read_request, chrono::Utc::now().timestamp_millis()))
                                        .map_err(|_| "Chưa xử lý được nhắc ghi chú. Ứng dụng sẽ thử lại.".to_string())
                                }).await.unwrap_or_else(|| Err("Đã dừng xử lý nhắc ghi chú.".into()));
                                if request.permit.is_cancelled() { return; }
                                let _ = gui_tx_clone.send(GuiEvent::NoteReminder { request, job, result });
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::PersonalTask { request, job } => {
                            if request.permit.is_cancelled() { continue; }
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let read_request = request.clone();
                                let result = request.permit.run(move |_| {
                                    crate::store::MessageStore::open_for_backup_account(&read_request.account)
                                        .and_then(|store| job.execute(&store, &read_request, chrono::Utc::now().timestamp_millis()))
                                        .map_err(|error| format!("Chưa xử lý được công việc: {error}"))
                                }).await.unwrap_or_else(|| Err("Đã dừng xử lý công việc. Hãy tải lại.".into()));
                                if request.permit.is_cancelled() { return; }
                                let _ = gui_tx_clone.send(GuiEvent::PersonalTask { request, result });
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::NoteHistory { request, job } => {
                            if request.permit.is_cancelled() { continue; }
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let read_request = request.clone();
                                let result = request.permit.run(move |_| {
                                    crate::store::MessageStore::open_for_backup_account(&read_request.account)
                                        .and_then(|store| job.execute(&store, &read_request))
                                        .map_err(|_| "Chưa đọc được lịch sử tệp. Hãy tải lại danh sách hoặc đồng bộ rồi thử lại.".to_string())
                                }).await.unwrap_or_else(|| Err("Chưa đọc được lịch sử tệp. Hãy thử lại.".into()));
                                if request.permit.is_cancelled() { return; }
                                let _ = gui_tx_clone.send(GuiEvent::NoteHistory { request, result });
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::ResolveNoteFile { task, permit, account, nonce, relative } => {
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let owner = account.clone();
                                let path = relative.clone();
                                let Some(result) = permit.run(move |_| {
                                    crate::note_files::NoteFiles::new(&crate::account_manager::accounts_dir(), &owner)
                                        .and_then(|files| files.resolve(&path)).map_err(|_| "Không mở được bản sao tệp. Hãy kiểm tra tệp rồi thử lại.".to_owned())
                                }).await else { return; };
                                if permit.is_cancelled() { return; }
                                let _ = gui_tx_clone.send(GuiEvent::NoteFileResolved { task, permit, account, nonce, relative, result });
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::LoadNoteImage { task, permit, account, nonce, relative } => {
                            if permit.is_cancelled() { continue; }
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let owner = account.clone();
                                let path = relative.clone();
                                let Some(image) = permit.run(move |_| {
                                    crate::note_image::decode(&crate::account_manager::accounts_dir(), &owner, &path)
                                        .ok().map(|rgba| egui::ColorImage::from_rgba_unmultiplied(
                                            [rgba.width() as usize, rgba.height() as usize], rgba.as_raw()))
                                }).await else { return; };
                                if permit.is_cancelled() { return; }
                                let _ = gui_tx_clone.send(GuiEvent::NoteImageLoaded { task, permit, account, nonce, relative, image });
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::LoadNotePreviews { task, permit, account, nonce, paths } => {
                            if permit.is_cancelled() { continue; }
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let owner = account.clone();
                                let Some((images, failed)) = permit.run(move |permit| {
                                    permit.previews(paths, |relative| {
                                        crate::note_image::thumbnail(&crate::account_manager::accounts_dir(), &owner, relative)
                                            .map(|rgba| egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()))
                                    })
                                }).await else { return; };
                                if permit.is_cancelled() { return; }
                                let _ = gui_tx_clone.send(GuiEvent::NotePreviewsLoaded { task, permit, account, nonce, images, failed });
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::PickNoteAttachments { task, account, nonce, mode, paths, clipboard_image } => {
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::task::spawn_blocking(move || {
                                let temporary = if clipboard_image {
                                    super::read_clipboard_image_to_png(&account).map(|(path, _, _, _)| path)
                                } else { None };
                                let paths = if clipboard_image {
                                    temporary.iter().cloned().collect()
                                } else {
                                    paths.unwrap_or_else(|| super::attachments::pick_attachments(mode).unwrap_or_default())
                                };
                                if paths.is_empty() {
                                    let _ = gui_tx_clone.send(GuiEvent::NoteAttachmentsPicked { task, account, nonce, items: Vec::new(), errors: if clipboard_image { vec!["Chưa đọc được ảnh từ bộ nhớ tạm. Hãy sao chép ảnh và thử lại.".into()] } else { Vec::new() } });
                                    ctx_clone.request_repaint();
                                    return;
                                }
                                let mut items = Vec::new();
                                let mut errors = Vec::new();
                                let result = crate::note_files::NoteFiles::new(&crate::account_manager::accounts_dir(), &account);
                                match result {
                                    Ok(files) => {
                                        if paths.len() > super::attachments::MAX_PENDING_ATTACHMENTS {
                                            errors.push("Chỉ thêm tối đa 50 tệp mỗi lần chọn.".into());
                                        }
                                        for path in paths.into_iter().take(super::attachments::MAX_PENDING_ATTACHMENTS) {
                                            match files.copy_from(&path, super::attachments::is_image_path(&path)) {
                                                Ok(attachment) => {
                                                    let preview = match &attachment {
                                                        crate::personal_notes::NoteAttachment::LocalCopy { relative_path, is_image: true, .. } if items.len() < crate::note_image::MAX_PREVIEWS => crate::note_image::thumbnail(&crate::account_manager::accounts_dir(), &account, relative_path).ok().map(|rgba| egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw())),
                                                        _ => None,
                                                    };
                                                    items.push((attachment, preview));
                                                }
                                                Err(error) => errors.push(error.to_string()),
                                            }
                                        }
                                    }
                                    Err(error) => errors.push(error.to_string()),
                                }
                                if let Some(path) = temporary {
                                    if std::fs::remove_file(path).is_err() {
                                        errors.push("Đã xử lý ảnh nhưng chưa dọn được tệp tạm.".into());
                                    }
                                }
                                let _ = gui_tx_clone.send(GuiEvent::NoteAttachmentsPicked { task, account, nonce, items, errors });
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::PickAttachments { origin, mode } => {
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::task::spawn_blocking(move || {
                                let Some(paths) = super::attachments::pick_attachments(mode) else {
                                    return;
                                };
                                let batch = super::attachments::prepare_batch(paths);
                                let _ = gui_tx_clone.send(GuiEvent::AttachmentsPrepared { origin: origin.clone(), batch });
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::PrepareAttachments { origin, paths } => {
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::task::spawn_blocking(move || {
                                let batch = super::attachments::prepare_batch(paths);
                                let _ = gui_tx_clone.send(GuiEvent::AttachmentsPrepared { origin: origin.clone(), batch });
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::SendAttachments {
                            origin,
                            to_id,
                            is_group,
                            paths,
                            caption,
                            original_hd,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let paths = super::attachments::album_send_order(paths);
                                let total = paths.len();
                                // Two or more still photos go out as one album; GIFs, videos
                                // and files are sent standalone (same split as Zalo Web).
                                let album_slots = super::attachments::plan_album_slots(&paths);
                                // Only photo sends carry a description; for a queue without
                                // photos the caption goes out as its own text message.
                                let caption_idx = paths.iter().position(|p| {
                                    super::attachments::is_image_path(p)
                                        || super::attachments::is_video_path(p)
                                });
                                let album_id = std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .map(|d| d.as_millis())
                                    .unwrap_or(0)
                                    .to_string();
                                // Sequential on purpose: concurrent uploads reorder the
                                // resulting messages in the conversation.
                                let mut stopped = false;
                                for (idx, path) in paths.into_iter().enumerate() {
                                    let fname = path
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or("tập tin")
                                        .to_string();
                                    let progress = if total > 1 {
                                        format!(" ({}/{total})", idx + 1)
                                    } else {
                                        String::new()
                                    };
                                    let item_caption =
                                        if Some(idx) == caption_idx { caption.as_str() } else { "" };
                                    let s = session_clone.lock().await.clone();
                                    if stale_origin(&s, &origin, "attachment send") {
                                        stopped = true;
                                        break;
                                    }
                                    let _ = gui_tx_clone.send(GuiEvent::SendProgress {
                                        origin: origin.clone(),
                                        text: format!("⏳ Đang tải lên và gửi '{fname}'{progress}…"),
                                    });
                                    ctx_clone.request_repaint();
                                    let layout = album_slots[idx].map(|(slot, of)| {
                                        crate::chat::MediaGroupLayout::new(album_id.clone(), slot, of)
                                    });
                                    match crate::chat::send_attachment_in_layout(
                                        &s,
                                        &to_id,
                                        is_group,
                                        &path,
                                        item_caption,
                                        original_hd,
                                        layout.as_ref(),
                                    )
                                    .await
                                    {
                                        Ok((_resp, cm)) => {
                                            let _ = gui_tx_clone.send(GuiEvent::AttachmentSent {
                                                origin: origin.clone(),
                                                thread_id: to_id.clone(),
                                                msg: cm,
                                            });
                                        }
                                        Err(e) => {
                                            let err_s = e.to_string();
                                            crate::logger::log_error("gui::send_attachment", &err_s);
                                            let _ = gui_tx_clone.send(GuiEvent::SendFailed {
                                                origin: origin.clone(),
                                                client_message_id: String::new(),
                                                delivery: crate::message_model::DeliveryState::Failed,
                                                thread_id: to_id.clone(),
                                                text: item_caption.to_string(),
                                                error: format!("Lỗi gửi '{fname}': {err_s}"),
                                            });
                                        }
                                    }
                                    ctx_clone.request_repaint();
                                }
                                if !stopped && caption_idx.is_none() && !caption.trim().is_empty() {
                                    let s = session_clone.lock().await.clone();
                                    if stale_origin(&s, &origin, "attachment caption") {
                                        return;
                                    }
                                    let client_id = crate::chat::next_client_message_id();
                                    let res = if is_group {
                                        crate::chat::send_group_message_with_client_id(
                                            &s, &to_id, &caption, client_id,
                                        )
                                        .await
                                    } else {
                                        crate::chat::send_message_with_client_id(
                                            &s, &to_id, &caption, client_id,
                                        )
                                        .await
                                    };
                                    match res {
                                        Ok(resp) => {
                                            let _ = gui_tx_clone.send(GuiEvent::MessageSent {
                                                origin: origin.clone(),
                                                client_message_id: client_id.to_string(),
                                                thread_id: to_id,
                                                text: caption,
                                                msg_id: extract_msg_id(&resp),
                                            });
                                        }
                                        Err(e) => {
                                            let err_s = e.to_string();
                                            crate::logger::log_error("gui::send_caption", &err_s);
                                            let _ = gui_tx_clone.send(GuiEvent::SendFailed {
                                                origin: origin.clone(),
                                                client_message_id: String::new(),
                                                delivery: crate::message_model::DeliveryState::Failed,
                                                thread_id: to_id,
                                                text: caption,
                                                error: err_s,
                                            });
                                        }
                                    }
                                    ctx_clone.request_repaint();
                                }
                            });
                        }
                        WorkerCmd::TriggerScreenshot { origin } => {
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::task::spawn_blocking(move || {
                                capture_screen_interactive(origin, gui_tx_clone, ctx_clone);
                            });
                        }
                        WorkerCmd::SendVoice {
                            origin,
                            to_id,
                            is_group,
                            voice_path,
                            voice_dir,
                            mime,
                            duration_secs,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                // Dọn file + dir tạm đúng cả khi gửi xong lẫn khi lỗi:
                                // không để lại bản ghi âm riêng tư trong thư mục chia sẻ.
                                let cleanup = || {
                                    let _ = std::fs::remove_file(&voice_path);
                                    if let Some(d) = voice_dir.as_ref() {
                                        let _ = std::fs::remove_dir(d);
                                    }
                                };
                                // send_voice_message tự đọc file voice + trả (resp, ChatMessage).
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "voice send") {
                                    cleanup();
                                    return;
                                }
                                let _ = gui_tx_clone.send(GuiEvent::SendProgress {
                                    origin: origin.clone(),
                                    text: "⏳ Đang tải lên và gửi tin nhắn thoại…".into(),
                                });
                                ctx_clone.request_repaint();
                                let path_clone = voice_path.clone();
                                match crate::chat::send_voice_message(
                                    &s,
                                    &to_id,
                                    is_group,
                                    &path_clone,
                                    &mime,
                                    duration_secs,
                                )
                                .await
                                {
                                    Ok((_resp, cm)) => {
                                        let _ = gui_tx_clone.send(GuiEvent::AttachmentSent {
                                            origin: origin.clone(),
                                            thread_id: to_id,
                                            msg: cm,
                                        });
                                        cleanup();
                                    }
                                    Err(e) => {
                                        let err_s = e.to_string();
                                        crate::logger::log_error("gui::send_voice", &err_s);
                                        cleanup();
                                        let _ = gui_tx_clone.send(GuiEvent::SendFailed {
                                            origin: origin.clone(),
                                            client_message_id: String::new(),
                                            delivery: crate::message_model::DeliveryState::Failed,
                                            thread_id: to_id,
                                            text: String::new(),
                                            error: format!("Lỗi gửi thoại: {err_s}"),
                                        });
                                    }
                                }
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::StartCall { ref origin, .. }
                        | WorkerCmd::AnswerCall { ref origin, accept: true, .. }
                        | WorkerCmd::SetCallMediaState { ref origin, .. }
                        | WorkerCmd::InviteGroupCallMembers { ref origin, .. }
                            if *origin != crate::account_manager::active_stamp() =>
                        {
                            crate::logger::log_error("worker::stale_account", "warning: dropped call command: account changed");
                        }
                        WorkerCmd::StartCall {
                            origin,
                            partner_id,
                            partner_name,
                            partner_avatar: _,
                            is_video,
                            is_group,
                        } => {
                            let kind_label = if is_video { "Gọi video" } else { "Gọi thoại" };
                            call_bridge.make_call(
                                origin,
                                live_link_generation(),
                                &partner_id,
                                &partner_name,
                                is_video,
                                is_group,
                            );
                            let status_msg = format!(
                                "📞 Đang khởi tạo {kind_label} trực tiếp (Pure-Rust) tới {partner_name} ({partner_id})…"
                            );
                            let _ = gui_tx.send(GuiEvent::StatusUpdate(status_msg));
                            egui_ctx.request_repaint();
                        }
                        WorkerCmd::AnswerCall {
                            origin,
                            call_id,
                            accept,
                            cam_start_off,
                        } => {
                            call_bridge.answer_call(origin, live_link_generation(), call_id, accept, cam_start_off);
                            egui_ctx.request_repaint();
                        }
                        WorkerCmd::SetCallMediaState {
                            origin,
                            is_on_mic,
                            is_on_cam,
                        } => {
                            call_bridge.set_media_state(origin, live_link_generation(), is_on_mic, is_on_cam);
                            egui_ctx.request_repaint();
                        }
                        WorkerCmd::InviteGroupCallMembers { origin, user_ids } => {
                            call_bridge.invite_group_members(origin, live_link_generation(), user_ids);
                            egui_ctx.request_repaint();
                        }
                        WorkerCmd::EndCall => {
                            call_bridge.end_call();
                            let _ = gui_tx.send(GuiEvent::CallStateChanged("free".into()));
                            let _ = gui_tx.send(GuiEvent::StatusUpdate(
                                "Đã kết thúc cuộc gọi".into(),
                            ));
                            egui_ctx.request_repaint();
                        }
                        WorkerCmd::CheckFriendStatus { origin, user_id } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "check friend status") {
                                    return;
                                }
                                if let Ok((status, is_oa)) =
                                    crate::chat::check_friendship_or_oa(&s, &user_id).await
                                {
                                    let online_opt = if is_oa {
                                        None
                                    } else {
                                        crate::chat::get_user_online_status(&s, &user_id).await.ok()
                                    };
                                    let _ = gui_tx_clone.send(GuiEvent::FriendStatusChecked {
                                        origin: origin.clone(),
                                        user_id,
                                        status,
                                        online: online_opt,
                                        is_oa,
                                    });
                                    ctx_clone.request_repaint();
                                }
                            });
                        }
                        WorkerCmd::AcceptFriend { origin, user_id, user_name } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "accept friend") {
                                    let _ = gui_tx_clone.send(GuiEvent::SendProgress {
                                        origin: origin.clone(),
                                        text: "Thao tác chưa được thực hiện vì tài khoản đã đổi.".into(),
                                    });
                                    return;
                                }
                                match crate::chat::accept_friend_request(&s, &user_id).await {
                                    Ok(_) => {
                                        let _ = gui_tx_clone.send(GuiEvent::FriendStatusChecked {
                                            origin: origin.clone(),
                                            user_id,
                                            status: crate::chat::FriendshipStatus::Friend,
                                            online: None,
                                            is_oa: false,
                                        });
                                        let _ = gui_tx_clone.send(GuiEvent::SendProgress { origin: origin.clone(), text: format!(
                                            "Đã đồng ý kết bạn với {user_name}!"
                                        ) });
                                    }
                                    Err(e) => {
                                        let _ = gui_tx_clone.send(GuiEvent::SendProgress { origin: origin.clone(), text: format!(
                                            "Không thể đồng ý kết bạn với {user_name}: {e}"
                                        ) });
                                    }
                                }
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::RejectFriend { origin, user_id, user_name } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "reject friend") {
                                    let _ = gui_tx_clone.send(GuiEvent::SendProgress {
                                        origin: origin.clone(),
                                        text: "Thao tác chưa được thực hiện vì tài khoản đã đổi.".into(),
                                    });
                                    return;
                                }
                                if crate::chat::reject_friend_request(&s, &user_id)
                                    .await
                                    .is_ok()
                                {
                                    let _ = gui_tx_clone.send(GuiEvent::FriendStatusChecked {
                                        origin: origin.clone(),
                                        user_id,
                                        status: crate::chat::FriendshipStatus::Stranger,
                                        online: None,
                                        is_oa: false,
                                    });
                                    let _ = gui_tx_clone.send(GuiEvent::SendProgress { origin: origin.clone(), text: format!(
                                        "Đã từ chối lời mời kết bạn của {user_name}."
                                    ) });
                                    ctx_clone.request_repaint();
                                }
                            });
                        }
                        WorkerCmd::UndoFriend { origin, user_id, user_name } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "undo friend") {
                                    let _ = gui_tx_clone.send(GuiEvent::SendProgress {
                                        origin: origin.clone(),
                                        text: "Thao tác chưa được thực hiện vì tài khoản đã đổi.".into(),
                                    });
                                    return;
                                }
                                if crate::chat::undo_friend_request(&s, &user_id).await.is_ok() {
                                    let _ = gui_tx_clone.send(GuiEvent::FriendStatusChecked {
                                        origin: origin.clone(),
                                        user_id,
                                        status: crate::chat::FriendshipStatus::Stranger,
                                        online: None,
                                        is_oa: false,
                                    });
                                    let _ = gui_tx_clone.send(GuiEvent::SendProgress { origin: origin.clone(), text: format!(
                                        "Đã hủy lời mời kết bạn tới {user_name}."
                                    ) });
                                    ctx_clone.request_repaint();
                                }
                            });
                        }
                        WorkerCmd::AddFriend { origin, user_id, user_name } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "add friend") {
                                    let _ = gui_tx_clone.send(GuiEvent::SendProgress {
                                        origin: origin.clone(),
                                        text: "Thao tác chưa được thực hiện vì tài khoản đã đổi.".into(),
                                    });
                                    return;
                                }
                                // Check if there is an incoming request we can accept directly
                                if crate::chat::accept_friend_request(&s, &user_id).await.is_ok() {
                                    let _ = gui_tx_clone.send(GuiEvent::FriendStatusChecked {
                                        origin: origin.clone(),
                                        user_id,
                                        status: crate::chat::FriendshipStatus::Friend,
                                        online: None,
                                        is_oa: false,
                                    });
                                    let _ = gui_tx_clone.send(GuiEvent::SendProgress { origin: origin.clone(), text: format!(
                                        "Đã đồng ý kết bạn với {user_name}! Bạn có thể gọi lại ngay."
                                    ) });
                                    ctx_clone.request_repaint();
                                    return;
                                }
                                match crate::chat::send_friend_request(
                                    &s,
                                    &user_id,
                                    "Xin chào, kết bạn với mình nhé!",
                                )
                                .await
                                {
                                    Ok(_) => {
                                        let _ = gui_tx_clone.send(GuiEvent::FriendStatusChecked {
                                            origin: origin.clone(),
                                            user_id: user_id.clone(),
                                            status: crate::chat::FriendshipStatus::OutgoingPending,
                                            online: None,
                                            is_oa: false,
                                        });
                                        let _ = gui_tx_clone.send(GuiEvent::SendProgress { origin: origin.clone(), text: format!(
                                            "Đã gửi lời mời kết bạn tới {user_name} ({user_id})."
                                        ) });
                                    }
                                    Err(e) => {
                                        let _ = gui_tx_clone.send(GuiEvent::SendProgress { origin: origin.clone(), text: format!(
                                            "Không thể gửi lời mời kết bạn tới {user_name}: {e}"
                                        ) });
                                    }
                                }
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::LookupPhone { phone } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                match crate::chat::find_user_by_phone(&s, &phone).await {
                                    Ok(profile) => {
                                        let _ = gui_tx_clone
                                            .send(GuiEvent::PhoneLookupSuccess(profile));
                                    }
                                    Err(e) => {
                                        crate::logger::log_error(
                                            "gui::lookup_phone",
                                            &e.to_string(),
                                        );
                                        let _ = gui_tx_clone
                                            .send(GuiEvent::PhoneLookupFailed(e.to_string()));
                                    }
                                }
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::LoginPassword { phone, pass } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            abort_pending_login_tasks(
                                &mut current_qr_task,
                                &mut current_password_task,
                            );
                            QR_LOGIN_ACTIVE.store(false, std::sync::atomic::Ordering::SeqCst);
                            let ticket = LOGIN_ATTEMPTS.begin();
                            current_password_task = Some(tokio::spawn(async move {
                                let _ = gui_tx_clone.send(GuiEvent::StatusUpdate(
                                    "Đang xác thực tài khoản…".into(),
                                ));
                                ctx_clone.request_repaint();
                                let mut s = session_clone.lock().await.clone();
                                match crate::login::login_by_password(&mut s, &phone, &pass, "VN")
                                    .await
                                {
                                    Ok(_) => {
                                        QR_LOGIN_ACTIVE.store(false, std::sync::atomic::Ordering::SeqCst);
                                        let cfg = match crate::login::get_login_info(&s).await {
                                            Ok(info) => crate::login::login_info_data(&info).cloned(),
                                            Err(_) => None,
                                        };
                                        let Some(cfg) = cfg else {
                                            report_login_info_missing(ticket, &gui_tx_clone, &ctx_clone);
                                            return;
                                        };
                                        crate::login::apply_login_config(&mut s, &cfg);
                                        s.apply_server_info(&cfg);
                                        // Labels the account when no profile name is known.
                                        if let Some(ref mut li) = s.login {
                                            li.phone = crate::session::display_phone(&phone);
                                        }
                                        let Some((uin, login_epoch, poll_gen)) =
                                            install_login(&session_clone, ticket, s.clone(), &gui_tx_clone, &ctx_clone).await
                                        else {
                                            return;
                                        };
                                        let _ = tokio::task::spawn_blocking({
                                            let uin = uin.clone();
                                            let gui_tx = gui_tx_clone.clone();
                                            move || prepare_account_storage(&uin, &gui_tx)
                                        })
                                        .await;

                                        let mut list: Vec<Thread> = Vec::new();
                                        if let Ok(friends) =
                                            crate::chat::get_friends(&s).await
                                        {
                                            for ft in friends {
                                                if let Some(ex) =
                                                    list.iter_mut().find(|t| t.id == ft.id)
                                                {
                                                    crate::chat::adopt_thread_name(
                                                        ex,
                                                        ft.name,
                                                        ft.presentation.contact_name,
                                                    );
                                                    if crate::chat::should_replace_avatar(
                                                        ex.avatar.as_deref(),
                                                        ft.avatar.as_deref(),
                                                    ) {
                                                        ex.avatar = ft.avatar;
                                                    }
                                                    ex.is_group =
                                                        ex.is_group || ft.is_group;
                                                } else {
                                                    list.push(ft);
                                                }
                                            }
                                        }
                                        if let Ok(groups) =
                                            crate::chat::get_groups(&s).await
                                        {
                                            for gt in groups {
                                                if let Some(ex) =
                                                    list.iter_mut().find(|t| t.id == gt.id)
                                                {
                                                    if !gt.name.is_empty() {
                                                        ex.name = gt.name;
                                                    }
                                                    if crate::chat::should_replace_avatar(
                                                        ex.avatar.as_deref(),
                                                        gt.avatar.as_deref(),
                                                    ) {
                                                        ex.avatar = gt.avatar;
                                                    }
                                                    ex.presentation.posting_restricted = gt.presentation.posting_restricted;
                                                    ex.is_group = true;
                                                } else {
                                                    list.push(gt);
                                                }
                                            }
                                        }
                                        let db_path = crate::store::db_path_for_account(&uin);
                                        crate::store::load_history_into_threads(
                                            &db_path,
                                            &mut list,
                                            crate::store::MessageStore::PRELOAD_MSGS,
                                        );
                                        if login_still_current(&session_clone, &poll_gen, &uin, login_epoch).await {
                                            let mut ps = poll_gen.lock().await;
                                            if crate::chat::poll_new_messages_without_saving(
                                                &s, &mut ps, &mut list,
                                            )
                                            .await
                                            .is_ok()
                                            {
                                                persist_poll_result_if_current(&poll_gen, &uin, login_epoch, &list);
                                            }
                                        }
                                        sync_mute_snapshot_for_session(
                                            &s,
                                            &mut list,
                                            &gui_tx_clone,
                                            Some(&poll_gen),
                                            login_epoch,
                                        )
                                        .await;
                                        spawn_archived_chat_sync_for_session(
                                            &s,
                                            &gui_tx_clone,
                                            &ctx_clone,
                                            Some(poll_gen.clone()),
                                            login_epoch,
                                        );
                                        let sync_snapshot = list.clone();
                                        if login_still_current(&session_clone, &poll_gen, &uin, login_epoch).await {
                                            let _ = gui_tx_clone
                                                .send(GuiEvent::ThreadsUpdated {
                                                    account: uin.clone(),
                                                    epoch: login_epoch,
                                                    threads: list,
                                                });
                                            ctx_clone.request_repaint();

                                            // Automatically sync Cloud/Group messages upon password login without spamming phone prompt (#73)
                                            if let Some(wtx) = WORKER_TX.get() {
                                                let _ = wtx.send(
                                                    WorkerCmd::SyncPhoneMessages {
                                                        origin: crate::account_manager::AccountStamp::new(uin.clone(), login_epoch),
                                                        threads: sync_snapshot,
                                                        send_phone_prompt: false,
                                                    },
                                                );
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        send_login_event(
                                            ticket,
                                            &gui_tx_clone,
                                            &ctx_clone,
                                            GuiEvent::LoginFailed(e.to_string()),
                                        );
                                    }
                                }
                            }));
                        }
                        WorkerCmd::CheckForUpdates { silent } => {
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let res = fetch_github_latest_release(receive_beta_updates()).await;
                                let _ = gui_tx_clone.send(GuiEvent::UpdateCheckFinished {
                                    result: res,
                                    silent,
                                });
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::DownloadAndApplyUpdate {
                            release_notes,
                            download_url,
                            asset_name,
                            target_version,
                            expected_sha256,
                        } => {
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let _ = gui_tx_clone.send(GuiEvent::UpdateDownloadStatus {
                                    downloading: true,
                                    message: format!(
                                        "Đang tải bản cập nhật v{target_version}…"
                                    ),
                                });
                                ctx_clone.request_repaint();
                                let cache_matches = release_notes.is_installed(&target_version);
                                let cached = tokio::task::spawn_blocking(move || {
                                    if !cache_matches { return Err(anyhow::anyhow!("Ghi chú không khớp phiên bản cần cài")); }
                                    release_notes.save_before_install(std::path::Path::new("."))
                                }).await;
                                if !cache_matches || !matches!(cached, Ok(Ok(()))) {
                                    let _ = gui_tx_clone.send(GuiEvent::UpdateDownloadStatus { downloading: false, message: "Chưa lưu được ghi chú phiên bản để xem ngoại tuyến. Hãy kiểm tra thư mục dữ liệu rồi thử cập nhật lại.".into() });
                                    ctx_clone.request_repaint();
                                    return;
                                }
                                match apply_github_release_update(
                                    &download_url,
                                    &asset_name,
                                    &target_version,
                                    expected_sha256.as_deref(),
                                    &gui_tx_clone,
                                    &ctx_clone,
                                )
                                .await
                                {
                                    Ok(restarting) => {
                                        if restarting {
                                            let _ = gui_tx_clone.send(
                                                GuiEvent::UpdateAppliedAndRestarting(target_version),
                                            );
                                        } else {
                                            let _ = gui_tx_clone.send(
                                                GuiEvent::UpdateDownloadStatus {
                                                    downloading: false,
                                                    message: format!(
                                                        "Đã tải và mở bộ cài đặt {asset_name} (v{target_version})"
                                                    ),
                                                },
                                            );
                                        }
                                    }
                                    Err(e) => {
                                        let _ = gui_tx_clone.send(GuiEvent::UpdateDownloadStatus {
                                            downloading: false,
                                            message: format!("Lỗi cập nhật: {e}"),
                                        });
                                    }
                                }
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::FetchSocialProfile { permit, target_uid } => {
                            if !permit.valid_for(
                                &crate::account_manager::active_uin(),
                                crate::account_manager::account_epoch(),
                            ) {
                                continue;
                            }

                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let _ = permit
                                    .run(async {
                                        let s = session_clone.lock().await.clone();
                                        if permit.is_cancelled()
                                            || !session_matches_active(&s)
                                            || permit.epoch != crate::account_manager::account_epoch()
                                        {
                                            return;
                                        }
                                        let res = s
                                            .get_friend_social_profile(&target_uid)
                                            .await
                                            .map_err(|e| e.to_string());
                                        if !permit.valid_for(
                                            &crate::account_manager::active_uin(),
                                            crate::account_manager::account_epoch(),
                                        ) {
                                            return;
                                        }
                                        let _ =
                                            gui_tx_clone.send(GuiEvent::SocialProfileLoaded(permit.clone(), res));
                                        ctx_clone.request_repaint();
                                    })
                                    .await;
                            });
                        }
                        WorkerCmd::FetchGroupMembers { group_id } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if let Ok((info_map, _)) = crate::chat::fetch_group_profiles(&s, std::slice::from_ref(&group_id)).await {
                                    if let Some(info) = info_map.get(&group_id) {
                                        let mut member_uids: Vec<String> = Vec::new();
                                        if let Some(arr) = info.get("memVerList").and_then(serde_json::Value::as_array) {
                                            for item in arr {
                                                if let Some(s_val) = item.as_str() {
                                                    let uid = s_val.split('_').next().unwrap_or("").trim();
                                                    if !uid.is_empty() && !member_uids.contains(&uid.to_string()) {
                                                        member_uids.push(uid.to_string());
                                                    }
                                                }
                                            }
                                        }
                                        let creator_id = crate::chat::pick_str(info, &["creatorId"]).unwrap_or_default();
                                        if !creator_id.is_empty() && !member_uids.contains(&creator_id) {
                                            member_uids.insert(0, creator_id.clone());
                                        }
                                        let mut admin_ids: Vec<String> = Vec::new();
                                        if let Some(admins) = info.get("adminIds").and_then(serde_json::Value::as_array) {
                                            for a in admins {
                                                if let Some(aid) = a.as_str() {
                                                    let aid_s = aid.to_string();
                                                    if !member_uids.contains(&aid_s) {
                                                        member_uids.push(aid_s.clone());
                                                    }
                                                    if !admin_ids.contains(&aid_s) {
                                                        admin_ids.push(aid_s);
                                                    }
                                                }
                                            }
                                        }
                                        let mut profiles = serde_json::Map::new();
                                        for chunk in member_uids.chunks(50) {
                                            if let Ok(mp) = crate::chat::get_mini_profiles(&s, chunk).await {
                                                for (k, v) in mp {
                                                    profiles.insert(k, v);
                                                }
                                            }
                                        }
                                        let mut members = Vec::new();
                                        for uid in &member_uids {
                                            let mut m_name = "Thành viên".to_string();
                                            let mut m_ava = None;
                                            if let Some(p) = profiles.get(uid) {
                                                if let Some(n) = crate::chat::pick_str(p, &["displayName", "zaloName", "name"]) {
                                                    if !n.is_empty() {
                                                        m_name = n;
                                                    }
                                                }
                                                if let Some(a) = crate::chat::pick_str(p, &["avatar", "avt"]) {
                                                    if !a.is_empty() && !a.ends_with("/default") {
                                                        m_ava = Some(a);
                                                    }
                                                }
                                            }
                                            let role = if uid == &creator_id {
                                                "creator".to_string()
                                            } else if admin_ids.contains(uid) {
                                                "admin".to_string()
                                            } else {
                                                "member".to_string()
                                            };
                                            members.push(crate::chat::SidebarMember {
                                                id: uid.clone(),
                                                name: m_name,
                                                avatar: m_ava,
                                                role,
                                            });
                                        }
                                        let _ = gui_tx_clone.send(GuiEvent::GroupMembersLoaded {
                                            group_id,
                                            members,
                                        });
                                        ctx_clone.request_repaint();
                                        return;
                                    }
                                }
                                let _ = gui_tx_clone.send(GuiEvent::GroupMembersLoaded {
                                    group_id,
                                    members: Vec::new(),
                                });
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::FetchMySocialAvatars {
                            permit,
                            page,
                            count,
                        } => {
                            if !permit.valid_for(
                                &crate::account_manager::active_uin(),
                                crate::account_manager::account_epoch(),
                            ) {
                                continue;
                            }

                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let _ = permit
                                    .run(async {
                                        let s = session_clone.lock().await.clone();
                                        if permit.is_cancelled()
                                            || !session_matches_active(&s)
                                            || permit.epoch != crate::account_manager::account_epoch()
                                        {
                                            return;
                                        }
                                        let res = s
                                            .get_my_social_avatar_list(page, count)
                                            .await
                                            .map_err(|e| e.to_string());
                                        if !permit.valid_for(
                                            &crate::account_manager::active_uin(),
                                            crate::account_manager::account_epoch(),
                                        ) {
                                            return;
                                        }
                                        let _ =
                                            gui_tx_clone.send(GuiEvent::SocialAvatarsLoaded(permit.clone(), res));
                                        ctx_clone.request_repaint();
                                    })
                                    .await;
                            });
                        }
                        WorkerCmd::FetchTimelineFeed {
                            permit,
                            friend_uids,
                            shared_media_by_uid,
                        } => {
                            if !permit.valid_for(
                                &crate::account_manager::active_uin(),
                                crate::account_manager::account_epoch(),
                            ) {
                                continue;
                            }

                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let _ = permit
                                    .run(async {
                                        let s = session_clone.lock().await.clone();
                                        if permit.is_cancelled()
                                            || !session_matches_active(&s)
                                            || permit.epoch != crate::account_manager::account_epoch()
                                        {
                                            return;
                                        }
                                        let res = s
                                            .fetch_timeline_feed(&friend_uids, &shared_media_by_uid, || {
                                                !permit.valid_for(
                                                    &crate::account_manager::active_uin(),
                                                    crate::account_manager::account_epoch(),
                                                )
                                            })
                                            .await
                                            .map_err(|e| e.to_string());
                                        if !permit.valid_for(
                                            &crate::account_manager::active_uin(),
                                            crate::account_manager::account_epoch(),
                                        ) {
                                            return;
                                        }
                                        let _ =
                                            gui_tx_clone.send(GuiEvent::SocialTimelineLoaded(permit.clone(), res));
                                        ctx_clone.request_repaint();
                                    })
                                    .await;
                            });
                        }
                        WorkerCmd::ConfirmSyncMsg { origin, sync_id, confirmed } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "confirm sync msg") {
                                    let _ = gui_tx_clone.send(GuiEvent::SendProgress {
                                        origin: origin.clone(),
                                        text: "Thao tác chưa được thực hiện vì tài khoản đã đổi.".into(),
                                    });
                                    return;
                                }
                                match crate::chat::confirm_sync_msg(&s, &sync_id, confirmed).await {
                                    Ok(val) => {
                                        let err_code = val
                                            .get("error_code")
                                            .and_then(serde_json::Value::as_i64)
                                            .unwrap_or(0);
                                        if err_code != 0 {
                                            let err_msg = val
                                                .get("error_message")
                                                .and_then(serde_json::Value::as_str)
                                                .unwrap_or("máy chủ từ chối xác nhận");
                                            crate::logger::log_sync(&format!(
                                                "confirm_sync_msg rejected: sync={sync_id} code={err_code} msg={err_msg}"
                                            ));
                                            if session_matches_active(&s) {
                                                let _ = gui_tx_clone.send(GuiEvent::SendProgress { origin: origin.clone(), text: 
                                                    format!(
                                                        "⚠️ Xác nhận đồng bộ bị từ chối (mã {err_code}): {err_msg}"
                                                    ),
                                                 });
                                                ctx_clone.request_repaint();
                                            }
                                        } else if session_matches_active(&s) {
                                            let note = if confirmed {
                                                "📲 Đã gửi xác nhận đồng bộ tin nhắn tới máy chủ Zalo…".to_string()
                                            } else {
                                                "Đã từ chối phiên đồng bộ tin nhắn".to_string()
                                            };
                                            let _ = gui_tx_clone.send(GuiEvent::SendProgress { origin: origin.clone(), text: note });
                                            ctx_clone.request_repaint();
                                        }
                                    }
                                    Err(err) => {
                                        crate::logger::log_sync(&format!(
                                            "confirm_sync_msg failed: sync={sync_id} err={err}"
                                        ));
                                        if session_matches_active(&s) {
                                            let _ = gui_tx_clone.send(GuiEvent::SendProgress { origin: origin.clone(), text: format!(
                                                "⚠️ Không thể gửi xác nhận đồng bộ: {err}"
                                            ) });
                                            ctx_clone.request_repaint();
                                        }
                                    }
                                }
                            });
                        }
                        WorkerCmd::ResendPhoneSyncRequest { origin, threads } => {
                            use std::sync::atomic::Ordering;
                            crate::history_sync::PHONE_SYNC_CANCEL.store(true, Ordering::SeqCst);
                            if let Some(active_sid) = crate::history_sync::active_v2_sync_id() {
                                let _ = crate::sync_state::SyncSessionRegistry::global()
                                    .remove_session(&active_sid);
                                crate::history_sync::remove_sync_v2_session(&active_sid);
                                crate::history_sync::set_active_v2_sync_id(None);
                                if crate::history_sync::mark_stale_sync_v2_disposed(&active_sid) {
                                    crate::socket::send_sync_ack_delete(
                                        &active_sid,
                                        crate::socket::SYNC_DISPOSE_OUTDATED,
                                    );
                                }
                            }
                            let wtx_opt = WORKER_TX.get().cloned();
                            let origin_uin = origin.uin;
                            let origin_epoch = origin.epoch;
                            tokio::spawn(async move {
                                for _ in 0..20 {
                                    if crate::account_manager::active_uin() != origin_uin
                                        || crate::account_manager::account_epoch() != origin_epoch
                                    {
                                        return;
                                    }
                                    if !crate::history_sync::PHONE_SYNC_RUNNING
                                        .load(Ordering::SeqCst)
                                    {
                                        break;
                                    }
                                    tokio::time::sleep(Duration::from_millis(150)).await;
                                }
                                if crate::account_manager::active_uin() != origin_uin
                                    || crate::account_manager::account_epoch() != origin_epoch
                                {
                                    return;
                                }
                                if let Some(wtx) = wtx_opt {
                                    let _ = wtx.send(WorkerCmd::SyncPhoneMessages {
                                        origin: crate::account_manager::AccountStamp::new(origin_uin.clone(), origin_epoch),
                                        threads,
                                        send_phone_prompt: true,
                                    });
                                }
                            });
                        }
                        WorkerCmd::SyncPhoneMessages {
                            origin,
                            mut threads,
                            send_phone_prompt,
                        } => {
                            use std::sync::atomic::Ordering;
                            let origin_epoch = origin.epoch;
                            let run_token = match crate::history_sync::try_begin_phone_sync(
                                origin_epoch,
                                send_phone_prompt,
                            ) {
                                crate::history_sync::BeginPhoneSyncOutcome::Started(token) => token,
                                crate::history_sync::BeginPhoneSyncOutcome::Busy { is_manual } => {
                                    if send_phone_prompt && !is_manual {
                                        crate::history_sync::PHONE_SYNC_CANCEL
                                            .store(true, Ordering::SeqCst);
                                        let origin_uin = origin.uin.clone();
                                        let _ = gui_tx.send(GuiEvent::PhoneSyncProgress {
                                            uin: origin_uin.clone(),
                                            progress: 0.04,
                                            status: "📲 Đang chuyển sang gửi yêu cầu đồng bộ tới điện thoại…"
                                                .into(),
                                        });
                                        egui_ctx.request_repaint();
                                        let wtx_opt = WORKER_TX.get().cloned();
                                        tokio::spawn(async move {
                                            for _ in 0..30 {
                                                if crate::account_manager::active_uin()
                                                    != origin_uin
                                                    || crate::account_manager::account_epoch()
                                                        != origin_epoch
                                                {
                                                    return;
                                                }
                                                if !crate::history_sync::PHONE_SYNC_RUNNING
                                                    .load(Ordering::SeqCst)
                                                {
                                                    break;
                                                }
                                                tokio::time::sleep(Duration::from_millis(100)).await;
                                            }
                                            if crate::account_manager::active_uin() != origin_uin
                                                || crate::account_manager::account_epoch()
                                                    != origin_epoch
                                            {
                                                return;
                                            }
                                            if let Some(wtx) = wtx_opt {
                                                let _ = wtx.send(WorkerCmd::SyncPhoneMessages {
                                                    origin: crate::account_manager::AccountStamp::new(origin_uin.clone(), origin_epoch),
                                                    threads,
                                                    send_phone_prompt: true,
                                                });
                                            }
                                        });
                                        continue;
                                    }
                                    let _ = gui_tx.send(GuiEvent::SendProgress { origin: origin.clone(), text: 
                                        "⚠️ Tiến trình đồng bộ tin nhắn đang chạy, vui lòng chờ trong giây lát…".into(),
                                     });
                                    egui_ctx.request_repaint();
                                    continue;
                                }
                                crate::history_sync::BeginPhoneSyncOutcome::StaleEpoch => {
                                    continue;
                                }
                                crate::history_sync::BeginPhoneSyncOutcome::Draining => {
                                    let _ = gui_tx.send(GuiEvent::SendProgress { origin: origin.clone(), text:
                                        "⚠️ Đang dừng lần đồng bộ của tài khoản trước, vui lòng thử lại sau giây lát…".into(),
                                    });
                                    egui_ctx.request_repaint();
                                    continue;
                                }
                            };
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                struct PhoneSyncRunGuard(
                                    Option<crate::history_sync::PhoneSyncRunToken>,
                                );
                                impl Drop for PhoneSyncRunGuard {
                                    fn drop(&mut self) {
                                        if let Some(token) = self.0.take() {
                                            crate::history_sync::finish_phone_sync(token);
                                        }
                                    }
                                }
                                let _run_guard = PhoneSyncRunGuard(Some(run_token));
                                let (s, gen) = {
                                    let g = session_clone.lock().await;
                                    (g.clone(), POLL_STATE.current())
                                };
                                if stale_origin(&s, &origin, "sync phone messages") {
                                    let _ = gui_tx_clone.send(GuiEvent::PhoneSyncFinished {
                                        uin: origin.uin.clone(),
                                        threads,
                                        protocol: crate::history_sync::PhoneSyncProtocol::CloudOnly,
                                        added: 0,
                                        phone_added: 0,
                                        cloud_added: 0,
                                        active_threads: 0,
                                        conversations_discovered: 0,
                                        cancelled: true,
                                        failure_reason: None,
                                        error: Some("Tài khoản đã đổi, chưa đồng bộ.".into()),
                                        phone_error: None,
                                        warnings: Vec::new(),
                                    });
                                    return;
                                }
                                let sync_uin = s
                                    .login
                                    .as_ref()
                                    .map(|l| l.uin.clone())
                                    .unwrap_or_default();
                                let s_prog = s.clone();
                                let sync_uin_prog = sync_uin.clone();
                                let gui_tx_prog = gui_tx_clone.clone();
                                let ctx_prog = ctx_clone.clone();
                                let res = crate::history_sync::sync_phone_messages_with_report(
                                    &s,
                                    &gen,
                                    &mut threads,
                                    send_phone_prompt,
                                    move |progress, status| {
                                        if session_matches_active(&s_prog)
                                            && crate::account_manager::account_epoch()
                                                == origin_epoch
                                        {
                                            let _ = gui_tx_prog.send(GuiEvent::PhoneSyncProgress {
                                                uin: sync_uin_prog.clone(),
                                                progress,
                                                status,
                                            });
                                            ctx_prog.request_repaint();
                                        }
                                    },
                                )
                                .await;
                                let cancelled = crate::history_sync::PHONE_SYNC_CANCEL
                                    .load(Ordering::Relaxed);
                                let phone_error = crate::history_sync::last_phone_sync_error();
                                if session_matches_active(&s)
                                    && crate::account_manager::account_epoch() == origin_epoch
                                {
                                    match res {
                                        Ok(report) => {
                                            let _ = gui_tx_clone.send(GuiEvent::PhoneSyncFinished {
                                                uin: sync_uin.clone(),
                                                threads,
                                                protocol: report.protocol,
                                                added: report.added,
                                                phone_added: report.phone_added,
                                                cloud_added: report.cloud_added,
                                                active_threads: report.active_threads,
                                                conversations_discovered: report
                                                    .conversations_discovered,
                                                cancelled,
                                                failure_reason: report.failure_reason,
                                                error: report.error,
                                                phone_error,
                                                warnings: report.warnings,
                                            });
                                        }
                                        Err(e) => {
                                            let _ = gui_tx_clone.send(GuiEvent::PhoneSyncFinished {
                                                uin: sync_uin,
                                                threads,
                                                protocol:
                                                    crate::history_sync::PhoneSyncProtocol::CloudOnly,
                                                added: 0,
                                                phone_added: 0,
                                                cloud_added: 0,
                                                active_threads: 0,
                                                conversations_discovered: 0,
                                                cancelled,
                                                failure_reason: None,
                                                error: Some(e.to_string()),
                                                phone_error,
                                                warnings: Vec::new(),
                                            });
                                        }
                                    }
                                    ctx_clone.request_repaint();
                                }
                            });
                        }
                        WorkerCmd::QueryAppliedProxy { reply } => {
                            let session_clone = session.clone();
                            tokio::spawn(async move {
                                let proxy = session_clone.lock().await.proxy_url.clone();
                                let _ = reply.try_send(proxy);
                            });
                        }
                        WorkerCmd::SetProxy { proxy_url } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let res = {
                                    let mut s = session_clone.lock().await;
                                    let before = s.proxy_url.clone();
                                    let r = s
                                        .set_proxy(Some(&proxy_url))
                                        .map_err(|e| e.to_string());
                                    if r.is_ok() {
                                        if s.proxy_url != before {
                                            crate::socket::revoke_active_owner();
                                        }
                                        let _ = s.save_to_file("session.json");
                                    }
                                    r
                                };
                                let _ = gui_tx_clone.send(GuiEvent::ProxyUpdated(res));
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::DownloadFile {
                            origin,
                            url,
                            file_name,
                            download_dir,
                            backup_scope,
                        } => {
                            if let Some(id) = url.strip_prefix("backup-media:").map(str::to_owned) {
                                let tx = gui_tx.clone();
                                let ctx = egui_ctx.clone();
                                tokio::task::spawn_blocking(move || {
                                    let result =
                                        crate::storage_manager::ensure_writable_download_dir(
                                            &download_dir,
                                        )
                                        .and_then(|dir| {
                                            save_backup_media(&backup_scope, &id, &file_name, &dir)
                                        });
                                    let _ = tx.send(GuiEvent::FileDownloaded(result));
                                    ctx.request_repaint();
                                });
                                continue;
                            }
                            let (ticket, mut cancel) =
                                DownloadTicket::start(origin.clone(), file_name.clone(), gui_tx.clone());
                            let session_clone = session.clone();
                            tokio::spawn(async move {
                                let res = match download_client_for(
                                    &session_clone,
                                    &ticket.origin,
                                    ticket.generation,
                                    &mut cancel,
                                )
                                .await
                                {
                                    Ok(client) => {
                                        download_attachment_with_original_name(
                                            client,
                                            &url,
                                            &file_name,
                                            &download_dir,
                                            cancel,
                                            ticket.reporter(),
                                        )
                                        .await
                                    }
                                    Err(e) => Err(e),
                                };
                                ticket.finish(res);
                            });
                        }
                        WorkerCmd::CancelDownload { id } => {
                            DOWNLOADS.cancel(id);
                        }
                        WorkerCmd::SaveMedia {
                            url,
                            file_name,
                            download_dir,
                            cached_path,
                            backup_scope,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                if let Some(src_path) = cached_path {
                                    let dl_dir = download_dir.clone();
                                    let fname = file_name.clone();
                                    let media_url = url.clone();
                                    let cached_copy = tokio::task::spawn_blocking(move || {
                                        if !src_path.is_file() {
                                            return Ok(None);
                                        }
                                        let content_type = src_path
                                            .extension()
                                            .and_then(|e| e.to_str())
                                            .map(|e| match e.to_ascii_lowercase().as_str() {
                                                "mp4" | "m4v" => "video/mp4",
                                                "mov" => "video/quicktime",
                                                "webm" => "video/webm",
                                                "jpg" | "jpeg" => "image/jpeg",
                                                "png" => "image/png",
                                                "webp" => "image/webp",
                                                "gif" => "image/gif",
                                                "bmp" => "image/bmp",
                                                "heic" => "image/heic",
                                                _ => "video/mp4",
                                            })
                                            .unwrap_or("video/mp4");
                                        let url_hint = if media_url.starts_with("http://")
                                            || media_url.starts_with("https://")
                                        {
                                            media_url.as_str()
                                        } else {
                                            ""
                                        };
                                        let clean_name =
                                            crate::storage_manager::sanitize_media_file_name(
                                                &fname,
                                                url_hint,
                                                content_type,
                                                crate::login::unix_now(),
                                            );
                                        crate::storage_manager::copy_file_to_user_download_dir(
                                            &src_path,
                                            &dl_dir,
                                            &clean_name,
                                        )
                                        .map(Some)
                                    })
                                    .await
                                    .map_err(|e| format!("Lỗi tác vụ lưu tập tin: {e}"))
                                    .and_then(|r| r);

                                    match cached_copy {
                                        Ok(Some(saved)) => {
                                            let _ = gui_tx_clone.send(GuiEvent::MediaSaved {
                                                url,
                                                result: Ok(saved),
                                            });
                                            ctx_clone.request_repaint();
                                            return;
                                        }
                                        Err(e) => {
                                            let _ = gui_tx_clone.send(GuiEvent::MediaSaved {
                                                url,
                                                result: Err(e),
                                            });
                                            ctx_clone.request_repaint();
                                            return;
                                        }
                                        Ok(None) => {
                                            if !(url.starts_with("http://")
                                                || url.starts_with("https://")
                                                || url.starts_with("backup-media:"))
                                            {
                                                let _ = gui_tx_clone.send(GuiEvent::MediaSaved {
                                                    url,
                                                    result: Err(
                                                        "Không tìm thấy tập tin video trong bộ nhớ đệm"
                                                            .to_string(),
                                                    ),
                                                });
                                                ctx_clone.request_repaint();
                                                return;
                                            }
                                        }
                                    }
                                }
                                if let Some(id) =
                                    url.strip_prefix("backup-media:").map(str::to_owned)
                                {
                                    let result = tokio::task::spawn_blocking(move || {
                                        crate::storage_manager::ensure_writable_download_dir(
                                            &download_dir,
                                        )
                                        .and_then(|dir| {
                                            save_backup_media(&backup_scope, &id, &file_name, &dir)
                                        })
                                    })
                                    .await
                                    .map_err(|e| format!("Lỗi tác vụ lưu tập tin: {e}"))
                                    .and_then(|r| r);
                                    let _ = gui_tx_clone.send(GuiEvent::MediaSaved { url, result });
                                    ctx_clone.request_repaint();
                                    return;
                                }
                                let client = session_clone.lock().await.http.clone();
                                let result = save_media_to_downloads(
                                    &client,
                                    &url,
                                    &file_name,
                                    &download_dir,
                                )
                                .await;
                                let _ = gui_tx_clone.send(GuiEvent::MediaSaved { url, result });
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::LoadPrintPreview {
                            request_id,
                            url,
                            fallback_url,
                            backup_scope,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let printers = tokio::task::spawn_blocking(
                                    crate::image_print::list_printers,
                                )
                                .await
                                .unwrap_or_default();
                                let client = session_clone.lock().await.http.clone();
                                let load_res = load_printable_image_payload(
                                    &client,
                                    &url,
                                    fallback_url.as_deref(),
                                    &backup_scope,
                                )
                                .await;
                                match load_res {
                                    Ok((image_bytes, image_dims, preview)) => {
                                        let _ = gui_tx_clone.send(GuiEvent::PrintImageReady {
                                            request_id,
                                            printers,
                                            image_bytes,
                                            image_dims,
                                            preview,
                                        });
                                    }
                                    Err(error) => {
                                        let _ = gui_tx_clone.send(GuiEvent::PrintImageFailed {
                                            request_id,
                                            printers,
                                            error,
                                        });
                                    }
                                }
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::ExecuteImagePrint {
                            request_id,
                            image_bytes,
                            doc_name,
                            options,
                        } => {
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let result = tokio::task::spawn_blocking(move || {
                                    crate::image_print::print_image_bytes(
                                        &image_bytes,
                                        &doc_name,
                                        &options,
                                    )
                                })
                                .await
                                .map_err(|e| format!("Lỗi tác vụ in ảnh: {e}"))
                                .and_then(|r| r);
                                let _ = gui_tx_clone.send(GuiEvent::ImagePrintFinished {
                                    request_id,
                                    result,
                                });
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::ExportPrintPagePng {
                            request_id,
                            image_bytes,
                            doc_name,
                            options,
                            download_dir,
                        } => {
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let result = tokio::task::spawn_blocking(move || {
                                    export_print_page_png_blocking(
                                        &image_bytes,
                                        &doc_name,
                                        &options,
                                        &download_dir,
                                    )
                                })
                                .await
                                .map_err(|e| format!("Lỗi tác vụ xuất trang in PNG: {e}"))
                                .and_then(|r| r);
                                let _ = gui_tx_clone.send(GuiEvent::PrintPageExported {
                                    request_id,
                                    result,
                                });
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::FetchDocPreview {
                            msg_id,
                            url,
                            file_name,
                        } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            tokio::spawn(async move {
                                let client = { session_clone.lock().await.clone().http };
                                let res = download_preview_bytes(&client, &url).await;
                                match res {
                                    Ok(bytes) => {
                                        let ext = crate::chat::attachment_file_extension(&file_name);
                                        let extracted = tokio::task::spawn_blocking(move || {
                                            let text_res =
                                                crate::doc_preview::extract_text(&bytes, &ext);
                                            let page_pngs = crate::doc_preview::render_visual_pages(
                                                &bytes,
                                                &ext,
                                                crate::doc_preview::MAX_PREVIEW_PAGES,
                                            );
                                            let thumb = page_pngs.first().and_then(|png| {
                                                let dyn_img = image::load_from_memory(png).ok()?;
                                                let small = if dyn_img.width() > 360 || dyn_img.height() > 480 {
                                                    dyn_img.thumbnail(360, 480)
                                                } else {
                                                    dyn_img
                                                };
                                                let rgba = small.to_rgba8();
                                                let size = [
                                                    rgba.width() as usize,
                                                    rgba.height() as usize,
                                                ];
                                                Some(egui::ColorImage::from_rgba_unmultiplied(
                                                    size,
                                                    rgba.as_flat_samples().as_slice(),
                                                ))
                                            });
                                            let pages_png: Vec<Box<[u8]>> = page_pngs
                                                .into_iter()
                                                .map(Vec::into_boxed_slice)
                                                .collect();
                                            match text_res {
                                                Ok(text) => Ok((text, thumb, pages_png)),
                                                Err(_) if !pages_png.is_empty() => {
                                                    Ok((String::new(), thumb, pages_png))
                                                }
                                                Err(e) => Err(e),
                                            }
                                        })
                                        .await
                                        .map_err(|e| format!("Lỗi tác vụ: {e}"))
                                        .and_then(|r| r);
                                        match extracted {
                                            Ok((text, thumb, pages_png)) => {
                                                let _ = gui_tx_clone.send(
                                                    GuiEvent::DocPreviewReady {
                                                        msg_id,
                                                        text,
                                                        thumb,
                                                        pages_png,
                                                    },
                                                );
                                            }
                                            Err(err) => {
                                                let _ = gui_tx_clone.send(
                                                    GuiEvent::DocPreviewFailed { msg_id, err },
                                                );
                                            }
                                        }
                                    }
                                    Err(err) => {
                                        let _ = gui_tx_clone
                                            .send(GuiEvent::DocPreviewFailed { msg_id, err });
                                    }
                                }
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::FetchVideoThumbnail { scope, key, url } => {
                            let session_clone = session.clone();
                            let gui_tx_clone = gui_tx.clone();
                            let ctx_clone = egui_ctx.clone();
                            let fetch_sem = media_fetch_sem.clone();
                            let vthumb_sem = video_thumb_sem.clone();
                            tokio::spawn(async move {
                                let cache_path =
                                    crate::account_manager::ensure_media_cache_dir_for(&scope.account_id)
                                        .map(|dir| dir.join(format!("{key}.png")));
                                if let Some(Ok(cached_bytes)) = cache_path.as_ref().map(std::fs::read) {
                                    if let Ok(dyn_img) = image::load_from_memory(&cached_bytes) {
                                        let rgba = dyn_img.to_rgba8();
                                        let size = [rgba.width() as usize, rgba.height() as usize];
                                        let pixels = rgba.as_flat_samples();
                                        let color_img = egui::ColorImage::from_rgba_unmultiplied(
                                            size,
                                            pixels.as_slice(),
                                        );
                                        let _ = gui_tx_clone.send(GuiEvent::StickerImageReady {
                                            key,
                                            image: color_img,
                                        });
                                        ctx_clone.request_repaint();
                                        return;
                                    }
                                    if let Some(path) = &cache_path {
                                        let _ = std::fs::remove_file(path);
                                    }
                                }
                                if !crate::media::is_ffmpeg_available() {
                                    let _ = gui_tx_clone.send(GuiEvent::StickerImageFailed {
                                        key,
                                        permanent: false,
                                    });
                                    ctx_clone.request_repaint();
                                    return;
                                }
                                let Ok(fetch_permit) = fetch_sem.acquire_owned().await else {
                                    let _ = gui_tx_clone.send(GuiEvent::StickerImageFailed {
                                        key,
                                        permanent: false,
                                    });
                                    ctx_clone.request_repaint();
                                    return;
                                };
                                struct TempVideoGuard(std::path::PathBuf);
                                impl Drop for TempVideoGuard {
                                    fn drop(&mut self) {
                                        let _ = std::fs::remove_file(&self.0);
                                    }
                                }
                                static VIDEO_THUMB_SEQ: std::sync::atomic::AtomicU64 =
                                    std::sync::atomic::AtomicU64::new(1);
                                let seq = VIDEO_THUMB_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                let temp_path = std::env::temp_dir().join(format!(
                                    "1807zalo_vthumb_{}_{}.bin",
                                    std::process::id(),
                                    seq
                                ));
                                let temp_guard = TempVideoGuard(temp_path.clone());
                                let mut permanent_fail = false;
                                let download_ok = {
                                    let client = { session_clone.lock().await.clone().http };
                                    match client
                                        .get(&url)
                                        .timeout(std::time::Duration::from_secs(15))
                                        .header("Referer", "https://chat.zalo.me/")
                                        .send()
                                        .await
                                    {
                                        Ok(mut resp) if resp.status().is_success() => {
                                            if resp
                                                .content_length()
                                                .is_some_and(|n| n > MAX_VIDEO_THUMB_DOWNLOAD_BYTES)
                                            {
                                                permanent_fail = true;
                                                false
                                            } else if let Ok(mut file) = std::fs::File::create(&temp_guard.0) {
                                                use std::io::Write;
                                                let mut written: u64 = 0;
                                                let mut ok = true;
                                                loop {
                                                    match resp.chunk().await {
                                                        Ok(Some(chunk)) => {
                                                            written = written.saturating_add(chunk.len() as u64);
                                                            if written > MAX_VIDEO_THUMB_DOWNLOAD_BYTES {
                                                                permanent_fail = true;
                                                                ok = false;
                                                                break;
                                                            }
                                                            if file.write_all(&chunk).is_err() {
                                                                ok = false;
                                                                break;
                                                            }
                                                        }
                                                        Ok(None) => break,
                                                        Err(_) => {
                                                            ok = false;
                                                            break;
                                                        }
                                                    }
                                                }
                                                ok && written > 0
                                            } else {
                                                false
                                            }
                                        }
                                        Ok(resp) => {
                                            if matches!(resp.status().as_u16(), 403 | 404 | 410) {
                                                permanent_fail = true;
                                            }
                                            false
                                        }
                                        Err(_) => false,
                                    }
                                };
                                drop(fetch_permit);
                                if !download_ok {
                                    drop(temp_guard);
                                    let _ = gui_tx_clone.send(GuiEvent::StickerImageFailed {
                                        key,
                                        permanent: permanent_fail,
                                    });
                                    ctx_clone.request_repaint();
                                    return;
                                }
                                let Ok(_vthumb_permit) = vthumb_sem.acquire_owned().await else {
                                    drop(temp_guard);
                                    let _ = gui_tx_clone.send(GuiEvent::StickerImageFailed {
                                        key,
                                        permanent: false,
                                    });
                                    ctx_clone.request_repaint();
                                    return;
                                };
                                let cache_for_block = cache_path.clone();
                                let path_for_block = temp_guard.0.clone();
                                let res = tokio::task::spawn_blocking(move || {
                                    let _permit = _vthumb_permit;
                                    let png_bytes = extract_first_video_frame_from_file(&path_for_block)?;
                                    let dyn_img = image::load_from_memory(&png_bytes).ok()?;
                                    if let Some(path) = &cache_for_block {
                                        let _ = std::fs::write(path, &png_bytes);
                                    }
                                    Some(dyn_img.to_rgba8())
                                })
                                .await
                                .ok()
                                .flatten();
                                drop(temp_guard);
                                let Some(rgba) = res else {
                                    let _ = gui_tx_clone.send(GuiEvent::StickerImageFailed {
                                        key,
                                        permanent: false,
                                    });
                                    ctx_clone.request_repaint();
                                    return;
                                };
                                let size = [rgba.width() as usize, rgba.height() as usize];
                                let pixels = rgba.as_flat_samples();
                                let color_img = egui::ColorImage::from_rgba_unmultiplied(
                                    size,
                                    pixels.as_slice(),
                                );
                                let _ = gui_tx_clone.send(GuiEvent::StickerImageReady {
                                    key,
                                    image: color_img,
                                });
                                ctx_clone.request_repaint();
                            });
                        }
                        WorkerCmd::SendTyping {
                            origin,
                            thread_id,
                            is_group,
                        } => {
                            let session_clone = session.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "send typing") {
                                    return;
                                }
                                let _ = crate::chat::send_typing_indicator(&s, &thread_id, is_group).await;
                            });
                        }
                        WorkerCmd::SendSeen {
                            origin,
                            thread_id,
                            is_group,
                            last_msg_id,
                        } => {
                            let session_clone = session.clone();
                            tokio::spawn(async move {
                                let s = session_clone.lock().await.clone();
                                if stale_origin(&s, &origin, "send seen") {
                                    return;
                                }
                                let _ = crate::chat::send_seen_v2(&s, &thread_id, is_group, &last_msg_id).await;
                            });
                        }
                    }
                }
            });
        })
    {
        let _ = gui_tx_spawn_err.send(GuiEvent::StatusUpdate(format!(
            "Không thể khởi tạo luồng nền zalo-worker: {err}"
        )));
    }
}

const GITHUB_REPO: &str = "nbzezo/1807zalo";

pub(crate) async fn fetch_github_latest_release(
    include_beta: bool,
) -> Result<UpdateCheckResult, String> {
    let current_ver = env!("CARGO_PKG_VERSION").to_string();
    let client = reqwest::Client::builder()
        .user_agent(format!("1807zalo/{current_ver}"))
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|e| format!("Khởi tạo HTTP client thất bại: {e}"))?;

    let latest_url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest");
    let list_url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases?per_page=10");

    let fetch_from_list = || async {
        if let Ok(resp) = client
            .get(&list_url)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(arr) = resp.json::<serde_json::Value>().await {
                    return arr
                        .as_array()
                        .and_then(|a| crate::updater::select_best_github_release(a, include_beta))
                        .cloned();
                }
            }
        }
        None
    };

    let fetch_latest = || async {
        if let Ok(resp) = client
            .get(&latest_url)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(v) = resp.json::<serde_json::Value>().await {
                    return Some(v);
                }
            }
        }
        None
    };

    let mut rel_json = if include_beta {
        match fetch_from_list().await {
            Some(v) => Some(v),
            None => fetch_latest().await,
        }
    } else {
        match fetch_latest().await {
            Some(v) => Some(v),
            None => fetch_from_list().await,
        }
    };

    // Rate-limit resilient fallback: fetch static `latest.json` directly from GitHub Release CDN
    if rel_json.is_none() {
        let cdn_manifest_url =
            format!("https://github.com/{GITHUB_REPO}/releases/latest/download/latest.json");
        if let Ok(resp) = client.get(&cdn_manifest_url).send().await {
            if resp.status().is_success() {
                if let Ok(manifest) = resp.json::<serde_json::Value>().await {
                    rel_json = Some(manifest);
                }
            }
        }
    }

    let Some(rel) = rel_json else {
        return Err("Không truy cập được máy chủ GitHub Releases API".into());
    };

    let mut meta = crate::updater::parse_github_release_value(
        &rel,
        &current_ver,
        GITHUB_REPO,
        std::env::consts::OS,
        std::env::consts::ARCH,
        include_beta,
    );

    if meta.expected_sha256.is_none() {
        if let (Some(ref s_url), Some(ref b_name)) = (&meta.sha256sums_url, &meta.asset_name) {
            if let Ok(resp) = client.get(s_url).send().await {
                if let Ok(txt) = resp.text().await {
                    meta.expected_sha256 = crate::updater::parse_sha256sums_for_asset(&txt, b_name);
                }
            }
        }
    }

    Ok(UpdateCheckResult {
        current_version: meta.current_version,
        latest_version: meta.latest_version,
        has_update: meta.has_update,
        release_title: meta.release_title,
        release_notes: meta.release_notes,
        html_url: meta.html_url,
        download_url: meta.download_url,
        asset_name: meta.asset_name,
        asset_size: meta.asset_size,
        expected_sha256: meta.expected_sha256,
        published_at: meta.published_at,
    })
}

/// Stream-download the release asset from GitHub Releases with real-time progress reporting,
/// verify binary integrity (PE/ELF magic + SHA-256 checksum when provided) via [`crate::updater`],
/// and atomically replace the running executable in-place with automatic rollback on failure.
async fn apply_github_release_update(
    download_url: &str,
    asset_name: &str,
    target_version: &str,
    expected_sha256: Option<&str>,
    gui_tx: &GuiTx,
    ctx: &egui::Context,
) -> Result<bool, String> {
    let client = reqwest::Client::builder()
        .user_agent(format!("1807zalo/{target_version}"))
        .timeout(Duration::from_secs(240))
        .build()
        .map_err(|e| format!("Khởi tạo HTTP client thất bại: {e}"))?;

    let req = crate::updater::DownloadRequest {
        url: download_url,
        asset_name,
        expected_sha256,
        expected_size: None,
        limits: crate::updater::DownloadLimits::default(),
    };

    let bytes = crate::updater::download_release(&client, &req, |downloaded, total| {
        let _ = gui_tx.send(GuiEvent::UpdateDownloadProgress { downloaded, total });
        ctx.request_repaint();
    })
    .await?;

    let name_low = asset_name.to_lowercase();
    let is_portable_bin =
        (cfg!(target_os = "windows") && name_low.ends_with(".exe") && !name_low.contains("setup"))
            || (cfg!(target_os = "linux") && name_low.ends_with(".appimage"));

    if is_portable_bin {
        let exe_path = std::env::current_exe().map(|exe| {
            if cfg!(target_os = "linux") {
                crate::updater::portable_install_path(
                    exe,
                    std::env::var_os("APPIMAGE"),
                    std::env::var_os("APPDIR"),
                )
            } else {
                exe
            }
        });
        if let Ok(exe_path) = exe_path {
            #[cfg(target_os = "windows")]
            {
                // On Windows a running .exe cannot be overwritten directly, so rename current exe
                // to `.exe.old` and atomically place the new portable binary at `exe_path`.
                let new_path = exe_path.with_extension("exe.new");
                let old_path = exe_path.with_extension("exe.old");
                if std::fs::write(&new_path, &bytes).is_ok() {
                    let _ = std::fs::remove_file(&old_path);
                    if std::fs::rename(&exe_path, &old_path).is_ok() {
                        if std::fs::rename(&new_path, &exe_path).is_ok() {
                            let args: Vec<String> = std::env::args().skip(1).collect();
                            if std::process::Command::new(&exe_path)
                                .args(&args)
                                .spawn()
                                .is_ok()
                            {
                                return Ok(true);
                            }
                            let _ = std::fs::rename(&old_path, &exe_path);
                        } else {
                            let _ = std::fs::rename(&old_path, &exe_path);
                        }
                    }
                    let _ = std::fs::remove_file(&new_path);
                }
            }
            #[cfg(not(target_os = "windows"))]
            {
                let args: Vec<String> = std::env::args().skip(1).collect();
                if crate::updater::install_release(
                    &bytes,
                    &crate::updater::InstallTarget::Portable(exe_path),
                    |installed_path| {
                        std::process::Command::new(installed_path)
                            .args(&args)
                            .spawn()
                            .map(|_| ())
                            .map_err(|e| e.to_string())
                    },
                )
                .is_ok()
                {
                    return Ok(true);
                }
            }
        }
    }

    // Fallback / Installer mode: save to Downloads (or current directory) via transactional installer
    let dl_dir = std::env::var("USERPROFILE")
        .ok()
        .map(|p| std::path::PathBuf::from(p).join("Downloads"))
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .map(|h| std::path::PathBuf::from(h).join("Downloads"))
        })
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let _ = std::fs::create_dir_all(&dl_dir);
    let dest_path = dl_dir.join(asset_name);

    crate::updater::install_release(
        &bytes,
        &crate::updater::InstallTarget::Installer(dest_path),
        |installer_path| {
            #[cfg(target_os = "windows")]
            {
                std::process::Command::new(installer_path)
                    .spawn()
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            }
            #[cfg(target_os = "macos")]
            {
                std::process::Command::new("open")
                    .arg(installer_path)
                    .spawn()
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            }
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            {
                std::process::Command::new("xdg-open")
                    .arg(installer_path)
                    .spawn()
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            }
        },
    )?;
    Ok(false)
}

/// Stream an HTTP response body chunk-by-chunk directly into a newly created unique file on disk,
/// using a bounded channel so RAM stays O(1) regardless of file size.
/// Automatically removes the partial file if any network or disk I/O error occurs.
pub(crate) async fn stream_response_to_unique_file(
    resp: &mut reqwest::Response,
    target_dir: std::path::PathBuf,
    file_name: String,
) -> Result<(String, std::path::PathBuf), String> {
    let (file, final_name, dest_path) = tokio::task::spawn_blocking(move || {
        crate::storage_manager::create_unique_file_atomic(&target_dir, &file_name)
    })
    .await
    .map_err(|e| format!("Lỗi tác vụ tạo file: {e}"))??;

    let (tx, mut rx) = tokio::sync::mpsc::channel::<Option<Vec<u8>>>(4);
    let writer_path = dest_path.clone();
    let writer_task = tokio::task::spawn_blocking(move || -> Result<(), String> {
        use std::io::Write;

        let mut writer = std::io::BufWriter::with_capacity(64 * 1024, file);
        let mut completed = false;
        while let Some(msg) = rx.blocking_recv() {
            match msg {
                Some(chunk) => {
                    if let Err(e) = writer.write_all(&chunk) {
                        drop(writer);
                        let _ = std::fs::remove_file(&writer_path);
                        return Err(format!("Không thể ghi tập tin: {e}"));
                    }
                }
                None => {
                    completed = true;
                    break;
                }
            }
        }
        if !completed {
            drop(writer);
            let _ = std::fs::remove_file(&writer_path);
            return Err("Quá trình tải tập tin bị gián đoạn.".to_string());
        }
        if let Err(e) = writer.flush() {
            drop(writer);
            let _ = std::fs::remove_file(&writer_path);
            return Err(format!("Không thể ghi tập tin: {e}"));
        }
        Ok(())
    });

    let mut stream_err: Option<String> = None;
    loop {
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                if tx.send(Some(chunk.to_vec())).await.is_err() {
                    break;
                }
            }
            Ok(None) => {
                let _ = tx.send(None).await;
                break;
            }
            Err(e) => {
                stream_err = Some(format!("Lỗi đọc dữ liệu tập tin: {e}"));
                break;
            }
        }
    }
    drop(tx);

    let writer_res = writer_task
        .await
        .map_err(|e| format!("Lỗi tác vụ lưu file: {e}"));
    if let Some(err) = stream_err {
        return Err(err);
    }
    writer_res??;
    Ok((final_name, dest_path))
}

/// Cancel switches of the attachment downloads in flight.
static DOWNLOADS: crate::download::Registry = crate::download::Registry::new();

/// Stop every attachment download in flight; the session they started with is being
/// replaced or cleared.
fn cancel_all_downloads() {
    DOWNLOADS.cancel_all();
}

/// One attachment download as the worker tracks it. Dropping it (normal end, or the task
/// being aborted) unregisters the download and tells the GUI, stamped with the account
/// that asked for it, so the notice never outlives the transfer.
struct DownloadTicket {
    registration: crate::download::Registration,
    origin: crate::account_manager::AccountStamp,
    /// Poll generation when the download was accepted; a relogin replaces it.
    generation: u64,
    gui_tx: GuiTx,
    result: Option<Result<(String, String), String>>,
}

impl DownloadTicket {
    fn start(
        origin: crate::account_manager::AccountStamp,
        file_name: String,
        gui_tx: GuiTx,
    ) -> (Self, tokio::sync::watch::Receiver<bool>) {
        let (registration, cancel) = DOWNLOADS.register();
        let generation = POLL_STATE.current_with_id().0;
        let _ = gui_tx.send(GuiEvent::DownloadStarted {
            id: registration.id(),
            origin: origin.clone(),
            file_name,
        });
        (Self { registration, origin, generation, gui_tx, result: None }, cancel)
    }

    fn reporter(&self) -> DownloadReporter {
        DownloadReporter { id: self.registration.id(), origin: self.origin.clone(), gui_tx: self.gui_tx.clone() }
    }

    fn finish(mut self, result: Result<(String, String), String>) {
        self.result = Some(result);
    }
}

impl Drop for DownloadTicket {
    fn drop(&mut self) {
        let _ = self.gui_tx.send(GuiEvent::DownloadFinished {
            id: self.registration.id(),
            origin: self.origin.clone(),
            result: self.result.take(),
        });
    }
}

/// Sends progress of one download to the GUI (`GuiTx::send` also wakes the GUI).
struct DownloadReporter {
    id: u64,
    origin: crate::account_manager::AccountStamp,
    gui_tx: GuiTx,
}

impl DownloadReporter {
    fn report(&self, received: u64, total: Option<u64>) {
        let _ = self.gui_tx.send(GuiEvent::DownloadProgress {
            id: self.id,
            origin: self.origin.clone(),
            received,
            total,
        });
    }
}

/// [`crate::download::Fetch`] over the session's download client. Errors drop the URL
/// (`without_url`), so a signed link never reaches a toast or a log.
struct HttpFetch {
    client: reqwest::Client,
    url: String,
}

impl crate::download::Fetch for HttpFetch {
    fn fetch(&mut self, resume: Option<crate::download::Resume>) -> crate::download::FetchFuture<'_> {
        let mut req = self.client.get(&self.url);
        if let Some(r) = resume {
            req = req
                .header(reqwest::header::RANGE, crate::download::range_header(r.from))
                .header(reqwest::header::IF_RANGE, r.etag);
        }
        Box::pin(async move {
            let resp = req.send().await.map_err(|e| e.without_url().to_string())?;
            let header = |name: reqwest::header::HeaderName| {
                resp.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_owned)
            };
            let head = crate::download::Head {
                status: resp.status().as_u16(),
                content_length: resp.content_length(),
                accept_ranges: header(reqwest::header::ACCEPT_RANGES),
                etag: header(reqwest::header::ETAG),
                content_range: header(reqwest::header::CONTENT_RANGE),
            };
            let body: crate::download::Body = Box::pin(futures_util::stream::unfold(resp, |mut r| async move {
                match r.chunk().await {
                    Ok(Some(bytes)) => Some((Ok(crate::download::Chunk::new(bytes)), r)),
                    Ok(None) => None,
                    Err(e) => Some((Err(e.without_url().to_string()), r)),
                }
            }));
            Ok(crate::download::Reply { head, body })
        })
    }
}

/// Take the download client of the live session, only while it still belongs to `origin`
/// and to the poll generation the download was accepted in, checked under the session lock.
/// Waiting for the lock ends at once on cancel.
async fn download_client_for(
    session: &tokio::sync::Mutex<Session>,
    origin: &crate::account_manager::AccountStamp,
    generation: u64,
    cancel: &mut tokio::sync::watch::Receiver<bool>,
) -> Result<reqwest::Client, String> {
    let s = tokio::select! {
        biased;
        _ = crate::download::cancelled(cancel) => {
            return Err(crate::download::DownloadError::Cancelled.to_string());
        }
        s = session.lock() => s,
    };
    if *cancel.borrow() {
        return Err(crate::download::DownloadError::Cancelled.to_string());
    }
    let session_uin = s.login.as_ref().map(|l| l.uin.as_str());
    if !crate::download::session_still_owns(
        origin,
        session_uin,
        &crate::account_manager::active_stamp(),
        SWITCH_IN_PROGRESS.load(std::sync::atomic::Ordering::SeqCst),
        generation,
        POLL_STATE.current_with_id().0,
    ) {
        crate::logger::log_error("worker::stale_account", "warning: dropped attachment download: account changed");
        return Err("Tài khoản đã đổi, đã dừng tải tập tin.".into());
    }
    s.download_client().map_err(|_| {
        crate::logger::log_error("worker::download", "download client could not be built");
        "Không tạo được kết nối tải tập tin.".to_string()
    })
}

/// Download a Zalo file attachment (`share.file` / `chat.file` / `/renewMedia`) and save it
/// directly inside the resolved user download directory using the sender's original filename
/// instead of `renewMedia.doc` (#74). The transfer itself is [`crate::download::download`]:
/// idle-bounded, cancellable, resumable only when safe, and leaving no file behind on
/// failure.
async fn download_attachment_with_original_name(
    client: reqwest::Client,
    url: &str,
    file_name: &str,
    download_dir: &str,
    mut cancel: tokio::sync::watch::Receiver<bool>,
    reporter: DownloadReporter,
) -> Result<(String, String), String> {
    let dl_dir = download_dir.to_owned();
    let target_dir = tokio::task::spawn_blocking(move || {
        crate::storage_manager::ensure_writable_download_dir(&dl_dir)
    })
    .await
    .map_err(|e| format!("Lỗi tác vụ kiểm tra thư mục tải về: {e}"))??;

    let clean_name = crate::chat::resolve_attachment_file_name(Some(file_name), file_name, url);
    let mut fetch = HttpFetch { client, url: url.to_owned() };
    let mut on_progress = |n: u64, total: Option<u64>| reporter.report(n, total);
    crate::download::download(&mut fetch, target_dir, clean_name, &mut cancel, &mut on_progress)
        .await
        .map(|(name, path)| (name, path.display().to_string()))
        .map_err(|e| e.to_string())
}

/// Download a photo or video and save it directly into the resolved user download directory,
/// streaming directly to disk so large videos do not spike RAM.
async fn save_media_to_downloads(
    client: &reqwest::Client,
    url: &str,
    hint: &str,
    download_dir: &str,
) -> Result<(String, String), String> {
    let dl_dir = download_dir.to_owned();
    let target_dir = tokio::task::spawn_blocking(move || {
        crate::storage_manager::ensure_writable_download_dir(&dl_dir)
    })
    .await
    .map_err(|e| format!("Lỗi tác vụ kiểm tra thư mục tải về: {e}"))??;

    let mut resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Không thể tải tập tin: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Máy chủ trả về mã HTTP {}", resp.status()));
    }
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let name = crate::storage_manager::sanitize_media_file_name(
        hint,
        url,
        &content_type,
        crate::login::unix_now(),
    );
    let (final_name, dest_path) =
        stream_response_to_unique_file(&mut resp, target_dir, name).await?;
    Ok((final_name, dest_path.display().to_string()))
}

/// Download attachment bytes for in-app preview, bounded at 10 MiB (no disk write).
async fn fetch_and_parse_zinstant_card(
    url: &str,
    base: &crate::chat::OaRichCard,
    proxy_url: Option<&str>,
) -> Option<crate::chat::OaRichCard> {
    const MAX_ZINSTANT_HTML_BYTES: usize = 512 * 1024;
    let client = crate::session::proxied_client_builder(proxy_url)
        .ok()?
        .timeout(Duration::from_secs(10))
        .build()
        .ok()?;
    let mut resp = client
        .get(url)
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    if resp
        .content_length()
        .is_some_and(|len| len > MAX_ZINSTANT_HTML_BYTES as u64)
    {
        return None;
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await.ok()? {
        if buf.len().saturating_add(chunk.len()) > MAX_ZINSTANT_HTML_BYTES {
            return None;
        }
        buf.extend_from_slice(&chunk);
    }
    let html = String::from_utf8_lossy(&buf);
    crate::chat::parse_zinstant_html(&html, base)
}

async fn download_preview_bytes(
    client: &reqwest::Client,
    url: &str,
) -> Result<Vec<u8>, String> {
    let mut resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Không thể tải tập tin: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Máy chủ trả về mã HTTP {}", resp.status()));
    }
    if resp
        .content_length()
        .is_some_and(|len| len > crate::doc_preview::MAX_PREVIEW_BYTES as u64)
    {
        return Err("File quá lớn để xem trước (>10MB), hãy tải về.".to_string());
    }
    let cap = resp
        .content_length()
        .map(|len| len.min(crate::doc_preview::MAX_PREVIEW_BYTES as u64) as usize)
        .unwrap_or(0);
    let mut buf = Vec::with_capacity(cap);
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Lỗi đọc dữ liệu tập tin: {e}"))?
    {
        if buf.len().saturating_add(chunk.len()) > crate::doc_preview::MAX_PREVIEW_BYTES {
            return Err("File quá lớn để xem trước (>10MB), hãy tải về.".to_string());
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

/// Maximum pixel dimension for decoded GUI textures by key prefix.
pub(crate) fn target_decode_max_dim(key: &str) -> u32 {
    if key.starts_with("avt_") || key.starts_with("ava_") {
        128
    } else if key.starts_with("hd_") {
        2048
    } else {
        720
    }
}

/// Extract the first video frame via the system `ffmpeg` into a downscaled RGBA thumbnail.
/// Called on a blocking thread; returns `None` on any failure (no ffmpeg, bad bytes,
/// decode error) so the caller can keep the fallback card.
/// Decode an image in memory using `image::load_from_memory` (PNG/JPEG/GIF/WebP/BMP/ICO/TIFF/QOI/PNM),
/// then extension-hinted `load_from_memory_with_format` (e.g. TGA), falling back to `ffmpeg` pipe
/// transcoding (e.g. AVIF/HEIC/JXL) when available.
fn decode_image_with_fallback(
    bytes: &[u8],
    hint_url_or_path: &str,
) -> Option<(image::DynamicImage, Option<Vec<u8>>)> {
    if let Ok(img) = image::load_from_memory(bytes) {
        return Some((img, None));
    }
    let clean_hint = hint_url_or_path
        .split(['?', '#'])
        .next()
        .unwrap_or(hint_url_or_path);
    if let Some(ext) = std::path::Path::new(clean_hint)
        .extension()
        .and_then(|e| e.to_str())
    {
        if let Some(fmt) = image::ImageFormat::from_extension(ext) {
            if let Ok(img) = image::load_from_memory_with_format(bytes, fmt) {
                return Some((img, None));
            }
        }
    }
    if !crate::media::is_ffmpeg_available() {
        return None;
    }
    let png_bytes = transcode_pipe_to_png_with_ffmpeg(bytes, None)?;
    let img = image::load_from_memory(&png_bytes).ok()?;
    Some((img, Some(png_bytes)))
}

const FFMPEG_TRANSCODE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const MAX_TRANSCODE_PNG_BYTES: usize = 32 * 1024 * 1024;
const MAX_VIDEO_THUMB_DOWNLOAD_BYTES: u64 = 32 * 1024 * 1024;

/// Transcode stdin media bytes to PNG via `ffmpeg` without flashing a console window on Windows.
fn transcode_pipe_to_png_with_ffmpeg(bytes: &[u8], vf: Option<&str>) -> Option<Vec<u8>> {
    let mut cmd = crate::media::ffmpeg_command();
    cmd.args(["-hide_banner", "-loglevel", "error", "-i", "pipe:0", "-vframes", "1"]);
    if let Some(filter) = vf {
        cmd.args(["-vf", filter]);
    }
    cmd.args(["-f", "image2pipe", "-vcodec", "png", "pipe:1"]);
    crate::media::run_bounded_pipe_command(
        &mut cmd,
        Some(bytes),
        FFMPEG_TRANSCODE_TIMEOUT,
        MAX_TRANSCODE_PNG_BYTES,
    )
}

fn extract_first_video_frame_from_file(path: &std::path::Path) -> Option<Vec<u8>> {
    let mut cmd = crate::media::ffmpeg_command();
    cmd.args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args([
            "-vframes",
            "1",
            "-vf",
            "scale=480:-1",
            "-f",
            "image2pipe",
            "-vcodec",
            "png",
            "pipe:1",
        ]);
    crate::media::run_bounded_pipe_command(
        &mut cmd,
        None,
        FFMPEG_TRANSCODE_TIMEOUT,
        MAX_TRANSCODE_PNG_BYTES,
    )
}


pub(crate) fn capture_screen_interactive(origin: crate::account_manager::AccountStamp, gui_tx: crate::gui::GuiTx, ctx: egui::Context) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        drop(origin);
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", "Start-Process ms-screenclip:"])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .status();
        let _ = gui_tx.send(crate::gui::GuiEvent::StatusUpdate(
            "Đã mở công cụ chụp ảnh màn hình — sau khi chụp hãy nhấn Ctrl+V để dán".into(),
        ));
        ctx.request_repaint();
    }

    #[cfg(not(target_os = "windows"))]
    {
        let now = crate::login::unix_now();
        let temp_path = std::env::temp_dir().join(format!("1807zalo_screenshot_{now}.png"));

        #[cfg(target_os = "macos")]
        let status = std::process::Command::new("/usr/sbin/screencapture")
            .args(["-i", "-x", temp_path.to_str().unwrap_or("")])
            .status();

        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let status = {
            let temp_str = temp_path.to_str().unwrap_or("");
            std::process::Command::new("flameshot")
                .args(["gui", "-r", "-p", temp_str])
                .status()
                .or_else(|_| {
                    std::process::Command::new("gnome-screenshot")
                        .args(["-a", "-f", temp_str])
                        .status()
                })
                .or_else(|_| {
                    std::process::Command::new("spectacle")
                        .args(["-b", "-r", "-o", temp_str])
                        .status()
                })
                .or_else(|_| {
                    std::process::Command::new("scrot")
                        .args(["-s", temp_str])
                        .status()
                })
        };

        if let Ok(st) = status {
            if st.success() && temp_path.exists() {
                if let Ok(meta) = std::fs::metadata(&temp_path) {
                    if meta.len() > 0 {
                        if let Ok(bytes) = std::fs::read(&temp_path) {
                            if let Ok(dyn_img) = image::load_from_memory(&bytes) {
                                if let Some((final_path, w, h, col_img)) =
                                    crate::gui::messages::finalize_clipboard_rgba_image(
                                        &origin.uin,
                                        dyn_img.to_rgba8(),
                                    )
                                {
                                    let _ = std::fs::remove_file(&temp_path);
                                    let _ = gui_tx.send(crate::gui::GuiEvent::ScreenshotCaptured {
                                        origin: origin.clone(),
                                        path: final_path,
                                        width: w,
                                        height: h,
                                        image: col_img,
                                    });
                                    ctx.request_repaint();
                                    return;
                                }
                            }
                        }
                    }
                }
            }
        }
        let _ = std::fs::remove_file(&temp_path);
        let _ = gui_tx.send(crate::gui::GuiEvent::StatusUpdate(
            "Đã huỷ chụp màn hình".into(),
        ));
        ctx.request_repaint();
    }
}

fn load_backup_image(
    account: &str,
    media_id: &str,
    max_dim: u32,
) -> Result<egui::ColorImage, BackupImageError> {
    const MAX_FILE_BYTES: i64 = crate::backup::MAX_BACKUP_PREVIEW_BYTES as i64;
    if max_dim == 0 {
        return Err(BackupImageError::Transient);
    }
    let bytes: Vec<u8> = {
        let store = crate::store::MessageStore::open_for_backup_account(account)
            .map_err(|_| BackupImageError::Transient)?;
        store
            .conn
            .query_row(
                "SELECT CASE WHEN preview_data IS NOT NULL THEN
                     CASE WHEN length(preview_data)<=?2 THEN preview_data END
                 WHEN length(data)<=?2 THEN data END
                 FROM backup_media WHERE msg_id=?1",
                rusqlite::params![media_id, MAX_FILE_BYTES],
                |row| row.get::<_, Option<Vec<u8>>>(0),
            )
            .map_err(|error| match error {
                rusqlite::Error::QueryReturnedNoRows => BackupImageError::Permanent,
                _ => BackupImageError::Transient,
            })?
            .ok_or(BackupImageError::Permanent)?
    };
    let rgba = crate::backup::decode_backup_image(&bytes)
        .map_err(|_| BackupImageError::Permanent)?;
    let mut image = image::DynamicImage::ImageRgba8(rgba);
    if image.width() > max_dim || image.height() > max_dim {
        image = image.thumbnail(max_dim, max_dim);
    }
    let rgba = image.into_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

fn save_backup_media(
    scope: &BackupMediaScope,
    msg_id: &str,
    file_name: &str,
    dir: &std::path::Path,
) -> Result<(String, String), String> {
    if !scope.is_current() {
        return Err("Tài khoản đã thay đổi".into());
    }
    let store = crate::store::MessageStore::open_for_backup_account(&scope.account_id)
        .map_err(|_| "Không thể mở dữ liệu cục bộ".to_string())?;
    let extension: String = store
        .conn
        .query_row(
            "SELECT extension FROM backup_media WHERE msg_id=?1",
            [msg_id],
            |r| r.get(0),
        )
        .map_err(|_| "Không tìm thấy tệp đã khôi phục".to_string())?;
    let mut name = crate::chat::resolve_attachment_file_name(Some(file_name), file_name, "");
    if std::path::Path::new(&name).extension().is_none()
        && extension.bytes().all(|b| b.is_ascii_alphanumeric())
        && extension.len() <= 8
    {
        name.push('.');
        name.push_str(&extension);
    }
    let (mut file, chosen, dest) =
        crate::storage_manager::create_unique_file_atomic(dir, &name)?;
    if crate::backup::copy_backup_media(&store, msg_id, &mut file)
        .and_then(|_| file.sync_all().map_err(Into::into))
        .is_err()
    {
        drop(file);
        let _ = std::fs::remove_file(&dest);
        return Err("Không thể lưu tệp đã khôi phục".to_string());
    }
    Ok((chosen, dest.to_string_lossy().into_owned()))
}

async fn download_print_image_bytes(
    client: &reqwest::Client,
    url: &str,
) -> Result<Vec<u8>, String> {
    let mut resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Không thể tải ảnh: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Máy chủ trả về mã HTTP {}", resp.status()));
    }
    if resp
        .content_length()
        .is_some_and(|len| len > crate::image_print::MAX_PRINT_IMAGE_BYTES as u64)
    {
        return Err("Ảnh vượt quá kích thước tối đa để in (32 MiB)".to_string());
    }
    let cap = resp
        .content_length()
        .map(|len| len.min(crate::image_print::MAX_PRINT_IMAGE_BYTES as u64) as usize)
        .unwrap_or(0);
    let mut buf = Vec::with_capacity(cap);
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Lỗi đọc dữ liệu ảnh: {e}"))?
    {
        if buf.len().saturating_add(chunk.len()) > crate::image_print::MAX_PRINT_IMAGE_BYTES {
            return Err("Ảnh vượt quá kích thước tối đa để in (32 MiB)".to_string());
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

fn read_backup_print_image_bytes(
    scope: &BackupMediaScope,
    msg_id: &str,
) -> Result<Vec<u8>, String> {
    if !scope.is_current() {
        return Err("Tài khoản đã thay đổi".to_string());
    }
    let max_bytes = crate::image_print::MAX_PRINT_IMAGE_BYTES as i64;
    let store = crate::store::MessageStore::open_for_backup_account(&scope.account_id)
        .map_err(|_| "Không thể mở dữ liệu sao lưu cục bộ".to_string())?;
    store
        .conn
        .query_row(
            "SELECT CASE
                WHEN data IS NOT NULL AND length(data) <= ?2 THEN data
                WHEN preview_data IS NOT NULL AND length(preview_data) <= ?2 THEN preview_data
             END FROM backup_media WHERE msg_id=?1",
            rusqlite::params![msg_id, max_bytes],
            |row| row.get::<_, Option<Vec<u8>>>(0),
        )
        .map_err(|_| "Không tìm thấy ảnh trong bản sao lưu".to_string())?
        .ok_or_else(|| "Ảnh sao lưu vượt quá giới hạn hoặc trống".to_string())
}

async fn load_single_print_source(
    client: &reqwest::Client,
    target: &str,
    backup_scope: &std::sync::Arc<BackupMediaScope>,
) -> Result<Vec<u8>, String> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return Err("Thiếu đường dẫn ảnh để in".to_string());
    }
    if let Some(id) = trimmed.strip_prefix("backup-media:") {
        let scope = std::sync::Arc::clone(backup_scope);
        let id = id.to_owned();
        return tokio::task::spawn_blocking(move || read_backup_print_image_bytes(&scope, &id))
            .await
            .map_err(|e| format!("Lỗi đọc ảnh sao lưu: {e}"))?;
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return download_print_image_bytes(client, trimmed).await;
    }
    let path = std::path::PathBuf::from(trimmed);
    tokio::task::spawn_blocking(move || {
        let meta = std::fs::metadata(&path).map_err(|e| format!("Không thể đọc tệp ảnh: {e}"))?;
        if meta.len() > crate::image_print::MAX_PRINT_IMAGE_BYTES as u64 {
            return Err("Tệp ảnh vượt quá giới hạn 32 MiB để in".to_string());
        }
        std::fs::read(&path).map_err(|e| format!("Không thể đọc tệp ảnh: {e}"))
    })
    .await
    .map_err(|e| format!("Lỗi đọc tệp ảnh: {e}"))?
}

async fn load_printable_image_payload(
    client: &reqwest::Client,
    url: &str,
    fallback_url: Option<&str>,
    backup_scope: &std::sync::Arc<BackupMediaScope>,
) -> Result<(std::sync::Arc<Vec<u8>>, (u32, u32), egui::ColorImage), String> {
    let primary_res = load_single_print_source(client, url, backup_scope).await;
    let raw_bytes = match primary_res {
        Ok(bytes) => bytes,
        Err(primary_err) => {
            let Some(fb) = fallback_url.map(str::trim).filter(|s| !s.is_empty() && *s != url.trim())
            else {
                return Err(primary_err);
            };
            load_single_print_source(client, fb, backup_scope)
                .await
                .map_err(|_| primary_err)?
        }
    };

    tokio::task::spawn_blocking(move || {
        let rgba = crate::image_print::decode_printable_image(&raw_bytes)?;
        let dims = rgba.dimensions();
        let preview_dyn = if dims.0 > 1200 || dims.1 > 1200 {
            image::DynamicImage::ImageRgba8(rgba).thumbnail(1200, 1200)
        } else {
            image::DynamicImage::ImageRgba8(rgba)
        };
        let preview_rgba = preview_dyn.into_rgba8();
        let size = [preview_rgba.width() as usize, preview_rgba.height() as usize];
        let color_img = egui::ColorImage::from_rgba_unmultiplied(size, preview_rgba.as_raw());
        Ok((std::sync::Arc::new(raw_bytes), dims, color_img))
    })
    .await
    .map_err(|e| format!("Lỗi giải mã ảnh để in: {e}"))?
}

fn export_print_page_png_blocking(
    image_bytes: &[u8],
    doc_name: &str,
    options: &crate::image_print::PrintOptions,
    download_dir: &str,
) -> Result<(String, String), String> {
    use std::io::Write;

    let rgba = crate::image_print::decode_printable_image(image_bytes)?;
    let png_bytes = crate::image_print::render_page_png_bytes(
        &rgba,
        options,
        options.quality.render_dpi(),
    )?;
    let target_dir = crate::storage_manager::ensure_user_download_dir(download_dir)?;

    let stem_raw: String = doc_name
        .trim()
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace())
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .take(48)
        .collect();
    let clean_stem = stem_raw.trim_matches(|c: char| c == '_' || c == '.' || c.is_whitespace());
    let base_name = if clean_stem.is_empty() {
        "trang_in".to_string()
    } else {
        clean_stem.to_string()
    };
    let suggested = format!("print_{base_name}.png");

    let (mut file, final_name, dest_path) =
        crate::storage_manager::create_unique_file_atomic(&target_dir, &suggested)?;
    if let Err(e) = file.write_all(&png_bytes).and_then(|()| file.flush()) {
        drop(file);
        let _ = std::fs::remove_file(&dest_path);
        return Err(format!("Không thể lưu tệp trang in PNG: {e}"));
    }

    Ok((final_name, dest_path.display().to_string()))
}

#[cfg(test)]
mod streaming_download_tests {
    use super::*;
    use tokio::io::AsyncWriteExt;

    fn unique_temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "1807zalo_stream_test_{}_{}_{}",
            tag,
            std::process::id(),
            crate::login::unix_now()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn stream_response_to_unique_file_writes_multi_chunk_and_deduplicates_name() {
        let payload: Vec<u8> = (0..(256 * 1024)).map(|i| (i % 251) as u8).collect();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server_payload = payload.clone();
        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut req_buf = [0u8; 1024];
                let _ = tokio::io::AsyncReadExt::read(&mut sock, &mut req_buf).await;
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    server_payload.len()
                );
                sock.write_all(header.as_bytes()).await.unwrap();
                for part in server_payload.chunks(16 * 1024) {
                    sock.write_all(part).await.unwrap();
                }
                sock.shutdown().await.unwrap();
            }
        });

        let dir = unique_temp_dir("ok");
        let client = reqwest::Client::new();
        let url = format!("http://{addr}/file.bin");

        let mut resp1 = client.get(&url).send().await.unwrap();
        let (name1, path1) =
            stream_response_to_unique_file(&mut resp1, dir.clone(), "report.pdf".into())
                .await
                .unwrap();
        assert_eq!(name1, "report.pdf");
        assert_eq!(std::fs::read(&path1).unwrap(), payload);

        let mut resp2 = client.get(&url).send().await.unwrap();
        let (name2, path2) =
            stream_response_to_unique_file(&mut resp2, dir.clone(), "report.pdf".into())
                .await
                .unwrap();
        assert_eq!(name2, "report (1).pdf");
        assert_eq!(std::fs::read(&path2).unwrap(), payload);

        server.await.unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn stream_response_to_unique_file_removes_partial_file_on_truncated_stream() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut req_buf = [0u8; 1024];
            let _ = tokio::io::AsyncReadExt::read(&mut sock, &mut req_buf).await;
            let header = "HTTP/1.1 200 OK\r\nContent-Length: 500000\r\nConnection: close\r\n\r\n";
            sock.write_all(header.as_bytes()).await.unwrap();
            sock.write_all(&vec![b'A'; 4096]).await.unwrap();
            let _ = sock.shutdown().await;
        });

        let dir = unique_temp_dir("truncated");
        let client = reqwest::Client::new();
        let mut resp = client
            .get(format!("http://{addr}/broken.bin"))
            .send()
            .await
            .unwrap();
        let res = stream_response_to_unique_file(&mut resp, dir.clone(), "broken.bin".into()).await;
        assert!(res.is_err(), "truncated HTTP body must return error");

        let leftover: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert!(
            leftover.is_empty(),
            "partial download file must be cleaned up on stream error, found: {leftover:?}"
        );

        server.await.unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
