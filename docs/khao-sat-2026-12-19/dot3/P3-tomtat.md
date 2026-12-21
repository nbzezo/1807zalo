Việc: P3 – Migration có phiên bản cho mọi bảng (D3)
Nhánh: perf/dot3-p3 (tách từ: main 503299e), đã gộp perf/dot3-p1 (PR #7, c306d3f) bằng merge. **Phải merge sau PR #7.**
Tệp đã đổi:
- src/store_migration.rs (mới): `SCHEMA_VERSION = 10`, bảng bước `STEPS`, `step_applies`, `needs_backup`, `MigrationReport`, sao lưu (`ensure_backup`, `backup_path_for`, `backup_files_for`, `remove_backups_for`), `migrate_db_file`, `prepare_account_db`, `is_current`
- src/store.rs: `MessageStore::migrate()` (đường nhanh chỉ đọc `user_version`), `run_ladder` (một `BEGIN IMMEDIATE`), `create_current_schema`, `apply_step` (các bước v1…v9 cũ giữ nguyên nội dung, thêm v10); trường `db_path`
- src/labels.rs, src/outbox.rs, src/personal_notes.rs, src/personal_tasks.rs, src/scheduler.rs: biến thể `apply_schema` không tự mở transaction; `open_scheduler_db` chỉ tạo bảng khi DB chưa hiện hành
- src/gui/worker.rs: `prepare_account_storage` chạy trong `spawn_blocking` ở 3 chỗ kích hoạt (khởi động có phiên, chuyển tài khoản, đăng nhập mới); "Xoá dữ liệu cục bộ" xoá cả bản sao lưu
- src/account_manager.rs, src/tui.rs: xoá tài khoản / dọn tệp gốc cũ / xoá lịch sử TUI xoá cả bản sao lưu
- src/lib.rs
Kiểm thử đã thêm/đổi:
- tests/schema_ladder_regressions.rs (14 ca, mới): DB cũ ở mỗi mốc v0…v8 nâng lên đúng schema của DB mới và giữ dòng; DB v9 như bản phát hành trước nhận đủ bảng/cột muộn; chạy lại không làm gì (và đường nhanh không tạo lại bảng); bước lỗi giữa chừng rollback toàn bộ (cả bước 7, 8 và bảng phụ), không mất dòng; sao lưu được tạo trước bước viết lại, đúng trạng thái cũ, gồm dữ liệu trong WAL, ở journal DELETE; nâng chỉ-schema không sao lưu; sao lưu lỗi thì huỷ nâng cấp, không để lại tệp tạm; bước luôn lỗi không chép lại bản sao; xoá tài khoản / dọn gốc xoá đúng bản sao (cả `-wal`, `-shm`, tệp tạm), không đụng tài khoản khác.
- tests/personal_notes.rs: ca `schema_is_idempotent_and_initialized_before_current_version_fast_path` bỏ phần dò chuỗi nguồn (khoá đúng cấu trúc cũ mà P3 phải đổi), thay bằng kiểm hành vi: DB v9 thiếu bảng ghi chú được tạo lại trước đường nhanh và lưu/đọc được. **Đây là sửa test có sẵn, cần chủ dự án xem.**
- tests/canonical_group_id_regressions.rs, tests/storage_isolation_regressions.rs: khẳng định `user_version` sau khi nâng từ 9 → 10.
Kết quả:
  check_invariants.py: đạt, 0 vi phạm (P3-invariants.txt). Lần đầu vượt R6 (thêm 7 chú thích `//`); đã chuyển thành doc comment hoặc bỏ.
  cargo test --locked --no-fail-fast: 1692 đạt / 0 lỗi / 10 bỏ qua sau khi gộp P1 (P3-test.txt). Trước khi gộp P1: 1683. Mốc trước P3: 1669 đạt (suy ra: tổng trừ 14 ca mới; không chạy lại trên main).
  cargo clippy --all-targets -D warnings: 0 cảnh báo (P3-clippy.txt; mốc 0).
  Đỏ trước khi sửa: P3-red.txt (giai đoạn 1: chưa có API; giai đoạn 2: khung API giữ hành vi cũ, 10/11 ca đỏ).
Bảng kiểm kê: P3-kiem-ke.md. Thiết kế: P3-thiet-ke.md.
Phản biện độc lập (subagent, chỉ đưa mã): không thấy lỗi mất dữ liệu hay rollback. 5 điểm, xử lý:
  1. Bước luôn lỗi → mỗi lần mở chép lại cả DB: đã sửa (dùng lại bản sao cùng phiên bản) + test.
  2. Chép trong khi giữ khoá ghi có thể làm luồng khác quá `busy_timeout` 5 s: đã sửa (chép ngoài khoá ghi, kết nối chỉ đọc riêng, đọc lại phiên bản trong khoá). Đánh đổi ghi ở thiết kế mục 3.
  3. Sao lưu lỗi (đĩa đầy…) thì không mở được lịch sử: giữ nguyên, có chủ đích; xem câu hỏi 2.
  4. Bản sao có thể sót sau khi xoá (`-wal`/`-shm`, bản sao của `zalo_history.db` gốc): đã sửa (bản sao chuyển journal DELETE; mẫu xoá gồm tệp phụ; dọn gốc và TUI xoá bản sao) + test. Test còn bắt thêm một lỗi thật của tôi: `rename` hỏng để lại tệp tạm, đã sửa.
  5. Nhập lịch sử (`import_history_from_path`) mở tệp nguồn của người dùng bằng `MessageStore::open`, nên nâng cấp tại chỗ và giờ đặt thêm `.vN.bak` cạnh tệp nguồn: hành vi nâng cấp tại chỗ **có từ trước** (v≤8 bị viết lại, không sao lưu; v9 bị thêm bảng nhãn/ghi chú). Không sửa trong P3; đề xuất việc sau: chép nguồn ra tệp tạm rồi mới nâng.
  Các ý nhỏ ghi nhận, không sửa: `open_scheduler_db` không đặt `busy_timeout` (có từ trước); `outbox_meta` mới hơn không còn bị kiểm ở DB v10 (chỉ xảy ra nếu đổi `OUTBOX_SCHEMA_VERSION` mà không thêm bước thang; đã ghi ở doc của hằng); `db_stats` không tính bản sao; quyền tệp của bản sao theo thư mục (Windows kế thừa ACL).
Khác với kế hoạch:
- FTS và tombstone vẫn ngoài thang, chạy `IF NOT EXISTS` mỗi lần mở (giữ A1, như yêu cầu).
- Các lời gọi lười `ensure_script_schema`, `ensure_draft_reminder_schema`, `ensure_edit_history_schema`, `storage_meta` trong từng hàm vẫn giữ, vì còn đường `open_no_migrate` (MCP, tra cứu nền) không qua thang.
- `Labels::migrate_legacy` (nhãn từ cài đặt vào DB) không đổi: đó là di chuyển dữ liệu theo tài khoản, có dấu trong bảng, đang chạy ở luồng giao diện (thuộc P4).
Quyết định: tăng `user_version` 9 → 10. Bản app cũ (≤ 0.13.x) mở DB đã nâng sẽ báo "Phiên bản dữ liệu mới hơn ứng dụng", như mọi lần tăng trước. Không tăng thì không có mốc để bỏ việc tạo bảng mỗi lần mở mà không thêm cờ ngoài `user_version`. Bước 10 chỉ thêm bảng; ai cần quay về bản cũ có thể đặt `PRAGMA user_version = 9`.
Phối hợp với P1 (đã gộp):
- P1 không thêm bước vào thang: nó thay trigger `messages_fts_au` (thêm `WHEN`) mỗi lần mở qua `ensure_fts_update_trigger`, được gọi trong `ensure_fts_schema`. `MessageStore::migrate` gọi `ensure_fts_schema` ở cả nhánh chạy thang lẫn đường nhanh, nên trigger mới được áp ở mọi lần mở. `SCHEMA_VERSION` vẫn 10.
- Gộp tự động `src/store.rs`; gộp tay `dot3-tien-do.md` (giữ cả dòng P1 và P3). Sau gộp ba lệnh kiểm tra xanh.
- Về sau, thay đổi schema của các module trong thang phải thêm bước mới (xem doc của `src/store_migration.rs`).
Thay đổi hành vi người dùng thấy được:
- Lần đầu mở bản mới với DB < v9: có tệp `accounts/<uin>_history.db.v<N>.bak` (cỡ bằng DB) cạnh DB; bị xoá khi xoá tài khoản hoặc xoá dữ liệu cục bộ.
- Nâng cấp lỗi khi kích hoạt tài khoản: dòng trạng thái "⚠️ Không nâng cấp được dữ liệu của tài khoản này; lịch sử có thể chưa hiện đủ."
- Không hạ cấp được về bản ≤ 0.13.x mà không sửa tay `user_version`.
Chưa kiểm được:
- Chạy app thật trên Windows (thời gian sao lưu DB lớn trên ổ chậm, khoá tệp của phần mềm diệt virus khi đổi tên).
- Chưa đo thời gian `MessageStore::open` trước/sau (lợi ích dự kiến: bỏ 4 hàm tạo schema, 2 transaction mỗi lần mở DB hiện hành).
- Vẫn có thể có lần mở trên luồng giao diện tới trước bước kích hoạt và tự chạy thang (cùng mã, an toàn, nhưng chặn giao diện trong lúc sao lưu/nâng). Bước kích hoạt chạy trước khi nạp danh sách hội thoại nên khả năng này thấp.
Quyết định của chủ dự án:
1. Tăng `user_version` lên 10: đồng ý.
2. Sao lưu lỗi thì chặn nâng cấp: giữ chặt.
3. Sửa test trong `tests/personal_notes.rs`: chấp nhận.
4. Commit + push `perf/dot3-p3`, mở PR vào `main` sau PR #7: đồng ý.
