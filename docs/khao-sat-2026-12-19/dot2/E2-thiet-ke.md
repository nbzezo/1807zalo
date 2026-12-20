# E2 – Phát hiện socket treo (A4) – thiết kế

Nhánh `fix/ws-stall-detection` từ `main` = dce2c83.

## Hiện trạng (đã đối chiếu mã)
- `socket.rs::run_once` gọi `connect_async(req)` không hạn; nếu TCP/TLS/nâng cấp WS treo thì vòng nối lại đứng vĩnh viễn.
- Sau khi nối, vòng `select!` chỉ thoát khi có lỗi/EOF/Close. Ping gửi mỗi `PING_SECS`=15 s, nhưng không ai kiểm có nhận được gì không: kết nối "nửa sống" (NAT rớt, Wi-Fi đổi) giữ `is_connected()` = true mãi.
- `next_reconnect_backoff` lũy thừa 1→30 s, không có độ lệch ngẫu nhiên.
- `AUTHEN` có `error_code != 0` → `anyhow` chung → vòng nối lại thử mãi với phiên đã chết; worker GUI (`worker.rs` ~3154–3390) khi kênh đóng chỉ ngủ 2 s rồi `spawn` lại.

## Thiết kế
1. **Kiểu thoát có kiểu** (`pub enum SocketExit`): `Closed(String)`, `Transport(String)` (đã lọc như T6), `HandshakeTimeout`, `Stalled { silent_ms }`, `AuthRejected { code }`. `run_once` trả `SocketExit` thay vì `Result<String>`.
2. **Hạn bắt tay 15 s** (`HANDSHAKE_TIMEOUT`): tính từ lúc bắt đầu `connect_async` tới khi nhận khung `AUTHEN`. `connect_async` bọc `tokio::time::timeout_at(deadline)`; phần còn lại là một nhánh `sleep_until(deadline)` trong `select!` chỉ có hiệu lực khi `!authed`.
3. **`last_rx`**: cập nhật ở mọi khung nhận (Binary/Text/Ping/Pong). Sau khi xác thực, im lặng > 45 s (`STALL_TIMEOUT`, = 3 chu kỳ ping; máy chủ trả pong theo `_onPong` ghi trong đầu mô-đun) → gửi Close (có hạn), trả `Stalled`. Nhánh `sleep_until(last_rx + 45s)` trong `select!`.
4. **Hàm thuần** (pub, kiểm từ `tests/`):
   - `link_deadline(authed, handshake_deadline, last_rx) -> (Instant, SocketExit-kind)`: hạn kế tiếp và loại lỗi nếu hạn tới.
   - `jittered_delay(base_secs, unit: f64) -> Duration` = "equal jitter": `base/2 + unit*base/2` (unit∈[0,1), từ `getrandom`; ngoài khoảng thì kẹp). Backoff lũy thừa cũ giữ nguyên, chỉ thời gian ngủ thực có lệch.
   - `classify_auth_rejection(code) -> SocketExit`: dùng `SessionStatus::from_error_code` (cùng bảng `AUTH_ERROR_CODES` = 600, -102 như HTTP). Chỉ `Expired` → `AuthRejected`; mã khác → `Transport` (vẫn nối lại, vì `3002 NOT_FOUND_WORKER` cần xoay endpoint).
   - `after_exit(&SocketExit) -> LoopAction { Reconnect, Stop }`: chỉ `AuthRejected` → `Stop`.
5. **Tách phần chạy kết nối** thành `drive_connection<S: AsyncRead+AsyncWrite+Unpin>(ws: WebSocketStream<S>, ...)` để kiểm bằng `tokio::io::duplex` + `tokio_tungstenite::accept_async` (máy chủ giả trong bộ nhớ, không socket) với đồng hồ `tokio` tạm dừng. Cùng hàm này sẽ được E1 dùng cho luồng qua proxy.
6. **Báo trạng thái liên kết**: `spawn`/`spawn_passive` giữ chữ ký; thêm `spawn_with_status(sess) -> (events_rx, watch::Receiver<LinkStatus>)` với `LinkStatus { Connecting, Online, Reconnecting { attempt }, AuthRejected { code } }`. E3 sẽ dựng `ConnectionState` theo tài khoản từ đây.
7. **Worker GUI**: dùng `spawn_with_status`, chụp `AccountStamp(ws_uin, epoch lúc spawn)`. Khi kênh sự kiện đóng và trạng thái là `AuthRejected`: gọi `session_status()` (HTTP) để xác nhận; `Expired` → đường hết hạn sẵn có (`expire_if_current` + `GuiEvent::SessionExpired { origin }` + `ReloginAfterExpiry`), gom thành một hàm dùng chung với nhánh `RefreshThreads`; `Valid`/`Unreachable` → chờ 30 s rồi mới `spawn` lại (không vòng gấp). Tài khoản nền (`background_accounts::listen`): kênh đóng → ngủ `START_RETRY_SECS` trước khi trả về.
8. Không đổi nội dung khung gửi lên máy chủ (URL, header, ping, pull).

## Kiểm thử (`tests/ws_stall_regressions.rs`, đỏ trước)
- `jittered_delay`: biên dưới/trên, unit ngoài khoảng, base 0.
- `classify_auth_rejection`: 600/-102 → AuthRejected; 3002, 1 → Transport. `after_exit` chỉ dừng với AuthRejected.
- Duplex + đồng hồ dừng: máy chủ không gửi AUTHEN → `HandshakeTimeout` sau đúng 15 s ảo; gửi AUTHEN hợp lệ rồi im → `Stalled` sau 45 s; gửi khung đều mỗi 20 s → không thoát trước 120 s; AUTHEN `error_code 600` → `AuthRejected{600}`; trạng thái watch đi `Connecting → Online`.

## Câu hỏi phản biện
Hạn 45 s có quá ngắn nếu máy chủ không trả pong? Đặt hạn bắt tay gồm cả chờ AUTHEN có đúng không? Xác nhận lại bằng HTTP trước khi hết hạn phiên có thừa không? Có chỗ nào ngoài worker/background/call_probe/sync_probe dùng `spawn` bị ảnh hưởng?

## Bản 2 (sau phản biện Codex, FAIL 3 nặng + 5 vừa; toàn bộ nhận và đưa vào thiết kế)
1. **Ghi có hạn**: mọi `ws.send` trong `drive_connection` đi qua một hàm ghi đua với `tx.closed()` và hạn tuyệt đối hiện hành (`handshake_deadline` khi chưa xác thực, `last_rx + 45 s` khi đã xác thực); hết hạn → `HandshakeTimeout`/`Stalled`. Close cuối có hạn riêng 2 s. Pong trước xác thực cũng có hạn.
2. **Chủ socket hoạt động**: `spawn` (vai Active) giữ chỗ một số chủ (`reserve_active_owner`, dưới khoá `WS_OUTBOUND_TX`); `register_active_connection_for(owner, tx) -> Option<handle>` từ chối nếu đã có chủ mới hơn. `connect` đua với `tx.closed()`. `register_active_connection` cũ giữ cho kiểm thử sẵn có.
3. **Danh tính liên kết** (`LinkIdentity { uin, epoch, poll_gen, sek_hash }`, Debug không in gì nhạy cảm) chụp **cùng lúc dưới khoá phiên** (phiên, `active_stamp()`, `POLL_STATE.current()`). Worker dựng lại socket khi danh tính đổi (kể cả A→B→A); sự kiện dùng `epoch` đã chụp, không đọc lại mỗi lần nhận. Hết hạn: `expire_if_current_gen` kiểm lượt `POLL_STATE` **bên trong** khoá phiên (các nơi gọi cũ giữ nguyên, F-T7-7 vẫn tách riêng).
4. **Xác nhận không chặn**: xác nhận HTTP chạy trong tác vụ riêng; vòng giám sát giữ `Cooldown { identity, until, strikes }`; chỉ chặn dựng lại cho đúng danh tính bị từ chối; danh tính đổi → dựng ngay. Thời gian chờ 30 s × 2^n, trần 5 phút, xoá khi `Online`.
5. **Chính sách theo kết quả HTTP** (hàm thuần `rejection_action`): danh tính đã cũ → bỏ; `Expired` → hết hạn có kiểm lượt; `Valid`/`Unreachable` → chờ theo (4), giữ phiên. Tài khoản nền: không nghe nếu snapshot đã đánh dấu hết hạn (`should_listen`); kênh đóng vì `AuthRejected` → ngủ 5 phút trước khi trả về cho bộ giám sát.
6. 45 s là ngưỡng khởi điểm, chưa có bằng chứng bắt gói về nhịp pong; ghi `log_sync` lý do và tuổi lần nhận cuối (không dữ liệu) để kiểm sau. Khi hạn và dữ liệu cùng sẵn sàng, `select!` chọn ngẫu nhiên: nối lại thừa một lần là chấp nhận được.
7. Phân loại dùng thân AUTHEN đã giải mã; thiếu/sai kiểu `error_code` → `Transport`. Close 3002 → `Closed` → nối lại, xoay endpoint (giữ như cũ, con trỏ hàng đợi giữ qua các lần nối lại trong cùng vòng).
8. TUI dùng `spawn_with_status`; khi kênh đóng vì `AuthRejected` báo `SyncStatus("Máy chủ từ chối phiên đăng nhập, hãy đăng nhập lại")`.
9. `AuthRejected` được ghi vào `watch` **trước** khi thả kênh sự kiện. Vòng ngoài tách thành `run_link_loop(connector, …)` nhận bộ nối tiêm vào để kiểm.
10. Thay đổi thấy được trên dây: thêm khung Close khi treo; thêm một yêu cầu HTTP kiểm phiên sau khi bị từ chối. Không đổi URL/header/ping/pull.

Kiểm thử thêm: ghi bị chặn (duplex nhỏ, máy chủ ngừng đọc) vẫn thoát đúng hạn; chủ cũ không đè chủ mới; kết nối dùng hết 14 s chỉ còn 1 s chờ AUTHEN; khung trước xác thực không kéo dài hạn; vai Active treo → `is_connected()` false; `watch` giữ `AuthRejected` sau khi kênh đóng; Close 3002 → nối lại với endpoint kế tiếp; AUTHEN thiếu/sai mã → `Transport`; `rejection_action`, `should_respawn`, `should_listen`.
