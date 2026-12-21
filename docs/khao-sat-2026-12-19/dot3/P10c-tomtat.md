Việc: P10c – sửa 2 điểm mức thấp còn lại từ review PR #15 (P10)
Nhánh: fix/p10-wait-budget-discard (tách từ: main ee6107f)
Giao việc: phiên "Rà soát tiến độ dự án", theo chỉ đạo của chủ dự án.

Tệp đã đổi:
- `src/persist_queue.rs`
  - `wait_settled`: chờ các lô và ghi danh sách hội thoại trong **cùng một** `timeout`. Trước đây mỗi phần được chờ một `timeout` riêng: thoát 3 s có thể thành 6 s, đổi tài khoản 5 s thành 10 s. Việc ghi danh sách vẫn được khởi chạy kể cả khi các lô đã hết thời gian chờ, và hoàn tất ở nền.
  - `discard_thread_list(uin)`: chỉ bỏ hàng chờ của đúng tài khoản bị xoá dữ liệu. Số lần xoá dữ liệu (thế hệ) tính theo từng tài khoản, nên lô của tài khoản khác không bị từ chối.
- `src/gui/worker.rs`: `WipeLocalData` gọi `discard_thread_list(&cur_uin)`. Không đụng `src/gui/modals.rs`.
- `tests/p10_thread_list_flush.rs`
  - Thêm 2 ca.
  - Làm chắc các ca dựa vào thời gian thực: chờ có hạn chót bằng `wait_for` thay cho ngủ cố định; luồng tin liên tục gửi đến khi tệp được ghi; hạn chót rộng (10 s) chỉ để không treo.
- Tài liệu: `P10c-red.txt`, `P10c-test.txt`, `P10c-clippy.txt`, `P10c-invariants.txt`, `P10c-tomtat.md`; cập nhật `dot3-tien-do.md`.

Kiểm thử đã thêm (`tests/p10_thread_list_flush.rs`, nay 20 ca):
- `a_wipe_of_another_account_keeps_this_accounts_staged_list`: xoá dữ liệu tài khoản khác không làm mất hàng chờ của tài khoản này, và không từ chối lô sau của nó.
- `wait_settled_keeps_one_budget_for_the_batches_and_the_list`: các lô xong ở nửa ngân sách, khoá lưu trữ bị giữ; tổng thời gian chờ < 1,25 × ngân sách.

Kết quả:
  check_invariants.py: đạt, 0 vi phạm (P10c-invariants.txt).
  cargo test --locked --no-fail-fast: 1851 đạt / 0 lỗi / 12 bỏ qua (P10c-test.txt).
  cargo clippy --all-targets -- -D warnings: 0 cảnh báo trên Linux và trên đích x86_64-pc-windows-gnu (P10c-clippy.txt).

Đỏ trước (P10c-red.txt): 2/20 ca đỏ trên khung API giữ hành vi cũ, đúng hai ca mới. Ca ngân sách đo được 1,50 s trên ngân sách 1 s.

Kiểm thử đột biến:
- bỏ điều kiện "đúng tài khoản" trong `discard_thread_list` → bị bắt (`a_wipe_of_another_account…`);
- cho phần ghi danh sách một ngân sách mới → bị bắt (`wait_settled_keeps_one_budget…`).
- Thế hệ theo từng tài khoản chỉ có tác dụng trong khe chạy đua giữa xoá dữ liệu và `write_from`. Chưa kiểm được bằng test, giống M6 của P10.

Thay đổi hành vi người dùng thấy được:
- Thoát hay đổi tài khoản không chờ quá ngân sách (3 s / 5 s) nữa.
- Xoá dữ liệu trên máy của một tài khoản không làm mất bản xem trước chờ ghi của tài khoản khác.

Chưa kiểm được: chạy thật trên Windows (chỉ chạy clippy cho đích windows-gnu; test Windows MSVC do CI chạy).

Chờ duyệt để commit: có
