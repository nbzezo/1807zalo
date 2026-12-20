# E1 — Proxy cho socket zpw_ws và các client tạm (nhánh feat/proxy-ws-socks5)

**Vấn đề.** Phần HTTP của tài khoản đi qua proxy, nhưng socket `zpw_ws` thì dùng `connect_async` nên luôn đi thẳng. Một số client tạm của tài khoản cũng tự dựng `reqwest::Client` không có proxy: xem trước liên kết, thẻ OA, tải video hoặc thoại để phát. Kết quả là IP thật bị lộ dù người dùng đã đặt proxy. Ngoài ra reqwest chưa bật tính năng `socks`, nên proxy `socks5://` không dùng được.

**Quyết định đã chốt.** Proxy lỗi thì chặn kết nối, không bao giờ đi thẳng.

**Thiết kế.**
- Thêm module mới `proxy_tunnel.rs`:
  - `route_for(proxy_url)` trả `Direct` (chỉ khi không đặt proxy) hoặc `Proxy(target)`. Proxy `https://` (TLS tới proxy) báo lỗi cấu hình.
  - `open_tunnel` mở đường hầm qua HTTP `CONNECT` (đọc từng byte tới hết header, tối đa 8 KB, 407 → sai xác thực) hoặc SOCKS5 (RFC 1928 và xác thực mật khẩu RFC 1929, `socks5h` để proxy tự phân giải tên miền).
  - `Debug` và thông báo lỗi không bao giờ chứa mật khẩu.
- Sửa `connect_ws`:
  - Có proxy thì mở TCP tới proxy, mở đường hầm, rồi `client_async_tls_with_config` trên luồng đó. Toàn bộ nằm trong cùng hạn chót bắt tay.
  - Đường hầm lỗi thì trả `SocketExit::Transport("proxy: …")`. Vòng kết nối lại sẽ thử lại qua proxy, không rơi về đi thẳng.
- Thêm `session::proxied_client_builder(proxy)` cho bốn client tạm của tài khoản. Proxy hỏng thì báo lỗi, không dựng client đi thẳng.
- Các client cấp ứng dụng giữ nguyên: trình cập nhật GitHub, cầu Telegram, LLM.
- Bật tính năng `socks` của reqwest. `Cargo.lock` không đổi, vì `tokio-socks` đã có sẵn trong lockfile.

**Kiểm thử** (`tests/proxy_tunnel_regressions.rs`, không mở socket mạng; đường hầm chạy trên `tokio::io::duplex`):
- Định tuyến và bước nhảy đầu tiên.
- Đường hầm `CONNECT` không đọc lố vào byte của đích; các trường hợp proxy từ chối.
- SOCKS5 có mật khẩu và DNS từ xa; các trường hợp từ chối.
- Thông tin xác thực không xuất hiện trong `Debug` hay thông báo lỗi.
- Quét mã: `connect_ws` gọi `route_for`, `open_tunnel` và `client_async_tls_with_config`.
- Client tạm dùng proxy; proxy hỏng là lỗi.

Lượt đỏ: 2 test hỏng (socket chưa định tuyến, chưa có `socks`). Lượt xanh: 11/11.

## Bản 2 sau phản biện

Sửa các mục S của Codex (#1, #2, #5, #8, #9, #12); các mục H (#3, #4, #6, #7, #10) để lượt sau.

- **#1 Đổi proxy thì nối lại socket.** `LinkIdentity` thêm dấu vân tay proxy (`with_proxy`), bộ giám sát tính danh tính kèm `proxy_url` của phiên, nên proxy đổi thì danh tính đổi và socket cũ bị thay ngay bằng cơ chế chủ sở hữu của E2 (`reserve_active_owner`). `SetProxy` gọi thêm `revoke_active_owner()` trong cùng khóa phiên khi proxy thực sự đổi, để socket cũ thôi gửi ngay lập tức. `confirm_ws_rejection` so danh tính có cả proxy.
- **#2 Tải video/thoại dùng proxy đã áp.** Lệnh mới `WorkerCmd::QueryAppliedProxy` trả `proxy_url` của phiên đang chạy; luồng tải gọi `applied_proxy_blocking()` (chờ tối đa 10 giây). Worker không trả lời thì không kết nối. Không còn đọc ô cài đặt đang sửa.
- **#5 Kiểm URI proxy.** `normalize_proxy_url` chỉ nhận scheme http/https/socks5/socks5h, tên máy chủ chỉ gồm chữ, số, `-`, `.`, `_` (hoặc IPv6 trong ngoặc vuông), không có đường dẫn/query/fragment. URI chuẩn hóa phải qua được cả `url::Url` lẫn `http::Uri` như bộ khớp proxy của hyper-util, nếu không reqwest sẽ lặng lẽ đi thẳng. Cổng SOCKS ghi rõ (mặc định 1080), để reqwest và socket không lệch cổng.
- **Khôi phục proxy hỏng thì chặn, không đi thẳng** (bổ sung theo điều phối, vì kiểm URI chặt hơn có thể làm proxy đã lưu thành không hợp lệ). `Session::restore_proxy` dùng cho mọi chỗ khôi phục proxy đã lưu: `load_from_str` (khởi động, chuyển tài khoản, tài khoản nền), `ZaloGuiApp::new` (proxy trong cài đặt) và `fresh_session_like`. Proxy không áp được thì `proxy_url` giữ nguyên chuỗi gốc, nên `route_for` và `proxied_client_builder` báo lỗi cấu hình. Hai client HTTP của phiên trỏ tới proxy `127.0.0.1:0`, nơi không nhận kết nối nào, nên mọi yêu cầu đều hỏng thay vì đi thẳng. Biến môi trường `ZALO_PROXY` hỏng cũng bị chặn như vậy. Khi khởi động, và sau khi chuyển sang tài khoản bị chặn, giao diện hiện thông báo tiếng Việt `PROXY_BLOCKED_NOTICE` nhắc sửa hoặc xóa Proxy trong Cài đặt. Xóa trắng ô proxy (rỗng = đi thẳng) vẫn được phép.
- **#8 Log.** Dòng log và lý do `Transport` chỉ dùng mã tiếng Anh cố định (`ProxyError::code()`: `proxy_config`, `proxy_refused`, `proxy_auth_failed`, `proxy_io`), không chứa địa chỉ hay mật khẩu proxy.
- **#9 Kiểm chặt phản hồi.** CONNECT: dòng trạng thái phải đúng `HTTP/1.0|1.1 <3 chữ số>`, chỉ nhận `200`, header có dấu `:`, không có LF lẻ, giới hạn 8 KB; proxy gửi byte thừa (hoặc đóng) ngay sau header thì từ chối. SOCKS5: phản hồi xác thực phải có phiên bản 1, phản hồi CONNECT phải có VER=5, REP=0, RSV=0, ATYP 1/3/4, tên miền dài > 0, đọc đúng địa chỉ gắn.
- **#12 IPv6.** `ws_target` bỏ ngoặc vuông; `connect_authority` thêm ngoặc đúng một lần; SOCKS gửi IP literal bằng ATYP 1/4 (kể cả `socks5h`).

**Kiểm thử thêm** (`tests/proxy_tunnel_regressions.rs`, đều chạy trên `tokio::io::duplex`): dòng trạng thái sai, 204, byte thừa, header quá dài; SOCKS không xác thực, địa chỉ gắn IPv6, các phản hồi sai, phản hồi RFC 1929 sai phiên bản; IPv6 cho CONNECT và SOCKS; URI proxy bị reqwest bỏ qua (`bad%20host`) bị từ chối ở `normalize_proxy_url`, `proxied_client_builder`, `route_for`, `Session::set_proxy`; danh tính socket đổi theo proxy và `should_spawn`; thu hồi chủ sở hữu; mã log. Khôi phục phiên với proxy đã lưu không hợp lệ: `route_for` và `proxied_client_builder` báo lỗi, không đi thẳng.
