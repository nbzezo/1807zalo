```
Việc: P9b – Trải nghiệm (U3 thông báo, U8 điều hướng – lát nhỏ, U9 Cài đặt, U12 công tắc; U11 để lại)
Nhánh: ux/dot3-p9b (tách từ: main ade2c9a; tua nhanh lên e9e8af0; gộp main 0e5a452 có P8 chặng 2)
```

## Tệp đã đổi

| Tệp | Thay đổi |
|---|---|
| `src/gui/settings_search.rs` (mới, `pub mod`) | Chỉ mục 70 nhãn Cài đặt, `search` (không cần dấu, xếp hạng), `SaveDebouncer` (300 ms, tối đa 1 s, theo đồng hồ egui). |
| `src/gui/a11y_widgets.rs` (mới, `pub mod`) | `describe_switch`: vai trò CheckBox, tên, trạng thái bật/tắt. |
| `src/gui/toast.rs` | `ToastKind::Warning` (8 s); `ToastQueue`/`ToastEntry` (tối đa 3, lỗi ghim, gộp trùng, dừng đếm khi rê chuột). |
| `src/gui/navigation.rs` | `Page`, `PageFlags`, `current_page`, `page_for_digit`, `thread_steps_allowed`, `PAGE_SHORTCUT` (thêm vào bảng Ctrl+/). |
| `src/gui.rs` | Thay 5 trường thông báo bằng `toasts`; `ui_clock_secs`; `push_toast`/`show_toast_kind`/`ToastAction`; trường ô tìm và bộ gộp ghi; gọi `flush_settings_if_due` mỗi khung hình; ghi ngay trước khi ẩn xuống khay. |
| `src/gui/modals.rs` | Vẽ thông báo xếp chồng (`render_toast_card`); ô tìm và danh sách kết quả ở thanh thẻ Cài đặt; neo cuộn; 30 lời gọi `settings.save()` trong `settings_tab_*` → `save_settings_soon`; Esc xoá ô tìm trước khi đóng. |
| `src/gui/workspace.rs` | Ctrl+1..6; bỏ chặn phím ở trang Công việc; `current_page`/`nav_open_page`; Cloud theo `send2me_id`; Ctrl+K từ Công việc/Ghi chú về Tin nhắn; bảng phím tắt giữ phím trên trang Công việc. |
| `src/gui/theme.rs` | `render_toggle_switch(ui, value, label, pal)` gọi `describe_switch`. |
| `src/gui/app_lock_ui.rs` | Truyền nhãn cho 4 công tắc; neo cuộn cho 4 hàng. |
| 24 lời gọi trong `gui.rs`, `modals.rs`, `workspace.rs`, `history_jump.rs`, `personal_notes.rs` | `show_toast(...)` → `show_toast_kind(..., Warning)`, chữ giữ nguyên. |

## Kiểm thử

Đã thêm:
- `tests/settings_search_regressions.rs` (16 ca);
- `tests/toast_queue_regressions.rs` (15 ca);
- `tests/page_navigation_regressions.rs` (6 ca);
- `tests/switch_a11y_regressions.rs` (2 ca; AccessKit không cần cửa sổ).

Sửa test có sẵn (có chủ đích): `tests/task_work.rs`. Dòng ghim `if self.tasks_ui.open { return; }` (phím tắt tắt hẳn ở trang Công việc) đổi thành ghim điều kiện mới `thread_steps_allowed(page)`. Chủ dự án đã chọn cho phím chạy ở trang Công việc (Q4).

## Kết quả

- Đỏ trước: `P9b-red.txt` (API chưa có).
- `check_invariants.py`: 0 vi phạm (`P9b-invariants.txt`). R7 giảm từ 33 xuống 31 `Instant::now()` (trần giữ 33).
- `cargo test --locked`: 1.782 đạt, 0 lỗi, 11 bỏ qua (`P9b-test.txt`). Sau khi gộp main: 1.790 đạt.
- `cargo clippy`: 0 cảnh báo (mốc ban đầu: 0) (`P9b-clippy.txt`).
- Lần chạy đầu có 2 test ghim nguồn đỏ: `account_reset_regressions` và `note_autosave`. Đã sửa mã để giữ mốc: giữ `clear_toast()`, giữ chốt lưu ghi chú ở đầu `nav_toggle_contacts`. Không sửa hai test này.
- Đột biến: 26/26 bị bắt (`P9b-dot-bien.txt`). Lần đầu sót 2 (xếp hạng "bắt đầu bằng", `dismiss` theo id); đã thêm test.

Phản biện độc lập (subagent, chỉ đưa mã). Lỗi thật đã sửa kèm test:
1. Bảng Ctrl+/ trên trang Công việc để lọt Esc, mũi tên và Enter xuống danh sách công việc.
2. Hàng đợi toàn lỗi bỏ một lỗi đang ghim chỉ để hiện một thông báo thường.
3. Thông báo trùng được làm mới vẫn bị bỏ trước vì nằm ở vị trí cũ.
4. `current_page` báo "Cloud" khi đang xem hội thoại khác, làm Ctrl+2 không làm gì.
5. Một số nhãn tìm được nhưng không cuộn tới hàng.

Rủi ro, cũng đã sửa:
- Ctrl+K từ Ghi chú khi lưu ghi chú thất bại để lại lựa chọn treo;
- AltGr+số trên bàn phím châu Âu đổi trang; Ctrl+số chạy sau cửa sổ Cài đặt;
- thay đổi đang chờ ghi khi ẩn xuống khay.

Ghi nhận, không sửa: khi khoá máy có bật "ẩn nội dung", mọi thông báo đều là "Thông báo mới" nên gộp thành một.

## Gộp main (P8 chặng 2, PR #14)

- Xung đột ở `gui.rs`, `workspace.rs` và `dot3-tien-do.md`.
- Giữ logic P9b, đổi sang đường dẫn trường mới (`self.acct.thread_data.threads`, `self.acct.profile.send2me_id`, `self.acct.dialogs.*`).
- Phần thân `handle_events` cũ lấy theo `main`, rồi áp lại một lời gọi chuyển sang mức Cảnh báo. Vẫn đủ 24 lời gọi.
- `tests/page_navigation_regressions.rs`: đổi tên trường trong hai chuỗi ghim nguồn.
- Sau khi gộp:
  - invariants 0 vi phạm;
  - clippy 0 cảnh báo;
  - test 1.790 đạt, 0 lỗi.
- Không chạy lại kiểm thử đột biến: các module thuần (`toast.rs`, `settings_search.rs`, `navigation.rs`, `a11y_widgets.rs`) không đổi khi gộp.

## Kiểm kê, thiết kế, quyết định

`P9b-kiem-ke.md`, `P9b-thiet-ke.md`. Quyết định của chủ dự án (hỏi trong phiên) nằm ở mục 7; các chỉnh sửa sau phản biện ở mục 8.

## Khác với kế hoạch

- U8 chỉ làm lát nhỏ (theo Q4). Chưa có ngăn xếp lớp phủ giữ quyền Esc (44 chỗ, 11 tệp) và chưa thay 5 cờ bằng một trường `page`.
- U11 để lại (Q5). Đổi tần suất thăm dò hay chỉ thăm dò khi ô soạn có tiêu điểm đều có thể làm hỏng việc dán ảnh trên Windows. Phần cần đổi nằm trong `#[cfg(windows)]`, không đo hay kiểm được trên Linux.
- U9: chỉ 30 lời gọi trong `settings_tab_*` được gộp. 49 lời gọi ngoài Cài đặt vẫn ghi ngay.
- U3: 210 lời gọi `show_toast` còn lại vẫn là mức Thông tin, màu đoán theo chữ như cũ.

## Thay đổi người dùng thấy được

- **Thông báo:**
  - tối đa 3 thông báo xếp chồng, cách nhau 8 px;
  - lỗi có "Thử lại" không còn bị đè; đóng một thông báo không đóng thông báo khác;
  - thông báo ⚠️ (24 chỗ) hiện màu cảnh báo, 8 s thay vì 4 s;
  - thông báo trùng chữ không chồng thêm dòng mà được làm mới;
  - khi 3 chỗ đều là lỗi, thông báo thường mới chỉ hiện ở dòng trạng thái.
- **Cài đặt:**
  - ô "Tìm trong Cài đặt…" ở thanh thẻ; kết quả gồm nhãn và tên thẻ; bấm vào thì chuyển thẻ và cuộn tới hàng;
  - không có kết quả: "Không tìm thấy cài đặt phù hợp.";
  - Esc xoá ô tìm trước, Esc lần nữa mới đóng;
  - tệp cài đặt ghi sau 300 ms yên lặng (tối đa 1 s), nên kéo thanh trượt không còn ghi mỗi khung hình.
- **Phím:**
  - Ctrl+1 Tin nhắn, Ctrl+2 Cloud, Ctrl+3 Danh bạ, Ctrl+4 Nhật ký (không làm gì khi tắt Nhật ký), Ctrl+5 Ghi chú, Ctrl+6 Công việc; macOS dùng Cmd;
  - bảng Ctrl+/ có dòng "Ctrl+1 … Ctrl+6";
  - Ctrl+K, Ctrl+/ chạy ở trang Công việc; chọn hội thoại bằng Ctrl+K từ Công việc hoặc Ghi chú thì về trang Tin nhắn.
- **Cloud của tôi:** tìm theo `send2me_id`; chỉ khi không có ID mới tìm theo tên.
- **Trình đọc màn hình:** công tắc được đọc là ô chọn, có tên và trạng thái bật/tắt.

## Chưa kiểm được

- Thao tác thật trên giao diện đã đăng nhập (thông báo xếp chồng, ô tìm Cài đặt, Ctrl+số). Phiên cloud không đăng nhập được Zalo vì máy chủ đăng nhập bị chặn mạng.
- Đã chạy app dưới Xvfb và chụp màn hình đăng nhập (`P9b-dang-nhap-xvfb.png`, chưa đưa vào repo). Màn hình này không có phần thay đổi; Cài đặt chỉ mở được sau khi đăng nhập.
- Trình đọc màn hình thật (NVDA/VoiceOver). Chỉ kiểm cây AccessKit bằng test.
- U11 trên Windows.

Chờ duyệt để commit: có

## Sửa sau CI của PR #16

Job Windows (MSVC) đỏ với `dead_code` ở `flush_pending_settings`. Lý do: cả hai chỗ gọi đều nằm trong khối `#[cfg(not(windows))]`, nên Linux không bắt được.

Đã thêm lệnh ghi ngay vào hai đường ẩn cửa sổ của Windows: thu nhỏ (`WindowsCloseAction::Minimize`) và cất xuống khay (`WindowsCloseAction::Park`). Hành vi nay giống Linux/macOS. Test ghim số chỗ gọi tăng từ 2 lên 4.

Máy này không kiểm chéo được đích Windows, vì `ring` cần MSVC. Kết quả trên Windows chờ CI.

Lần chạy thứ hai của job Windows đỏ ở `settings_tabs_use_the_debounced_save`. Test ghim chuỗi có `\n`, nhưng trên Windows mã nguồn được checkout với CRLF.

Các test ghim nguồn mới nay chuẩn hoá `\r\n` → `\n` khi đọc tệp, giống cách main 36133c2 đã làm. Đã tái hiện trên Linux bằng cách chuyển tạm 5 tệp nguồn sang CRLF: trước khi sửa thì đỏ, sau khi sửa thì cả 4 tệp test xanh.
