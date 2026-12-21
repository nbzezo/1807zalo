Việc: P7 đợt 4 – nhóm gửi tin và trạng thái qua lời gọi chung
Nhánh: perf/dot3-p7d
Tệp đã đổi:
- src/api_call.rs: thêm `open_sent_payload`. Hàm này giải mã như `open_payload`, nhưng khi giải mã hỏng thì trả lại phong bì thô, đúng như `Session::maybe_decrypt` cũ.
- src/session.rs: thêm `call_post_sent(base, path, body)`. Gói tin dựng giống `call_post_payload` (`{base}{path}?{common}`, thân `params={enc}`); phần mở phản hồi dùng `open_sent_payload`.
- src/chat.rs: 11 hàm, 15 lời gọi, chuyển sang lời gọi chung:
  - `send_typing` → `call_post_payload` (host `conversation`, giữ nguyên phần bỏ `/` cuối như cũ).
  - `send_typing_indicator`, `send_seen_v2` → `call_post_payload_at` (nhãn `group` / `chat` không đổi).
  - `delete_message_for_me` (2 nhánh), `recall_message` → `call_post_payload`.
  - `send_reaction` → `call_post_sent` (host `reaction.api.zaloapp.com` không đổi).
  - `send_message_with_client_id`, `send_group_message_with_client_id`, `send_quote_message_with_client_id` (2 nhánh), `send_sticker_with_client_id` (2 nhánh), `send_link_message_guarded` (2 nhánh) → `call_post_sent`.
  - Host truyền nguyên như mã cũ: `&s.domains.group` không bỏ `/` cuối; nhánh chọn host chat giữ nguyên; thu hồi giữ phần bỏ `/` cuối của nó. Phần kiểm mã lỗi và câu thông báo riêng của từng hàm giữ nguyên.
  - Không làm (để đợt sau): `send_attachment_in_layout`, `send_voice_message`, `upload_video_thumbnail`, `parse_link_metadata`.

Quyết định về giải mã hỏng cho từng hàm. Đây là trường hợp máy chủ trả HTTP thành công, phong bì ngoài không có mã lỗi khác 0, nhưng `data` không giải mã được:

Lý do phải giữ hành vi cũ ở các hàm gửi:
- `outgoing::failure_state` coi mọi lỗi không phải `reqwest` và không phải "HTTP 5xx" là `Failed`, tức chắc chắn chưa gửi. Lỗi `ApiError::Decrypt` rơi vào nhóm này; test `a_decrypt_error_would_read_as_a_certain_failure` chứng minh điều đó.
- Khi đó tin hiện "Lỗi gửi" và cho bấm gửi lại (`can_retry`). Hộp thư đi ghi `Failed`. Liên kết được phép rơi xuống gửi văn bản (`link_fallback_allowed`). Trích dẫn rơi xuống gửi văn bản thường với bất kỳ lỗi nào. Luồng sửa tin báo `ResendFailed` và trả nội dung về ô soạn.
- Mà máy chủ gần như chắc chắn đã nhận tin, nên mọi đường trên đều có thể làm tin bị trùng.

| Hàm | Giải mã hỏng | Lý do |
|---|---|---|
| `send_message_with_client_id` | giữ cũ: trả phong bì thô, coi là thành công | Hộp thư đi, hẹn giờ, trả lời tự động, sửa tin, gửi lại tay: nếu thành lỗi có thể gửi trùng |
| `send_group_message_with_client_id` | giữ cũ | như trên |
| `send_quote_message_with_client_id` (2 nhánh) | giữ cũ | nếu thành lỗi, hàm tự gửi lại bản văn bản thường, tức trùng ngay |
| `send_sticker_with_client_id` (2 nhánh) | giữ cũ | `SendFailed` / `Failed` cho phép gửi lại |
| `send_link_message_guarded` (2 nhánh) | giữ cũ | `link_fallback_allowed` sẽ cho gửi thêm bản văn bản, tức trùng ngay |
| `send_reaction` | giữ cũ | Zalo cộng dồn lượt thả cảm xúc. Báo "thất bại" giả có thể khiến người dùng bấm lại và bị tính hai lần (phản biện nêu, đã đổi) |
| `recall_message` | thành lỗi | Không gửi trùng: gửi lại lệnh thu hồi là vô hại. Trong luồng sửa tin, lỗi làm dừng ở `RecallFailed` (`next_step` → `Stop`), không gửi bản thay thế; nội dung mới vẫn giữ trong ô soạn |
| `delete_message_for_me` (2 nhánh) | thành lỗi | Xoá phía tôi làm lại không hại; khi lỗi, dòng tại máy chưa bị xoá |
| `send_typing`, `send_typing_indicator`, `send_seen_v2` | thành lỗi | Kết quả bị bỏ qua (`let _ =` trong worker; `api_mcp` chỉ ghi nhật ký) |

Kiểm thử đã thêm: tests/api_call_send_regressions.rs (4 ca):
- `send_paths_match_the_hand_built_ones`: đường dẫn của 16 endpoint (gồm 2 của cảm xúc) và 4 đường dẫn có dự phòng giống từng byte với chuỗi `format!` cũ.
- `a_send_answer_that_does_not_decrypt_stays_the_raw_envelope`: giải mã hỏng trả phong bì thô; giải mã được trả phần bên trong, kể cả mã lỗi bên trong.
- `a_decrypt_error_would_read_as_a_certain_failure`: ghi lại vì sao hàm gửi không được trả `ApiError::Decrypt`.
- `the_send_group_uses_the_shared_call`: quét 11 hàm:
  - không còn `maybe_decrypt(`, `encoded_params(`, `.post_form(`, `.post_endpoint_form(`;
  - số lời gọi chung đúng theo từng nhánh;
  - hàm gửi tin không dùng `call_post_payload*`.
  - Có `.replace("\r\n", "\n")`.

Kết quả:
- Đỏ trước: P7d-red.txt. Lần 1 không biên dịch vì chưa có `open_sent_payload`. Lần 2, khi đã có hàm đó, test quét đỏ.
- invariants 0 vi phạm; clippy sạch; cargo test 1715 đạt, 0 lỗi, 10 bỏ qua (P7d-*.txt).
- Số chỗ tự giải mã ngoài session.rs: 67 → 52. Số chỗ tự mã hoá tham số: 59 → 44.
- Đột biến, cả 3 đều bị test bắt:
  - M1: `open_sent_payload` trả `Null` khi giải mã hỏng → `a_send_answer_…` đỏ.
  - M2: `send_message_with_client_id` dùng `call_post_payload` → test quét đỏ.
  - M3: `encoded_post_url` thiếu `?` → `send_paths_…` đỏ.
- Môi trường: phiên cloud phải cài thêm `libasound2-dev`, `libgtk-3-dev`… (giống bước cài của CI) mới build được.

Phản biện độc lập (subagent, chỉ đọc `git diff`):
- Gói tin giống từng byte cho cả 15 lời gọi: host, đường dẫn, `?{common}`, `params={enc}`, nhãn dự phòng. `encoded_params` nay chạy sau bước chọn host. Bước đó chỉ so chuỗi, lỗi vẫn là "no session key yet", nên không đổi gì.
- `open_sent_payload` khớp `maybe_decrypt` ở cả 8 nhánh: không có `data`, `data` không phải chuỗi, rỗng, bắt đầu bằng `{`, khoá rỗng, giải mã hỏng, giải mã ra không phải JSON, giải mã ra JSON.
- Không có đường gửi trùng mới. Hàng đợi hẹn giờ, hộp thư đi, sửa tin và chú thích ảnh hành xử như cũ.
- Thay đổi người dùng thấy (chỉ khi giải mã hỏng), đã chấp nhận:
  - Thu hồi báo "Thu hồi thất bại" dù máy chủ có thể đã thu hồi; tin còn hiện cho tới khi socket báo thu hồi. Sửa tin dừng ở `RecallFailed` thay vì gửi bản thay thế.
  - Xoá phía tôi: tin còn hiện, làm lại được.
- Đã xử lý theo phản biện:
  - chuyển `send_reaction` sang giữ hành vi cũ;
  - gộp `else { if … }` ở nhãn dán;
  - sửa doc comment của `open_sent_payload` (`send` coi thiếu mã là 0).
- Ghi nhận, không sửa trong đợt này:
  - Nhánh lỗi giải mã của thu hồi không còn dòng `log_error("chat::recall_message")`, chỉ còn `gui::recall`.
  - Các dòng `eprintln` ở chế độ verbose của `maybe_decrypt` không còn. Một trong số đó in một phần bản rõ, nên bỏ đi lại tốt hơn.

Sửa thêm sau phản biện, theo yêu cầu chủ dự án: trích dẫn tự gửi lại văn bản thường
- Trước đây, khi gửi trích dẫn gặp **bất kỳ** lỗi nào, hàm tự gửi lại bản văn bản thường, kể cả khi hết giờ chờ, mất kết nối hay máy chủ lỗi 5xx sau lúc máy chủ có thể đã nhận. Như vậy tin có thể bị trùng. Lỗi này có từ trước, không do đợt này.
- Nay hàm chỉ gửi bản văn bản khi `outgoing::link_fallback_allowed` cho phép, giống liên kết: máy chủ đã từ chối, hoặc yêu cầu chưa rời máy (gồm cả trường hợp tin được trích dẫn chưa có mã máy chủ). Khi không chắc, hàm trả lỗi gốc; worker ghi `DeliveryUnknown` và không tự gửi lại.
- Test: `a_quote_falls_back_to_text_only_after_a_certain_failure` trong `tests/send_queue_regressions.rs`, đã thấy đỏ trước khi sửa (thiếu điều kiện chặn).
- Doc comment của `link_fallback_allowed` (`src/outgoing.rs`) nay nói rõ áp dụng cho cả trích dẫn; logic không đổi.

Khác với kế hoạch: `send_reaction` giữ hành vi cũ (ban đầu định để thành lỗi). Còn 44 chỗ chưa chuyển.
