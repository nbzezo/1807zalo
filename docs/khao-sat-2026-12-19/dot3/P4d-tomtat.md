Việc: P4 đợt 4 – đưa thêm 13 chỗ mở SQLite ra khỏi luồng giao diện (lịch gửi, nhắc hẹn, ghi chú nhóm, xác nhận xoá hội thoại, ghi chú cá nhân trên bảng)
Nhánh: perf/dot3-p4d (tách từ main 1051b73, đã gộp main 5d22c82)

## Thiết kế

Hai lớp mới. Cả hai chạy trên luồng ghi chung (`store_jobs`, FIFO, một luồng):

- `src/store_writes.rs`: `StoreWriteKind` → `run` → `StoreWritten`.
  - Dùng cho thêm, sửa và huỷ lịch gửi; thêm nhắc hẹn; lưu ghi chú nhóm.
  - Giao diện xếp lượt ghi bằng `request_store_write`, đóng dấu lượt tài khoản (`AccountStamp`), rồi áp kết quả trong `apply_store_write`: thông báo, xoá ô soạn, đóng bộ chọn nhắc hẹn.
  - Lượt ghi luôn vào DB của tài khoản đã xếp. Nếu tài khoản đã đổi, chỉ phần phản hồi trên giao diện bị bỏ.
- `src/note_jobs.rs`: `NoteJob` → `run` → `NoteJobDone`.
  - Dùng cho lưu thao tác trên thẻ, hoàn tác, đổi thứ tự, xoá vĩnh viễn và dọn bản sao tệp.
  - Bản nháp được chuyển vào lượt ghi và trả về trong kết quả.
  - `LostJob` giữ một bản sao, để lượt ghi không chạy được (DB không mở) vẫn báo lỗi và vẫn giữ bản nháp cho lần "Thử dọn tệp lại".
- `store_reads`: thêm `DeleteThreadConfirm`. Hộp xác nhận xoá hội thoại mở khi đã đếm xong số tin hẹn giờ. Nếu đọc lỗi thì hộp vẫn mở, với số đếm `None`, như trước.

Giữ đúng hành vi cũ khi bất đồng bộ:

- Ô soạn chỉ bị xoá nếu vẫn còn đúng chữ đã hẹn giờ (`schedule_save_clears_composer`).
- Bộ chọn nhắc hẹn chỉ đóng nếu vẫn đang chọn đúng tin đó (`reminder_save_closes_picker`).
- Ghi chú nhóm chỉ bỏ dấu "chưa lưu" nếu chữ hiện tại trùng chữ đã lưu (`group_note_save_settles`). Chữ gõ thêm sau đó vẫn được lưu ở lượt sau.
- Lưu thứ tự ghi chú: bảng đổi thứ tự ngay, rồi tải lại sau khi lưu xong; lỗi thì báo như cũ.

## Tệp đã đổi

- src/store_writes.rs, src/note_jobs.rs (mới).
- src/scheduler.rs:
  - thêm `schedule_message_on`, `update_scheduled_message_on`; hai hàm dùng đường dẫn cũ gọi lại chúng;
  - thêm `take_scheduled_for_send(_on)` cho "Gửi ngay".
- src/store_reads.rs: `DeleteThreadConfirm`.
- src/note_draft.rs: `NoteDraft` derive `Clone` (cho `LostJob`).
- src/gui.rs:
  - sự kiện `StoreWriteDone`, `NoteJobDone`;
  - `request_store_write`, `queue_dialog_write`, `dialog_write_busy`, `apply_store_write`;
  - `flush_group_note_pending` xếp lượt ghi.
- src/gui/account_state.rs: `OpenDialogsState.store_writes_in_flight`.
- src/gui/modals.rs:
  - hộp lịch gửi: thêm, sửa và huỷ qua `queue_dialog_write`;
  - "Gửi ngay" lấy dòng đã lưu bằng `take_scheduled_for_send`.
- src/gui/workspace.rs: huỷ lịch ở thanh trong hội thoại, `save_reminder_at`, xác nhận xoá hội thoại.
- src/gui/personal_notes.rs:
  - `queue_note_job`, `queue_board_job`, `note_free`, `apply_note_job`;
  - thao tác thẻ, hoàn tác, thứ tự, xoá vĩnh viễn, dọn tệp (lượt chọn tệp đã đóng, "Thử dọn tệp lại" trên bảng).
- scripts/check_invariants.py:
  - ratchet R15 26 → 13;
  - bộ quét nhận thêm `scheduler::take_scheduled_for_send` là một lần mở DB, nên "Gửi ngay" vẫn được đếm.
- tests/account_bound_commands_regressions.rs, tests/delete_conversation_data_regressions.rs:
  - hai test quét mã có sẵn trỏ tới tên hàm cũ, nay trỏ tới chỗ mới với cùng điều kiện;
  - cổng gửi vẫn đứng trước lệnh lấy tin; số đếm vẫn tính theo loại hội thoại.

## Kiểm thử đã thêm

- tests/ui_store_writes_regressions.rs (10 ca):
  - kết quả thêm, sửa, huỷ lịch, kể cả `false`;
  - từ chối lịch rỗng hoặc ở quá khứ;
  - lưu nhắc hẹn và ghi chú nhóm;
  - ba hàm "chỉ áp khi còn đúng";
  - đếm tin hẹn giờ cho hộp xoá, phân biệt nhóm với 1-1;
  - "Gửi ngay" gửi bản đã sửa;
  - quét mã: không còn mở SQLite, các nút chờ lượt ghi trước, chỉ trừ bộ đếm khi kết quả còn thuộc tài khoản hiện tại.
- tests/ui_note_jobs_regressions.rs (9 ca):
  - lưu thẻ trả ghi chú đã lưu cho nút hoàn tác;
  - hoàn tác kiểm tra revision;
  - đổi thứ tự được lưu;
  - xoá vĩnh viễn kiểm tra revision;
  - dọn tệp trả lại bản nháp, kèm cảnh báo đúng;
  - lượt ghi không chạy được vẫn báo lỗi và giữ bản nháp;
  - quét mã: không mở SQLite; ghi chú đang lưu thì chờ, đổi thứ tự thì không; tải lại sau khi lưu thứ tự.

## Kết quả

- Đỏ trước: P4d-red.txt, lỗi biên dịch vì thiếu `store_writes`, `DeleteThreadConfirm`, `note_jobs`.
  - Các test thêm sau phản biện được viết cùng lúc với bản sửa.
  - Chúng được xác nhận bằng đột biến (bảng dưới): bỏ bản sửa thì test đỏ.
- Danh sách trước và sau: P4d-truoc.txt (26), P4d-sau.txt (13).
- P4d-invariants.txt: 0 vi phạm, R15 ≤ 13.
- P4d-clippy.txt: sạch.
- P4d-test.txt: 1888 đạt, 0 lỗi, sau khi gộp main 5d22c82.
- Clippy cho windows-gnu chưa chạy được ở đây vì thiếu `x86_64-w64-mingw32-gcc`. Trông vào CI Windows.

Đột biến (chạy bằng `ui_store_writes_regressions` và `ui_note_jobs_regressions`):

| Đột biến | Kết quả |
| :--- | :--- |
| `group_note_save_settles` luôn true | đỏ |
| `reminder_save_closes_picker` bỏ so msg_id | đỏ |
| `schedule_save_clears_composer` luôn true | đỏ |
| hoàn tác bỏ kiểm tra revision | đỏ |
| dọn tệp bỏ cảnh báo "lượt chọn tệp đã đóng" | lượt 1 sống; đã thêm test; lượt 2 đỏ |
| đếm tin hẹn giờ bỏ `is_group` | đỏ |
| lượt ghi không chạy được mà không giữ cảnh báo | đỏ |
| lưu thứ tự xong không tải lại | đỏ |
| nút hẹn giờ không chờ lượt ghi trước | đỏ |
| "Gửi ngay" dùng dòng đang hiển thị thay vì dòng đã lưu | lượt 1 sống; đã siết test; lượt 2 đỏ |
| `take_scheduled_for_send_on` trả dòng dù không huỷ được | sống: đột biến tương đương (SELECT và DELETE cùng điều kiện trạng thái trên cùng kết nối, nên không có trường hợp có dòng mà huỷ không được) |

## Phản biện độc lập (subagent, đưa mã, không đưa kết luận)

1. **Lỗi thật, đã sửa.** Bấm "Hẹn giờ" hai lần trước khi lượt ghi đầu xong có thể xếp hai tin. Khi sửa lịch thì tệ hơn: mã lịch đang sửa bị lấy ra ở lần bấm đầu, nên lần bấm sau thành thêm tin mới.
   - Sửa bằng `store_writes_in_flight`: các nút hẹn giờ, huỷ, "Gửi ngay" và lưu nhắc hẹn chờ lượt ghi trước, kèm thông báo.
   - Mã lịch đang sửa chỉ bị bỏ sau khi đã xếp lượt ghi.
2. **Nhỏ, đã sửa.** Lưu nhắc hẹn hai lần tạo hai nhắc hẹn. Sửa bằng cùng bộ đếm.
3. **Nhỏ, đã sửa.** "Hủy" hoặc "Sửa" rồi "Gửi ngay" ngay sau đó có thể gửi theo danh sách cũ.
   - Nay "Gửi ngay" chờ lượt ghi trước.
   - Nó lấy chữ và hội thoại từ dòng đã lưu (`take_scheduled_for_send`), không từ dòng đang hiển thị.
4. **Nhỏ, đã sửa.** Thao tác bảng bị từ chối khi có lượt ghi khác đang chạy.
   - Nay chỉ chặn đúng ghi chú đang lưu dở (`notes_in_flight`).
   - Đổi thứ tự không bị chặn, vì hàng đợi FIFO đã giữ thứ tự.
5. **Nhỏ, đã sửa.** Mở ghi chú đang lưu dở có thể dựng bản nháp từ revision cũ. Nay chờ, kèm thông báo. Sau khi lưu thứ tự, bảng tải lại.
6. **Có từ trước, để lại.** Lưu ghi chú nhóm tự động (debounce) vẫn dùng `std::thread::spawn` riêng, không qua hàng đợi chung.
   - Một lượt tự lưu cũ có thể ghi đè lượt lưu mới hơn.
   - Không nằm trong R15 (không mở trên luồng giao diện). Ghi lại cho đợt sau.
7. **Nit, đã sửa.** Câu mô tả module `note_jobs`. Kết quả trả về của `request_store_write` nay được dùng.

Còn lại:
- Nếu bấm "Hoàn tác" đúng lúc chính ghi chú đó đang lưu dở, sẽ có thông báo chờ và nút hoàn tác đã bị dùng. Hiếm, vì hoàn tác xuất hiện sau khi lần lưu đó đã xong.

## 13 chỗ còn lại và lý do

| Chỗ | Lý do để lại |
| :--- | :--- |
| `new` | Đọc lịch gửi một lần khi khởi động, trước khung đầu tiên. |
| `render_phone_lookup_modal` | Phải đọc chế độ tin tự xoá trước khi thêm và lưu hội thoại (#1260). Làm bất đồng bộ cần thiết kế lại luồng mở hội thoại. |
| `render_schedule_modal` ("Gửi ngay") | Phải lấy và xoá tin khỏi hàng hẹn giờ trước khi gửi. Nếu đổi tài khoản giữa hai bước có thể mất tin, nên giữ đồng bộ, nay lấy từ dòng đã lưu. |
| `note_stickies::with_notes` | Cửa sổ ghi chú dán màn hình (nhiều viewport) đọc và ghi đồng bộ; cần thiết kế riêng. |
| `discard_note_files`, `flush_personal_note`, `flush_all_personal_notes` | Trả `bool` làm cổng chặn đổi trang, đổi tài khoản, thoát. Test có sẵn (`note_autosave`) bắt buộc dạng này. |
| `load_personal_notes`, `begin_note_import` | Đọc danh sách; làm được qua `store_reads`, nhưng phải xếp thứ tự với các lần lưu đồng bộ ở trên. Đợt sau. |
| `render_note_editor` ×2 | Dọn tệp và xoá vĩnh viễn trên bản nháp đang mở trong ngăn soạn. |
| `load_shared_labels`, `change_labels` | `change_labels` nhận closure không `Send` và trả `bool` cho khoảng 9 chỗ gọi; lần tải còn chuyển dữ liệu nhãn cũ. Cần thiết kế lại người gọi. |
