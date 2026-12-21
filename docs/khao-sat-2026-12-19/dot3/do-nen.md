# Đo nền Đợt 3 (cloud, 2026-12-20)

## Môi trường đo

- Máy: Linux, 4 lõi, 15 GB RAM.
- Bản dựng: `cargo test --release --locked` (profile `release`). Lệnh đầy đủ ở `huong-dan-do-tren-may.md` mục 3.
- SQLite chạy trong RAM (`:memory:`), nên chưa có thời gian đọc ghi ổ đĩa.
- Nền mã: `origin/main` = 93bdae0.
- Mỗi số là trung vị của 7 hoặc 15 lần đo sau một lần làm nóng.

**Không có số trên Windows.** Hai việc sau chủ dự án đo theo `huong-dan-do-tren-may.md`:
- `ui_perf` trên phiên chat thật;
- `freelist_count` trên máy đã dùng lâu.

## 1. Sửa bài đo `performance_baseline`

- Ô tìm của giao diện gọi `parse_search_query` rồi `search_messages_advanced` (`gui.rs` `start_message_search`). Bài đo cũ chỉ đo `search_messages`, là đường của MCP.
- `history_and_search_baseline` nay in cả `advanced_us`.
- Kết quả trên 10.000 tin: `history_us` ≈ 0,2 ms, `search_us` ≈ 7,1 ms, `advanced_us` ≈ 7,2 ms (bản debug; bản release gần như bằng vì SQLite đã dựng tối ưu ở cả hai).
- Ca không bị bỏ qua `advanced_search_paths_used_by_the_baseline` giữ hành vi:
  - FTS tìm được từ có dấu;
  - từ không có trong chỉ mục FTS thì chuyển sang `LIKE`;
  - `in:` lọc đúng hội thoại.

## 2. DB giả lớn: 200.000 tin, 2.000 hội thoại

Phân bố lệch: vài hội thoại rất đông, phần lớn ít tin. FTS bật. Tệp DB 76 MB.

### `EXPLAIN QUERY PLAN`

| Truy vấn | Kế hoạch | Nhận xét |
|---|---|---|
| `messages_for` | SEARCH `idx_thread_ts` + TEMP B-TREE (ORDER BY ngoài) | Tốt; B-tree tạm chỉ trên ≤ 100 dòng |
| Tin mới nhất mỗi hội thoại | SEARCH `idx_thread_ts` | Tốt |
| FTS toàn cục | rowid IN (FTS MATCH) + TEMP B-TREE | Sắp xếp mọi kết quả khớp theo `ts` |
| `LIKE` dự phòng | **SCAN messages** + TEMP B-TREE | Quét toàn bảng |
| FTS trong một hội thoại (`in:`) | SEARCH `idx_thread_ts` + FTS | Tốt |
| `from:` | **SCAN messages** | Quét toàn bảng |
| Tra tin theo ID khi upsert | SEARCH autoindex `msg_id` | Tốt |
| Hội thoại không còn tin | SCAN threads + SEARCH covering | Tốt |
| `list_unread_threads` | SCAN threads + SEARCH m + TEMP B-TREE | Đọc mọi tin đến của mọi hội thoại có mốc đã đọc |

### Thời gian (release, µs)

| Phép đo | µs | Chạy ở đâu |
|---|---:|---|
| `messages_for` hội thoại đông, 100 tin | 154 | nền |
| `history_page` 300 tin | 396 | nền |
| `search_messages` (FTS) | 16.674 | MCP |
| `search_messages_advanced`, từ có trong FTS | 16.963 | luồng nền riêng |
| … mảnh giữa từ (FTS trượt → `LIKE`) | **269.764** | luồng nền riêng |
| … không có kết quả (FTS trượt → `LIKE`) | 34.675 | luồng nền riêng |
| … `from:` | **262.732** | luồng nền riêng |
| … `in:<hội thoại> từ` | 7.221 | luồng nền riêng |
| … `has:link` | 83.610 | luồng nền riêng |
| `all_threads` | 1.182 | — |
| `list_unread_threads(50)` | **215.730** | MCP/TUI |
| `hydrate_thread_summaries` 2.000 hội thoại | 39.801 | worker lúc khởi động |
| **Ghi lại 1.000 tin không đổi** (`upsert_message`) | **139.331** | luồng ghi |
| … số dòng bị thay đổi cho 1.000 tin đó | **13.625** | |
| `freelist` sau khi dựng | 168 trang | |

### Nhận xét

1. **Ghi lại tin không đổi rất tốn.** Mỗi tin không đổi vẫn sinh khoảng 13,6 lượt thay đổi dòng: `UPDATE messages`, trigger FTS xoá rồi chèn lại, cập nhật `cli_msg_id`… Đây chính là mục tiêu của P1. P1 bị hoãn vì đụng đúng migration và trigger mà A1 của nhóm A đang sửa (xem tiến độ).
2. **Tìm kiếm `LIKE` dự phòng và `from:` quét toàn bảng**, mất khoảng 0,27 giây trên 200.000 tin. Cả hai chạy trên luồng nền riêng, không chặn giao diện, nhưng người dùng phải chờ. Chưa sửa ở đợt này (ngoài P1–P10). Hướng sửa: ghi vào báo cáo cuối như việc đề xuất.
3. **Không truy vấn chính nào chạy trên luồng giao diện** trong bảng trên. Những chỗ luồng giao diện mở DB thuộc P4.

## 3. Việc cố định mỗi lượt `LiveThreadsUpdated` (P5)

`tests/frame_event_budget_baseline.rs` dựng lại phần việc tỉ lệ với **số hội thoại** mà `check_events` làm cho mỗi lô tin trực tiếp, dù lô đó chỉ có một tin:
- tập `live_ids`;
- `deduplicate_touched`;
- `position`;
- sao chép hội thoại bị chạm;
- `list_order`;
- danh sách hội thoại đã biết.

| Danh sách | Hội thoại bị chạm | µs mỗi lô (release) |
|---|---|---:|
| 200 hội thoại | đông (500 tin) | 208 |
| 200 hội thoại | ít tin | 74 |
| 2.000 hội thoại | đông (2.000 tin) | 1.732 |
| 2.000 hội thoại | ít tin | 829 |
| 2.000 hội thoại | đông (10.000 tin) | **8.704** |

Một đợt 20 lô liên tiếp vào nhóm đông (10.000 tin trong RAM) tốn khoảng 174 ms trong **một khung**. Con số này chưa tính phần trộn tin.

Đây là số "trước" của P5. Số "sau" ở `P5-so-do.md`.

## 4. Màn hình đăng nhập (P5)

| Phép đo | µs (release) |
|---|---:|
| `list_saved_accounts`, 1 / 5 / 10 tài khoản (tệp phiên dạng cũ, không mã hoá) | 9 / 40 / 78 |
| Làm mờ QR 57×57 điểm ảnh | 83 |

- Trên Linux, với tệp không mã hoá, chi phí mỗi khung nhỏ.
- Trên Windows, mỗi tệp còn thêm một lần gỡ khoá DPAPI và một lần mở AES-GCM. Phần mềm diệt virus có thể quét lại mỗi lần đọc tệp.
- `ui_slow.log` hiện có chỉ ghi khung chậm ở màn hình đăng nhập (kế hoạch mục 4), nên chi phí đọc tệp mỗi khung là nghi vấn chính.
- **Làm mờ QR chỉ 0,08 ms mỗi mã QR, nên không chuyển ra luồng nền.**
