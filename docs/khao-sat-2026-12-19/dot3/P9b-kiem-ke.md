# P9b – Kiểm kê (U3, U8, U9, U11, U12)

Nhánh `ux/dot3-p9b`, tách từ `origin/main` = ade2c9a (đã có P1, P2, P3, P8 chặng 1). Số dòng tính trên mốc đó.

## U3 – Thông báo nổi (toast)

### Trạng thái hiện có

Chỉ có một ô, gồm năm trường trên `ZaloGuiApp` (`src/gui.rs:3275-3282`):

| Trường | Ý nghĩa |
|---|---|
| `toast_notice: Option<(String, Instant)>` | chữ và lúc hiện |
| `toast_kind: ToastKind` | `Info` / `Success` / `Error` (`src/gui/toast.rs`) |
| `toast_retry: Option<RetryAction>` | nút "Thử lại" |
| `toast_undo: Option<UndoAction>` | nút "Hoàn tác" |
| `toast_reveal_path: Option<String>` | nút "Mở thư mục" |

### Hàm dựng (`src/gui.rs`)

- `show_toast` (13119): ghi đè cả năm trường, kể cả thông báo lỗi đang ghim. Đây là gốc của U3.
- `show_toast_with_undo` (13139), `show_error_toast` (13250), `show_toast_with_reveal` (13277): đều gọi `show_toast` rồi gắn thêm hành động.
- `clear_toast` (13183).
- `lock_now` (6144) xoá chữ và đường dẫn, nhưng không xoá `toast_retry` và `toast_undo`. Chưa gây lỗi vì lần `show_toast` sau ghi đè, nhưng là trạng thái thừa.

### Chỗ vẽ (`src/gui/modals.rs:2183-2508`, trong hàm vẽ lớp phủ)

- Thời gian sống: `toast::toast_lifetime_ms`. Lỗi không tự tắt (đã có từ PR-8). Thông tin: 4 s; chữ dài trên 70 ký tự: 4,8 s; có nút: 6 s.
- Màu và biểu tượng đoán từ chữ: có `⚠`, "thất bại", "không thể", "lỗi" thì tô màu lỗi. Có "chưa đầy đủ" hoặc "chưa được" thì tô màu cảnh báo. Có `⏳`/`📲`/"đang " thì hiện biểu tượng tiến trình.
- Rê chuột lên thì dừng đếm giờ bằng cách lùi mốc (`Instant::now() - 800ms`, dòng 2505).
- Đọc màn hình: `announce_live`, khẩn cấp nếu là lỗi.

### Lời gọi (đếm bằng script, mỗi lời gọi tính một lần dù viết trên nhiều dòng)

| Loại | Số | Ví dụ |
|---|---|---|
| `show_toast`, chữ thường hoặc biến | 210 | `src/gui.rs:4733` |
| `show_toast` có `⚠`/`❌` (lỗi giả làm thông tin, tự tắt sau 4 s) | 16 | `src/gui/modals.rs:1344`, `src/gui.rs:4155` |
| `show_toast` có chữ "lỗi", "thất bại", "không thể", "không lưu/đọc/…" | 8 | `src/gui.rs:7401`, `src/gui/history_jump.rs:102` |
| `show_toast` có `✅` | 7 | `src/gui/modals.rs:2897` |
| `show_error_toast` | 37 | `src/gui.rs:4890` |
| `show_toast_with_reveal` | 3 | `src/gui.rs:6519` |
| `show_toast_with_undo` | 3 | `src/gui/personal_notes.rs:1519` |

Báo cáo gốc ghi 236 và 29. Số mới cao hơn vì từ đó đến nay có thêm tính năng (ghi chú, công việc).

Test có sẵn: `tests/toast_regressions.rs` (thời gian sống, che chữ khi khoá máy).

## U8 – Điều hướng trang và phím Esc

### Cờ trang (5 cờ, không phải 4)

| Cờ | Trang |
|---|---|
| `tasks_ui.open` | Công việc |
| `notes_ui.open` | Ghi chú |
| `feed_modal_open` | Nhật ký |
| `contacts_view_open` | Danh bạ |
| `nav_cloud_active` | Cloud của tôi (chỉ để tô đậm mục) |

"Tin nhắn" là khi không cờ nào bật. Các hàm `nav_open_*` (`src/gui/workspace.rs:13361-13430`) tự tắt các cờ khác. Ngoài ra còn 23 chỗ khác gán `tasks_ui.open` hoặc `notes_ui.open` trực tiếp (`personal_notes.rs`, `personal_tasks.rs`, `personal_task_editor.rs`).

Thứ tự mục trên thanh điều hướng đổi theo cài đặt Nhật ký (`render_source_list_nav`, dòng 13540-13605):
- Nhật ký bật: Tất cả tin nhắn, Cloud của tôi │ Danh bạ, Nhật ký, Ghi chú, Công việc.
- Nhật ký tắt: Tất cả tin nhắn, Cloud của tôi, Ghi chú, Công việc │ Danh bạ.

### "Cloud của tôi" tìm theo tên

- `nav_open_cloud` (13386-13393): `t.name.contains("Cloud của tôi")`. Tên này do `worker.rs:3919` đặt ("Cloud của tôi (Lưu trữ)"). Nếu máy chủ trả tên khác thì nút không làm gì.
- Các chỗ khác cũng so tên: `workspace.rs` (mục Cloud đang chọn: dòng 13520; đếm bạn bè: 13582), `modals.rs` (1394, 7585, 11604, 14740, 16405, 16503).
- Đã có `crate::chat::is_cloud_thread(t, &self.send2me_id)` (dùng ở `modals.rs:1393`) và `thread_visibility::show_in_middle_list`.

### Phím tắt

- `handle_navigation_shortcuts` (`workspace.rs:13703`) xử lý Ctrl+K, Ctrl+/, Alt(+Shift)+↑/↓, Esc xoá ô tìm. Dòng đầu: `if self.tasks_ui.open { return; }`, nên ở trang Công việc mọi phím trên đều không chạy.
- Trang Ghi chú khi đang mở trình soạn cũng bỏ qua.
- Chưa có Ctrl+1..9. Không có chỗ nào dùng `Key::Num*`. Ghi chú dùng Alt+mũi tên; Công việc dùng Ctrl+N, Ctrl+J, Ctrl+D, Ctrl+S.

### Chỗ xử lý Esc: 44 dòng trong 11 tệp

Hai kiểu đọc phím:
- `consume_key` (lấy phím, chỗ sau không thấy nữa): 17 chỗ;
- `key_pressed` (chỉ nhìn, chỗ sau vẫn thấy): 27 chỗ. Một lần Esc có thể đóng nhiều lớp cùng lúc nếu hai lớp đều dùng `key_pressed`.

| Tệp | Hàm (số chỗ) |
|---|---|
| `modals.rs` (18) | `render_profile_popover`, `render_sync_popover`, hai cửa sổ thông báo trên viewport riêng, `render_phone_lookup_modal`, `render_settings_modal`, `render_hidden_pin_modal`, `render_schedule_modal`, `render_call_overlay` (2), `render_doc_viewer_modal`, `render_logout_confirm`, `render_forward_dialog`, `render_mention_profile_sheet`, `render_image_viewer_modal`, `render_image_print_modal`, `render_map_viewer_modal`, `render_video_player_modal` |
| `workspace.rs` (10) | `info_drawer_frame`, `render_chat_central` (4: tìm trong hội thoại, huỷ sửa/nhắc tên, bỏ tệp đính kèm, …), `render_pending_delete_thread_confirm`, `render_pending_leave_group_confirm`, `handle_navigation_shortcuts` (2), `render_shortcut_sheet` |
| `personal_notes.rs` (4) | nhắc ghi chú, nhập, chọn tệp, trình soạn |
| `personal_tasks.rs` (3) | ô thêm nhanh, danh sách, cửa sổ ghi nhanh |
| `stickers.rs` (2), `release_updates.rs` (2) | bảng nhãn dán, ghi chú phát hành |
| `app_lock_ui.rs`, `controls.rs`, `messages.rs`, `personal_task_editor.rs`, `shared_labels.rs` (1 mỗi tệp) | |

Đã có một mảnh của "ngăn xếp lớp phủ": `esc_owned_by_overlay(ctx)` (`workspace.rs:13964`) coi mọi lớp `Middle`/`Foreground` đang hiện là chủ của Esc. Mảnh này chỉ dùng cho việc xoá ô tìm.

## U9 – Cài đặt

### Bố cục sau P8 chặng 1

`render_settings_modal` (`modals.rs:2963`, khoảng 450 dòng) vẽ khung, thanh thẻ bên trái (3 nhóm, 10 thẻ) và gọi `settings_tab_*` (3414-6675).

### Nhãn có thể tìm

Đọc từ các hàm `settings_section_header`, `settings_toggle_row`, `settings_radio_row`, `settings_slider_row` có nhãn là chuỗi cố định: 68 nhãn. Chung 10, Tài khoản 2, Quyền riêng tư 13, Đồng bộ 4, Dữ liệu 2, Giao diện 10, Thông báo 5, Tin nhắn 14, Tiện ích 5, Cập nhật 3. Một số nhãn dựng bằng `format!` hoặc `RichText` riêng (ví dụ "Gợi ý nhắc tên", "Camera"), không đếm ở đây.

### Lần ghi tệp cài đặt

`AppSettings::save` (`gui.rs:2592`) chép toàn bộ cài đặt, chuyển thành JSON (pretty), rồi:
- trên Windows: gửi luồng ghi cài đặt (`worker::save_app_settings`);
- nơi khác: `std::fs::write("app_settings.json")` ngay trên luồng giao diện.

79 lời gọi `self.settings.save()`:

| Nơi | Số |
|---|---|
| `settings_tab_*` | 30: Tin nhắn 10, Chung 8, Giao diện 7, Tiện ích 2, Quyền riêng tư 1, Thông báo 1, Cập nhật 1 |
| `apply_settings_actions` | 3 |
| `render_settings_modal` (Esc, đóng) | 2 |
| `handle_events` | 11 |
| ngoài Cài đặt (thanh bên, cuộc gọi, ẩn hội thoại, in ảnh, …) | 33 |

Có 4 thanh trượt (`settings_slider_row`): âm lượng thu âm (3712), tỷ lệ chữ (5146), tốc độ chuyển động (5257), tốc độ cuộn (6377). Lúc kéo, mỗi khung hình đổi giá trị là một lần ghi tệp.

Đóng ứng dụng: `on_exit` (ngoài Windows) và `begin_windows_quit` (Windows) đều gọi `settings.save()` đầy đủ.

## U11 – Thăm dò phím khi giữ Ctrl/Shift

- `is_clipboard_paste_triggered` (`messages.rs:657-697`): trên Windows, mỗi khung hình đọc `GetAsyncKeyState` cho Ctrl, V, Shift, Insert. Khi giữ Ctrl hoặc Shift thì `request_repaint_after(16 ms)`.
- Ba nơi gọi: ô soạn tin (`workspace.rs:9480`), ghi chú (`personal_notes.rs:1720`), tệp công việc (`personal_task_files.rs:329`). Nơi thứ nhất chạy mỗi khung hình khi đang mở hội thoại, **dù ô soạn có tiêu điểm hay không**. Dán ảnh vào hội thoại không cần ô soạn có tiêu điểm.
- Phần quyết định (`ClipboardPasteGate::poll`) đã là logic thuần. Phần thăm dò nằm trong `#[cfg(target_os = "windows")]`, không dịch được trên Linux.

## U12 – Công tắc tự vẽ

- `render_toggle_switch` (`theme.rs:1922`) cấp vùng `Sense::click()` và không khai báo `WidgetInfo`. AccessKit thấy một nút không tên, không có trạng thái bật/tắt.
- 8 nơi gọi:
  - `settings_toggle_row` (`modals.rs:224`), dùng cho 26 hàng;
  - 3 hàng trong `settings_tab_utilities` (6462, 6495, 6528), nhãn vẽ riêng;
  - 4 hàng trong `app_lock_ui.rs` (1217, 1264, 2665, 2713).
- Đã có sẵn test AccessKit không cần cửa sổ: `tests/accesskit_focus.rs` dùng `egui::Context::default()` và `enable_accesskit()`. Cách này đọc được vai trò, tên và trạng thái của nút.

## Ràng buộc kiểm tra liên quan

- R7: `Instant::now()` trong `src/gui*` đang là 33, đúng bằng trần 33. Không được thêm. Hàng đợi thông báo và bộ gộp ghi dùng đồng hồ của egui (`InputState::time`), không dùng `Instant`.
- R6: chú thích `//` có trần. Dùng `///`.
- R13/R14: không viết cứng cỡ chữ hay màu.
