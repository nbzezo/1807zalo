# E3 – Trạng thái kết nối hiện rõ (U2) – thiết kế

Nhánh `feat/connection-state-banner`, tách chồng lên `fix/ws-stall-detection` (E2) vì cần `LinkStatus`.

## Hiện trạng
- Người dùng chỉ thấy `status_msg` ("Trực tuyến · Đồng bộ thời gian thực") ở thanh trạng thái; chuỗi này bị nhiều nơi ghi đè và không phản ánh socket. Mất mạng thì không có dấu hiệu gì trong khung chat.
- Sau E2, socket công bố `LinkStatus { Connecting, Online, Reconnecting{attempt}, AuthRejected{code} }`; worker GUI giữ `WsLink` theo `LinkIdentity` và có thời gian chờ khi phiên bị từ chối mà HTTP chưa xác nhận.

## Thiết kế
1. Mô-đun thuần `src/connection_state.rs` (pub):
   - `enum ConnectionState { Online, Reconnecting { attempt }, Offline, SessionExpired }`.
   - `enum ConnEvent { Link(LinkStatus), CoolingDown, SessionExpired }`.
   - `fn next_state(cur, ev) -> ConnectionState`: `Connecting` → `Reconnecting{0}`; `Online` → `Online`; `Reconnecting{a}` → `Offline` khi `a >= 3` (≈ 7 s mất liên tục), ngược lại `Reconnecting{a}`; `AuthRejected`/`CoolingDown` → `Offline`; `SessionExpired` dính cho tới `Online`.
   - `fn banner(state, shown_for) -> Option<Banner { text, tone, retry }>`: `Online` → không; trạng thái khác chỉ hiện sau 3 s (không nháy khi nối lại nhanh). Chữ: "Đang kết nối lại…", "Mất kết nối. Tin mới sẽ đến khi có mạng lại." (nút "Thử lại"), "Phiên đăng nhập đã hết hạn" (không nút). `tone` = Warning/Danger, giao diện ánh xạ sang `pal.warning_*` / `pal.danger*`.
2. Worker: vòng giám sát gửi `GuiEvent::ConnectionChanged { origin: AccountStamp, event: ConnEvent }` khi `LinkStatus` của `WsLink` đổi (so với giá trị đã gửi lần trước), và `CoolingDown` khi giữ chờ sau từ chối. `WorkerCmd::ReconnectNow { origin }` (nút "Thử lại"): kiểm `origin`, bỏ thời gian chờ và đánh thức vòng giám sát qua một `Notify` để dựng lại ngay.
3. GUI: trường `connection: Option<(AccountStamp, ConnectionState, Instant)>`; nhận sự kiện qua bộ lọc `result_applies`; vẽ chỉ khi dấu khớp tài khoản hiện hành (chuyển tài khoản tự ẩn, không cần nhóm reset mới). `GuiEvent::SessionExpired` hợp lệ đặt `SessionExpired`. Dải mỏng vẽ ngay trên tiêu đề khung chat trong `render_chat_workspace`, `TextRole::Label`, màu bảng màu, tự ẩn khi `Online`. Không ghi `status_msg`.
4. Không đổi gói tin.

## Kiểm thử (`tests/connection_state_regressions.rs`, đỏ trước)
Bảng chuyển trạng thái đủ các cặp; `SessionExpired` dính; chống nháy 3 s; chữ/nút theo trạng thái; chữ tiếng Việt không rỗng; dò mã: `ConnectionChanged` được lọc bằng `result_applies`, nhánh vẽ dải không gán `status_msg`, nút "Thử lại" gửi `ReconnectNow` có `origin`.

## Câu hỏi phản biện
Ngưỡng 3 lần/3 s hợp lý? Cách đánh thức vòng giám sát có tạo vòng gấp? Có trường hợp nào dải hiện sai tài khoản?

## Bản 2 (sau phản biện Codex: FAIL, 5 nặng + 5 vừa; nhận toàn bộ)
1. **Thử lại thật sự**: `run_link_loop` nhận thêm `retry: &Notify`; nhánh chờ backoff đua với `retry.notified()` → nối ngay một lần, giữ xoay endpoint, con trỏ, backoff đã tích. `spawn_with_control(sess) -> LinkHandle { events, status, retry: Arc<Notify> }`; `Notify` chỉ giữ một lượt nên bấm nhiều lần gộp thành một.
2. **Gắn tài khoản**: nút gửi `WorkerCmd::ReconnectNow { origin }`; worker chuyển qua kênh có hạn (`WS_RETRY_TX`, chứa `AccountStamp`) vào vòng giám sát; khi tiêu thụ kiểm lại: khớp `active_stamp()`, không đang chuyển tài khoản, khớp `uin/epoch` của `WsLink` đang chạy, trạng thái đang `Reconnecting`. Không khớp → bỏ. GUI ẩn nút khi `account_switch_in_flight`.
3. **Không mất ảnh chụp**: thay sự kiện bằng một bảng trạng thái chung (`connection_state::board()`), worker ghi `(AccountStamp, ConnectionSnapshot)` mỗi khi đổi và khi dựng socket mới (ghi đè ảnh cũ khi danh tính đổi); GUI đọc mỗi khung (một khoá ngắn, không I/O) và chỉ vẽ khi dấu khớp tài khoản đang hiển thị (`result_applies`). Sau `AccountSwitched` ảnh của B tự hiện, không cần phát lại.
4. **Hết hạn phiên**: không vẽ trong khung chat (màn đăng nhập đã hiện lý do qua `reset_qr_loading`). Mô hình vẫn có `SessionExpired` (ghi khi xác nhận hết hạn) nhưng `banner()` trả `None`.
5. **Không vượt thời gian chờ xác thực**: khi socket bị từ chối và đang chờ/xác nhận HTTP, trạng thái `CheckingSession`/`Interrupted` **không có nút** "Thử lại"; nút chỉ có khi socket đang ở backoff vận chuyển. Không xoá `Cooldown`.
6. **Ngưỡng theo thời gian**: `outage_since` liên tục qua mọi lần thử, chỉ đặt lại khi `Online` hoặc danh tính đổi. Dải hiện khi mất ≥ 3 s; ≥ 10 s chuyển sang "gián đoạn".
7. **Không nháy, không treo**: thời điểm nằm trong ảnh chụp (mô-đun không phải GUI, không thêm `Instant::now()` trong `src/gui*` — R7 đang 33/33). Vòng giám sát (đã chạy ≤ 1,5 s một vòng) gọi `request_repaint()` khi ảnh còn đang chờ tới ngưỡng hiện.
8. **Chữ** (theo đúng điều quan sát được): "Đang kết nối lại…" (nút Thử lại); "Kết nối thời gian thực bị gián đoạn. Tin nhắn có thể đến chậm." (nút Thử lại nếu đang backoff); "Đang kiểm tra phiên đăng nhập…" (không nút).
9. Không có trường GUI riêng nên không cần nhóm reset; bảng do worker ghi đè khi danh tính đổi và xoá khi đăng xuất (không có `LinkIdentity`).
10. Vòng giám sát chờ đồng thời: sự kiện socket, `status.changed()` (đóng → tắt nhánh, không quay gấp), yêu cầu thử lại, nhịp 1,5 s.
11. Vị trí: trong khung giữa, trước nhánh `thread_meta` (cả hội thoại trống/khoá đều thấy), chữ xuống dòng khi hẹp; `TextRole::Label` cho chữ và nút; màu `warning_bg/fg/border`, mức nặng dùng `pal.soft_tint(pal.danger)` + `pal.danger_text`. `connection_state.rs` không phụ thuộc egui.

Kiểm thử thêm: 2 999/3 000 ms; outage giữ qua 1→2→3; Reconnecting→Interrupted không ẩn; phục hồi trước ngưỡng → không hiện; A→B→A; ảnh của B có trước `AccountSwitched`; thử lại trong backoff → đúng một lần nối ngay; thử lại khi đang kiểm phiên → bỏ; yêu cầu cũ trước khi chuyển → bỏ; `watch` đóng → không quay gấp (dò mã + hàm thuần).

## Bản 2 sau phản biện (lượt sửa sau khi Codex chấm FAIL mã nguồn)
1. **Thanh báo một dòng, cao cố định** (`src/gui/connection_banner.rs`, `BANNER_HEIGHT` = 30 px + lề khung): cấp đúng một hình chữ nhật cao cố định, chữ không xuống dòng mà bị cắt "…" (`Label::truncate`), nút "Thử lại" nhỏ cùng cỡ; không bao giờ đẩy tiêu đề/tin/ô soạn ra khỏi khung. Chữ và nút dùng `TextRole::Label` (bỏ `controls::notice` dùng `Body`). Sửa luôn lỗi clippy `&pal`.
2. **Tự vẽ lại đúng ngưỡng**: `next_change_in(snapshot, now)` cho biết còn bao lâu tới lúc thanh báo tự đổi (hiện ở 3 s, sang "gián đoạn" ở 10 s). Mỗi khung GUI đọc `board().view(...)` (đồng hồ đọc trong `connection_state.rs`, không thêm `Instant::now()` vào `src/gui`) và gọi `request_repaint_after` — kể cả khi chưa hiện, kể cả trong thời gian chờ sau từ chối khi vòng giám sát chỉ ngủ. Bỏ `needs_repaint_now`; vòng giám sát chỉ `request_repaint()` khi ảnh đổi.
3. **Thử lại chỉ rút ngắn lần chờ đang diễn ra**: `socket::ReconnectSignal` (bọc `Notify`, chỉ dùng `notify_waiters`, không lưu lượt). Vòng nối tạo bộ chờ trước khi công bố `Reconnecting{attempt}` và công bố `Connecting` ngay khi bắt đầu lần thử kế tiếp, nên `Reconnecting` nghĩa đúng là "đang chờ backoff". Bấm khi đang bắt tay, khi đang trực tuyến, hay bấm nhiều lần không rút ngắn lần chờ sau.
4. **Mang thế hệ liên kết**: bảng chỉ cho GUI xem ảnh của đúng `(uin, epoch, generation)` sống (`worker::live_link_generation()` = id thế hệ poll). Nút gửi `ReconnectNow { ticket: RetryTicket { origin, generation, attempt } }`; vòng giám sát kiểm lại: tài khoản đang hoạt động, không đang chuyển, socket đang chạy cùng `uin/epoch/generation`, generation đó còn sống, và trạng thái còn đúng `Reconnecting{attempt}` của vé. Socket mới ghi trạng thái đầu (`Connecting`) lên bảng ngay khi dựng.
5. **Kết quả HTTP về muộn không đè**: bảng cấp mã từ chối khi vào `CheckingSession` (`pending_rejection`); `confirm_ws_rejection` nhận mã đó và chỉ ghi qua `resolve_rejection` khi mục trên bảng vẫn là đúng lần từ chối ấy (cùng tài khoản, generation, mã). Sau khi đã nối lại, có lần từ chối mới, liên kết thay thế, chuyển tài khoản hay đăng xuất → bỏ qua.

Kiểm thử hành vi: `tests/ws_retry_regressions.rs` (thời gian tokio tạm dừng, websocket trong bộ nhớ: bấm khi bắt tay, khi trực tuyến, bấm 3 lần, đóng bộ nhận / bị thay chủ khi đang chờ thử lại, phiên bị từ chối); `tests/connection_state_regressions.rs` (ngưỡng vẽ lại, HTTP trả nhanh trong thời gian chờ, cùng UIN đổi generation, vé thử lại, kết quả muộn sau phục hồi/từ chối mới/thay thế/chuyển/đăng xuất, egui không đầu: chiều cao cố định ở cửa sổ cao/thấp/hẹp, hẹn vẽ lại, nút "Thử lại" theo vé và khi đang chuyển tài khoản). Bỏ các test dò mã nguồn cũ.

### Lượt sửa 3 (sau phản biện Codex vòng 2: chặn ở #3)
- **Mỗi lần chờ backoff có mã riêng**: `LinkStatus::Reconnecting { attempt, wait }`, `wait` lấy từ bộ đếm toàn tiến trình, tăng dần, không bao giờ đặt lại (số `attempt` thì đặt lại sau khi đăng nhập được, nên không dùng để nhận diện). Bảng lưu `retry_wait = wait`, `RetryTicket` mang `wait` thay cho `attempt`.
- **Socket tự kiểm mã khi nhận yêu cầu**: `ReconnectSignal::request(wait)` ghi mã được yêu cầu rồi đánh thức; vòng chờ backoff chỉ kết thúc sớm khi mã đó đúng là mã của chính nó, nếu không thì chờ tiếp phần còn lại. Vé cũ từ lần mất kết nối trước (cùng số `attempt` sau khi phục hồi) hay yêu cầu tới muộn khi socket đã sang lần chờ sau đều không rút ngắn lần chờ khác. Vòng giám sát vẫn kiểm trước (tài khoản, generation, mã chờ) như một lớp lọc sớm.
- Kiểm thử mới (thời gian tạm dừng, websocket trong bộ nhớ): vé cũ sau khi phục hồi (cùng `attempt` = 1) không cắt lần chờ mới, vé đúng thì cắt ngay; yêu cầu cho lần chờ đã kết thúc không cắt lần chờ kế tiếp; các test bấm khi bắt tay/khi trực tuyến/bấm nhiều lần dùng vé của lần chờ trước.
