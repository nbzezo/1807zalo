# P3 – Kiểm kê schema và migration (trước khi sửa)

Mốc: `main` = 503299e. Số dòng theo mốc này.

## 1. Đường mở DB và thứ tự hiện tại

`MessageStore::open(path)` = `open_no_migrate` (busy_timeout 5 s, kiểm `user_version`, PRAGMA WAL…) rồi `ensure_schema` (`src/store.rs:787-866`):

1. `supported_schema_version`: từ chối `user_version > 9` ("Phiên bản dữ liệu mới hơn ứng dụng").
2. **Mỗi lần mở, trước mọi kiểm tra phiên bản**: `labels::ensure_schema`, `outbox::ensure_schema`, `personal_notes::ensure_schema`, `personal_tasks::ensure_schema`.
3. Nếu bảng `messages` có và `user_version >= 9`: chạy `ensure_fts_schema` + `ensure_tombstone_schema_logged`, thoát (đường nhanh).
4. Ngược lại: tạo bảng lõi, thêm cột `startup_snapshot_json`, chạy sáu hàm `ensure_*` của `store.rs` (ngoài transaction), rồi `migrate_backup_schema` (một `BEGIN IMMEDIATE`, các bước v1…v9, đặt `user_version = 9`), rồi FTS + tombstone.

Không có bản sao lưu tệp DB trước bất kỳ bước nào viết lại dữ liệu.

## 2. Bảng, index, trigger theo module

| Module | Đối tượng | Hàm tạo | Khi nào chạy |
|---|---|---|---|
| `store.rs` (lõi) | `messages`, `idx_thread_ts`, `threads`, `thread_vanish`; cột `messages.startup_snapshot_json` | thân `ensure_schema` | chỉ khi `user_version < 9` hoặc thiếu `messages` |
| `store.rs` | cột `threads.vanish_duration_sec`, `vanish_started_at_sec`, `last_read_msg_id`, `contact_name` | `ensure_vanish_schema` | như trên |
| `store.rs` | `group_notes`, `group_watch`, `idx_group_watch_thread` | `ensure_group_workspace_schema` | như trên |
| `store.rs` | `saved_items`, `idx_saved_thread`, `idx_saved_due` | `ensure_saved_schema` | như trên |
| `store.rs` | `drafts`, `message_reminders`, `idx_reminders_due`, cột `message_reminders.claimed_at` | `ensure_draft_reminder_schema` | như trên **và mỗi lần gọi** 10 hàm nhắc tin (`store.rs:2796-3021`) |
| `store.rs` | `message_edits`, `idx_message_edits_msg` | `ensure_edit_history_schema` | như trên và mỗi lần `save_message_edit` |
| `store.rs` | `thread_scripts`, `thread_data`, `thread_script_logs`, `bridge_files`, `bridge_sent` + 3 index | `ensure_script_schema` | như trên và **mỗi lần gọi** 14 hàm script/KV (`store.rs:2311-2661`) |
| `store.rs` | `backup_media`, `backup_unknown_records`, `profile_owner` | bước v5 | một lần |
| `store.rs` | cột `backup_media.preview_data` | bước v6 | một lần |
| `store.rs` | trigger `clear_inactive_backup_media` | bước v7 | một lần |
| `store.rs` | `storage_meta`, cột `messages.cli_msg_id`, `idx_messages_thread_cli` | bước v8 | một lần; `storage_meta` còn được tạo lại **mỗi lần** `ensure_storage_owner` |
| `store.rs` | `messages_fts` (FTS5) + trigger `messages_fts_ai/_ad/_au` | `ensure_fts_schema` | **mỗi lần mở**, thoát sớm nếu bảng FTS đã có; cố ý không tăng `user_version` |
| `tombstone.rs` | `deleted_messages`, `thread_cuts` + 3 index, trigger `messages_tombstone_bi_v1`, `message_edits_tombstone_bi_v1`, `bridge_files_tombstone_bi_v1` | `tombstone::schema_sql` qua `ensure_tombstone_schema` | **mỗi lần mở** (`IF NOT EXISTS`), và lại trong `record_tombstones`; cố ý không tăng `user_version` (A1) |
| `labels.rs` | `shared_labels`, `shared_label_links`, `shared_label_link_label`, `shared_label_migrations` | `labels::ensure_schema` | **mỗi lần mở** |
| `outbox.rs` | `outbox_meta`, `outbox`, cột `outbox.state` | `outbox::ensure_schema` | **mỗi lần mở**; có thang riêng `outbox_meta.version` (= 2), khi đã đúng phiên bản thì chỉ đọc |
| `personal_notes.rs` | `personal_notes`, `personal_notes_board`, `personal_note_attachments`, `personal_note_reminder_deliveries`, `personal_note_stickies`, cột `personal_notes.sort_key` | `personal_notes::ensure_schema` | **mỗi lần mở**, trong một transaction riêng, kèm dò `pragma_table_info` |
| `personal_tasks.rs` | `personal_tasks`, `personal_tasks_owner`, `personal_task_related`, `personal_task_attachments`, `personal_task_save_operations`, `personal_task_reminder_deliveries` | `personal_tasks::ensure_schema` | **mỗi lần mở**, trong một transaction riêng |
| `scheduler.rs` | `scheduled_messages`, `idx_sched_status_deliver` | `init_scheduler_schema` | **mỗi lần** một hàm theo đường dẫn mở DB (`open_scheduler_db`, 10 hàm), và trong `api_mcp.rs:195` mỗi lần ghi lịch qua MCP. **Không** nằm trong `MessageStore::open` |

## 3. Migration dữ liệu đang có

| Migration | Kiểu | Ghi chú |
|---|---|---|
| v1 xoá tin `sendBubbleMessage` | một lần, theo `user_version` | viết lại dữ liệu |
| v2 `heal_sync_v2_misdecoded_rows` | một lần (cũng chạy lại cho DB ở 3, 4) | viết lại dữ liệu |
| v7 xoá `backup_media` của tin đã thu hồi | một lần | viết lại dữ liệu |
| v8 `heal_v8_duplicates_and_senders` | một lần | viết lại dữ liệu |
| v9 `migrate_v9_canonical_group_thread_ids` | một lần | viết lại dữ liệu |
| `outbox` v1 → v2 (cột `state`) | thang riêng trong `outbox_meta` | chỉ schema |
| `personal_notes.sort_key` | **mỗi lần mở**, dò cột | chỉ schema |
| `message_reminders.claimed_at` | khi `user_version < 9` và mỗi lần gọi hàm nhắc tin | thêm sau khi v9 đã có (eb11d87): DB đã ở v9 chỉ có cột nhờ lời gọi lười |
| `Labels::migrate_legacy` (nhãn từ `app_settings.json` vào DB) | theo tài khoản, dấu trong bảng `shared_label_migrations` | chạy trên luồng giao diện (`gui/shared_labels.rs:81-93`). Không phải cờ theo đường dẫn. Ngoài phạm vi P3 (thuộc P4) |
| `account_manager::migrate_legacy_history_in` | theo sự tồn tại tệp (`accounts/*_history.db`) | sao chép tệp, không đụng schema. Ngoài phạm vi |
| `data_dir::migrate_legacy_data` | chuyển thư mục dữ liệu | ngoài phạm vi |

**Cờ "đã chạy theo đường dẫn":** không có trong mã hiện tại (đề xuất cũ đã bị bác ở BAO_CAO.md dòng 117). Thiết kế mới cũng không dùng.

## 4. Hệ quả

- Mỗi `MessageStore::open` ở DB hiện hành vẫn chạy 4 hàm tạo schema (2 transaction, khoảng 20 câu `CREATE … IF NOT EXISTS`, 1 lần dò cột) trước khi tới đường nhanh.
- Đường nhanh ở v9 bỏ qua các `ensure_*` của `store.rs`: cột/bảng thêm sau khi v9 ra đời (ví dụ `claimed_at`) chỉ có nhờ lời gọi lười.
- Lịch gửi không có trong thang: một DB vừa tạo chưa có `scheduled_messages` cho tới khi một hàm lịch gửi chạy.
- Không có bản sao lưu trước các bước v1, v2, v7, v8, v9.
