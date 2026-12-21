Việc: P2b – Ghi dòng hội thoại qua bộ nhớ đệm câu lệnh (`prepare_cached` cho `upsert_thread_on_conn`)
Nhánh: perf/dot3-p2b (tách từ: main 344eacb, đã có P2 qua PR #11)

Bối cảnh: `P2-so-do.md` cho thấy sau P2, phần lớn chi phí của lô "cả danh sách" nằm ở việc `upsert` dòng `threads`. Mỗi lô gọi câu này một lần cho mỗi hội thoại, khoảng 135 µs mỗi lần. Câu `INSERT … ON CONFLICT DO UPDATE` rất dài (nhiều `CASE` cho tên hội thoại) và trước đây được biên dịch lại ở mỗi lần gọi qua `conn.execute`. Đây cũng là chi phí chính mà P1 đã tìm ra ở đường ghi tin.

Tệp đã đổi:
- `src/store.rs`: `upsert_thread_on_conn` và `upsert_thread_vanish_on_conn` (cả `INSERT` lẫn `DELETE`) dùng `cached_execute`, cùng helper P1 dùng cho tin. Câu SQL, tham số và cách bỏ qua lỗi của `DELETE` giữ nguyên.
- Tài liệu: `P2b-red.txt`, `P2b-truoc.txt`, `P2b-sau.txt`, `P2b-test.txt`, `P2b-clippy.txt`, `P2b-invariants.txt`, `P2b-tomtat.md`; cập nhật `dot3-tien-do.md`.

Kiểm thử đã thêm: `tests/thread_upsert_cache.rs` (2 ca):
- **Quét mã:** hai hàm ghi dòng hội thoại không còn `conn.execute(` và có dùng `cached_execute(conn,`. Ca này đỏ trước khi sửa (`P2b-red.txt`).
- **Hành vi:** ghi lặp vẫn gộp dòng như cũ. Cụ thể: `last_ts` không lùi; tên chung chung không thay được tên thật; ghi từ lịch sử giữ cài đặt tin tự xoá; người dùng tắt tự xoá thì dòng `thread_vanish` bị xoá. Ca này xanh từ đầu vì nó ghim hành vi hiện có.

Kết quả:
  check_invariants.py: đạt, 0 vi phạm (P2b-invariants.txt)
  cargo test --locked --no-fail-fast: 1738 đạt / 0 lỗi / 11 bỏ qua (P2b-test.txt); mốc main 344eacb: 1736.
  cargo clippy --all-targets -- -D warnings: 0 cảnh báo (mốc: 0) (P2b-clippy.txt)

Số đo (release, 3 lần, `persist_dirty_baseline`; P2b-truoc.txt → P2b-sau.txt), phía luồng ghi:

| Trường hợp | Trước (µs) | Sau (µs) |
|---|---:|---:|
| Cả danh sách, 200 hội thoại / 500 tin | 27.587–28.562 | **1.566–1.590** |
| Cả danh sách, 200 / 2.000 | 27.699–28.504 | **1.572–1.649** |
| Cả danh sách, 2.000 / 2.000 | 279.391–292.756 | **16.630–16.870** |
| Tin mới, 200 / 500 | 198–214 | **26–28** |
| Tin mới, 200 / 2.000 | 212–277 | **63–67** |
| Tin mới, 2.000 / 2.000 | 219–311 | **67–77** |

- Lô "cả danh sách" nhanh hơn khoảng 17 lần, lô "tin mới" nhanh hơn 3–8 lần.
- Đường cũ (sao chép, ghi mọi tin) trong cùng bài đo cũng giảm, từ 43–49 ms xuống 16–22 ms (200 hội thoại), vì đường đó cũng ghi dòng hội thoại.
- Luồng giao diện không đổi.

Bộ nhớ đệm câu lệnh: rusqlite mặc định giữ 16 câu. Đường ghi tin có 18 chỗ gọi đệm, nhưng mỗi lần ghi thường chỉ dùng vài câu. Thêm 2–3 câu của dòng hội thoại không làm câu nóng bị đẩy ra: số đo "tin mới" giảm chứ không tăng.

Khác với kế hoạch: không có; đây là gợi ý tiếp theo ghi ở P2-tomtat.
Thay đổi hành vi người dùng thấy được: không có, chỉ là ghi nhanh hơn.
Chưa kiểm được: số đo trên DB tệp lớn trên máy người dùng.
Chờ duyệt để commit: có
