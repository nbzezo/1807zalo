Việc: P6 – Danh sách hội thoại và bố cục
Nhánh: claude/confident-allen-fzlh16
Tệp đã đổi: tests/thread_list_baseline.rs (mới, chỉ là bài đo); tài liệu.
Kiểm thử đã thêm: tests/thread_list_baseline.rs (1 bài đo, bị bỏ qua theo mặc định).
Kết quả: không đổi src.
- Bài đo chạy đạt ở bản release.
- Ba lệnh kiểm tra chạy chung ở bước sau (P4).
Khác với kế hoạch:
- Đo xong thấy chi phí nhỏ (≤ 1,4 ms mỗi lần dựng lại; tra ID khoảng 8,5 µs).
- Không làm "số phiên bản thay hạn 500 ms", "last_ts trên hội thoại" và "bảng tra ID".
- Lý do và điều kiện mở lại ở P6-so-do.md.
- Phiên bản bố cục theo hội thoại đã có từ trước (`thread_version`, `row_layout`).
Thay đổi hành vi người dùng thấy được: không.
Chưa kiểm được: `workspace/filter` trên Windows với dữ liệu thật (huong-dan-do-tren-may.md mục 1).
