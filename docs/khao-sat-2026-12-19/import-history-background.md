# "Nhập lịch sử" chạy nền

Nhánh `feat/import-history-background`, tách từ `main` 115237d. Tiếp theo PR #9 (`import-history-fix.md`, mục 3: việc nhập chạy trên luồng giao diện).

## Trước

`apply_settings_pick` (src/gui/modals.rs) chạy trong vòng cập nhật giao diện khi nhận `GuiEvent::SettingsPathPicked`. Trên luồng giao diện, nó:
- chép và nâng cấp nguồn, rồi ghi DB tài khoản (mỗi nguồn một giao dịch);
- mở lại DB để nạp lịch sử vào danh sách hội thoại (`load_history_into_threads`).

Với lịch sử lớn, cửa sổ đứng hình nhiều giây.

## Sau

Làm theo mẫu "nhập bản sao lưu" (`BackupImportFinished`) đã có:

- `src/history_import.rs` (mới):
  - `run(src, db_path)`: gọi `import_history_from_path`, rồi đọc lại mọi hội thoại của tài khoản (`hydrate_threads` từ danh sách rỗng, `PRELOAD_MSGS` tin mỗi hội thoại).
  - `spawn(...)`: chạy `run` trên luồng `history-import` và gọi callback đúng một lần. Callback vẫn được gọi khi việc nhập panic ("Việc nhập lịch sử kết thúc ngoài dự kiến") và khi không tạo được luồng.
- `GuiEvent::HistoryImportFinished { uin, epoch, result }`. Sự kiện được thêm vào `changes_message_data`, để hội thoại đang mở được vẽ lại.
- `start_history_import` (modals.rs):
  - giao diện chỉ đặt cờ `history_import_in_flight`, báo "Đang nhập lịch sử từ …" rồi gọi `spawn`;
  - mỗi lúc chỉ cho một lần nhập; hai nút chọn tệp/thư mục nhập bị bỏ qua khi đang nhập.
- `finish_history_import`:
  - xoá cờ;
  - nếu tài khoản và epoch vẫn khớp: gộp hội thoại bằng `merge_thread_into`, xoá bộ nhớ tạm hydrate/lịch sử cục bộ như sau khi nhập bản sao lưu, `persist_threads_async`, rồi báo số tin;
  - nếu đã đổi tài khoản: chỉ báo đã nhập vào tài khoản lúc bắt đầu, không đụng danh sách hiện tại;
  - lỗi: hiện "⚠️ Lỗi nhập lịch sử: …" như trước.
- Chặn hai chiều với "Xoá dữ liệu cục bộ". Trước đây giao diện bị khoá nên hai việc không thể chạy cùng lúc. Giờ chúng có thể, và việc nhập có thể ghi lại lịch sử vào DB vừa xoá. Vì vậy đang nhập thì không cho xoá, đang xoá thì không cho nhập, mỗi trường hợp có thông báo tiếng Việt.

Không đổi `src/store.rs`, schema hay luồng mã hoá. Không dùng `with_account_storage_lock`, giống nhập bản sao lưu: khoá này cũng được lấy ở những đường có thể chạy trên luồng giao diện, và giữ nó suốt lúc nhập sẽ làm đứng giao diện. Các lần ghi đồng thời từ hàng đợi lưu (`PersistBatch`) dựa vào khoá SQLite và `busy_timeout` 5 s, như trước.

## Kiểm thử

`tests/history_import_background.rs`, 5 ca:
- `run` nhập và trả lại hội thoại vừa nhập kèm tin nhắn;
- `spawn` chạy trên luồng `history-import`, báo đúng một lần;
- lỗi được giao lại bằng tiếng Việt;
- kiểm mã nguồn: `gui.rs`/`modals.rs` không gọi `store::import_history_from_path`, cả hai nút đi qua `start_history_import`;
- chặn hai chiều nhập ↔ xoá dữ liệu.

Đỏ trước khi sửa: chưa có module `history_import` (không biên dịch được). Trên `main`, `modals.rs:2907` gọi `crate::store::import_history_from_path` trực tiếp, nên ca kiểm mã nguồn hỏng.

Kết quả:
- `python -B scripts/check_invariants.py`: 0 vi phạm.
- `cargo clippy --all-targets -- -D warnings`: 0 cảnh báo.
- `cargo test --locked --no-fail-fast`: 202 bộ, 1761 đạt, 0 lỗi, 11 bỏ qua (có sẵn). Lần chạy đầu, một test có sẵn (`group_privacy_toggle_regressions::reads_wait_for_the_wipe_and_duplicate_wipes_are_refused`) hỏng: nó tìm `if self.local_wipe_pending {` trong 400 byte trước lệnh gửi `WipeLocalData`, và nhánh chặn nhập mới đẩy dòng đó ra ngoài. Đã đổi thứ tự hai nhánh (kiểm nhập trước) thay vì sửa test cũ.

## Chưa kiểm được

- Chưa chạy app thật để thấy giao diện không đứng hình (sandbox không có màn hình). Phần giao diện chỉ được kiểm bằng kiểm mã nguồn và biên dịch.
- Thoát app khi đang nhập: luồng nền bị dừng giữa chừng, SQLite tự rollback giao dịch đang mở; thư mục tạm còn lại được dọn sau 1 ngày (PR #9).
- Xoá một hội thoại trong lúc nhập: nếu hội thoại đó có trong nguồn thì nó có thể xuất hiện lại. Chấp nhận được, vì người dùng đang yêu cầu nhập chính dữ liệu đó.

## Bổ sung: chặn "Xoá tài khoản đã lưu" khi đang nhập nền

Nhánh `fix/block-account-delete-during-import`, tách từ `main` ee6107f.

Lỗ hổng: sau PR #19, người dùng có thể bấm xoá tài khoản đã lưu trong lúc việc nhập còn ghi DB của tài khoản đó. Có hai nút xoá: Cài đặt → tài khoản đã lưu, và màn hình đăng nhập. Việc nhập sẽ tạo lại `<uin>_history.db` sau khi đã xoá.

Cách sửa: chặn ở tầng thấp nhất, không chỉ ở hai nút.
- `history_import` giữ một sổ ghi các DB đang được nhập, khớp theo tên tệp `<uin>_history.db`.
  - `spawn` đăng ký trước khi tạo luồng và gỡ sau khi callback trả về, nhờ guard `RunningImport` nên vẫn gỡ khi panic.
  - `begin_import` công khai để test giả lập một lần nhập đang chạy.
- `account_manager::delete_saved_account_in` kiểm sổ ghi trước khi xoá bất kỳ tệp nào và trả lỗi "Đang nhập lịch sử vào tài khoản này; hãy chờ nhập xong rồi xoá tài khoản".
  - Cả hai nút trong `modals.rs` đều đã hiện lỗi của hàm này thành thông báo, nên không cần sửa giao diện.
  - Mọi nơi gọi khác (TUI…) cũng được chặn.

Không đụng `persist_queue`/`on_exit` (phiên P10), schema hay luồng mã hoá.

Kiểm thử: `tests/account_delete_during_import.rs`, 4 ca:
- xoá bị từ chối và không tệp nào bị đổi, xoá được sau khi lần nhập kết thúc;
- nhập vào tài khoản khác không chặn;
- `spawn` thật chặn đến lúc báo xong rồi tự gỡ;
- cả hai nút đi qua `delete_saved_account`.

Đỏ trên `main` ee6107f: ca `spawn` báo "the import is still registered when it reports", tức xoá vẫn chạy trong lúc nhập; hai ca dùng `begin_import` không biên dịch được.

Kết quả:
- `check_invariants`: 0 vi phạm.
- `cargo clippy --all-targets -- -D warnings`: 0 cảnh báo.
- `cargo test --locked --no-fail-fast`: 212 bộ, 1853 đạt, 0 lỗi, 12 bỏ qua.
- Clippy cho đích windows-gnu: không chạy được, vì sandbox không có trình biên dịch C mingw mà các crate C cần. Mã mới không có `cfg` theo hệ điều hành. CI `windows-latest` sẽ kiểm.
