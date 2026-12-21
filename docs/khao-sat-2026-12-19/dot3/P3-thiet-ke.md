# P3 – Thiết kế thang `user_version` cho mọi bảng

## 1. Mục tiêu

- Mọi bảng (lõi, nhãn, hộp thư đi, ghi chú, công việc, lịch gửi) được tạo hoặc nâng cấp **chỉ** qua thang `user_version`.
- DB đã ở phiên bản hiện hành: lần mở không chạy câu tạo schema nào của các module trên (chỉ còn FTS và tombstone, xem mục 5).
- Sao lưu tệp DB **trước** bước viết lại dữ liệu.
- Chạy một lần khi kích hoạt tài khoản, ở luồng nền. Không có cờ theo đường dẫn: dấu duy nhất là `PRAGMA user_version` nằm **trong** tệp DB, nên DB bị xoá rồi tạo lại hay nhiều kết nối `:memory:` đều đúng.

## 2. Thang

`src/store_migration.rs` giữ siêu dữ liệu của thang; phần áp dụng nằm ở `MessageStore::apply_step` (`src/store.rs`) vì các hàm vá dữ liệu là riêng tư ở đó.

| Bước | Tên | Viết lại dữ liệu | Nội dung |
|---|---|---|---|
| 1 | `drop_send_bubble_rows` | có | như cũ |
| 2 | `heal_sync_v2_rows` | có | như cũ; cũng chạy lại cho DB ở 3 hoặc 4 (giữ nguyên điều kiện cũ) |
| 5 | `backup_tables` | không | như cũ |
| 6 | `backup_preview_column` | không | như cũ |
| 7 | `clear_recalled_backup_media` | có | như cũ |
| 8 | `client_ids_and_dedupe` | có | như cũ |
| 9 | `canonical_group_ids` | có | như cũ |
| **10** | `aux_tables_in_ladder` | không | mốc: từ đây mọi bảng của nhãn, hộp thư đi, ghi chú, công việc, lịch gửi đã có. Bảng được tạo bởi `create_current_schema` (dưới) |

Mỗi lần chạy thang (khi `user_version < 10` hoặc thiếu bảng `messages`):

1. Nếu DB là tệp, đã có `messages` và còn bước "viết lại dữ liệu" chưa chạy: sao lưu (mục 3), **ngoài** khoá ghi. Lỗi sao lưu → dừng, DB giữ nguyên.
2. `BEGIN IMMEDIATE`, đọc lại `user_version`. Nếu đã hiện hành và có `messages`: không làm gì (kết nối khác vừa nâng xong). Nếu phiên bản đổi so với lúc sao lưu mà vẫn cần sao lưu: báo lỗi để lần sau làm lại.
3. `create_current_schema`: mọi câu `CREATE … IF NOT EXISTS` / `ADD COLUMN` có dò cột của lõi, sáu hàm `ensure_*` của `store.rs`, `labels`, `outbox` (kèm thang riêng `outbox_meta`), `personal_notes`, `personal_tasks`, `scheduler`. Các hàm module được tách thành biến thể không tự mở transaction (`apply_schema`), vì SQLite không lồng `BEGIN`.
4. Các bước áp dụng được, theo thứ tự.
5. `user_version = 10`, `COMMIT`. Bất kỳ lỗi nào ở 3–5 → `ROLLBACK`: không mất dữ liệu, không nửa vời (kể cả bảng phụ).

Sau thang (và ở đường nhanh): `ensure_fts_schema` và `ensure_tombstone_schema_logged`, giữ nguyên như cũ.

## 3. Sao lưu

- Chỉ khi DB là tệp (không `:memory:`), đã có bảng `messages`, và có bước viết lại dữ liệu sắp chạy (tức là `user_version < 9`). Nâng v9 → v10 chỉ thêm bảng nên không sao lưu.
- Tệp: `<tên DB>.v<phiên bản cũ>.bak` cạnh DB, ví dụ `accounts/123_history.db.v8.bak`.
- Cách chép: SQLite backup API, một bước (`step(-1)`), từ một kết nối **chỉ đọc riêng** (một giao dịch đọc nên là ảnh chụp nhất quán, gồm dữ liệu còn trong WAL, giữ rowid cho FTS). Ghi ra tệp tạm riêng cho mỗi lần gọi (`.bak.part-<pid>-<n>`), xong mới đổi tên; lỗi thì xoá tệp tạm. Bản sao được chuyển sang journal `DELETE`.
- Sao lưu **ngoài** khoá ghi: chép cả tệp lớn trong khi giữ `BEGIN IMMEDIATE` sẽ làm các luồng ghi khác hết `busy_timeout` 5 giây. Đánh đổi: tin ghi trong khoảng giữa lúc chép xong và lúc bắt đầu nâng cấp không có trong bản sao (DB thật vẫn giữ chúng). Ghi chú: SQLite không cho sao lưu từ chính kết nối đang giữ giao dịch ghi (báo `SQLITE_BUSY`).
- Đã có bản sao cho cùng phiên bản thì **dùng lại**, không chép lại: một bước luôn lỗi sẽ không chép toàn bộ lịch sử ở mỗi lần mở.
- Không tự xoá bản sao sau khi nâng xong (để còn đường quay lại). Bản sao (kể cả tệp tạm, `-wal`, `-shm`, `-journal` đi kèm) **bị xoá cùng** khi xoá tài khoản (`delete_saved_account_in`), khi "Xoá dữ liệu cục bộ" (`WipeLocalData`, GUI và TUI), và khi dọn tệp gốc cũ (`remove_legacy_shared_caches_in`), vì nó chứa lịch sử chat.

## 4. Chạy khi kích hoạt tài khoản, ở luồng nền

`store_migration::prepare_account_db(uin)` mở DB của tài khoản và chạy thang, trả `MigrationReport { from, to, backup }`. Gọi trong `spawn_blocking` ở ba chỗ kích hoạt của worker:

- khởi động với phiên đã lưu (trước khi nạp hội thoại khởi động);
- chuyển tài khoản (đầu khối `spawn_blocking` nạp hội thoại);
- đăng nhập mới (ngay sau `install_login`).

Lỗi: ghi log tiếng Anh và báo dòng trạng thái tiếng Việt. Mọi `MessageStore::open` vẫn chạy thang nếu gặp DB cũ (an toàn khi lần mở đầu tiên tới trước bước kích hoạt); `BEGIN IMMEDIATE` + đọc lại phiên bản bảo đảm chỉ một kết nối thực sự nâng.

`open_scheduler_db` chỉ tạo `scheduled_messages` khi DB chưa hiện hành (DB chưa đi qua thang); DB hiện hành thì không chạy gì.

## 5. Giữ nguyên có chủ đích

- FTS (`ensure_fts_schema`) và tombstone (`ensure_tombstone_schema_logged`) vẫn chạy mỗi lần mở, `IF NOT EXISTS`, không tăng `user_version` (A1). Lý do của A1 vẫn đúng: trigger là SQL thuần, phải sống cả khi bản app cũ mở DB.
- Các lời gọi lười `ensure_script_schema`, `ensure_draft_reminder_schema`, `ensure_edit_history_schema`, `ensure_storage_owner` trong từng hàm: giữ, vì có đường `open_no_migrate` (tra cứu nền, MCP) không đi qua thang. Bỏ chúng là việc sau, khi mọi đường mở đều qua thang.
- `api_mcp.rs:195` gọi `init_scheduler_schema` trong transaction ghi lịch: giữ (đường MCP cố ý dùng `open_no_migrate_checked`).

## 6. Quyết định: tăng `user_version` lên 10

Hệ quả: bản app ≤ 0.13.x mở DB đã nâng sẽ báo "Phiên bản dữ liệu mới hơn ứng dụng" (giống mọi lần tăng trước, v1…v9). Cân nhắc:

- Không tăng thì không có mốc nào để đường nhanh biết "bảng phụ đã có"; phải dùng một cờ khác ngoài `user_version`, trái yêu cầu P3.
- Bước 10 chỉ thêm bảng, không đổi dữ liệu; nhưng SQLite không có cách "tương thích ngược một phần" với `user_version`.
- Không sao lưu cho v9 → v10 (chỉ thêm bảng). Người cần quay về bản cũ có thể đặt `PRAGMA user_version = 9` bằng tay; bản cũ vẫn đọc được mọi bảng nó biết. Ghi vào báo cáo; không làm công cụ hạ cấp.

**Chọn tăng lên 10.** Ghi thành câu hỏi để chủ dự án xác nhận ở báo cáo.

## 7. Phối hợp với P1

P1 cần migration "xoá rồi tạo lại `messages_fts_au` có `WHEN`". Cách ghép vào thang:

- thêm `Step { version: 11, rewrites_data: false, name: "fts_update_trigger_when" }` vào `STEPS`, một nhánh `11 =>` trong `MessageStore::apply_step`, và `SCHEMA_VERSION = 11`;
- bước đó phải **không làm gì khi chưa có `messages_fts`** (FTS được tạo sau thang; DB mới sẽ có trigger mới từ `ensure_fts_schema`), và không được làm hỏng cả thang khi FTS5 lỗi (FTS hiện chỉ ghi log khi lỗi);
- không đổi chữ ký `ensure_fts_schema(conn: &Connection)`; P3 không sửa hàm này.

Điểm có thể xung đột: hằng `SCHEMA_VERSION` và mảng `STEPS` (`src/store_migration.rs`), khối `match` trong `apply_step`, và hai test cũ khẳng định `user_version` sau khi nâng (`tests/canonical_group_id_regressions.rs`, `tests/storage_isolation_regressions.rs`, P3 đổi chúng sang 10). Nếu P1 vào `main` trước và đã dùng số 10, P3 đổi bước của mình thành 11 (bước 10 của P3 không phụ thuộc thứ tự).
