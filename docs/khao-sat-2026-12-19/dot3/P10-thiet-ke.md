# P10 – Thiết kế: SQLite làm nguồn chuẩn (D5), thu gọn DB (D7)

Đọc cùng `P10-kiem-ke.md`.

## 1. Quy tắc ưu tiên đề xuất

Nguyên tắc: **SQLite là nguồn chuẩn cho mọi trường nó có. JSON chỉ là bản đệm danh sách**, dùng cho các trường SQLite chưa có (mục 2 của kiểm kê) và để hiện danh sách nhanh lúc khởi động.

| Nhóm trường | Nguồn chuẩn | Khi lệch |
|---|---|---|
| Hội thoại tồn tại hay đã đóng | SQLite (`threads`, `thread_cuts`) | SQLite thắng. Đã đúng hôm nay (`closed_thread_ids_for`, `ingest_startup_snapshot`). |
| `name`, `contact_name`, `is_group` | SQLite (quy tắc 4.1 của kiểm kê) | Đã đúng hôm nay (`merge_stored_thread_metadata`). |
| `vanish` | SQLite | Hôm nay RAM thắng nếu đang bật. Giữ: RAM bật nghĩa là người dùng vừa bật mà lô chưa ghi. |
| Điểm đã đọc | Lớn hơn thắng | Đã đúng hôm nay. |
| `preview`, `time`, `last_message_*` | SQLite (tin mới nhất) khi tin đó mới hơn | Đã đúng hôm nay. |
| Trường chỉ-JSON (14 trường + thứ tự) | JSON | Chưa có bản SQLite. Muốn bỏ JSON thì phải thêm cột/bảng trước (câu hỏi Q1). |

Kết luận: **quy tắc hiện có đã là "SQLite thắng" cho mọi trường SQLite có**. P10 ghi lại thành quy tắc, có test đặc tả giữ chúng (`tests/p10_thread_source_rules.rs`), và không đổi chúng.

## 2. Bước làm ngay (không bỏ JSON)

### 2.1 Gộp lần ghi JSON của luồng `persist-threads`

Hôm nay: mỗi lô (mỗi tin đến) ghi lại cả tệp JSON ngay sau `COMMIT`.

Mới (`persist_queue`):
- `write_from` sau `COMMIT` **không ghi tệp**. Nó gửi danh sách vào ô chờ (`stage`), thay danh sách chờ cũ của cùng tài khoản.
- Ô chờ ghi xuống tệp khi:
  1. đến hạn: **3 giây** sau lần đưa vào đầu tiên (`THREAD_LIST_FLUSH_EVERY`). Mốc không dời khi có lô mới, nên luồng tin liên tục vẫn ghi mỗi 3 giây;
  2. `wait_settled` (chuyển tài khoản, thoát ứng dụng) – sau khi các lô xong. Việc ghi chạy trên một luồng phụ và chỉ được chờ thêm tối đa `timeout`: lúc thoát, người gọi là luồng giao diện, không được mở SQLite hay chờ khoá lưu trữ vô hạn. Ghi chưa xong thì `wait_settled` trả `false`, nên thoát hiện cảnh báo "chưa lưu" như các lô chưa ghi (phản biện, điểm 3);
  3. có nơi đọc tệp của tài khoản đó (`load_threads_cache_for`, `load_gui_thread_summaries`) – người đọc luôn thấy bản mới nhất, như hôm nay.
- Vòng lặp luồng `persist-threads` chuyển thành `persist_queue::serve` (test được). Nó chờ việc bằng `recv_timeout(thread_list_flush_in())` thay cho `recv()`; hết giờ thì `flush_due_thread_list`. Giữa các việc trong một lượt `drain` cũng kiểm hạn, để hàng việc dồn mãi không chặn việc ghi (phản biện, điểm 4). Phần đo giờ nằm ở `persist_queue` (luật R7).
- Xoá dữ liệu trên máy: `discard_thread_list` và các lệnh xoá tệp chạy trong cùng một `with_account_storage_lock`, nên không lô nào kịp đưa danh sách vào ô chờ giữa hai bước (phản biện, điểm 1).

### 2.2 Thứ tự ghi an toàn

Mọi thao tác trên ô chờ chạy trong `with_account_storage_lock`, nên không xen giữa các lần ghi tệp khác.

| Sự kiện | Ô chờ của tài khoản đó | Lý do |
|---|---|---|
| Lô mới (`write_from`) | thay bằng danh sách mới; ô chờ của tài khoản khác được ghi trước | danh sách mới hơn bao trùm cái cũ |
| Nơi khác ghi thẳng tệp (`write_threads_cache_for`: poll, `history_sync`, đồng bộ điện thoại, TUI…) | **bỏ** | hôm nay bản ghi thẳng tới sau cũng thắng; giữ nguyên kết quả đó |
| Xoá hội thoại (`persist_queue::delete`) | **bỏ** trước khi ghi danh sách mới | danh sách của lệnh xoá mới hơn và không còn hội thoại bị xoá; ô chờ cũ sẽ đưa nó trở lại |
| Xoá dữ liệu trên máy (`WipeLocalData`) | **bỏ** và tăng thế hệ; lô đang chạy dở không được đưa vào ô chờ nữa | không tạo lại tệp đã xoá |
| Lượt mới hơn **của cùng tài khoản** | bỏ khi ghi, có log | luật A2: lượt cũ không ghi đè lượt mới của chính tài khoản đó |
| Chuyển sang tài khoản khác, đăng xuất, hết hạn phiên | vẫn ghi vào tệp **của chính tài khoản đó** | lô đã `COMMIT` khi tài khoản còn hoạt động; trước P10 tệp đã được ghi ngay. Đăng xuất và hết hạn không gọi `wait_settled` (phản biện, điểm 2) |
| Xoá hội thoại lỗi và rollback | giữ | ô chờ chỉ bị bỏ trong bước trước `COMMIT` (phản biện, điểm 5) |
| Ghi lỗi | **ghi log** (`log_sync` luôn bật + `log_error`), giữ danh sách để thử ở hạn kế, trừ khi đã có danh sách mới hơn | thay cho `let _ =` |

Log không chứa đường dẫn (có số tài khoản), chỉ loại lỗi I/O.

Ghi thẳng ở các nơi khác (`save_threads_cache_for`) cũng **ghi log khi lỗi**, không đổi gì khác.

### 2.3 Hành vi người dùng thấy

- Bình thường: không đổi. Thoát và chuyển tài khoản vẫn ghi đủ (qua `wait_settled`).
- Ứng dụng bị giết đột ngột (mất điện, kill): JSON có thể thiếu tối đa 3 giây thay đổi **của các trường chỉ-JSON** (ghim, ẩn, chưa đọc…). Tin nhắn, tên, điểm đã đọc nằm trong SQLite, không mất. Hôm nay khoảng hở này là "giữa `COMMIT` và ghi tệp" (vài ms).
- Lợi: với 2.000 hội thoại, một lượt tin dồn dập ghi tệp 1 lần mỗi 3 giây thay vì mỗi tin.

### 2.4 Không làm ở P10

- Không đổi quy tắc ưu tiên, không bỏ JSON, không thêm cột SQLite.
- Không gom các nơi ghi thẳng khác về một hàng (mục 5.3 của kiểm kê): chúng ghi ít (cuối lượt đồng bộ, poll).
- Không thu gọn DB (mục 4).

## 3. Câu hỏi cho chủ dự án

- **Q1 – Bỏ JSON?** Muốn SQLite là nguồn duy nhất thì phải thêm vào SQLite 14 trường chỉ-JSON và thứ tự danh sách (bảng `thread_meta` hoặc cột mới trong `threads`, qua thang `user_version` của P3), rồi đổi `load_gui_thread_summaries` đọc từ SQLite. Có làm không, và làm ở đợt nào?
- **Q2 – Trường nào được phép mất?** Nếu chỉ chuyển một phần: những trường máy chủ gửi lại được (ghim, tắt thông báo, thành viên, số thành viên, OA, bạn bè, ảnh) có thể bỏ khỏi bản lưu; còn `hidden`, `marked_unread`, thứ tự danh sách thì không. Chủ dự án có đồng ý cách chia này không?
- **Q3 – Khoảng gộp 3 giây** có chấp nhận được không (mục 2.3)? Hay muốn 1 giây / 5 giây?
- **Q4 – Thu gọn DB:** cần số `db_stats` trên máy dùng lâu (`huong-dan-do-tren-may.md` mục 2). Chỉ làm khi `free_percent` ≥ 20 % và `free_bytes` ≥ 50 MB.

**Trả lời của chủ dự án (2026-12-21):**
- Q1: **chưa bỏ JSON.** SQLite vẫn chuẩn cho các trường nó có; JSON giữ 14 trường còn lại và thứ tự danh sách.
- Q2: chưa cần trả lời, vì JSON vẫn được giữ.
- Q3: **giữ khoảng gộp 3 giây** (`THREAD_LIST_FLUSH_EVERY`).
- Q4: vẫn chờ số `freelist_count` trên máy dùng lâu.

## 4. D7 – Thu gọn DB

Chưa làm. Lý do: chưa có số đo trên máy dùng lâu (kiểm kê mục 6). Phác thảo khi có số:
1. chạy ở luồng ghi, sau `store_jobs::flush` và `wait_settled`, giữ `with_account_storage_lock`;
2. kiểm đĩa trống ≥ 2 × kích thước DB;
3. `VACUUM`, rồi `rebuild_fts` (vì `VACUUM` có thể đánh số lại `rowid` mà FTS bám vào);
4. kiểm `PRAGMA integrity_check` và số dòng FTS = số dòng `messages`;
5. nút trong Cài đặt, không chạy tự động.
