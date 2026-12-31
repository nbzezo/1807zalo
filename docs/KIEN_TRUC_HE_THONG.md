# Kiến trúc hệ thống 1807zalo

Tài liệu mô tả cách phân tách luồng xử lý, giao diện `src/gpui_ui/`, lõi `src/app_core/` và `src/ui_core/`, cơ chế lưu trữ 3 tầng và các cổng chất lượng tự động của `1807zalo`.

---

## 1. Sơ đồ tổng thể

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│                              TẦNG GIAO DIỆN (UI)                             │
│                                                                              │
│  ┌────────────────────────────────────┐  ┌────────────────────────────────┐  │
│  │ Cửa sổ (src/gpui_ui/)              │  │ TUI (src/tui.rs)               │  │
│  │ • GPUI + gpui-component            │  │ • ratatui / crossterm          │  │
│  │ • App Lock PIN4 + Tray Win/Linux   │  │ • LLM Agent Loop (agent/llm)   │  │
│  └──────────────────┬─────────────────┘  └───────────────┬────────────────┘  │
└─────────────────────┼────────────────────────────────────┼───────────────────┘
                      │ WorkerCmd (mpsc)                   │
                      ▼                                    ▼
┌──────────────────────────────────────────────────────────────────────────────┐
│        LUỒNG NỀN DUY NHẤT (SHARED TOKIO RUNTIME, src/app_core/worker.rs)     │
│                                                                              │
│  • WebSocket (`zpw_ws` + pre-auth buffer) & HTTP Poller (`get_last_msgs`)    │
│  • Dual History Sync: Pure-Rust iOS V2 (sync_v2_crypto) ⇄ Android V1 fallback│
│  • CallBridge (`src/call.rs`): VoIP ZRTP + RTP/RTCP H.264/Opus               │
│  • Automation: Local REST/MCP (`api_mcp`), Rhai (`thread_script`), Telegram  │
└─────────────────────┬────────────────────────────────────┬───────────────────┘
                      │                                    │
                      ▼                                    ▼
┌──────────────────────────────────────┐  ┌────────────────────────────────────┐
│     LƯU TRỮ & QUẢN LÝ BỘ NHỚ 3 TẦNG   │  │      MẬT MÃ, KHÓA & ĐA NỀN TẢNG    │
│                                      │  │                                    │
│ • accounts/<uin>_threads.json (tóm)  │  │ • session_vault + ParamCipher v2   │
│ • accounts/<uin>_history.db (WAL v8) │  │ • mem_compact.rs + App Lock PIN4   │
│ • StorageManager (root/media/cache)  │  │ • single_instance + os_notify      │
└──────────────────────────────────────┘  └────────────────────────────────────┘
```

---

## 2. Tổ chức mã giao diện

### Cửa sổ (`src/gpui_ui/`)

Phần vẽ, dùng [GPUI](https://crates.io/crates/gpui) và `gpui-component`, nằm sau tính năng build `ui-gpui` (mặc định bật). `cargo build --no-default-features` cho bản chỉ có TUI, MCP, agent và API.

- `launch.rs`, `shell.rs`: Mở cửa sổ chính; view gốc giữ cài đặt và luồng sự kiện. Các lớp nổi xếp theo `ui_core::overlay`, Esc đóng lớp mở sau cùng.
- `shortcuts.rs`, `shortcut_sheet.rs`, `toasts.rs`: Mọi phím tắt của cả cửa sổ, bảng phím tắt (Ctrl+/) và chồng thông báo ở góc.
- `main_window.rs`, `x11.rs`, `win32.rs`, `appkit.rs`: Đóng xuống khay, hiện lại khi bấm khay hoặc mở ứng dụng lần nữa, thoát hẳn (Ctrl+Q). Trên Windows, mọi lời gọi khay nằm ngoài lượt cập nhật của GPUI.
- `title_bar.rs`: Thanh tiêu đề tự vẽ; kích thước và lời gợi ý lấy từ `src/ui_core/title_bar.rs`.
- `bridge.rs`: Đưa `GuiEvent` từ worker vào luồng giao diện, mỗi lượt tối đa 8 ms; các lô tin mới liền nhau của hội thoại đã có trong danh sách được gộp làm một.
- `theme.rs`, `text.rs`, `fonts.rs`: Bảng màu, độ phóng, bóng đổ, cỡ chữ, icon, emoji màu và phông người dùng chọn. Chỉ `theme.rs` được viết màu và chỉ `text.rs` được viết cỡ chữ (`R13`, `R14`).
- `scrolling.rs`, `pictures.rs`, `files.rs`: Cuộn và thanh cuộn, ảnh đã tải, hộp chọn tệp.
- `components/`: Nút, ô nhập, menu, hộp thoại, toast, thẻ bình chọn và các phần dùng chung khác. Màn hình dùng các phần này thay vì gọi thẳng `gpui-component`.
- `views/`: Mỗi màn hình một hoặc vài tệp:
  - `workspace.rs` (khung ba cột của tài khoản đang mở) với `nav.rs`, `inbox.rs`, `thread_row.rs`; `incoming.rs` nhận kết quả từ worker.
  - `chat.rs` và `message_*.rs` (khung chat, bong bóng, ảnh, thẻ), `composer*.rs` (ô soạn tin), `sticker*.rs`.
  - `chat_tools.rs` mở các cửa sổ gửi yêu cầu riêng lên Zalo và trả lời cho đúng cửa sổ: `poll_dialog.rs`, `contact_dialog.rs`, `shared_reminder_dialog.rs`, `bank_dialog.rs`, `own_profile.rs`, `own_code.rs`; phần chung của chúng ở `form_parts.rs`, thẻ trong khung chat ở `shared_cards.rs`.
  - `notes_*.rs`, `note_*.rs`, `tasks_*.rs` (ghi chú, công việc); `file_chooser.rs` chọn tệp trong lịch sử cho cả hai.
  - `settings*.rs`, `contacts.rs`, `feed.rs`, `cloud_library.rs`, `login.rs`, `lock.rs`.
  - Cửa sổ riêng: `call_window.rs`, `corner_popup.rs`, `note_stickies.rs`, `print_window.rs`.

Test cửa sổ ở `tests/gpui_*.rs` chạy không cần màn hình: `cargo test --features gpui-tests --test gpui_workspace`.

### Lõi dùng chung (`src/app_core/`)

Không nhắc tới thư viện giao diện nào ([ADR 0005](adr/0005-gpui-frontend.md)), nên TUI, MCP và API dùng được mà không cần cửa sổ, và test chạy không cần màn hình. Ràng buộc này do luật `R3` và `tests/ui_waker_regressions.rs` kiểm tra.

- `windows_tray.rs`: Icon & menu khay hệ thống thuần Win32 (`windows-sys`), khôi phục `WINDOWPLACEMENT` khi ẩn/hiện cửa sổ.
- `tray.rs`: Tích hợp khay hệ thống Linux qua giao thức D-Bus StatusNotifierItem (`ksni`).
- `exit.rs`: Chờ ghi xong dữ liệu sau khi cửa sổ đóng và báo người dùng nếu có phần chưa kịp lưu.
- `worker.rs`: Định nghĩa `WorkerCmd`, luồng nền Tokio thống nhất (`spawn_list_worker` cho cửa sổ, nhận danh sách đã lưu theo cách riêng và tự theo đồng hồ khoá), ghi `app_settings.json` bất đồng bộ trên Windows và tải trước sticker/thumbnail.
- `events.rs`: `GuiEvent` (kết quả gửi về giao diện) và `GuiTx` (kênh gửi, tự đánh thức giao diện qua `UiWaker` trong `waker.rs`).
- `model/`: Trạng thái và cách xử lý của từng màn hình, không có phần vẽ. Ví dụ: `login.rs` (mã QR, mật khẩu), `lock.rs` (khoá ứng dụng: khi nào khoá, thử mật mã), `threads.rs` (hội thoại của tài khoản đang mở và phần đã đọc), `inbox.rs` (danh sách hội thoại: lọc, sắp xếp, tìm, thư mục, hộp người lạ), `stored_list.rs` (danh sách đã lưu trên máy, đọc ở luồng nền), `thread_actions.rs` (ghim, tắt thông báo, ẩn hội thoại), `composer.rs` (ô soạn tin: chữ, trả lời, sửa tin, nhắc tên, tệp chờ gửi và bản nháp của từng hội thoại), `sending.rs` (tin đang gửi: hiện ngay, xác nhận, báo lỗi, gửi lại), `phone_sync.rs` (tiến độ và câu báo kết quả đồng bộ từ điện thoại), `notes.rs` và `tasks.rs` (ghi chú, công việc), `calls.rs` (cuộc gọi).
- `settings.rs`: Cài đặt của người dùng trong `app_settings.json`, theo từng tài khoản khi cần (khoá API của AI được mã hoá trên Windows, `auth::stored_key`), và bảng màu sau khi áp màu tuỳ chọn.
- `desktop.rs`: Mở liên kết, hộp thoại chọn thư mục, đọc ảnh từ clipboard (`CF_DIB`, `NSImage` + `Cmd+V` trên macOS `#273`).
- `attachments.rs`: Hộp thoại chọn nhiều tệp, danh sách tệp trong clipboard và ảnh xem trước của tệp chờ gửi.
- Ngoài `app_core/`, `src/zalo_tools.rs` là chỗ gửi duy nhất của các việc đó (`WorkerCmd::Tool` → `GuiEvent::ToolDone`), còn nội dung yêu cầu và cách đọc trả lời nằm ở module thuần của từng việc: `poll.rs`, `shared_reminder.rs`, `bank_card.rs`, `own_profile.rs`, `linked_devices.rs`, `friend_suggestions.rs`. Yêu cầu tạo mới chỉ gửi tới một máy chủ và không tự gửi lại.
- `drive_files.rs`: Tải tệp chat lên Google Drive ở nền và lấy tệp về.
- `textures.rs`: Khoá cache của ảnh và cạnh ảnh lớn nhất mà giao diện hiển thị được.
- `cloud_items.rs`, `feed_lifecycle.rs`: Mục của Kho, quyền áp kết quả Nhật ký theo tài khoản.
- `sticker_packs.rs`, `ami_stickers.rs`: Bộ nhãn dán đi kèm, bộ tự thêm từ `custom_stickers.json`, nhãn nào hợp với chữ đang gõ.

### Quy tắc giao diện dùng chung (`src/ui_core/`)

Cùng ràng buộc với `src/app_core/`: màu, cỡ chữ, câu chữ và quy tắc của từng màn hình, không có phần vẽ.

- `tokens.rs`, `palette.rs`: Màu gốc, và bảng màu sau khi áp `theme.json` cùng màu tuỳ chọn. Giao diện đổi sang kiểu màu của mình bằng `ThemePalette::convert`.
- `type_scale.rs`, `appearance.rs`: Thang cỡ chữ, lựa chọn phông và mật độ hội thoại.
- `navigation.rs`, `overlay.rs`, `focus.rs`, `a11y.rs`: Chuyển trang và phím tắt, thứ tự đóng của các lớp phủ, vòng focus, nhãn cho trình đọc màn hình.
- `toast.rs`, `popup_state.rs`, `settings_search.rs`: Thông báo trong ứng dụng, popup tin mới, tìm trong Cài đặt.
- `login.rs`, `passcode.rs`: Bố cục và câu chữ màn hình đăng nhập; quy tắc nhập mật mã, gợi ý và báo lỗi.
- `scroll_motion.rs`: Phân biệt touchpad với con lăn, tốc độ và độ mượt khi cuộn; `src/gpui_ui/scrolling.rs` nối vào sự kiện của cửa sổ.
- `task_board.rs`, `task_quick_add.rs`, `date_pick.rs`, `note_board.rs`: Bảng công việc, thêm nhanh, ngày giờ, phân trang ghi chú.
- `workspace_layout.rs`: Chiều rộng ba cột, khi nào thu gọn, tab lọc nào còn chỗ.
- `mention_draft.rs`, `thread_visibility.rs`, `thread_row.rs`: Nhắc tên trong ô soạn, hội thoại được hiện ở danh sách, chữ trên từng dòng.
- `composer_bar.rs`, `sticker_panel.rs`: Bố cục hàng công cụ và mọi câu chữ của ô soạn tin; kích thước, câu chữ và emoji của bảng nhãn dán.
- `control_metrics.rs`, `lucide.rs`, `avatar.rs`, `bubble.rs`, `count_pill.rs`, `poll_card.rs`: Kích thước nút và ô, mã icon, màu và chữ của ảnh đại diện, góc bong bóng, ô đếm tin, trạng thái và câu chữ thẻ bình chọn.

---

## 3. Cơ chế đồng bộ, Bộ nhớ & Tích hợp hệ thống

### 3.1. Tách biệt luồng UI và Shared Tokio Runtime
- Luồng giao diện (UI thread) không bao giờ gọi trực tiếp hàm mạng chặn hoặc `std::thread::sleep`. Mọi lệnh được gửi qua `tokio::sync::mpsc::unbounded_channel` (`WorkerCmd`).
- Chế độ GUI sử dụng một Tokio runtime dùng chung (giảm số thread nền), xử lý WebSocket `zpw_ws` (kèm bộ đệm gói trước khi `authed`), HTTP fallback, Dual Sync và giải mã ảnh nền. Kết quả trả về qua `GuiTx` tự động đánh thức giao diện qua `UiWaker` (`src/app_core/`).
- **Ghi và đọc SQLite ngoài luồng giao diện:**
  - `src/store_jobs.rs` là một luồng ghi tuần tự (`store-jobs`). Việc gửi qua `submit` hoặc `submit_with_reply` chạy theo thứ tự gửi; phản hồi về giao diện cũng theo thứ tự đó.
  - `src/store_reads.rs` gom các lần đọc chỉ để hiển thị (tin hẹn giờ, Đã lưu, mục tới hạn, số mục mỗi nhãn). Kết quả mang `AccountStamp` lúc gửi việc và chỉ được áp khi còn đúng lượt tài khoản.
  - Luật `R15` đếm các chỗ còn mở SQLite trên luồng giao diện, theo ngữ cảnh gọi chứ không theo tên tệp, và chỉ cho phép giảm.
- **Ngân sách sự kiện mỗi khung:**
  - `src/event_budget.rs` giới hạn vòng xử lý `GuiEvent` ở 8 ms mỗi khung. Phần còn lại để sang khung sau (`events_deferred`).
  - Các lô `LiveThreadsUpdated` liên tiếp chỉ được gộp khi mọi hội thoại trong lô đã có trong danh sách (`events_coalesced`). Không tin nào bị bỏ.
- **Gọi API:**
  - `src/api_call.rs` cùng `Session::call_get` và `Session::call_post` dựng yêu cầu mã hoá và mở phong bì phản hồi ở một chỗ.
  - Lỗi có kiểu `ApiError`: `NotLoggedIn`, `Transport`, `Decrypt`, `Rejected`, `Api`. Giải mã thất bại là lỗi.
  - Nhóm hồ sơ mạng xã hội trong `feed.rs` đã chuyển sang cách này; các nhóm khác chuyển dần.

### 3.2. Dual Sync di động (Pure-Rust iOS V2 + Android V1 fallback)
- `src/sync_v2_crypto.rs`, `src/sync_proto.rs` và `src/sync_state.rs` triển khai **Pure-Rust iOS Sync V2** (`#274`: X25519/Curve25519, AES-GCM, bộ giải mã protobuf và state machine thuần Rust).
- `src/history_sync.rs` thử Sync V2 (`cmd 590`) trong 5,5 giây; nếu điện thoại Android không phản hồi sẽ tự dọn phiên (`cmd 591`) và chuyển sang Sync V1 (`pull_mobile_msg` `cmd 12000`).

### 3.3. ResourceLru 128 MB, `mem_compact.rs`, Media Sizing & Vanish Tombstone
- `src/media_resources.rs` quản lý `ResourceLru` ngân sách **128 MB** (`TEXTURE_BUDGET`), giữ ảnh đang hiện trên màn hình, kết hợp giới hạn độ phân giải giải mã ảnh (`128px` avatar, `720px` thường, `2048px` HD) và `Semaphore(4)` cho sticker.
- `src/mem_compact.rs` chủ động thu gọn working set định kỳ và sau các tác vụ tải/xử lý nặng, giữ mức RAM chờ thực tế khoảng **~97 MB Working Set** trên Windows 11.
- `ChatMessage::media_size` được lưu vào SQLite để giữ đúng tỷ lệ ảnh/video trong lúc chờ tải; `apply_vanish_expiry` kết hợp `VANISH_TOMBSTONE_JSON` ngăn phục hồi dữ liệu tin nhắn tự xóa.

### 3.4. Lưu trữ 3 tầng, Cô lập đa tài khoản & Cổng kiểm tra chất lượng
1. **Snapshot JSON (`accounts/<uin>_threads.json`)**: Lưu dạng **summary-only** (chỉ metadata hội thoại, không nhúng mảng `messages`) qua một luồng ghi tuần tự FIFO `persist-threads`, tránh phình RAM/đĩa và loại bỏ race condition khi đổi tài khoản.
2. **SQLite WAL v24 (`accounts/<uin>_history.db`)**: Lược đồ `PRAGMA user_version = 24` gắn khóa chủ sở hữu `owner_uin` trong bảng `storage_meta`, khử trùng bằng `msg_id`/`cli_msg_id` cùng cơ chế tự phục hồi bản ghi trùng hoặc lệch sender.
3. **Bảo mật & cô lập trạng thái**: `src/session_vault.rs` mã hoá tệp phiên khi lưu (Windows DPAPI; macOS/Linux AEAD gắn theo máy/user); luồng UI/worker lọc sự kiện theo cặp `(account, epoch)` và tách `AppSettings` (ghim, nhãn, thư mục tải) theo từng UIN.
4. **Storage Manager (`src/storage_manager.rs`)**: Thống kê dung lượng root / media / cache / system, hỗ trợ dọn dẹp và di chuyển thư mục dữ liệu (`relocate_storage_root`).
5. **Invariants & Testing (`scripts/check_invariants.py`, `tests/`)**:
   - 17 luật tự động `R1`–`R17`. Bảng luật nằm trong `AGENTS.md`; `R15` là ratchet số chỗ mở SQLite trên luồng giao diện.
   - **322 tệp integration tests**, đặt tập trung trong `tests/`.
   - Bài đo hiệu năng (bị bỏ qua theo mặc định) nằm trong `tests/*_baseline.rs`. Công cụ `db_stats` đọc DB ở chế độ chỉ đọc và in số liệu không kèm nội dung.

---

## 4. Mô hình đe doạ (những gì ứng dụng bảo vệ và không bảo vệ)

| Tài sản | Bảo vệ | Không bảo vệ |
|---|---|---|
| Tệp phiên (`session.json`: cookie, `zpw_enk`, IMEI) | Mã hoá khi lưu (`session_vault.rs`: DPAPI trên Windows, AEAD gắn máy/người dùng trên macOS/Linux). Không ghi log, không commit. | Phần mềm độc hại chạy dưới **cùng tài khoản hệ điều hành** vẫn giải mã được (DPAPI và khoá gắn máy chỉ chặn người khác hoặc máy khác). |
| Lịch sử tin nhắn (`accounts/<uin>_history.db`), ảnh, tệp tải về, ghi chú | Tách theo tài khoản (`owner_uin`, lọc sự kiện theo `(account, epoch)`). | **Không mã hoá trên đĩa.** Ai đọc được thư mục dữ liệu là đọc được nội dung. Muốn bảo vệ thì dùng mã hoá ổ đĩa (BitLocker, FileVault, LUKS). |
| Màn hình ứng dụng | **Khoá ứng dụng** (`app_lock.rs`: PBKDF2-HMAC-SHA256, so sánh thời gian hằng) chỉ **che giao diện** khi rời máy. | Khoá ứng dụng không mã hoá dữ liệu và không chặn việc đọc tệp trực tiếp. |
| Hội thoại ẩn | Cần mã PIN để hiện trong giao diện. | Tin của hội thoại ẩn vẫn nằm trong DB như mọi tin khác. |
| API cục bộ (MCP/REST) | Token so sánh thời gian hằng. | Tiến trình nào có token đều gọi được. Giữ token như mật khẩu. |

Hệ quả: Khoá ứng dụng là lớp riêng tư khi rời bàn phím, không phải lớp mã hoá. Máy dùng chung hoặc dễ bị mất cần bật mã hoá ổ đĩa.
