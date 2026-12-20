# Hướng dẫn đo trên máy Windows (Đợt 3)

Phiên cloud không có tài khoản Zalo, `session.json` hay DB thật. Vì vậy hai phép đo sau chỉ chủ dự án làm được:
- bước 1: `ui_perf` trên phiên chat thật;
- bước 4: `freelist_count` trên máy đã dùng lâu.

Kết quả đo chỉ gồm số và tên giai đoạn, không chứa nội dung tin, tên hay mã hội thoại. Có thể dán thẳng vào báo cáo.

## 1. `ui_perf`: thời gian khung hình trên phiên chat thật

Ứng dụng luôn ghi `ui_slow.log` vào thư mục dữ liệu, cạnh `settings.json`. Không cần bật gì thêm. Tệp có ba loại dòng (xem `src/ui_perf.rs`):
- `slow frame …`: một khung ≥ 50 ms, tối đa một dòng mỗi giây;
- `frame summary 10 s: …`: mỗi 10 giây, chỉ khi có khung trễ quá 16,7 ms. Dòng này có p95 và giá trị lớn nhất của từng giai đoạn (`events`, `events/merge`, `workspace`, `workspace/rows`…) và các bộ đếm;
- `startup …`: GL, vsync, tỉ lệ màn hình, commit.

Các bộ đếm thêm ở Đợt 3:
- `events_deferred`: số sự kiện còn lại trong hàng đợi khi một khung hết ngân sách 8 ms (P5);
- `events_coalesced`: số lô `LiveThreadsUpdated` được gộp vào lô trước nó (P5).

Cách đo, mỗi kịch bản 3 lần, cùng bản dựng release:

1. Đóng ứng dụng. Xoá hoặc đổi tên `ui_slow.log` cũ.
2. Mở ứng dụng và chờ đồng bộ xong (biểu tượng đồng bộ đứng yên).
3. Chạy lần lượt các kịch bản, mỗi kịch bản khoảng 30 giây, cách nhau 15 giây đứng yên:
   - **Cuộn hội thoại dài:** mở hội thoại nhiều tin nhất, cuộn liên tục lên đầu bằng con lăn rồi kéo thanh cuộn xuống cuối.
   - **Tin dồn dập:** nhờ một máy khác gửi liên tục vào một nhóm đông (hoặc mở ứng dụng sau khi tắt mạng 10 phút trong lúc nhóm có nhiều tin).
   - **Tìm kiếm:** gõ một từ phổ biến vào ô tìm ở danh sách hội thoại, rồi một mảnh giữa từ (ví dụ `ung`), rồi `from:<tên>`.
   - **Màn hình đăng nhập:** đăng xuất, để màn hình đăng nhập mở 30 giây với các tài khoản đã lưu.
4. Sao chép `ui_slow.log` sang chỗ khác, ghi kèm tên bản dựng (commit) và kịch bản.

So sánh `main` trước Đợt 3 với nhánh Đợt 3:
- `events p95/max`, `events/merge`;
- `event_age_us`: độ trễ từ lúc worker gửi đến lúc giao diện xử lý;
- `draw_latency_us`;
- số dòng `slow frame`.

Ở màn hình đăng nhập, bản trước Đợt 3 giải mã mọi tệp phiên mỗi khung. Bản mới không làm vậy, nên các dòng `slow frame` ở màn hình này phải giảm.

## 2. `freelist_count`: trang trống trong DB đã dùng lâu

Công cụ `db_stats` chỉ đọc (mở SQLite ở chế độ `READ_ONLY`) và chỉ in số:

```powershell
cargo build --release --locked --bin db_stats
```

Đóng ứng dụng trước để số liệu ổn định. Sau đó chạy trong thư mục dữ liệu của ứng dụng (thư mục chứa `accounts\`):

```powershell
& "<đường dẫn kho>\target\release\db_stats.exe"
```

Mỗi DB in ra:
- `user_version`, `page_size`, `page_count`, `file_bytes`;
- `freelist_count`, `free_bytes`, `free_percent`;
- `rows_messages`, `rows_threads`, `rows_messages_fts`, …

DB được đánh số `[db 1]`, `[db 2]` thay cho tên tệp, vì tên tệp chứa số tài khoản.

Ngưỡng quyết định cho P10 (thu gọn DB):
- **Chỉ đáng thu gọn khi `free_percent` ≥ 20 % và `free_bytes` ≥ 50 MB** ở ít nhất một máy dùng lâu.
- Dưới ngưỡng đó, chi phí `VACUUM` không đáng: phải chép lại cả tệp, khoá DB, và dựng lại FTS vì `VACUUM` có thể đánh số lại `rowid`.

## 3. Bài đo tổng hợp (không cần tài khoản)

Chạy lại được trên mọi máy, kể cả cloud:

```powershell
cargo test --release --locked --test performance_baseline --test frame_event_budget_baseline -- --include-ignored --nocapture --test-threads=1
```

- `performance_baseline::large_profile_query_plans_and_timings` dựng DB giả 200.000 tin / 2.000 hội thoại. Bài đo in ra:
  - `EXPLAIN QUERY PLAN` của các truy vấn chính;
  - thời gian các hàm lưu trữ công khai;
  - chi phí ghi lại 1.000 tin không đổi (mục tiêu của P1);
  - kích thước và `freelist`.
- `frame_event_budget_baseline` đo:
  - phần việc cố định của một lượt `LiveThreadsUpdated`;
  - `list_saved_accounts`;
  - làm mờ QR.

Số đo trên cloud (Linux, 4 lõi) nằm ở `do-nen.md`. Số trên Windows sẽ khác. Khi so trước và sau, chỉ so trên cùng một máy.
