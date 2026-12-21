Việc: P9 – Trải nghiệm (phần đợt này: U4 tìm kiếm, U10 từ ngữ)
Nhánh: claude/confident-allen-fzlh16
Tệp đã đổi:
- src/message_search.rs: `DbHit.msg_id`; `SearchState` (Idle/Pending/Ready/Failed); `MessageSearch::fail`, `state`; `same_message`; `append_db_hits` loại trùng theo (hội thoại, ID tin), chỉ dùng nội dung khi thiếu ID.
- src/gui.rs: `MsgHit` (struct thay tuple, có `msg_id`); `MessageSearchDone.hits` thành `Result`, lỗi đọc SQLite được ghi log và hiện ra thay vì giả làm "không có kết quả".
- src/gui/workspace.rs:
  - kết quả tìm mang ID tin; bấm vào thì mở đúng tin (`open_message`), thiếu ID thì như cũ (mở tìm trong hội thoại);
  - dòng "Đang tìm trong lịch sử tin nhắn…" và "⚠️ Không đọc được lịch sử tin nhắn, kết quả có thể thiếu.";
  - "Không tìm thấy…" chỉ hiện khi SQLite đã trả lời;
  - đổi chữ "Thêm vào folder", "Quản lý Chat Folders", "LLM đọc ảnh/file".
- src/gui/navigation.rs, src/gui/modals.rs: "Info Drawer" → "bảng thông tin"; "Giao thức Feed (Cmd 50001)" → "Dữ liệu kỹ thuật Nhật ký".
Kiểm thử đã thêm:
- tests/message_search_states.rs (4 ca);
- tests/vietnamese_terms_regressions.rs (2 ca).
- tests/message_search.rs chỉ đổi cách gọi theo chữ ký mới (thêm `msg_id` rỗng vào hàm dựng, closure trả bộ ba); **mọi kỳ vọng giữ nguyên**.
Kết quả:
- Đỏ trước: P9-red.txt.
- invariants 0 vi phạm; clippy sạch; cargo test 1600 đạt, 0 lỗi, 10 bỏ qua (P9-*.txt).
- Lần chạy đầu làm đỏ `thread_switch_draft_regressions` (test có sẵn đòi đúng dòng `if let Some((hit_tid, q_str)) = clicked_msg_hit`). Đã sửa mã để giữ dòng đó, không sửa test.
- Đột biến (đều làm test đỏ):
  - bỏ điều kiện "cùng hội thoại" trong `same_message`;
  - bỏ kiểm truy vấn trong `fail`.
Khác với kế hoạch:
- Chỉ làm U4 và U10.
- Hoãn U3 (hàng đợi thông báo), U8 (`enum Page`), U9 (tách Cài đặt) vì đụng các hàm lớn thuộc P8, nên chờ A2 và F-T7-3.
- Hoãn U11 vì mẹo dán ảnh chỉ có trên Windows, không đo hay kiểm được ở đây.
- Hoãn U12 vì cần trình đọc màn hình để kiểm.
- Giữ chữ "Workspace nhóm" vì hai test có sẵn (`group_privacy_toggle_regressions`) dùng nó làm mốc tìm mã. Đổi chữ đó cần sửa test, nên để chủ dự án quyết.
- Không đổi "Lỗi đăng nhập: {err}" vì chưa có bảng phân loại lỗi đăng nhập; nếu tự đoán thì dễ hiện sai lý do.
Thay đổi hành vi người dùng thấy được:
- Hai tin cùng nội dung ở hai hội thoại nay hiện thành hai kết quả.
- Bấm kết quả thì nhảy tới đúng tin.
- Có trạng thái đang tìm và báo lỗi đọc lịch sử.
- Một số nhãn đổi sang tiếng Việt.
Chưa kiểm được: thao tác bấm thật trên giao diện (không chạy được GUI trong phiên cloud).
