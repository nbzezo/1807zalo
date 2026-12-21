# P2 – Thiết kế: ghi theo tin thay đổi (D1, bước 2)

Kế hoạch (mục 4): "Tập ID bẩn theo hội thoại trong `PersistBatch`; giữ lần ghi đầy đủ định kỳ để đối soát." Bảng kiểm kê ở `P2-kiem-ke.md`.

## 1. Chọn cách đánh dấu bẩn

| Cách | Ưu | Nhược |
|---|---|---|
| A. Đánh dấu tay ở mỗi chỗ sửa tin | Rẻ nhất khi chạy | Có khoảng 70 chỗ sửa trên 15 mô-đun, nhiều chỗ ghi thẳng vào trường công khai. Quên một chỗ là mất tin âm thầm tới lần đối soát. Mỗi tính năng mới lại phải nhớ đánh dấu. |
| B. So nội dung ở luồng ghi | Không cần GUI giúp | GUI vẫn sao chép cả hội thoại; không đạt mục tiêu "không gửi tin không đổi xuống luồng ghi". |
| **C. Sổ dấu vân tay ở GUI** (chọn) | Đúng theo cách dựng: mọi thay đổi nội dung đều lộ ra. GUI chỉ sao chép tin bẩn. | Mỗi lô phải băm các tin của những hội thoại được quét (rẻ hơn sao chép, xem `P2-so-do.md`). |

Tập ID bẩn của mỗi hội thoại là kết quả so sánh với sổ. Nó nằm trong `PersistBatch` dưới dạng `threads[i].messages`: với lô thường, đó **chỉ** gồm tin bẩn cộng tin mới nhất.

## 2. Thành phần (`src/persist_queue.rs`)

### `PersistLedger` (GUI giữ, thay `persist_baseline` và `persist_changed_since_full`)

- Gắn với `(uin, epoch)`. Với mỗi hội thoại, sổ giữ `context` (băm của `id`, `is_group`, `name`; các trường này quyết định cách `persist_threads` ghi `sender_id` và `"Tôi"`) và bảng `khoá tin → dấu vân tay`.
- Khoá tin: băm của `storage_message_id()`, hoặc `"{thread}_{ts}"` khi rỗng (cùng quy tắc với `persist_threads_inner`). Khi nhiều bản sao trong một hội thoại cùng một khoá, mọi bản sao được gửi cùng nhau theo thứ tự danh sách, để bản cuối thắng như khi ghi đủ.
- Dấu vân tay: SipHash qua mọi trường được serde ghi ra của `ChatMessage`. Bản này phủ mọi trường mà `StoredMessage::from` đọc; hai trường `#[serde(skip)]` (`translation`, `reaction_snapshot_fresh`) không được ghi xuống DB nên bị bỏ qua.
  - Trường thường (chuỗi, số, cờ, `Option<String>`, `Vec<String>`, `BTreeMap<String, String>`) được băm trực tiếp.
  - Trường lồng nhau (`kind`, `delivery`, `wire_ref`, cảm xúc, vị trí, thẻ OA, `history_source`, `media_group`) băm qua serde và chỉ khi có giá trị.
  - Hàm phá cấu trúc `ChatMessage` mà không dùng `..`, nên thêm trường mới mà chưa đưa vào dấu vân tay thì không biên dịch được.
  - Bản đầu băm toàn bộ JSON serde, nhưng chậm gấp đôi việc sao chép trên luồng giao diện (`P2-so-do.md`), nên đã đổi sang cách trên.
  - Test `a_change_to_any_serialized_field_marks_the_message_dirty` đổi lần lượt từng trường (42 trường) và kiểm tin bị coi là bẩn.
- Chỉ tin mà `store::is_persisted_message` nhận (không phải `sendBubbleMessage`, không phải tin gửi chưa xác nhận) mới được ghi sổ. Hàm này dùng chung với `persist_threads_inner`.
- `plan(uin, epoch, threads, changed, now) -> Option<(PersistBatch, LedgerUpdate)>`:
  - **Lô đối soát** khi sổ thuộc tài khoản hoặc lượt khác (hoặc chưa có), hoặc đã qua `RECONCILE_EVERY_BATCHES` = 200 lô, hoặc đã qua `RECONCILE_EVERY` = 10 phút kể từ lần đối soát trước. Lô đối soát là `PersistBatch::full` với mọi hội thoại và mọi tin, giống lô đủ trước P2.
  - Ngoài ra là **lô thường**. `changed = None` (từ `persist_threads_async`) thì quét mọi hội thoại, lô có `full = true` để tệp danh sách hội thoại vẫn đủ. `changed = Some(set)` thì chỉ quét các hội thoại trong `set`. Mỗi hội thoại được quét đi kèm bản sao không có tin (`without_messages`), cộng các tin bẩn và tin mới nhất (theo `normalize_ts_ms` và theo `ts` gốc). Tin mới nhất được gửi kèm vì `thread_summary` (xem trước, giờ) và `last_ts` của dòng `threads` đọc nó; P1 làm lần ghi lại tin này gần như không tốn.
- `commit(update)`: chỉ gọi **sau khi** `submit_persist_batch` báo hàng đợi đã nhận. Nếu không nhận, các tin vẫn bẩn.
- `reset()` và `forget_thread(id)`: xem bảng 5 của kiểm kê.

### `PersistBatch::absorb` (gộp lô)

- Gộp theo từng hội thoại và từng tin: bản sau thắng theo khoá tin, còn tin của bản trước mà bản sau không có thì vẫn giữ. Phần còn lại của hội thoại (tên, ghim…) lấy theo bản sau.
- Lô sau là lô đủ: trước hết là các hội thoại chỉ có ở lô trước, sau đó là danh sách của lô sau.
  - Trước P2, lô đủ thay hẳn lô trước; điều đó chỉ đúng khi lô đủ chứa mọi tin.
  - Đặt hội thoại của lô trước lên đầu để khi hai mã (vd. `g123` và `123`) cùng ghi vào một hội thoại trong DB, bản sau vẫn được ghi sau cùng và thắng.
- Kết quả bằng với việc ghi lần lượt từng lô (upsert, bản sau thắng).

### `RetryQueue` (luồng ghi giữ)

- Lô ghi lỗi được `keep` lại, với `tickets = 0` vì các lượt nộp của nó đã được tính xong.
- Lô kế: `merge(batch, generation)` gộp lô kế lên trên lô giữ lại (bản mới thắng) nếu cùng `(uin, epoch)` và cùng thế hệ dữ liệu `history_wipe_gen`. Khác thì bỏ lô giữ lại: "Xoá dữ liệu trên máy" không đổi `epoch`, nên thiếu điều kiện thế hệ thì lô cũ sẽ ghi tin đã xoá vào DB mới.
- Lô giữ lại ghi lỗi liên tiếp `RETRY_LIMIT` = 3 lần thì bị bỏ (có ghi log). Như vậy một lô không bao giờ ghi được (vd. lệch chủ sở hữu DB) không chặn mọi lô sau; lần đối soát kế tiếp gửi lại các tin đó từ RAM.
- `forget_thread(id)` khi có lệnh `Clear` hoặc `Delete`, để không hồi sinh tin vừa xoá.
- `write_from(&mut Option<PersistBatch>, cache)`: thành công thì lấy lô ra khỏi `Option`. Lỗi SQLite thì để lô lại trong đó cho `keep`. Lượt đã hết hoặc UIN không hợp lệ thì bỏ lô.
- Chưa có lần thử lại theo giờ. Lô giữ lại chỉ được ghi cùng lô kế, mà lô kế đến ngay khi có tin hay thao tác mới. `on_exit` không gửi lô cuối, nên nếu thoát khi lô giữ lại chưa ghi được thì các thay đổi đó mất, giống trước P2 (trước P2 lô lỗi mất ngay). `wait_settled` không chờ lô giữ lại, vì các lượt nộp của nó đã được tính xong.

## 3. Chu kỳ đối soát và lý do

- **200 lô** (giữ con số cũ `FULL_PERSIST_EVERY`) **hoặc 10 phút**, cái nào đến trước, tính ở lần dựng lô kế tiếp. Lần đầu của mỗi `(uin, epoch)` luôn là lô đối soát.
- Lý do cần đối soát:
  1. Có lối ghi DB không qua hàng đợi (kiểm kê mục 4), có thể làm dòng lệch khỏi RAM.
  2. Phòng xa khả năng va chạm băm 64 bit, hoặc một trường tương lai không được serde ghi ra mà lại được ghi xuống DB.
  3. Giữ nguyên tác dụng "tự chữa" của lô đủ trước P2, nhưng thưa hơn.
- Lý do chọn 10 phút: phiên yên ắng có thể không đủ 200 lô trong nhiều giờ. Một lần đối soát tốn bằng một lô đủ trước P2, mà trước P2 lô đủ chạy ở 25 chỗ, nên 10 phút một lần vẫn rẻ hơn hẳn.

## 4. Đối chiếu yêu cầu

| Yêu cầu | Cách đáp ứng |
|---|---|
| Tin không đổi không gửi xuống ghi | `plan` chỉ sao chép tin bẩn và tin mới nhất |
| Sửa, thu hồi, biến mất, đổi người gửi, đổi `raw_json` vẫn ghi | dấu vân tay serde; đổi tên hoặc kiểu hội thoại thì mọi tin bẩn |
| Lô lỗi giữ tập bẩn | `RetryQueue` ở luồng ghi |
| Lô bị gộp | `absorb` gộp theo từng tin |
| Chuyển tài khoản | sổ gắn `(uin, epoch)`; `RetryQueue` chỉ gộp khi cùng lượt; vẫn kiểm `turn_is_active` |
| Đối soát định kỳ | 200 lô hoặc 10 phút; lần đầu mỗi lượt |
| Không đổi schema | không đổi; `user_version` vẫn là 10 |

## 5. Giới hạn đã biết

- Khi hai lô của cùng một hội thoại bị gộp, và tin mới nhất của lô trước đã rời RAM trước lô sau, bản tóm tắt trong tệp danh sách hội thoại có thể dựa vào tin đó (do `refresh_sidebar_presentation` chọn tin mới nhất trong các tin đã gộp). Lô kế của hội thoại sẽ sửa lại. Cột `last_ts` trong SQLite không bị ảnh hưởng vì dùng `MAX`.
- Phía giao diện vẫn quét (băm) mọi tin của mọi hội thoại ở mỗi lần gọi `persist_threads_async`. Chi phí thấp hơn sao chép trước P2 nhưng vẫn tăng theo số tin trong RAM (xem số đo).

## 6. Không đổi

Luồng mã hoá và ký, schema, `persist_threads`, nhóm `Delete` và `Clear` (trừ việc bỏ hội thoại khỏi lô giữ lại), `SummaryCache`, cơ chế tickets (E7/W5).
