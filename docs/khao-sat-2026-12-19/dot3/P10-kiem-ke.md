# P10 – Kiểm kê: `threads.json` so với SQLite

Nhánh `perf/dot3-p10`, tách từ `main` ade2c9a. Mã đọc lúc kiểm kê: `src/chat.rs`, `src/store.rs`, `src/persist_queue.rs`, `src/gui/worker.rs`, `src/tombstone.rs`, `src/background_accounts.rs`, `src/history_sync.rs`.

## 1. Hai nơi lưu

| Nơi | Tệp / bảng | Nội dung |
|---|---|---|
| JSON | `accounts/<uin>_threads.json` (`account_manager::threads_snapshot_path`) | Mảng `Thread` theo **thứ tự danh sách** của giao diện, đã qua `chat::thread_summary` (bỏ `messages`). Bỏ các hội thoại đã đóng (`closed_thread_ids_for`). |
| JSON tạm | `accounts/<uin>_threads.<STARTUP_SNAPSHOT_EXTENSION>` (`pending_threads_snapshot_path`) | Bản JSON đang được nhập vào SQLite lúc kích hoạt tài khoản (`load_gui_thread_summaries`). |
| SQLite | `threads` (8 cột) | `thread_id`, `name`, `is_group`, `last_ts`, `vanish_duration_sec`, `vanish_started_at_sec`, `last_read_msg_id`, `contact_name`. |
| SQLite | `thread_vanish` | `thread_id`, `duration_sec`, `started_at_sec` (bảng phụ của vanish, DB cũ). |
| SQLite | `thread_cuts` (+ `deleted_messages`) | Dấu xoá. "Hội thoại đã đóng" = có `hide_empty = 1` và không còn tin (`tombstone::closed_pred_sql`). Đây là `closed_threads` trong yêu cầu. |
| SQLite | `messages` | Tin mới nhất của hội thoại dựng lại `preview`, `time`, `last_message_*` (`hydrate_thread_summaries`). |

## 2. Bảng trường

Cột "SQLite" ghi nơi SQLite giữ cùng thông tin. "—" nghĩa là **chỉ JSON giữ**.

| Trường `Thread` (JSON) | SQLite | Ghi chú |
|---|---|---|
| `id` | `threads.thread_id` | Nhóm được chuẩn hoá (`canonical_group_id`, `prefixed_numeric_group_id`) khi ghi vào SQLite. JSON giữ ID như giao diện. |
| `name` | `threads.name` | SQLite có quy tắc chọn tên riêng (mục 4.1). |
| `is_group` | `threads.is_group` | SQLite lấy `MAX` (một lần là nhóm thì mãi là nhóm). |
| `preview` | suy ra từ `messages` (tin mới nhất, cắt 512 ký tự) | JSON giữ cả preview khi tin đã bị xoá khỏi DB hoặc chưa từng vào DB. |
| `time` | suy ra từ `messages.ts` (`clock::message_time`) | |
| `avatar` | — | Chỉ JSON. Mất thì hiện ảnh mặc định đến khi tải lại danh bạ. |
| `messages` | `messages` | Luôn rỗng trong JSON (từ v0.13, `thread_summary`). Bản JSON cũ còn tin được `ingest_startup_snapshot` nhập vào SQLite. |
| `vanish.duration_sec` | `threads.vanish_duration_sec`, rồi `thread_vanish.duration_sec` | `skip_serializing_if = None`. |
| `vanish.started_at_sec` | `threads.vanish_started_at_sec`, rồi `thread_vanish.started_at_sec` | |
| `unread.last_seen_id` | `threads.last_read_msg_id` | Điểm đã đọc; SQLite chỉ cho tiến (`merged_read_point_sql!`). |
| `unread.unread_ids` | — (tính lại được từ `messages` + `last_read_msg_id` qua `list_unread_threads`, nhưng giao diện không làm vậy khi khởi động) | |
| `unread.mention_ids` | — | |
| `unread.muted`, `unread.muted_until` | — | Tắt thông báo. Máy chủ gửi lại khi đồng bộ cài đặt. |
| `unread.marked_unread` | — | "Đánh dấu chưa đọc". |
| `unread.fresh`, `unread.settings_fresh` | không ghi (`serde(skip)`) | |
| `presentation.last_message_ts` | `threads.last_ts` (lấy `MAX`) và `messages.ts` | `persist_threads_inner` ghi `max(ts tin, last_message_ts)`. |
| `presentation.last_message_id` | suy ra từ `messages.msg_id` | |
| `presentation.last_sender`, `last_sender_id`, `last_outgoing` | suy ra từ `messages.sender_name/sender_id/is_outgoing` | |
| `presentation.contact_name` | `threads.contact_name` | Tên lấy từ danh bạ thắng tên khác. |
| `presentation.pinned` | — | Ghim hội thoại. Máy chủ gửi lại (`get_pinned`). |
| `presentation.muted` | — | |
| `presentation.hidden` | — | Ẩn hội thoại. |
| `presentation.posting_restricted` | — | |
| `presentation.members` (`id`, `name`, `avatar`, `role`) | — | Thành viên nhóm mẫu cho ảnh ghép. |
| `presentation.member_count` | — | Chỉ `totalMember` của máy chủ. |
| `presentation.is_oa`, `is_friend` | — | |
| thứ tự trong mảng | — | SQLite chỉ sắp theo `last_ts`. Thứ tự danh sách (kể cả ghim) chỉ có ở JSON. |

**Kết luận bảng trường.** SQLite chỉ giữ đủ **8 trường** để dựng một dòng danh sách tối thiểu (ID, tên, nhóm, mốc thời gian, vanish, điểm đã đọc, tên danh bạ) cộng phần suy ra từ tin mới nhất. **14 trường** chỉ JSON giữ: `avatar`, `unread_ids`, `mention_ids`, `unread.muted`, `muted_until`, `marked_unread`, `pinned`, `presentation.muted`, `hidden`, `posting_restricted`, `members`, `member_count`, `is_oa`, `is_friend`; cộng **thứ tự danh sách**. Bỏ JSON hôm nay sẽ làm mất các trường đó đến khi máy chủ gửi lại, và một số (ẩn, đánh dấu chưa đọc, thứ tự) có thể không bao giờ được gửi lại.

## 3. Nơi ghi và nơi đọc

### 3.1 Ghi JSON

| Nơi | Hàm | Cùng giao dịch với SQLite? | Lỗi |
|---|---|---|---|
| Luồng `persist-threads` (giao diện) | `persist_queue::write_from` → `chat::write_threads_cache_for` | Không. Sau `COMMIT` của `persist_threads`, trong cùng khoá `with_account_storage_lock`. | **Bỏ qua** (`let _ = write_private_atomic`). |
| Xoá hội thoại | `persist_queue::delete` → `write_thread_list` | Ghi **trước** `COMMIT` (trong `before_commit`); lỗi ghi JSON thì rollback. | Trả lỗi. |
| Lượt thăm dò tin (`poll`) | `worker.rs` `persist_poll_result_if_current` → `persist_account_threads_and_summary` | Không; SQLite rồi JSON. | JSON bỏ qua. |
| Đồng bộ điện thoại (xong lượt) | `worker.rs` ~6322 `save_threads_cache_for` | Không. | Bỏ qua. |
| `history_sync` | `save_threads_cache_for` (2723, 2731, 3511, 4630) | Không. | Bỏ qua. |
| Kích hoạt tài khoản | `load_gui_thread_summaries`: ghi lại bản gọn sau khi nhập `pending` | Sau các giao dịch nhập. | Trả lỗi. |
| TUI, `tg_bridge`, `agent`, `chat.rs` 8681 | `save_threads_cache(_for)` / `persist_account_threads_and_summary` | Không. | Bỏ qua. |
| Xoá dữ liệu trên máy | `worker.rs` `WipeLocalData`: `remove_file` cả hai tệp | — | Bỏ qua. |

### 3.2 Đọc JSON

| Nơi | Hàm | Sau đó |
|---|---|---|
| Kích hoạt tài khoản GUI (khởi động, chuyển tài khoản) | `worker.rs` `load_available_gui_threads` → `load_gui_thread_summaries` | `ingest_startup_snapshot` (nhập tin cũ, tạo dòng `threads` nếu chưa có) → `hydrate_gui_thread_summaries`. Lỗi đọc → dựng từ SQLite. |
| Nạp lại có lịch sử | `load_hydrated_threads_for_account` → `load_threads_cache_for` + `hydrate_threads` | |
| Làm mới danh bạ & nhóm | `worker.rs` ~5813 `load_threads_cache_for` → `hydrate_thread_summaries` | |
| Đồng bộ điện thoại | `worker.rs` 189, `history_sync` 3370, 4531 | Đọc-sửa-ghi cả tệp. |
| MCP, `tg_bridge`, `agent`, TUI (`main.rs`) | `load_threads_cache(_for)` | |
| Tài khoản nền | `background_accounts::load_account`: đọc thẳng tệp | Chỉ lấy vỏ hội thoại (tên). |

### 3.3 Ghi SQLite `threads`

- `persist_threads_inner` (mọi lô của giao diện, poll, TUI): `upsert_thread_inner(.., with_user_state, contact_name)`.
- `persist_snapshot_thread` (nhập JSON lúc kích hoạt): chỉ khi **chưa có** dòng.
- `set_thread_read`, `upsert_thread_vanish`, `history_sync` / nhập sao lưu (`upsert_thread`, không mang vanish).
- `merge_stored_thread_metadata`: chuyển dòng "Cloud của tôi" cũ sang ID mới; `prune_invalid_empty_threads` xoá dòng rỗng không phải số.

## 4. Quy tắc ưu tiên đang có

### 4.1 Trong SQLite khi ghi (`upsert_thread_on_conn`)

- **Tên:** tên danh bạ (`contact_name`) thắng; rồi tên thật thắng tên giữ chỗ (`"Người dùng <id>"`, `"Nhóm <id>"`, `"Hội thoại <id>"`, ID trần); nếu không, giữ tên đã lưu.
- **`is_group`:** `MAX`.
- **`last_ts`:** `MAX`.
- **Vanish:** lô của người dùng (`with_user_state`) ghi đè, kể cả 0/0 = tắt; lô lịch sử giữ giá trị đã lưu.
- **Điểm đã đọc:** chỉ tiến (so số; không so được thì giữ đã lưu).

### 4.2 Lúc khởi động / chuyển tài khoản (`load_gui_thread_summaries`)

1. Đổi tên `threads.json` → tệp `pending` (nếu chưa có `pending`).
2. `ingest_startup_snapshot`: với từng hội thoại trong JSON, tạo dòng `threads` **chỉ khi chưa có** (JSON không bao giờ đè SQLite), nhập tin cũ còn trong JSON. Hội thoại đã đóng bị bỏ khỏi danh sách.
3. `hydrate_gui_thread_summaries` → `merge_stored_thread_metadata` + tin mới nhất (4.3).
4. Ghi lại JSON gọn, xoá `pending`.

Thứ tự và các trường chỉ-JSON lấy từ JSON. Hội thoại chỉ có trong SQLite được **thêm vào cuối** danh sách với tên giữ chỗ nếu thiếu tên.

### 4.3 `hydrate_thread_summaries` / `merge_stored_thread_metadata` (JSON trong RAM ⊕ SQLite)

| Trường | Ai thắng |
|---|---|
| Danh sách hội thoại | Hợp: JSON trước, rồi hội thoại chỉ có trong SQLite (trừ hội thoại đã đóng; trừ "Cloud của tôi" cũ, được gộp vào ID mới). |
| `name` | SQLite nếu `contact_name` đã lưu; nếu không, SQLite chỉ thắng khi tên RAM trống, giữ chỗ hay chung chung **và** tên SQLite không phải giữ chỗ, và RAM chưa có `contact_name`. |
| `is_group` | OR. |
| `vanish` | RAM thắng nếu đang bật; nếu không, SQLite (`threads` rồi `thread_vanish`). |
| `unread.last_seen_id` | Lớn hơn (so số) thắng; không so được thì giữ RAM. |
| `preview`, `time`, `last_message_*` | Tin mới nhất trong SQLite thắng khi `preview` RAM trống **hoặc** `ts` tin SQLite lớn hơn `last_message_ts`. |
| Các trường chỉ-JSON | JSON (SQLite không có). |

### 4.4 Mã đối soát

- `write_threads_cache_for` lọc hội thoại đã đóng theo SQLite trước khi ghi JSON: SQLite thắng về "đã xoá".
- `persist_queue::delete` ghi JSON **trước** `COMMIT` để JSON không bao giờ liệt kê hội thoại đã xoá khỏi SQLite (lệch theo chiều ngược lại – JSON thiếu hội thoại SQLite còn – được giao diện sửa khi hoàn tác).
- Đối soát của P2 (`PersistLedger`: lô đầu mỗi lượt, rồi mỗi 200 lô hay 10 phút) gửi lại **cả** hội thoại xuống SQLite; JSON lấy theo `SummaryCache`.
- `prune_invalid_placeholder_threads` khi đọc JSON; `prune_invalid_empty_threads` khi hydrate.

## 5. Chỗ lệch có thể xảy ra hôm nay

1. **Crash giữa `COMMIT` và ghi JSON** (luồng `persist-threads`): SQLite mới, JSON cũ. Lần sau: tin và tên đúng (SQLite thắng theo 4.3), nhưng ghim/ẩn/chưa đọc/ảnh của lô cuối mất.
2. **Ghi JSON lỗi** (đĩa đầy, quyền, tệp bị khoá trên Windows): lỗi bị nuốt, không log. JSON đứng yên, không ai biết.
3. **Nhiều nơi ghi cả tệp**: luồng ghi lô, `history_sync`, đồng bộ điện thoại, poll. Ai ghi sau thắng; `history_sync` đọc-sửa-ghi có thể ghi đè bản mới hơn của luồng giao diện, rồi lô kế của giao diện ghi lại.
4. **Mỗi lô ghi lại cả tệp**: với 2.000 hội thoại (~1–2 MB JSON) mỗi tin nhắn đến là một lần serialize + `fsync` + đổi tên.
5. **Tài khoản nền** đọc thẳng tệp, không qua khoá.

## 6. Dung lượng trống (D7)

- Số đo có: DB giả 200.000 tin trên cloud, `freelist` = 168 trang sau khi dựng (`do-nen.md`). Đây là DB mới dựng, không phản ánh máy dùng lâu.
- **Chưa có** số `freelist_count` / `free_percent` từ máy dùng lâu của chủ dự án (`huong-dan-do-tren-may.md` mục 2).
- Ngưỡng đã định: thu gọn chỉ khi `free_percent` ≥ 20 % **và** `free_bytes` ≥ 50 MB.
- ⇒ P10 **không** làm thu gọn. Đang chờ số đo của chủ dự án.
