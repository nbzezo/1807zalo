# Thiết kế: bộ phân loại lỗi đăng nhập (U10)

Đợt 4, chỉ thiết kế, chưa sửa mã sản phẩm. Nền mã: `origin/main` = `ee6107f`.

## 0. Tóm tắt

- Chuỗi thô `"Lỗi đăng nhập: {err}"` (`src/gui.rs:7166`) **chỉ xuất hiện ở đăng nhập bằng mật khẩu**.
- QR, phiên hết hạn và chuyển tài khoản đều có sự kiện và câu chữ riêng, phần lớn đã là tiếng Việt cố định.
- Lỗi đi tới chuỗi đó thuộc 8 nguồn (bảng ở mục 1.2). Ba nguồn hay gặp trong thực tế là:
  - lỗi mạng (tiếng Anh, kiểu `error sending request: … dns error …`);
  - `HTTP 5xx from …`;
  - mã lỗi máy chủ (`server error 18060: …`, `login error 18022: …`).
- **Đề xuất:** phương án B.
  - Phân loại ngay trong worker, nơi còn giữ `anyhow::Error`, nên ép kiểu (downcast) được.
  - Gửi sang GUI một giá trị có kiểu: `LoginFailure { kind, detail }`.
  - GUI hiện tiêu đề và gợi ý cố định bằng tiếng Việt cho từng loại. Phần chi tiết kỹ thuật đã che URL chỉ nằm trong mục "Chi tiết" thu gọn và trong log.
- **Kèm một sửa nhỏ ở `login.rs`:** mã lỗi ẩn trong phong bì đã giải mã phải trả về `SessionError`, thay vì `anyhow!("login error …")`. Sửa này không đụng luồng mã hoá hay ký.
- **Hạn chế lớn nhất:** trong repo **không có mã lỗi nào đã được xác minh** cho các ca sai mật khẩu, cần captcha, hay tài khoản bị khoá.
  - Vì vậy bộ phân loại chỉ nhận ra chắc chắn: lỗi mạng (kết nối, hết giờ), máy chủ lỗi (HTTP 5xx), giới hạn tần suất (HTTP 429) và giao thức (18060/18022, đã ghi trong `re-notes`).
  - Mã 18012 và 600/-102 chưa có bằng chứng cho riêng `loginByPasswv2`. Hai mã này cùng mọi mã khác rơi vào loại "Máy chủ từ chối đăng nhập", kèm mã số.
  - Muốn có câu "Sai mật khẩu" thì cần bắt gói tin thật (câu hỏi Q1).

## 1. Kiểm kê mã hiện tại

### 1.1 Đường gọi

```text
GUI: nút Đăng nhập (tab Mật khẩu)                gui.rs:12684-12697
  → crate::login_attempt::ATTEMPTS.invalidate(); WorkerCmd::LoginPassword { phone, pass }
worker.rs:8333  LoginPassword
  → StatusUpdate("Đang xác thực tài khoản…")       worker.rs:8344 (không gắn attempt)
  → login::login_by_password(&mut s, phone, pass, "VN")   login.rs:152-206
       Err(e) → send_login_event(ticket, LoginFailed(e.to_string()))   worker.rs:8484-8490
       Ok → get_login_info
              lỗi/không có data → report_login_info_missing   worker.rs:1360-1373
                 (câu cố định "Không lấy được thông tin tài khoản từ máy chủ…")
GUI: accept_login_attempt_event (bỏ sự kiện của lượt cũ)   gui.rs:890-901
  → GuiEvent::LoginFailed(err) → login_status_msg = format!("Lỗi đăng nhập: {err}")   gui.rs:7164-7167
  → vẽ ở tab Mật khẩu, khung màu nguy hiểm               gui.rs:12622-12648
```

- `GuiEvent::LoginFailed(String)` được khai báo ở `gui.rs:989`.
- `e.to_string()` chỉ lấy **lớp ngoài cùng** của lỗi, không lấy chuỗi nguyên nhân.

### 1.2 Các nguồn lỗi đi tới `err`

| # | Nguồn | Chuỗi người dùng đang thấy (sau "Lỗi đăng nhập: ") | Kiểu lỗi | Tiếng Việt? |
|---|---|---|---|---|
| 1 | Mã hoá AES (`crypto::encode_aes`, `param_cipher`) | `AES-256 padding failed`, `Invalid AES key length…` | anyhow chuỗi | Không. Thực tế không xảy ra. |
| 2 | Mạng (`Session::send`, `format_reqwest_error_chain`) | `error sending request: client error (Connect): dns error: …`, `… operation timed out` | anyhow chuỗi; `reqwest::Error` ở chuỗi nguyên nhân | Không |
| 3 | Đọc thân phản hồi (`resp.text().await?`) | `error decoding response body` | `reqwest::Error` | Không |
| 4 | HTTP không phải 2xx (`session.rs:1972`; cùng mẫu ở `:1837`) | `HTTP 503 Service Unavailable from id.zalo.me/api/login/loginByPasswv2 (123 bytes)` | anyhow chuỗi | Không |
| 5 | `error_code` ở phong bì ngoài (`session.rs:1983-1999`) | `server error 18060: Invalid encryption protocol (from …)` | `SessionError` (ép kiểu được) | Chữ của máy chủ |
| 6 | `error_code` trong phong bì đã giải mã (`login.rs:196-200`) | `login error 18022: Invalid Signature` | anyhow chuỗi, **không ép kiểu được** | Không |
| 7 | `getLoginInfo` thất bại | câu cố định tiếng Việt (lỗi gốc bị bỏ, chỉ ghi log) | — | Có |
| 8 | Privacy Guard chặn URL | giả `error_code 0`, sau đó rơi vào #7 | — | Có |

Mã lỗi Zalo đã biết (`docs/re-notes/01_login.md` §5, `docs/KHAC_PHUC_SU_CO.md` §1):
- `18060`: giao thức mã hoá không hợp lệ. Mật khẩu chưa hề được kiểm, nên **không** có nghĩa là sai mật khẩu.
- `18022`: chữ ký sai.
- `18012`: với `reqqr` là giới hạn tần suất; với `pc-status` là "đã quét, chưa xác nhận".
- `600` / `-102`: phiên hết hạn.
- `114`: tham số sai.
- `429`: gọi quá dày.
- **Chưa có mã nào cho sai mật khẩu, captcha hay khoá tài khoản.** Re-notes §8 ghi captcha là `[U]`; trường `cptch_*` luôn gửi rỗng.

### 1.3 Những chỗ đã có phân loại (để dùng lại, không làm trùng)

| Chỗ | Phân loại | Ghi chú |
|---|---|---|
| `session::SessionError`, `SessionStatus::from_error` (`session.rs:907-988`) | theo mã: 600/-102 → hết hạn; khác → không xác định | ép kiểu từ `anyhow::Error` |
| `Session::should_failover_candidate` (`session.rs:1614-1631`) | lỗi mạng (ép kiểu `reqwest::Error`) với lỗi nghiệp vụ | |
| `api_call::ApiError` (`api_call.rs:45-95`) | NotLoggedIn / Transport / Decrypt / Rejected / Api | không dùng cho đăng nhập |
| `account_manager::switch_error_text` (`account_manager.rs:655-660`) | lời từ chối có câu riêng; lỗi còn lại → câu chung | mẫu "câu cố định cho người dùng, chi tiết vào log" |
| `gui::format_qr_error_summary` (`gui.rs:11600-11628`) | dò chuỗi con: giới hạn / hết hạn / khác → (tiêu đề, gợi ý, chi tiết) | mẫu giao diện tiêu đề + gợi ý cho lớp phủ QR |

### 1.4 Test đang neo vào mã này

Các test này phải cập nhật nếu đổi kiểu sự kiện. **Chủ dự án cần duyệt việc sửa test có sẵn.**

- `tests/login_lock_regressions.rs`:
  - `:111` tìm đúng chuỗi nguồn `GuiEvent::LoginFailed(e.to_string())` trong nhánh `LoginPassword`;
  - `:85` đòi `report_login_info_missing` gửi `GuiEvent::LoginFailed(`;
  - `:90` đòi hàm đó chứa câu "Không lấy được thông tin tài khoản". Nếu câu chuyển sang `title()` trong `login_error.rs`, khẳng định này vỡ: phải sửa test, hoặc giữ câu ấy trong worker làm chú thích hoặc hằng;
  - `:91` cấm `{e}` và `to_string()` trong hàm đó.
- `tests/login_attempt_regressions.rs:204-229`: dựng `GuiEvent::LoginFailed("sai".into())` và so chuỗi.
- `tests/account_reset_regressions.rs:55`: dùng `"GuiEvent::LoginFailed("` làm mốc kết thúc của nhánh `LoginSuccess` trong `gui.rs`, nên nhánh `LoginFailed` phải vẫn đứng sau.
- **Không** có test nào khẳng định chuỗi `"Lỗi đăng nhập:"`.

### 1.5 Rủi ro lộ bí mật (hiện trạng)

- Lỗi mạng đã được che URL:
  - `format_reqwest_error_chain` gọi `redact_urls_in_text`, che các khoá `password`, `zpw_sek`, `zpw_enk`, `cookie`, `params`, `imei`, …;
  - `without_url()` bỏ URL khỏi `reqwest::Error`.
- HTTP lỗi chỉ in host và path. Số điện thoại và mật khẩu không bao giờ nằm trong `err`.
- Còn hở:
  - `error_message` của máy chủ được in nguyên văn, không giới hạn độ dài;
  - danh sách che chưa có `zcid`, `zcid_ext` và `code` (mã chờ QR);
  - lỗi QR nhúng tới 200 ký tự thân phản hồi.

Những chỗ này nằm ngoài phạm vi U10, nhưng thiết kế dưới đây không làm chúng tệ hơn: chi tiết vẫn đi qua `redact_urls_in_text`, và được cắt độ dài.

## 2. Phương án

### Loại lỗi đề xuất (dùng chung cho cả hai phương án)

| `LoginFailureKind` | Nhận biết | Tiêu đề (UI) | Gợi ý (UI) |
|---|---|---|---|
| `Network` | có `reqwest::Error` trong `err.chain()` **và** `is_connect() \|\| is_timeout() \|\| is_request()` | Không kết nối được máy chủ Zalo | Kiểm tra mạng, Proxy/VPN hoặc tường lửa rồi thử lại. |
| `ServerUnavailable` | HTTP 5xx | Máy chủ Zalo đang bận hoặc gặp sự cố | Vui lòng thử lại sau ít phút. |
| `RateLimited` | HTTP 429 (tách chuỗi `HTTP 429`) | Đăng nhập quá nhiều lần | Vui lòng đợi một lúc rồi thử lại. |
| `ProtocolOutdated` | mã 18060, 18022 | Phiên bản ứng dụng chưa tương thích với máy chủ | Hãy cập nhật ứng dụng hoặc dùng đăng nhập bằng mã QR. |
| `AccountInfoMissing` | nguồn #7/#8 (thay câu cố định hiện có) | Không lấy được thông tin tài khoản | Vui lòng thử đăng nhập lại. |
| `Rejected { code }` | mọi `error_code` khác 0 còn lại | Máy chủ từ chối đăng nhập (mã {code}) | Kiểm tra số điện thoại và mật khẩu, hoặc dùng đăng nhập bằng mã QR. |
| `Unknown` | còn lại: HTTP 4xx khác, `reqwest::Error` loại decode/body/builder, lỗi AES (#1), … | Đăng nhập không thành công | Vui lòng thử lại hoặc dùng đăng nhập bằng mã QR. |

- Mọi câu đều tiếng Việt, cố định, nằm trong mã, theo hợp đồng ngôn ngữ của `AGENTS.md`.
- **Không** có loại "phiên hết hạn" cho đăng nhập mật khẩu. Hiện câu "Phiên đăng nhập đã hết hạn" ngay lúc đang đăng nhập dễ gây khó hiểu. Hơn nữa, 600/-102 chưa từng được ghi nhận ở `loginByPasswv2`, nên các mã này rơi vào `Rejected { code }`.
- Vì đăng nhập mật khẩu hiện gặp 18022 khi thử thật (re-notes §5), gợi ý "dùng đăng nhập bằng mã QR" có mặt ở các loại không phải lỗi mạng.

### Phương án A: phân loại chuỗi ở GUI (giống `format_qr_error_summary`)

- Giữ nguyên `LoginFailed(String)`. Thêm hàm thuần `classify_login_error_text(&str) -> (LoginFailureKind, detail)`, dò các chuỗi con `server error 18060`, `login error `, `HTTP 5`, `error sending request`, `dns error`, `timed out`, …
- GUI hiện tiêu đề và gợi ý; chuỗi gốc vào mục "Chi tiết".
- **Chi phí:** khoảng 120 dòng cùng test thuần; không đổi kiểu sự kiện; không sửa test cũ.
- **Rủi ro:**
  - Phụ thuộc vào câu chữ tiếng Anh của `reqwest`/`hyper`, có thể đổi khi nâng phiên bản thư viện mà không ai hay.
  - Mã ẩn (#6) phải tách bằng chuỗi.
  - Thêm một bộ dò chuỗi thứ hai bên cạnh bộ dò của QR.

### Phương án B (đề xuất): phân loại có kiểu trong worker

1. `src/login_error.rs` (mới, thuần, không I/O):
   ```rust
   pub enum LoginFailureKind { Network, ServerUnavailable, RateLimited, ProtocolOutdated,
                               AccountInfoMissing, Rejected { code: i64 }, Unknown }
   pub struct LoginFailure { pub kind: LoginFailureKind, pub detail: String }
   pub fn classify(err: &anyhow::Error) -> LoginFailure;          // ép kiểu, rồi mới dò chuỗi
   impl LoginFailure { pub fn title(&self) -> String; pub fn hint(&self) -> &'static str; }
   ```
   Thứ tự nhận biết:
   - `downcast_ref::<SessionError>()`: phân loại theo mã (18060/18022 → `ProtocolOutdated`; mọi mã khác → `Rejected { code }`).
   - Có `reqwest::Error` trong `err.chain()` với `is_connect()`, `is_timeout()` hoặc `is_request()` → `Network`.
     - Các `reqwest::Error` loại decode, body hay builder không tính là lỗi mạng; chúng rơi vào `Unknown`.
   - Chuỗi ngoài cùng bắt đầu bằng `HTTP 5` → `ServerUnavailable`; bắt đầu bằng `HTTP 429` → `RateLimited`.
     - Đây là chỗ tách chuỗi duy nhất còn lại; xem bước 2.
   - Còn lại → `Unknown`.

   `detail` lấy từ `session::format_transport_error(&err)`, hàm này cho cả chuỗi nguyên nhân và đã che URL. Sau đó cắt còn 300 ký tự **theo `chars()`**, không cắt theo byte, để không vỡ ký tự UTF-8 và không gây panic (R1).
   - Detail chỉ dùng để ghi log, và để hiện khi người dùng mở "Chi tiết" (xem Q4).
   - Detail không bao giờ là câu chính.
2. `login.rs:196-200`: thay đoạn tự kiểm `error_code` bằng `Session::check_api_error(resp)?` (`session.rs:2057`), hàm này đã trả `SessionError`.
   - Thông điệp mặc định khi thiếu `error_message` đổi từ `""` thành `"unknown"`.
   - Bước này không đụng mã hoá hay chữ ký: dòng này chạy **sau** `maybe_decrypt`, còn payload, `signkey` và cipher giữ nguyên. Vì vậy không cần bằng chứng `re-notes`.
   - Tác động phụ cần ghi nhận:
     - CLI (`main.rs:534`, lỗi in qua `?`) đổi chữ từ `login error …` thành `server error …`.
     - `login_by_password_v1` (`login.rs:131`) vẫn tạo lỗi dạng chuỗi; nếu muốn thì sửa cùng.
     - `SessionStatus::from_error` sẽ trả `Expired` cho 600/-102 thay vì `Unreachable`. Hiện không ai gọi hàm này trên đường đăng nhập.
   - Tuỳ chọn: thêm kiểu `HttpStatusError { status, host_path }` cho `session.rs:1970` để bỏ nốt việc tách chuỗi `HTTP 5`. Kiểu này giữ nguyên `Display`, nhưng đụng một hàm dùng chung cho mọi API, nên đề xuất để ở bước sau.
3. `GuiEvent::LoginFailed(String)` → `GuiEvent::LoginFailed(LoginFailure)`:
   - `worker.rs:8488` gửi `LoginFailed(login_error::classify(&e))` và ghi log `detail`;
   - `report_login_info_missing` gửi `LoginFailure { kind: AccountInfoMissing, detail: String::new() }`.
     - Dùng `String::new()`, không dùng `"".to_string()`, vì `tests/login_lock_regressions.rs:91` cấm chuỗi `to_string()` trong hàm này.
4. GUI (`gui.rs:7164`, khung tab Mật khẩu `gui.rs:12622-12648`):
   - Thêm trường `login_failure: Option<LoginFailure>` bên cạnh `login_status_msg`.
     - **Mọi chỗ ghi hoặc xoá `login_status_msg` cũng phải xoá `login_failure`.** Nếu không, thẻ lỗi cũ sẽ còn hiện cạnh trạng thái QR. Các chỗ đó là:
       - `gui.rs:7295` (QR: `login_status_msg = qr_status`);
       - `gui.rs:12686` ("Đang kết nối…");
       - `gui.rs:12930` và `gui.rs:12949`;
       - `modals.rs:11519`.
     - `modals.rs` đang được phiên khác sửa. Để khỏi đụng tệp đó, gói việc xoá vào một hàm `clear_login_feedback()`. Phiên đó chỉ cần đổi một dòng khi gộp; nếu chưa đổi kịp, thêm một chỗ kiểm phụ trong `gui.rs`: `login_failure` chỉ hiện khi `login_status_msg` rỗng.
   - Vẽ tiêu đề và gợi ý, cùng một dòng "Chi tiết" thu gọn (chọn chép được) khi `detail` khác rỗng.
   - Xoá `status_msg` cũ "Đang xác thực tài khoản…". Đây là lỗi nhỏ có sẵn: câu này còn đọng lại sau khi đăng nhập thất bại.
   - Màu và cỡ chữ lấy từ palette và `TextRole` (R13, R14).
   - **Không** đụng `src/gui/modals.rs`: chỗ `modals.rs:11519` chỉ xoá `login_status_msg`, giữ nguyên.

- **Chi phí:** khoảng 200 dòng mã và 150 dòng test. Sửa 3 test có sẵn (mục 1.4): đổi chuỗi neo sang `GuiEvent::LoginFailed(login_error::classify(&e))` và dựng `LoginFailure` trong `login_attempt_regressions.rs`.
- **Rủi ro:**
  - Đổi kiểu một biến thể `GuiEvent` (`gui.rs:903`, enum này không có `#[derive]`). Rủi ro thấp: chỉ có 2 chỗ gửi và 1 chỗ nhận.
  - `LoginFailure` phải `pub` và được xuất qua `lib.rs`, vì test dùng `zalo_rust::gui::GuiEvent`. Nên derive thêm `Debug, Clone, PartialEq` để test so được giá trị.

### So sánh

| | A (chuỗi ở GUI) | B (có kiểu ở worker) |
|---|---|---|
| Đúng khi nâng `reqwest` | dễ sai | đúng (ép kiểu) |
| Mã ẩn 18022 | tách chuỗi | ép kiểu sau sửa `login.rs` |
| Sửa test cũ | không | 3 tệp |
| Chạm `login.rs` | không | 1 dòng (kiểu lỗi) |
| Dùng lại cho QR sau này | khó | `classify` dùng được cho `qr::*` khi các lỗi đó đổi sang `SessionError` |

**Chọn B.**
- Phần dò chuỗi còn lại chỉ là `HTTP 5`, gói trong một hàm có test.
- QR giữ `format_qr_error_summary` như hiện nay. Gộp QR là việc sau (câu hỏi Q3).

## 3. Kế hoạch test (`tests/login_error_classify.rs`, không mạng)

1. **Bảng mã → loại:** `SessionError::new(code, msg)` với các mã 18060, 18022 → `ProtocolOutdated`; 18012, 429, 600, -102, 114, 99999 → `Rejected { code }`, giữ nguyên mã.
2. **Mã ẩn:** `Session::check_api_error(json!({"error_code":18022,"error_message":"Invalid Signature"}))` (hàm thuần, không mạng) rồi `classify` → `ProtocolOutdated`; thiếu `error_message` thì detail chứa `unknown`.
3. **Mạng:** dựng một `reqwest::Error` thật mà không cần mạng: `reqwest::Client::new().get("http://[::1").build()` cho ra lỗi builder. Bọc lỗi đó trong `anyhow` cùng `.context(...)`, rồi kiểm:
   - kết quả là `Unknown`, vì lỗi builder không phải lỗi mạng;
   - `detail` vẫn chứa nguyên nhân bên trong, nhờ duyệt `chain()`.

   Muốn có ca `Network` thật thì phải tách hàm thuần `classify_parts(is_reqwest_connect: bool, …)` và test hàm đó. Không mở kết nối nào, kể cả tới localhost.
4. **HTTP:** `anyhow!("HTTP 503 Service Unavailable from h/p (10 bytes)")` → `ServerUnavailable`; HTTP 429 → `RateLimited`; HTTP 404 → `Unknown`.
5. **Che bí mật:** lỗi chứa `https://h/p?zpw_sek=AAA&imei=BBB&password=CCC` → `detail` không còn `AAA`, `BBB`, `CCC`; detail dài 10 KB bị cắt ≤ 300 ký tự.
6. **Ngôn ngữ:** với mọi `LoginFailureKind`, `title()` và `hint()` khác rỗng, không chứa từ tiếng Anh trong danh sách chặn (`error`, `failed`, `server`, `HTTP`), và không chứa `{`.
7. **Không còn chuỗi thô, xoá đủ chỗ:**
   - Test nguồn: mọi chỗ trong `gui.rs` gán `login_status_msg` thì cũng gọi `clear_login_feedback()` hoặc xoá `login_failure`.
   - Test nguồn trong `login_lock_regressions.rs`:
   - `gui.rs` không còn `"Lỗi đăng nhập: {err}"`;
   - nhánh `LoginPassword` gửi `LoginFailed(login_error::classify(&e))`.
8. **Lượt cũ:** sửa `login_attempt_regressions.rs` để dựng `LoginFailure` và giữ nguyên ý nghĩa (lượt cũ bị bỏ, lượt hiện tại được hiện).
9. Chạy `scripts/check_invariants.py` (R1, R13, R14), `cargo clippy --all-targets -D warnings` và toàn bộ `cargo test`.

## 4. Câu hỏi cần chủ dự án quyết

- **Q1. Bắt gói tin thật:** có thể bắt (theo `docs/re-notes/`) phản hồi của `loginByPasswv2` khi sai mật khẩu, khi bị đòi captcha và khi tài khoản bị khoá không?
  - Không có số liệu này thì loại `Rejected` chỉ hiện "Máy chủ từ chối đăng nhập (mã N)", không nói được "Sai mật khẩu".
  - **Cảnh báo:** cố ý nhập sai mật khẩu trên tài khoản thật có thể khoá tài khoản hoặc bật captcha. Nên dùng tài khoản thử.
  - Gói bắt được chứa số điện thoại, IMEI và cookie. Phải che hết trước khi đưa vào `docs/re-notes/`, theo quy định `AGENTS.md`.
  - Đề xuất: làm B trước với bảng mã đã biết; bổ sung mã khi có bằng chứng.
- **Q2. Sửa test:** đồng ý sửa 3 test có sẵn (mục 1.4) để theo kiểu sự kiện mới không?
- **Q3. Phạm vi QR:** gộp lỗi QR vào cùng bộ phân loại ngay đợt này, hay để sau?
  - Đề xuất: để sau. `format_qr_error_summary` đã cho câu tiếng Việt, và lỗi QR còn kèm thân phản hồi cần che thêm.
- **Q4. Hiện chi tiết kỹ thuật:** chi tiết thường là tiếng Anh (`error sending request…`). Nếu hiện cho người dùng thì lệch hợp đồng ngôn ngữ của `AGENTS.md` ("chuỗi lỗi hiển thị là tiếng Việt"). Chọn một trong hai:
  - (a) chấp nhận ngoại lệ: mục "Chi tiết kỹ thuật" thu gọn, nhãn tiếng Việt, nội dung giữ nguyên văn;
  - (b) chỉ ghi vào log, kèm nút "Sao chép chi tiết kỹ thuật" để người dùng gửi hỗ trợ.
  - Đề xuất (b).
- **Q5. `HttpStatusError`:** thêm kiểu lỗi có cấu trúc cho `HTTP {status}` trong `Session::send` (hàm dùng chung) ngay đợt này, hay để sau?
  - Đề xuất: để sau. B vẫn đúng nhờ một hàm tách chuỗi có test.

## 5. Quyết định chủ dự án 2026-12-21

Chủ dự án trả lời "theo đề xuất" (qua phiên rà soát tiến độ).

- **Q1: chủ dự án tự bắt gói tin thật** bằng tài khoản thử trên Windows.
  - Che bí mật trước khi lưu, đặt bằng chứng ở `docs/re-notes/` theo `AGENTS.md`.
  - **Chưa làm** phần cần mã lỗi mới (sai mật khẩu, captcha, khoá tài khoản) cho tới khi có bằng chứng.
  - Phương án B được làm với bảng mã đã biết.
- **Q2: đồng ý sửa 3 tệp test neo mã cũ**, gồm cả các mốc `:90` và `:91`.
- **Q3: QR để sau.**
- **Q4: "Chi tiết" tiếng Anh chỉ ghi vào log**, kèm nút "Sao chép chi tiết kỹ thuật". Không hiện thẳng cho người dùng.
- Q5 (`HttpStatusError`): không có quyết định riêng. Theo đề xuất là để sau.
