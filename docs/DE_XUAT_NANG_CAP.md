# Rà soát & Đề xuất nâng cấp — `ctdozlite` v0.1.9-beta

> **Định hướng hiện tại: tập trung phát triển cho Windows.** Các mục chỉ dành cho macOS/Linux (icon menu bar macOS…) tạm hoãn.
>
> Phạm vi: mã nguồn nhánh hiện tại (`004a5d4`, ~147k dòng Rust trong `src/`), CI, tài liệu.
> Kiểm chứng: `scripts/check_invariants.py` (0 vi phạm), `cargo test --locked`, `cargo clippy --all-targets -- -D warnings` trên Rust 1.97.

## 1. Đã sửa / bổ sung trong đợt rà soát này

| # | Hạng mục | Loại | Chi tiết |
|---|---|---|---|
| 1 | So sánh token Bearer của REST/MCP HTTP bằng `==` | Bảo mật | Vi phạm quy tắc "compare secrets in constant time" của `AGENTS.md`. Đã thay bằng `is_authorized_bearer()` dùng `subtle::ConstantTimeEq`, scheme `Bearer` không phân biệt hoa thường, bỏ qua dòng request, token rỗng không bao giờ hợp lệ. Phản hồi `401` thêm `WWW-Authenticate` và `Connection: close`. |
| 2 | MCP thiếu công cụ quản lý tin hẹn giờ | Tính năng | Thêm `zalo_list_scheduled` và `zalo_cancel_scheduled` (REST đã có `GET/DELETE /api/v1/scheduled`). Ở chế độ `--mcp --thread <id>` agent chỉ thấy/hủy được tin của thread đã khóa, nên không hủy được tin của hội thoại khác. |
| 3 | Ký tự Hàn `점` lẫn trong mô tả tham số `when` | Lỗi chuỗi UI | Sửa thành "Thời điểm phát tin". |
| 4 | `docs/TINH_NANG.md` ghi "Tin nhắn thoại ⛔" | Tài liệu sai | Mã đã có ghi âm (`audio::VoiceRecorder`) + gửi (`chat::send_voice_message`, cmd 11148/11169). Đã cập nhật thành 🟡 (cần `ffmpeg` cho AAC, MP3 dự phòng). |

Kiểm thử hồi quy: `tests/api_auth_and_scheduled_tools_regressions.rs` (4 test).

## 2. Phát hiện cần xử lý tiếp (chưa sửa)

### 2.1 Chất lượng mã & CI — ưu tiên cao

- **Clippy `-D warnings` đang đỏ: 194 lỗi** trên Rust stable hiện tại (lỗi có sẵn từ trước, không phải do đợt này): `cast` thừa (`i64 -> i64`, 33), pattern giống clamp (14), `is_multiple_of` (10), hàm >7 tham số (12), biến/hàm chết (`handle_sticker_fetch_failure`, `toggle_saved_for`, `draw_icon_pause`, `compute_chat_header_actions_width`, `scan_winget_gyan_ffmpeg`)…
  `AGENTS.md` và `FEATURE_CHECKLIST.md` yêu cầu clippy sạch nhưng **CI (`ci-release.yml`) không chạy clippy**, nên lỗi tích tụ.
  **Đề xuất:** (1) sửa theo lô bằng `cargo clippy --fix` + review tay; (2) thêm job `cargo clippy --all-targets --locked -- -D warnings` vào CI; (3) ghim toolchain bằng `rust-toolchain.toml` để lint mới của bản stable sau không làm CI đỏ bất ngờ.
- **File quá lớn:** `gui/modals.rs` (17.9k dòng), `chat.rs` (15.4k), `gui/workspace.rs` (12.4k), `gui.rs` (11.6k), `gui/worker.rs` (9.9k). Biên dịch tăng dần chậm, review khó, dễ xung đột merge.
  **Đề xuất:** tách theo miền: `chat/{send,media,group,reaction,undo}.rs`; `gui/modals/{settings,call,print,…}.rs`; `worker.rs` tách mỗi nhóm `WorkerCmd` thành một handler. Thêm ratchet `R13` trong `check_invariants.py`: file mới không quá 3.000 dòng, file cũ không được dài thêm.

### 2.2 Bảo mật — ưu tiên cao/trung bình

- **Trình cập nhật chỉ kiểm SHA-256** (`src/updater.rs`): checksum lấy từ cùng nguồn phát hành nên chỉ bảo vệ *toàn vẹn*, không bảo vệ *nguồn gốc*. Nếu tài khoản GitHub/`latest.json` bị chiếm quyền, kẻ tấn công thay được cả binary lẫn checksum.
  **Đề xuất:** ký `latest.json` / `SHA256SUMS` bằng Ed25519 (minisign hoặc `ed25519-dalek`; `curve25519-dalek` đã có sẵn trong cây phụ thuộc), nhúng public key vào binary, từ chối cập nhật nếu chữ ký sai. Dùng song song với SHA-256 hiện có.
- **REST server tạo task không giới hạn** cho mỗi kết nối (`run_local_http_server`). Chỉ nghe `127.0.0.1` nên rủi ro thấp, nhưng một tiến trình cục bộ có thể mở hàng nghìn kết nối treo 5s.
  **Đề xuất:** `tokio::sync::Semaphore` (vd. 32 kết nối đồng thời) và giới hạn số lần sai token mỗi phút.
- **Kiểm tra `Host` header** để chặn DNS-rebinding từ trình duyệt: token Bearer đã chặn được, nhưng nên từ chối `Host` khác `127.0.0.1`/`localhost` để phòng thủ nhiều lớp.

### 2.3 Tài liệu

- `docs/TINH_NANG.md` vẫn ghi "Kiểm chứng trên `main` (v0.1.7)"; `docs/DA_BIET.md` cập nhật lần cuối 2026-11-02. Nên chạy `scripts/gen-known-issues.sh` trong job release.
- `docs/KE_HOACH_PRODUCTION.md` mô tả các chặng đã xong (thu hồi, dán ảnh, badge…). Nên đánh dấu hoàn thành hoặc thay bằng lộ trình ở mục 3.
- `FEATURE_CHECKLIST.md` chỉ nhắc `R1..R8`; bộ kiểm tra hiện có `R1..R12`.

## 3. Đề xuất tính năng mới (theo thứ tự ưu tiên)

| Ưu tiên | Tính năng | Lý do / Ghi chú kỹ thuật |
|---|---|---|
| P1 | **Chỉnh sửa tin nhắn đã gửi** | Đang ⛔ trong `TINH_NANG.md`. Cần capture giao thức trong `docs/re-notes/` trước khi làm (quy tắc *Protocol & crypto safety*). |
| P1 | **Tin nhắn thoại không cần `ffmpeg`** | Hiện không có `ffmpeg` thì gửi MP3 và bên nhận chỉ thấy chữ. Có thể encode AAC thuần Rust (vd. `fdk-aac` tĩnh) hoặc kiểm tra Zalo có nhận Opus/M4A không. Thêm thanh tiến trình và nghe lại trước khi gửi. |
| Hoãn | **Icon menu bar trên macOS** | Tạm hoãn vì đang tập trung Windows. |
| ✅ | ~~REST/MCP: đánh dấu đã đọc, liệt kê chưa đọc, gửi ảnh/tệp~~ | Đã làm: `zalo_list_unread`, `zalo_mark_read`, `zalo_send_file` (giới hạn bởi `CTDOZLITE_MCP_FILE_ROOTS`). |
| P2 | **Webhook ra ngoài cho tin mới** | Cho phép tích hợp n8n/Home Assistant mà không cần polling REST; dùng lại hàng đợi của Telegram bridge. |
| ✅ | ~~Tìm kiếm toàn văn FTS5~~ | Đã làm: chỉ mục `messages_fts`, quay về `LIKE` khi không có kết quả. Còn lại: chuyển phần tìm kiếm DB của GUI (`gui/workspace.rs`) ra luồng worker, thay vì mở DB trên luồng UI mỗi lần gõ. |
| P3 | **Sao lưu/khôi phục mã hóa toàn bộ dữ liệu** | Đóng gói `accounts/*.db` + cấu hình thành 1 tệp mã hóa bằng mật khẩu (AES-GCM + PBKDF2 đã có trong mã). |
| P3 | **Gọi nhóm ổn định** | Đang 🟡; cần benchmark mất gói/jitter và test mô phỏng mạng. |

## 4. Lộ trình gợi ý

1. **v0.1.9:** làm xanh clippy + thêm job CI, ghim toolchain, cập nhật tài liệu trạng thái.
2. **v0.2.0:** ký Ed25519 cho updater, giới hạn kết nối REST, tách `chat.rs` / `gui/modals.rs` (ratchet `R13`).
3. **v0.2.x:** chỉnh sửa tin nhắn, voice không cần ffmpeg, MCP mở rộng (unread/file), webhook, FTS5.
