# Đo hiệu năng lặp lại

Chạy trên cùng máy, cùng bản dựng release và cùng cấu hình nguồn điện. Đóng các tác vụ nặng khác trước khi so sánh.

## Lịch sử và tìm kiếm

Chạy lệnh sau ba lần và lưu đầu ra để so sánh các bản dựng.

    cargo test --release --locked --test performance_baseline -- --ignored --nocapture

Bài đo tạo 10.000 tin nhắn giả trong SQLite RAM, chạy làm nóng năm lần rồi đo 20 lần tải 100 tin và tìm kiếm 100 kết quả. Đầu ra tính bằng microsecond. Phép đo không truy cập phiên đăng nhập hoặc mạng. Đây là phép đo đường lưu trữ, chưa gồm ổ đĩa và vẽ giao diện.

## CPU và RAM khi chờ trên Windows

Mở ứng dụng, chờ đồng bộ xong và giữ nguyên trạng thái cửa sổ giữa các lần đo. Lấy PID của ứng dụng và chạy lệnh sau, thay 12345 bằng PID thực tế.

    powershell -File scripts/measure-idle.ps1 -TargetProcessId 12345 -Seconds 30

CPU được tính theo một lõi. RAM là Working Set, lấy mẫu mỗi giây. Chạy ba lần trong cùng trạng thái đăng nhập và dữ liệu. Không đưa session, nội dung chat hoặc token vào kết quả đo.

Chưa có kết quả đo ứng dụng thực tế được ghi nhận trong tài liệu này.

## Mốc kiểm tra ngày 16/12/2026

Đã chạy bài đo trên Windows với profile test/debug, SQLite RAM và 10.000 tin giả. Một lượt chạy, 20 mẫu sau làm nóng.

| Phép đo | Trung vị | Nhỏ nhất | Lớn nhất |
|---|---|---|---|
| Tải 100 tin | 1.841 ms | 0.955 ms | 6.549 ms |
| Tìm kiếm 100 kết quả | 61.599 ms | 41.284 ms | 82.121 ms |

Lệnh đã chạy là `cargo test --locked --test performance_baseline -- --ignored --nocapture`.
Mở cơ sở dữ liệu trống mất 7,093 ms. Đây là số đo debug để xác minh công cụ và ghi mốc ban đầu, chưa phải kết quả release hoặc phép so sánh trước/sau tối ưu. Chưa đo CPU/RAM của ứng dụng đang đăng nhập.
