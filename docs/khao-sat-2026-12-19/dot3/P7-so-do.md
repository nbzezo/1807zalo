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

## Đợt 4

| | Sau đợt 3 | Sau đợt 4 |
|---|---:|---:|
| Chỗ tự giải mã ngoài `session.rs` | 67 | 52 |
| Chỗ tự mã hoá tham số | 59 | 44 |
| Nhóm endpoint đã chuyển | 3 | 4 (thêm nhóm gửi tin và trạng thái, 15 lời gọi trong 11 hàm) |
| Hàm gửi tin coi giải mã hỏng là lỗi | — | 0 (6 hàm qua `call_post_sent`, giữ phong bì thô như cũ) |

## Đợt 5 (P7e)

| | Sau đợt 4 | Sau đợt 5 |
|---|---:|---:|
| Chỗ tự giải mã ngoài `session.rs` | 52 | 45 |
| Chỗ tự mã hoá tham số | 44 | 35 |
| Nhóm endpoint đã chuyển | 4 | 5 (thêm nhóm bảng tin, ghim tin và bình chọn: 9 lời gọi trong 6 hàm, bỏ 1 hàm không dùng) |
| `#[allow(dead_code)]` trong `chat.rs` | 1 (`board_post_json`) | 0 |

## Đợt 6 (P7f)

| | Sau đợt 5 | Sau đợt 6 |
|---|---:|---:|
| Chỗ tự giải mã ngoài `session.rs` | 45 | 40 |
| Chỗ tự mã hoá tham số | 35 | 32 |
| Nhóm endpoint đã chuyển | 5 | 6 (thêm nhóm đọc nhóm và hồ sơ: 5 lời gọi trong 5 hàm) |
