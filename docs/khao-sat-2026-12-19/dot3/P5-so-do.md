# P5 – Số đo trước/sau

Máy cloud Linux 4 lõi, release. Chi tiết cách đo ở `do-nen.md` mục 3–4.

## Gộp `LiveThreadsUpdated`

Việc cố định mỗi lô trên danh sách 2.000 hội thoại: 0,83 ms (hội thoại ít tin) đến 8,7 ms (hội thoại 10.000 tin trong RAM).

| Kịch bản: 20 lô liên tiếp vào cùng một nhóm đông đã có trong danh sách | Trước | Sau |
|---|---:|---:|
| Số lượt xử lý đầy đủ | 20 | 1 (gộp ≤ 64 lô) |
| Việc cố định trong khung đó | ≈ 20 × 8,7 = 174 ms | ≈ 8,7 ms |
| Phần trộn từng tin | như cũ | như cũ (mọi tin vẫn đi qua vòng trộn) |

- Số "sau" là phép nhân từ số đo một lượt, không phải đo trực tiếp vòng lặp giao diện: `ZaloGuiApp` không dựng được trong test (kế hoạch mục 0.4).
- Số đo thật trên Windows: các bộ đếm `events_coalesced` và `events p95` trong `ui_slow.log` (`huong-dan-do-tren-may.md` mục 1).

## Ngân sách 8 ms

| | Trước | Sau |
|---|---|---|
| Một khung xử lý sự kiện tối đa | toàn bộ hàng đợi | ≥ 1 sự kiện, dừng khi đã qua 8 ms |
| Khung có hàng đợi còn lại | — | `events_deferred=1`, có `request_repaint()` |

Một sự kiện nặng vẫn chạy trọn. Ngân sách chỉ ngăn chuỗi sự kiện kéo dài một khung.

## Màn hình đăng nhập và thẻ tài khoản trong Cài đặt

| | Trước | Sau |
|---|---|---|
| Lần gọi `list_saved_accounts` | mỗi khung, trên luồng giao diện | khi cần (chưa có danh sách, đổi tài khoản, sau thay đổi) và mỗi 3 giây, trên luồng nền |
| Chi phí mỗi khung (Linux, 10 tài khoản, tệp không mã hoá) | 78 µs | sao chép danh sách (≈ 1 µs) |
| Chi phí mỗi khung trên Windows | 78 µs + 10 × (DPAPI + AES-GCM) | như dòng trên |

Làm mờ QR: 0,08 ms mỗi mã, chạy một lần mỗi mã → **không đổi** (không đáng tối ưu).
