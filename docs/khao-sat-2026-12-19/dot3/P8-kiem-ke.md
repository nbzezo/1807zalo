# P8 – Kiểm kê bốn hàm lớn (chặng 1)

Nhánh `refactor/dot3-p8`, tách từ `main` = ac14394. Số dòng đo bằng khớp ngoặc, tính từ dòng `fn` đến dấu `}` đóng hàm.

## 1. Độ dài trước khi tách

| Hàm | Vị trí (ac14394) | Số dòng | Ghi chú |
|---|---|---:|---|
| `render_chat_workspace` | `src/gui/workspace.rs:301` | 10.532 | Vẽ cả màn hình chat trong một hàm. |
| `render_settings_modal` | `src/gui/modals.rs:2934` | 4.173 | Cửa sổ Cài đặt, 10 tab là 10 nhánh `match`. |
| `check_events` | `src/gui.rs:6920` | 3 | Chỉ gọi `handle_events`. Thân thật là **`handle_events`** (`src/gui.rs:6935`): **3.447 dòng**. |
| `spawn_session_worker` | `src/gui/worker.rs:2846` | 8.015 | Luồng nền tokio và vòng lệnh `WorkerCmd`. |

## 2. Trách nhiệm từng hàm

### `render_chat_workspace` (workspace.rs)

| Vùng | Dòng (cũ) | Số dòng | Trách nhiệm |
|---|---|---:|---|
| Đầu hàm | 301–325 | 25 | Nạp nhãn và lịch sử cục bộ, mật độ, mốc chiều rộng, hoạt ảnh thanh trái. |
| Thanh điều hướng trái | 326–832 | 507 | `SidePanel::left("left_nav")`. |
| Trang thay màn hình chat | 833–900 | 68 | Công việc, Ghi chú, Danh bạ, Nhật ký: vẽ trang cùng các lớp phủ của nó rồi `return`. |
| Danh sách hội thoại | 902–3359 | 2.458 | Tính độ rộng, `SidePanel::left(sidebar_id)`. |
| Siêu dữ liệu hội thoại chọn | 3360–3380 | 21 | `thread_meta`, `selected_is_oa`, `selected_is_hidden_locked`. |
| Trạng thái ngăn thông tin | 3381–3408 | 28 | Kiểu neo hay nổi, hoạt ảnh trượt, độ rộng. |
| Nạp trước dữ liệu nhóm | 3410–3504 | 95 | Ghi chú nhóm, bộ đệm theo dõi (qua luồng nền). |
| Ngăn thông tin | 3505–6292 | 2.788 | Closure `render_drawer_inner` (2.528 dòng) dùng cho cả hai kiểu neo. |
| Hành động chọn thành viên | 6293–6331 | 39 | Mở chat với thành viên, xem hồ sơ. |
| Khung chat giữa | 6332–10592 | 4.261 | Tiêu đề, thanh người lạ, tìm trong chat, luồng tin, ô soạn. |
| Lớp phủ | 10593–10614 | 22 | Popover, hộp thoại, trình xem. |
| Xác nhận xoá / rời nhóm | 10616–10830 | 215 | Hai hộp thoại xác nhận. |

Biến cục bộ dùng chung giữa các vùng (đo bằng quét tên, rồi trình biên dịch xác nhận):

| Vùng | Biến từ phần trước |
|---|---|
| Thanh trái | `is_narrow_w`, `nav_can_expand`, `left_rail_w`, `wide_nav` |
| Danh sách | `density`, `is_narrow_w`, `sidebar_is_rail`, 4 giá trị độ rộng |
| Ngăn thông tin | `thread_meta`, `selected_is_oa`, 4 giá trị trạng thái ngăn; **ghi** `open_chat_member`, `view_profile_member` |
| Khung giữa | `density`, `is_narrow_w`, `thread_meta`, `selected_is_oa`, `selected_is_hidden_locked`, `drawer_overlay_mode` |
| Xác nhận | không có |

### `render_settings_modal` (modals.rs)

| Vùng | Số dòng | Trách nhiệm |
|---|---:|---|
| Đóng / Esc / nền mờ | ~50 | Thoát sớm khi đóng, bấm Esc hoặc bấm ra ngoài. |
| 23 cờ hành động | 23 | `let mut trigger_sync = false;` … ghi trong tab, đọc sau cửa sổ. |
| Khung cửa sổ, thanh tab, tiêu đề | ~350 | `egui::Window`, danh sách tab bên trái, nút đóng. |
| 10 tab | 3.533 | General 403, Account 239, Privacy 211, Sync 212, DataStorage 308, Appearance 863, Notifications 250, Messages 426, Utilities 276, Update 345. |
| Áp dụng hành động | ~200 | Đăng xuất, khoá, đổi tài khoản, proxy, chọn thư mục, xuất mẫu… theo thứ tự cố định. |

Mỗi tab chỉ dùng `ctx`, `ui`, `pal`, `inner_w`, `card_w` và các cờ. Không tab nào có `return`, `break` hay `continue`.

### `handle_events` (gui.rs, thân của `check_events`; chỉ đọc ở chặng 1)

- Phần đầu (~260 dòng): ngân sách khung (P5), rút sự kiện, gộp `LiveThreadsUpdated`, kiểm lượt tài khoản, giữ sự kiện khi đang đổi tài khoản (`switch_held`), chuẩn hoá các biến thể luồng hội thoại.
- `match event` với **174 nhánh**. Lớn nhất: `ThreadsUpdated` 515, `ReactionEventsReceived` 234, `AccountSwitched` 87, `PhoneSyncFinished` 74, `Reacted` 62, `LoginSuccess` 58.
- 34 `continue` và 4 `break` trong các nhánh: tách ra phương thức phải trả về giá trị điều khiển vòng lặp (ví dụ `enum Flow { Next, Stop, Handled }`).
- Phiên P2 đang sửa vùng này (dựng lô ghi, `PersistLedger`), nên chặng 1 không đụng vào.

### `spawn_session_worker` (worker.rs; chỉ đọc ở chặng 1)

- Dòng 2846–4398 (~1.550 dòng): tạo kênh, khởi runtime, dựng các tác vụ nền (FIFO lưu trữ, bản đồ, định kỳ…).
- Vòng `while let Some(cmd) = cmd_rx.recv().await` (4399): chuẩn hoá lệnh, chặn lệnh gửi của tài khoản cũ, rồi `match cmd` với **98 nhánh**. Lớn nhất: `LoadGroupHistory` 964, `RequestQr` 612, `PollMessages` 265, `FetchStickerImage` 250, `SyncPhoneMessages` 188, `SendMessage` 187.
- 16 `continue` trong các nhánh. Các nhánh mượn nhiều `Arc` clone khai báo ở phần đầu: tách cần một `WorkerCtx` gom chúng.

## 3. Trạng thái theo tài khoản và nơi reset

- `ZaloGuiApp` (`src/gui.rs:3162`) có khoảng 329 trường.
- Một điểm reset: `reset_account_scoped_state(ResetKind)` (`src/gui.rs:6677`, 148 dòng), quyết định theo bảng `account_reset::clears`. Đặt lại **120 trường** trực tiếp và gọi 6 hàm phụ: `clear_chat_view_caches`, `clear_feed_state`, `clear_toast`, `clear_map_cache_and_viewer`, `clear_pending_texture_uploads`, `close_notes_for_identity_change`.
- Nơi gọi: `gui.rs:6502` (qua `reset_session_ui_after_logout`), `7362`, `7987`, `8047`, `13094`; `modals.rs:11176`. `reset_session_ui_after_logout` được gọi ở `gui.rs:7996`, `10351`, `13026`.
- Chín nhóm (`ResetGroup`), số trường đặt lại trực tiếp: ThreadData 28 (+ `clear_chat_view_caches`), AccountProfile 4 (+ `clear_feed_state`), Drafts 3, Composer 11, OpenDialogs 35 (+ `clear_toast`), Workspace 32, MediaCaches 0 (2 hàm phụ), SavedAndScheduled 7, Notes 0 (`close_notes_for_identity_change`). Tổng 120.
- Giá trị sau reset khớp giá trị khởi tạo ở các trường đã soi (ví dụ `script_trigger_draft` = `DEFAULT_TRIGGER` = `"manual"`; `selected_thread_index` khởi tạo theo hội thoại lúc mở máy, reset về 0).

Điều đáng ghi (không sửa trong P8):

- `reset_account_scoped_state` gán `script_trigger_draft.clear()` rồi gán lại `DEFAULT_TRIGGER` hai dòng sau: thừa, vô hại.
- Bảng `ResetGroup` liệt kê theo nhóm nhưng trường thì rải trong 329 trường: thêm trường mới mà quên thêm vào hàm reset thì không test nào bắt được. Đây là lý do gom thành cấu trúc con (xem `P8-thiet-ke.md`).
