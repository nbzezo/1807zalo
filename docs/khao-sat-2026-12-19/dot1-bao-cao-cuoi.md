# Báo cáo cuối Đợt 1 (2026-12-20)

Mốc gốc: `main` = eeb6e26 (v0.13.0). **Đã gộp và đẩy lên `origin/main` = dce2c83** (nhánh gộp `integrate/dot1`: chuỗi T8→T10b + gộp T5, T6, T4; kiểm tra trên bản gộp: invariants 0, clippy sạch, 1272 test đạt). Chưa tạo PR hay bản phát hành.
Kiểm tra trên nhánh cuối (`fix/delete-conversation-cleanup`, 290c366): `check_invariants.py` 0 vi phạm; `cargo clippy --all-targets -D warnings` sạch (chỉ cảnh báo manifest `package.homepage` có từ trước); `cargo test --locked` 1247 đạt / 0 lỗi (mốc T0: xem phần T0 trong dot1-tien-do.md).

## Nhánh và commit

| Việc | Nhánh | Commit | Tách từ |
|---|---|---|---|
| T5 | fix/updater-toast-no-interpolation | 8b98b76 | main |
| T6 | fix/redact-ws-trace-and-bridge-logs | 97cb744 | main |
| T2 | fix/search-hit-keeps-draft | 44294e1 | main |
| T4 | fix/monotonic-read-point | b5d9da7 | main |
| N1 | feat/store-jobs-reply | 7e0cdc7, 223195f | main |
| N2 | feat/account-stamp | 844a6d1 | main |
| T8 | refactor/reset-account-scoped-state | a784b50 | main |
| T9 | fix/no-db-open-per-frame-privacy-toggle | 5e5263e | T8 + gộp N1, N2 |
| T3 | fix/edit-stops-on-recall-failure | 8737ebf | T9 + gộp T2 |
| T1 (5 phần) | fix/account-bound-side-effects | 42aa169, 8b6436a, fc7433e, b911393, 9467d98 | T3 |
| T7 (hẹp) | fix/switch-account-not-blocked-by-longpoll | eb9f286 | T1 |
| T10a | fix/delete-conversation-honest | ba2fa58 | T7 |
| T10b | fix/delete-conversation-cleanup | 290c366 | T10a |

Chuỗi T8 → T10b nằm trên `fix/delete-conversation-cleanup` (19 commit sau main). T5, T6, T4 là nhánh rời khỏi chuỗi (T2 đã gộp vào chuỗi qua T3), cần gộp riêng.

## Mỗi việc (tóm theo mẫu mục 6; chi tiết từng việc trong dot1-tien-do.md)
- Mỗi việc: kiểm thử trong `tests/` đỏ trước, ba lệnh kiểm tra đạt, không thêm cảnh báo Clippy, không `#[allow]`/`unwrap` mới trong `src`, không nới kiểm thử có sẵn (chỉ làm chặt các phép dò mã nguồn do chính Đợt 1 viết khi cấu trúc đổi).
- T1, T7, T10b: có thiết kế nửa trang và Codex phản biện trước khi viết mã.
- Duyệt: Codex soát chỉ đọc; jev chấm quyết định đi tiếp; T10a và T10b commit khi jev nghiêng về commit (0,64 và 0,62) dù Codex vòng cuối vẫn FAIL ở trường hợp biên — các điểm còn lại ghi thành việc tách riêng.

## Thay đổi người dùng thấy được (chính)
- Mọi thao tác/kết quả gắn với tài khoản phát lệnh (T1); chuyển tài khoản không phải chờ long-poll (T7).
- Xoá hội thoại: câu xác nhận đúng sự thật, xoá máy trước rồi mới gọi máy chủ, báo đúng kết quả, xoá thất bại thì trả lại nguyên trạng (T10a); dọn dữ liệu liên quan, huỷ tin hẹn giờ, "Tin gốc đã bị xoá" trong Tin đã lưu (T10b).
- Chuyển từ kết quả tìm kiếm giữ nháp (T2); mốc đã đọc chỉ tiến (T4); sửa tin dừng khi thu hồi tin cũ lỗi (T3); thông báo cập nhật an toàn (T5); log không lộ dữ liệu (T6).

## Chưa kiểm được (cần người kiểm tay)
- Tác dụng `onlyMe: 1` khi xoá hội thoại trên thiết bị khác; giá trị `last_cli_msg_id = m.id` (giao thức chưa đối chiếu `docs/re-notes/`).
- Cầu Telegram (chế độ dòng lệnh) với tệp thật sau khi xoá hội thoại.
- Giao diện: chưa chạy app để xem các hộp thoại/thông báo mới.

## Việc tách riêng (đề xuất Đợt 2+)
- T7: F-T7-1..8, E10 (trong dot1-tien-do.md).
- T10a: F-T10a-1..4. T10b: F-T10b-1..5.
- Trước đó: flush store_jobs lúc thoát bỏ qua kết quả; `session.rs` coi HTTP 200 rỗng là `{error_code:0}` (cần bằng chứng bắt gói); lần ghi store_jobs sau flush thứ hai của WipeLocalData.
