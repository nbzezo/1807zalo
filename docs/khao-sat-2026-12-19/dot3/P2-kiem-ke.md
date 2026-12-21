# P2 – Kiểm kê các đường thay đổi tin trong RAM và đường ghi

Nhánh `perf/dot3-p2`, tách từ `main` e0b5e29. Mục đích: trước khi bỏ ghi các tin không đổi, liệt kê mọi chỗ tin trong RAM thay đổi, mọi lối đưa tin xuống SQLite, và các điểm phải "quên" sổ ghi. Nhờ vậy không tin nào bị bỏ sót.

## 1. Lối ghi tin hội thoại từ GUI (trước P2)

Mọi lô ghi từ GUI đi qua ba hàm trong `src/gui.rs`. Chúng dựng `PersistBatch`, gửi `WorkerCmd::PersistThreads`, rồi hàng đợi `persist-threads` (`gui/worker.rs`) gộp lô và gọi `persist_queue::write` → `store::persist_threads`.

| Hàm | Gửi gì (trước P2) | Gọi từ |
|---|---|---|
| `persist_threads_async` | `PersistBatch::full`: mọi hội thoại, mọi tin trong RAM | 25 chỗ (bảng 2) |
| `persist_changed_threads(&set)` | `PersistBatch::changed`: toàn bộ tin của các hội thoại trong `set`. Cứ 200 lô (`FULL_PERSIST_EVERY`), hoặc khi chưa có lô đủ cho tài khoản, thì chuyển sang lô đủ. | `HistoryThreadsLoaded` (gồm tin trực tiếp), `ReactionEventsReceived`, `LinkPreviewReady` |
| `persist_thread(id)` | như trên, một hội thoại | `MessageSent`, `StickerSent`, `AttachmentSent`, `QuoteSent`, `Reacted`, `MessageDeleted`, `MessageRecalled`, `MessageEdited`, `VanishExpired`, `CallNotice` |

Hệ quả: mỗi tin mới hay mỗi lần thả cảm xúc đều sao chép cả hội thoại trên luồng giao diện, rồi `upsert` lại mọi tin của nó. P1 đã làm các `upsert` không đổi rẻ đi, nhưng vẫn tốn khoảng 13 µs mỗi tin. Riêng `persist_threads_async` (25 chỗ) ghi lại toàn bộ.

## 2. Các chỗ gọi `persist_threads_async` (ghi cả danh sách)

- `gui.rs`:
  - `restore_deleted_thread`, `apply_hide_thread`, `apply_pin_settle`, `finish_clear`;
  - `HistoryThreadsLoaded` (khi `deduped_all`), `MuteSnapshotSynced`, `PinnedSnapshotSynced`, `MuteEventsReceived`, `PhoneSyncFinished`, `BoardPinsUpdated`.
- `gui/workspace.rs`:
  - ghim hoặc bỏ ghim hội thoại (3177, 4132), tắt thông báo (3307, 4094), đổi tên gợi nhớ (3891);
  - xoá lịch sử (6120), chuyển hội thoại tạm (6315), bỏ ghim tin (7431), ghim tin (8693), rời hoặc xoá nhóm (10825).
- `gui/modals.rs`: tra số điện thoại (2818), chọn trong Cài đặt (2887), ghim ẩn (7425), tin đã lưu (8281), hồ sơ người được nhắc (12185).

Phần lớn các chỗ này đổi **dữ liệu hội thoại** (tên, ghim, tắt thông báo, ẩn), không đổi tin. Có bốn ngoại lệ đổi tin: ghim tin, bỏ ghim tin, xoá lịch sử, `HistoryThreadsLoaded`.

## 3. Những nơi tin trong RAM thay đổi

`Thread::messages` là `Vec<ChatMessage>` công khai. Theo `grep` (`messages.push|insert|retain|sort|iter_mut|get_mut|last_mut|messages[..]|messages =`), số chỗ sửa là:

| Tệp | Số chỗ | Nội dung chính |
|---|---|---|
| `src/chat.rs` | 28 | Gộp tin vào hội thoại (`merge_thread_into`, `merge_history_messages`, `apply_live_messages`). Thêm, sửa siêu dữ liệu, thu hồi, sắp xếp, sửa trích dẫn, bỏ `sendBubbleMessage`, bỏ tin của Cloud trùng. |
| `src/gui/workspace.rs` | 17 | Ghim, gắn sao, dịch, sửa, xoá ở phía mình, xoá lịch sử (`mem::take`), gửi tin, tin tạm. |
| `src/gui.rs` | 8 | Thu hồi, sửa, biến mất (`apply_vanish_expiry`), cảm xúc (`reaction_inbox.apply_to`), xem trước liên kết, ghép phản hồi lúc gửi. |
| `src/gui/modals.rs`, `gui/in_chat_db_search.rs`, `gui/worker.rs` | 5 | Bỏ gắn sao trong "Tin đã lưu", nạp kết quả tìm trong DB, bản chụp cho worker. |
| `outgoing.rs`, `reactions.rs`, `tombstone.rs`, `mem_compact.rs`, `sync_*`, `history_sync.rs`, `thread_version.rs` | 12 | Trạng thái gửi, cảm xúc, lọc tin đã xoá, thu gọn RAM, đồng bộ. |

Số chỗ nhiều, rải rác qua nhiều mô-đun, nhiều chỗ ghi thẳng vào trường. Đánh dấu bẩn bằng tay ở từng chỗ dễ sót. Một chỗ quên đánh dấu sẽ làm **mất tin âm thầm** cho tới lần đối soát. Vì vậy P2 không đánh dấu ở chỗ sửa; P2 phát hiện thay đổi bằng **dấu vân tay nội dung** (xem `P2-thiet-ke.md`). Một tin được coi là bẩn khi dấu vân tay của nó khác lần gửi xuống trước. Như vậy mọi đường sửa đều được bắt, kể cả đường thêm về sau, miễn là hội thoại có mặt trong một lô sau đó.

Những trường hợp phải bắt được, và lý do dấu vân tay bắt được:

| Thay đổi | Trường đổi | Có trong dấu vân tay? |
|---|---|---|
| Thêm mới | khoá tin mới | khoá chưa có trong sổ |
| Sửa | `text`, `edited` | có (serde) |
| Thu hồi | `kind`, `text` | có |
| Biến mất (`apply_vanish_expiry`) | `text`, các trường liên kết hoặc nhãn dán | có |
| Đổi tên người gửi | `sender` | có |
| Đổi `raw_json` (cảm xúc, ghim, gắn sao, liên kết, OA, `media_*`, trả lời…) | các trường tương ứng | có: `StoredMessage::from` chỉ đọc trường được serde ghi ra (hai trường `#[serde(skip)]` là `translation` và `reaction_snapshot_fresh`, cả hai không được ghi xuống SQLite) |
| Tin gửi đi được xác nhận | `delivery` (cùng `id`) | có; tin chưa xác nhận không được ghi sổ nên luôn bẩn |
| Đổi tên hoặc kiểu hội thoại (`name`, `is_group`) | ảnh hưởng `sender_id` và `"Tôi"` khi ghi | dấu vân tay ngữ cảnh của hội thoại; đổi thì mọi tin của hội thoại đều bẩn |
| Tin bị bỏ khỏi RAM (xoá ở phía mình, thu gọn) | không ghi gì, giống trước P2 | sổ dựng lại theo RAM ở mỗi lần quét, nên mục cũ tự rụng |

Khoảng hở còn lại đã có từ trước: một thay đổi mà sau đó không lô nào quét tới hội thoại đó. Ở mỗi lần gọi `persist_threads_async`, GUI quét mọi hội thoại. Ngoài ra còn có lần ghi đối soát định kỳ.

## 4. Lối ghi tin vào SQLite không qua hàng đợi GUI (P2 không đổi)

| Lối | Tệp | Ghi chú |
|---|---|---|
| `persist_received_messages` của tài khoản nền | `background_accounts.rs:255`, `chat.rs:2427` | Tài khoản không hoạt động. |
| Tải lịch sử một hội thoại (worker, `LoadGroupHistory`) | `gui/worker.rs:7121` | Ghi các trang lịch sử vừa tải (có dấu vân tay riêng `persisted_fp`); lô GUI về sau chỉ ghi các tin khác với lần GUI gửi trước. |
| Đồng bộ lịch sử | `history_sync.rs:169`, `2721` | Lô riêng. |
| Xoá một tin, đánh dấu thu hồi tin gửi đi | `gui/worker.rs:7911` (`delete_message`), `mark_outgoing_recalled` | Sửa hoặc xoá dòng trực tiếp. RAM cũng được sửa theo, nên dấu vân tay đổi hoặc tin rời RAM. |
| Làn tin tự xoá (`SetThreadVanish`), `store_jobs` (nháp, lịch sử sửa) | worker | Không ghi bảng `messages` theo nội dung RAM. |
| TUI, nhập bản sao lưu, `import_history_from_path` | `tui.rs`, `store.rs` | Ngoài GUI. |

Trước P2, mỗi lô đủ từ GUI ghi đè lại mọi tin trong RAM, nên vô tình "chữa" được dòng mà các lối trên đã đổi hoặc xoá. Sau P2, việc này chỉ còn ở lần ghi đối soát. Với xoá tin và tin tự xoá thì đây là hướng đúng (không hồi sinh dòng đã xoá). Với các trường hợp lệch khác, lần đối soát định kỳ sẽ chữa.

## 5. Các điểm phải quên sổ ghi hoặc lô giữ lại

| Sự kiện | Làm gì | Lý do |
|---|---|---|
| Chuyển tài khoản, kích hoạt lại (đổi `uin` hoặc `epoch`) | Sổ gắn với `(uin, epoch)`. Khác cặp thì lô sau là lô đối soát. `reset_account_scoped_state` cũng gọi `reset()`. | Không lấy sổ của lượt cũ cho lượt mới. Lô của lượt cũ đã bị `persist_batch_is_active` và `turn_is_active` loại. |
| Xoá dữ liệu trên máy (`WipeLocalData` → `LocalDataWiped`) | GUI: `reset_account_scoped_state` → `reset()`. Luồng ghi: lô giữ lại mang thế hệ `history_wipe_gen` lúc lỗi; khác thế hệ thì bị bỏ (thêm sau phản biện). | DB đã bị xoá, mà `(uin, epoch)` không đổi khi xoá. |
| Xoá lịch sử, rời nhóm (`send_clear_job`) | `forget_thread(id)` ở GUI; luồng ghi bỏ hội thoại đó khỏi lô đang giữ | Tin đưa lại vào RAM (huỷ khi lỗi, nạp lại) phải được ghi lại; lô lỗi giữ lại không được hồi sinh tin vừa xoá. |
| Xoá hội thoại (`DeleteThreadLocal`) | như trên | như trên |
| Lô không vào được hàng đợi (`submit_persist_batch` trả `false`) | không ghi sổ | Các tin vẫn bẩn ở lần sau. |
| Lô ghi lỗi ở luồng ghi | `RetryQueue::keep`; lô kế của cùng `(uin, epoch)` được gộp lên trên rồi ghi | Giữ tập bẩn ở chỗ đang có nội dung tin, không cần kênh báo ngược về GUI. |
| Lô bị gộp (`drain`, `absorb`) | gộp **theo từng tin**: bản sau thắng theo khoá tin; giữ tin của lô trước mà lô sau không có, kể cả khi lô sau là lô đủ | Trước P2, lô đủ thay thế hẳn lô trước. Điều đó chỉ đúng khi lô đủ chứa mọi tin, nay không còn như vậy. |

## 6. Thứ tự với chuyển tài khoản

1. GUI dựng lô dưới `(user_uin, active_account_epoch)`. Trong lúc chuyển (`account_switch_in_flight`) GUI không dựng lô, giống trước P2.
2. Worker bỏ lô của lượt không còn hoạt động (`persist_batch_is_active`). Luồng ghi kiểm `turn_is_active` trong khoá lưu trữ của tài khoản.
3. Lô giữ lại sau khi ghi lỗi chỉ được gộp vào lô cùng `(uin, epoch)`. Gặp lô của lượt khác thì lô giữ lại bị bỏ. Nếu lượt của nó đã hết, `write_from` cũng bỏ nó trong khoá.
4. Phía GUI: lượt mới có sổ rỗng, nên lô đầu tiên là lô đối soát, ghi mọi tin.
