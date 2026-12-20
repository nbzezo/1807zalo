# Phân loại kết quả Codex phản biện vòng 1 (Đợt 2)

Kết quả: T1-c **PASS**, E9 **PASS**. 8 nhánh **FAIL**.

Kiểm tra ba lệnh (worktree kiểm tra riêng):
- T1-c, T1-b, E1, E7 sạch cả ba lệnh.
- Clippy bắt lỗi nhỏ ở E3, E4, E5, E6.
- E5 làm hỏng `backup_crypto::opening_up_to_date_store_does_not_require_a_writer_lock`, vì bảng outbox ghi phiên bản mỗi lần mở DB.
- E6 hỏng `location_map_integration`: test đo thời gian chập chờn, đã gặp từ trước, không liên quan.

Ký hiệu: **S** = sửa trong lượt này (lỗi do thay đổi gây ra, hoặc nằm thẳng trong yêu cầu của việc). **H** = hoãn, ghi thành việc sau (lỗi có sẵn từ trước hoặc mở rộng phạm vi).

| Nhánh | S (sửa ngay) | H (hoãn) |
|---|---|---|
| T1-b | #1 UIN rỗng hoặc không an toàn thì không ghi đĩa; #3 clipboard và ảnh chụp màn hình theo chủ yêu cầu; #4 avatar cũ trong theme.rs; #6 chú thích; thêm test cho hàm chọn thư mục | #2 tìm nhãn dán dùng phiên của tài khoản khác (việc gắn tài khoản riêng) |
| E1 | #1 đổi proxy thì ngắt socket cũ; #2 phát video/thoại dùng proxy đã áp, không lấy ô cài đặt đang sửa; #5 kiểm URI proxy để reqwest không lặng lẽ đi thẳng; #8 log tiếng Anh; #9 kiểm chặt câu trả lời CONNECT/SOCKS; #12 IPv6; thêm test | #3 khôi phục proxy hỏng lúc khởi động thì đi thẳng (có sẵn); #4 chuyển tài khoản giữ proxy của tài khoản trước (có sẵn); #6 ZInstant, #7 thoại không gắn tài khoản (có sẵn); #10 `Debug` của SavedSession/AppSettings lộ proxy (có sẵn) |
| E3 | #1 giới hạn chiều cao thanh báo; #2 hẹn vẽ lại khi tới ngưỡng; #3 nút thử lại chỉ tác dụng lên lần chờ hiện tại; #4 mang thế hệ liên kết; #5 kết quả HTTP về muộn không đè trạng thái mới; #7 TextRole::Label | — |
| E4 | #1 `.part` tạo bằng `create_new`, chỉ xóa tệp của chính lượt tải; #2 kiểm tài khoản trước khi tải, hủy các lượt tải khi chuyển tài khoản hoặc đăng xuất; #3 hạn 30 s cho phần header, hủy được; #4 kiểm đủ `Content-Range`, chỉ tải tiếp khi có ETag mạnh và `If-Range`; #5 dọn khi tác vụ bị hủy; #6 lỗi đĩa là lỗi cuối; #7 bỏ URL khỏi thông báo lỗi; #8 giới hạn chiều cao thông báo | — |
| E5 | #1 đối soát cả khi khởi động; #2 ghi outbox trước khi xếp hàng; #3 ghi outbox lỗi thì không gửi; #4 không xóa dòng khi job bị hủy hoặc panic; #5/#6 đối soát tuần tự theo tài khoản, trong giao dịch, giữ dòng tới khi giao diện nhận; #7 kiểm lại tài khoản và thế hệ ngay trước khi gửi; #9 khớp thêm thread và tin gửi đi; #10 không ghi khi phiên bản đã đúng; #13 bỏ `Debug`; #15 | #8 hàm gửi liên kết có sẵn tự gửi lại bằng text khi lỗi (đổi hành vi gửi, **cần anh quyết**); #11 phối hợp với cổng xóa dữ liệu; #12 bộ đệm xem trước sau khi đăng xuất |
| E6 | #2 chỉ chép quy tắc chung khi tệp riêng chưa có; #3 trả lời tự động luôn gửi text thuần (không thành thẻ liên kết); #5 khử trùng theo ID máy chủ; #6 bỏ lịch sử trước khi ghi nhớ ID; #7 chuẩn hóa thời gian; #9 trả lời tự động lỗi không chép vào ô soạn; #12 | #1 MCP add/export khi đang chuyển tài khoản; #4 thế hệ khi đăng nhập lại cùng UIN; #8 đọc tệp trên luồng giao diện (có sẵn); #10 tài nguyên MCP bị giới hạn (có sẵn) |
| E7 | #1 xác nhận nhắc hẹn sau khi thật sự vẽ (như ghi chú cá nhân); #2 chạy thử không tăng offset; #3 chạy thử không ghi DB hay cache; #4 tệp gửi lỗi thì không tính là đã giao; #5 ghi từng tin thành công ngay, đọc có kiểm lỗi; #7 nút thoát trên máy không phải Windows; #8 hủy tác vụ đăng nhập trước khi chờ; #9 bỏ cuộc thì không đánh dấu đã xem; #12 | #6 "thêm tài khoản" bỏ qua hàng rào ghi (có sẵn); #10 làm mới đồng bộ trên luồng giao diện (có sẵn) |
| E10 | #1 thế hệ lượt đăng nhập dùng chung cho QR và mật khẩu, chỉ lượt mới nhất được công bố; #2 đặt phiên và thay thế hệ poll trong một đoạn khóa ngắn; #3 poll đầu dùng thế hệ đã chụp; #4 cập nhật test cũ, bỏ chú thích vượt R6; #6 lỗi `get_login_info` thì báo `LoginFailed` | — |
