Việc: P7 đợt 6 (P7f) – nhóm đọc thông tin nhóm và hồ sơ qua lời gọi chung
Nhánh: perf/dot3-p7f (tách từ perf/dot3-p7e, vì PR #23 chưa merge)

Tệp đã đổi:
- src/api_call.rs: thêm `unencoded_get_url(base, path, common)` (`{base}{path}?{common}`) và `unencoded_get_path(path, common)`, cho GET không gửi `params` mã hoá.
- src/session.rs: thêm `call_get_no_params(base, path)` và `call_get_no_params_at(endpoint, path)`, mở phản hồi bằng `open_payload` (giải mã hỏng là lỗi, `error_code` để người gọi tự kiểm). Bản `_at` đi qua `get_endpoint`, nên giữ cơ chế host dự phòng.
- src/chat.rs: 5 hàm, 5 lời gọi:
  - `fetch_group_profiles` → `call_post_payload(&s.domains.group, "/api/group/getmg-v2")`.
  - `get_groups` → `call_get_no_params(&s.domains.group, "/api/group/getlg/v4")`.
  - `get_mini_profiles` → `call_post_payload(&s.domains.profile, "/api/social/group/members")`.
  - `get_cloud_messages` → `call_get_payload(host.trim_end_matches('/'), ep, &body, "&nretry=0")`.
  - `get_user_settings` → `call_get_no_params_at("wpa_chat", "/api/setting/me")`.
  - Host truyền nguyên như mã cũ: nhóm và hồ sơ không bỏ `/` cuối; host tin đám mây vẫn bỏ `/` cuối như cũ. `&nretry=0` vẫn đứng sau `params`. Bước đọc `data` dạng chuỗi JSON sau khi giải mã giữ nguyên.
  - Doc comment `# Errors` của `get_user_settings` và `get_archived_chat_status` nay ghi thêm lỗi giải mã.
- Không làm: `call.rs` (cuộc gọi thoại) và `unread.rs` (đánh dấu chưa đọc) không thuộc nhóm này. Các hàm đọc có đường `plain_params` dự phòng (`get_friends`, `get_last_msgs`, `get_pinned`, `get_group_history*`) để đợt sau, vì cần quyết định riêng về đường dự phòng khi chưa có khoá.

Hành vi khi giải mã hỏng (máy chủ trả HTTP thành công, phong bì ngoài không có mã lỗi khác 0, nhưng `data` không giải mã được). Yêu cầu của chủ dự án: đọc thì trả lỗi, nhưng không được xoá hay ghi đè dữ liệu tại máy.

| Hàm | Trước | Nay | Người gọi khi lỗi |
|---|---|---|---|
| `get_groups` | `Ok([])` | lỗi | Worker (3 chỗ) và `chat.rs` chỉ gộp thêm vào danh sách lấy từ cache; lỗi thì không gộp. Lần làm mới danh bạ hiện thêm "Nhóm: không giải mã được phản hồi: …" |
| `fetch_group_profiles` | `Ok(({}, {}))` | lỗi | Mọi chỗ gọi dùng `if let Ok`, nên không làm gì. Phần lọc nhóm đã rời (`rem_ids`) bị bỏ qua, giống trước |
| `get_mini_profiles` | `Ok({})` | lỗi | Mọi chỗ gọi dùng `if let Ok`, nên không làm gì |
| `get_cloud_messages` | `Ok(phong bì thô)` | lỗi | **Sửa lỗi.** Trước đây `parse_cloud_page_meta` đọc thiếu `hasMore` thành "hết trang", nên worker đặt `server_exhausted`, ghi `ReachedStart` và bỏ điểm lưu để tải tiếp; `sync_thread` cũng báo xong như đã đồng bộ đủ. Nay worker đặt `api_error` (lỗi tạm thời, giữ điểm lưu) và `sync_thread` trả lỗi trước khi ghi gì |
| `get_user_settings` / `get_archived_chat_status` | `Ok(None)` | lỗi | Worker chỉ ghi nhật ký; không đổi trạng thái lưu trữ |

Kiểm thử đã thêm: tests/api_call_group_profile_regressions.rs (2 ca):
- `group_profile_paths_match_the_hand_built_ones`: 2 POST, 2 GET tin đám mây (có `&nretry=0`), 1 GET không tham số và 1 đường dẫn có dự phòng giống từng byte với chuỗi `format!` cũ.
- `the_group_profile_reads_use_the_shared_call`: quét 5 hàm:
  - không còn `maybe_decrypt(`, `encoded_params(`, `s.get(`, `.post_form(`, `.get_endpoint(`;
  - đúng lời gọi chung kèm host, đường dẫn và đuôi.
  - Có `.replace("\r\n", "\n")`.

Kết quả:
- Đỏ trước: P7f-red.txt. Lần 1 không biên dịch vì chưa có hàm dựng URL. Lần 2 test đường dẫn đạt, test quét đỏ.
- invariants 0 vi phạm.
- clippy `-D warnings` sạch trên Linux và `--target x86_64-pc-windows-gnu` (P7f-clippy.txt).
- cargo test 1859 đạt, 0 lỗi, 12 bỏ qua (P7f-test.txt).
- Số chỗ tự giải mã ngoài session.rs: 45 → 40. Số chỗ tự mã hoá tham số: 35 → 32.
- Đột biến, cả 3 đều bị test bắt:
  - M1: tin đám mây bỏ `trim_end_matches('/')` ở host → test quét đỏ.
  - M2: đổi đường dẫn `getlg/v4` → test quét đỏ.
  - M3: `unencoded_get_url` dùng `&` thay cho `?` → test đường dẫn đỏ.

Phản biện độc lập (subagent, chỉ đọc `git diff`):
- Gói tin giống từng byte ở cả 5 lời gọi; `encoded_params` chạy sau bước chọn host, vô hại vì bước đó chỉ so chuỗi.
- Đã duyệt mọi chỗ gọi trong worker, `history_sync.rs`, `chat.rs`, `call.rs`, `feed.rs`: lỗi không xoá hay ghi đè dữ liệu tại máy.
- Xác nhận sửa được lỗi "hết lịch sử" giả ở tin đám mây.
- Không lộ bí mật mới. Dòng `eprintln` verbose in tới 200 ký tự bản rõ không còn.
- Đã xử lý theo phản biện: thêm lỗi giải mã vào doc comment `# Errors` của `get_archived_chat_status`.
- Ghi nhận, không sửa trong đợt này:
  - Câu lỗi người dùng thấy có phần chi tiết tiếng Anh từ AES (ví dụ "Nhóm: không giải mã được phản hồi: AES-128 unpad failed …"). Mẫu `ApiError::Decrypt` này đã có từ các đợt trước.
  - Trong đồng bộ lịch sử, lỗi hiện thành "lỗi đồng bộ; xem log --dev" nhưng chỗ đó không ghi nhật ký chi tiết.
  - Lỗi có từ trước, không do đợt này: khi tải hồ sơ nhóm thất bại, nhóm mang tên tạm "Nhóm {grid}", và lúc gộp, worker ghi đè tên thật đã lưu bằng tên tạm này, vì thiếu bước kiểm tên tạm.

Khác với kế hoạch: không có. Còn 32 chỗ chưa chuyển.
