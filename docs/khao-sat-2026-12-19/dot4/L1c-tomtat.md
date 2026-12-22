# Tóm tắt lát L1c: phân loại lỗi đăng nhập (U10)

**Nhánh:** `feat/dot4-l1c-login-error`, tách từ `origin/main` `a369a77`. Không phụ thuộc #26 hay #27.

Làm theo phương án B trong `thiet-ke-loi-dang-nhap.md`, với các quyết định của chủ dự án ngày 2026-12-21:
- chỉ dùng mã lỗi đã biết;
- không động tới QR;
- phần chi tiết kỹ thuật chỉ ghi vào log, kèm nút sao chép;
- được sửa 3 test neo vào mã cũ.

## Thay đổi

**`src/login_error.rs` (mới, hàm thuần)**
- Kiểu `LoginFailureKind` gồm: `Network`, `ServerUnavailable`, `RateLimited`, `ProtocolOutdated`, `AccountInfoMissing`, `Rejected { code }`, `Unknown`.
- `LoginFailure { kind, detail }` có ba hàm: `classify(&anyhow::Error)`, `account_info_missing()`, `message()`.
- Thứ tự phân loại:
  1. Có `SessionError` ở bất kỳ tầng nào trong chuỗi lỗi:
     - mã 18060/18022 → `ProtocolOutdated`;
     - mã khác → `Rejected { code }`.
  2. Có `reqwest::Error` thoả `is_connect`, `is_timeout` hoặc `is_request` → `Network`.
  3. Còn lại thì xét dòng ngoài cùng:
     - `HTTP 429` → `RateLimited`;
     - `HTTP 5xx` → `ServerUnavailable`;
     - mọi trường hợp khác → `Unknown`.
- `detail` lấy từ `session::format_transport_error`: có cả chuỗi nguyên nhân, URL đã được che. Chuỗi bị cắt còn tối đa 300 ký tự, cắt theo `chars()`.

**`src/login.rs`**
- Mã lỗi ẩn trong phong bì đã giải mã nay đi qua `Session::check_api_error` và trả về `SessionError`. Trước đây là `anyhow!("login error …")`.
- Hai thứ đổi theo:
  - chữ in ra ở CLI đổi từ "login error" thành "server error";
  - khi thiếu `error_message`, chữ mặc định là "unknown".
- Không đụng mã hoá hay chữ ký: dòng này chạy sau `maybe_decrypt`.

**`src/gui/worker.rs`**
- Gửi `LoginFailed(LoginFailure::classify(&e))`.
- Ghi log `password login failed: <kind>: <detail>`.
- `report_login_info_missing` gửi `LoginFailure::account_info_missing()`.
- Câu "Đang xác thực tài khoản…" chuyển thành hằng `AUTHENTICATING_STATUS`.

**`src/gui.rs`**
- `GuiEvent::LoginFailed(LoginFailure)`. Khung báo lỗi hiện `failure.message()`, tức "tiêu đề. gợi ý", toàn tiếng Việt.
- Nút **"Sao chép chi tiết kỹ thuật"** chép `detail` vào bộ nhớ tạm. Nút chỉ hiện khi đủ ba điều kiện:
  - không còn đang đăng nhập;
  - `detail` khác rỗng;
  - `login_status_msg` vẫn đúng là câu của lỗi này.

  Điều kiện thứ ba giúp nút **tự biến mất** khi một chỗ khác (QR, "Đang kết nối…", hay `modals.rs:11519`) ghi đè hoặc xoá `login_status_msg`. Vì vậy **không phải sửa `modals.rs`**.
- Câu "Đang xác thực tài khoản…" còn đọng trên dòng trạng thái được xoá khi đăng nhập thất bại.
- Không còn chuỗi `"Lỗi đăng nhập: {err}"`.

## Kiểm thử

**`tests/login_error_classify.rs`** (mới, 7 ca, không mạng), kiểm các điểm sau:
- bảng mã sang loại, kể cả khi lỗi bị bọc trong `.context()`;
- mã ẩn đi qua `check_api_error`, và `login.rs` không còn `bail!("login error`;
- các dòng HTTP 5xx, 429, 404; lỗi AES;
- `from_parts` cho ca mạng;
- một lỗi builder thật của `reqwest`, dựng mà không cần mạng: phải ra `Unknown`, và nguyên nhân vẫn nằm trong `detail`;
- `detail` đã che `zpw_sek`, `imei`, `password`, và bị cắt theo ký tự;
- mọi loại lỗi đều có tiêu đề và gợi ý tiếng Việt, không lẫn chữ tiếng Anh, không chứa `detail`;
- test đọc nguồn GUI và worker.

**Sửa test có sẵn** (đã được duyệt):
- `tests/login_lock_regressions.rs`:
  - `:90` nay neo `LoginFailure::account_info_missing()`;
  - `:111` nay neo `classify(&e)` và `LoginFailed(failure)`, giữ nguyên yêu cầu gửi qua `send_login_event`;
  - `:91` không đổi và vẫn đạt.
- `tests/login_attempt_regressions.rs`: dựng `LoginFailure` thay cho chuỗi, giữ nguyên ý nghĩa.
- `tests/account_reset_regressions.rs` không cần sửa: chuỗi neo `GuiEvent::LoginFailed(` vẫn còn.

**Bằng chứng đỏ trước khi sửa:** `L1c-red.txt` (module chưa có).

## Kết quả

| Bước | Kết quả | Tệp |
|---|---|---|
| `check_invariants.py` | 0 vi phạm | `L1c-invariants.txt` |
| `cargo test --locked --no-fail-fast` | 1872 đạt / 0 lỗi / 14 bỏ qua | `L1c-test.txt` |
| `cargo clippy --all-targets -D warnings` | đạt trên Linux và `x86_64-pc-windows-gnu` | `L1c-clippy.txt` |

## Ghi log ở bản thường (Q-L1c-1: chủ dự án trả lời CÓ)

Trong lần đầu của L1c, `crate::logger::log_error` chỉ ghi khi chạy `--dev`/`-v`, và chỉ ghi vào bộ nhớ. Vì vậy ở bản thường, phần chi tiết không được lưu ở đâu.

Bổ sung trong cùng PR #29:
- **`logger::log_login_failure(line)`** ghi một dòng vào `login_errors.log` trong thư mục dữ liệu, cạnh `ui_slow.log`.
  - Ghi ở mọi bản, kể cả bản thường.
  - Tệp lớn hơn 256 KB thì bị xoá và ghi lại từ đầu.
  - Phần ghi tệp nằm ở hàm `append_login_failure_to(path, line)`, để test được với thư mục tạm.
- **`LoginFailure::log_line()`** tạo dòng log tiếng Anh: `password login failed: <kind>: <detail>`.
  - Trước khi ghi, dòng này được che thêm một lần các giá trị đứng sau `zpw_sek`, `zpw_enk`, `zcid`, `zcid_ext`, `password`, `passw`, `cookie`, `signkey`, `token`, `imei`, `secret_key`, khi có `=` hoặc `:` theo sau.
  - Lý do: chữ do máy chủ trả về không chắc đã sạch. URL đã được che từ trước qua `format_transport_error`.
- **Worker gọi ghi log ở cả hai đường lỗi:** lỗi xác thực và lỗi thiếu thông tin tài khoản.
- **Test:**
  - che bí mật ngay trong câu chữ, không chỉ trong URL;
  - ghi thêm dòng vào tệp và xoay vòng khi quá cỡ;
  - test quét nguồn xác nhận cả hai đường đều ghi log.

**Sửa CI Windows:** test quét nguồn đọc tệp có `\r\n` trên checkout Windows. Nay test chuẩn hoá xuống dòng, giống `login_lock_regressions.rs`.

## Chưa kiểm được

- **Chưa chạy app thật**, nên chưa có ảnh chụp màn hình. Phiên cloud không có tài khoản Zalo. Hai việc cần chủ dự án làm trên Windows:
  - nhập sai mật khẩu, hoặc tắt mạng rồi đăng nhập, để xem khung báo lỗi và nút sao chép;
  - đồng thời bắt gói tin để làm L3.
- **Mã lỗi cho sai mật khẩu, captcha và khoá tài khoản** vẫn rơi vào loại "Máy chủ từ chối đăng nhập (mã N)", cho tới khi có bằng chứng trong `docs/re-notes/` (lát L3).
