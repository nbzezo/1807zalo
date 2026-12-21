# P10 – Số đo: gộp lần ghi `threads.json`

Bài đo: `tests/p10_thread_list_bench.rs` (`#[ignore]`), bản release, Linux cloud 4 lõi, 3 lần.

```
cargo test --release --locked --test p10_thread_list_bench -- --ignored --nocapture
```

Kịch bản: tài khoản có N hội thoại, 100 lô liên tiếp, mỗi lô một tin mới, chạy qua `write_from` thật (SQLite trong thư mục tạm).
- **mỗi lô**: ghi tệp sau mỗi lô (hành vi trước P10, giả lập bằng `flush_thread_list` sau mỗi lô);
- **gộp**: chỉ đưa vào ô chờ, ghi một lần ở cuối.

Hai cách chạy trong cùng một lần chạy, cùng mã, nên so được với nhau.

| N hội thoại | Tệp JSON | Lần | Mỗi lô (ms/lô) | Gộp (ms/lô) |
|---|---|---|---|---|
| 200 | 124 KB | 1 | 3,35 | 2,09 |
| 200 | | 2 | 3,28 | 2,04 |
| 200 | | 3 | 3,47 | 2,27 |
| 2.000 | 1,25 MB | 1 | 7,10 | 3,64 |
| 2.000 | | 2 | 6,33 | 3,03 |
| 2.000 | | 3 | 7,21 | 3,29 |

Nhận xét:
- Luồng ghi tốn ít hơn khoảng 35 % (200 hội thoại) và 50 % (2.000 hội thoại) mỗi lô. Mỗi lô không còn serialize, `fsync` và đổi tên một tệp 1,25 MB.
- Phần còn lại (2–3,6 ms) là giao dịch SQLite và `SummaryCache::update`, vốn sao chép cả danh sách tóm tắt mỗi lô. Có thể bỏ lần sao chép này bằng cách chỉ dựng danh sách khi ghi tệp. Chưa làm ở P10; ghi thành việc đề xuất.
- Luồng giao diện không đổi: việc ghi tệp vốn đã nằm trên luồng `persist-threads`.
- Số trên Windows (ghi tệp và `fsync` chậm hơn, có thể bị phần mềm diệt virus quét) sẽ khác. Khi so, chỉ so trên cùng một máy.
