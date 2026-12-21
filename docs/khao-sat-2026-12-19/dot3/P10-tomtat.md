Việc: P10 – SQLite làm nguồn chuẩn, thu gọn DB (D5, D7)
Nhánh: perf/dot3-p10 (tách từ: main ade2c9a; trước khi xin commit đã đưa các thay đổi lên main 0e5a452, có P2b (PR #13) và P8 chặng 2 (PR #14))

Tệp đã đổi:
- `src/persist_queue.rs`
  - Ô chờ danh sách hội thoại (`LIST_SLOT`) và `THREAD_LIST_FLUSH_EVERY` = 3 giây.
  - `write_from` không ghi tệp nữa mà đưa danh sách vào ô chờ (`stage_thread_list`). Lô của lần thử trước lúc xoá dữ liệu trên máy bị từ chối theo thế hệ.
  - `thread_list_flush_in`, `flush_due_thread_list(_at)`, `flush_thread_list`, `flush_thread_list_for`, `drop_thread_list_for`, `discard_thread_list`, `log_list_write_failure`.
  - `serve`: vòng lặp luồng `persist-threads` (trước nằm trong `worker.rs`), chờ bằng `recv_timeout`, và kiểm hạn giữa các việc.
  - `wait_settled` ghi ô chờ trên luồng phụ, chờ có hạn.
  - `delete` bỏ ô chờ trong bước trước `COMMIT`.
- `src/chat.rs`
  - `write_thread_list_file` trả lỗi thay vì nuốt lỗi.
  - `write_threads_cache_for` (ghi thẳng) bỏ ô chờ cũ hơn và ghi log khi lỗi.
  - `load_threads_cache_for` và `load_gui_thread_summaries` ghi ô chờ của tài khoản trước khi đọc.
- `src/gui/worker.rs`
  - Luồng `persist-threads` gọi `persist_queue::serve`.
  - `WipeLocalData` bỏ ô chờ và xoá tệp trong cùng một `with_account_storage_lock`.
- `tests/delete_thread_regressions.rs`, `tests/delete_conversation_data_regressions.rs`: hai khẳng định kiểm chữ của mã nguồn được đổi theo cấu trúc mới (`serve`, closure trước `COMMIT`). Ý kiểm giữ nguyên.
- Tài liệu: `P10-kiem-ke.md`, `P10-thiet-ke.md`, `P10-red.txt`, `P10-test.txt`, `P10-clippy.txt`, `P10-invariants.txt`, `P10-so-do.md`, `P10-dot-bien.txt`, `P10-tomtat.md`; cập nhật `dot3-tien-do.md`.

Kiểm thử đã thêm:
- `tests/p10_thread_list_flush.rs` (18 ca, tempdir vì `write_from` mở DB và tệp theo đường dẫn; các ca chạy tuần tự qua một khoá):
  - lô đưa vào ô chờ, chỉ ghi khi đến hạn;
  - nhiều lô trong một khung ghi một lần, bản mới nhất, hạn không bị dời;
  - người đọc tệp thấy bản mới; `wait_settled` ghi;
  - ghi thẳng bỏ bản chờ cũ; xoá dữ liệu trên máy bỏ bản chờ;
  - lượt mới của cùng tài khoản bỏ bản cũ; sau đăng xuất bản chờ vẫn vào tệp của chính tài khoản đó; lô của tài khoản kế ghi bản của tài khoản trước vào tệp của nó;
  - `wait_settled` có hạn khi khoá lưu trữ bị giữ;
  - ghi lỗi được log một lần, không có số tài khoản, và thử lại được;
  - lỗi SQLite không đưa gì vào ô chờ;
  - xoá hội thoại bỏ bản chờ; xoá lỗi và rollback thì giữ bản chờ;
  - `serve` thức dậy khi đến hạn lúc rảnh, ghi theo khung khi tin đến liên tục, ghi phần còn lại khi đóng hàng, và không bị hàng dồn mãi chặn;
  - `worker.rs` dùng `serve`; xoá dữ liệu bỏ ô chờ và xoá tệp trong cùng một khoá.
- `tests/p10_thread_source_rules.rs` (6 ca, SQLite `:memory:`): test đặc tả quy tắc ưu tiên hiện có (kiểm kê mục 4): tên, điểm đã đọc chỉ tiến, hội thoại chỉ có trong SQLite thêm vào cuối, bản xem trước, vanish, JSON lúc khởi động không đè dòng `threads`.
- `tests/p10_thread_list_bench.rs` (bài đo, `#[ignore]`).

Kết quả:
  check_invariants.py: đạt, 0 vi phạm (P10-invariants.txt). R15 giữ 32.
  cargo test --locked --no-fail-fast: 1775 đạt / 0 lỗi / 12 bỏ qua trên main mới (P10-test.txt; trên ade2c9a: 1760 / 0 / 12).
  cargo clippy --all-targets -- -D warnings: 0 cảnh báo (mốc ban đầu: 0) (P10-clippy.txt).

Đỏ trước (P10-red.txt):
- Khung API giữ hành vi cũ: 7/12 ca đầu đỏ.
- 5 ca xanh ngay vì ghi ngay vốn thoả chúng.
- Các ca thêm sau phản biện được xác nhận bằng đột biến.
- `p10_thread_source_rules` là test đặc tả, xanh có chủ đích.

Số đo (P10-so-do.md, release, 3 lần): phía luồng ghi, mỗi lô một tin.
- 200 hội thoại: 3,3–3,5 → 2,0–2,3 ms/lô.
- 2.000 hội thoại (tệp 1,25 MB): 6,3–7,2 → 3,0–3,6 ms/lô.
- Luồng giao diện không đổi.

Kiểm thử đột biến (P10-dot-bien.txt), 21 đột biến:
- 18 bị bắt.
- 2 tương đương:
  - M14: lần kiểm hạn thừa sau `drain`. Đã bỏ khỏi mã.
  - M9: hội thoại đã xoá vốn bị lọc vì "đã đóng".
- 1 chưa kiểm được: M6, kiểm thế hệ trong khe chạy đua giữa xoá dữ liệu và `write_from`. Cần điểm chèn trong mã.

Phản biện độc lập (subagent, chỉ đưa mã và mục đích):
- Không có deadlock; thứ tự khoá nhất quán; không lặp bận; log không chứa số tài khoản.
- Điểm 1 (rủi ro): tệp đã xoá có thể quay lại nếu một lô chen vào giữa `discard` và `remove_file`. Đã sửa: hai bước nằm trong cùng một khoá lưu trữ. Có test kiểm cấu trúc (khe chạy đua không tạo được trong test).
- Điểm 2 (rủi ro): đăng xuất hay hết hạn phiên không gọi `wait_settled`, nên bản chờ (≤ 3 giây) bị bỏ vì "lượt cũ". Đã sửa: chỉ bỏ khi có lượt mới hơn **của cùng tài khoản**; nếu không, bản chờ vẫn vào tệp của chính tài khoản đó. Có test, có đột biến M3b.
- Điểm 3 (rủi ro): lúc thoát, luồng giao diện có thể chờ khoá lưu trữ vô hạn và mở SQLite. Đã sửa: ghi trên luồng phụ, chờ có hạn; ghi chưa xong thì `wait_settled` trả `false`, nên thoát hiện cảnh báo "chưa lưu". Có test, có đột biến M10b.
- Điểm 4 (rủi ro): hàng việc dồn mãi (đồng bộ lịch sử) giữ bản chờ không ghi. Đã sửa: kiểm hạn giữa các việc. Có test, có đột biến M14b.
- Điểm 5 (nit): xoá lỗi làm mất bản chờ. Đã sửa: chỉ bỏ trong bước trước `COMMIT`. Có test, có đột biến M9b.
- Điểm 6 (nit, chưa sửa): bản chờ của tài khoản trước ghi lỗi đúng lúc tài khoản mới đưa bản của nó vào thì không được thử lại. Chỉ xảy ra khi đổi tài khoản trùng lúc đĩa lỗi.
- Điểm 7: `background_accounts` đọc thẳng tệp mà không ghi ô chờ trước. Không sao, vì nó chỉ đọc tài khoản không hoạt động.

Bảng kiểm kê: P10-kiem-ke.md.
- SQLite giữ 8 trường.
- 14 trường cộng thứ tự danh sách **chỉ có trong JSON**: ảnh, ghim, tắt thông báo, ẩn, đánh dấu chưa đọc, tập chưa đọc, nhắc tên, thành viên, số thành viên, OA, bạn bè, hạn chế gửi.
- Kiểm kê liệt kê 8 nơi ghi và 6 nơi đọc JSON.
- Quy tắc ưu tiên hiện có đã là "SQLite thắng" cho mọi trường SQLite có.

Khác với kế hoạch:
- **Không bỏ JSON, không thêm cột SQLite.** Lý do: bỏ JSON hôm nay làm mất 14 trường và thứ tự. Cần chủ dự án quyết (Q1, Q2 ở P10-thiet-ke mục 3).
- **Không làm thu gọn DB (D7).** Chưa có số `freelist_count` từ máy dùng lâu; đang chờ số đo của chủ dự án. Ngưỡng: `free_percent` ≥ 20 % và `free_bytes` ≥ 50 MB.
- Vòng lặp luồng ghi chuyển từ `worker.rs` sang `persist_queue::serve` để test được hẹn giờ thật.
- Không đổi `upsert_thread_on_conn` / `upsert_thread_vanish_on_conn`, nên giữ nguyên cách gọi qua `cached_execute` của PR #13.
- P8 chặng 2 (PR #14) chuyển phần xử lý lệnh sang `handle_worker_cmd`. Hai chỗ sửa ở `worker.rs` (`serve`, khoá chung lúc xoá dữ liệu) được áp lại vào cấu trúc mới.

Thay đổi hành vi người dùng thấy được:
- Bình thường: không có.
- Khi ứng dụng bị giết đột ngột: `threads.json` có thể thiếu tối đa 3 giây thay đổi của các trường chỉ-JSON (ghim, ẩn, chưa đọc…). Tin, tên và điểm đã đọc nằm trong SQLite, không mất.
- Lúc thoát, nếu không ghi kịp danh sách trong 3 giây, ứng dụng hiện cảnh báo "chưa lưu" có sẵn.

Chưa kiểm được:
- Trên Windows: thời gian ghi tệp và cảnh báo lúc thoát.
- M6 (khe chạy đua lúc xoá dữ liệu).
- Số `freelist` trên máy thật.

Việc đề xuất sau P10:
- `SummaryCache::update` sao chép cả danh sách mỗi lô; chỉ nên dựng danh sách khi ghi tệp.
- Gom các nơi ghi thẳng khác (`history_sync`, poll, đồng bộ điện thoại) về hàng ghi.

Câu hỏi cho chủ dự án: Q1–Q4 ở P10-thiet-ke mục 3. Đã trả lời (2026-12-21): giữ khoảng gộp 3 giây, chưa bỏ JSON; Q4 (thu gọn DB) vẫn chờ số đo.

Chờ duyệt để commit: có
