# P8 – Tóm tắt chặng 1

Nhánh `refactor/dot3-p8`, tách từ `main` = ac14394. Chưa commit (chờ chủ dự án đồng ý).

## Phạm vi

- Chặng 1: kiểm kê cả bốn hàm (`P8-kiem-ke.md`); thiết kế cấu trúc con trạng thái theo tài khoản và kế hoạch chặng 2 (`P8-thiet-ke.md`); tách `render_chat_workspace` và `render_settings_modal`.
- Không sửa `src/gui.rs`, `src/gui/worker.rs`, `src/persist_queue.rs` (phiên P2 đang làm).
- Lúc kết thúc chặng 1 (`git fetch origin main`), P2 **chưa** vào `main`. Chặng 2 chưa bắt đầu.

## Độ dài trước / sau

| Hàm | Trước | Sau |
|---|---:|---:|
| `render_chat_workspace` | 10.532 | **64** |
| `render_settings_modal` | 4.173 | **450** |
| `check_events` → `handle_events` | 3 → 3.447 | chưa tách (chặng 2) |
| `spawn_session_worker` | 8.015 | chưa tách (chặng 2) |

Phương thức mới trong `workspace.rs`: `info_drawer_frame` 35, `render_left_nav` 509, `render_workspace_page` 70, `render_conversation_sidebar` 2.459, `chat_selection` 23, `preload_group_workspace` 96, `render_info_drawer` 2.801, `apply_drawer_member_picks` 43, `render_chat_central` 4.271, `render_workspace_overlays` 24, `render_pending_delete_thread_confirm` 110, `render_pending_leave_group_confirm` 108.

Phương thức mới trong `modals.rs`: `settings_tab_general` 411, `_account` 246, `_privacy` 219, `_sync` 219, `_data_storage` 316, `_appearance` 870, `_notifications` 256, `_messages` 432, `_utilities` 283, `_update` 351, `apply_settings_actions` 201.

Còn lớn: `render_chat_central`, `render_info_drawer`, `render_conversation_sidebar`. Điểm cắt đã ghi ở `P8-thiet-ke.md` mục 2.

## Tệp đã đổi

- `src/gui/workspace.rs`: tách phương thức; thêm `WorkspaceFrame`, `ChatSelection`, `InfoDrawerFrame`, `type ThreadMeta`.
- `src/gui/modals.rs`: `SettingsActions`, 10 phương thức tab, `apply_settings_actions`.
- `src/gui/responsive.rs`: hàm thuần `workspace_breakpoints`, `conversation_sidebar_widths` (thay mã nội tuyến).
- `tests/workspace_layout_characterization.rs` (mới, 5 ca).
- `tests/task_editor.rs`: chỗ cắt chuỗi của một test ghim nguồn (`"return;"` → `"return"`).
- Tài liệu: `P8-kiem-ke.md`, `P8-thiet-ke.md`, `P8-tomtat.md`, `P8-test.txt`, `P8-clippy.txt`, `P8-invariants.txt`.

## Kiểm chứng không đổi hành vi

1. So tập dòng (bỏ thụt lề) giữa bản cũ và mới của `workspace.rs` và `modals.rs`. Mọi dòng thân hàm còn nguyên. Dòng bị bỏ chỉ có: 23 dòng khai báo cờ (nay là trường `acts.`), mã bố cục nội tuyến (nay ở `responsive.rs`), 4 dòng `return;` (nay là `return true;`), và một mẫu `= thread_meta` (nay là `= *thread_meta`, cùng kiểu ràng buộc).
2. Test đặc tả so hàm bố cục mới với bản sao nguyên văn của mã cũ, trên toàn dải chiều rộng.
3. Một subagent phản biện độc lập, chỉ nhận diff. Nó kiểm luồng điều khiển (`return`/`break`/`continue`), thứ tự panel egui và tác dụng phụ, giá trị bố cục, mượn và sở hữu, mã mất hay trùng, và test ghim nguồn. Kết luận: không có thay đổi hành vi (tin cậy khoảng 95%). Không có lỗi cần sửa.

## Kết quả kiểm tra

- `check_invariants.py`: đạt, 0 vi phạm.
- `cargo test --locked --no-fail-fast`: 1716 đạt / 0 lỗi / 10 bỏ qua.
- `cargo clippy --all-targets -- -D warnings`: 0 cảnh báo.

## Ghi nhận (không sửa trong P8)

- `reset_account_scoped_state` xoá `script_trigger_draft` rồi gán lại `DEFAULT_TRIGGER`: thừa, vô hại.
- Trường theo tài khoản rải trong khoảng 329 trường của `ZaloGuiApp`. Trường mới mà quên thêm vào hàm reset thì không test nào bắt được. Chặng 2 xử lý việc này bằng cách gom.
- Test "reset đỏ trước, xanh sau" thuộc chặng 2 (cần `AccountState`). Chặng 1 không sửa `gui.rs`, nên chưa viết.
