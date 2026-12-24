# Nghiệm thu NOTES_PLAN

Ngày: 17/12/2026. Kế hoạch gốc: [NOTES_PLAN.md](NOTES_PLAN.md). Bằng chứng chi tiết và giới hạn: [IMPLEMENTATION_PROGRESS.md](IMPLEMENTATION_PROGRESS.md).

## Kiểm tra tự động

- [x] Kiểm thử tách tài khoản, nhãn dùng chung, Notes/Task, nguồn hội thoại, bản sao tệp, rollback/retry và dọn sau lần tham chiếu cuối.
- [x] Kiểm thử kỳ ngày/tuần/tháng, ngày cuối tháng, khoảng lịch hẹn nửa mở, trạng thái riêng kỳ và giao nhận nhắc lịch theo loại mục/tài khoản/token.
- [x] Phản hồi GitHub giả, stable/beta, thiếu mô tả, một thông báo mỗi phiên bản/lần chạy, bỏ qua/thủ công và cache ngoại tuyến.
- [x] Full suite mã cuối P32: exit 0; 97 targets 890 passed 0 failed 1 ignored (benchmark bỏ qua có chủ ý). Một lượt trước đó có một test đo thời gian (`location_map_integration`, ngưỡng 500 ms) trượt ở 654 ms; chạy riêng lại đạt 5/5, mã và test này không đổi. Log `target/p32-full-tests-4.log`.
- [x] Clippy toàn repo (`--all-targets -D warnings`): exit 0. Log `target/p32-clippy-final.log`.
- [x] R1–R14, `git diff --check` và `cargo build --locked` trên mã cuối P32.

Kiểm thử dùng SQLite trong bộ nhớ, thời gian/dữ liệu giả và tệp tạm; không đọc phiên đăng nhập thật, không gọi máy chủ Zalo/GitHub.

## Nghiệm thu Windows (P32, 17/12/2026)

**Môi trường cô lập.** Bản debug của mã này chạy với `--data-dir` riêng, hai tài khoản và hội thoại giả, APPDATA/TEMP/USERPROFILE riêng. HTTP(S) proxy và WebSocket trỏ vào `127.0.0.1:9` (cổng chết). Script ghi lại mọi socket của tiến trình: chỉ có `127.0.0.1:9`, không có kết nối ngoài trong các lượt đã kiểm tra. Không chạm ứng dụng, profile hoặc phiên thật.

Thao tác qua UI Automation và thông điệp gửi riêng cho cửa sổ thử. Phần lớn lượt sau chạy trên một desktop Windows riêng. Một số ảnh giao diện và thao tác chạy trước các sửa đổi cuối; những gì sửa sau đó đã được chạy lại đúng phần liên quan.

Ký hiệu: [x] đã thấy chạy đúng; [~] đạt một phần, phần thiếu ghi ngay trong dòng; [ ] chưa kiểm chứng native.

- [x] Sáng/tối, hai thanh điều hướng, cửa sổ hẹp và thấp. Notes dưới Nhật ký, dưới Cloud khi tắt Nhật ký; Task dưới Notes. Form không che nút Lưu/Hủy/Đóng.
- [~] Tab, vòng focus, Ctrl+S, Esc từng lớp, xác nhận bỏ bản nháp và trả focus: đạt. Chưa thử lỗi lưu thật và Shift+Tab ở native.
- [~] @ bằng Enter/Tab, "@" đơn, tên tiếng Việt nhiều từ, @All và hai thẻ liên tiếp trong nhóm, Shift+Enter: đạt. Chưa thử: chọn bằng chuột, chọn thành viên nhóm (danh sách cần máy chủ), Ctrl+Enter, bộ gõ IME thật, gửi tin tới máy chủ.
- [~] Popup nhắc lịch không giành focus, chỉ mở sau khi bấm: đạt. Popup tin nhắn đến liên tiếp chưa thử (cần tin từ máy chủ).
- [~] Hộp chọn nhiều ảnh của Windows, xem trước, mở ảnh lớn và đóng: đạt. Chưa thử: kéo thả, dán từ clipboard (không đụng clipboard của người dùng), khóa/đổi tài khoản giữa lúc chép.
- [~] Tệp lịch sử: tìm Unicode, nhiều tệp trùng tên, Tìm tiếp, gắn vào ghi chú, "Mở tin nhắn" mở đúng hội thoại: đạt. Chưa thử tin đã thu hồi và liên kết album ở native.
- [x] Task/Lịch hẹn: người và nhóm trùng tên, gỡ riêng, checklist, ngày giờ sai, giờ kết thúc trước giờ bắt đầu, lặp hằng ngày, hoàn thành một kỳ, hai lịch chồng giờ, xem Ngày/Tuần/Tháng.
- [~] Nhắc Notes/Task đúng giờ (trễ dưới 1 giây), chờ khi khóa app hoặc tắt thông báo, hiện đúng một lần sau mở khóa, bật lại hoặc khởi động lại: đạt. Chưa thử khi đang ẩn dưới khay (desktop thử không có khay) và lỗi ACK thật.
- [x] Khởi động lại và chuyển A→B→A: ghi chú, công việc, nhãn, tệp và cài đặt Nhật ký đúng từng tài khoản; B không thấy dữ liệu của A.
- [~] Kiểm tra cập nhật khi mất mạng báo lỗi rõ; "Có gì mới" báo chưa có dữ liệu: đạt. Chưa thử native: có bản mới, Để sau/Bỏ qua, nâng cấp thành công/thất bại (địa chỉ GitHub cố định, chỉ có test tự động).
- [x] Tương phản đo trên ảnh chụp: chữ chính 9,7–16,8:1. Nhãn phụ tối 5,7:1; nhãn phụ sáng đo 4,3:1 do khử răng cưa, màu gốc trong bảng màu đạt 4,6:1.
- [x] Khi rảnh, tắt Nhật ký, bản debug, đo 92 giây: CPU 2,2% một nhân, RAM 23–27 MB (riêng tư 54 MB), không ghi đĩa, đọc khoảng 72 KB/giây do mở cơ sở dữ liệu kiểm tra nhắc lịch. Số này đo với dữ liệu nhỏ, chưa đại diện cho tài khoản lớn hoặc bản release.

## Giới hạn cần giữ khi đánh giá

- Chọn người/nhóm dùng danh bạ và nhóm hiện có trong catalog `threads`; lịch sử tệp chỉ tìm dữ liệu đã lưu trên máy, không tải toàn bộ máy chủ. Metadata nested/imported chưa được xác minh có thể chỉ hiện tên chung.
- Không atomic giữa SQLite và filesystem/OS display với external writer. Dọn chỉ ứng viên đã biết, không quét/xóa nguồn; directory replacement race và orphan sau crash vẫn còn.
- Codec đồng bộ không ngắt giữa chừng. Preview giữ tối đa24 texture/editor; đây không phải giới hạn tổng RAM/GPU.
- Nhắc lịch có pending/ACK bền vững và retry, không bảo đảm exactly-once nếu crash sau hiển thị trước ACK. Receipt native là handle/visibility flag, chưa chứng minh pixel đã hiện hoặc người dùng đã thấy.
- Bảng/catalog vẫn có các bước O(N); sticky activation và pending lỗi kéo dài có thể trì hoãn mục sau.
- Popup nhắc lịch là cửa sổ phụ nên trình đọc màn hình không đọc được nút trong đó (giới hạn của eframe 0.38: chỉ cửa sổ chính có AccessKit).

Mã của kế hoạch đã xong và mọi kiểm tra tự động đạt. Chưa đánh dấu toàn bộ kế hoạch là đã nghiệm thu, vì các phần ghi "chưa thử" ở trên cần máy chủ, bộ gõ, khay hoặc clipboard thật.
