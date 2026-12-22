# Tóm tắt lát L1d: đo trên bản sao DB thật

**Nhánh:** `perf/dot4-l1d-do-db-that`, tách từ `origin/main` `7fb21ed` (đã có PR #24).

## Tệp đã đổi

- `src/storage_stats.rs`: thêm hai trường `numeric_msg_id_max_len` và `numeric_msg_ids_too_long` (số mã tin dài quá 18 chữ số).
  - Chỉ in số, không in mã.
  - `db_stats` có thêm hai dòng tương ứng mà không phải sửa gì.
- `tests/dot4_design_bench.rs`: thêm bài `dot4_real_db_measurements`.
  - Bị `#[ignore]`, chỉ chạy khi đặt `DOT4_BENCH_DB`.
  - Mở DB nguồn ở chế độ chỉ đọc, chép bằng API backup vào thư mục tạm, rồi đo trên bản chép (mở như app: WAL, cache 2 MB).
  - Đo các phần: A3, F-A (so khớp với `LIKE`), `from:` và tìm mảnh giữa từ hôm nay, chi phí chèn xen kẽ 5 lượt.
  - Chỉ in thời gian, kích thước và số đếm. Xong thì xoá bản chép.
- `docs/khao-sat-2026-12-19/dot4/huong-dan-do.md`: hướng dẫn chủ dự án đo trên Windows, kèm bảng đọc kết quả.
- `docs/khao-sat-2026-12-19/dot4/lat-trien-khai.md`: bỏ L1a theo quyết định của chủ dự án; thứ tự làm là L1d → L1b → L1c.

## Kiểm thử

- `tests/storage_stats_regressions.rs` thêm ca `reports_numeric_message_id_lengths_without_ids`.
  - Ca này phải đỏ trước khi sửa: xem `L1d-red.txt`.
  - Tên trường dùng `too_long` thay cho `over_18`, vì ca có sẵn quy định tên dòng chỉ gồm chữ thường và `_`. Không sửa ca có sẵn.

## Kết quả

| Bước | Kết quả | Tệp |
|---|---|---|
| `check_invariants.py` | 0 vi phạm | `L1d-invariants.txt` |
| `cargo test --locked --no-fail-fast` | 1856 đạt / 0 lỗi / 15 bỏ qua | `L1d-test.txt` |
| `cargo clippy --all-targets -D warnings` | đạt trên Linux và trên `x86_64-pc-windows-gnu` | `L1d-clippy.txt` |
| Chạy thử `dot4_real_db_measurements` | đạt (chi tiết bên dưới) | — |

Chạy thử bài đo trên một DB giả dạng tệp (50k tin, `user_version` 0):
- bản chép được nâng lên v10, tệp gốc giữ nguyên (vẫn `user_version` 0, không có FTS, không có `-wal`);
- `a3_rows_differing=0` và `same_as_like=true`;
- chi phí chèn trên tệp WAL: A3 +6 %, F-A +8 %, cả hai +10 %. Trên `:memory:` các con số này là +14 % / +14 % / +28 %.

## Ghi chú

- Biến `DOT4_BENCH_DB` chỉ có hiệu lực trong bài đo bị `#[ignore]`, và chỉ chạy khi chủ dự án tự đặt. Bộ test hồi quy vẫn chỉ dùng `:memory:`, không đọc DB thật.
- Muốn chạy clippy cho `windows-gnu` trên Linux cần cài `gcc-mingw-w64-x86-64` và `g++-mingw-w64-x86-64` (do `openh264-sys2`).
