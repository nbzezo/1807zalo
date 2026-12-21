Việc: P9c – Trang và phím Esc (phần còn lại của U8) cùng các điểm mang sang từ nhánh P9
Nhánh: feat/dot3-p9c (tách từ: main 3a3f6da, sau PR #16). Chưa commit.

## Kiểm kê trên main 3a3f6da

| Mục | Hiện trạng |
|---|---|
| Cờ trang | 5 cờ (`tasks_ui.open`, `notes_ui.open`, `feed_modal_open`, `contacts_view_open`, `nav_cloud_active`), khoảng 117 chỗ dùng. PR #16 suy ra trang bằng `navigation::current_page(PageFlags)` theo thứ tự ưu tiên. Nhiều cờ có thể cùng bật. Một số chỗ đặt `feed_modal_open = true` thẳng nên trang khác vẽ đè lên. |
| Esc | 44 chỗ đọc Esc trên 11 tệp. 18 hộp thoại cửa sổ chính dùng `key_pressed` (không tiêu thụ phím), vẽ theo thứ tự trong `update`, không theo thứ tự mở. Kết quả: một lần Esc có thể đóng nhiều lớp, và đóng cả các xử lý cấp ô nhập phía sau (huỷ sửa tin, xoá tệp đính kèm). |
| Cloud | `cloud_thread_index` tìm theo `send2me_id`, rồi rơi về tên "Cloud của tôi". |
| Còn lại từ nhánh P9 | Thông báo "Hoàn tác" bị bỏ khi 3 lỗi đã ghim. Một số lỗi thật vẫn ở mức Cảnh báo. `on_exit` (Windows) và `queue_switch` không ghi Cài đặt đang chờ. |

## Thiết kế và cài đặt

**A. Một trường `page`**
- `ZaloGuiApp.page: navigation::Page` thay 5 cờ. Đã bỏ `TasksUi.open`, `NotesUi.open`, `PageFlags` và `navigation::current_page`.
- `enter_page(p)`:
  - luôn ghi ghi chú đang mở trước (`flush_personal_note`, cả cửa sổ ghi chú nổi);
  - khi rời Công việc, hỏi `guard_task_editor`;
  - trả `false` và đứng yên nếu một chốt từ chối.
- `nav_open_messages/cloud/feed`, `nav_toggle_contacts` và 4 chỗ mở Nhật ký từ menu hồ sơ hoặc thẻ thành viên đều đi qua `enter_page`. `leave_page(p)` về Tin nhắn nếu đang ở `p`.
- `current_page()` trả `self.page`. Riêng Cloud chỉ tính khi hội thoại đang chọn đúng là Cloud, nếu không thì coi như Tin nhắn, để Ctrl+2 vẫn nhảy về Cloud sau khi mở hội thoại khác bằng đường khác.
- Đóng hộp "thêm tin vào ghi chú" quay về đúng trang trước (`previous_page`).
- Cloud chỉ tìm theo `send2me_id` (`chat::cloud_thread_position`), không theo tên hiển thị.

**B. Ngăn xếp lớp phủ giữ quyền Esc**
- `gui::overlay::{Overlay, OverlayStack}` là logic thuần. `sync(open)` giữ thứ tự mở: lớp đã đóng rời ngăn, lớp mới lên đỉnh. `top()` là lớp nhận Esc.
- `handle_overlay_escape` chạy mỗi khung, trước `handle_navigation_shortcuts`:
  - dựng danh sách đang mở (`open_overlays`), tiêu thụ Esc một lần và đóng lớp đỉnh (`close_overlay`, sao đúng mã đóng cũ);
  - không nhận Esc khi một popup egui đang mở (hộp chọn, menu) hoặc khi đang gõ IME;
  - không nhận Esc khi các cửa sổ tự đọc Esc đang mở: cài khoá ứng dụng, "Có gì mới", cửa sổ cập nhật.
- 21 lớp phủ được quản lý: hai popover hồ sơ/đồng bộ, tra số điện thoại, Cài đặt (Esc xoá chữ tìm trước), PIN hội thoại ẩn, hẹn giờ, xem tài liệu/ảnh/bản đồ/video, xác nhận đăng xuất/xoá hội thoại/rời nhóm, chuyển tiếp, thẻ hồ sơ khi nhắc tên, bảng thông tin dạng phủ, bảng nhãn dán, Ctrl+K, Ctrl+/, Ctrl+J, quản lý nhãn.
  - Bảng thông tin và bảng nhãn dán chỉ tính khi đang ở trang chat.
  - Đã bỏ 21 chỗ đọc Esc riêng (có `handle_label_manager_escape`, cũ là hàm riêng).
- Ctrl+1..6 tắt khi có lớp phủ đang mở (`self.overlays.is_empty()`), thay cho chỉ kiểm Cài đặt.
- Số chỗ đọc `Key::Escape` trong `src`: **44 → 24**. Còn lại:
  - cửa sổ viewport riêng (cuộc gọi, nhắc ghi chú, in ảnh, xem trước thông báo);
  - xử lý cấp ô nhập hoặc trang (huỷ sửa tin, tệp đính kèm, nhắc tên, trình sửa ghi chú/công việc, phím danh sách công việc, menu ngữ cảnh tin);
  - ba cửa sổ tự đọc Esc ở trên, `controls::dialog`, gợi ý nhãn dán theo ngữ cảnh;
  - Esc xoá ô tìm hội thoại;
  - một chỗ của bộ xử lý mới.

  Các chỗ này chạy sau bộ xử lý trung tâm, nên chỉ nhận Esc khi không có lớp phủ nào.

**C. Mang sang từ nhánh P9**
- `ToastQueue::push_urgent`: thông báo "Hoàn tác" không bị bỏ khi 3 lỗi đã ghim (thay lỗi cũ nhất). Mục khẩn được đẩy ra sau cùng trong các mục không phải lỗi.
- 6 lỗi thật chuyển sang `show_error_toast` (ghim, có màu lỗi): thu thoại, 3 đường gửi thoại, "Lỗi: {e}" khi mở trang phát hành, xoá dữ liệu tài khoản.
- `flush_pending_settings()` ở đầu `on_exit` (mọi hệ, có đường khởi động lại sau cập nhật) và trong `queue_switch`.

## Kiểm thử
- Thêm `tests/p9c_page_overlay_regressions.rs` (15 ca):
  - logic thuần: Esc vào lớp mở sau cùng; thứ tự vẽ không quyết định đỉnh; mở cùng khung; trùng lặp; Cloud chỉ theo `send2me_id`; Hoàn tác khi 3 lỗi ghim; lỗi tới sau đẩy mục thường trước mục Hoàn tác;
  - quét nguồn: các hộp thoại đã chuyển không còn đọc Esc; bộ xử lý chạy trước phím tắt; mọi lớp có đường đóng; không còn 5 cờ; chốt khi rời trang; quay về trang trước; lỗi thật; ghi Cài đặt khi thoát hoặc đổi tài khoản; lớp chỉ ở trang chat; cửa sổ tự đọc Esc.
- Sửa test có sẵn, chỉ đổi điểm ghim theo cấu trúc mới:
  - `tests/page_navigation_regressions.rs`: bỏ ca kiểm thứ tự ưu tiên `PageFlags`, vì kiểu này không còn (các trang nay loại trừ nhau); `cloud_thread_index` thành `cloud_thread_position`; `current_page` đọc `self.page`.
  - `tests/task_work.rs`, `tests/task_editor.rs`: chuỗi `self.tasks_ui.open` thành `self.page == Page::Tasks` / `self.page != Page::Tasks`.
  - `tests/settings_search_regressions.rs`: số lời gọi `flush_pending_settings()` từ 4 lên 6 (thêm `on_exit`, `queue_switch`).
  - `tests/note_autosave.rs`: điều hướng phải đi qua `enter_page`, và `enter_page` ghi ghi chú trước khi đổi trang. Cùng chốt cũ, nay ở một chỗ.
- Đỏ trước (`P9c-red.txt`): trên main chỉ thêm test thì lỗi biên dịch, vì chưa có `gui::overlay`, `chat::cloud_thread_position`, `ToastQueue::push_urgent`.

## Kết quả
- check_invariants.py: đạt, 0 vi phạm (`P9c-invariants.txt`).
- cargo test --locked --no-fail-fast: 1809 đạt / 0 lỗi / 11 bỏ qua (206 bộ) (`P9c-test.txt`).
- cargo clippy --all-targets -- -D warnings: 0 cảnh báo trên Linux và trên đích x86_64-pc-windows-gnu (`P9c-clippy.txt`).
- Subagent rà soát độc lập (chỉ nhận diff): tìm ra 2 lỗi thật, đều đã sửa và có test.
  1. Bảng thông tin dạng phủ hoặc bảng nhãn dán còn cờ bật sau khi rời trang chat thì vẫn chiếm Esc và tắt Ctrl+1..6 ở trang khác. Nay chỉ tính khi ở trang chat.
  2. Esc đóng Cài đặt thay cho cửa sổ cài khoá ứng dụng, "Có gì mới" hoặc cập nhật nằm trên nó. Nay bộ xử lý nhường Esc cho các cửa sổ này.

  Rủi ro đã sửa:
  - Ctrl+2 không về Cloud sau khi mở hội thoại khác bằng đường tìm kiếm hoặc thông báo;
  - `nav_open_cloud` hoặc `nav_open_messages` không ghi ghi chú nổi khi đang ở Tin nhắn;
  - một lỗi tới sau đẩy mất thông báo "Hoàn tác".

## Khác với kế hoạch
- Không đưa các cửa sổ viewport riêng và các xử lý Esc cấp ô nhập hoặc trang vào ngăn xếp. Chúng có input riêng, hoặc chỉ có nghĩa khi không có lớp phủ.
- Ba cửa sổ tự đọc Esc (cài khoá, "Có gì mới", cập nhật) giữ cách cũ, chỉ được ưu tiên hơn ngăn xếp. Đưa chúng vào ngăn xếp phải tách trạng thái lưu trong `egui::Context` của cửa sổ cài khoá ra; để lần sau nếu cần.

## Thay đổi hành vi người dùng thấy được
- Esc đóng đúng một lớp: lớp mở sau cùng. Không còn cảnh một lần Esc đóng cả hộp thoại lẫn huỷ chế độ sửa tin hay xoá tệp đính kèm phía sau.
- Các trang loại trừ nhau. Đóng trang Công việc về Tin nhắn, không về trang đã bị che như trước. Mở Nhật ký từ menu hồ sơ khi đang ở Danh bạ, Ghi chú hoặc Công việc nay thực sự mở Nhật ký.
- Ctrl+1..6 chạy qua cùng chốt như bấm thanh điều hướng: ghi chú chưa lưu hoặc trình sửa công việc đang dở chặn việc đổi trang, như khi bấm chuột. Ctrl+1..6 không chạy khi đang có hộp thoại nổi.
- "Cloud của tôi" không còn nhận nhầm một hội thoại khác tên "Cloud của tôi". Nếu đăng nhập không trả về `send2me_id`, mục này không làm gì.
- Lỗi gửi hoặc thu thoại, lỗi xoá dữ liệu tài khoản và lỗi mở trang phát hành nay là thông báo lỗi ghim. Nút "Hoàn tác" không còn bị mất.

## Chưa kiểm được
- Chưa bấm thử giao diện thật: phiên cloud không chạy được GUI.
- Chưa biên dịch chéo macOS được. Không đụng mã `cfg(target_os = "macos")`.

Chờ duyệt để commit: đã duyệt (2026-12-21)
