# Bàn giao nhóm A/B (Đợt 1, phần còn tồn)

Tài liệu cho phiên làm tiếp: phiên cloud, nhánh này. Nền là `main` sau khi gộp A3.

## Đã xong và đã vào main
- F-T10a-3: kết quả gửi tin đến trong lúc hội thoại đang chờ xoá.
- F-T10b-5: trình soạn script theo hội thoại.
- F-T7-8: thăm dò theo lượt tài khoản, không chờ hết yêu cầu 35 giây cũ.
- Cảnh báo khi thoát lúc `store_jobs` chưa ghi xong.
- **A3 (F-T7-1)**: làm mới chỉ cài con trỏ thăm dò khi con trỏ thật chưa đổi kể từ lúc bắt đầu. Xem `PollState::snapshot_if_idle` và `install_refreshed`, test ở `tests/poll_state_refresh_regressions.rs`.

## Quy trình bắt buộc (giữ nguyên)
- Ba lệnh kiểm tra: `python -B scripts/check_invariants.py`; `cargo clippy --all-targets -- -D warnings` (cần `CMAKE_POLICY_VERSION_MINIMUM=3.5`); `cargo test --locked --no-fail-fast`.
- Codex theo mức rủi ro.
  - Việc chạm cách ly tài khoản, tranh chấp luồng hay xoá dữ liệu: 1 vòng phản biện thiết kế và 1 vòng soát mã.
  - Codex FAIL hai vòng ở cùng một chỗ thì dừng và hỏi chủ dự án.
- Chấm jev trước khi commit; xác suất "commit" phải từ khoảng 0,6 trở lên.
- Không push khi chủ dự án chưa đồng ý.
- Mã nguồn dùng CRLF. Chú thích và log viết tiếng Anh; chuỗi hiện cho người dùng viết tiếng Việt.
- Không thêm `unwrap`/`expect`/`#[allow]`. Không nới hay xoá test.
- Test đặt trong `tests/`, dùng `:memory:`, không gọi mạng.
- Không đụng `vendor/`, `crates/`, `param_cipher.rs`, `sync_v2_crypto.rs`, phần ký/mã hoá của `session.rs`.
- Không mở `session.json` hay `*.db`.

## Thứ tự còn lại
1. **A1** (F-T10a-1, F-T10b-2, F-T10b-4). Thiết kế bản 3 ở `thiet-ke-nhom-a.md`, A1 đã thu hẹp theo chủ dự án ("1+2"): dấu đã xoá chỉ cho messages, message_edits, bridge_files; không trigger trên threads/drafts; hội thoại "đóng" là trạng thái suy ra. Xem mục "Kết quả phản biện bản 3" dưới đây. Viết mã khi phản biện đạt.
2. **A2** (F-T7-2, F-T7-6). Cần một vòng phản biện thiết kế riêng trước khi viết mã. Có sửa thêm `ReloginAfterExpiry` [V6]: `expire_if_current_gen` gọi `end_turn()` và trả stamp mới cho lệnh relogin, còn sự kiện `SessionExpired` giữ origin cũ.
3. **F-T7-5**: làm sau A2. Lỗi này chính là thay phiên cùng UIN, và chỉ có `end_turn()` mới làm stamp đổi trong trường hợp đó.
4. **F-T7-3, F-T7-4**: làm song song được. Dùng `AccountStamp`; mỗi việc có một test ghi rõ "thay phiên cùng UIN chưa chặn được, chờ A2". Khi A2 vào main thì nâng hai việc này lên dùng mã lượt mới. Chuyển A→B→A đã bị chặn sẵn, vì `set_active_uin` tăng epoch mỗi lần UIN đổi.

## Kết quả phản biện bản 3 (Codex, 2026-12-21): FAIL

Đây là vòng đầu sau khi thu hẹp.
- **Đã giải quyết:** V2, V3, V4, V7, C4.
- **Giải quyết một phần:** V1, V5, C2, C3.
- **Còn mở:** V6, để dành cho A2.

Phải sửa thiết kế những chỗ sau trước khi viết mã:
1. **V1 còn sót:** chuỗi xoá hội thoại → tin mới mở lại → xoá lịch sử. Vì `hide_empty = max(cũ, mới)`, cờ vẫn là 1, nên hội thoại bị đóng sai. Sửa: khi xoá lịch sử thì đặt `hide_empty = 0`, không lấy max.
2. **Preview chỉ có tóm tắt làm lộ lại chữ đã xoá:**
   - `SummaryCache` (persist_queue.rs:128/158) và `thread_summary` (chat.rs:2359) giữ preview của lô mà SQLite đã từ chối hết tin.
   - Khi hydrate (store.rs:4229), preview được giữ nguyên nếu DB không có tin.
   - Sửa: kiểm cả `last_message_id`/ts của tóm tắt theo quy tắc dấu, và dựng lại hoặc xoá preview kể cả khi vector tin rỗng.
3. **Khoá tệp cầu khác id tin:** Z→TG đăng ký `tgzalo-<msg_id>` (tg_bridge.rs:1371), nên trigger so trực tiếp `msg_id` sẽ trượt. Sửa: lưu hoặc tra id tin nguồn riêng với khoá ánh xạ của cầu, cả ở bước kiểm trước.
4. **Tin gửi đi đã xoá quay lại bằng id máy chủ:** `out_<client-id>` về sau có id máy chủ khác (outgoing.rs:73). Hàm tra `cli_msg_id` (store.rs:3076) chỉ tìm trong các dòng còn sống. Sửa: lưu cả id phía máy khách của tin đã xoá, và kiểm nó ở cả SQLite lẫn GUI.

Theo quy trình: thiết kế thu hẹp đã FAIL 1 vòng. Nếu vòng tiếp theo vẫn FAIL ở cùng chỗ thì dừng và hỏi chủ dự án.

## F-T7-3: hướng đã chọn, chưa viết mã vào src
GUI (`gui.rs`, khoảng dòng 6700) bỏ các lô sự kiện khi `account_switch_in_flight` bật: StartupThreadsLoaded, SyncThreadsUpdated, ThreadsUpdated, LiveThreadsUpdated, HistoryThreadsLoaded, FriendsLoaded, MuteSnapshotSynced, PinnedSnapshotSynced, MuteEventsReceived. Nếu chuyển thất bại, các lô đó mất, trong khi worker đã ghi `LAST_SENT` (worker.rs, khoảng 6037) nên không gửi lại.

Hướng sửa:
- Trong lúc chuyển, các lô có `(account, epoch) == (user_uin, active_account_epoch) == account_epoch()` được giữ vào `SwitchHold<GuiEvent>`.
- Đầu mỗi vòng lặp sự kiện: nếu `!account_switch_in_flight` và hàng giữ không rỗng thì gọi `release_for(&self.stamp())` và đẩy kết quả vào `replay_events: VecDeque`. Vòng lặp lấy từ `replay_events` trước `event_rx`.
- Như vậy một bất biến phủ mọi đường kết thúc chuyển: thành công thì UIN đổi, hàng giữ bị bỏ; thất bại mà vẫn ở tài khoản cũ thì phát lại; đăng xuất thì bỏ.
- Test cần có: module thuần; quét mã để chắc thứ tự lấy sự kiện; ca thay phiên cùng UIN đánh dấu "chưa chặn".

Bản nháp module `src/switch_hold.rs` (chưa đăng ký trong lib.rs):

```rust
//! Events of the shown account that arrive while an account switch is in flight.
//!
//! The GUI used to drop them. When the switch then failed and the GUI stayed on the same account,
//! those batches were lost for good (the worker had already recorded them as delivered). They are
//! now held and released when the switch ends: replayed when the GUI still shows the same account
//! turn they were held for, discarded otherwise.

use std::collections::VecDeque;

use crate::account_manager::AccountStamp;

/// Most events held for one switch; older ones are dropped first.
pub const CAPACITY: usize = 512;

/// Events held for one account turn while a switch is in flight.
#[derive(Debug)]
pub struct SwitchHold<T> {
    turn: Option<AccountStamp>,
    items: VecDeque<T>,
    dropped: usize,
}

impl<T> Default for SwitchHold<T> {
    fn default() -> Self {
        Self { turn: None, items: VecDeque::new(), dropped: 0 }
    }
}

impl<T> SwitchHold<T> {
    /// Hold `item` for `turn`. Items held for another turn are discarded first.
    pub fn hold(&mut self, turn: AccountStamp, item: T) {
        if self.turn.as_ref() != Some(&turn) {
            self.items.clear();
            self.dropped = 0;
            self.turn = Some(turn);
        }
        if self.items.len() >= CAPACITY {
            self.items.pop_front();
            self.dropped += 1;
        }
        self.items.push_back(item);
    }

    /// End the hold. Returns the held items, oldest first, when `shown` is the turn they were held
    /// for; otherwise discards them and returns nothing.
    pub fn release_for(&mut self, shown: &AccountStamp) -> Vec<T> {
        let turn = self.turn.take();
        self.dropped = 0;
        let items: Vec<T> = std::mem::take(&mut self.items).into();
        if turn.as_ref() == Some(shown) && !shown.uin.is_empty() {
            items
        } else {
            Vec::new()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// How many items the capacity pushed out since the hold started.
    pub fn dropped(&self) -> usize {
        self.dropped
    }
}
```

## F-T7-4: đã đọc mã, chưa sửa
`FILE_DONE_REGISTRY` (chat.rs, khoảng 2947) khoá theo `fileId`. Có hai nguồn gọi `dispatch_file_done_controls`: WebSocket (worker.rs, khoảng 3761) và `RawControlPoll::apply` (call.rs, khoảng 1202).

Hướng sửa:
- Khoá theo `(AccountStamp, fileId)`.
- `wait_for_file_done` lấy stamp từ uin của phiên gửi cộng `account_epoch()`, và chỉ đăng ký khi uin đó là tài khoản đang hoạt động.
- Mỗi nơi gọi dispatch truyền stamp của nguồn (chủ socket / `poll_stamp`).
- Mỗi lần đăng ký hoặc dispatch thì dọn các mục `early`/`waiters` của lượt khác.

## Lưu ý đã thu thập
- Test `generation_cell_regressions::poll_states_are_generation_cells_replaced_by_one_helper` cấm chữ `try_lock` trong worker.rs. Vì vậy A3 đặt bước chụp trong `chat.rs`.
- `expire_if_current_gen(&session_clone, &origin, &gen)` có test đếm số lời gọi (account_bound_commands_regressions, expire_generation_regressions). Nếu dời hay bỏ nhánh này thì phải giữ phép kiểm lượt.
- `Session::send` có `RetryScope`, so với `active_stamp()`. Khi `end_turn()` tăng epoch, lần gửi lại của phiên cũ bị bỏ; đúng ý đồ.
- Hai test đo thời gian trong `tests/location_map_integration.rs` bị bỏ qua theo mặc định.
