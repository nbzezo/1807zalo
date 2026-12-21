# Phản biện độc lập: Đợt 4 (thiết kế)

Phản biện do một subagent độc lập thực hiện. Subagent chỉ nhận mã và ba tài liệu, không nhận kết luận của người viết. Nó đối chiếu từng khẳng định với mã nguồn; kết quả đúng ở các điểm sau:

- thang `user_version`;
- FTS và cách `from:` đang lọc;
- `MAX_HITS = 25`;
- người gọi `list_unread_threads`;
- 31 câu ghi `messages`;
- đường đi của lỗi đăng nhập;
- các số liệu khớp với `do-dot4.txt`.

Kết quả chạy lại sau khi sửa:

- `check_invariants.py`: đạt, 0 vi phạm.
- `cargo clippy --locked --test dot4_design_bench -- -D warnings`: đạt.
- Bài đo: chạy lại toàn bộ, ghi một lượt duy nhất vào `do-dot4.txt`.

## Ý nghiêm trọng

| # | Ý | Xử lý |
|---|---|---|
| N1 | Bài đo vi phạm clippy `useless_format`, làm hỏng cổng `--all-targets` | Đã sửa; clippy `-D warnings` đạt. |
| N2 | Phương án F-A (`from:`) được đề xuất nhưng chưa đo: số đã ghi là của `sender_id` (số đại diện) | Đã đo đúng F-A: bảng `sender_names`, chỉ mục `(sender_name, ts)` và trigger, chạy một câu có truy vấn con. Có `assert` kết quả bằng `LIKE`. Kết quả: 15–98 µs, chỉ mục 6,6 MB, chèn chậm hơn 14 %. Ghi rõ số đại diện là đã loại. |
| N3 | Dựng trigram nền theo lô trong lúc trigger đang chạy có thể trùng hoặc thiếu dòng; bảng contentless không tự phát hiện được | Đã ghi thuật toán: trong cùng giao dịch tạo bảng và trigger thì chốt `upto`; mỗi lô xoá dải `rowid` rồi chèn lại. Thêm test "sửa/xoá trong lúc dựng dở". |

## Ý nên sửa

| # | Ý | Xử lý |
|---|---|---|
| S1 | Có số không truy được về tệp đo; thời gian dựng A3 chưa đo | Mọi số trong tài liệu nay lấy từ **một** lượt chạy trong `do-dot4.txt`. Đã đo A3 dựng mất 74 ms. |
| S2 | Chi phí chèn chỉ đo một lần, nhiễu lớn | Lấy trung vị 5 lượt, chạy xen kẽ (trigram lấy trung vị 3). Ghi khoảng min–max của mốc. |
| S3 | Trường `grown_bytes` gây hiểu sai (do tái dùng freelist); kích thước trigram đo sau `optimize` | Đã bỏ `grown_bytes`, chỉ dùng `dbstat`. Ghi rõ "sau `optimize`". |
| S4 | `:memory:` khác DB thật (WAL, `cache_size` 2 MB, mỗi lần tìm mở kết nối mới) | Thêm mục 2.0 "Giới hạn" và câu hỏi Q6 (đo trên bản sao DB thật). |
| S5 | A3 chỉ so `thread_id`, chưa so số đếm; ngoài ra thứ tự khi `ts` trùng phụ thuộc kế hoạch | Bài đo nay so đủ `(thread_id, count, max_ts)`. Thêm khoá phụ `t.thread_id` vào thiết kế; kế hoạch test có ca `ts` NULL hoặc trùng. Bỏ câu "rủi ro sai số: không". |
| S6 | `INDEXED BY` báo lỗi cả khi điều kiện lệch chữ; `with_history` luôn chạy thang | Bỏ `INDEXED BY`, chỉ giữ `CROSS JOIN` và test `EXPLAIN`. Sửa phần mô tả rủi ro. |
| S7 | F-A: thiếu bảng khi DB mở bằng `open_no_migrate`; ngưỡng 500 tên; chưa tính chi phí ghi cộng dồn | Thêm nhánh quay về `LIKE` khi thiếu bảng. Bỏ ngưỡng (dùng truy vấn con). Đo chi phí cộng dồn A3 + F-A: +28 % (Q5). |
| S8 | Tăng v11 làm hỏng `schema_ladder_regressions.rs:206`; app cũ không nhập được DB v11 | Đã ghi vào mục 1.3 và Q3 của cả hai tài liệu, và xin duyệt sửa test. |
| S9 | Rủi ro trigram: cần SQLite ≥ 3.45; contentless không có `'rebuild'`; gấp hoa/thường Unicode; công cụ ngoài bản cũ | Đã ghi vào S-A và Q2. |
| S10 | Bộ phân loại lỗi đăng nhập: thứ tự quy tắc lệch với bảng (429, AES, decode → `Network`); 18012 và 600/-102 chưa có bằng chứng | `Network` chỉ khi `is_connect`, `is_timeout` hoặc `is_request`. Lỗi decode, builder, AES vào `Unknown`. HTTP 429 vào `RateLimited`. Bỏ `SessionExpired`; 18012 và 600/-102 vào `Rejected`. Ca test lỗi builder nay mong `Unknown`. |
| S11 | Có sẵn hàm `check_api_error` và `format_transport_error`; khi cắt chuỗi phải cắt theo `chars()` | Đã dùng hai hàm này trong thiết kế; ghi cách cắt chuỗi. |
| S12 | `GuiEvent` không có `#[derive]` | Đã sửa câu; ghi yêu cầu `pub` và các derive cần cho test. |
| S13 | Thiếu hai chỗ neo test: `login_lock_regressions.rs:90` và `:91` | Đã thêm; khuyên dùng `String::new()`. |
| S14 | GUI còn các chỗ ghi `login_status_msg` khác | Đã liệt kê. Hàm `clear_login_feedback()` gom việc xoá; không đụng `modals.rs` trong đợt này. |
| S15 | Hợp đồng ngôn ngữ cho phần "Chi tiết"; an toàn khi bắt gói tin; tác động phụ của sửa `login.rs` | Q4 có hai lựa chọn (khuyên chỉ ghi log và có nút sao chép). Q1 ghi cảnh báo dùng tài khoản thử và che bí mật. Tác động phụ đã ghi ở bước 2. |

## Ý nhỏ

Đã sửa:
- tên `ATTEMPTS`;
- số dòng ở `session.rs` và `api_mcp.rs`;
- tỉ lệ "≈ 1.900 lần" (trước ghi sai là 2.500);
- con số không khớp 50/60 ms;
- lỗi "lấy 500 rồi lọc" của MCP khi khoá theo hội thoại, nay ghi là lỗi đúng/sai (Q4 của tài liệu đếm chưa đọc);
- chỗ lệch `is_outgoing` có sẵn trong truy vấn con;
- ký tự `\` trong `like()`;
- ý duyệt trigram theo `rowid` giảm dần (ghi là chưa đo);
- `idx_messages_thread_cli`.
