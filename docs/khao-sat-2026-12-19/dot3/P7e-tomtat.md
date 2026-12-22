Việc: P7 đợt 5 (P7e) – nhóm bảng tin, ghim tin và bình chọn qua lời gọi chung
Nhánh: perf/dot3-p7e (từ origin/main `ee6107f`)

Chia nhóm cho phần còn lại của P7 (sau P7d còn 52 chỗ tự giải mã, 44 chỗ tự mã hoá):
- P7e (đợt này): bảng tin, ghim tin, bình chọn.
- Các nhóm sau:
  - đọc nhóm và hồ sơ (`fetch_group_profiles`, `get_groups`, `get_mini_profiles`, `get_cloud_messages`, `get_user_settings`);
  - đọc tin có đường `plain_params` dự phòng (`get_friends`, `get_last_msgs`, `get_pinned`, `get_group_history*`). Nhóm này cần quyết định riêng về đường dự phòng khi chưa có khoá;
  - nhãn dán;
  - đồng bộ điện thoại;
  - tải tệp và gửi nhiều bước;
  - long polling (`get_chat_from_polling`);
  - `call.rs`, `history_sync.rs`, `unread.rs`, `login.rs`.

Tệp đã đổi:
- src/session.rs: thêm `call_get_sent(base, path, body, tail)`. Gói tin dựng giống `call_get_payload`; khi giải mã hỏng thì trả lại phong bì thô (`open_sent_payload`), như `call_post_sent`. Dùng cho yêu cầu GET tạo ra thứ gì đó.
- src/chat.rs: 6 hàm, 9 lời gọi:
  - `get_poll_detail`, `vote_poll` → `call_get_payload_at("group_poll", …, "")`.
  - `pin_message`: nhóm → `call_post_sent(GROUP_BOARD, "/api/board/topic/createv2")`; 1-1 → `call_get_sent(FRIEND_BOARD, "/api/friendboard/create", …, "")`.
  - `unpin_message` → `call_get_payload(GROUP_BOARD | FRIEND_BOARD, ".../multi_unpin", …, "")`.
  - `board_get_json(s, base, path, body)` → `call_get_payload`. `list_board_topics` gọi nó 4 lần (pin/list, board/list, friendboard/list, oneone/list).
  - Bỏ `board_post_json`. Hàm này không được dùng và mang `#[allow(dead_code)]`.
  - Host, đường dẫn, thứ tự `?{common}&params={enc}`, thân `params={enc}` và nhãn dự phòng `group_poll` đều không đổi. `board_reject_nonzero` vẫn chạy sau khi mở phong bì.

Quyết định về giải mã hỏng (máy chủ trả HTTP thành công, phong bì ngoài không có mã lỗi khác 0, nhưng `data` không giải mã được):

| Hàm | Giải mã hỏng | Lý do |
|---|---|---|
| `pin_message` (2 nhánh) | giữ cũ: trả phong bì thô | Ghim tin tạo một chủ đề bảng tin. Nếu thành lỗi, GUI hoàn tác cờ ghim và báo lỗi; người dùng bấm lại sẽ tạo chủ đề thứ hai (ghim trùng) |
| `unpin_message` | thành lỗi | Bỏ ghim lần nữa không tạo bản trùng; tệ nhất máy chủ trả mã khác 0. Cái giá: GUI hiện lại cờ ghim và báo lỗi tới lần làm mới bảng tin sau |
| `vote_poll` | thành lỗi | Thực ra không đổi: phong bì thô có `data` là chuỗi base64, nên `poll_response_data` vốn đã báo lỗi. Chỉ câu lỗi đổi. Bình chọn gửi trọn lựa chọn mới và worker không tự gửi lại |
| `get_poll_detail` | thành lỗi | Như trên, chỉ đọc |
| `list_board_topics` | thành lỗi, thử thế hệ API kế tiếp | Đây là một **sửa lỗi**. Trước đây giải mã hỏng thành `Ok([])`, GUI coi đó là "không có ghim nào", xoá mọi cờ ghim tại máy của hội thoại rồi lưu xuống. Nay mỗi thế hệ lỗi thì thử thế hệ sau; lỗi cuối bị GUI bỏ qua, cờ ghim giữ nguyên |

Một thay đổi nhỏ khác: trước đây `list_board_topics` lặng lẽ bỏ qua một thế hệ API khi mã hoá tham số hỏng, và kết thúc bằng lỗi rỗng. Nay mỗi lần hỏng thành một dòng trong danh sách lỗi (ví dụ "pin/list: no session key yet (pre-login)"). Chuyện này chỉ xảy ra khi đã có `login` mà chưa có khoá phiên; GUI bỏ qua lỗi này.

Kiểm thử đã thêm: tests/api_call_board_regressions.rs (2 ca):
- `board_paths_match_the_hand_built_ones`: 7 đường dẫn GET, 1 POST và 2 đường dẫn có dự phòng giống từng byte với chuỗi `format!` cũ.
- `the_board_group_uses_the_shared_call`: quét 6 hàm:
  - không còn `maybe_decrypt(`, `encoded_params(`, `s.get(`, `.post_form(`, `.get_endpoint(`;
  - đúng lời gọi chung kèm host và đường dẫn;
  - ghim tin không dùng `call_*_payload`;
  - `board_post_json` đã bỏ.
  - Có `.replace("\r\n", "\n")`.

Kết quả:
- Đỏ trước: P7e-red.txt. Test đường dẫn đạt sẵn vì hàm dựng chung đã có; test quét đỏ.
- invariants 0 vi phạm.
- clippy `-D warnings` sạch trên Linux và `--target x86_64-pc-windows-gnu` (P7e-clippy.txt).
- cargo test 1851 đạt, 0 lỗi, 12 bỏ qua (P7e-test.txt).
- Số chỗ tự giải mã ngoài session.rs: 52 → 45. Số chỗ tự mã hoá tham số: 44 → 35.
- Đột biến:
  - M1: ghim 1-1 dùng `call_get_payload` → test quét đỏ.
  - M3: `encoded_get_url` thiếu `&` → test đường dẫn đỏ.
  - M2: đổi đường dẫn `oneone/list` trong `chat.rs`. Ban đầu đột biến này **lọt**, vì test quét chưa ghim đường dẫn. Đã siết test để ghim host và đường dẫn từng lời gọi; chạy lại thì M2 đỏ.

Phản biện độc lập (subagent, chỉ đọc `git diff`):
- Gói tin giống từng byte ở cả 9 lời gọi; thứ tự `encoded_params` rồi `common_params` như cũ.
- Ghim tin giữ phong bì thô là đúng: lỗi giả sẽ hoàn tác cờ ghim (`pin_tracker.settle(Err)`) và mời bấm lại.
- `list_board_topics`: sửa được lỗi xoá cờ ghim tại máy khi giải mã hỏng.
- Không có cơ chế tự gửi lại cho `MessagePinResult`, `PollVoted`, `BoardPinsUpdated`.
- Không lộ bí mật mới: câu lỗi `ApiError::Decrypt` ghi vào `board_trace.log` không chứa khoá hay bản rõ. Dòng `eprintln` verbose in tới 200 byte bản rõ không còn.
- R10: `board_post_json` mang `#[allow(dead_code)]`, mà ratchet cho `dead_code` là 0. Bỏ hàm này làm sạch luôn.
- Ghi nhận, không sửa trong đợt này:
  - Bỏ ghim có thể dùng `call_get_sent` để giao diện khớp máy chủ hơn. Tôi giữ "thành lỗi" cho nhất quán với thu hồi và xoá phía tôi ở P7d: không có nguy cơ trùng, và lần làm mới bảng tin sau sẽ đồng bộ lại.
  - Bỏ ghim thất bại vẫn hiện câu "Không ghim được…". Đây là lỗi câu chữ có từ trước.
  - Ghim với phong bì thô cho `topic_id` rỗng, nên lần bỏ ghim sau không trúng chủ đề nào. Lỗi này có từ trước.

Khác với kế hoạch: không có. Còn 35 chỗ chưa chuyển.
