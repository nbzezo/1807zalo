# V7 (F-T10a-4) — xoá lịch sử / rời nhóm: xoá cục bộ qua hàng đợi và báo kết quả thật

Lỗi (còn trên main 01d48ea): workspace.rs "Xoá lịch sử trò chuyện" (~6047) và xác nhận "Rời nhóm" (~10730)
gọi `store.delete_thread` trong `std::thread::spawn`, bỏ qua lỗi (cả lỗi mở DB), báo "Đã xoá" ngay. Ngoài
hàng đợi persist nên một lô ghi danh sách hội thoại xếp trước có thể ghi lại sau khi xoá; chạy được cả khi
tài khoản đã đổi (uin chụp nhưng không kiểm epoch).

Thiết kế (theo khuôn T10a):
1. persist_queue: `ClearJob { origin: AccountStamp, op_id: u64, thread_id, kind: ClearKind { History, LeftGroup } }`,
   `PersistJob::Clear(ClearJob)`. `drain`: như Delete (đẩy lô ghi đang giữ trước rồi chạy). `apply_to_store` → `delete_thread`.
   `pub fn clear(job) -> Result<()>`: uin an toàn, `store_jobs.flush(5s)`, `with_account_storage_lock`, mở DB, `ensure_storage_owner`, `delete_thread`
   (phạm vi giữ nguyên như cũ: tin nhắn + dòng hội thoại…, KHÔNG dọn dữ liệu liên quan như T10b).
2. worker: `WorkerCmd::ClearThreadLocal(ClearJob)` → persist_tx; gửi lỗi → `GuiEvent::LocalThreadCleared{origin, op_id, thread_id, kind, result: Err}`.
   Luồng persist: `job.origin == active_stamp()` mới chạy, không thì Err("tài khoản đã đổi"); kết quả → `LocalThreadCleared`.
3. GUI: `pending_clears: HashMap<u64, PendingClear { thread_id, messages, preview }>` (reset tài khoản xoá).
   - Xoá lịch sử: chụp tin + preview, xoá trên giao diện, status "Đang xoá lịch sử trò chuyện…", gửi job.
     Ok → toast "🗑️ Đã xoá lịch sử trò chuyện". Err(e) → trả lại tin cũ (gộp với tin mới đến, bỏ trùng id, theo thứ tự cũ
     trước) và preview nếu chưa có tin mới, toast lỗi "⚠️ Không xoá được lịch sử trò chuyện trên máy: {e}".
   - Rời nhóm: gửi job kind LeftGroup (giữ LeaveGroup lên máy chủ như cũ). Err → toast lỗi
     "⚠️ Không xoá được dữ liệu nhóm trên máy: {e}" (không đưa nhóm trở lại danh sách). Ok → không toast thêm.
   - Kết quả lọc bằng `result_applies(origin, …)`; op_id không có trong pending → bỏ qua.
4. Không gửi được tới worker (WORKER_TX thiếu/đóng) → xử lý như Err ngay.

Test (tests/clear_thread_local_regressions.rs, :memory:):
- drain: Write(A) rồi Clear → Write chạy trước Clear; Clear rồi Write → giữ thứ tự.
- apply_to_store(Clear) xoá tin của hội thoại, hội thoại khác còn nguyên; lỗi DB (bảng bị khoá/xóa) trả Err.
- persist_queue::clear từ chối uin không an toàn.
- Dò nguồn: workspace không còn `store.delete_thread(` trong `std::thread::spawn`; hai đường gửi `WorkerCmd::ClearThreadLocal`;
  gui.rs handler `LocalThreadCleared` lọc result_applies, khôi phục tin khi Err, toast lỗi; reset xoá pending_clears;
  worker persist thread kiểm `active_stamp()`.
