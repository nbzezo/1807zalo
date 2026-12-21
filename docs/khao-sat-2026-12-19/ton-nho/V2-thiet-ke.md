# V2 (F-T10b-3) — tệp tạm TG→Z và thư mục cầu theo tài khoản

Lỗi (còn trên main 01d48ea, sau E7):
(a) tg_bridge.rs TG→Z ghi `bridge_dir(data_dir, ztid)/tg_<id>_<tên>` rồi gửi lên Zalo nhưng KHÔNG ghi
    `bridge_files` → không vào hạn mức LRU, xoá hội thoại không xoá, tệp nằm mãi (lỗi riêng tư).
(b) `bridge_dir(data_dir, tid)` = `<data>/bridge/<tid>` dùng chung mọi tài khoản: hai tài khoản có cùng
    mã hội thoại (nhóm chung) dùng chung thư mục.

Thiết kế:
1. Gốc cầu theo tài khoản: `pub fn account_bridge_root(data_dir, uin) -> Option<PathBuf>` =
   `data_dir/accounts/<uin>` khi `is_safe_uin(uin)`, None nếu không. `bridge_dir(root, tid)` giữ nguyên
   (root/bridge/<tid>) → thư mục mới `<data>/accounts/<uin>/bridge/<tid>`.
2. Vòng cầu (`run_bridge_loop_inner`) lấy uin từ `session.login`; không có uin an toàn → tắt tải tệp
   (media) với log, văn bản vẫn chạy. Cả Z→TG (`forward_zalo_to_tg`) và TG→Z dùng gốc tài khoản.
3. TG→Z: hàm mới `stage_tg_upload(store, root, quota, ztid, tg_chat, tg_msg_id, fname, bytes) -> Result<StagedUpload{msg_id, path}>`:
   ensure_quota → `bridge_file_put` (msg_id `ztg-<chat>-<msg>`, thread_id ztid, done=false) TRƯỚC khi ghi tệp
   → ghi tệp. Sau `send_attachment` (thành công hay lỗi) gọi `finish_tg_upload(store, staged)`: xoá tệp rồi xoá dòng.
   Ghi tệp lỗi → xoá dòng. Tên tệp: chỉ thành phần cuối, đã lọc (không ổ đĩa/luồng/`..`).
   Nếu tiến trình chết giữa chừng: dòng + tệp còn → xoá hội thoại dọn được; hạn mức thấy được.
4. Xoá hội thoại (`persist_queue::delete` → `delete_and_clean`): `remove_cache_files` được gọi với gốc tài khoản
   VÀ gốc cũ `data_dir` (tệp đã đăng ký từ bản cũ trong `bridge/<tid>`). Chỉ xoá đường dẫn đã đăng ký trong DB
   của tài khoản đó và nằm trong thư mục hội thoại (giữ các chốt T10b).
5. Không di chuyển tệp cũ (chỉ dọn khi xoá/LRU như trước).

Test (tests/bridge_account_cache_regressions.rs, :memory:, thư mục tạm):
- account_bridge_root: hai uin khác thư mục; uin rỗng/không an toàn → None.
- stage_tg_upload ghi dòng bridge_files đúng thread, tệp nằm trong `<root>/bridge/<tid>`; delete_conversation_data liệt kê nó;
  delete_and_clean xoá tệp. finish_tg_upload xoá tệp + dòng. Quota: tệp đang tải (done=false) không bị LRU xoá.
- tên tệp độc (`..\x`, `C:x`, `a:b`) bị làm sạch, tệp không ra ngoài thư mục.
- delete_and_clean với tệp cũ đã đăng ký ở `<data>/bridge/<tid>` vẫn xoá; tệp ở thư mục tài khoản khác không xoá.
- Dò nguồn: đoạn TG→Z gọi stage_tg_upload/finish_tg_upload, không còn `dir.join(format!("tg_{}_`.
