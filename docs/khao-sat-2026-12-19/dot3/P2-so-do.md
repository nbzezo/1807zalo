# P2 – Số đo trước và sau

Bản release, đo trên máy phiên làm việc (Linux). Mỗi số là trung vị của 15 vòng; cả bài chạy 3 lần.

Lệnh: `cargo test --release --locked --test persist_dirty_baseline -- --ignored --nocapture`.

Bài đo `tests/persist_dirty_baseline.rs` dựng một hộp thư gồm N hội thoại, mỗi hội thoại 20 tin, riêng một hội thoại "bận" có nhiều tin. Kho là SQLite `:memory:` đã chứa sẵn mọi tin. Mỗi vòng thêm một tin mới vào hội thoại bận, rồi đo hai việc:

- **cũ**: điều GUI làm trước P2. Sao chép mọi tin của các hội thoại trong phạm vi (`clone`), rồi `persist_threads` toàn bộ.
- **mới**: `PersistLedger::plan` + `commit`, rồi `persist_threads` lô đó.

Hai kịch bản:

- "tin mới": tương ứng `persist_thread` / `persist_changed_threads`.
- "cả danh sách": tương ứng `persist_threads_async`, được gọi ở 25 chỗ (ghim, tắt thông báo, đổi tên…).

## Kết quả (khoảng của 3 lần chạy, µs)

| Kịch bản | Hội thoại / tin hội thoại bận | Dựng lô (luồng giao diện) cũ → mới | Ghi (luồng ghi) cũ → mới | Số tin gửi xuống cũ → mới |
|---|---|---:|---:|---:|
| tin mới | 200 / 500 | 98–144 → 133–134 | 1.975–2.069 → **182–201** | 515 → **1** |
| tin mới | 200 / 2.000 | 607–666 → 538–558 | 7.384–7.413 → **212–236** | 2.015 → **1** |
| tin mới | 2.000 / 2.000 | 476–576 → 630–676 | 7.543–7.782 → **213–234** | 2.015 → **1** |
| cả danh sách | 200 / 500 | 1.679–1.881 → 1.486–1.646 | 42.410–45.222 → **27.010–27.982** | 4.525 → 200 |
| cả danh sách | 200 / 2.000 | 2.467–2.609 → 1.951–2.088 | 48.057–49.632 → **27.170–27.570** | 6.025 → 200 |
| cả danh sách | 2.000 / 2.000 | 18.486–20.394 → 14.404–15.228 | 428.302–444.784 → **277.764–293.767** | 42.025 → 2.000 |

Đầu ra thô: `P2-sau.txt` (bản cuối) và `P2-truoc.txt` (lần đo đầu với API khung giữ hành vi cũ; số "cũ" cùng cỡ).

## Đọc số

- **Luồng ghi, tin mới**: giảm 10–35 lần. Lô chỉ còn tin mới và tin mới nhất của hội thoại (thường là một tin), thay vì cả hội thoại.
- **Luồng ghi, cả danh sách**: giảm khoảng 35–45%. Phần còn lại chủ yếu là `upsert` dòng `threads` cho mọi hội thoại. Câu lệnh này còn dùng `conn.execute` (biên dịch lại mỗi lần), chưa qua `prepare_cached` như P1 đã làm cho tin. Đây là việc gợi ý tiếp theo, không làm trong P2.
- **Luồng giao diện**:
  - "cả danh sách" rẻ hơn 10–25%: băm rẻ hơn sao chép.
  - "tin mới" ở hội thoại bận ngang hoặc rẻ hơn. Với 200 / 500 và 2.000 / 2.000 thì đắt hơn khoảng 0,03–0,15 ms, do phải băm từng tin để biết tin nào đổi. Đổi lại, luồng ghi bớt 2–7,5 ms.
- **Kênh sang luồng ghi** chỉ mang tin bẩn: bộ nhớ cấp phát cho mỗi lô giảm theo cùng tỉ lệ với số tin.

## Lịch sử tối ưu dấu vân tay (luồng giao diện, "cả danh sách", 2.000 hội thoại)

| Bản | Dựng lô (µs) |
|---|---:|
| Cũ: sao chép (lần đo riêng với API khung, 1 lần) | 15.366 |
| Băm toàn bộ JSON serde (bản đầu) | 31.396–32.176 |
| Băm trực tiếp từng trường, serde chỉ cho trường lồng nhau có giá trị | 19.449–19.768 |
| \+ bảng khoá không băm lại (`KeyHasher`), bỏ bảng phụ tìm khoá trùng | 20.400 (1 lần) |
| \+ bỏ serde cho `unread_policy` / `reaction_snapshot_provenance` khi bằng mặc định | **14.404–15.228** |

Bản đầu làm luồng giao diện chậm gấp đôi; phản biện độc lập cũng nêu điểm này. Bản cuối không còn chậm hơn cách sao chép.

## Bài đo khung hình (`frame_event_budget_baseline`)

Không liên quan trực tiếp: `live_pass_fixed_work` dựng lại phép sao chép bằng tay, không gọi mã lô ghi, nên không đổi theo P2. Phần dựng lô đã được đo riêng ở trên.

## Chưa đo được

Số đo trên máy người dùng với DB tệp lớn thật, xem `huong-dan-do-tren-may.md`. Lô đối soát (mỗi 200 lô hoặc 10 phút) tốn như một lô "cả danh sách" trước P2, cộng thêm phần băm.
