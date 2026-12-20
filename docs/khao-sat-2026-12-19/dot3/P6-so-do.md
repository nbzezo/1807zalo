# P6 – Danh sách hội thoại và bố cục: số đo và quyết định

Bài đo: `tests/thread_list_baseline.rs` (bị bỏ qua theo mặc định), release, Linux 4 lõi.

```
cargo test --release --locked --test thread_list_baseline -- --ignored --nocapture
```

| Danh sách | Tin trong RAM | Dựng lại danh sách (µs) | Dấu vân tay mỗi khung (µs) | Tra ID tuyến tính, 100 lần (µs) |
|---|---:|---:|---:|---:|
| 200 hội thoại | 11.950 | 27 | 1 | 40 |
| 2.000 hội thoại | 49.980 | 452 | 1 | 844 |
| 2.000 hội thoại | 209.900 | 1.353 | 1 | 888 |

"Dựng lại" gồm:
- lọc hội thoại hiện được;
- sắp xếp "ghim trước, mới nhất trước", trong đó khoá `last_ts` quét mọi tin của mọi hội thoại.

"Dựng lại" không gồm phần tra cài đặt cho từng hội thoại (nhãn, ẩn, lưu trữ, người lạ, thư mục). Phần đó chỉ đo được trên máy thật, qua giai đoạn `workspace/filter` trong `ui_slow.log`.

## Hiện trạng đã có sẵn

- Bố cục hàng tin đã có phiên bản theo hội thoại: `thread_version.rs`, `row_layout.rs` (đợt 4b trước đây).
- Danh sách bên trái dựng lại khi:
  - dấu vân tay của 64 hội thoại đầu đổi, hoặc truy vấn, bộ lọc, hội thoại đang chọn đổi;
  - hoặc sau 500 ms.

## Quyết định: không sửa mã ở P6

- **Hạn 500 ms → số phiên bản.**
  - Hạn 500 ms là lưới an toàn: `self.threads` bị sửa ở hàng chục chỗ, nên một số phiên bản đầy đủ phải được tăng ở mọi chỗ đó. Bỏ sót một chỗ là danh sách hiện sai, không tự sửa.
  - Lưới an toàn tốn tối đa 2 lần dựng lại mỗi giây, tức khoảng 2 × 1,35 ms, dưới 0,3 % một lõi ở danh sách lớn nhất đã đo.
  - Rủi ro lớn hơn lợi ích.
- **`last_ts` lưu trên hội thoại.**
  - Quét tin để lấy `last_ts` chiếm phần lớn 1,35 ms.
  - Lưu sẵn đòi mọi đường trộn tin cập nhật nó, và vướng cùng vấn đề "nhiều chỗ ghi".
  - Chỉ đáng làm nếu `workspace/filter` trên Windows cho thấy p95 vượt khoảng 4 ms.
- **Bảng tra ID → vị trí.**
  - Mỗi lần tra tuyến tính tốn khoảng 8,5 µs trên 2.000 hội thoại.
  - Một lô tin trực tiếp chỉ tra vài lần.
  - Bảng tra phải được làm mới sau mọi lần chèn, xoá, sắp xếp `self.threads`. Không đáng.

**Điều kiện mở lại P6:**
- `ui_slow.log` trên Windows cho thấy `workspace/filter` p95 ≥ 4 ms;
- hoặc `workspace` chiếm phần lớn các khung chậm khi cuộn hoặc nhận tin dồn.
