# Đăng ký Google Drive cho ứng dụng

Dành cho người phát hành 1807zalo. Chỉ làm một lần; người dùng chỉ cần đăng nhập Google của họ. Tên mục trên trang của Google có thể thay đổi.

Dùng một tài khoản Google riêng cho ứng dụng và bật xác minh 2 bước. **Không gắn thẻ thanh toán** vào dự án.

## 1. Tạo dự án và bật Drive

1. Mở <https://console.cloud.google.com/projectcreate>, đặt tên dự án rồi bấm **Create**.
2. Mở <https://console.cloud.google.com/apis/library/drive.googleapis.com>, chọn đúng dự án và bấm **Enable**.
3. Để dùng được **Nhập từ Google** (danh bạ), mở <https://console.cloud.google.com/apis/library/people.googleapis.com> và cũng bấm **Enable**. Không bật thì sao lưu Drive vẫn chạy, chỉ nút nhập danh bạ báo lỗi 403.

## 2. Khai báo ứng dụng

Mở <https://console.cloud.google.com/auth/overview> và bấm **Get started**:

| Ô | Điền |
|---|---|
| App name | Tên hiện khi người dùng đăng nhập. Tránh chữ "Zalo" vì Google có thể từ chối tên chứa thương hiệu khác |
| User support email | Email của tài khoản này |
| Audience | **External** |
| Contact information | Email nhận thông báo của Google |

Sau đó:

- **Branding**
  - Application home page: `https://nbzezo.github.io/1807zalo/google-drive.html`
  - Privacy policy link: `https://nbzezo.github.io/1807zalo/privacy.html`
  - Authorized domains: `nbzezo.github.io`
- **Data Access → Add or remove scopes**: chọn `https://www.googleapis.com/auth/drive.file`, và `https://www.googleapis.com/auth/contacts.readonly` nếu bật nhập danh bạ. Hai quyền được xin riêng, ở hai lần đăng nhập khác nhau. Quyền xem danh bạ có thể buộc ứng dụng qua bước xác minh của Google; trước khi được duyệt, người dùng có thể thấy cảnh báo ứng dụng chưa xác minh. Trang chính sách riêng tư cũng phải nêu việc đọc danh bạ.
- **Audience → Test users**: thêm email Google sẽ dùng để thử.

Nếu đổi tên ứng dụng, sửa tên trong `ctdozlite_landing/google-drive.html` cho khớp trước khi gửi duyệt.

## 3. Tạo mã kết nối

1. Mở <https://console.cloud.google.com/auth/clients>, bấm **Create client**.
2. Application type: **Desktop app**, rồi bấm **Create**.
3. Chép ngay **Client ID** và **Client secret**; Google có thể không hiện lại secret.

## 4. Lưu mã vào GitHub

Mở <https://github.com/nbzezo/1807zalo/settings/secrets/actions>, bấm **New repository secret** và tạo:

- `GOOGLE_CLIENT_ID`
- `GOOGLE_CLIENT_SECRET`

Không ghi hai mã này vào mã nguồn, issue hay khung chat. Bản phát hành tiếp theo sẽ có nút **Kết nối Google Drive**; bản tự biên dịch không có hai biến môi trường này sẽ ẩn nút.

## 5. Mở cho mọi người

Ở chế độ Testing, chỉ người dùng thử đăng nhập được và phải kết nối lại sau 7 ngày. Khi đã thử xong, vào **Audience → Publish app**, rồi gửi duyệt thương hiệu ở **Branding** nếu Google yêu cầu. Google có thể đòi xác minh quyền sở hữu trang web qua Search Console.
