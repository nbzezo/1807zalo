# P4 – Đưa truy cập DB khỏi luồng giao diện (thiết kế)

## Hiện trạng (đã mở mã)

Kế hoạch liệt kê 14 chỗ. Dòng nay đã lệch, nên không dùng danh sách đó. Bản kê đầy đủ do luật R15 sinh ra ở `P4-truoc.txt`: **40 chỗ** mở SQLite trên luồng giao diện.

Cách đếm theo **ngữ cảnh gọi**, không theo tên tệp:
- Một lệnh mở DB không bị tính khi nằm trong closure trao cho `thread::spawn`, `spawn_blocking`, `.spawn(`, `store_jobs` `.submit(` hoặc `submit_with_reply(`.
- Cũng không bị tính khi hàm chứa nó chỉ được gọi từ những chỗ như vậy. Ví dụ `run_message_scripts` chỉ được gọi trong `std::thread::spawn`.
- `worker.rs` là luồng nền nên không xét.
- Bộ đếm gồm cả các hàm `scheduler::*` tự mở kết nối từ đường dẫn.

Số đo trước khi sửa: `P4-so-do.md`. Mỗi lần làm mới trên luồng giao diện mất 0,7–0,9 ms (Linux). WAL không bị chặn khi luồng ghi giữ giao dịch.

## Phạm vi đợt này

Chuyển bốn hàm **chỉ đọc để hiển thị** sang `store_jobs::shared().submit_with_reply` (N1):

| Hàm | Đọc gì | Gọi từ |
|---|---|---|
| `refresh_scheduled_items` | tin hẹn giờ chờ gửi | đăng nhập, chuyển tài khoản, xoá hội thoại, các hộp thoại hẹn giờ |
| `refresh_saved_items` | hộp Đã lưu | đăng nhập, chuyển tài khoản, xoá hội thoại, nút Đã lưu |
| `toast_due_saved` | mục Đã lưu tới hạn → thông báo | nút Đã lưu |
| `refresh_label_usage` | "N mục" mỗi nhãn | mở trình quản lý nhãn, xoá hội thoại |

Cách làm:
- Lúc gửi việc, chụp `AccountStamp` (N2) của giao diện.
- Việc chạy trên luồng `store-jobs` qua `store_reads::run` (hàm thuần, kiểm được bằng `:memory:`), rồi gửi về `GuiEvent::StoreReadDone { origin, kind, result }`.
- Giao diện chỉ áp kết quả khi `result_applies(origin, user_uin, active_account_epoch)`.
- Khi lỗi, giữ đúng ngữ nghĩa cũ:
  - tin hẹn giờ và Đã lưu: lỗi → danh sách rỗng (như `unwrap_or_default` trước đây);
  - đếm nhãn: lỗi → giữ số cũ;
  - Đã lưu tới hạn: lỗi → không thông báo.

Ratchet R15 hạ từ 40 xuống **36**.

### Không làm trong đợt này (ghi lý do)

- `refresh_draft_reminder_cache`: hàm này nạp nháp từ DB vào `draft_map` (nháp người dùng sửa được).
  - Nếu làm bất đồng bộ, có khe hở giữa lúc gửi việc và lúc áp kết quả. Người dùng xoá nháp trong khe hở đó thì kết quả cũ khôi phục lại nháp vừa xoá.
  - Chặn được khe hở này cần đánh dấu mọi chỗ sửa `draft_map` (hàng chục chỗ). Vì vậy để lại.
- Ghi chú cá nhân, nhãn (ghi), lịch hẹn (ghi), ghi chú nhóm, tra số điện thoại:
  - các luồng này đọc rồi ghi, và trả kết quả đồng bộ cho người gọi (ví dụ `change_labels` trả `bool`);
  - chuyển sang bất đồng bộ phải thiết kế lại người gọi và trạng thái "đang lưu";
  - để dành cho việc tiếp theo, R15 giữ ratchet.

## Tự phản biện

- **Chuyển tài khoản giữa chừng.**
  - Kết quả mang dấu của lúc gửi việc. Sau chuyển tài khoản, kể cả thay phiên cùng UIN (`end_turn` tăng epoch), dấu không khớp nên kết quả bị bỏ.
  - Khi đăng xuất, UIN rỗng, `matches` trả false nên kết quả cũng bị bỏ. Trước đây đọc DB gốc `zalo_history.db` lúc chưa đăng nhập; đây là đường không có ý nghĩa.
  - Ở `LoginSuccess` và `AccountSwitched`, `user_uin` và `active_account_epoch` được đặt trước khi gọi làm mới (`gui.rs` khoảng 7135–7156, 7842–7879), nên dấu chụp là dấu mới.
- **Kết quả cũ đến muộn.**
  - `store_jobs` chạy việc và trả lời theo thứ tự gửi. Kênh sự kiện giữ thứ tự. Vì vậy lần làm mới sau luôn áp sau lần trước.
- **Đọc sau ghi.**
  - Việc đọc nay xếp hàng sau các việc ghi đã gửi trước nó trên cùng luồng, nên thấy dữ liệu vừa ghi.
  - Trước đây, đọc đồng bộ có thể chạy trước khi việc ghi đang xếp hàng (ví dụ huỷ hẹn giờ qua `store_jobs`) kịp commit. Đây là cải thiện.
- **Luồng giao diện bị chặn.** Không còn mở tệp và kiểm schema trên luồng giao diện cho bốn hàm này.
- **Hiển thị trễ.** Danh sách cập nhật sau một đến vài khung. Hành động trên danh sách dùng ID, nên một khung cũ không gây thao tác sai. Ví dụ huỷ hẹn giờ đã xong thì `cancel` trả `false`.
- **Không đổi schema, không đổi giao thức, không gọi mạng.**

## Phản biện độc lập (subagent, chỉ đọc mã)

| # | Phát hiện | Xử lý |
|---|---|---|
| 1 | **Lỗi thật.** Ở `ScheduledListUpdated`, mã cũ so độ dài danh sách ngay sau `refresh_scheduled_items()` để kêu chuông và báo "Đã gửi tự động". Khi làm mới thành bất đồng bộ, nhánh này không bao giờ chạy. | Sửa. `StoreReadKind::Scheduled { announce_sent }`: chỉ lần làm mới do worker báo mới được thông báo. So độ dài lúc **áp kết quả** (`store_reads::announces_auto_send`). Có hai test mới, đỏ trước (`P4-red-2.txt`). |
| 2 | Kết quả đến khi đang chuyển tài khoản bị bỏ. Nếu chuyển thất bại, tài khoản cũ giữ nguyên mà không ai yêu cầu đọc lại, nên danh sách cũ còn đến lần làm mới sau. | Sửa. Bỏ điều kiện `switch_in_flight` và chỉ dựa vào epoch. Chuyển thất bại thì giữ lượt nên kết quả vẫn áp. Chuyển thành công thì epoch đổi nên kết quả bị bỏ. |
| — | Dòng doc của `refresh_label_usage` nằm sai chỗ. | Sửa. |
| — | Các điểm đã kiểm và ổn: dấu tài khoản ở `LoginSuccess`/`AccountSwitched`, thứ tự FIFO, đọc sau ghi, đánh thức giao diện, các chỗ gọi khác (chỉ cũ một khung), ngữ nghĩa lỗi. | — |

Giới hạn còn lại của điểm 1:
- Nếu một lần làm mới từ giao diện được xếp **trước** lần làm mới do worker báo, nó có thể đã thu ngắn danh sách. Khi đó lần sau thấy độ dài bằng nhau và không thông báo.
- Mã cũ cũng có khe hở tương tự (so với lần đọc gần nhất); trường hợp này hiếm. Chấp nhận.
