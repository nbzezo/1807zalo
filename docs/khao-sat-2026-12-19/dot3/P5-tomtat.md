Việc: P5 – Ngân sách xử lý sự kiện mỗi khung
Nhánh: claude/confident-allen-fzlh16 (tách từ: origin/main 93bdae0)
Tệp đã đổi:
- src/event_budget.rs (mới)
- src/saved_accounts_cache.rs (mới)
- src/lib.rs
- src/gui.rs: `check_events` → `handle_events` có ngân sách; `fold_live_batch`; `drain_event_backlog`; `SavedAccountsLoaded`; `saved_accounts_for_frame`
- src/gui/modals.rs: rút hết hàng đợi trước khi chuyển/thêm tài khoản và đăng xuất; danh sách tài khoản lấy từ bộ nhớ đệm
- src/ui_perf.rs: bộ đếm `events_deferred` và `events_coalesced`; `keep_oldest_event`
Kiểm thử đã thêm:
- tests/frame_event_budget_regressions.rs (15 ca)
- tests/frame_event_budget_baseline.rs (1 bài đo, bị bỏ qua theo mặc định)
Kết quả:
  check_invariants.py: đạt (0 vi phạm). Lần đầu vượt R7 vì thêm `Instant::now()` trong src/gui; đã chuyển việc lấy giờ vào mô-đun bộ nhớ đệm.
  cargo test --locked --no-fail-fast: 1587 đạt / 0 lỗi / 8 bỏ qua (P5-test.txt).
  cargo clippy --all-targets -D warnings: 0 cảnh báo (mốc: 0). Lần đầu bị `result_large_err`; đã đổi kiểu trả về sang `Option`.
Đột biến:
- bỏ "ít nhất một sự kiện" trong `exhausted` → test đỏ;
- bỏ phép kiểm "đã có trong danh sách" ở lô sau → test đỏ.
Khác với kế hoạch:
- Làm mờ QR không chuyển ra nền: đo được 0,08 ms mỗi mã.
- "Dựng font" ở màn hình đăng nhập: không tìm thấy việc dựng font mỗi khung ở màn hình này (`ensure_cjk_font` chỉ chạy khi nhận lô hội thoại), nên không đổi.
- Quy tắc gộp hẹp hơn kế hoạch: chỉ gộp lô gồm toàn hội thoại đã có trong danh sách (phản biện, phát hiện 1).
Thay đổi hành vi người dùng thấy được:
- Đợt tin dồn: giao diện không đứng; nhiều lô gộp thành một lượt nên chỉ một tiếng chuông hay một popup.
- Màn hình đăng nhập và thẻ tài khoản trong Cài đặt: danh sách hiện sau vài khung. Thẻ Cài đặt hiện "Đang tải danh sách tài khoản…" trong lúc chờ.
- Thay đổi danh sách do cửa sổ khác gây ra được thấy chậm tối đa 3 giây.
Chưa kiểm được:
- Chạy ứng dụng thật trên Windows: số đo `ui_slow.log`, chi phí DPAPI (huong-dan-do-tren-may.md).
- Vòng lặp giao diện không dựng được trong test; phần thuần có test, phần nối kiểm bằng đọc mã và phản biện.
Chờ duyệt để commit: chủ dự án đã cho phép trước (commit + push nhánh riêng).
