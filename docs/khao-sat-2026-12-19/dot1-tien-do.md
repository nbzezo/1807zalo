# Đợt 1 – tiến độ (phiên thực hiện)

## T0 – mốc trên main eeb6e26 (2026-12-19)
- check_invariants.py: 0 vi phạm
- cargo test --locked: 1077 đạt, 0 lỗi, 4 bỏ qua (120 bộ kết quả)
- cargo clippy --all-targets -- -D warnings: đạt, 0 cảnh báo mã; 1 cảnh báo manifest của Cargo (`package.homepage` trùng `repository`), có sẵn.

## T5 – nhánh fix/updater-toast-no-interpolation (chưa commit, chờ duyệt)
- os_notify: thêm `sanitize_notification_text` (pub), hằng 64/256, `dispatch` dùng nó.
- updater: `notify_os_new_update` gọi `os_notify::notify_update`, bỏ khối osascript/notify-send/PowerShell riêng.
- tests/notification_text_regressions.rs (8 ca).
- Kho dùng core.autocrlf=true; tệp nguồn trong cây làm việc là CRLF — giữ nguyên khi sửa bằng script.

T5 đã commit 8b98b76 trên fix/updater-toast-no-interpolation (chủ dự án nói "Tiếp tục đi").

## T6 – nhánh fix/redact-ws-trace-and-bridge-logs (tách từ main, chưa commit)
- socket: redacted_envelope_summary / redacted_header_names / redacted_auth_rejection (pub); dùng ở bắt tay, trace gói, auth, lý do đóng, log_sync 590-592.
- session: url_host_and_path (pub); log_request chỉ host+path và số byte; bail "HTTP {status} from host/path (N bytes)" (giữ tiền tố "HTTP 5" cho outgoing.rs:181); SessionError.at(host/path); reqwest error without_url; dump thêm "_warning".
- tg_bridge: Debug thủ công, bridge_http_error (without_url) cho mọi lỗi reqwest.
- tests/log_redaction_regressions.rs 9 ca; full 1086 đạt; clippy như mốc.
- Lưu ý: sed -i của git bash làm mất CR — sau khi dùng sed phải khôi phục CRLF.

## 2026-12-19 – T6 commit, T2 đang chờ duyệt
- T6 đã commit `97cb744` trên `fix/redact-ws-trace-and-bridge-logs` (chưa push).
- T2 trên `fix/search-hit-keeps-draft` (từ main): thêm `src/thread_draft.rs` (plan_switch/save/load), `switch_to_thread_id` trong gui.rs,
  MsgHits mang thread id; sửa 8 chỗ người dùng chuyển hội thoại. Test: tests/thread_switch_draft_regressions.rs (11 ca). Chưa commit.
- T2 đã commit `44294e1` trên `fix/search-hit-keeps-draft`.
- T4 trên `fix/monotonic-read-point` (từ main): merged_read_point (unread.rs) + macro SQL merged_read_point_sql! (store.rs) dùng cho set_thread_read và upsert_thread_on_conn; 3 thread::spawn → store_jobs. Test tests/read_point_regressions.rs (8). 1085 test đạt. Chưa commit, chờ duyệt.
- T4 đã commit `b5d9da7` trên `fix/monotonic-read-point`.
- N1 trên `feat/store-jobs-reply` (từ main): StoreJobs::submit_with_reply; test tests/store_jobs_reply_regressions.rs (5). 1082 test đạt. Chưa commit, chờ duyệt.
- N1 đã commit `7e0cdc7` trên `feat/store-jobs-reply`.
- N2 trên `feat/account-stamp` (từ main): AccountStamp + active_stamp (account_manager.rs), session_matches_stamp (worker.rs). Test tests/account_stamp_regressions.rs (6). 1083 test đạt. Chưa commit, chờ duyệt.
- T8 đã commit `a784b50` (Codex PASS sau khi sửa 5 lỗi). N2 `844a6d1`. N1 vá panic `223195f` (Codex PASS).
- Việc riêng sau Đợt 1 (chủ dự án đồng ý tách): lúc thoát, gui.rs chỉ flush store_jobs 2 s và bỏ qua kết quả → mọi lần ghi nền đang chờ (kể cả tắt quyền LLM đọc ảnh/file) có thể mất. Cần xử lý trước khi thoát và báo lỗi.
- Còn tồn (ghi nhận khi làm T9): các lần ghi store_jobs khác (nháp…) gửi sau lần flush thứ hai của WipeLocalData vẫn có thể tạo lại DB; T9 chỉ chặn ghi quyền riêng tư trong lúc chờ xoá.
- T9 đã commit `5e5263e` (Codex PASS lần 5).
- Việc riêng sau Đợt 1 (chủ dự án đồng ý tách, 2026-12-19): `session.rs` đổi thân HTTP 200 rỗng thành `{"error_code":0}` cho mọi lệnh gọi → lệnh thu hồi trả rỗng bị coi là thành công. Cần bằng chứng bắt gói (`docs/re-notes/`) trước khi sửa.
- T3 → T1: worker chưa kiểm `origin` của `EditMessageCommit` trước khi thu hồi/gửi (theo kế hoạch thuộc T1).
- T3 commit `8737ebf` (Codex PASS).
- T1: chủ dự án duyệt (2026-12-19) chia 5 phần: 1a nền móng + chuyển tài khoản kiểu stage-then-commit + lỗi đăng xuất nhầm + chặn gửi khi chuyển + bộ lọc; 1b cuộc gọi (CallNotice riêng, cấm chuyển khi đang gọi); 2 mọi đường gửi; 3 thao tác trên tin; 4 hội thoại/bạn bè/đồng bộ. SendTyping đưa vào. agent.rs/tg_bridge.rs loại (phiên riêng). jev score đề xuất này 2,11/3 ("duyệt, chỉnh nhỏ").
- "jev" = CLI `jev.exe` (TypeSafe Jev), không phải Codex. Các lần chấm T5→T3 là Codex.

## T1 phần 1a — xong (2026-12-19)
- Commit `42aa169` trên nhánh `fix/account-bound-side-effects` (chưa push).
- Codex: vòng 1 FAIL 9 điểm (đã sửa), vòng 2 FAIL 6 điểm (đã sửa 5). jev chấm 0,06/2 → commit và đi tiếp.
- Kiểm tra: invariants 0, clippy sạch, 1164 test đạt; 19 test trong tests/account_bound_commands_regressions.rs.
- Việc tách riêng mới: dấu hết hạn có thể mất qua lần khởi động lại khi ghi đĩa hỏng hai lần (cần tệp đánh dấu bền + sửa khởi động main.rs).
- Giới hạn chuyển sang phần 2: tác vụ đã qua kiểm tra vẫn có thể xếp SendMessage ngay trước lệnh chuyển (cần gắn dấu theo từng lệnh).

## T1 phần 1b — xong (2026-12-19)
- Commit `8b6436a` (chưa push). Codex 3 vòng FAIL (6/6/7 điểm, đã sửa 18/19); jev chấm 0,16/2 → commit và đi tiếp.
- 1179 test đạt; 15 test trong tests/account_bound_calls_regressions.rs.
- Việc tách riêng mới: session.rs gửi lại yêu cầu tín hiệu sang máy chủ dự phòng mà không kiểm lại cuộc gọi còn thuộc tài khoản không (cần móc huỷ trong session.rs).
- Lưu ý: bộ máy cuộc gọi chưa được thử với cuộc gọi thật.

## T1 phần 2 — commit `fc7433e` (trên máy, chưa push)
- Mọi lệnh gửi (văn bản, trích dẫn, chuyển tiếp, nhãn dán, chuẩn bị/gửi tệp, tin thoại, chọn tệp, chụp màn hình, xem trước liên kết) mang dấu tài khoản; worker bỏ lệnh lệch dấu, kiểm lại sau khi lấy phiên; kết quả gửi có dấu và được giao diện lọc; API cục bộ trả 409.
- Cờ "đang chuyển tài khoản" giờ chỉ hạ khi giao diện đã áp dụng AccountSwitched.
- Codex: FAIL 3 vòng (10/8/9 điểm), sửa 24/27. jev 0,18/2 → commit. 1188 test đạt.
- Tách riêng: (a) các bước trong một hàm gửi nhiều bước của chat.rs vẫn chạy tiếp bằng phiên đã chụp (vẫn là tài khoản gốc); (b) ảnh của tài khoản cũ xong sau khi chuyển bị ghi vào thư mục media của tài khoản đang hoạt động (chat.rs dùng thư mục media toàn cục); (c) khi cửa sổ thu nhỏ, cờ chuyển có thể giữ lâu hơn cho tới khi giao diện chạy lại.

## T1 phần 3 — commit `b911393` (trên máy, chưa push)
- Thả cảm xúc, xoá phía mình, thu hồi, ghim, bình chọn, tải bình chọn mang dấu tài khoản; kết quả có dấu và được lọc; sửa tin kiểm trước thu hồi và trước gửi lại, chữ bị dừng sau thu hồi lưu thành nháp của tài khoản gốc (`set_draft_if_blank`, một câu SQL).
- Codex FAIL 3 vòng (3/4/3 điểm), sửa 9/10. jev: lần 1 đòi thêm vòng (0,95), lần 2 nghiêng commit (0,49, tự tin 0,26). 1198 test đạt.
- Tách riêng: bỏ ghim rồi ghim lại liên tiếp mà cả hai bị từ chối thì hoàn tác sai trạng thái (logic hoàn tác lạc quan có sẵn từ main; cần bộ đếm thao tác đang chờ theo tin).

## T1 phần 4 — commit `9467d98` (trên máy, chưa push) — T1 xong
- 16 lệnh hội thoại/bạn bè/đồng bộ điện thoại mang dấu tài khoản; bỏ lệnh cũ ở cả lúc nhận và sau khi lấy phiên, báo người dùng; đồng bộ điện thoại dùng đúng dấu gốc; cài đặt tin tự huỷ ghi vào tài khoản ra lệnh; kết quả tin tự huỷ và trạng thái bạn bè có dấu, được lọc.
- Codex FAIL 2 vòng (2/2 điểm), sửa hết. jev 0,43 (xác suất commit 0,66, tự tin 0,34). 1204 test đạt.
- Giới hạn: trạng thái lạc quan trên giao diện của ghim/ẩn/chưa đọc/xoá hội thoại không tự hoàn tác khi lệnh bị bỏ (có thông báo).
- Nhánh `fix/account-bound-side-effects`: 42aa169, 8b6436a, fc7433e, b911393, 9467d98.

## T7 — xong (chủ dự án chọn "T7 hẹp"), commit eb9f286 trên nhánh fix/switch-account-not-blocked-by-longpoll, chưa push
- GenerationCell (src/generation_cell.rs); POLL_STATE/CTRL_POLL_STATE; replace_poll_generation() trong vùng khoá phiên ở chuyển TK, đăng xuất, quên-hết, xin QR, đăng nhập QR/mật khẩu, hết hạn phiên.
- Lô của lượt đã bị thay bị bỏ trước mọi tác dụng (vòng điều khiển: giải mã/chẩn đoán/file-done dời vào RawControlPoll::apply sau bước kiểm; thăm dò tin: kiểm lượt + tài khoản trước khi gộp và trước khi phát).
- Kiểm tra: invariants 0, clippy sạch, 1215 test đạt; tests/generation_cell_regressions.rs 11 test (đỏ trước: 8), thử đột biến.
- Codex 4 vòng FAIL (vòng 3–4 chỉ còn lỗ hổng kiểm thử, đã sửa); jev 0,07 (commit 0,95).

## T7 — việc tách riêng (đề xuất Đợt 2), theo phản biện Codex bản thiết kế 2 và soát mã
- F-T7-1 Làm mới ghi `*ps = fresh_ps` có thể đè tiến độ trong cùng lượt do lượt thăm dò/đồng bộ điện thoại chạy song song (worker.rs, nhánh RefreshThreads) — có từ trước, cần số hiệu phiên bản cho con trỏ.
- F-T7-2 Hàm làm mới và lần thăm dò đầu sau đăng nhập (`poll_gui_messages`/`poll_new_messages` → `poll_messages_and_previews`, chat.rs) ghi SQLite và bộ nhớ đệm tóm tắt trước khi worker kiểm lượt; A→B→A có thể đè dữ liệu mới hơn. Cần đưa quyền sở hữu lượt vào hàm hoặc tách lấy-dữ-liệu khỏi ghi.
- F-T7-3 GUI bỏ sự kiện (ThreadsUpdated, LiveThreadsUpdated…) khi đang chuyển; nếu chuyển thất bại thì lô đó mất, và dấu vân tay LAST_SENT đã ghi trước khi GUI nhận. Cần hoãn rồi phát lại theo kết quả chuyển.
- F-T7-4 Sổ file-done (chat.rs FILE_DONE_REGISTRY) chỉ khoá theo mã tệp; vẫn còn khe giữa bước kiểm và lúc gửi tín hiệu, và đường WebSocket dùng chung sổ. Cần gắn lượt vào đăng ký/gửi/dọn.
- F-T7-5 Thay phiên cùng UIN sau bước kiểm: trả lời tự động (sau resolve_thread_names) và lệnh CallBridge chỉ mang AccountStamp; cần mang danh tính lượt đến tận chỗ gây tác dụng.
- F-T7-6 Tác vụ chạy sau chưa gắn lượt: sự kiện typing/seen đến (gui.rs), SessionUnreachable, tác vụ con mobile-sync/archived đọc epoch lúc chạy, phần sâu của đồng bộ điện thoại và cờ PHONE_SYNC_CANCEL toàn cục bị lượt mới xoá (history_sync.rs).
- F-T7-7 `expire_if_current` chỉ kiểm dấu tài khoản; một lượt hết hạn cũ có thể làm hết hạn phiên mới cùng UIN. Cần kiểm lượt gốc trong vùng khoá.
- F-T7-8 Vòng thăm dò điều khiển vẫn chờ hết yêu cầu 35 s cũ rồi mới thăm dò cho lượt mới (độ trễ, không chặn AccountSwitched). IS_POLLING của thăm dò tin tương tự.
- E10 Khoá phiên giữ qua mạng khi đăng nhập QR/mật khẩu; đăng nhập mật khẩu sửa phiên sống trước bước công bố danh tính, huỷ giữa chừng có thể để lại phiên nửa vời.


## T10a — xong, commit ba2fa58 trên nhánh fix/delete-conversation-honest (từ eb9f286), chưa push
- delete_thread trong một transaction; tệp danh sách hội thoại được ghi trước commit (lỗi thì hoàn tác cả bốn bảng).
- Xoá cục bộ đi qua hàng đợi persist-threads (PersistJob::Delete, persist_queue::drain); máy chủ chỉ được gọi sau khi xoá cục bộ thành công; chỉ error_code 0 là thành công; thông báo đúng mẫu kế hoạch.
- Bỏ phương án dự phòng del_idx; giữ hội thoại đang mở theo ID; xoá hội thoại đang mở thì mở hàng kế bên đang hiển thị, chuyển chữ/trả lời/tệp/bản ghi âm ra khỏi ô soạn; xoá thất bại thì trả lại đúng chỗ kèm nháp, tệp, tin đến trong lúc chờ.
- Kiểm tra: invariants 0, clippy sạch, 1231 test đạt; tests/delete_thread_regressions.rs 16 test (đỏ trước: tính nguyên tử + 3 phép dò). Sửa 2 phép dò của chính tôi ở tests/account_bound_thread_ops_regressions.rs sang dạng chặt hơn (DeleteThread bị từ chối → ThreadServerDeleteFailed).
- Codex 5 vòng FAIL (10 → 9 → 6 → 5 → 5 điểm, vòng cuối toàn trường hợp biên khi hoàn tác xoá chồng nhau, đã sửa); vòng 6 không chạy được (Codex hết hạn mức đến 11:03). jev: lần 1 0,66 (mơ hồ) → lần 2 0,43, commit 0,64.
- Chưa xác minh: `last_cli_msg_id` nhận `m.id` (giao thức), tác dụng `onlyMe: 1` trên thiết bị khác — cần người kiểm tay.

## T10a — việc tách riêng
- F-T10a-1 Đồng bộ điện thoại / làm mới cũ có thể ghi lại hội thoại đã xoá (history_sync, PhoneSyncFinished, worker RefreshThreads) — Codex đồng ý tách.
- F-T10a-2 session.rs tự tạo {error_code:0} khi thân phản hồi rỗng, nên phản hồi rỗng bị coi là xoá thành công — cần sửa tầng truyền tải; Codex đồng ý tách.
- F-T10a-3 Kết quả gửi tin (xác nhận/thất bại) đến trong lúc hội thoại đang chờ xoá chỉ áp vào danh sách đang hiện; nếu xoá thất bại, bản khôi phục mang trạng thái tin cũ.
- F-T10a-4 Hai đường gọi khác của delete_thread (xoá lịch sử, rời nhóm) vẫn chạy trong luồng riêng và bỏ lỗi; chỉ được hưởng tính nguyên tử.

## T10b — xong, commit 290c366 trên nhánh fix/delete-conversation-cleanup (từ ba2fa58), chưa push
- Thiết kế nửa trang, Codex phản biện 2 vòng (10 → 4 điểm, đưa hết vào thiết kế trước khi viết mã).
- `MessageStore::delete_conversation_data` (một transaction IMMEDIATE) + `persist_queue::delete_and_clean`; `delete_thread`/`delete_thread_then` (xoá lịch sử, rời nhóm) giữ phạm vi cũ.
- Huỷ tin hẹn giờ pending/failed (so mã nhóm dạng chuẩn + loại hội thoại; không đụng `sending`); giữ "Tin đã lưu" và hiện "Tin gốc đã bị xoá" (chữ phụ, không nhảy tới); xoá tệp nhớ đệm cầu Telegram đã đăng ký, sau commit, chỉ trong thư mục của hội thoại, không đi qua junction/symlink, từ chối tên tệp có ổ đĩa/luồng.
- Hộp xác nhận ghi số tin hẹn giờ sẽ huỷ; thông báo thành công ghi số đã huỷ thật.
- Kiểm tra: invariants 0, clippy sạch, 1247 test đạt. tests/delete_conversation_data_regressions.rs 16 ca (đỏ trước), có junction/symlink/tệp bị khoá thật trên Windows; thử đột biến chốt tên tệp.
- Codex soát mã 4 vòng FAIL (6 → 5 → 2 → 2 điểm chặn, đều đã sửa; vòng 4 toàn trạng thái GUI). jev: 0,51 (soát thêm) → 0,41, commit 0,62.

## T10b — việc tách riêng
- F-T10b-1 Tin hẹn giờ đã ở `sending` có thể bị `release_claimed` trả về `pending` rồi gửi tới hội thoại đã xoá.
- F-T10b-2 Kết quả bất đồng bộ đến muộn sau khi xoá (vd. kết quả sửa tin gọi `save_message_edit`) vẫn có thể ghi lại dòng — cùng họ với F-T10a-1.
- F-T10b-3 Tệp TG→Z tạm (`tg_<id>_<tên>`) không đăng ký trong `bridge_files` nên không bị xoá; thư mục `bridge/<tid>` không tách theo tài khoản.
- F-T10b-4 Chuyển tệp cầu đang chạy cho hội thoại có thể tạo lại tệp/dòng sau khi xoá.
- F-T10b-5 Trình soạn script chưa gắn theo hội thoại từ trước (đã chặn hiện/chạy chéo; kết quả "chạy từ danh sách" vẫn là trạng thái chung).
