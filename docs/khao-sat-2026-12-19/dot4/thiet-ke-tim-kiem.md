# Thiết kế: tìm mảnh giữa từ và `from:` không quét toàn bảng

Đợt 4. Đây chỉ là thiết kế, chưa sửa mã sản phẩm.

- Nền mã: `origin/main` = `ee6107f`.
- Số đo lấy từ `do-dot4.txt`, sinh ra bởi bài `tests/dot4_design_bench.rs`, trong một lượt chạy duy nhất.
- Cách đo:
  - truy vấn: trung vị 7 lần;
  - chèn tin: trung vị 3–5 lượt;
  - dựng: một lần;
  - chạy trên `:memory:`, giới hạn của mục 2.0.

## 0. Tóm tắt

**Số của báo cáo Đợt 3 cần đọc lại.**
- Con số 0,27 s đo với `LIMIT 200`. Ô tìm của giao diện dùng `LIMIT 25` (`message_search::MAX_HITS`).
- Đo lại ở 25 kết quả:

  | Ca | Thời gian |
  |---|---:|
  | Mảnh giữa từ khớp nhiều tin | 149 ms |
  | Mảnh khớp ít tin | 37 ms |
  | Mảnh không khớp tin nào | 33 ms |
  | `from:` khớp nhiều người gửi | 144 ms |
  | `from:` khớp một người | 26 ms |

**`from:` không lọc theo `sender_id`.**
- Nó lọc `LOWER(sender_name) LIKE '%…%'`, tức là tìm chuỗi con trong **tên hiển thị lưu ở từng tin**.
- Chỉ thêm chỉ mục `(sender_id, ts)` thì không đủ: bước đổi "tên → id" vẫn quét toàn bảng, đo được 137–148 ms.

**Đề xuất, chia hai bước:**

1. **`from:` theo thiết kế F-A:**
   - thêm bảng tên người gửi `sender_names`, cùng chỉ mục `messages(sender_name, ts)`;
   - dùng **một câu** `sender_name IN (SELECT name FROM sender_names WHERE … LIKE …)`.
   - Kết quả:

     | Ca | Hiện tại | F-A |
     |---|---:|---:|
     | `from:` khớp nhiều | 144 ms | **0,1 ms** |
     | `from:` khớp một người | 26 ms | **0,03 ms** |

   - Kết quả trả về **giống hệt** hiện nay; bài đo có `assert` so khớp.
   - Cái giá:
     - thêm 6,6 MB trên 200k tin;
     - chèn tin chậm thêm ≈ 14 %.
2. **Mảnh giữa từ theo thiết kế S-A:** bảng FTS5 trigram *contentless*.
   - Kết quả:

     | Ca | Hiện tại | S-A |
     |---|---:|---:|
     | Khớp ít tin | 37 ms | 0,03 ms |
     | Khớp nhiều tin | 149 ms | ≈ 52 ms |

   - Cái giá:
     - DB lớn thêm **≈ 41 MB (+54 %)**;
     - chèn tin chậm ≈ 4 lần.
   - Chủ dự án phải quyết đánh đổi này (Q1).
   - Nếu không chọn S-A thì giữ nguyên như hiện nay.

## 1. Kiểm kê mã hiện tại

### 1.1 Đường gọi

| Nơi gọi | Hàm | Giới hạn | Luồng |
|---|---|---|---|
| Ô tìm danh sách hội thoại: `gui.rs:5100` `start_message_search`, chạy sau 0,25 s ngừng gõ | `parse_search_query` → `MessageStore::open_no_migrate` (**kết nối mới mỗi lần tìm**, không chạy thang) → `search_messages_advanced` | 25 | `std::thread::spawn` riêng |
| Chip toán tử: `gui/workspace.rs:1188`, `2077` | chỉ `parse_search_query` | — | luồng giao diện; hàm thuần, rẻ |
| MCP `zalo_search_messages`: nhánh ở `api_mcp.rs:804`, lời gọi ở ≈ `828` | `search_messages` (không có toán tử) | do bên gọi đặt | tokio, qua `with_history` |
| Tìm trong một hội thoại (`in_chat_db_search.rs`) | quét theo trang bằng `VnQuery` | 50 tin, hoặc 20.000 dòng | luồng nền; **ngoài phạm vi** |

### 1.2 SQL của `search_messages_advanced` (`store.rs:3162-3264`)

1. Có từ tự do và có `messages_fts`: chạy `rowid IN (… MATCH 'body : ("w1"* AND …)')`.
2. Bước 1 **không ra kết quả nào**: chạy lại với `LOWER(text) LIKE LOWER('%w%')`. Đây là **quét toàn bảng**.
3. `from:x`: lọc bằng `LOWER(sender_name) LIKE LOWER('%x%') ESCAPE '\'`.
4. Kết thúc bằng `ORDER BY ts DESC LIMIT n`. Không có chỉ mục `ts` riêng, nên mọi dòng khớp phải được sắp trong B-tree tạm.

Ngữ nghĩa hiện tại (phải giữ, hoặc quyết định đổi):

- FTS (`unicode61 remove_diacritics 2`, có gấp `đ`→`d`) **không phân biệt dấu**.
- `LIKE` dự phòng **phân biệt dấu**, và chỉ gấp hoa/thường với chữ ASCII (`LOWER()` của SQLite). Hệ quả:
  - "uye" **không** ra "Nguyễn" (đo: 0 dòng), còn "uyễ" thì ra (46.875 dòng);
  - "Đ" và "đ", "Ễ" và "ễ" là các chữ khác nhau.
- Hàm `like()` (`store.rs:3189`) thoát `%` và `_` nhưng không thoát `\`. Đây là chi tiết có sẵn; test tương đương phải giữ đúng như vậy.
- Cụm `"…"` và `#hashtag` luôn đi qua `LIKE`.

### 1.3 Bảng, chỉ mục, migration

- `messages(msg_id TEXT PK, thread_id, sender_id, sender_name, text, msg_type, ts, is_outgoing, raw_json, startup_snapshot_json, cli_msg_id)`.
- Chỉ mục có sẵn:
  - `idx_thread_ts(thread_id, ts)`;
  - autoindex trên `msg_id`;
  - `idx_messages_thread_cli`, chỉ mục bộ phận (`store.rs:1413`).
- `messages_fts`:
  - FTS5 **có lưu nội dung**;
  - 3 trigger `_ai`, `_ad`, `_au`, trong đó `_au` có `WHEN` của P1;
  - được tạo **ngoài thang** bởi `ensure_fts_schema` ở mỗi lần mở.
- Thang P3 (`src/store_migration.rs`):
  - `SCHEMA_VERSION = 10`;
  - bước có `rewrites_data` thì sao lưu trước khi chạy;
  - `tests/schema_ladder_regressions.rs:206` khẳng định `SCHEMA_VERSION == 10`, nên **tăng phiên bản là phải sửa một test có sẵn**.
- DB có `user_version` cao hơn thì app cũ không mở được, và cũng không nhập được qua `import_history_from_path` (`store.rs:6432-6437`).
- Không có `VACUUM`. Nếu sau này có, `rowid` có thể bị đánh số lại, và mọi bảng FTS phải dựng lại.

### 1.4 Dung lượng hiện tại (DB giả 200k tin, `dbstat`)

| Đối tượng | Byte |
|---|---:|
| Toàn bộ DB | 76.259.328 |
| `messages` | 35.377.152 |
| `messages_fts_*` (content, data, docsize) | 30.883.840 |
| `idx_thread_ts` | 4.427.776 |
| autoindex `msg_id` | 4.308.992 |

## 2. Số đo

### 2.0 Giới hạn của bài đo

- **Môi trường khác app thật:**
  - bài đo chạy `:memory:`, không có WAL, không có fsync;
  - toàn bộ 76 MB nằm trong RAM;
  - app thật dùng tệp WAL, `cache_size=-2000` (2 MB), `mmap_size=0` (`store.rs:777-780`);
  - GUI mở **kết nối mới** cho mỗi lần tìm.
  - Vì vậy các ca quét toàn bảng (30–40 ms) **được đo lạc quan**.
- **Dữ liệu giả không giống dữ liệu thật:**
  - văn bản lặp một mẫu câu;
  - 97 người gửi, quan hệ `sender_id` ↔ tên là 1:1.
  - Vì vậy con số "≈ 204 byte/tin" của trigram khó suy ra cho dữ liệu thật.
- **Đề nghị:** trước khi quyết Q1, chạy lại bài đo trên bản sao DB thật (tệp tạm, không mạng). Xem câu hỏi Q6.

### 2.1 Hiện tại

Giới hạn 25 kết quả, đơn vị µs.

| Truy vấn | µs | Số kết quả | Đường đi |
|---|---:|---:|---|
| `nguyen hue` (FTS trúng) | 11.412 | 25 | FTS, rồi sắp mọi dòng khớp |
| `ung` (giữa từ, khớp 200k) | 149.190 | 25 | FTS trượt → `LIKE`, rồi sắp 200k dòng |
| `00777` (giữa số, khớp 1) | 37.323 | 1 | FTS trượt → `LIKE` quét |
| `khongcotunay` (không có) | 33.088 | 0 | FTS trượt → `LIKE` quét |
| `from:gửi` (khớp 97 tên) | 143.616 | 25 | `LIKE` trên tên, rồi sắp |
| `from:42` (khớp 1 tên) | 25.844 | 25 | `LIKE` trên tên |

### 2.2 `from:`

| Cách | `from:42` | `from:gửi` | Không khớp | Ghi chú |
|---|---:|---:|---:|---|
| Hiện tại (`LIKE` trên tên) | 25.844 | 143.616 | — | quét toàn bảng |
| **F-A**: `sender_names` + `(sender_name, ts)`, một câu có truy vấn con | **30** | **98** | **15** | kết quả bằng `LIKE` (có `assert`); dựng 96 ms; chỉ mục 6,6 MB; bảng tên 4 KB |
| F-B: cột `sender` của FTS có sẵn (tiền tố từ) | 1.716 | 56.187 | — | không đổi schema; ngữ nghĩa đổi |
| Số đại diện: `(sender_id, ts)` + `SELECT DISTINCT sender_id … LIKE` | 136.545 + 11 | 148.256 + 95 | — | bước tra tên vẫn quét: **loại** |
| Trigram, cột `sender` | 6 | 54.963 | — | cần có S-A |

Kế hoạch truy vấn của F-A: `SEARCH messages USING INDEX idx_messages_sender_name_ts (sender_name=?) | LIST SUBQUERY | SCAN sender_names | TEMP B-TREE ORDER BY`.

**`from:42 nguyen` (kết hợp với từ FTS) mất 21.758 µs với F-A**, gần như hiện nay (25.259).
- Lý do: SQLite chọn duyệt FTS "nguyen" (khớp rộng) trước, rồi mới lọc theo tên.
- Muốn nhanh hơn, phải ép thứ tự khi đã có `from:`, ví dụ viết `+rowid IN (…)` hoặc chạy theo tên trước. Phần này **chưa đo**.

### 2.3 Mảnh giữa từ: trigram FTS5

Cấu hình: `tokenize='trigram remove_diacritics 1'`, có gấp `đ`, hai cột `body` và `sender`.

| Biến thể | Kích thước sau `optimize` | Dựng | `optimize` | Chèn 10k tin (trung vị 3) | `ung` | `00777` | `uye` | `ghiệ` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Không có trigram (mốc) | — | — | — | 208.383 | | | | |
| Lưu nội dung | 58,6 MB | 1,20 s | 0,31 s | 860.078 | 52.010 | 33 | 25.805 | 61.474 |
| **Contentless** (`content='', contentless_delete=1`) | **40,8 MB** | 1,16 s | 0,30 s | 853.100 | 51.838 | 32 | 25.043 | 61.581 |
| Contentless `detail=none`, chỉ cột `body` | 11,9 MB | 0,53 s | 0,16 s | 640.785 | 52.220 | **không chạy được** | 25.357 | **không chạy được** |

- Biến thể `detail=none` **bị loại**. Với mọi chuỗi dài hơn 3 ký tự, nó báo "phrase queries are not supported (detail!=full)".
- Kích thước đo **sau `optimize`**. Khi app chèn dần mà không `optimize`, bảng sẽ lớn hơn.
- Trigram khớp `uye` ra 46.875 dòng, đúng bằng số dòng `LIKE '%uyễ%'`. Tức là trigram không phân biệt dấu, và gấp hoa/thường cả chữ Unicode.
- Kế hoạch truy vấn: `SCAN <trigram> VIRTUAL TABLE INDEX 0:M2 | TEMP B-TREE ORDER BY`. Ca khớp nhiều tin vẫn phải sắp mọi dòng khớp (≈ 52 ms cho 200k).
- Chưa đo: duyệt trigram theo `rowid` giảm dần để bỏ bước sắp. `rowid` gần với thứ tự chèn, nhưng **không** trùng thứ tự `ts`.

### 2.4 Phương án rẻ: chỉ mục `messages(ts)`, giữ nguyên `LIKE`

| Truy vấn | µs | So với hiện tại |
|---|---:|---|
| `ung` (khớp nhiều) | 79 | nhanh hơn ≈ 1.900 lần |
| `00777` (khớp 1) | 60.014 | **chậm hơn ≈ 1,6 lần** |
| Không khớp | 57.119 | chậm hơn ≈ 1,7 lần |
| `from:gửi` / `from:42` | 29 / 569 | nhanh hơn |

- Chỉ mục 2,99 MB, dựng 46 ms.

## 3. Phương án

### 3.1 `from:`

**F-A (đề xuất): bảng `sender_names` và chỉ mục `(sender_name, ts)`**

- Lọc theo `sender_name` để **giữ đúng ngữ nghĩa** hiện có. Nghĩa là:
  - so chuỗi con trên tên lưu ở từng tin, kể cả tên cũ;
  - tính cả các dòng có `sender_id` rỗng hoặc `NULL`.
- Schema:
  ```sql
  CREATE TABLE IF NOT EXISTS sender_names (name TEXT PRIMARY KEY) WITHOUT ROWID;
  INSERT OR IGNORE INTO sender_names SELECT DISTINCT sender_name FROM messages
      WHERE COALESCE(sender_name, '') != '';
  CREATE INDEX IF NOT EXISTS idx_messages_sender_name_ts ON messages(sender_name, ts);
  CREATE TRIGGER IF NOT EXISTS sender_names_ai AFTER INSERT ON messages
      WHEN COALESCE(NEW.sender_name, '') != ''
      BEGIN INSERT OR IGNORE INTO sender_names(name) VALUES (NEW.sender_name); END;
  CREATE TRIGGER IF NOT EXISTS sender_names_au AFTER UPDATE OF sender_name ON messages
      WHEN COALESCE(NEW.sender_name, '') != '' AND NEW.sender_name IS NOT OLD.sender_name
      BEGIN INSERT OR IGNORE INTO sender_names(name) VALUES (NEW.sender_name); END;
  ```
- Truy vấn: thay `LOWER(sender_name) LIKE …` bằng
  ```sql
  sender_name IN (SELECT name FROM sender_names WHERE LOWER(name) LIKE LOWER(?) ESCAPE '\')
  ```
  - Một câu duy nhất: không phải ghép danh sách tên, không cần ngưỡng số tên.
  - Mẫu `LIKE` và `LOWER` giữ nguyên, nên kết quả trùng với hiện nay.
- **Thiếu bảng thì quay về cách cũ.** Ô tìm của GUI mở DB bằng `open_no_migrate`, nên DB có thể chưa qua thang.
  - Kiểm sự tồn tại của `sender_names` một lần, giống `has_fts_index`.
  - Nếu chưa có, dùng `LIKE` như hiện nay.
- Một tên không còn tin nào chỉ để lại một dòng thừa trong `sender_names`. Dòng thừa vô hại: truy vấn con trả tên đó, nhưng không khớp tin nào.
- Chi phí:
  - chỉ mục 6,6 MB, bảng 4 KB (97 tên);
  - dựng 96 ms trên 200k tin;
  - chèn 10k tin: 239.586 µs so với 211.078 µs (+14 %, trung vị 5 lượt xen kẽ);
  - **nếu làm cả A3 của thiết kế đếm chưa đọc**: 270.514 µs (**+28 %** chi phí chèn).
- Rủi ro:
  - thêm trigger và chỉ mục trên đường ghi `messages`, đúng vùng P1 đã tối ưu;
  - ghi lại một tin không đổi thì không chạm `sender_names` (trigger `au` có `WHEN`), nhưng vẫn cập nhật chỉ mục nếu `ts` hoặc `sender_name` đổi.

**F-B: dùng cột `sender` của FTS có sẵn, trượt thì quay về `LIKE`**

- Không đổi schema. `from:42` còn 1,7 ms; `from:gửi` còn 56 ms.
- Ngữ nghĩa thành "khớp *tiền tố từ*, không phân biệt dấu". Mảnh giữa từ vẫn rơi về `LIKE`.
- Dùng được làm bước tạm, nếu chưa duyệt việc đổi schema.

### 3.2 Mảnh giữa từ

**S-A (đề xuất có điều kiện): FTS5 trigram contentless**

- Bảng mới:
  ```sql
  CREATE VIRTUAL TABLE messages_tri USING fts5(body, sender,
      tokenize = 'trigram remove_diacritics 1', content = '', contentless_delete = 1);
  ```
  - Trigger cùng khuôn với `messages_fts_*`: dùng `DELETE … WHERE rowid = OLD.rowid` (chạy được với `contentless_delete=1`) và `fts_fold_sql`.
  - Trigger `au` giữ `WHEN` của P1.
  - **Không** dùng lệnh đặc biệt `'delete'`.
  - `rebuild_fts` phải xử lý cả bảng này. Bảng contentless **không nhận** lệnh `'rebuild'`, nên phải dùng `'delete-all'` rồi chèn lại.
- Đặt **ngoài thang**, như `messages_fts`:
  - tạo bằng `IF NOT EXISTS`;
  - lỗi thì ghi log và dùng `LIKE`.
  - Lý do: dựng mất ≈ 1,5 s trên 200k tin (còn lâu hơn trên Windows, ổ chậm). Không nên để nó khoá việc mở DB.
- **Dựng nền theo lô, an toàn với trigger.** Đây là điểm dễ sai nhất: bảng contentless không đọc lại được nội dung, nên một dòng bị chèn trùng hay bị thiếu sẽ không bao giờ được phát hiện.

  1. Trong **một giao dịch**:
     - tạo bảng và 3 trigger;
     - chốt `upto = MAX(rowid)`;
     - ghi `storage_meta.trigram_pending_upto = upto`.

     Từ thời điểm này, mọi dòng có `rowid > upto` đều do trigger lo.
  2. Mỗi lô `[a, b]` (b ≤ upto) chạy trong một giao dịch:
     - `DELETE FROM messages_tri WHERE rowid BETWEEN a AND b`;
     - `INSERT … SELECT … FROM messages WHERE rowid BETWEEN a AND b`;
     - ghi mốc đã xong.

     Vì xoá trước khi chèn, lô vẫn đúng khi trigger `au`/`ad` đã đụng tới dòng trong khoảng đó.
  3. Chưa xong (mốc < upto) thì tìm kiếm dùng `LIKE`.
  4. Xong thì chạy `optimize` một lần.
- Đường tìm kiếm:
  1. FTS hiện có (tiền tố từ).
  2. Trượt, và mọi từ dài ≥ 3 ký tự: dùng trigram `body : "frag"`, ghép bằng AND.
  3. Từ ngắn hơn 3 ký tự, hoặc trigram chưa dựng xong: dùng `LIKE` như nay.
- **Ngữ nghĩa thay đổi:** mảnh giữa từ trở thành **không phân biệt dấu** và gấp hoa/thường cả chữ Unicode. Hành vi này khớp với FTS hiện có và với `VnQuery` trong ô tìm của hội thoại.
- Chi phí:
  - **+40,8 MB** (sau `optimize`) trên 200k tin, tức ≈ +54 %;
  - chèn 10k tin từ 0,21 s lên 0,85 s (≈ +64 µs mỗi tin). Nhập lịch sử 200k tin sẽ thêm ≈ 13 s trên máy đo.
- Rủi ro:
  - `remove_diacritics` cho trigram cần **SQLite ≥ 3.45**; `contentless_delete` cần ≥ 3.43. Bản đi kèm hiện là 3.46, và mọi bản trong lịch sử repo đều dùng `rusqlite 0.32`.
  - **Công cụ ngoài** (sqlite3 CLI, DB Browser) bản cũ sẽ không ghi được vào `messages`, vì trigger tham chiếu tới bảng ảo mà chúng không hiểu.
  - Ca khớp nhiều tin vẫn mất ≈ 52 ms.

**S-B: chỉ mục `messages(ts)`, giữ nguyên `LIKE`**

- Tốn 3 MB, dựng 46 ms.
- Ca khớp nhiều tin còn 79 µs, nhưng ca khớp ít và ca không khớp **chậm đi ≈ 1,6–1,7 lần**.
- Rủi ro: SQLite có thể chọn chỉ mục `ts` cho cả các truy vấn FTS khớp ít, làm chúng chậm đi (chưa đo).
- **Không đề xuất.** S-B làm chậm ca hay gặp (gõ một từ không có trong lịch sử) để đổi lấy ca khớp rất nhiều tin.

### 3.3 So sánh

| | F-A | F-B | S-A | S-B |
|---|---|---|---|---|
| Ca xấu nhất, 200k tin | 0,1 ms | 56 ms | ≈ 62 ms khi khớp nhiều; 0,03 ms khi khớp ít | 60 ms khi khớp ít |
| Dung lượng thêm | +6,6 MB | 0 | **+40,8 MB** | +3 MB |
| Migration | bước 11, ≈ 0,1 s | không | ngoài thang, chạy nền, ≈ 1,5 s | bước 11, 0,05 s |
| Chi phí chèn | +14 % | 0 | **×4** | nhỏ |
| Đổi ngữ nghĩa | không | có (tiền tố từ) | có (bỏ dấu, gấp Unicode) | không |

**Đề xuất:**
1. Làm F-A.
2. Làm S-A chỉ khi chủ dự án chấp nhận dung lượng và chi phí ghi (Q1). Nếu không, giữ nguyên.
3. Không làm S-B.

## 4. Kế hoạch test

Mọi test không dùng mạng, chạy trên `:memory:`, đặt trong thư mục `tests/`.

1. **`search_from_operator.rs`:** `from:` mới trả cùng `msg_id`, cùng thứ tự, như `LIKE` cũ. Bộ dữ liệu phải có:
   - tên có dấu và không dấu, chữ hoa Unicode;
   - một người đổi tên giữa các tin;
   - `sender_id` rỗng hoặc `NULL`, `sender_name` `NULL`;
   - truy vấn chứa `%`, `_` và `\`;
   - kết hợp với từ khoá, `in:`, `before:`.

   Test thêm:
   - `EXPLAIN QUERY PLAN` không có `SCAN messages`;
   - thiếu bảng `sender_names` thì quay về `LIKE`;
   - trigger: chèn tin hoặc đổi tên thì `sender_names` được cập nhật; ghi lại tin không đổi thì không chạm (đo bằng `total_changes()`, như test của P1).
2. **`schema_ladder_regressions.rs`:**
   - mốc v10 → v11 giữ nguyên các dòng và có đủ bảng, chỉ mục, trigger;
   - không sao lưu;
   - chạy lại thì không làm gì;
   - lỗi thì rollback;
   - **sửa** khẳng định `SCHEMA_VERSION == 10` ở dòng 206 (cần duyệt).
3. **Nếu làm S-A**, thêm `search_trigram.rs`:
   - mảnh ≥ 3 ký tự tìm ra, không phân biệt dấu, có gấp `đ`;
   - mảnh < 3 ký tự đi qua `LIKE`;
   - chưa dựng xong thì kết quả giống `LIKE`;
   - **sửa hoặc xoá tin trong lúc dựng dở**, rồi dựng tiếp, cho kết quả giống hệt dựng một lần (so tập `rowid` của các truy vấn mẫu);
   - `rebuild_fts` giữ trigram đồng bộ.
4. **`dot4_design_bench.rs`** (mặc định bị bỏ qua): giữ làm số "trước"; bổ sung số "sau".
5. Chạy ba lệnh kiểm tra của `AGENTS.md`. Bài đo đã qua `cargo clippy --test dot4_design_bench -- -D warnings`.

## 5. Câu hỏi cần chủ dự án quyết

- **Q1.** Có chấp nhận DB lớn thêm ≈ 54 % (≈ 41 MB cho mỗi 200k tin) và chèn tin chậm ≈ 4 lần (nhập lịch sử lâu hơn) để tìm mảnh giữa từ nhanh hơn (S-A) không? Nếu không, giữ nguyên `LIKE`.
- **Q2.** Nếu làm S-A, mảnh giữa từ sẽ thành **không phân biệt dấu và không phân biệt hoa/thường kể cả với chữ có dấu**. Ví dụ "uye" sẽ ra "Nguyễn". Có đồng ý không?
- **Q3.** Có đồng ý tăng `user_version` từ 10 lên 11 cho F-A không? Hệ quả:
  - sửa test `schema_ladder_regressions.rs:206`;
  - app ≤ bản hiện tại sẽ báo "Phiên bản dữ liệu mới hơn ứng dụng";
  - app cũ cũng không **nhập** được DB v11.

  Cách khác: tạo ngoài thang (`IF NOT EXISTS` mỗi lần mở). Cách này không chặn hạ cấp, nhưng lệch quy ước của P3.
- **Q4.** Có làm F-B ngay làm bước tạm (không đổi schema) không?
- **Q5.** Chi phí chèn cộng dồn của F-A và A3 (đếm chưa đọc) là +28 % (đo trên `:memory:`). Có chấp nhận không, hay muốn đo trên tệp WAL trước?
- **Q6.** Chủ dự án có chạy được bài đo trên **bản sao DB thật** không, để có số thật cho Q1? Bài đo hiện chỉ dùng `:memory:`; có thể thêm tuỳ chọn đọc một tệp tạm, vẫn không cần mạng.
- **Q7.** Có sửa câu "0,27 s" trong báo cáo Đợt 3 thành số ở giới hạn 25 của giao diện (mục 0) không?

## 6. Quyết định chủ dự án 2026-12-21

Chủ dự án trả lời "theo đề xuất" (qua phiên rà soát tiến độ).

- **Q1 / Q2: chưa làm trigram (S-A).** Mảnh giữa từ giữ `LIKE` như hiện nay.
- **Q4: làm F-B ngay**, không đổi schema, làm bước tạm cho `from:`.
  - F-B chỉ áp dụng cho `from:`. Cột `sender` của FTS không giúp tìm mảnh giữa từ trong nội dung tin.
  - Khi F-A xong, F-A thay F-B.
  - **Lưu ý ngữ nghĩa** (giống cách tìm theo từ hiện nay):
    - F-B khớp *tiền tố từ*, không phân biệt dấu. Chỉ khi FTS không ra kết quả nào mới rơi về `LIKE`.
    - Hệ quả: khi FTS đã có kết quả, các tên chỉ khớp chuỗi con sẽ **bị bỏ sót**. Ví dụ `from:42` ra "Người gửi 42" nhưng thiếu "Người gửi 142".
    - Ngược lại, F-B có thể ra thêm kết quả mà cách cũ không có: "from:hung" ra "Hùng".
    - F-A khôi phục đúng ngữ nghĩa chuỗi con cũ.
    - Nếu chủ dự án không muốn có giai đoạn ngữ nghĩa lệch như vậy, bỏ lát L1a và chờ L2.
- **Q3: tăng `user_version` 10 → 11 theo thang P3.**
  - Sửa `tests/schema_ladder_regressions.rs:206`.
  - Ghi rõ trong `CHANGELOG.md` rằng app cũ không mở được DB đã nâng.
- **Q5: chấp nhận F-A + A3 (chèn tin +28 %)**, nhưng **chỉ chốt sau khi chủ dự án đo lại trên bản sao DB thật** (trên Windows, xem Q6).
- **Q6: có.** Đây là việc của chủ dự án. Cloud chuẩn bị công cụ đo (lát L1d trong `lat-trien-khai.md`).
- Q7: không có quyết định riêng. Đề xuất sửa câu trong báo cáo Đợt 3 cùng PR của lát L2.
