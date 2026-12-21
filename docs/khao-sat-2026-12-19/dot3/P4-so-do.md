# P4 – Số đo trước và sau

Bài đo: `tests/ui_db_open_baseline.rs` (bị bỏ qua theo mặc định). Chạy bằng `cargo test --release --test ui_db_open_baseline -- --ignored --nocapture`. Máy Linux trong phiên cloud, DB tạm trên đĩa.

## Trước (mỗi lần gọi trên luồng giao diện)

| Việc | µs |
|---|---|
| Mở tệp DB có sẵn (`MessageStore::open`) | ~685 |
| `refresh_saved_items` | 865 |
| `refresh_draft_reminder_cache` | 778 |
| `toast_due_saved` | 842 |
| Mở DB khi luồng ghi đang giữ giao dịch 300 ms | 764 (WAL không chặn) |

- Số chỗ mở SQLite trên luồng giao diện, theo R15: **40** (`P4-truoc.txt`).
- Trên Windows (Defender, ổ chậm) lần mở thường đắt hơn; chủ máy đo theo `huong-dan-do-tren-may.md`.

## Sau

- Bốn hàm `refresh_scheduled_items`, `refresh_saved_items`, `toast_due_saved`, `refresh_label_usage` không còn mở DB trên luồng giao diện. Chi phí trên luồng giao diện còn lại: chụp dấu tài khoản và xếp việc vào hàng (vài µs).
- R15: **36** chỗ (`P4-sau.txt`); ratchet đặt ở 36.
- Khi bấm nút "Đã lưu" (gọi hai hàm liền nhau), khung đó bớt khoảng 1,7 ms trên Linux.

## Đợt 2

- R15: **36 → 32** chỗ (`P4b-sau.txt`).
- Bốn chỗ được chuyển:
  - đổi sao ↔ lưu;
  - bỏ lưu;
  - lưu ghi chú/hạn;
  - mở "Lịch sử sửa".
- Mỗi chỗ trước đây mở tệp DB trên luồng giao diện, khoảng 0,7 ms trên Linux (`ui_db_open_baseline`).
