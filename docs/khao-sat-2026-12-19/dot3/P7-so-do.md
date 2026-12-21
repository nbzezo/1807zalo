# P7 – Số đo trước và sau (số đo cấu trúc, không phải tối ưu tốc độ)

P7 là việc cấu trúc, nên không có số đo thời gian. Các số dưới đây đếm bằng `grep` trên `src/` (ngoài `session.rs`).

| | Trước | Sau |
|---|---:|---:|
| Chỗ tự giải mã phản hồi (`maybe_decrypt` / `decrypt_session`) | 89 | 85 |
| Chỗ tự mã hoá tham số (`encoded_params(`) | 81 | 77 |
| Nhóm endpoint đi qua `Session::call_*` | 0 | 1 (hồ sơ mạng xã hội, 4 lời gọi) |
| Lỗi giải mã bị nuốt trong nhóm đã chuyển | 4 chỗ | 0 (thành `ApiError::Decrypt`) |
| Chuỗi lỗi chứa nguyên phản hồi đã giải mã | 1 (`getprofiles`) | 0 |

Gói tin không đổi: test `urls_match_the_hand_built_ones_byte_for_byte` so URL mới với đúng chuỗi `format!` cũ.

## Đợt 2

| | Sau đợt 1 | Sau đợt 2 |
|---|---:|---:|
| Chỗ tự giải mã ngoài `session.rs` | 85 | 78 |
| Chỗ tự mã hoá tham số | 77 | 70 |
| Nhóm endpoint đã chuyển | 1 | 2 (thêm nhóm kết bạn, 7 lời gọi) |

## Đợt 3

| | Sau đợt 2 | Sau đợt 3 |
|---|---:|---:|
| Chỗ tự giải mã ngoài `session.rs` | 78 | 67 |
| Chỗ tự mã hoá tham số | 70 | 59 |
| Nhóm endpoint đã chuyển | 2 | 3 (thêm nhóm cài đặt hội thoại, 11 lời gọi) |
