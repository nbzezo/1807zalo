# P1 – Số đo trước và sau

Bản release, đo trên máy phiên làm việc (Linux), mỗi phép đo chạy 3 lần.

## Bài đo chuẩn `performance_baseline::large_profile_query_plans_and_timings`

Ghi lại 1.000 tin đã có và không đổi, trên DB `:memory:` 20.000 tin. Lệnh:
`cargo test --release --locked --test performance_baseline large_profile -- --ignored --nocapture`.

| | Thời gian (ms) | Lượt đổi dòng (`total_changes`) |
|---|---:|---:|
| Trước (nhánh sau khi gộp A1/A2, `P1-truoc.txt`) | 164–185 | 13.625 |
| Chỉ dùng bộ nhớ đệm câu lệnh | 44–49 | 13.625 |
| Chỉ chặn ghi thừa (bản `UPDATE … FROM`, đã bỏ) | 305–336 | 0 |
| Chỉ chặn ghi thừa (bản `SELECT` thăm dò, không đệm) | 178–201 | 0 |
| **Sau: thăm dò + bộ nhớ đệm (`P1-sau.txt`)** | **13,1–13,2** | **0** |

## DB dạng tệp (giống ứng dụng thật)

Bài đo tạm, không commit: 20.000 tin, ghi lại 5.000 tin không đổi theo lô 500 tin/giao dịch.

| | Thời gian (ms) |
|---|---:|
| Trước | 858–932 |
| Chỉ dùng bộ nhớ đệm câu lệnh | 158–170 |
| **Sau** | **56–59** |

## Phát hiện trong lúc đo

- Chi phí chính **không** nằm ở lần ghi thừa. Nó nằm ở việc biên dịch lại câu SQL mỗi lần gọi: `conn.execute` / `conn.query_row` không dùng bộ nhớ đệm, mà các câu `CASE` trong `upsert_message` rất dài.
  - Từng câu SQL tự chạy chỉ mất 1–2 µs, trong khi một lần `upsert_message` mất khoảng 170 µs.
- Bản `UPDATE … FROM` của thiết kế ban đầu chậm gấp đôi. SQLite tính phép nối vào bảng tạm trước khi ghi. Bản này đã được thay bằng một `SELECT` thăm dò, còn câu `UPDATE` cũ giữ nguyên văn.
