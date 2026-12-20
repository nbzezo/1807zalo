# T1-a — Kiểm dấu giữa các bước của hàm gửi nhiều bước: không làm (lý do)

**Phạm vi đã đọc.** `chat::send_attachment_in_layout` (tải lên từng khúc → `photo_original/send` / `asyncfile/msg`, có thể chờ `file_done` tới 90 s), `send_voice_message` (tải lên → gửi → chờ `file_done`), `send_link_message_with_client_id` (siêu dữ liệu liên kết đã lấy trước khi xếp lệnh, gửi một bước). Worker đã bỏ lệnh lệch dấu ở lúc nhận và sau khi lấy phiên (Đợt 1); mỗi hàm chạy bằng **phiên đã chụp của tài khoản gốc**, gửi vào hội thoại của tài khoản gốc, kết quả mang dấu gốc và giao diện lọc theo dấu.

**Kiểm rẻ thì có** (`SWITCH_IN_PROGRESS` + `active_stamp()` là biến toàn cục, không cần khoá phiên), nhưng **hành vi sau khi dừng giữa chừng tệ hơn**:
1. Dừng sau khi đã tải tệp lên mà chưa gửi: tệp đã nằm trên máy chủ nhưng tin không đi; lỗi trả về mang dấu tài khoản A nên giao diện B lọc bỏ, người dùng không biết tin của mình bị rơi. Quay lại A cũng không thấy tin.
2. Tiếp tục tới cùng: tin đi đúng người gửi (A), đúng hội thoại người dùng đã chọn, khi quay lại A thấy đầy đủ. Không lộ dữ liệu sang B (phần ghi đĩa còn sót đã sửa ở T1-b: thư mục media theo tài khoản gốc).
3. Không hủy yêu cầu đang bay là giới hạn đã chấp nhận; dừng giữa hai bước chính là một dạng hủy nửa chừng.

**Kết luận.** Giữ nguyên: lệnh đã bắt đầu chạy hết bằng phiên gốc. Không thêm mã.

**Ghi nhận phụ (có từ trước, không đổi):** sau khi chuyển tài khoản, socket của A bị đóng (giám sát `zpw_ws`; E2 chỉ làm việc đóng chắc chắn hơn), nên lần gửi tệp/tin thoại của A đang chờ `file_done` sẽ đợi hết 90 s rồi đi tiếp không có `fileUrl`, giống hành vi trước Đợt 2.
