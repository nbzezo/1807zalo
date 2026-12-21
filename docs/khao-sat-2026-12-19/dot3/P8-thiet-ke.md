# P8 – Thiết kế tách hàm và gom trạng thái theo tài khoản

## 1. Nguyên tắc

- Mỗi bước là "tách phương thức" thuần: thân hàm được chuyển nguyên văn, chỉ đổi thụt lề và phần khung (chữ ký, tham số, struct gom tham số). Không kèm sửa lỗi, không đổi giao diện.
- Sau mỗi bước: build, test. Kiểm cơ học: so tập dòng (bỏ thụt lề) của tệp cũ và mới. Mọi dòng thân hàm phải còn nguyên, chỉ dòng khung được thêm hoặc bớt.
- Phương thức mới nằm cùng tệp với hàm gốc. Như vậy các ratchet đếm theo tệp (R1, R2, R10, R15) không đổi, và vị trí mã dễ đối chiếu khi xem lại.
- Clippy `too_many_arguments` (giới hạn 7) được giữ bằng struct gom tham số, không dùng `allow`.
- Nhánh có `return` thì phải giữ đúng nghĩa. Ví dụ: bốn trang thay màn hình chat trả `bool` để hàm gọi tự `return`.

## 2. Chặng 1 (đã làm): `render_chat_workspace` và `render_settings_modal`

### `render_chat_workspace` → hàm điều phối 64 dòng

```
render_chat_workspace
├─ responsive::workspace_breakpoints(screen_w, sidebar_collapsed, nav_collapsed)   [hàm thuần, có test]
├─ render_left_nav(ctx, pal, WorkspaceFrame)
├─ render_floating_note
├─ render_workspace_page(ctx, pal) -> bool          // true: đã vẽ Công việc/Ghi chú/Danh bạ/Nhật ký, dừng
├─ responsive::conversation_sidebar_widths(...)      [hàm thuần, có test]
├─ render_conversation_sidebar(ctx, pal, WorkspaceFrame, ConversationSidebarWidths)
├─ chat_selection() -> ChatSelection
├─ info_drawer_frame(ctx, screen_w) -> InfoDrawerFrame
├─ preload_group_workspace(&thread_meta, show)
├─ render_info_drawer(ctx, pal, &ChatSelection, InfoDrawerFrame) -> (thành viên mở chat, hồ sơ cần xem)
├─ apply_drawer_member_picks(...)
├─ render_chat_central(ctx, pal, WorkspaceFrame, ChatSelection, overlay_mode)
├─ render_workspace_overlays
├─ render_pending_delete_thread_confirm
└─ render_pending_leave_group_confirm
```

Thứ tự thêm panel của egui được giữ nguyên: trái → danh sách → ngăn phải → giữa.

Struct mới (riêng trong `workspace.rs`):

- `WorkspaceFrame` (Copy): `density`, `is_narrow_w`, `sidebar_is_rail`, `nav_can_expand`, `left_rail_w`, `wide_nav`. Đây là giá trị bố cục, tính một lần mỗi khung.
- `ChatSelection`: `thread_meta`, `selected_is_oa`, `selected_is_hidden_locked`. Ngăn phải mượn (`&`), khung giữa lấy luôn quyền sở hữu, như mã cũ (khung giữa là nơi dùng cuối).
- `InfoDrawerFrame` (Copy): `overlay_mode`, `slide_t`, `show`, `width`.
- `type ThreadMeta` đặt tên cho bộ 6 giá trị vốn chưa có tên.

### `render_settings_modal` → 450 dòng (khung cửa sổ và thanh tab)

- `SettingsActions` (Default) thay cho 23 biến `let mut … = false/None`. Các tab nhận `&mut SettingsActions`.
- 10 tab → `settings_tab_general`, `_account`, `_privacy`, `_sync`, `_data_storage`, `_appearance`, `_notifications`, `_messages`, `_utilities`, `_update`. Mỗi tab chỉ nhận tham số nó dùng (`ctx`, `ui`, `pal`, `inner_w`, `card_w`, `acts`).
- `apply_settings_actions(ctx, acts)`: phần chạy sau cửa sổ, giữ nguyên thứ tự. Hai bước cuối (`if !open` và dọn nháp Khoá ứng dụng) ở lại hàm chính vì đọc `open`.

### Test đặc tả

- `tests/workspace_layout_characterization.rs` (5 ca): so `workspace_breakpoints` và `conversation_sidebar_widths` với bản sao nguyên văn của mã nội tuyến cũ. Quét chiều rộng 0–2400 theo bước 7, thêm các mốc 619.9/620/879.9/880, mọi tổ hợp lựa chọn thu gọn và 4 độ rộng thanh trái.
- Phần còn lại là mã vẽ egui, không kiểm được nếu không dựng `ZaloGuiApp` (kho chưa có cách dựng không cần cửa sổ). Lưới an toàn thay thế là phép so tập dòng nói ở mục 1, cộng phản biện độc lập.

### Tách sâu hơn (chưa làm, đề xuất làm sau chặng 2)

Ba phương thức vẫn lớn: `render_chat_central` 4.271, `render_info_drawer` 2.801, `render_conversation_sidebar` 2.459, `settings_tab_appearance` 870. Điểm cắt tự nhiên:

- `render_chat_central`: thanh tiêu đề (~715 dòng; cần `thread_id`, `thread_name`, `thread_avatar`, `is_group`, `thread_vanish`, ba cờ cloud/hệ thống/tự chat, `cur_friendship`, `header_narrow/compact`), thanh người lạ (~180), thanh cập nhật (~115), thanh tìm trong chat (~170), gợi ý nhắc tên (~70), rồi luồng tin và ô soạn (nhiều biến dùng chung, cần một struct `ComposerFrame`).
- `render_info_drawer`: closure `render_drawer_inner` (2.528 dòng) thành phương thức, kèm một struct dữ liệu ngăn (ảnh, liên kết, tin ghim, trạng thái tắt thông báo…).
- `render_conversation_sidebar`: thanh lọc và tìm, hàng hội thoại.

## 3. Chặng 2 (chờ P2 vào `main`): `handle_events`, `spawn_session_worker`

### `handle_events` (3.447 dòng)

1. Giữ phần đầu (ngân sách, rút, gộp, kiểm lượt) trong `handle_events`.
2. Thân `match` → `fn handle_gui_event(&mut self, ctx, event) -> EventFlow`, với `enum EventFlow { Continue, Break }` thay cho 34 `continue` và 4 `break`. Vòng lặp: `match self.handle_gui_event(ctx, event) { EventFlow::Break => break, EventFlow::Continue => continue }`.
3. Các nhánh lớn → phương thức riêng theo thứ tự kích thước: `on_threads_updated` (515), `on_reaction_events` (234), `on_account_switched` (87)…
4. Nhóm nhánh theo miền (luồng hội thoại, đăng nhập/tài khoản, cuộc gọi, ghi chú…) thành các tệp con khi đã có hàm riêng. Bước này tuỳ chọn.

### `spawn_session_worker` (8.015 dòng)

1. Phần đầu dựng tác vụ nền → `fn spawn_background_tasks(&WorkerCtx)`.
2. `struct WorkerCtx { session, gui_tx, egui_ctx, map_http_client, map_tile_sem, archived_*_tx, … }` gom các `Arc` mà các nhánh clone.
3. Vòng lệnh: phần chuẩn hoá và chặn lệnh cũ → `fn admit_command(cmd) -> Option<WorkerCmd>`. `match cmd` → `async fn handle_worker_cmd(&WorkerCtx, cmd) -> CmdFlow` (thay 16 `continue`).
4. Các nhánh lớn (`LoadGroupHistory` 964, `RequestQr` 612…) → `async fn` riêng.
5. Không đổi luồng mã hoá hay ký: chỉ di chuyển nguyên văn lời gọi.

## 4. Gom trạng thái theo tài khoản (chặng 2)

Mục tiêu: `reset` là một phép gán cho mỗi nhóm, và test bắt được trường bị quên.

```rust
/// Account-scoped GUI state; each group is reset by assigning its Default.
#[derive(Default)]
pub struct AccountState {
    pub threads: ThreadDataState,       // ResetGroup::ThreadData (28 trường)
    pub profile: AccountProfileState,   // AccountProfile (4)
    pub drafts: DraftsState,            // Drafts (3)
    pub composer: ComposerState,        // Composer (11)
    pub dialogs: OpenDialogsState,      // OpenDialogs (35)
    pub workspace: GroupWorkspaceState, // Workspace (32)
    pub saved: SavedScheduledState,     // SavedAndScheduled (7)
}
```

`reset_account_scoped_state` sau khi gom:

```rust
if clears(why, ResetGroup::Drafts) { self.acct.drafts = Default::default(); }
// ...
if clears(why, ResetGroup::ThreadData) { self.acct.threads = Default::default(); self.clear_chat_view_caches(); }
```

Quy tắc:

- `Default` của từng nhóm phải cho đúng giá trị mà hàm reset hiện gán. Trường có mặc định khác "rỗng" thì viết `impl Default` tay: `script_trigger_draft = DEFAULT_TRIGGER`, `reaction_banner_mark = (String::new(), Default::default())`, `hidden_pin_search_cache = (String::new(), false)`, `script_tab = 0`.
- `ZaloGuiApp::new` dựng các nhóm bằng `Default`, trừ ngoại lệ có chủ đích: `selected_thread_index` lúc mở máy lấy theo hội thoại đã lưu. Ngoại lệ được gán sau `Default`.
- Hàm phụ có tác dụng phụ (`clear_toast`, `clear_feed_state`, `clear_map_cache_and_viewer`, `clear_pending_texture_uploads`, `close_notes_for_identity_change`, `clear_chat_view_caches`) vẫn được gọi. Chúng giải phóng texture hoặc lưu nháp ghi chú, không chỉ gán giá trị.
- Nhóm MediaCaches và Notes không gom (chỉ là lời gọi hàm phụ).
- Các struct nhóm đặt trong mô-đun `pub` dưới `gui` (ví dụ `gui::account_state`), để test ở `tests/` dựng được mà không cần cửa sổ. Trường dùng kiểu nội bộ của GUI (`SharedLabelsUi`, `MessageSearch`…) cần `pub(crate)`. Nếu vậy, test kiểm qua hàm `pub fn is_default(&self) -> bool` của từng nhóm.

Test (viết trước khi gom, đỏ trước, xanh sau):

- `tests/account_state_reset.rs`: dựng `AccountState`, đổi mọi trường khác mặc định, áp `reset(ResetKind::IdentityChanged)` (hàm thuần trên `AccountState`), khẳng định từng nhóm `is_default()`. Với `LocalDataWiped`: `profile` giữ nguyên. Với `SameAccountRefresh`: không nhóm nào đổi.
- Trước khi gom, test không biên dịch được vì `AccountState` chưa có. Đó là trạng thái "đỏ" (ghi vào `P8-red.txt`).
- Một test nguồn: `reset_account_scoped_state` không còn gán từng trường của các nhóm đã gom. Như vậy trường mới phải vào struct nhóm, và `Default` lo việc reset.

Đổi tên truy cập: `self.threads` → `self.acct.threads.threads`… đụng hàng nghìn chỗ trong `gui.rs`, `workspace.rs`, `modals.rs`, `worker.rs`. Vì thế làm sau khi P2 vào `main`, mỗi nhóm một bước (Drafts → Composer → SavedAndScheduled → AccountProfile → OpenDialogs → Workspace → ThreadData), build và test sau mỗi nhóm.

## 5. Chặng 2 – đã làm (sau khi P2 vào `main` = 344eacb)

### 5.1 Gom trạng thái theo tài khoản: chỉnh thiết kế ở mục 4

Đối chiếu từng trường trước khi gom cho thấy "reset = gán `Default`" **không đúng cho mọi trường**:

| Trường | Reset cũ | Khác `Default` ở đâu | Quyết định |
|---|---|---|---|
| `history_jump` | `.cancel()` | giữ `next_sequence` | ở lại `ZaloGuiApp`, giữ lệnh gọi |
| `pin_tracker` | `.clear()` | giữ `next_seq` | như trên |
| `privacy_flags` | `.clear()` | giữ `next_seq` | như trên |
| `doc_previews`, `doc_preview_blobs`, `doc_preview_thumbs` | `.clear()` | bộ đệm dựng với dung lượng riêng (`new(32, 1 MiB)`…) | như trên |

Bộ đếm thứ tự tăng đơn điệu qua các lần đổi tài khoản, nên một kết quả trễ của lần trước không khớp nhầm yêu cầu mới. Đặt về 0 bằng `Default` sẽ phá điều đó. Ba kiểu khác có `clear()` riêng (`SwitchHold`, `ScriptPanels`, `ReminderAcks`) thì `clear()` đúng bằng `Default`, nên được gom.

Kết quả (`src/gui/account_state.rs`, 7 nhóm, 114 trường):

| Nhóm (`self.acct.…`) | `ResetGroup` | Số trường |
|---|---|---:|
| `thread_data: ThreadDataState` | ThreadData | 26 |
| `profile: AccountProfileState` | AccountProfile | 4 |
| `drafts: DraftsState` | Drafts | 3 |
| `composer: ComposerState` | Composer | 11 |
| `dialogs: OpenDialogsState` | OpenDialogs | 35 |
| `workspace: GroupWorkspaceState` | Workspace | 28 |
| `saved: SavedScheduledState` | SavedAndScheduled | 7 |

- `reset_account_scoped_state` từ 148 dòng còn 41. Mỗi nhóm là một phép gán `self.acct.<nhóm> = account_state::<Nhóm>::default();`, các hàm phụ và 6 lệnh `clear`/`cancel` ở trên giữ nguyên.
- `GroupWorkspaceState` có `impl Default` viết tay: `script_trigger_draft = DEFAULT_TRIGGER` (`"manual"`), đúng giá trị khởi tạo cũ và giá trị reset cũ.
- `ZaloGuiApp::new` dựng `acct` bằng `Default`, rồi gán đè các giá trị lúc mở máy: `threads`, `selected_thread_index`, `friend_ids`, `send2me_id`, `scheduled_items`. Mọi trường khác đã được đối chiếu: giá trị khởi tạo cũ bằng `Default`.
- Các hàm phụ (`clear_toast`, `clear_chat_view_caches`, `clear_feed_state`…) không đọc hay ghi trường nào của nhóm, nên chạy sau phép gán nhóm là tương đương.
- Đổi truy cập `self.X` → `self.acct.<nhóm>.X` bằng script trong `src/gui.rs` và `src/gui/*.rs` (trừ `worker.rs`): khoảng 1.450 chỗ. Trình biên dịch bắt các chỗ còn sót (`0..self.threads`, `app.threads`, một trường cùng tên của `NoteCard`).

### 5.2 `handle_events`

- Thân `match event` → `fn handle_gui_event(&mut self, ctx, event, delivery: ThreadDelivery) -> EventFlow`.
- `enum EventFlow { Next, Stop, Exit }` (`Stop` chỉ có trên Windows): 24 `continue` nhắm vòng rút sự kiện thành `return EventFlow::Next`; 5 `return;` cấp hàm thành `return EventFlow::Exit`, và hàm gọi `return` ngay, bỏ qua bộ đếm khung như cũ; 1 `break` (Windows) thành `return EventFlow::Stop`. Các `break` khác thuộc vòng lặp trong, không đổi. Trình biên dịch Linux (E0268/E0069) chỉ ra mọi chỗ nằm ngoài `cfg(windows)`. Hai chỗ nằm trong `cfg(windows)` được tìm ra nhờ phản biện và kiểm chéo cho đích Windows (xem dưới).
- `ThreadDelivery` gom 5 giá trị đọc từ sự kiện trước khi nó bị tiêu thụ.
- Phản biện tìm ra hai lối thoát nằm trong mã `#[cfg(windows)]`. Mã này không biên dịch trên Linux, nên trình biên dịch Linux không báo. Đã sửa:
  - `SettingsFlushed` (xả cài đặt khi thoát trên Windows) dùng `break`: thêm `EventFlow::Stop` (chỉ có trên Windows), hàm gọi `break`, nên bộ đếm khung vẫn được ghi như cũ.
  - Nhánh cửa sổ thu vào khay trong `apply_reaction_events` dùng `continue`: đổi thành `return;`, tương đương vì lời gọi chiếm trọn nhánh.
  - Từ đây kiểm thêm bằng `cargo check`/`clippy --target x86_64-pc-windows-gnu`.
- Hai nhánh lớn tách riêng: `merge_thread_batch` (514) và `apply_reaction_events` (234).

### 5.3 `spawn_session_worker`

- 23 biến dùng chung gom vào `struct WorkerCtx`, dựng ngay trước vòng lệnh. Trường xếp theo thứ tự ngược với lúc tạo, để thứ tự hủy gần với các biến cục bộ cũ (chỉ xảy ra khi worker dừng).
- Thân `match cmd` → `async fn handle_worker_cmd(cx: &mut WorkerCtx, cmd)`. 21 `continue` nhắm vòng lệnh thành `return` (E0267 chỉ ra từng chỗ). Không có `break` hay `return` nào thoát cả tác vụ worker. Kiểm chéo Windows không thấy lỗi nào ở `worker.rs`.
- Ba biến từng là `let mut` nay là `&mut` qua phép tách cấu trúc: `*x = …` (5 chỗ), `&mut *x` (8 chỗ). Clippy `needless_borrow` bỏ 17 dấu `&` thừa (`&session` → `session`, cùng giá trị).
- `HistoryLoadRequest`, `HistoryLoadInflightEntry` chuyển từ thân hàm ra cấp module. `type HistoryMap<V>` gọn kiểu cho clippy `type_complexity`.
- Hai nhánh lớn tách riêng: `load_group_history` (973) và `request_qr_login` (323).
- Không đổi luồng mã hoá hay ký: lời gọi được chuyển nguyên văn.

### 5.4 Test ghim nguồn

Kho có nhiều test đọc mã nguồn và khớp chuỗi, kể cả khoảng trắng. Sau khi đổi tên và đổi thụt lề, khoảng 50 test cần cập nhật chuỗi mong đợi. Cách làm và cách kiểm:

1. Đổi `self.X` → `self.acct.<nhóm>.X` trong chuỗi mong đợi (cùng phép đổi tên như mã).
2. Giảm thụt lề và đổi `continue;` → `return EventFlow::Next;` / `return;`. Chỉ thay khi bản giảm khớp mã mới **và** bản gốc không có trong tệp nguồn khác. Lần chạy đầu thiếu điều kiện sau và sửa nhầm 2 chuỗi nhắm `worker.rs`. Đã phát hiện khi soát và hoàn lại.
3. Test khẳng định hàm reset "xoá trường X" chuyển thành "gán nhóm chứa X" và "X thuộc struct nhóm đó".
4. Soát lại: với mọi lời gọi `between`/`section`/`arm` trên `gui.rs` và `worker.rs`, so nội dung đoạn cắt ở bản cũ và bản mới (bỏ khoảng trắng, chuẩn hoá đổi tên). Các đoạn khác nhau đều đã xem tay. Một đoạn bị rộng ra (mốc `"match cmd {"` sau cổng `send_origin`) đã được thu lại. Không khẳng định phủ định nhiều dòng nào trở thành vô điều kiện.

### 5.5 Còn có thể tách tiếp

- `handle_gui_event` 2.449 dòng: 174 nhánh, lớn nhất `AccountSwitched` 87.
- `handle_worker_cmd` 5.171 dòng: 96 nhánh, lớn nhất khoảng 300 (`RefreshThreads`), `PollMessages` 265, `FetchStickerImage` 250.
- `spawn_session_worker` 1.630 dòng: phần dựng các tác vụ nền (từng khối `{ … tokio::spawn … }` tách được thành hàm riêng).
- Ba phương thức vẽ của chặng 1 (`render_chat_central` 4.271, `render_info_drawer` 2.801, `render_conversation_sidebar` 2.459).
