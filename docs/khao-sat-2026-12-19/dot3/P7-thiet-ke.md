# P7 – Hàm gọi API thống nhất (thiết kế, lát đầu)

## Hiện trạng

- 81 chỗ ngoài `session.rs` tự gọi `encoded_params`, tự ghép URL, tự gọi `get`/`post_form`, rồi `maybe_decrypt`. Có 89 chỗ giải mã.
- `maybe_decrypt` **nuốt lỗi giải mã**: thất bại thì trả nguyên phong bì thô. Người gọi thường chỉ thấy "không có dữ liệu" mà không biết lý do.
- Mỗi người gọi tự kiểm `error_code` theo một kiểu. Một chỗ (`get_friend_social_profile`) còn đưa **toàn bộ phản hồi đã giải mã** vào chuỗi lỗi (dữ liệu hồ sơ có thể lọt vào log).
- `post_encoded_checked` và `get_encoded_checked` đã có nhưng không ai dùng. Lý do: chúng đặt `params` ở cuối URL, trong khi nhiều endpoint có tham số sau `params` (ví dụ `&os=8`). Dùng chúng sẽ đổi gói tin.

## Lát làm trong đợt này

1. Mô-đun thuần `src/api_call.rs`:
   - `ApiError { NotLoggedIn, Transport, Decrypt, Rejected { code, message }, Api { code, message } }`. `Rejected` là phong bì thô có mã khác 0 mà `send` từ chối; `Api` là mã khác 0 trong phần đã giải mã, với `is_auth()` dùng chung bảng mã của `SessionError`;
   - `encoded_get_url(base, path, common, enc, tail)` trả `{base}{path}?{common}&params={enc}{tail}`;
   - `encoded_post_url(base, path, common)`;
   - `open_envelope(resp, key)` giải mã giống hệt `maybe_decrypt` (cùng `crypto::decode_aes`, cùng khoá, cùng điều kiện bỏ qua). Khác ở chỗ giải mã hỏng hoặc kết quả không phải JSON thì thành `ApiError::Decrypt`, và `error_code` khác 0 thì thành `ApiError::Api`.
2. `Session::call_get(base, path, body, tail)` và `Session::call_post(base, path, body)`. Hai hàm này chỉ ghép các bước có sẵn: `encoded_params`, `get`, `post_form`, `open_envelope`. Lỗi `anyhow` từ `send` được phân loại: có `SessionError` bên trong thì thành `Rejected`, còn lại thành `Transport`.
3. Chuyển **một nhóm**: bốn lời gọi hồ sơ mạng xã hội trong `feed.rs` (`me-v2`, `getprofiles`, `avatar-list`, `getprofiles/v2`), giữ đúng ngữ nghĩa cũ:
   - `me-v2`: mọi lỗi thì sang đường dự phòng (như cũ);
   - `getprofiles`: lỗi mạng trả lỗi ngay (như `?` cũ); lỗi nghiệp vụ hoặc giải mã thì sang batch v2 (như cũ);
   - `avatar-list`, batch v2: lỗi mạng trả lỗi (như cũ); lỗi nghiệp vụ hoặc giải mã cho danh sách rỗng hoặc bỏ lô đó (như cũ, vì trước đây phân tích phong bì lỗi luôn ra rỗng).

**Gói tin không đổi:** URL, thứ tự tham số, thân form, khoá và thuật toán đều giống từng byte. Test so `encoded_get_url` với đúng chuỗi `format!` cũ.

## Không làm (lý do)

- Một điểm xử lý hết hạn phiên có kiểm dấu tài khoản, và xô token theo tài khoản. Hai việc này đụng vòng lặp worker và luồng đăng nhập lại; cần đổi người gọi ở `worker.rs` (thuộc vùng P8 và nhóm A/B). `ApiError::is_auth()` là móc để làm bước đó sau.
- 77 lời gọi còn lại, chủ yếu ở `chat.rs`, sẽ chuyển dần theo từng nhóm.

## Tự phản biện

- **Đổi giao thức hoặc mã hoá?** Không. Cùng `encoded_params` và `decode_aes`; `param_cipher.rs` và `sync_v2_crypto.rs` không đụng tới.
- **Rò bí mật?** Lỗi `Transport` chỉ giữ chuỗi lỗi của `send` (đã cắt query bằng `url_host_and_path`). Lỗi `Decrypt` không chứa bản rõ. Đồng thời bỏ việc đưa phản hồi vào chuỗi lỗi.
- **Migration DB, chuyển tài khoản, kết quả cũ đến muộn, chặn luồng giao diện:** không liên quan, vì không đổi người gọi phía giao diện.
- **Kiểm thử không mở mạng:** chỉ test hàm thuần, và quét mã nguồn để chắc `feed.rs` không còn gọi `maybe_decrypt` trong nhóm đã chuyển.

## Phản biện độc lập (subagent, chỉ đọc mã)

| # | Phát hiện | Xử lý |
|---|---|---|
| 1 | Gói tin (URL, thứ tự tham số, form, khoá): giống từng byte. | Đạt. |
| 2 | `open_envelope` giống `maybe_decrypt` khi giải mã thành công hoặc được bỏ qua. Khác ở chỗ giải mã hỏng thành lỗi; bỏ các dòng `eprintln!` verbose (có in tới 200 ký tự bản rõ). | Đạt; bỏ in bản rõ là có lợi. |
| 3a | `Rejected` tới người gọi dưới dạng `anyhow(ApiError)`, nên `SessionStatus::from_error` sẽ coi mã 600 hoặc -102 là "không tới được" thay vì "hết phiên". Hiện chưa người gọi nào bị ảnh hưởng. | Sửa. `ApiError::into_anyhow` giữ `SessionError`. Có test mới. |
| 3b | `me-v2`/`getprofiles` trước đây đòi `error_code == 0`; bản mới nhận cả phong bì thiếu mã. | Sửa. `has_zero_code` giữ đúng điều kiện cũ. Có test mới. |
| 3c | Giải mã hỏng: trước đây trả hồ sơ rỗng (`Ok`); nay chuyển sang đường dự phòng, có thể kết thúc bằng `Err`. Batch v2 nay bỏ lô lỗi thay vì có thể thêm hồ sơ rác. | Chấp nhận. Đây chính là mục tiêu "giải mã thất bại là lỗi". |
| 4 | Rò dữ liệu: không còn `{dec}` trong chuỗi lỗi. | Đạt. |
| 5 | Lỗi `encoded_params` (mã hoá hỏng) bị gắn nhãn `NotLoggedIn`. Kết quả vẫn là `Err` như cũ. | Ghi nhận; nhãn chính xác hơn để làm khi chuyển nhóm sau. |
