# Hướng dẫn lấy mã lỗi đăng nhập thật (cho lát L3)

## Mục đích

Hiện chưa biết `loginByPasswv2` trả mã lỗi nào trong ba trường hợp:
- sai mật khẩu;
- máy chủ đòi captcha;
- tài khoản bị khoá.

Mục đích là lấy bằng chứng (evidence) về các mã này và lưu vào `docs/re-notes/`, theo yêu cầu của `AGENTS.md`. Khi có bằng chứng, L3 sẽ thêm câu tiếng Việt riêng cho từng trường hợp. Trong lúc chờ, cả ba hiện câu chung: "Máy chủ từ chối đăng nhập (mã N)".

## An toàn trước khi bắt đầu

- **Chỉ dùng tài khoản thử**, không dùng tài khoản thật. Nhập sai mật khẩu nhiều lần có thể làm máy chủ:
  - bật captcha;
  - khoá tài khoản tạm thời.
- Mỗi trường hợp chỉ thử **1–3 lần**, cách nhau vài phút. Ghi lại thời điểm và số lần đã thử.
- Không đưa vào tài liệu, commit hay tin nhắn những thứ sau:
  - số điện thoại, mật khẩu;
  - IMEI, cookie, `zpw_sek`, `zpw_enk`;
  - nội dung `session.json`, URL còn nguyên tham số.

## Cách 1 (khuyến nghị): dùng chính app

Cách này cần bản có PR #29 (L1c). Không cần proxy hay chứng chỉ.

App tự giải mã phong bì phản hồi của máy chủ, rồi phân loại lỗi. Nút **"Sao chép chi tiết kỹ thuật"** chép phần chi tiết đã che URL. Chi tiết có dạng:

```text
server error <mã>: <câu của máy chủ>
```

Nếu máy chủ trả lỗi ở phong bì ngoài, chi tiết kèm thêm `(from <máy chủ>/<đường dẫn>)`.

Các bước:

1. Dựng và chạy bản release có PR #29. Đăng xuất nếu đang đăng nhập.
2. Mở tab **Mật khẩu**. Nhập số điện thoại của tài khoản thử và một **mật khẩu sai**, rồi bấm Đăng nhập.
3. Khung báo lỗi hiện câu tiếng Việt. Bấm **"Sao chép chi tiết kỹ thuật"**, rồi dán vào một tệp nháp.
4. Lặp lại cho các trường hợp sau, nếu gặp:
   - captcha: thường xuất hiện sau vài lần sai;
   - tài khoản bị khoá;
   - đúng mật khẩu nhưng chưa xác thực thiết bị.
5. Kiểm tra lần cuối: trong phần đã chép **không có** số điện thoại, IMEI hay tham số URL. App đã che sẵn, nhưng vẫn phải tự đọc lại.

Lưu ý:
- Mỗi lần đăng nhập thất bại, app cũng ghi một dòng vào **`login_errors.log`** trong thư mục dữ liệu, cạnh `settings.json`. Dòng có dạng `[giờ unix] password login failed: Rejected { code: N }: server error N: …`.
  - URL và các cặp khoá=giá trị bí mật đã được che.
  - Có thể lấy thẳng dòng này thay cho dùng nút sao chép.
- Khi chạy `--dev`, chế độ verbose của `Session::send` có thể in thân yêu cầu ra console. Với đường `--v1`, thân này chứa **mật khẩu dạng thô**. **Đừng** dùng `--dev`, `--dump` hay `--dump-raw` cho việc này.

## Cách 2: bắt bằng proxy

Chỉ dùng cách này khi cần xem phản hồi của app Zalo PC chính hãng, để so sánh với app của mình.

- Làm theo `docs/re-notes/capture.md` (mitmproxy hoặc Fiddler, lọc `loginByPasswv2`).
- Cần lấy **phản hồi**, không phải URL của yêu cầu.
- Phản hồi của `loginByPasswv2` thường là một khối dữ liệu đã mã hoá, nên mã lỗi nằm bên trong và cần giải mã. Vì vậy cách 1 đơn giản hơn nhiều.

## Định dạng lưu bằng chứng

Tạo tệp mới `docs/re-notes/46_login_error_codes.md`. Đặt trong `docs/re-notes/`, **không** đặt ở thư mục `re-notes/` gốc, vì luật R11 cấm thư mục đó. Tệp theo khuôn sau:

```markdown
# 46 — Mã lỗi loginByPasswv2 (bắt trên tài khoản thử)

Ngày bắt: 2026-12-__ · Bản app: <commit> · Cách: nút "Sao chép chi tiết kỹ thuật" (L1c)
Nhãn: [O] quan sát trực tiếp, [I] suy luận, [U] chưa rõ.

| Tình huống | Số lần thử trước đó | Chi tiết đã che (nguyên văn) | Nhãn |
|---|---|---|---|
| Sai mật khẩu, lần 1 | 0 | server error <mã>: <câu> | [O] |
| Sai mật khẩu, lần 3 | 2 | … | [O] |
| Bị đòi captcha | … | … | [O] |
| Tài khoản bị khoá | … | … | [O] |

Ghi chú: điều kiện xuất hiện (sau mấy lần, trong bao lâu), câu tiếng Việt đề xuất cho từng mã.
```

Khi đã có tệp này, cloud làm L3:
- thêm loại mới vào `LoginFailureKind`, ví dụ `WrongCredentials` và `CaptchaRequired`;
- thêm câu tiếng Việt và test cho từng loại.
