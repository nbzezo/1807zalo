# Báo cáo cuối Đợt 2 (2026-12-21)

**Tóm tắt:** cả 11 việc của Đợt 2 đã commit trên máy và gộp vào `main` (`d551be1`), **chưa push**. E8 (ký số bản cập nhật) không làm, theo quyết định của chủ dự án.

## Kết quả từng việc

Mỗi việc có:
- một nhánh riêng tách từ `fe8205d` (= main `dce2c83` + E2),
- thiết kế nửa trang và Codex phản biện thiết kế ở chế độ chỉ đọc,
- test trong `tests/`, đã thấy đỏ trước khi sửa,
- ba lệnh kiểm tra chạy trong worktree riêng,
- Codex soát mã, rồi jev chấm trước khi commit.

| Việc | Commit nhánh | Vòng soát mã Codex | jev (commit) |
|---|---|---|---|
| E2 phát hiện zpw_ws treo | fe8205d | 4 (đạt) | đạt |
| T1-c cờ chuyển tài khoản | cb83825 | 1 (đạt) | 0,72 |
| T1-b media đúng thư mục tài khoản | 01ddf5d | 2 (đạt) | 0,39, chủ dự án duyệt |
| E1 proxy cho websocket (HTTP/SOCKS5) | 43f6ebf | 2 (đạt) | 0,60 |
| E4 tải tệp bền, có nút Hủy | 377d2ba | 2 (đạt) + sửa nhỏ | 0,41, chủ dự án duyệt |
| E6 trả lời tự động theo tài khoản | 00ded81 | 2 (đạt) | 0,51, chủ dự án duyệt |
| E7 xác nhận sau khi đã ghi | eb11d87 | 3 (đạt) | 0,63 |
| E9 job CI Windows | 31ee98e | 1 (đạt) | 0,96 |
| E10 đăng nhập không giữ khóa phiên | ad0271c | 6 (đạt) | 0,60 |
| E3 băng báo kết nối + Thử lại | b9a21f3 | 3 (đạt) | 0,66 |
| E5 hàng đợi gửi theo hội thoại + outbox | a2a1d7e | 5 (đạt) | 0,62 |

Ghi chú về Codex:
- Từ vòng 2, Codex chạy model `gpt-6.1-sol`.
- Ngưỡng commit của jev là xác suất "commit ngay" ≥ ~0,6. Ba nhánh dưới ngưỡng (T1-b, E4, E6) đã được chủ dự án duyệt trực tiếp.

## Gộp vào main

- Thứ tự gộp: E2 → T1-c → T1-b → E1 → E4 → E6 → E7 → E9 → E10 → E3 → E5.
- Xung đột khi gộp, đều đã giải:
  - Cargo.toml: E1 và E4 cùng thêm feature.
  - session.rs: E1 thêm proxy, E4 thêm timeout tổng.
  - lib.rs: các nhánh cùng thêm `pub mod`.
  - worker.rs, nhánh SwitchAccount (T1-c + E7 + E10): bỏ dòng worker tự bật cờ, gọi `abort_pending_login_tasks` rồi chờ ghi xong.
  - gui.rs AccountSwitched (E5 + T1-c): đối soát outbox rồi `finish_switch(seq)`.
  - workspace.rs: giữ cả băng kết nối và danh sách tải.
- Sau khi gộp có hai commit chỉnh mẫu test so mã nguồn cho khớp mã đã gộp (`9e74288`, `d551be1`). Không nới điều mà test bảo vệ.
- Kiểm tra trên `d551be1`:
  - invariants: 0 vi phạm;
  - clippy `-D warnings`: sạch;
  - cargo test: **1499 qua, 1 hỏng**. Test hỏng là `location_map_integration::parse_vietnamese_coord_clause_is_linear_on_unclosed_parens`. Test này đo thời gian trên bản debug với ngưỡng 500 ms nên chập chờn khi máy tải nặng: chạy riêng qua 3/3. Không nhánh nào sửa phần vị trí.

## Điều cần biết

- **Test mẫu của Đợt 1 đã đổi theo chữ ký mới** (seq của lần chuyển, cài phiên đăng nhập). Codex xác nhận các kiểm tra lượt và websocket vẫn giữ nguyên.
- **T1-a không làm riêng.** Lý do ghi ở `dot2/T1a-quyet-dinh.md`. E5 đã kiểm lại tài khoản ngay trước khi gửi.
- **E6 chỉ xác nhận bằng mã và test**, chưa thử trên tài khoản thật.
- **E9 chưa kiểm được job CI thật**, vì phải push mới chạy.
- **Thay đổi hành vi người dùng có thể thấy:**
  - E4: chỉ tải tiếp khi máy chủ có ETag mạnh.
  - E5: gửi liên kết lỗi mà không rõ máy chủ đã nhận chưa (hết giờ, lỗi mạng, lỗi 5xx) thì báo "không rõ đã gửi", không tự gửi lại bản chữ.
  - E6: tin không có mã máy chủ thì không trả lời tự động.
  - E1: proxy đã lưu mà không hợp lệ thì tài khoản bị chặn kết nối và hiện thông báo.
  - E10: QR A đã cài phiên mà mật khẩu B thất bại thì vẫn đăng nhập A.

## Việc hoãn (lỗi có sẵn hoặc ngoài phạm vi, theo quyết định "sửa trong phạm vi")

- **T1-c:** `AccountSwitchFailed` chưa mang `seq`, nên khi hai lần chuyển chồng nhau vẫn có thể rối.
- **T1-b:** tìm sticker dùng phiên đang hoạt động.
- **E1:**
  - đổi tài khoản vẫn giữ proxy của tài khoản trước;
  - thẻ ZInstant và tin thoại chưa gắn với tài khoản;
  - Debug của SavedSession/AppSettings có thể in proxy.
- **E5:** chưa phối hợp với thao tác xóa dữ liệu cục bộ; bộ nhớ xem trước liên kết còn sau khi đăng xuất.
- **E6:**
  - MCP lúc đang chuyển tài khoản;
  - lượt mới của cùng một UIN;
  - đọc ghi tệp trên luồng giao diện;
  - tài nguyên MCP.
- **E7:** chưa có rào chắn khi thêm tài khoản; làm mới đồng bộ còn chạy trên luồng giao diện.
- **E10:** các bản sao Session dùng chung một kho cookie.

## Bài học (đã lưu vào bộ nhớ dự án)

- Codex trượt 2 vòng liền trên cùng một chỗ thì dừng vá: thiết kế lại theo một nguyên tắc đơn giản, cho Codex phản biện thiết kế trước, hoặc thu hẹp phạm vi. E10 mất 6 vòng và E5 mất 5 vòng vì vá từng ca.
- Dùng Codex theo mức rủi ro của việc. Codex hết hạn mức thì bỏ qua, dùng jev và ghi rõ trong tiến độ.
