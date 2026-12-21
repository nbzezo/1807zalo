# Việc tồn nhỏ sau Đợt 1 — tiến độ (phiên dot1-ton-nho)

Mốc: `main` = d846038. Worktree `.claude/worktrees/dot1-ton-nho-95c7fa`. Tài liệu từng việc (thiết kế, Codex, kết quả kiểm tra) trong `ton-nho/`.

Thoả thuận với phiên Đợt 2 (2026-12-20): họ gộp E2, T1-c, T1-b, E1, E4, E6, E7, E9 vào main trước; tôi không gộp trong lúc đó.
Việc 2 (tg_bridge.rs) và 7 (persist_queue.rs) làm trên main đã có E7; việc 3 (F-T7-7) và 5 (dấu hết hạn) làm sau khi E10, E5 vào main.
Thứ tự làm: 1 → 4 → 6 → 2 → 7 → 3 → 5.

## Việc 1 — F-T10b-1 (nhánh `fix/scheduled-sending-cancel`)
- Lỗi còn trên d846038: `delete_conversation_data` chỉ xoá `pending/failed`; mục `sending` của lô vẫn gửi tiếp, hoặc bị `release_claimed` trả về `pending` rồi gửi tick sau.
- Thiết kế: V1-thiet-ke.md. Codex phản biện thiết kế: FAIL 9 điểm → bản 2 (xoá thẳng dòng `sending`, `begin_send` trước khi lấy phiên, `mark_scheduled_failed` chỉ cập nhật dòng `sending`).
- Test: tests/scheduled_in_flight_delete_regressions.rs 9 ca, đỏ trước 5 (V1-red.txt). Sửa 1 phép kiểm cũ trong delete_conversation_data_regressions.rs (dòng `sending` giờ bị xoá).
- Codex soát mã vòng 1: PASS (3 gợi ý test, đã thêm 2). Ngân sách chú thích R6 (1238): bỏ 2 dòng `//` mới.
- Kiểm tra: invariants 0; clippy sạch; cargo test 1282 đạt / 2 trượt — đều là test đo thời gian `location_map_integration` (<500 ms, đo ~800 ms khi nhiều phiên cùng biên dịch; phiên Đợt 2 cũng gặp ở E-test), không liên quan.
- jev 0,37 (commit 0,76). **Commit `580ee2d`** trên `fix/scheduled-sending-cancel`. Chờ phiên Đợt 2 gộp xong mới gộp vào main.

## Việc 4 — gửi lại tín hiệu cuộc gọi sang máy chủ dự phòng (nhánh `fix/call-signal-failover-guard`, từ main 25a244d)
- Lỗi còn: `voicecall_get` → `get_endpoint("voice_call")` → `request_with_candidates` thử máy chủ kế tiếp bằng bản chụp Session cũ, không kiểm tài khoản.
- Thiết kế V4-thiet-ke.md; Codex phản biện: FAIL 2 điểm (dấu chụp trong voicecall_get có thể đã là tài khoản mới) → bản 2: guard so cả uin của bản chụp Session; còn lại A(e1)→B→A(e3) cùng uin chấp nhận. Không truyền origin qua ~35 chỗ gọi.
- Sửa: `Session::request_with_candidates_guarded` / `get_endpoint_guarded` (hỏi guard trước mỗi máy chủ sau máy chủ đầu); `call::signal_failover_allowed`; `voicecall_get` dùng bản có guard.
- Test: tests/call_signal_failover_regressions.rs 5 ca, đỏ trước 4 (V4-red.txt).
- Codex soát mã: vòng 1 FAIL 1 điểm (guard dừng không kèm ngữ cảnh lỗi) → sửa + 2 test; vòng 2 PASS.
- Kiểm tra: invariants 0; clippy sạch; cargo test 1420 đạt / 1 trượt (test đo thời gian location, chập chờn).
- jev 0,47 (commit 0,70). **Commit `8c3859f`** trên `fix/call-signal-failover-guard`.
- Tách riêng: `Session::send` tự gửi lại GET cùng máy chủ sau 150 ms không kiểm tài khoản.

## Việc 6 — ghim/bỏ ghim liên tiếp (nhánh `fix/pin-toggle-one-in-flight`, từ main 9e74288)
- Lỗi còn: kết quả lỗi đặt `is_pinned = !pin` → bỏ ghim rồi ghim, cả hai lỗi → ra bỏ ghim, mất topic; hai lệnh chạy song song nên thứ tự máy chủ không rõ.
- Thiết kế V6-thiet-ke.md; Codex phản biện: FAIL 6 điểm → bản 2: mỗi tin chỉ một lệnh đang chạy (`src/pin_pending.rs` PinTracker: toggle/settle/forget/clear, seq toàn cục), bấm thêm khi đang chạy chỉ đổi trạng thái mong muốn, lệnh kế gửi sau với topic vừa nhận; gửi tới worker thất bại = lỗi; "Bỏ ghim" chỉ-cục-bộ ở thanh ghim gọi forget; reset tài khoản gọi clear.
- `WorkerCmd::PinMessage` và `GuiEvent::MessagePinResult` thêm `seq`.
- Test: tests/pin_pending_regressions.rs 9 ca (7 thuần + 2 dò nối dây; đỏ trước 2 dò nối dây — phần thuần viết cùng module mới, V6-red.txt). Đổi 1 phép dò cũ trong account_bound_message_ops_regressions.rs (dò `m.is_pinned = !pin;` → dò `pin_tracker.settle`).

## Gộp vào main (worktree 1807zalo-main, phiên Đợt 2 bàn giao main d551be1)
- Việc 1: đưa main vào nhánh (92ff283), invariants 0, clippy sạch, cargo test 1510 đạt / 0 trượt → fast-forward main. Gộp tiếp `docs/dot2` (62224e2, chỉ tài liệu) → **main = 01d48ea**.
- Việc 4: đưa main vào nhánh (de36420), invariants 0, clippy sạch, cargo test 1514 đạt / 2 trượt (test đo thời gian location; chạy trên main 01d48ea cũng trượt ~0,95 s → có từ trước, do máy) → fast-forward **main = de36420**.
- Codex soát mã vòng 1: FAIL 1 điểm (ghim thành công không kèm topic lấy lại topic cũ) + 2 khe → sửa + test. Vòng 2 không chạy: chủ dự án (2026-12-21) bỏ Codex cho phiên này và coi test đo thời gian location là đạt.
- Kiểm tra: invariants 0; clippy sạch; 1508 đạt; trượt: test thời gian location (coi là đạt) + 1 test E5 có sẵn ở mốc 9e74288 (main d551be1 đã sửa).
- jev 0,56 (commit 0,70). **Commit `481a687`** trên `fix/pin-toggle-one-in-flight`.
- Tách riêng: "Bỏ ghim" chỉ-cục-bộ ở thanh ghim (đang ẩn) gọi forget khi lệnh đang chạy → ghim lại có thể có 2 lệnh song song.

## Việc 7 — F-T10a-4 xoá lịch sử / rời nhóm (nhánh `fix/clear-history-honest`, từ main de36420, làm trong worktree 1807zalo-main)
- Lỗi còn: hai chỗ trong workspace.rs gọi `store.delete_thread` trong `std::thread::spawn`, bỏ lỗi, báo "Đã xoá" ngay; ngoài hàng đợi persist.
- Thiết kế V7-thiet-ke.md (không qua Codex theo yêu cầu chủ dự án). `PersistJob::Clear(ClearJob{origin, op_id, thread_id, kind})` chạy theo thứ tự hàng đợi; `persist_queue::clear` (uin an toàn, flush store_jobs, khoá lưu trữ, ensure_storage_owner); worker kiểm `active_stamp()`; `GuiEvent::LocalThreadCleared`; GUI `send_clear_job`/`finish_clear`: xoá lịch sử lỗi → trả lại tin cũ (gộp tin mới, bỏ trùng) + báo lỗi; rời nhóm lỗi → báo lỗi dữ liệu nhóm trên máy. Reset tài khoản xoá `pending_clears`.
- Test: tests/clear_thread_local_regressions.rs 9 ca (đỏ trước = API chưa có + dò nguồn thấy `store.delete_thread(` trong workspace). Thêm 1 nhánh `PersistJob::Clear` vào hàm `label` của delete_thread_regressions.rs (match đầy đủ).

## Việc 2 — F-T10b-3 cầu Telegram (nhánh `fix/bridge-cache-per-account`, từ main de36420)
- Lỗi còn (sau E7): TG→Z ghi `bridge/<tid>/tg_<id>_<tên>` không đăng ký `bridge_files`, không xoá; thư mục `bridge/<tid>` dùng chung mọi tài khoản.
- Thiết kế V2-thiet-ke.md (không qua Codex). `account_bridge_root` = `<data>/accounts/<uin>`; vòng cầu dùng gốc tài khoản cho cả hai chiều (không có uin an toàn → tắt tệp); `stage_tg_upload` (quota → đăng ký done=false → ghi tệp; tên tệp làm sạch) / `finish_tg_upload` (xoá tệp rồi dòng); xoá hội thoại dọn cả gốc tài khoản và gốc cũ (`remove_account_cache_files`).
- Test: tests/bridge_account_cache_regressions.rs 7 ca (đỏ trước = API chưa có + dò nguồn). Đổi 1 phép dò trong delete_conversation_data_regressions.rs sang tên hàm mới.

## Việc 7 (F-T10a-4) — ĐÃ GỘP
- Nhánh `fix/clear-history-honest` (từ main de36420), commit `440a968`; main fast-forward tới `440a968`.
- Kiểm tra: invariants 0 lỗi; clippy sạch; cargo test 1524 đạt / 1 trượt (location_map_integration đo thời gian — coi là đạt).
- jev: 0,72 (commit locally now 0,51). Không dùng Codex (theo yêu cầu chủ dự án).

## Việc 6 — đang gộp
- Đã đưa main 440a968 vào `fix/pin-toggle-one-in-flight` (merge cb46a37, không xung đột); đang chạy ba lệnh.

## Đồng bộ origin v0.13.2
- Gộp f5008a7 (origin/main, v0.13.2) vào main trên máy: 57a3b69, không xung đột.

## Việc 6 (ghim/bỏ ghim) — ĐÃ GỘP
- Nhánh `fix/pin-toggle-one-in-flight` (commit 481a687) + merge main → 42edb83; main fast-forward tới `42edb83`.
- Kiểm tra trên bản gộp: invariants 0; clippy sạch; test 1535 đạt / 1 trượt (location đo thời gian — coi là đạt).
- jev: 0,56 (commit 0,70). Mức Codex: KHÔNG CẦN.

## Quy tắc Codex mới
- Chủ dự án: phiên này không dùng Codex nữa, chỉ jev. Việc 2, 3, 5 KHÔNG có Codex soát (hai lượt Codex đang chạy đã dừng, không có kết quả).

## Việc 3 (F-T7-7) — đang kiểm tra
- Nhánh `fix/expire-check-generation` (worktree 1807zalo-v3, từ main 42edb83). Thiết kế: ton-nho/V3-thiet-ke.md.
- Test đỏ: tests/expire_generation_regressions.rs 3/4 trượt trước khi sửa (ton-nho/V3-red.txt).
- Đã báo phiên nhóm C/A/B (local_6af29e81) thứ tự: F-T7-7 gộp trước.

## Việc 2 (F-T10b-3) — đang kiểm tra
- Commit 411a0c1 trên `fix/bridge-cache-per-account`, đã đưa main 42edb83 vào (gộp sạch).

## Việc 3 (F-T7-7) — ĐÃ GỘP
- Commit `832e8f7` trên `fix/expire-check-generation`; main fast-forward tới `832e8f7`.
- Kiểm tra: invariants 0; clippy sạch; test 1536 đạt (sau khi sửa 2 kỳ vọng cũ đếm hàm đã xoá: login_lock_regressions, account_bound_commands_regressions), chỉ trượt test location đo thời gian.
- jev: commit 0,60. KHÔNG có Codex soát (chủ dự án bỏ Codex cho phiên này).

## Việc 2 (F-T10b-3) — ĐÃ GỘP
- Commit `411a0c1` + merge main → `b4cf744`; main fast-forward tới `b4cf744`.
- Kiểm tra trên bản gộp: invariants 0; clippy sạch; test 1547 đạt / 0 trượt.
- jev: commit 0,74. KHÔNG có Codex soát.

## Việc 5 (dấu hết hạn bền) — đang kiểm tra
- Nhánh `fix/expiry-marker-durable` (worktree 1807zalo-v3, từ main b4cf744). Thiết kế: ton-nho/V5-thiet-ke.md.
- Test đỏ: tests/expiry_marker_regressions.rs không biên dịch trên main (thiếu API) — ton-nho/V5-red.txt; sau sửa 9/9 đạt.
- Lưu ý kỹ thuật: dùng chung CARGO_TARGET_DIR giữa các worktree khiến cargo có thể dùng lại thư viện build từ worktree khác; đã `touch` mã nguồn để buộc build lại trước mỗi lần kiểm tra.

## Việc 5 (dấu hết hạn bền) — ĐÃ GỘP
- Commit trên `fix/expiry-marker-durable` + merge main 8abeb85 (F-T10a-3 của phiên nhóm C/A/B) → `517ce2f`; main fast-forward tới `517ce2f`.
- Kiểm tra trên bản gộp: invariants 0; clippy sạch; test 1561 đạt / 1 trượt (location đo thời gian — coi là đạt).
- jev: commit 0,62 (hỏi chủ dự án 0,26). KHÔNG có Codex soát.

## Tổng kết 7 việc — xong cả 7, chưa push
| Việc | Commit main | Test | jev (commit) | Codex |
| 1 F-T10b-1 tin hẹn giờ sending | 92ff283 | 1510 đạt | 0,76 | có |
| 4 tín hiệu cuộc gọi dự phòng | de36420 | 1514 đạt | 0,70 | có |
| 7 F-T10a-4 xoá lịch sử/rời nhóm | 440a968 | 1524 đạt | 0,51 | không |
| 6 ghim/bỏ ghim | 42edb83 | 1535 đạt | 0,70 | không |
| 3 F-T7-7 lượt poll khi hết hạn | 832e8f7 | 1536 đạt | 0,60 | không |
| 2 F-T10b-3 cache cầu nối theo tài khoản | b4cf744 | 1547 đạt | 0,74 | không |
| 5 dấu hết hạn bền | 517ce2f | 1561 đạt | 0,62 | không |
(Các lần trượt duy nhất là test đo thời gian location_map_integration.)
Ghi nhận tách riêng: Session::send tự gửi lại GET cùng host sau 150ms không kiểm tài khoản; thanh ghim "Bỏ ghim" khi lệnh đang chạy có thể tạo 2 lệnh; dùng chung CARGO_TARGET_DIR giữa worktree làm cargo dùng lại thư viện cũ.

## Push
- Theo yêu cầu chủ dự án: origin/main = 474f357 (fast-forward từ f5008a7, không force). Gồm 7 việc tồn nhỏ + F-T10a-3, F-T10b-5 của phiên nhóm C/A/B.

## Ba lỗi tách riêng — ĐÃ GỘP
- Nhánh `fix/split-followups` (worktree 1807zalo-v3), commit `0f5886a` + merge main 2bf1a8d → `b5a1d67`; main fast-forward tới `b5a1d67`. Chưa push.
- A: `Session::send` chỉ gửi lại GET cùng host khi `RetryScope` (tài khoản + epoch, lượt xoá thông tin đăng nhập, cờ đang đổi tài khoản) không đổi sau 150ms. Test: tests/send_retry_scope_regressions.rs (3).
- B: nút "Bỏ ghim" trên thanh ghim gọi `want_unpinned` (giữ lệnh đang chạy, đổi trạng thái muốn) thay `forget`. Test: thêm 3 ca + sửa dò mã trong tests/pin_pending_regressions.rs.
- C: quy trình — mỗi worktree dùng thư mục target riêng, không đặt CARGO_TARGET_DIR chung.
- Test đỏ: ton-nho/T-red.txt (không biên dịch, thiếu API). Kiểm tra trên bản gộp: invariants 0; clippy sạch; 1580 đạt / 0 trượt / 6 bỏ qua.
- jev: commit 0,78. Không Codex.
- Push lần 2 theo yêu cầu chủ dự án: origin/main = 799dbdb (fast-forward từ 474f357, không force).
