# Thiết kế nhóm A: ghi muộn làm sống lại dữ liệu cũ (bản 4, A1 thu hẹp)

Phạm vi: F-T10a-1, F-T10b-2, F-T10b-4 (A1); F-T7-2, F-T7-6 (A2); F-T7-1 (A3).

Bản 2 FAIL ở vòng phản biện Codex thứ hai. Hai vòng liền cùng vướng một chỗ: cơ chế đóng/mở hội thoại bằng trigger trên `threads`/`drafts` cùng cờ `reopened`. Chủ dự án chọn thu hẹp A1. Bản 3 bỏ hẳn cơ chế đó và thay bằng hai bất biến đơn giản hơn:
1. **Một tin đã xoá không bao giờ quay lại kho lưu trữ.**
2. **Một hội thoại đã xoá chỉ hiện lại khi trong kho có tin.**

Không còn trigger trên `threads`, `drafts` hay `message_reminders`, và không còn cờ `reopened`. Ký hiệu `[Vn]` chỉ lỗi chặn số n của vòng 2.

## A1. Dấu đã xoá, thu hẹp (chỉ messages, message_edits, bridge_files)

### Bảng

Thêm hai bảng trong một migration; mọi câu nằm trong một transaction và `user_version` tăng ở cuối:
- `deleted_messages(msg_id TEXT PRIMARY KEY, thread_id TEXT NOT NULL)`.
- `thread_cuts(thread_id TEXT PRIMARY KEY, cut_ts INTEGER NULL, hide_empty INTEGER NOT NULL)`.

Ý nghĩa của `hide_empty`:
- Bằng 1 khi xoá hội thoại (`DeleteJob`) hoặc rời nhóm (`ClearKind::LeftGroup`).
- Bằng 0 khi xoá lịch sử (`ClearKind::History`): hội thoại vẫn ở trong danh sách, nháp vẫn lưu bình thường [V1].

Xoá lại cùng một hội thoại thì gộp vào dòng cũ: `cut_ts = max(cũ, mới)`, `hide_empty = max(cũ, mới)`. Dấu không bao giờ bị gỡ.

### Ghi dấu (trong chính transaction xoá)

`delete_thread_rows` nhận thêm tham số `kind`. Cùng transaction đó:
- Ghi vào `deleted_messages` id của mọi dòng `messages` thuộc hội thoại.
- Ghi thêm `held_ids`: id của các tin GUI đang giữ, mà `DeleteJob`/`ClearJob` mang theo. GUI gom các id này lúc gửi job.
- `cut_ts` = ts lớn nhất trong các tin **đến** (`is_outgoing = 0`) đã xoá, tính trên cả DB lẫn `held_max_in_ts` mà job mang theo. Không có tin đến nào thì `cut_ts` là NULL.
- Dòng `thread_cuts` được ghi cho cả id thô lẫn `canonical_thread_id(id, is_group)`. Hàm này chuẩn hoá cả nhóm lẫn 1-1 [C3]. Dòng `deleted_messages` mang id thô.

Job trả về bản ghi dấu (`TombstoneRecord { thread_ids, cut_ts, hide_empty, msg_ids }`), để GUI cập nhật bộ lọc của nó đúng y như DB. Xem mục GUI.

### Ranh giới

- Một tin bị coi là đã xoá khi id của nó có trong `deleted_messages`, hoặc khi hội thoại có `cut_ts` và `ts <= cut_ts`.
- Mọi tin khác là tin mới, dù đến lúc nào.
- Tin đến trong khoảng giữa lúc gửi job và lúc job chạy:
  - Nếu kịp vào DB trước khi job chạy thì bị xoá theo job.
  - Nếu không thì là tin mới.
  - GUI áp bản ghi dấu do job trả về lên hội thoại đang giữ, nên GUI và DB luôn kết luận giống nhau.

### Trigger (chỉ ba bảng)

- **`BEFORE INSERT ON messages`**: chặn bằng `RAISE(IGNORE)` khi `NEW.msg_id` có trong `deleted_messages`, hoặc khi có dòng `thread_cuts` cho `NEW.thread_id` với `cut_ts` khác NULL và `NEW.ts <= cut_ts`.
  - Đã thử trên SQLite ở vòng 1: chặn được trước khi giải quyết xung đột, nên áp cho cả upsert lẫn REPLACE; trigger FTS không chạy.
- **`BEFORE UPDATE OF thread_id ON messages`**: cùng quy tắc, áp cho `NEW`. Bao các chỗ gộp id nhóm [C3].
- **`BEFORE INSERT ON message_edits`** (F-T10b-2): bỏ khi `NEW.msg_id` có trong `deleted_messages`, hoặc khi hội thoại có dòng `thread_cuts` mà `NEW.msg_id` không có trong `messages`.
- **`BEFORE INSERT ON bridge_files`** (F-T10b-4): bỏ khi một trong hai điều kiện đúng:
  - `NEW.msg_id` có trong `deleted_messages`;
  - hội thoại đang đóng, tức có dòng `thread_cuts` với `hide_empty = 1` và không còn dòng `messages` nào.

  Hội thoại chỉ xoá lịch sử vẫn nhận tệp cầu mới.

Không có trigger nào trên `threads` [V3]. Dữ liệu cũ đến muộn vẫn có thể ghi lại dòng `threads`. Dòng này chỉ là siêu dữ liệu; nó bị ẩn theo quy tắc dưới đây và được dùng lại khi có tin thật. Vì vậy không cần bước ghi lại siêu dữ liệu.

### Hội thoại đóng là trạng thái suy ra, không lưu

`closed(t)` khi có dòng `thread_cuts` với `hide_empty = 1` và không có dòng `messages` nào cho `t`. Có tin mới được nhận thì hội thoại tự mở lại [V3].

Thêm `MessageStore::closed_thread_ids()`, rồi lọc theo tập này ở các chỗ sau:
- `all_threads_with_contact_flag` (khám phá sidebar từ DB), thêm `NOT EXISTS` tương đương vào câu SQL;
- `ingest_startup_snapshot`;
- trình ghi chung tệp danh sách hội thoại `write_threads_cache_for` (chat.rs:2379). Hàm này mở store của tài khoản để đọc tập đóng. `save_threads_cache_for` đi qua đúng hàm này [C4].

### Nháp, nhắc hẹn và outbox

Không chặn các bảng này [V2]. Còn tồn: một nháp hoặc nhắc hẹn đến muộn cho hội thoại đã xoá vẫn nằm trong DB, bị ẩn cùng hội thoại. Nếu hội thoại mở lại vì có tin mới thì nháp đó hiện ra. Không có dữ liệu nào mất.

### GUI [V4] [V5]

Hàm thuần `thread_delete::Tombstones { cuts: HashMap<id, (Option<cut_ts>, hide_empty)>, ids: HashSet<msg_id> }`:
- Nạp từ DB khi kích hoạt tài khoản (`MessageStore::tombstones()`).
- Gộp bản ghi dấu mỗi khi job xoá thành công.
- `admits(thread_id, &ChatMessage) -> bool`: cùng quy tắc với trigger. Có test bảng ca đối chiếu với SQLite.
- `filter_batch(&mut Vec<Thread>, shown: impl Fn(&str) -> bool)`:
  - Bỏ từng tin bị chặn.
  - Nếu có tin bị bỏ thì dựng lại preview/presentation (`preview`, `last_message_*`) từ tin cuối còn lại; không còn tin nào thì xoá trắng.
  - Bỏ cả hội thoại khi nó `hide_empty`, sau khi lọc không còn tin nào và GUI không đang hiện nó.

Áp `filter_batch` cho mọi lô từ worker: ThreadsUpdated, PhoneSyncFinished, LiveThreadsUpdated, các lô tải lịch sử. Áp ở bước nhận, trước mọi phép gộp. Tin trực tiếp thật không bị chặn: nó qua bộ lọc, GUI gộp nó, lưu trữ chèn nó, và hội thoại hiện lại [V4]. Phép gộp chỉ nhận tin đã qua lọc, nên nội dung đã xoá không quay lại RAM kể cả sau khi hội thoại mở lại [V5].

Xoá thành công: GUI gộp bản ghi dấu, rồi chạy `filter_batch` trên hội thoại đang giữ. Còn tin nào sống sót (tin mới đến sau ranh giới) thì đưa hội thoại trở lại danh sách với đúng các tin đó. Không còn thì bỏ như hiện nay.

### Cầu tệp [C7, đã giải quyết]

Bước kiểm, việc tạo tệp cuối cùng và `bridge_file_put` chạy trong cùng một vùng `with_account_storage_lock`. Thứ tự: kiểm → ghi tệp (đổi tên từ tệp tạm) → INSERT → kiểm lại dòng có tồn tại hay không. Dòng không có (trigger đã bỏ) hoặc lỗi SQL thì xoá tệp. `bridge_file_put` trả `Ok(false)` khi dòng không được nhận. Phép kiểm dùng truy vấn tồn tại, không dùng `changes()`, vì upsert trên dòng sẵn có vẫn trả 1.

### Sao lưu [V7]

Mọi bản ghi phụ thuộc (`backup_media`, `backup_unknown_records`) chỉ được ghi khi dòng cha có trong `messages` sau INSERT, kiểm bằng `SELECT 1 FROM messages WHERE msg_id = ?`. Không dùng `changes()`, vì `INSERT OR IGNORE` trên dòng sẵn có trả 0 dù dòng cha vẫn có. Một bản ghi đã xoá vì thế không gây lỗi khoá ngoại và không làm hỏng các bản ghi khác của lần nhập.

## Bản 4: sửa sau phản biện Fable 5.2 (thay vòng Codex)

Trên cloud không có Codex và jev, nên chủ dự án cho tự quyết và gọi Fable 5.2 khi cần. Fable phản biện bản 3 đối chiếu mã ở HEAD `37a8261` và kết luận FAIL, có 6 lỗi chặn; cả 6 sửa được mà không đổi hướng thiết kế. Ký hiệu `[Fn]` chỉ lỗi chặn số n. Các mục dưới đây **thay** các quy tắc tương ứng của bản 3.

Những điều Fable xác nhận đúng: mọi tên hàm thiết kế nêu đều có thật; `BEFORE INSERT ... RAISE(IGNORE)` chặn được cả INSERT thường, `OR IGNORE`, `OR REPLACE`, `ON CONFLICT DO UPDATE`, và trigger FTS không chạy; mọi `UPDATE messages` chỉ chạm dòng đã có. Sửa một giả định: `messages` được ghi bằng `INSERT OR IGNORE` rồi UPDATE (store.rs:3173-3310) và `INSERT` thường ở backup.rs, không phải upsert/REPLACE. Test nhắm đúng các câu đó.

### [F1] Tin gửi đi quay lại dưới id khác

Tin gửi đi đổi id (`local_*`, `out_<cli>`, id client dạng epoch-ms → id máy chủ khi có echo), và đồng bộ điện thoại ghi bằng `glb_msg_id`.
- `deleted_messages(msg_id TEXT PRIMARY KEY, cli_msg_id TEXT NOT NULL DEFAULT '', thread_id TEXT NOT NULL)`, chỉ mục trên `cli_msg_id`.
- Trigger so `NEW.msg_id` và `NEW.cli_msg_id` (khi khác rỗng) với cả hai cột, cộng thêm dạng `'out_' || cli_msg_id`.
- `held_ids` mang cặp (id, cli).

### [F2] So ts phải chuẩn hoá đơn vị

- Một hàm duy nhất: `norm(ts)` = NULL khi ts NULL hoặc ≤ 0; ts·1000 khi ts < 10¹⁰; còn lại ts. Giống `clock::normalize_ts_ms`, trừ việc 0 thành NULL.
- `cut_ts` lưu ở mili giây đã chuẩn hoá.
- Tin có `norm(ts)` NULL chỉ bị chặn theo id.
- Phía Rust dùng đúng hàm này; có test bảng ca đối chiếu với SQLite.

### [F3] Ranh giới chỉ áp cho tin đến, và bị kẹp theo giờ xoá

- Quy tắc ts chỉ áp khi `NEW.is_outgoing = 0`. Tin gửi đi chỉ bị chặn theo id ([F1]).
- `cut_ts = min(cut_ts tính được, now_ms lúc xoá + 60 000)`. Đồng hồ máy gửi chạy nhanh không thể chặn tin mới quá một phút sau lúc xoá.

### [F4] Lịch sử cục bộ chưa đủ

`cut_ts = max(norm ts của mọi dòng đã xoá (cả hai chiều), norm(threads.last_ts), held_max_ts)`, rồi kẹp theo [F3]. NULL chỉ khi tất cả đều không có.

### [F5] Tệp cầu không mang id tin

`bridge_files.msg_id` có dạng `tgzalo-<id Zalo>` hoặc `ztg-<chat>-<id>`.
- Trigger so `substr(NEW.msg_id, 8)` với `deleted_messages` khi `NEW.msg_id LIKE 'tgzalo-%'`.
- Quy tắc "hội thoại đang đóng" miễn cho `ztg-%`: một lần gửi mới từ Telegram sang Zalo phải mở lại hội thoại.
- `stage_tg_upload` giữ thứ tự hiện có: đăng ký dòng trước, ghi tệp sau.
- `ClearJob` (xoá lịch sử) xoá thêm các dòng `message_edits` của tin đã xoá. `bridge_files` giữ nguyên, vì xoá dòng mà không xoá tệp sẽ để lại tệp mồ côi; ghi sổ còn tồn.

### [F6] Khôi phục từ bản sao lưu

Nhập bản sao lưu là lệnh khôi phục chủ động của người dùng. Trong transaction nhập, gỡ dấu (`deleted_messages` theo id/cli và `thread_cuts` theo id thô lẫn id chuẩn) của các hội thoại có trong bản sao lưu, rồi mới INSERT. GUI nạp lại `Tombstones` sau `BackupImportFinished`.

### Các điểm không chặn, áp luôn

- Lọc GUI đặt ở bước chuẩn hoá sự kiện (gui.rs:6700-6770, cạnh `without_pending_deletes`). `PhoneSyncFinished` cần lời gọi riêng.
- Trình ghi thứ hai của tệp danh sách hội thoại, `persist_queue::write_thread_list`, cũng lọc hội thoại đóng.
- `message_edits` chỉ dùng quy tắc id: bản sửa của tin mới có thể đến trước dòng tin.
- Gộp id nhóm: xoá các dòng bị chặn thay vì để chúng nằm lại dưới id cũ.
- Xoá một tin (`delete_message`) cũng ghi dấu id.
- "Cloud của tôi" đổi thread id theo phiên, nên chỉ dấu id bảo vệ nó.
- Không viết bản thứ hai của quy tắc trong RAM bằng tay: `Tombstones::admits` và trigger cùng dùng `norm` và cùng một bảng ca test.

### Khác biệt khi viết mã (bản 4)

- Không có trigger `BEFORE UPDATE OF thread_id`. Thay vào đó, lúc xoá, các dòng nằm dưới dạng id khác của hội thoại (id chuẩn, id nhóm có tiền tố) cũng bị ghi dấu và xoá. Mọi dạng id mang cùng một mốc cắt, nên lần gộp id sau này không còn gì để chuyển về.
- Mã nằm ở `src/tombstone.rs` (quy tắc, `norm_ts`, SQL tạo bảng/trigger, `Tombstones`) và `src/store.rs` (`record_tombstones`, `delete_thread_marked`, `delete_conversation_data_marked`, `closed_thread_ids`, `lift_tombstones_on`).
- Lược đồ tạo bằng `IF NOT EXISTS` mỗi lần mở, không tăng `user_version`.
- GUI nạp dấu một lần cho mỗi lượt tài khoản, lọc ở `without_pending_deletes` (mọi lô đã chuẩn hoá) và ở `PhoneSyncFinished`. Dấu được nạp lại sau khi khôi phục bản sao lưu.

### Còn tồn sau bản 4

- Tin gửi đi có id `local_*` mà không có id client: echo của máy chủ dưới id máy chủ không khớp được dấu nào, nên có thể quay lại.
- Xoá hội thoại: tin đến sau lúc GUI giữ bản sao nhưng trước lúc job chạy, nếu chưa kịp vào DB, sẽ không được đưa lại danh sách. Máy chủ vẫn còn tin đó.
- `bridge_files` của hội thoại chỉ xoá lịch sử không bị xoá (để tránh tệp mồ côi).
- Sau khi xoá hội thoại, tin **gửi đi** cũ mà máy chưa từng giữ (đến từ đồng bộ điện thoại/lịch sử) vẫn vào được, vì quy tắc mốc thời gian chỉ áp cho tin đến ([F3]). Hội thoại khi đó mở lại chỉ với tin của mình.
- `bridge_file_put` báo `true` nếu đã có sẵn dòng cùng `msg_id` và đường dẫn, kể cả khi lần upsert này bị trigger bỏ qua.
- Trigger của `bridge_files`/`message_edits` chỉ được tạo khi bảng đã có lúc mở store; bảng tạo muộn chưa được bảo vệ cho tới lần mở sau.
- Mỗi lần ghi tệp danh sách hội thoại mở thêm một kết nối chỉ đọc để lấy tập hội thoại đóng.

### Rà soát mã (Fable 5.2, thay Codex)

Kết luận: đạt nếu sửa. Bốn lỗi chặn đã sửa: (1) nhánh so `cli_msg_id` trong trigger thiếu `<> ''` nên không dùng được chỉ mục (trigger đổi tên `_v1`, thêm chỉ mục `deleted_messages(thread_id)`); (2) xoá một tin không cập nhật dấu trong RAM; (3) xoá dữ liệu máy không bỏ dấu trong RAM; (4) giao dịch xoá đọc trước khi ghi, đổi sang `IMMEDIATE`. Thêm: dấu id lưu theo id chuẩn để khôi phục gỡ đúng dù khác dạng id; lỗi tạo lược đồ dấu chỉ ghi log, không làm hỏng lần mở store.

## A2. Chốt lượt tài khoản (sửa [V6])

Giữ nguyên bản 2: `end_turn()`, `open_for_turn` cùng commit hook, ranh giới tuyến tính hoá [C10], truyền stamp xuống.

Sửa thêm cho `ReloginAfterExpiry` [V6]:
- `expire_if_current_gen` gọi `end_turn()` trong vùng khoá phiên và trả về stamp mới, tức lượt sau hết hạn.
- Sự kiện `SessionExpired` cho GUI vẫn mang origin cũ.
- Lệnh `ReloginAfterExpiry` mang stamp mới, nên bước kiểm `origin == active_stamp()` ở worker.rs:4302 vẫn đúng.

Phủ cả `StoreJobs::submit` thường và `persist_queue::write` [C6]: cả hai mở store bằng `open_for_turn` với stamp chụp lúc tạo job. Job không có stamp thì không còn đường nào khác ngoài CLI/TUI.

A2 làm sau A1 và cần phản biện thiết kế riêng trước khi viết mã.

### Bản viết mã (Fable 5.2 tư vấn, thay `end_turn`/`open_for_turn`)

Không thêm khái niệm lượt mới. Lượt = `AccountStamp` cộng thế hệ `POLL_STATE` (id không tái dùng). Thế hệ đổi cả khi đăng nhập lại cùng UIN, còn stamp thì không. Mọi chỗ thay thế thế hệ đều nằm trong vùng khoá phiên.

1. **F-T7-2, ghi kết quả thăm dò.** Lần thăm dò đầu và làm mới chỉ lấy dữ liệu (`*_without_saving`). Bước ghi đi qua `turn::write_if_current`: kiểm `POLL_STATE.is_current(gen)` và stamp đang hoạt động trong khoá lưu trữ (re-entrant), rồi ghi ngay trong vùng đó. Lượt cũ thì bỏ cả lô, không ghi một phần. Làm mới ghi sau bước cài con trỏ (A3).
2. **`persist_queue`.** `write`/`clear`/`delete` kiểm `turn_is_active(uin, epoch)` trong khoá. `write` của lượt cũ trả `Ok(0)`; `clear`/`delete` báo lỗi "tài khoản đã đổi".
3. **Typing/seen đến.** Sự kiện mang `origin`; GUI bỏ qua theo `result_applies`.
4. **Đồng bộ điện thoại.** Đổi tài khoản không xoá lần chạy cũ mà chuyển nó sang trạng thái `draining` (tối đa 300 s). Trong lúc đó `begin` trả `Draining`, worker báo người dùng thử lại; `finish_phone_sync(token cũ)` mới mở lại. Trước đây lượt mới xoá cờ huỷ toàn cục nên lần chạy cũ có thể tiếp tục ghi.
5. **Tác vụ con tắt tiếng/lưu trữ.** Nhận `activation_gen` do nơi gọi chụp, không đọc `account_epoch()` lúc chạy.
6. **F-T7-5, trả lời tự động và cuộc gọi.**
   - `SendAutoReply` mang thế hệ của lần thăm dò thấy tin, `session_for_turn` kiểm thế hệ ngay trong đoạn khoá phiên lấy bản sao phiên.
   - Các lệnh `CallEngineCmd` gây tác dụng (gọi, nghe, media, mời, sự kiện điều khiển) mang `turn: u64`. Sự kiện lấy turn từ nguồn (socket: `identity.generation`; thăm dò điều khiển: đọc cùng lúc với stamp). Lệnh từ GUI lấy turn lúc worker nhận lệnh. Engine so `live_turn()` trong đoạn khoá phiên.
   - Bỏ tham số `_partner_avatar` không dùng của `make_call` để giữ dưới giới hạn tham số của clippy.
7. **`SessionUnreachable`** mang origin; GUI bỏ báo lỗi của tài khoản cũ.

Còn tồn của A2:
- Một yêu cầu mạng đã gửi đi (đã lấy bản sao phiên) vẫn hoàn tất sau khi đăng nhập lại; chỉ kết quả của nó bị bỏ.
- Lệnh gọi từ GUI phát ra trước khi đăng nhập lại cùng UIN nhưng đến worker sau đó vẫn chạy với phiên mới (cùng tài khoản, người dùng vừa bấm).
- F-T7-7: mọi chỗ hết hạn đã đi qua `expire_if_current_gen` (kiểm thế hệ trong khoá phiên), không còn bản chỉ kiểm stamp.

### F-T7-8, đã làm

Đổi sang tài khoản khác đã không phải chờ (`PollSlot` theo stamp, `until_changed`). Còn hở khi đăng nhập lại cùng UIN: stamp không đổi nên cả hai vòng thăm dò dài vẫn chờ yêu cầu 35 s của phiên cũ.
- Chỗ thăm dò tin khoá theo `(stamp, id thế hệ)`: thế hệ mới lấy chỗ ngay, thế hệ cũ không giải phóng được chỗ của thế hệ mới.
- Thế hệ được kiểm trong khoá phiên lúc sao chép phiên; thế hệ đã bị thay thì không thăm dò.
- Yêu cầu đang treo của cả thăm dò tin lẫn thăm dò điều khiển đua với `until_ended` (stamp còn hoạt động và thế hệ còn hiện hành), nên bị bỏ trong vòng 250 ms sau khi đăng nhập lại.

## A3. Con trỏ thăm dò (F-T7-1), đã làm

Không dùng `rev`. Thay bằng so nguyên trạng thái: lấy bản chụp `PollState` lúc bắt đầu làm mới bằng `try_lock`, vì vòng thăm dò dài giữ khoá tới 35 giây. Lúc cài, chỉ gán khi `ps == bản chụp`.
- Có lần thăm dò đang chạy lúc bắt đầu (bản chụp là `None`): không cài, vì lần thăm dò đó đang giữ con trỏ thật.
- Trạng thái đổi rồi quay về đúng giá trị cũ (ABA): cài cũng vô hại, vì hai trạng thái bằng nhau.

## Test (thư mục tests/, `:memory:`, không gọi mạng)

**A1:**
- Trong cùng một transaction trộn tin được nhận với tin bị chặn theo id và theo ts; upsert/REPLACE bị chặn; UPDATE gộp id bị chặn.
- `cut_ts` NULL thì chỉ chặn theo id. Tin gửi đi không đẩy cut lên.
- Xoá lịch sử: hội thoại không đóng, nháp lưu được, tin cũ bị chặn, tin mới vào được.
- Xoá hội thoại:
  - Ghi muộn dòng `threads` vẫn bị ẩn khỏi sidebar, tệp danh sách và ingest.
  - Một tin mới làm hội thoại hiện lại cùng siêu dữ liệu.
  - Tin cũ vẫn bị chặn sau khi hội thoại mở lại.
- Tin cũ đến muộn của `message_edits` và `bridge_files` bị bỏ. `bridge_file_put` trả `false`. Hội thoại chỉ xoá lịch sử vẫn nhận tệp cầu mới.
- Sao lưu: một bản ghi đã xoá đi cùng `backup_unknown_records` không làm hỏng các bản ghi khác.
- Bảng ca đối chiếu giữa `Tombstones::admits` và trigger SQLite.
- `filter_batch`: dựng lại preview, giữ tin trực tiếp mới, bỏ hội thoại đóng chưa hiện.
- Cầu tệp: rào xác định giữa xoá và tạo tệp chứng minh không còn tệp mồ côi.

**A3:** bản chụp bằng nhau thì cài; tiến song song hoặc reset thì giữ; bản chụp `None` thì không cài.

## Còn tồn (ghi sổ)

- Lệch đồng hồ: tin đến có ts lấy từ `cliMsgId` của máy gửi [C2]. Một tin mới thật có ts ≤ `cut_ts` (do lệch vài giây ngay sau lúc xoá) sẽ bị chặn.
- Tin lịch sử chưa từng thấy, có ts > cut, đến từ một lần tải bắt đầu trước khi xoá: được coi là tin mới.
- Bí danh id ngoài hai dạng thô và chuẩn.
- Nháp/nhắc hẹn đến muộn (xem trên). Bảng `deleted_messages` không được dọn.
- Ba mục tách riêng của bản 2: các bước gửi nhiều bước trong chat.rs, thư mục media toàn cục, cờ chuyển khi cửa sổ thu nhỏ.
