# Thiết kế: `list_unread_threads` nhanh trên 2.000 hội thoại

Đợt 4. Tài liệu này chỉ thiết kế, chưa sửa mã sản phẩm.

- Nền mã: `origin/main` = `ee6107f`.
- Số đo lấy từ `do-dot4.txt`, sinh bởi `tests/dot4_design_bench.rs`, chạy một lượt duy nhất.
- Thời gian truy vấn là trung vị 7 lần; chi phí chèn là trung vị 5 lượt chạy xen kẽ. DB chạy trên `:memory:`. Giới hạn của cách đo này nêu ở mục 2.0 của `thiet-ke-tim-kiem.md`.

## 0. Tóm tắt

- **Ai gọi hàm này.** Chỉ **MCP / HTTP API** gọi `list_unread_threads`, qua `zalo_list_unread` và `GET /api/v1/unread`.
  - TUI và GUI đếm tin chưa đọc trong RAM: `tui.rs:446` và `gui/account_state.rs:221`.
  - Báo cáo Đợt 3 ghi "MCP/TUI" là chưa đúng.
- **Tốc độ hiện tại**, trên 200k tin và 2k hội thoại:
  - 166 ms khi mọi tin đến đều chưa đọc (ca xấu nhất của DB giả);
  - **109 ms** khi chỉ 10 % hội thoại có 5 tin chưa đọc (ca gần thực tế).
  - Ca thực tế vẫn chậm vì truy vấn **đọc mọi tin đến của mọi hội thoại** rồi mới lọc theo mốc đã đọc.
- **Đề xuất (phương án A3): không lưu bộ đếm.** Thay vào đó, thêm một chỉ mục biểu thức bộ phận trên mã tin dạng số và viết lại truy vấn để mỗi hội thoại nhảy thẳng tới mốc đã đọc.
  - Ca thực tế: 109 ms → **1,4 ms**. Ca xấu nhất: 169 ms → **11,2 ms**.
  - Tốn thêm 3,6 MB, dựng mất 74 ms, chèn tin chậm hơn ≈ 14 %.
  - Không phải sửa đường ghi nào.
- **Phương án B: bộ đếm lưu sẵn** (hướng ghi trong báo cáo Đợt 3).
  - Đọc chỉ mất 18 µs.
  - Nhưng có **31 câu ghi `messages`** trong `store.rs` và `backup.rs`, cộng thêm các lần đổi mốc đã đọc, mà mọi câu đều phải giữ bộ đếm đúng. Rủi ro lệch số cao hơn nhiều so với lợi ích ≈ 1 ms.

## 1. Kiểm kê mã hiện tại

### 1.1 Đường gọi

```text
MCP tool zalo_list_unread  (api_mcp.rs:923-955)
  limit = 1..500 (mặc định 50); khi khoá theo hội thoại (bound) thì lấy 500 rồi lọc
  → with_history(..., HistoryAccess::ReadMessages, |store| store.list_unread_threads(n))
     (with_history gọi store.ensure_schema(), nên DB đã qua thang trước khi truy vấn: api_mcp.rs:171-183)
HTTP GET /api/v1/unread    (api_mcp.rs:1425-1431) → execute_tool_call("zalo_list_unread")
```

- Truy vấn chạy trên tokio của máy chủ MCP: không chặn giao diện, nhưng tác tử phải chờ.
- **Lỗi đúng/sai có sẵn khi khoá theo hội thoại.** Hàm lấy 500 hội thoại rồi mới lọc. Nếu có hơn 500 hội thoại chưa đọc, hội thoại đang khoá có thể **mất khỏi kết quả**.

### 1.2 SQL hiện tại (`store.rs:4205-4241`)

```sql
SELECT t.thread_id, …, COUNT(m.msg_id), MAX(m.ts),
       (SELECT text … WHERE l.is_outgoing = 0 ORDER BY l.ts DESC LIMIT 1), (SELECT sender_name … LIMIT 1)
FROM threads t JOIN messages m ON m.thread_id = t.thread_id
WHERE t.last_read_msg_id là số
  AND COALESCE(m.is_outgoing,0) = 0 AND m.msg_id là số
  AND (length(m.msg_id) > length(t.last_read_msg_id)
       OR (length(m.msg_id) = length(t.last_read_msg_id) AND m.msg_id > t.last_read_msg_id))
GROUP BY t.thread_id ORDER BY MAX(m.ts) DESC LIMIT ?
```

- **Kế hoạch thực thi:** `SCAN m | SEARCH t USING sqlite_autoindex_threads_1 | TEMP B-TREE GROUP BY | TEMP B-TREE ORDER BY`. Tức là quét **toàn bảng `messages`**.
- **Cách so mã tin.** Phép so `(độ dài, chuỗi)` là so số không dấu viết dưới dạng chuỗi. Nó **không** bỏ số 0 đứng đầu. Ngược lại, `merged_read_point_sql!` có `ltrim('0')`.
- **Hai chỗ lệch có sẵn**, cần ghi lại vì phương án mới giữ nguyên hai truy vấn con:
  - Truy vấn con dùng `l.is_outgoing = 0`, còn phần đếm dùng `COALESCE`. Hệ quả: tin có `is_outgoing` NULL được đếm, nhưng không bao giờ là "tin mới nhất".
  - `ORDER BY MAX(m.ts)` không có khoá phụ. Khi `ts` trùng nhau hoặc NULL, thứ tự ở biên `LIMIT` phụ thuộc kế hoạch thực thi.

### 1.3 Bảng và mốc đã đọc

- Cột mốc: `threads.last_read_msg_id TEXT NOT NULL DEFAULT ''`. Mốc chỉ tiến lên (`merged_read_point_sql!`). Ba chỗ ghi mốc:
  - `upsert_thread*` (`store.rs:4100-4170`);
  - `set_thread_read` (`store.rs:4186`);
  - bước v9 (`store.rs:1790`).
- Chỉ mục hiện có trên `messages`:
  - `idx_thread_ts(thread_id, ts)`;
  - autoindex trên `msg_id`;
  - `idx_messages_thread_cli`, chỉ mục bộ phận theo `cli_msg_id`.

  Không chỉ mục nào chứa `is_outgoing`, cũng không chỉ mục nào chứa `msg_id` theo hội thoại.
- Thang P3 (`SCHEMA_VERSION = 10`): mỗi lần đổi schema là thêm một `Step`. Test `schema_ladder_regressions.rs:206` đang khẳng định phiên bản là 10.

## 2. Số đo

Đơn vị µs. Các biến thể A1–A3 đều thêm `t.thread_id` làm khoá phụ trong `ORDER BY`, và được `assert_eq!` **trên cả ba cột** `(thread_id, count, max_ts)` so với truy vấn hiện tại (có cùng khoá phụ), ở cả hai ca.

| Phép đo | Ca xấu nhất (2.000 hội thoại chưa đọc) | Ca thực tế (200 hội thoại × 5 tin) |
|---|---:|---:|
| `list_unread_threads(50)` hiện tại (có hai truy vấn con) | 166.067 | 108.799 |
| Lõi truy vấn hiện tại | 169.052 | 109.195 |
| A1: chỉ mục `(thread_id, length(msg_id), msg_id, ts)`, để SQLite tự chọn thứ tự | 87.551 | 56.915 |
| A2: như A1, ép `threads` làm vòng ngoài (`CROSS JOIN`) | 35.781 | 11.768 |
| **A3: chỉ mục `(thread_id, CAST(msg_id AS INTEGER), ts)` + `CROSS JOIN`** | **11.233** | **1.387** |
| B: bảng đếm `thread_unread`, chỉ đọc | 18 | 18 |

- A1 và A2 vẫn đọc mọi tin đến của hội thoại, vì SQLite không dùng phép so row-value trên biểu thức làm khoảng tìm của chỉ mục.
- A3 thì dùng được khoảng tìm: `SEARCH m USING INDEX idx_messages_unread_num (thread_id=? AND <expr>>?)`.

**Chi phí.** Chèn 10k tin chạy trong giao dịch `ROLLBACK`, trung vị 5 lượt xen kẽ. Mốc so sánh là 211.078 µs (dao động 204.993–223.799).

| | Dung lượng | Dựng trên 200k tin | Chèn 10k tin |
|---|---:|---:|---:|
| A1 | 4,42 MB | 72 ms | — |
| **A3** | **3,61 MB** | **74 ms** | 240.870 (+14 %) |
| A3 + F-A (`from:` của thiết kế tìm kiếm) | +10,2 MB | — | 270.514 (+28 %) |
| B (chỉ có trigger chèn; đo riêng, không xen kẽ) | ≈ 0 | backfill 109 ms | 255.345 (+21 %) |

## 3. Phương án

### A3 (đề xuất): chỉ mục biểu thức bộ phận + viết lại truy vấn

```sql
CREATE INDEX IF NOT EXISTS idx_messages_unread_num
  ON messages(thread_id, CAST(msg_id AS INTEGER), ts)
  WHERE COALESCE(is_outgoing, 0) = 0
    AND length(msg_id) BETWEEN 1 AND 18 AND msg_id NOT GLOB '*[^0-9]*';

SELECT t.thread_id, …, COUNT(*), MAX(m.ts), <2 truy vấn con như cũ>
FROM threads t CROSS JOIN messages m
WHERE m.thread_id = t.thread_id
  AND COALESCE(m.is_outgoing, 0) = 0 AND length(m.msg_id) BETWEEN 1 AND 18
  AND m.msg_id NOT GLOB '*[^0-9]*'
  AND CAST(m.msg_id AS INTEGER) > CAST(t.last_read_msg_id AS INTEGER)
  AND length(t.last_read_msg_id) BETWEEN 1 AND 18 AND t.last_read_msg_id NOT GLOB '*[^0-9]*'
GROUP BY t.thread_id ORDER BY MAX(m.ts) DESC, t.thread_id LIMIT ?;
```

**Không dùng `INDEXED BY`.** Với `INDEXED BY`, câu lệnh **báo lỗi** ("no query solution") trong hai trường hợp:
- chỉ mục chưa có;
- điều kiện trong truy vấn khác chữ so với `WHERE` của chỉ mục bộ phận. Ví dụ: có người sửa thành `m.is_outgoing = 0`.

Chỉ cần `CROSS JOIN` là đủ để SQLite chọn đúng chỉ mục, như bài đo cho thấy. Kế hoạch thực thi được khoá bằng test `EXPLAIN` (mục 4.2). Thiếu chỉ mục thì truy vấn vẫn đúng, chỉ chậm. Với mã hiện tại, trường hợp này không xảy ra, vì `with_history` luôn chạy thang trước.

**Migration.**
- Bước thang 11, `rewrites_data: false`, không sao lưu. Nếu được duyệt, gộp chung bước với F-A.
- Dựng mất 74 ms trên 200k tin.
- Chỉ mục chỉ dùng các cột sẵn có, nên app cũ (nếu được phép mở DB) vẫn tự cập nhật nó.

**Ngữ nghĩa thay đổi** (cần quyết, câu Q2):
- Mã tin dài hơn 18 chữ số không được đếm, vì `CAST` sẽ tràn `INTEGER`. Mã tin Zalo hiện dài khoảng 13 chữ số; cần xác nhận trên DB thật (câu Q2).
- Số 0 đứng đầu bị bỏ khi so. Cách này khớp với `merged_read_point_sql!`, còn truy vấn cũ thì không bỏ.
- `ORDER BY` có thêm khoá phụ `t.thread_id`, nên thứ tự luôn xác định. Truy vấn cũ có thể đổi thứ tự khi `ts` trùng nhau.

**Sửa kèm (khuyến nghị, Q4):** khi MCP khoá theo một hội thoại, truyền `thread_id` vào truy vấn (thêm tham số `only_thread: Option<&str>`). Việc này sửa lỗi "lấy 500 rồi lọc" ở mục 1.1.

**Rủi ro.**
- Thêm một chỉ mục trên đường ghi `messages`: +14 % khi chèn, +28 % nếu làm cùng F-A. Ghi lại một tin không đổi thì chỉ mục không bị chạm, vì các cột trong chỉ mục không đổi.
- `CROSS JOIN` cố định thứ tự vòng lặp: mỗi hội thoại có mốc đã đọc tốn một lần tra chỉ mục. Với 2.000 hội thoại, phần này đã nằm trong 1,4 ms.

### B: bảng đếm `thread_unread(thread_id, unread_count, latest_ts)` giữ bằng trigger

- Đọc mất 18 µs. Ghi chậm thêm +21 %, mà con số này mới chỉ tính trigger chèn.
- Muốn số luôn đúng, phải có trigger hoặc mã ở **mọi** chỗ làm đổi tập "tin đến, mã số, sau mốc":
  - chèn tin, xoá tin, xoá hội thoại;
  - thu hồi tin, tombstone khi tin tự huỷ;
  - đổi `msg_id` (bước v8), đổi `thread_id` (bước v9), đổi `is_outgoing`;
  - mỗi lần mốc đã đọc tiến lên: phải đếm lại, và việc đếm lại cũng cần một chỉ mục như A3.
- `latest_ts` không giảm được khi xoá tin, trừ khi đếm lại.
- Có 31 câu ghi `messages` trong `store.rs` và `backup.rs`, cộng thêm `history_import`. Sót một chỗ là ra số chưa đọc sai một cách lặng lẽ.

### So sánh

| | A3 | B |
|---|---|---|
| Đọc (thực tế / xấu nhất) | 1,4 ms / 11,2 ms | 0,02 ms |
| Ghi | +14 % (chỉ mục) | +21 % chỉ riêng trigger chèn; còn thêm trigger xoá, sửa, đổi mốc |
| Chỗ phải giữ đúng | không có (SQLite tự cập nhật chỉ mục) | mọi đường ghi `messages` và `threads.last_read_msg_id` |
| Rủi ro sai số | thấp: cùng dữ liệu nguồn; chỉ khác ở các điểm đã nêu trong Q2, có test so khớp | cao |
| Dung lượng | +3,6 MB | ≈ 0 |

**Chọn A3.**

## 4. Kế hoạch test

Mọi test không dùng mạng, dùng `:memory:`, đặt trong `tests/`.

1. **`unread_threads_query.rs`: so sánh mới/cũ.** Dựng dữ liệu ngẫu nhiên với hạt cố định, gồm:
   - tin đến và tin đi; `is_outgoing` NULL;
   - `msg_id` không phải số (`out_…`), rỗng, có độ dài khác nhau (10–13 chữ số), và dài 19 chữ số trở lên;
   - `ts` NULL và `ts` trùng nhau;
   - mốc đã đọc rỗng, không phải số, bằng đúng một tin, cao hơn mọi tin;
   - cả nhóm lẫn hội thoại 1-1.

   Khẳng định `list_unread_threads(n)` mới cho cùng bộ `(thread_id, unread_count, latest_ts, latest_text, latest_sender)` như truy vấn cũ có thêm khoá phụ (giữ bản sao SQL cũ trong test). Chỉ được khác ở các ca đã quyết trong Q2.
2. **Kế hoạch thực thi.** `EXPLAIN QUERY PLAN` phải có `SEARCH m USING INDEX idx_messages_unread_num (thread_id=? AND <expr>>?)` và không có `SCAN m`.
3. **Thiếu chỉ mục.** DB chưa có chỉ mục (mở bằng `open_no_migrate`) vẫn trả kết quả đúng.
4. **`schema_ladder_regressions.rs`.** Đi từ v10 lên v11 thì có chỉ mục, không sao lưu, chạy lại không làm gì. Phải **sửa** khẳng định `SCHEMA_VERSION == 10` (cần duyệt).
5. **`api_mcp_regressions.rs`.** `zalo_list_unread` có `limit` và khoá theo hội thoại. Thêm ca có hơn 500 hội thoại chưa đọc mà hội thoại bị khoá vẫn hiện (nếu làm Q4).
6. **`dot4_design_bench.rs`** (mặc định bỏ qua): giữ số trước/sau.
7. Chạy ba lệnh kiểm tra trong `AGENTS.md`.

## 5. Câu hỏi cần chủ dự án quyết

- **Q1.** Có đồng ý bỏ hướng "lưu bộ đếm" của báo cáo Đợt 3, chuyển sang chỉ mục (A3) không?
- **Q2.** Có chấp nhận ba khác biệt nhỏ không?
  - Mã tin dài hơn 18 chữ số không được đếm.
  - Số 0 đứng đầu bị bỏ khi so.
  - Thứ tự có khoá phụ `thread_id`.

  Có thể kiểm trước trên DB thật bằng câu: `SELECT MAX(length(msg_id)) FROM messages WHERE msg_id NOT GLOB '*[^0-9]*'`. Nên thêm câu này vào `db_stats`.
- **Q3.** Gộp chỉ mục này vào cùng bước thang 11 với F-A (thiết kế tìm kiếm), hay tạo ngoài thang (`IF NOT EXISTS` mỗi lần mở) để không tăng `user_version`?
  - Một chỉ mục thuần không làm hỏng app cũ.
  - Tăng phiên bản thì phải sửa `schema_ladder_regressions.rs:206`, và app cũ không mở hay nhập được DB mới.
- **Q4.** Có sửa luôn chế độ khoá theo hội thoại của MCP (truyền `thread_id`) không? Đây là sửa lỗi đúng/sai, không chỉ để chạy nhanh hơn.
- **Q5.** Có chấp nhận chi phí chèn cộng dồn +28 % (A3 + F-A, đo trên `:memory:`) không, hay muốn đo trên tệp WAL trước?

## 6. Quyết định chủ dự án 2026-12-21

Chủ dự án trả lời "theo đề xuất" (qua phiên rà soát tiến độ).

- **Q1: bỏ hướng bộ đếm lưu sẵn.** Làm A3.
- **Q2: chấp nhận ba khác biệt.**
  - Mã tin dài hơn 18 chữ số không được đếm.
  - Bỏ số 0 đứng đầu khi so mã tin.
  - Thêm khoá phụ `t.thread_id` khi sắp xếp.
- **Q3: A3 vào bước thang 11, chung với F-A** (`user_version` 10 → 11).
- **Q4: sửa luôn lỗi MCP "lấy 500 rồi lọc"** khi khoá theo hội thoại. Việc này không đổi schema, làm được ngay (lát L1b).
- **Q5: chấp nhận +28 %**, nhưng chốt sau khi đo trên bản sao DB thật (xem thiết kế tìm kiếm, Q6).
