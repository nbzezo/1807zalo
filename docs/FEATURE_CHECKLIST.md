# Danh sách tính năng chuẩn & kiểm chứng (Inner Loop Checklist)

Mọi thay đổi trước khi merge phải pass các kiểm tra tự động và không làm hỏng bất kỳ mục cốt lõi nào dưới đây.

## 1. Cổng tự động bắt buộc (Automated Gates)
- [ ] `python scripts/check_invariants.py` — 0 vi phạm (`R1`..`R17`, không nới ratchet)
- [ ] Không chèn module `#[cfg(test)]` hoặc mock data trong `src/` — mọi test đặt trong `tests/`
- [ ] `cargo clippy --locked --all-targets -- -D warnings` — 0 lỗi, thêm một lượt với `--features gpui-tests`
- [ ] Chạy toàn bộ integration & lib test suites (`cargo test --locked`) và test cửa sổ (`--features gpui-tests`, danh sách trong `.github/workflows/ci.yml`) — 0 thất bại

## 2. Đăng nhập, Session, App Lock & Đa tài khoản
- [ ] QR Login xử lý sạch race condition (`600` / `18012` cooldown), fallback PNG (`base64_png`) và làm mờ QR khi hết hạn (180s)
- [ ] Khởi động lại app giữ nguyên session, mã hoá `session.json` qua `session_vault` và không bắt quét QR lại khi session còn hạn
- [ ] Chuyển đổi / thêm tài khoản cô lập hoàn toàn SQLite (`storage_meta` theo UIN), summary-only `accounts/<uin>_threads.json`, avatar, `active_uin`, `AppSettings` và guard `(account, epoch)`
- [ ] Đồng bộ tin nhắn từ điện thoại (Pure-Rust iOS V2 `#274` & Android V1 fallback) không đè mất dữ liệu acc khác
- [ ] App Lock PIN 4 số (`Ctrl+L`, auto-lock idle/sleep): không rewind con trỏ ô PIN, ẩn thông báo và cách ly cuộc gọi khi khóa

## 3. Nhắn tin, Album, Media & Bộ gõ / Cuộn chuột
- [ ] Bộ gõ tiếng Việt trên Windows (`EVKey` / `UniKey`): nhấn `Enter` 1 lần gửi ngay (không nuốt Enter như CJK IME, không bôi đen khó chịu)
- [ ] Tốc độ cuộn chuột mượt, chỉnh được trong Cài đặt (`scroll_speed`: `0.5x`–`4.0x`) và lưu xuống đĩa
- [ ] Cuộn bằng trackpad bám theo ngón tay, không trôi thêm khi dừng; tốc độ chỉnh riêng (`trackpad_scroll_speed`: `0.5x`–`4.0x`)
- [ ] Cuộn lên gần đầu danh sách tự tải tin cũ, vị trí đang đọc không nhảy; mất mạng thì không tải lặp, nút **Tải thêm tin nhắn cũ** vẫn bấm được
- [ ] Trên Windows, đổi "số dòng mỗi lần cuộn" trong cài đặt chuột thì mỗi nấc lăn trong khung chat dài ngắn theo
- [ ] Gửi tin, nhận tin và "đang soạn tin" chạy mượt, khung chat chỉ trôi một chiều; tắt **Hiệu ứng chuyển động** thì mọi thứ hiện ngay
- [ ] Gửi nhiều ảnh đồng thời hoặc cùng `media_group` gộp đúng dạng Album grid (kể cả khi `sender` display name lệch ở tin outgoing)
- [ ] Dán ảnh clipboard `Ctrl+V` / `Cmd+V` (`NSImage` trên macOS `#273`), xem trước 40+ định dạng (`hayro` PDF, `resvg` SVG, Office/nén/code) & lưu tệp đúng thư mục `download_dir` (`#275`)
- [ ] Thẻ OA `ZInstant` / Business Box hiển thị đầy đủ banner, CTA và mở luồng OA; tắt thông báo đồng bộ 2 chiều theo Zalo PC (`#269`)
- [ ] Ảnh/video/sticker/link giữ nguyên kích thước & tỷ lệ khung theo `media_size` trong lúc tải (`#192`), tin tự xóa ghi `VANISH_TOMBSTONE_JSON`

## 4. Tương tác tin nhắn & Phân loại Thread
- [ ] Hover lên tin nhắn hiện 4 nút gọn (`❤️` thả tim nhanh, `Reply`, `Forward`, `...`) — không tự bật dải emoji gây rối; `...` vẽ vector rõ nét không lỗi glyph (`#174`)
- [ ] Highlight `@mention` khớp chính xác UTF-16 `pos`/`len` + ranh giới từ (`@An` != `@Anh`), giữ fallback 5 từ tiếng Việt khi thiếu wire metadata (`#174`)
- [ ] Double-click vào tin nhắn reply đúng tin nhắn (theo cài đặt `double_click_to_reply`)
- [ ] Thread hệ thống / OA (`Trợ lý Kiki`, `Zalo`, `Thời Tiết`, `CloudOTP`…) hiển thị nhãn `"Hệ thống"`, không hiện nút Gọi / Kết bạn / `"Người lạ"`

## 5. Responsive UI, RAM, Storage & Tích hợp OS
- [ ] Thu nhỏ cửa sổ ở mọi kích thước (`< 620px` đến `1920px+`) không chồng chữ ở Chat Header, thanh sidebar có nút thu/mở `«` / `»`
- [ ] Thu nhỏ / minimize xuống taskbar hoặc treo máy 15+ phút không crash / không panic (`clamp` an toàn)
- [ ] Mở/đóng xem ảnh HD giải phóng `hd_*` textures, bộ nhớ sticker & media giới hạn bởi `ResourceLru` (`128 MB`, giữ ảnh đang hiện trên màn hình; còn 4 MB khi cửa sổ ẩn hoặc khoá)
- [ ] Windows Close-to-Tray + lưu `app_settings.json` trước đăng nhập (`#213`); Linux Wayland thoát sạch khi đóng (`#207`); corner popup chỉ bật trên Windows (`#208`)
- [ ] Quản lý bộ nhớ 3 tầng (`storage_manager.rs`) quét và di chuyển thư mục lưu trữ không làm mất session/DB

## 6. Nghiệm thu giao diện GPUI (27/12/2026)

Đối chiếu từng mục ở phần 2–5 trước khi GPUI thành giao diện mặc định. "Đạt" nghĩa là mã có và được gọi từ `src/gpui_ui/`, kèm test nêu tên; "Windows" là phần chỉ người dùng thử tay được, vì máy tự kiểm chạy Linux.

| Mục | Kết quả | Test chính | Còn phải thử tay |
| :--- | :--- | :--- | :--- |
| Mã QR, làm mờ khi hết hạn | Đạt | `gpui_login`, `login_lock_model`, `login_attempt_regressions` | |
| Giữ phiên khi mở lại | Đạt | `session_vault_regressions`, `gpui_workspace` | |
| Nhiều tài khoản cách ly | Đạt | `gpui_workspace`, `gpui_live`, `storage_isolation_regressions` | |
| Đồng bộ từ điện thoại | Đạt | `gpui_live`, `sync_v2_integration` | Điện thoại thật |
| Khoá ứng dụng | Đạt | `gpui_login`, `gpui_calls`, `gpui_corner_popup` | |
| Bộ gõ tiếng Việt, Enter | Đạt | `gpui_live`, `gpui_workspace` | Windows: UniKey, EVKey |
| Tốc độ cuộn chuột, trackpad, số dòng mỗi nấc | Đạt | `gpui_workspace`, `scroll_input_regressions` | Windows |
| Tự tải tin cũ | Đạt | `older_messages_autoload`, `gpui_workspace` | |
| Chuyển động, công tắc tắt | Đạt | `chat_motion_regressions`, `gpui_workspace` | |
| Album ảnh | Đạt | `gpui_workspace`, `message_media_rules` | |
| Dán ảnh, xem trước, thư mục lưu | Đạt | `gpui_workspace`, `gpui_live`, `download_dir_regressions` | Windows, macOS: dán ảnh |
| Thẻ OA, tắt thông báo hai chiều | Đạt | `gpui_workspace`, `mute_sync_regressions` | Tài khoản thật |
| Khung ảnh giữ chỗ, tin tự xoá | Đạt | `gpui_workspace`, `wave1_pr_regressions` | |
| Thanh nút khi rê chuột, nhắc tên, nhấn đúp để trả lời, tài khoản hệ thống | Đạt | `message_menu`, `wave1_pr_regressions`, `gpui_live`, `chat_pane_rules` | |
| Co giãn cửa sổ | Đạt | `gpui_workspace`, `workspace_layout_characterization` | |
| Thu nhỏ hoặc để yên 15 phút | Đạt sau khi sửa: trả bộ nhớ khi ẩn, khoá hoặc không dùng | `mem_compact_regressions` | Windows |
| Ảnh HD và giới hạn bộ nhớ ảnh | Đạt | `media_resources_regressions` | |
| Khay, popup góc, lưu cài đặt khi thoát | Đạt | `gpui_corner_popup`, `exit_flush_regressions` | Windows |
| Quản lý lưu trữ | Đạt sau khi sửa: tự dọn bộ đệm quá 64 MB khi mở | `storage_stats_regressions`, `download_dir_regressions` | |
