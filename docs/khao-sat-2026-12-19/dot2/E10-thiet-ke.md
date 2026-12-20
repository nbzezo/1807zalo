# E10 — Đăng nhập không giữ khóa phiên (nhánh fix/login-without-session-lock)

**Vấn đề.**
- Sau khi quét QR được xác nhận, worker giữ `session.lock()` qua cả loạt lời gọi mạng: `get_login_info`, `sync_profile_me`, `get_friends`, `get_groups`, `get_pinned`, có thể hàng chục giây.
- Đăng nhập bằng mật khẩu giữ khóa từ `login_by_password` trở đi.
- Trong lúc đó mọi lệnh khác cần phiên đều đứng chờ. Nếu tác vụ bị hủy (chuyển tài khoản), phiên dùng chung bị bỏ lại giữa chừng.

**Thiết kế.**
- Lấy bản sao phiên bằng một khóa ngắn, rồi làm mọi việc (kể cả `login_by_password`) trên bản sao.
- Công bố bằng `*session.lock().await = s.clone()` sau khi áp cấu hình, **trước** `set_active_uin`, nên phiên đã sống trước khi tài khoản được kích hoạt.
- Ba lần kiểm `session_matches_activation` về sau đọc phiên dùng chung qua khóa ngắn trong điều kiện `if` (khóa được nhả ngay sau điều kiện), vì bản sao cục bộ luôn "khớp".
- Cookie jar là `Arc` dùng chung, nên cookie do lời gọi mạng đặt vẫn chung như trước.

**Kiểm thử.** `tests/login_lock_regressions.rs`, quét mã cả hai nhánh: không còn guard được giữ, có bản sao, công bố trước khi kích hoạt.

## Bản 2 sau phản biện

- **Thế hệ lượt đăng nhập dùng chung** (`src/login_attempt.rs`): `LoginAttempts` với `begin()` (QR và mật khẩu, gọi ngay trong nhánh lệnh, trước khi spawn), `invalidate()` (chuyển tài khoản, đăng xuất, quên khóa/xóa thông tin đăng nhập qua `abort_pending_login_tasks`, xóa dữ liệu cục bộ). `abort()` không dừng tác vụ ngay, nên thế hệ được tăng trước.
- **Một đoạn khóa duy nhất** (`publish_if_current` + `install_login` trong `worker.rs`): giữ khóa phiên, kiểm tra vé còn hiện hành, đặt phiên, lưu `session.json`, `replace_poll_generation()`, chụp thế hệ poll mới, `set_active_uin`, `reset_archived_chat_version`, tăng epoch đồng bộ tắt tiếng. Lượt bị thay thế không đổi gì. Bỏ lần lưu `session.json` sớm của QR; cả hai nhánh không còn thay thế hệ poll trước khi xác thực xong.
- **Poll đầu dùng thế hệ đã chụp**: `login_still_current` kiểm (dưới khóa phiên) thế hệ poll + dấu tài khoản trước poll đầu và trước mọi lần gửi kết quả (bạn bè, ghim, danh sách hội thoại, đồng bộ điện thoại). Đồng bộ tắt tiếng và lưu trữ hội thoại nhận thêm tham số `gen` để bỏ kết quả khi thế hệ đã bị thay (các nơi gọi khác truyền `None`, giữ nguyên hành vi).
- **Mật khẩu đúng nhưng `getLoginInfo` lỗi/thiếu `data`**: gửi `LoginFailed` với câu tiếng Việt cố định và repaint (lượt đã bị thay thế thì im lặng); phiên và thế hệ hiện có không đổi.
- **Test**: `tests/login_attempt_regressions.rs` (hành vi: lượt mới thắng, chuyển tài khoản vô hiệu, đăng nhập lại cùng UIN, cài đặt chạy dưới khóa, khóa rảnh khi đang xác thực, thế hệ poll cũ bị loại); cập nhật `tests/login_lock_regressions.rs` và neo trong `tests/generation_cell_regressions.rs` (kiểm đoạn cài đặt thay vì cú pháp guard cũ). Bỏ hai chú thích `//` để R6 qua.
- **Sau phản biện vòng 2**:
  - `install_login` giờ làm luôn trong đoạn khóa: reset đồng bộ lịch sử, `KNOWN_THREADS`/`VANISH_THREADS`, lưu snapshot tài khoản, `request_reconcile` và gửi `LoginSuccess` (không có lời gọi mạng). Lượt mới luôn công bố sau lượt cũ; GUI không thể nhận thành công của lượt cũ sau lượt mới.
  - Sự kiện tiến trình/lỗi của QR (`StatusUpdate`, `QrReady`, `QrScanned`, `QrFailed`) và `LoginFailed` của mật khẩu đi qua `send_login_event`, chỉ gửi khi vé còn hiện hành. Bắt đầu đăng nhập mật khẩu sẽ hủy tác vụ QR; GUI xóa mã QR đang hiện và báo mã cũ hết hiệu lực. GUI cũng tắt `login_in_progress` khi nhận `LocalDataWiped`.
  - `getLoginInfo` chỉ được áp khi `data` là đối tượng JSON (`login::login_info_data`); `null` hay kiểu khác đi đường `report_login_info_missing`.
  - **Việc còn để sau (đã biết):** `Session::clone()` dùng chung HTTP client và cookie jar, nên lượt bị thay thế vẫn có thể ghi cookie vào jar của lượt thắng (hoặc lượt mật khẩu thất bại để lại cookie). Đây là lỗi có từ trước, cần tách jar theo từng lượt xác thực ở một đợt riêng.
- **Sau phản biện vòng 3**: sự kiện của một lượt (`LoginSuccess`, `StatusUpdate`/`QrReady`/`QrScanned`/`QrFailed` của QR, `LoginFailed`) được bọc trong `GuiEvent::ForLoginAttempt { attempt, event }`. Bộ đếm lượt chuyển thành `login_attempt::ATTEMPTS` dùng chung; GUI gọi `ATTEMPTS.invalidate()` ngay khi gửi `RequestQr`/`LoginPassword`, và khi đọc hàng đợi gọi `accept_login_attempt_event` trước mọi thay đổi trạng thái. Vì vậy sự kiện của lượt cũ đã nằm trong hàng đợi trước khi thay lượt cũng bị bỏ khi GUI đọc tới (thành công cũ không khôi phục tài khoản, lỗi QR cũ không xóa tiến trình đăng nhập mật khẩu).
- **Sau phản biện vòng 4**: `LoginAttempts` ghi thêm lượt đã cài phiên (`installed`, đặt trong đoạn khóa của `publish_if_current`). Khi GUI bỏ một `LoginSuccess` của lượt cũ (`Consumed::RetireInstalled`), nó gửi `WorkerCmd::RetireInstalledLogin { attempt }`. Worker gọi `retire_if_installed`: dưới khóa phiên, chỉ khi lượt đó vẫn là lượt đang cài, thì đăng xuất phiên chung, thay thế hệ poll, xóa UIN đang hoạt động và xóa `session.json`. Không đụng bộ đếm lượt nên lượt mới vẫn cài được, và không xóa thông tin đăng nhập của tài khoản khác. Chuyển tài khoản/đăng xuất gọi `clear_installed()` nên lệnh thu hồi đến muộn không đăng xuất tài khoản khác. Kịch bản A cài → gửi B → bỏ thành công của A → B lỗi giờ kết thúc ở trạng thái cả worker lẫn GUI đều chưa đăng nhập. Snapshot tài khoản A trong `accounts/` vẫn giữ (A đã xác nhận trên điện thoại).
- **Sau phản biện vòng 5** (thay cơ chế thu hồi của vòng 4, đã bỏ `RetireInstalledLogin`/`retire_if_installed` và đường xóa `session.json`):
  - Dấu `installed` (lượt đang có phiên được cài) đặt trong đoạn khóa của `publish_if_current`. Nó chỉ bị xóa dưới khóa phiên, qua `clear_installed(&mut guard)`, ở mọi chỗ xóa hay thay phiên chung: đăng xuất (`reset_worker_session_state`), bước xóa phiên của yêu cầu QR mới, cài phiên khi chuyển tài khoản, hai đường hết hạn, quên khóa. `abort_pending_login_tasks` không đụng tới dấu này. Xóa dữ liệu cục bộ không đổi phiên nên giữ dấu.
  - Luật GUI (`consume_tagged`): `LoginSuccess` được giao khi lượt của nó vẫn là lượt đang cài, kể cả khi đã có lượt mật khẩu mới hơn bắt đầu, nên GUI khớp với worker. Sự kiện tiến trình/lỗi vẫn phải thuộc lượt hiện hành. `LoginFailed` chỉ tắt tiến trình và hiện thông báo, không bao giờ đăng xuất.
  - Bấm "dùng mã QR khác" gọi `invalidate_discarding_installed()`, ghi mốc `discard_through`. Thành công của lượt cũ bị bỏ ngay cả khi GUI đọc trước lúc worker kịp xóa phiên, tránh trường hợp GUI đã đăng nhập còn worker thì đã đăng xuất.
  - Kết quả: A cài → gửi B → GUI vẫn nhận thành công của A → B lỗi → GUI vẫn đăng nhập là A, khớp worker.
