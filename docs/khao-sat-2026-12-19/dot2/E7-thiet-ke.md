# E7 — Nhắc hẹn, cầu Telegram, ghi khi thoát (W3, W4, W5) (nhánh fix/ack-after-commit)

**W3 — nhắc hẹn tin nhắn.**
- Trước: `claim_due_reminders` xóa dòng ngay khi nhận, trước khi giao diện hiển thị, và bỏ qua lỗi xóa. Sự kiện không mang tài khoản.
- Sau, theo mô hình của ghi chú cá nhân:
  - Nhận trong một giao dịch, đặt `claimed_at` (thêm cột khi thiếu).
  - Hiển thị xong mới gửi `AckReminders`, lúc đó mới xóa.
  - Nhắc không được xác nhận trong 60 giây (app sập, đã chuyển tài khoản) sẽ được nhận lại.
  - Sự kiện `ReminderDue { origin: AccountStamp }` bị bỏ qua nếu không còn đúng tài khoản. Lỗi SQLite được trả về và ghi log, không nuốt nữa.

**W4 — cầu Telegram → Zalo.**
- Trước: offset tăng ngay khi nhận cập nhật, và `tgseen` được ghi cho mọi tin, kể cả khi gửi sang Zalo lỗi hay khi đang chạy thử.
- Sau, theo hàm thuần `settle_tg_batch`:
  - Offset chỉ tiến qua dãy liên tục các cập nhật đã xử lý xong. Một lỗi giữ offset lại, nên Telegram gửi lại cập nhật đó và các cập nhật sau; tin sau thành công không "đè qua" tin lỗi trước.
  - Tin đã gửi được đánh dấu `tgseen`, nên lần gửi lại sẽ bỏ qua chúng.
  - Có danh sách thử lại: sau 5 lần lỗi thì bỏ cuộc, ghi log, rồi đi tiếp.
  - Chạy thử không ghi gì: không `tgseen`, không offset, không `save_threads_cache`.

**W5 — ghi danh sách hội thoại khi thoát hoặc chuyển tài khoản.**
- Trước: thoát chỉ chờ `StoreJobs`, còn hàng `persist-threads` thì không. Một lô của tài khoản cũ còn trong hàng sau khi chuyển sẽ bị bỏ vì "không còn active".
- Sau:
  - Mỗi lô mang `tickets`, và khi gộp lô thì cộng dồn.
  - Bên gửi gọi `note_submitted`. Mọi nhánh (ghi xong, bỏ qua, lỗi, không gửi được) đều gọi `note_settled`.
  - `wait_settled(timeout)` chờ có giới hạn: 3 giây khi thoát, 5 giây trước khi chuyển tài khoản.

**Kiểm thử.** Mỗi mục một tệp:
- `message_reminder_ack_regressions.rs` (dùng `:memory:`).
- `tg_bridge_progress_regressions.rs` (hàm thuần và quét mã).
- `persist_ticket_regressions.rs`.

## Bản 2 sau phản biện

Sửa các mục S trong PHAN-LOAI (#1, #2, #3, #4, #5, #7, #8, #9, #12). Hoãn #6 và #10 (mục H).

**W3 — nhắc hẹn (#1).**
- Giao diện không còn gửi xác nhận ngay khi nhận sự kiện.
- `message_reminder_ack::ReminderAcks` giữ id kèm tài khoản gốc (`AccountStamp`). Cách làm giống ghi chú cá nhân: chỉ xác nhận sau khung hình thật sự vẽ banner (`render_reminder_ui`). Khung hình bị bỏ, cửa sổ thu nhỏ hay nằm khay thì không tính. Khi khóa máy, banner không được vẽ.
- Chỉ xác nhận những id đang hiện trên banner.
- Đổi tài khoản, hoặc cùng UIN đăng nhập lại (khác epoch): bỏ các id đang giữ. Cơ sở dữ liệu vẫn giữ dấu đã nhận, nên sau `REMINDER_RECLAIM_SECS` worker nhận lại.
- Khi nhận lại một nhắc đang chờ vẽ: không kêu chuông, không hiện toast lần nữa.

**W4 — cầu Telegram.** `settle_tg_batch` được thay bằng `TgProgress`, chốt từng cập nhật.
- **#5:** Tin đã gửi được ghi `tgseen` ngay. Offset được ghi vào kho trước, rồi mới đổi trong bộ nhớ, nên dừng giữa hai cập nhật không mất gì.
  - Lỗi ghi: giữ offset cho phần còn lại của lô. Riêng tin đã gửi còn được nhớ trong bộ nhớ, nên lượt chạy này không gửi lại.
  - Đọc có kiểm lỗi (`thread_kv_get_checked`): offset hỏng thì cầu dừng và báo lỗi, không coi là 0. Lỗi đọc `tgseen` thì coi cập nhật là lỗi, không coi là "chưa thấy".
- **#4:** Khi có yêu cầu gửi tệp, chỉ kết quả của tệp được tính. Chú thích không được gửi riêng thay cho tệp. Gửi tệp lỗi là cập nhật lỗi, sẽ thử lại (`tg_send_outcome`).
- **#9 (chọn):** Sau `TG_MAX_ATTEMPTS` lần lỗi: ghi log, rồi offset đi qua cập nhật đó. Không đánh dấu `tgseen`, nên `tgseen` luôn có nghĩa là "đã tới Zalo".
- **#2:** Chạy thử không bao giờ tăng offset, vì tăng offset là xác nhận với Telegram. Chạy thử chỉ nhớ trong bộ nhớ các cập nhật đã in, và nghỉ 5 giây mỗi vòng để không hỏi dồn.
- **#3:** Chạy thử không ghi gì.
  - Dùng `poll_new_messages_without_saving`, không ghi DB hay `threads_cache.json`.
  - Mở DB bằng `MessageStore::open_read_only`: không tạo tệp, không chuyển đổi cấu trúc.

**W5 — ghi khi thoát hoặc chuyển tài khoản.**
- **#7:** Nút thoát trong menu hồ sơ trên máy không phải Windows không gọi `process::exit` nữa. Ứng dụng đóng qua eframe, nên `on_exit` (chờ ghi xong) luôn chạy.
- **#8:** Khi chuyển tài khoản, các tác vụ đăng nhập QR hoặc mật khẩu đang chờ bị hủy trước khi chờ `wait_settled`.

**#12:** Trả chú thích tài liệu về đúng khai báo (`ReminderItem`, `run_bridge_loop`).

**Kiểm thử.**
- `message_reminder_ack_regressions.rs`: kiểm tra hành vi `ReminderAcks` (không vẽ, đổi tài khoản, đăng nhập lại cùng UIN, nhận lại) và `:memory:`.
- `tg_bridge_progress_regressions.rs`: dùng kho giả đếm số lần ghi và tiêm lỗi; có thêm `MessageStore` `:memory:`.
- `persist_ticket_regressions.rs`: thêm kiểm tra thứ tự hủy đăng nhập trước khi chờ, và kiểm tra mọi đường thoát đều qua `on_exit`. Hai việc này vẫn quét mã nguồn, vì không có chỗ nối để chạy thử.

## Bản 3 sau phản biện lần 2

- **#1 (còn sót):** Khi `Area` mới tạo, khung hình đầu tiên chỉ đo kích thước và không hiện ra. Banner giờ được vẽ qua `message_reminder_ack::show_banner_area`. Hàm này chỉ trả "đã vẽ" khi `ui.is_visible()` đúng, không phải lượt đo (`!ui.is_sizing_pass()`) và khung không bị bỏ. Các điều kiện cũ (không nằm khay, không thu nhỏ) vẫn giữ.
  - Có test egui không cửa sổ: khung đầu không xác nhận gì, khung sau mới xác nhận.
- **Chạy thử trên DB cũ chưa có bảng `thread_data`:** `ReadOnlyCheckpoint` coi bảng thiếu là kho rỗng, không chuyển đổi cấu trúc và từ chối mọi lệnh ghi. Chạy thật vẫn đọc chặt (thiếu bảng là lỗi).
  - Có test hồi quy với DB `:memory:` kiểu cũ.
- Giữ bản sửa của điều phối viên trong `ensure_draft_reminder_schema` (chịu được việc hai kết nối cùng `ALTER` cột `claimed_at`).
