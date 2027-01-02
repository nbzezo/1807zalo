# Changelog

Mọi thay đổi đáng chú ý của `1807zalo` (trước đây là `ctdozlite`) được ghi nhận tại tệp này theo chuẩn [Keep a Changelog](https://keepachangelog.com/vi/1.1.0/) và [Semantic Versioning](https://semver.org/).
Xem thêm quy ước tại [ADR 0003 — Chính sách Changelog & Release Notes](docs/adr/0003-changelog-policy.md).

## [Unreleased]

### Thêm mới

- **Tóm tắt nhóm bằng AI**: Nút "Tóm tắt nhóm" trong Workspace nhóm nay chạy thật. Ứng dụng gửi 30 tin gần nhất, ghi chú và thống kê của nhóm tới mô hình AI bạn đã cấu hình, rồi hiện bản tóm tắt ngay dưới nút, kèm tên mô hình đã trả lời và nút sao chép.

### Sửa lỗi

- **Cấu hình mô hình AI đã lưu nay có tác dụng**: Trợ lý AI chạy bằng `--agent` và lệnh `/sum` trước đây bỏ qua Base URL, API key và tên model nhập trong Cài đặt → Tiện ích. Nếu chỉ nhập Base URL mà thiếu tên model, ứng dụng báo thiếu thay vì gửi nội dung tới địa chỉ khác. Biến môi trường `CTDOZ_*` vẫn được ưu tiên.

## [0.34.0] - 2027-01-01

Nút "+" mới trên ô nhập tin nhắn để tạo bình chọn, gửi danh thiếp, nhắc hẹn chung và số tài khoản. Có thêm mã QR của bạn, sửa thông tin cá nhân và ảnh đại diện, danh sách thiết bị đang đăng nhập, lời mời và gợi ý kết bạn. Tập tin mở ngay bản có sẵn trên máy, hoặc mở bằng Google.

**Lỗi và giới hạn đã biết**

- "Mở bằng Google" mới được kiểm tra tự động với máy chủ giả lập, chưa thử với tài khoản Google thật.
- Tạo bình chọn, gửi danh thiếp, nhắc hẹn chung, số tài khoản, mã QR của tôi, thông tin cá nhân, danh sách thiết bị và gợi ý kết bạn mới được kiểm tra tự động với dữ liệu mẫu, chưa thử với tài khoản Zalo thật. Mã chuyển tiền chưa thử với ứng dụng ngân hàng.
- Zalo có thể không cho biết tên các máy đang đăng nhập, và ứng dụng không đăng xuất hộ máy khác được. Ẩn một gợi ý kết bạn chỉ có tác dụng trên máy này.
- Cơ sở dữ liệu được nâng lên phiên bản 24. Bản 0.33.1 trở về trước không mở được dữ liệu đã nâng cấp.

### Thêm mới

- **Tạo và kết thúc bình chọn**: Nút "+" mới trên ô nhập tin nhắn mở menu có mục Bình chọn trong nhóm. Chọn được lúc kết thúc, cho chọn nhiều, cho thành viên thêm phương án, ẩn kết quả và ẩn tên người bình chọn. Người tạo kết thúc bình chọn bằng nút "…" trên thẻ.
- **Gửi danh thiếp**: Chọn một hoặc nhiều người trong danh bạ, hoặc danh thiếp của chính bạn. Số điện thoại chỉ gửi kèm khi bạn bật lên.
- **Nhắc hẹn chung**: Cả nhóm hoặc cả hai người thấy nhắc hẹn và được báo khi đến giờ, lặp lại hằng ngày, hằng tuần hoặc hằng tháng. Người tạo sửa hoặc hủy ngay trên thẻ. "Danh sách nhắc hẹn" trong thông tin hội thoại gồm cả nhắc hẹn chung lẫn của riêng bạn.
- **Gửi số tài khoản ngân hàng**: Gửi tài khoản đã lưu trên Zalo của bạn hoặc thêm tài khoản mới. Thẻ có nút chép số và mã để quét bằng ứng dụng ngân hàng. Thẻ người khác gửi nhắc bạn so tên chủ tài khoản trước khi chuyển.
- **Mã QR của tôi**: Mở từ menu tài khoản để người khác quét kết bạn; chép, lưu hoặc gửi vào trò chuyện.
- **Thông tin cá nhân**: Đổi tên Zalo, lời giới thiệu, ngày sinh, giới tính và ảnh đại diện từ menu tài khoản. Ảnh mới chọn được phần muốn giữ, ảnh cũ dùng lại được.
- **Thiết bị đang đăng nhập**: Cài đặt, trang Tài khoản liệt kê điện thoại và các máy đang liên kết, kèm hướng dẫn khi thấy máy lạ.
- **Lời mời và gợi ý kết bạn**: Mục mới trong trang Danh bạ, có số lời mời đang chờ. Đồng ý, từ chối, kết bạn hoặc ẩn ngay trong danh sách.
- **Mở tài liệu bằng Google**: Mũi tên nhỏ cạnh nút "Mở" trên thẻ tập tin cho mở Word bằng Google Docs, Excel và CSV bằng Google Sheets, PowerPoint bằng Google Slides, còn PDF thì xem trên Google Drive. Ứng dụng tải một bản lên Google Drive của bạn, thư mục "Mở từ 1807zalo", rồi mở trong trình duyệt. Bản này không mã hóa như các bản sao lưu nên ứng dụng hỏi trước khi tải, trừ khi bạn chọn "Không hỏi lại". Thẻ hiện tiến độ và nút "Dừng". Lần sau bấm "Mở lại" là mở đúng bản đó, không tải thêm; "Xóa khỏi Drive" chuyển nó vào thùng rác của Drive. Sửa trên Google không làm đổi tập tin trong tin nhắn. Google Docs nhận tệp tới 50 MB, Sheets và Slides tới 100 MB.

### Thay đổi

- **Tin danh thiếp**: Thẻ gọn hơn, có nút "Nhắn tin" và một nút theo quan hệ với người đó: Gọi, Kết bạn hoặc Đồng ý. Bấm ảnh hoặc tên để xem trang cá nhân đầy đủ, bấm số điện thoại để sao chép. Danh thiếp cũ chưa rõ tài khoản thì ứng dụng tra theo số khi bạn bấm.

### Sửa lỗi

- **"Mở thư mục" không còn tạo thêm bản sao**: Nút trên thẻ tập tin và mục trong menu tin nhắn nhớ nơi bạn đã lưu tập tin cả sau khi khởi động lại ứng dụng, kể cả khi đã đổi tên lúc lưu. Chưa lưu nhưng ứng dụng đang giữ một bản (dòng "Giữ trên máy"), hoặc video đã xem, thì mở thư mục chứa bản đó. Chỉ khi máy không có bản nào mới tải về. Tập tin bạn gửi đi thì mở nơi chứa tập tin gốc.
- **"Mở" dùng bản có sẵn trên máy**: Bấm "Mở" trên thẻ tập tin (PDF, Word, Excel, PowerPoint…) thì mở ngay tập tin gốc bạn đã gửi hoặc bản bạn đã lưu, rồi mới tới bản ứng dụng đang giữ. Máy chưa có bản nào mới mở bằng trình duyệt như trước. Kho và mục tập tin trong thông tin hội thoại cũng vậy, không còn tải thêm một bản mỗi lần bấm.

## [0.33.1] - 2026-12-31

Bản sửa lỗi: tin đã đọc trên ứng dụng không còn bị điện thoại báo là chưa đọc.

**Lỗi và giới hạn đã biết**

- Bản sửa mới được kiểm tra tự động với dữ liệu mẫu, chưa thử với tài khoản Zalo thật.
- Dấu chưa đọc đặt trên điện thoại chỉ được lấy về khi đăng nhập và khi làm mới danh sách hội thoại.

### Sửa lỗi

- **Đã đọc trên ứng dụng nhưng điện thoại vẫn báo chưa đọc**: Trả lời nhanh từ popup góc màn hình nay cũng báo "đã xem" lên Zalo. Dấu chưa đọc đặt trên điện thoại được gỡ cả khi hội thoại đó đang mở sẵn. Khi mất mạng, xác nhận "đã xem" được thử lại trong khoảng 20 phút, và gửi lại khi bạn mở lại hội thoại.
- **Đánh dấu chưa đọc cho hội thoại đang mở**: Dấu không còn mất ngay trên ứng dụng trong khi điện thoại vẫn giữ. Dấu ở lại cả hai nơi cho tới khi bạn bấm vào hội thoại hoặc có tin mới.

## [0.33.0] - 2026-12-30

Tin đang trả lời nằm gọn trong khung soạn tin, bấm vào để tới tin gốc, Esc để hủy. Hội thoại không còn nhảy lên đầu sau khi xóa hoặc thu hồi tin. Tin vị trí và cách soạn ghi chú cũng gọn hơn.

**Lỗi và giới hạn đã biết**

- Các thay đổi của bản này mới được kiểm tra tự động và xem với dữ liệu mẫu trên Linux, chưa thử với tài khoản Zalo thật.

### Thay đổi

- **Khu vực đang trả lời**: Tin đang trả lời nằm ngay trong khung soạn tin, có vạch màu, tên người gửi và một dòng nội dung. Bấm vào để tới tin gốc, tin đó có viền màu trong hội thoại. Esc hoặc nút ✕ để hủy; chữ đã gõ vẫn giữ nguyên. Khi sửa tin nhắn cũng cùng kiểu này.
- **Tin nhắn vị trí**: Bản đồ tràn sát mép bong bóng, địa chỉ chỉ hiện một lần với số nhà in đậm. Tọa độ chỉ hiện khi không có địa chỉ; nút sao chép tọa độ vẫn còn. Bấm bản đồ để mở lớn.
- **Soạn ghi chú**: Enter xuống dòng trong khối đang viết, không tự tạo khối mới. Tạo khối bằng nút "+", "Thêm khối", Ctrl+Enter (Cmd+Enter trên macOS) hoặc "/". Danh sách và việc cần làm vẫn sang mục kế tiếp khi Enter. Mô tả công việc cũng theo cách này.
- **Lệnh "/" trong ghi chú**: Menu mở ngay tại dòng đang gõ, kể cả ở giữa khối nhiều dòng. Chỉ khi chọn một loại thì dòng đó mới thành khối.

### Sửa lỗi

- **Tên trong tag**: Người được tag hiện theo tên bạn đã lưu trong tin nhắn, phần trích dẫn và danh sách hội thoại. Người khác trong nhóm vẫn thấy tên Zalo.
- **Chọn cảm xúc**: Hàng cảm xúc không còn biến mất khi đi chuột chéo từ nút tim lên, hoặc khi lỡ đi quá một chút.
- **Xóa tin nhắn**: Hội thoại không còn nhảy lên đầu và ghi "Chưa có tin nhắn" sau khi xóa tin.
- **Thu hồi tin nhắn**: Thu hồi một tin cũ chưa được nạp không còn đẩy hội thoại lên đầu; tin gốc giữ nguyên giờ gửi.
- **Chọn nhiều tin nhắn**: Lăn chuột được trong lúc đang chọn tin để xóa.

## [0.32.1] - 2026-12-30

Bản sửa lỗi: trong nhóm, bấm vào tên hoặc ảnh của bất kỳ ai cũng mở được hồ sơ nhanh.

**Lỗi và giới hạn đã biết**

- Bản sửa mới được kiểm tra tự động với dữ liệu mẫu, chưa thử với tài khoản Zalo thật.

### Sửa lỗi

- **Mở hồ sơ nhanh**: Bấm vào tên của ai trong hội thoại cũng mở được hồ sơ; trước đây chỉ người ở tin đầu tiên trên màn hình phản hồi. Bấm vào ảnh đại diện cũng mở hồ sơ. Tin cũ thiếu mã người gửi được nhận ra qua các tin khác của cùng người đó. Nếu vẫn chưa biết là ai, hồ sơ nói rõ lý do thay vì để trống.

## [0.32.0] - 2026-12-30

Giao diện khung chat mới với tin nhắn hình viên thuốc và cảm xúc nằm gọn trong bong bóng. Bấm vào tên người gửi để nhắn tin, gọi hoặc kết bạn ngay. Hội thoại kết bạn cũ không còn nhảy lên đầu danh sách.

**Lỗi và giới hạn đã biết**

- Các thay đổi của bản này mới được kiểm tra tự động và xem với dữ liệu mẫu trên Linux, chưa thử với tài khoản Zalo thật.
- Hội thoại đã bị đẩy lên đầu từ trước vẫn giữ vị trí đó cho đến khi các hội thoại khác có tin mới hơn.
- Nếu bạn đã tự chọn màu nhấn hoặc màu bong bóng, màu đó vẫn được giữ ở nền sáng. Muốn dùng màu mới, bấm nút khôi phục mặc định cạnh từng màu trong Cài đặt.

### Thay đổi

- **Giao diện khung chat**: Tin nhắn hình viên thuốc, không viền; tin đến nền trắng, tin đi nền xanh tím nhạt, trên nền xám nhạt. Tên người gửi đứng trên tin và dùng một màu. Ô chat bo tròn, các nút công cụ nằm trên ô nhập.
- **Hồ sơ nhanh**: Bấm vào tên người gửi hoặc tên được tag sẽ mở hồ sơ có sẵn nút Nhắn tin, Gọi thoại, Gọi video và Nhắc tên. Hồ sơ cho biết hai bên đã là bạn bè chưa; nếu chưa thì có nút Kết bạn hoặc Đồng ý kết bạn.
- **Cảm xúc**: Cảm xúc của tin nhắn nằm trong bong bóng, ở góc dưới bên trái, kèm ảnh đại diện của những người đã thả; giờ gửi ở góc phải cùng hàng.
- **Tên được tag**: Tên người được tag trong tin nhắn in đậm theo màu nhấn.
- **Sự kiện trong khung chat**: Vào nhóm, rời nhóm, đổi tên và cuộc gọi đã kết thúc hiện thành một dòng có biểu tượng và giờ. Cuộc gọi có ghi âm, cuộc gọi nhỡ hoặc không thành vẫn có thẻ riêng.
- **Màu nhấn**: Mặc định chuyển từ xanh Zalo sang xanh tím, cả nền sáng và nền tối. Muốn dùng lại màu cũ, chọn "Zalo Blue" trong Cài đặt → Giao diện.
- **Tin chưa đọc và mục đang mở nổi rõ hơn**: Trong danh sách, tên hội thoại có tin chưa đọc hoặc đang mở được in đậm. Trên thanh điều hướng và hàng bộ lọc, mục đang mở được in đậm theo màu nhấn.
- **Con trỏ khi chuyển hội thoại**: Mở hội thoại khác thì con trỏ rời ô chat; bấm vào ô chat khi muốn viết. Bản nháp vẫn được giữ.

### Sửa lỗi

- **Thông báo kết bạn**: Hội thoại có dòng "đã trở thành bạn bè" hoặc lời mời kết bạn cũ không còn nhảy lên đầu danh sách mỗi khi mở ứng dụng hoặc kết nối lại.
- **Trỏ vào tên người gửi**: Không còn hiện ô "Xem thông tin…" che tin nhắn và nút thả cảm xúc.
- **Tag tên**: Gõ "@" tìm và hiện thành viên theo tên bạn đã lưu, tên Zalo vẫn tìm được. Khi gửi, tên trong tag đổi thành tên Zalo để tên bạn tự đặt không lộ ra nhóm.
- **Màu bong bóng ở nền tối**: Màu bong bóng sáng tự chọn trong Cài đặt không còn hiện trắng trên nền tối mà chuyển sang tông đậm. Link trong tin nhắn đọc rõ hơn.
- **Nút "Phân loại"**: Nút lọc theo nhãn tự rộng theo chữ, không còn bị cắt thành "Phân l…".

## [0.32.0-beta.3] - 2026-12-30

Bản thử nghiệm thứ ba của 0.32: hội thoại kết bạn cũ không còn nhảy lên đầu, tên được tag in đậm, cảm xúc nằm gọn trong bong bóng.

**Cách dùng thử**

1. Cài đè lên bản đang dùng rồi mở như bình thường. Dữ liệu và phiên đăng nhập giữ nguyên.
2. Để nhận bản thử nghiệm ngay trong ứng dụng, bật kênh Beta trong phần cập nhật của Cài đặt.

**Nên thử**

- Mở lại ứng dụng vài lần và xem các hội thoại có dòng "đã trở thành bạn bè" có đứng yên không.
- Thả cảm xúc trong nhóm, vào tin chữ, ảnh và tệp, rồi bấm vào cảm xúc để xem ai đã thả.

**Lỗi và giới hạn đã biết**

- Hội thoại đã bị đẩy lên đầu từ trước vẫn giữ vị trí đó cho đến khi các hội thoại khác có tin mới hơn.
- Các thay đổi của bản này mới được xem với dữ liệu mẫu trên Linux.

### Thay đổi

- **Tên được tag**: Tên người được tag trong tin nhắn in đậm theo màu nhấn.
- **Cảm xúc**: Cảm xúc của tin nhắn nằm trong bong bóng, ở góc dưới bên trái, kèm ảnh đại diện của những người đã thả; giờ gửi ở góc phải cùng hàng.

### Sửa lỗi

- **Thông báo kết bạn**: Hội thoại có dòng "đã trở thành bạn bè" hoặc lời mời kết bạn cũ không còn nhảy lên đầu danh sách mỗi khi mở ứng dụng hoặc kết nối lại.

## [0.32.0-beta.2] - 2026-12-30

Bản thử nghiệm thứ hai của 0.32: bong bóng tin nhắn đúng màu ở nền tối, tin chưa đọc và mục đang mở nổi rõ hơn.

**Cách dùng thử**

1. Cài đè lên bản đang dùng rồi mở như bình thường. Dữ liệu và phiên đăng nhập giữ nguyên.
2. Để nhận bản thử nghiệm ngay trong ứng dụng, bật kênh Beta trong phần cập nhật của Cài đặt.

**Nên thử**

- Nếu bạn từng tự chọn màu bong bóng, chuyển qua lại nền sáng và nền tối rồi đọc vài tin có link.
- Để vài tin chưa đọc và xem danh sách hội thoại.

**Lỗi và giới hạn đã biết**

- Ở nền sáng, màu bong bóng tự chọn vẫn được giữ. Muốn dùng màu mới, bấm nút khôi phục mặc định cạnh từng màu trong Cài đặt.
- Các thay đổi của bản này mới được xem với dữ liệu mẫu trên Linux.

### Thay đổi

- **Tin chưa đọc và mục đang mở nổi rõ hơn**: Trong danh sách, tên hội thoại có tin chưa đọc hoặc đang mở được in đậm. Trên thanh điều hướng và hàng bộ lọc, mục đang mở được in đậm theo màu nhấn.

### Sửa lỗi

- **Màu bong bóng ở nền tối**: Màu bong bóng sáng tự chọn trong Cài đặt không còn hiện trắng trên nền tối mà chuyển sang tông đậm. Link trong tin nhắn đọc rõ hơn. Nền sáng giữ đúng màu đã chọn.

## [0.32.0-beta.1] - 2026-12-29

Bản thử nghiệm đầu tiên của 0.32: giao diện khung chat mới với tin nhắn hình viên thuốc, sự kiện một dòng và màu nhấn xanh tím.

**Cách dùng thử**

1. Cài đè lên bản đang dùng rồi mở như bình thường. Dữ liệu và phiên đăng nhập giữ nguyên.
2. Để nhận bản thử nghiệm ngay trong ứng dụng, bật kênh Beta trong phần cập nhật của Cài đặt.

**Nên thử**

- Mở vài hội thoại, nhóm và cuộc gọi cũ ở cả nền sáng và nền tối, xem chữ có dễ đọc không.
- Gõ dở trong ô chat rồi mở hội thoại khác: con trỏ rời ô chat, bản nháp vẫn còn.
- Trong nhóm, gõ "@" và tìm theo tên bạn đã lưu.

**Lỗi và giới hạn đã biết**

- Giao diện mới mới được xem với dữ liệu mẫu trên Linux, chưa thử với tài khoản Zalo thật hay trên Windows và macOS.
- Nếu bạn đã tự chọn màu nhấn, màu đó vẫn được giữ; màu tin nhắn gửi đi không đổi theo.

### Thay đổi

- **Con trỏ khi chuyển hội thoại**: Mở hội thoại khác thì con trỏ rời ô chat; bấm vào ô chat khi muốn viết. Bản nháp vẫn được giữ.
- **Giao diện khung chat**: Tin nhắn hình viên thuốc, không viền; tin đến nền trắng, tin đi nền xanh tím nhạt, trên nền xám nhạt. Tên người gửi đứng trên tin và dùng một màu. Ô chat bo tròn, các nút công cụ nằm trên ô nhập.
- **Sự kiện trong khung chat**: Vào nhóm, rời nhóm, đổi tên và cuộc gọi đã kết thúc hiện thành một dòng có biểu tượng và giờ. Cuộc gọi có ghi âm, cuộc gọi nhỡ hoặc không thành vẫn có thẻ riêng.
- **Màu nhấn**: Mặc định chuyển từ xanh Zalo sang xanh tím, cả nền sáng và nền tối. Muốn dùng lại màu cũ, chọn "Zalo Blue" trong Cài đặt → Giao diện. Hội thoại và mục đang mở có nền nhạt theo màu nhấn.

### Sửa lỗi

- **Tag tên**: Gõ "@" tìm và hiện thành viên theo tên bạn đã lưu, tên Zalo vẫn tìm được. Khi gửi, tên trong tag đổi thành tên Zalo để tên bạn tự đặt không lộ ra nhóm.
- **Nút "Phân loại"**: Nút lọc theo nhãn tự rộng theo chữ, không còn bị cắt thành "Phân l…".

## [0.31.0] - 2026-12-29

Nghe lại cuộc gọi đã ghi âm ngay trong khung chat, chuyển tiếp được tập tin, video và tin nhắn thoại thật, soạn ghi chú theo từng khối. Cuộc gọi nghe trên điện thoại không còn bị báo nhỡ.

**Lỗi và giới hạn đã biết**

- Nghe lại ghi âm, chuyển tiếp tập tin, video, tin nhắn thoại và thẻ cuộc gọi nghe trên điện thoại mới chỉ được kiểm tra tự động, chưa thử với tài khoản Zalo và cuộc gọi thật.
- Thẻ "Cuộc gọi nhỡ" bị ghi sai từ các bản trước vẫn giữ nguyên.
- Chuyển tiếp tập tin lớn mất thời gian hơn vì phải tải về rồi gửi lại; lời nhắn kèm theo có thể tới trước.

### Thêm mới

- **Nghe lại cuộc gọi đã ghi âm**: Thẻ cuộc gọi trong khung chat có trình phát ngay sau khi cúp máy: nghe, tạm dừng, tua, đổi tốc độ 1×, 1,5×, 2× và mở thư mục chứa file. Bản ghi cũ cũng hiện khi giờ gọi, tên và độ dài khớp chắc chắn với một cuộc gọi.
- **Chọn nhiều khối trong ghi chú**: Kéo chuột qua nhiều dòng, Shift+↑/↓, Shift+bấm hoặc Ctrl+A hai lần để chọn cả khối, rồi chép, cắt, dán, xoá hay thụt lề cùng lúc.

### Thay đổi

- **Enter trong ghi chú và mô tả công việc**: Enter tạo khối mới, Shift+Enter xuống dòng trong khối. Trong Trích dẫn và Khung lưu ý, Enter ở dòng trống cuối cùng sẽ thoát ra ngoài.
- **Phím mũi tên trong ghi chú**: ↑/↓ sang khối bên cạnh ngay và giữ vị trí ngang của con trỏ, ←/→ đi tiếp qua đầu và cuối khối, Delete ở cuối khối nối khối bên dưới lên.

### Sửa lỗi

- **Cuộc gọi nghe trên điện thoại bị báo nhỡ**: Thẻ cuộc gọi giờ ghi đúng là đã nghe, kèm thời lượng Zalo báo về. Thẻ "Cuộc gọi nhỡ" chỉ hiện khi không thiết bị nào nghe máy.
- **Chuyển tiếp tin nhắn thoại**: Bên nhận có tin nhắn thoại nghe được với đúng thời lượng, thay vì chữ kèm link.
- **Chuyển tiếp tập tin và video**: Bên nhận có tập tin hoặc video thật, đúng tên gốc, thay vì tên kèm link. Tập tin đã hết hạn trên Zalo thì lấy từ máy hoặc Google Drive; nếu không còn ở đâu, ứng dụng báo lỗi và không gửi link.
- **Gõ ghi chú**: Dòng mới nhận "/", "- ", "1. " và các dấu khác như dòng đầu tiên, kể cả trong đoạn nhiều dòng đã lưu trước đây. "1) " và "• " cũng tạo danh sách.
- **Menu "/"**: Enter không còn bị kẹt khi không có loại khối nào phù hợp.

## [0.30.0] - 2026-12-28

Gọi video không cần cài thêm `ffmpeg`, có dấu "@" khi ai đó nhắc bạn, dấu chưa đọc đồng bộ với điện thoại. Sửa nhiều lỗi về gửi tin, sao lưu và bảo mật.

**Lỗi và giới hạn đã biết**

- Camera mới chỉ được kiểm tra tự động, chưa thử với camera thật hay cuộc gọi thật trên hệ điều hành nào. Nên gọi video thử trước khi dùng cho việc quan trọng.
- Dấu "@" và việc đồng bộ dấu chưa đọc với điện thoại chưa thử với tài khoản Zalo thật.
- Trên Linux, nếu đã từng chọn camera thì cần chọn lại một lần.
- Cầu Telegram có thể đăng một tin hai lần khi mất mạng đúng lúc đang gửi.

### Thêm mới

- **Có người nhắc bạn**: Nhóm có tin chưa đọc tag bạn hoặc "@All" hiện thêm dấu "@" cạnh số tin, kể cả khi nhóm đang tắt thông báo.
- **Đánh dấu chưa đọc**: Dấu đặt trên điện thoại hiện cả ở đây, và dấu đã đặt không mất khi mở lại ứng dụng. Mở hội thoại thì dấu được gỡ trên cả hai.

### Thay đổi

- **Camera khi gọi video**: Không cần cài `ffmpeg` nữa. Ứng dụng tự dùng camera của máy, và đổi sang camera khác nếu camera đang chọn không mở được.
- **Tin hẹn giờ quá hạn**: Tin trễ hơn 1 tiếng vì ứng dụng không mở sẽ không tự gửi nữa. Tin nằm trong danh sách hẹn giờ với lý do, bấm "Gửi ngay" nếu vẫn cần.
- **Khoá API của AI**: Trên Windows, khoá được mã hoá khi lưu. Khoá đã lưu trước đây được mã hoá ở lần lưu cài đặt tiếp theo.

### Bảo mật

- **Trợ lý AI gắn với một hội thoại** (`--mcp --thread`): Không còn thấy tên, tin hẹn giờ và số lượng của hội thoại khác. Thiếu mã hội thoại sau `--thread` thì ứng dụng dừng và báo, thay vì mở mọi hội thoại.
- **Xem trước tệp**: Chỉ tải tệp từ máy chủ của Zalo.
- **Nhật ký lỗi đăng nhập**: Che thêm mật khẩu và mã phiên nằm trong dấu ngoặc kép hoặc sau `Authorization`.
- **API trên máy**: Yêu cầu khai độ dài quá lớn bị từ chối ngay.

### Sửa lỗi

- **Xem trước tệp**: Tệp SVG nhận được không còn mở được tệp hay máy khác qua mạng. PDF, SVG và bảng tính bất thường không còn làm hết bộ nhớ. Tệp Office làm LibreOffice treo sẽ được dừng sau 60 giây.
- **Gửi trùng**: Chuyển tiếp ảnh, liên kết và gửi video không gửi lại khi chưa rõ tin đã tới hay chưa.
- **Tin trả lời**: Tin trích dẫn được gửi đúng thứ tự với tin khác và không mất khi ứng dụng tắt giữa chừng.
- **Khôi phục**: Tin nhắn đến trong lúc chờ mở lại ứng dụng được giữ lại.
- **Nhập tin từ điện thoại**: Ứng dụng báo rõ khi còn hội thoại không đọc được và giữ gói tin trên máy chủ, thay vì báo thành công.
- **Đăng nhập bằng mật khẩu**: Bạn bè, hội thoại ghim và gợi ý sticker có ngay như khi đăng nhập bằng QR.
- **Cầu Telegram**: Tin theo từng chủ đề (topic) đi đúng chỗ ở cả hai chiều, chủ đề đã tạo được dùng lại, và tin được gửi lại khi mất mạng.
- **Kịch bản theo chu kỳ**: Kịch bản lỗi chờ tới chu kỳ sau thay vì chạy lại mỗi phút.
- **API trả lời tự động**: Danh sách có quy tắc sai bị từ chối, không còn xoá quy tắc cũ.

## [0.29.1] - 2026-12-28

Thêm quản lý nhóm và nhóm chung, sửa các lỗi về kết bạn và tag tên.

**Lỗi và giới hạn đã biết**

- Các lệnh quản lý nhóm, thông báo kết bạn và việc tag người mới vào nhóm mới được kiểm tra tự động, chưa thử với tài khoản Zalo thật. Nên thử trên một nhóm nhỏ trước, nhất là xoá, chặn và giải tán.
- "Ẩn danh sách thành viên" có thể chỉ dùng được với cộng đồng. Nếu Zalo không nhận, ứng dụng sẽ báo.

### Thêm mới

- **Quản lý nhóm**: Đổi ảnh và tên nhóm, duyệt người xin vào, bật tắt và đổi link tham gia, đổi năm cài đặt của nhóm, xem danh sách chặn, giải tán nhóm. Mở từ nút "Quản lý nhóm" trong khung thông tin; chỉ trưởng và phó nhóm sửa được.
- **Quản lý thành viên**: Bấm chuột phải vào thành viên, hoặc nút "⋯" ở trang "Thành viên", để đặt làm phó nhóm, chuyển quyền trưởng nhóm, xoá hoặc chặn khỏi nhóm.
- **Nhóm chung**: Khung thông tin của cuộc trò chuyện riêng liệt kê các nhóm có cả hai người.
- **Báo kết bạn**: Có thông báo khi ai đó gửi lời mời kết bạn hoặc hai người vừa thành bạn bè. Người bạn mới hiện ngay trong danh sách hội thoại.

### Thay đổi

- **Nhẹ hơn khi rảnh**: Ứng dụng chỉ mở cơ sở dữ liệu khi sắp có tin hẹn giờ hoặc nhắc hẹn đến hạn, thay vì cứ 2 giây một lần.
- **Danh sách thành viên**: Bấm vào tên để xem trang cá nhân. Nút nhắn tin riêng hiện khi trỏ vào hàng.
- **Biểu tượng**: Dòng thông báo trong hội thoại có biểu tượng theo từng việc (thêm người, rời nhóm, đổi tên, kết bạn). Mục "Cập nhật" dùng biểu tượng hộp bản mới.
- **Tag tên**: "@All" chỉ đứng đầu danh sách khi gõ "@" hoặc "@a…". Gõ tên thành viên rồi bấm Enter sẽ chọn đúng người, không còn tag cả nhóm.

### Sửa lỗi

- **Thêm bạn mới vào nhóm**: Người vừa kết bạn có ngay trong hộp "Thêm thành viên", không cần đồng bộ lại.
- **Tag thành viên mới**: Người được thêm vào nhóm từ điện thoại tag được ngay trong ứng dụng.
- **Con trỏ sau khi tag**: Con trỏ đứng ngay sau tên vừa tag để viết tiếp, kể cả khi bộ gõ tiếng Việt còn đang ghép chữ.

## [0.29.0] - 2026-12-28

Bản chính thức với giao diện viết lại hoàn toàn: gõ tiếng Việt và emoji hiển thị tốt hơn, chỉ vẽ lại khi có thay đổi. Bố cục và cách dùng giữ như v0.28.4. Bản này gom toàn bộ thay đổi từ v0.29.0-beta.1 đến v0.29.0-beta.13; chi tiết từng phần ở các mục bên dưới trong CHANGELOG.

**Trước khi cập nhật từ v0.28.4 hoặc cũ hơn**

1. Tạo một bản sao lưu trong Cài đặt. Cơ sở dữ liệu tin nhắn được nâng cấp ở lần mở đầu tiên, và v0.28.4 không đọc được dữ liệu đã nâng cấp.
2. Cài đè lên bản đang dùng. Tin nhắn và phiên đăng nhập giữ nguyên.

**Lỗi và giới hạn đã biết**

- Giao diện mới vẽ bằng DirectX 11 (Windows 10/11). Nếu không mở được cửa sổ, ứng dụng báo lý do và nhắc cập nhật trình điều khiển đồ họa.
- Tạo nhóm, đổi tên nhóm, tiếng chuông chờ, số chưa đọc trên thanh tác vụ và việc đọc tin ở thiết bị khác mới được kiểm tra tự động, chưa thử với tài khoản Zalo thật.
- Quét một phần của link thì chỉ chép đúng phần đã quét. Ảnh xem trước của link không quét được.
- Bấm Ctrl+S khi đang chọn hoặc sao chép tệp vào công việc thì chưa lưu; đợi xong rồi bấm lại.
- Tin ghim, kết quả tìm trong nhóm và thống kê nhóm vẫn hiện tên Zalo.
- Người được Zalo đổi mã có thể hiện thành hai hội thoại.

### Thêm mới

- **Tạo nhóm**: Bấm nút cạnh nút tìm số điện thoại, hoặc "Tạo nhóm với…" trong khung thông tin của người đang chat.
- **Danh bạ của bạn**: Nhập danh bạ từ tệp .vcf/.csv hoặc từ Google để biết ai đang dùng Zalo, và chọn hiện tên trong danh bạ trước tên Zalo.
- **Trình soạn thảo ghi chú mới**: Thanh định dạng khi chọn chữ, liên kết trên chữ, mục gập mở, lùi cấp và kéo thả khối.
- **Vừa chat vừa ghi**: Ghi chú và công việc đang mở nổi trên mọi trang.
- **Kiểu giao diện "Chiều sâu"**: Chọn ở Cài đặt → Giao diện → Kiểu giao diện. "Tiêu chuẩn" vẫn là mặc định.
- **Tự động cập nhật**: Bản mới được tải và kiểm tra ở nền, xong thì có thẻ "Cập nhật và mở lại".
- **Phím tắt**: Alt + Enter để xuống dòng; ↑/↓ để chuyển hội thoại.
- **Đi đến tin nhắn**: Bấm chuột phải vào ảnh, video, tệp hoặc liên kết trong khung thông tin để cuộn tới đúng tin đó.

### Thay đổi

- **Số chưa đọc trên thanh tác vụ Windows**: Huy hiệu tròn đỏ như Zalo PC, đếm tới 5 rồi ghi "5+".
- **Khung thông tin nhóm và hội thoại**: Gọn hơn, "Xem tất cả thành viên" mở danh sách riêng có ô tìm.
- **Biểu tượng tệp**: Ô màu ghi DOC, XLS, PPT, PDF, ZIP ở khung thông tin, Kho và trong tin nhắn.
- **Video, bản đồ và dấu trạng thái tin nhắn** có kiểu mới; tin thông báo ở góc màn hình to và rõ hơn.
- **Tệp và bản ghi âm chờ gửi** ở lại đúng hội thoại khi bạn sang hội thoại khác.
- **Ghi chú, công việc và tin đã lưu của trò chuyện đang ẩn** được giấu cho tới khi nhập mã PIN.
- **Đổi tên nhóm**: Đổi cho cả nhóm, hoặc chọn "Chỉ mình bạn".

### Đã bỏ

- **Mục "Báo xấu"**, công tắc "Không gửi trạng thái Đã nhận" và "Chỉ vẽ tin nhắn đang hiển thị": Các mục này không có tác dụng thật.
- **Dev Inspector** của giao diện cũ. Nhật ký chẩn đoán vẫn bật bằng `--dev`.

### Sửa lỗi

- **Tin nhắn**: Tin của nhóm này không còn hiện ở nhóm khác; không nhảy qua đoạn tin khi tải tin cũ; không mất chữ đang gõ khi đổi tài khoản hoặc thoát.
- **Số tin chưa đọc**: Tin đã đọc trên Zalo PC hoặc điện thoại cũng được tính là đã đọc.
- **Tên hiển thị**: Tên bạn đã lưu hiện đúng trong nhóm và không bị tên từ Zalo ghi đè.
- **Trò chuyện ẩn**: Thông báo, danh bạ, nhật ký và ảnh đang mở không còn để lộ nội dung.
- **Cuộc gọi**: Có tiếng chuông chờ khi gọi đi, cửa sổ không bị cắt phần dưới, cập nhật không cắt ngang cuộc gọi.
- **Rời nhóm hoặc xoá hội thoại không thành công** không còn làm mất dữ liệu trên máy.

## [0.29.0-beta.13] - 2026-12-28

Bản thử nghiệm thứ mười ba: số chưa đọc trên thanh tác vụ, khung thông tin nhóm mới, biểu tượng tệp dễ nhận hơn. Lần đầu có bản thử cho macOS.

**Cách dùng thử**

1. Cài đè lên bản đang dùng rồi mở như bình thường. Dữ liệu và phiên đăng nhập giữ nguyên.
2. Nếu đang dùng bản cũ hơn v0.29.0-beta.9, hãy tạo một bản sao lưu trước: cơ sở dữ liệu tin nhắn được nâng cấp, các bản cũ hơn không đọc được nữa.
3. Trên máy Mac: tải tệp `.dmg` rồi kéo ứng dụng vào Applications. Nếu macOS chặn mở, xem mục macOS trong hướng dẫn cài đặt. Tệp `.dmg` được thêm vào trang này sau bản Windows.

**Nên thử**

- Để vài tin chưa đọc và xem số trên biểu tượng ở thanh tác vụ Windows.
- Đọc tin trên Zalo PC hoặc điện thoại: số chưa đọc trong ứng dụng giảm theo.
- Mở khung thông tin của một nhóm đông người, bấm "Xem tất cả thành viên" rồi tìm một tên.

**Lỗi và giới hạn đã biết**

- Bản macOS mới được kiểm tra tự động, chưa ai dùng thử trên máy Mac thật và chưa ký bằng tài khoản Apple Developer.
- Số trên thanh tác vụ và việc đọc tin ở thiết bị khác mới được kiểm tra tự động, chưa thử với tài khoản Zalo thật.
- Tạo nhóm, đổi tên nhóm và tiếng chuông chờ cũng chưa thử với tài khoản thật. Hãy thử với nhóm nhỏ trước.
- Quét một phần của link thì chỉ chép đúng phần đã quét. Ảnh xem trước của link không quét được.
- Bấm Ctrl+S khi đang chọn hoặc sao chép tệp vào công việc thì chưa lưu; đợi xong rồi bấm lại.
- Tin ghim, kết quả tìm trong nhóm và thống kê nhóm vẫn hiện tên Zalo.
- Người được Zalo đổi mã có thể hiện thành hai hội thoại.

### Thay đổi

- **Số chưa đọc trên thanh tác vụ Windows**: Huy hiệu tròn đỏ đè lên biểu tượng như Zalo PC, đếm tới 5 rồi ghi "5+". Trước đây số nằm trong biểu tượng và quá nhỏ để đọc.
- **Khung thông tin nhóm và hội thoại**: Gọn hơn, tên thành viên dùng hết chỗ trống, trưởng nhóm và phó nhóm đứng đầu. "Xem tất cả thành viên" mở danh sách chiếm cả khung, có ô tìm. "Lưu tệp lên Drive" gập lại được và chỉ còn một ô chọn. Đường kẻ dưới tiêu đề thẳng hàng với khung chat.
- **Biểu tượng tệp**: Ô màu ghi DOC, XLS, PPT, PDF thay cho W, X, P, ở khung thông tin, Kho và trong tin nhắn.

### Sửa lỗi

- **Số tin chưa đọc**: Tin đã đọc trên Zalo PC hoặc điện thoại thì ứng dụng cũng tính là đã đọc.
- **Danh sách thành viên nhóm**: Tải lại khi mất mạng thì danh sách đang có vẫn giữ, không bị trống.

## [0.29.0-beta.12] - 2026-12-28

Bản thử nghiệm thứ mười hai: ô tìm kiếm tự xoá sau khi nhắn tin, quét và chép link đủ địa chỉ, Alt + Enter để xuống dòng.

**Cách dùng thử**

1. Cài đè lên bản đang dùng rồi mở như bình thường. Dữ liệu và phiên đăng nhập giữ nguyên.
2. Nếu đang dùng bản cũ hơn v0.29.0-beta.9, hãy tạo một bản sao lưu trước: cơ sở dữ liệu tin nhắn được nâng cấp, các bản cũ hơn không đọc được nữa.

**Nên thử**

- Tìm tên một người, mở hội thoại rồi gửi tin: ô tìm kiếm tự xoá và danh sách hiện lại đủ.
- Quét một tin là link, nhấn Ctrl+C rồi dán vào trình duyệt.
- Bấm Alt + Enter khi đang soạn tin.

**Lỗi và giới hạn đã biết**

- Tạo nhóm, đổi tên nhóm và tiếng chuông chờ mới được kiểm tra tự động, chưa thử với tài khoản Zalo thật. Hãy thử với nhóm nhỏ trước.
- Quét một phần của link thì chỉ chép đúng phần đã quét. Ảnh xem trước của link không quét được.
- Bấm Ctrl+S khi đang chọn hoặc sao chép tệp vào công việc thì chưa lưu; đợi xong rồi bấm lại.
- Tin ghim, kết quả tìm trong nhóm và thống kê nhóm vẫn hiện tên Zalo.
- Người được Zalo đổi mã có thể hiện thành hai hội thoại.

### Thêm mới

- **Xuống dòng bằng Alt + Enter**: Trong ô soạn tin, Alt + Enter cũng xuống dòng, như Shift + Enter.

### Sửa lỗi

- **Tìm hội thoại**: Tìm một người rồi gửi tin cho họ thì ô tìm kiếm tự xoá và danh sách hiện lại đủ các hội thoại.
- **Quét chọn link**: Quét được link trong tin nhắn khi bắt đầu từ biểu tượng trước link, và chép ra đủ địa chỉ thay vì địa chỉ rút gọn.

## [0.29.0-beta.11] - 2026-12-28

Bản thử nghiệm thứ mười một: tạo nhóm, đổi tên nhóm cho cả nhóm và tiếng chuông chờ khi gọi đi.

**Cách dùng thử**

1. Cài đè lên bản đang dùng rồi mở như bình thường. Dữ liệu và phiên đăng nhập giữ nguyên.
2. Nếu đang dùng bản cũ hơn v0.29.0-beta.9, hãy tạo một bản sao lưu trước: cơ sở dữ liệu tin nhắn được nâng cấp, các bản cũ hơn không đọc được nữa.

**Nên thử**

- Tạo một nhóm nhỏ với hai người quen, xem nhóm có hiện trên điện thoại không.
- Đổi tên chính nhóm đó, chọn "Cả nhóm", xem tên mới trên điện thoại.
- Gọi cho một người: có tiếng chuông chờ, và tiếng tắt khi người kia bắt máy hoặc từ chối.

**Lỗi và giới hạn đã biết**

- Tạo nhóm, đổi tên nhóm và tiếng chuông chờ mới được kiểm tra tự động, chưa thử với tài khoản Zalo thật. Hãy thử với nhóm nhỏ trước.
- Bấm Ctrl+S khi đang chọn hoặc sao chép tệp vào công việc thì chưa lưu; đợi xong rồi bấm lại.
- Tin ghim, kết quả tìm trong nhóm và thống kê nhóm vẫn hiện tên Zalo.
- Người được Zalo đổi mã có thể hiện thành hai hội thoại.

### Thêm mới

- **Tạo nhóm**: Bấm nút cạnh nút tìm số điện thoại, hoặc "Tạo nhóm với…" trong khung thông tin của người đang chat. Chọn ít nhất hai người; để trống tên thì lấy tên các thành viên.

### Sửa lỗi

- **Đổi tên nhóm**: Tên mới nay đổi cho cả nhóm, thấy được trên điện thoại và ở các thành viên. Chọn "Chỉ mình bạn" nếu chỉ muốn đổi trong ứng dụng.
- **Chuông chờ khi gọi đi**: Có tiếng chuông chờ cho tới khi người kia bắt máy, từ chối hoặc cuộc gọi kết thúc.
- **Lưu công việc**: Bấm Ctrl+S đúng lúc danh sách công việc đang tải thì thay đổi được lưu ngay khi tải xong, không bị bỏ qua nữa.
- **Phím Tab trên macOS**: Bỏ qua ba nút tròn của cửa sổ.

## [0.29.0-beta.10] - 2026-12-28

Bản thử nghiệm thứ mười: trình soạn thảo ghi chú mới, "Chiều sâu" chuyển màu mượt và tên đã lưu hiện trong nhóm.

**Cách dùng thử**

1. Cài đè lên bản đang dùng rồi mở như bình thường. Dữ liệu và phiên đăng nhập giữ nguyên.
2. Nếu đang dùng bản cũ hơn v0.29.0-beta.9, hãy tạo một bản sao lưu trước: cơ sở dữ liệu tin nhắn được nâng cấp, các bản cũ hơn không đọc được nữa.

**Nên thử**

- Gõ tiếng Việt có dấu trong ghi chú, cả giữa đoạn chữ đậm hoặc liên kết.
- Chọn một đoạn chữ rồi dùng thanh định dạng; gõ "/" để chọn loại khối.
- Tab và Shift+Tab để đổi cấp, mục gập mở, kéo nút sáu chấm để chuyển khối, Ctrl+Z.
- Tin thông báo ở góc màn hình: có còn bị cắt hay thừa viền không.
- Tên người bạn đã lưu trong các nhóm chat.

**Lỗi và giới hạn đã biết**

- Bộ gõ tiếng Việt trong trình soạn thảo mới và tin thông báo ở góc mới được kiểm tra tự động, chưa thử trên máy Windows thật.
- Tin ghim, kết quả tìm trong nhóm và thống kê nhóm vẫn hiện tên Zalo.
- Người được Zalo đổi mã có thể hiện thành hai hội thoại.
- Bấm Ctrl+S đúng lúc danh sách công việc đang tải thì chưa lưu; bấm lại là được.

### Thêm mới

- **Thanh định dạng**: Chọn một đoạn chữ trong ghi chú là hiện thanh nhỏ phía trên: đổi loại khối, chữ đậm, nghiêng, gạch ngang, mã, liên kết và tùy chọn khối.
- **Liên kết trên chữ**: Gắn địa chỉ vào một đoạn chữ bằng thanh định dạng, hoặc chọn chữ rồi dán địa chỉ. Đặt con trỏ vào liên kết để Mở, Sửa hoặc Gỡ; Ctrl+bấm để mở luôn.
- **Mục gập mở**: Loại khối mới, giấu hoặc hiện các khối bên trong. Gõ `>>` rồi dấu cách, hoặc chọn trong menu "/".
- **Lùi cấp**: Tab đưa khối vào trong khối phía trên, Shift+Tab đưa ra. Các khối bên trong đi theo khi di chuyển, nhân bản hoặc xóa.
- **Kéo thả khối**: Kéo nút sáu chấm bên trái để chuyển khối, có vạch xanh báo chỗ thả.

### Thay đổi

- **Trình soạn thảo ghi chú**: Chữ đậm, nghiêng, gạch ngang và mã hiện đúng kiểu ngay khi gõ, không còn thấy dấu `**`, `*`, `~~`. Menu "/" có biểu tượng và mô tả từng loại khối. Ctrl+Z và Ctrl+Y hoàn tác cả việc thêm, xóa, chuyển và đổi loại khối. Ô mô tả của Công việc dùng cùng trình soạn thảo.
- **Mở ghi chú mới bằng bản cũ hơn**: Mục gập mở hiện thành gạch đầu dòng và các khối về cùng một cấp. Nội dung chữ giữ nguyên, nhưng sửa ghi chú đó ở bản cũ thì mất phần gập mở và lùi cấp.
- **Giao diện "Chiều sâu"**: Khung chat và danh sách nay gần như cùng một nền, chuyển màu mượt, ở cả Sáng và Tối. Tin nhận ở nền Sáng chuyển sang trắng cho dễ nhìn.

### Sửa lỗi

- **Tên trong nhóm**: Người bạn đã lưu tên nay hiện đúng tên đó trong nhóm: trên tin nhắn, phần trích dẫn, danh sách thành viên, dòng đang gõ và thông báo. Trước đây trong nhóm hiện tên gốc của Zalo. Khi nhắc tên (@) vẫn dùng tên Zalo để mọi người trong nhóm nhận ra.
- **Danh sách tệp**: Trỏ vào nút lưu của một tệp chỉ còn hiện tên tệp đó, không hiện tên mọi tệp.
- **Tin thông báo ở góc màn hình trên Windows**: Không còn bị cắt mất phần dưới và thừa viền ở bốn góc.

## [0.29.0-beta.9] - 2026-12-28

Bản thử nghiệm thứ chín: danh bạ của bạn, tự động cập nhật, phím ↑/↓ chuyển hội thoại và chuyển động mượt hơn.

> **Hãy tạo một bản sao lưu trước khi cài.** Bản này nâng cấp cơ sở dữ liệu tin nhắn. Sau khi mở, các bản cũ hơn (v0.29.0-beta.8, v0.28.4) không đọc được dữ liệu đó nữa.

**Cách dùng thử**

1. Trong bản đang dùng, mở Cài đặt → Sao lưu và tạo một bản sao lưu.
2. Cài đè lên bản đang dùng rồi mở như bình thường. Dữ liệu và phiên đăng nhập giữ nguyên.
3. Muốn quay về bản cũ thì phải khôi phục bản sao lưu ở bước 1.

**Nên thử**

- Danh bạ → "Danh bạ của bạn": nhập một tệp .vcf hoặc .csv ít số trước, xem kết quả dò, tạm dừng rồi tiếp tục.
- Đổi tên một nhóm trên điện thoại, xem tên trong ứng dụng.
- Phím ↑/↓ ở trang Tin nhắn và trong ô tìm kiếm.
- Chuyển động của công tắc, bộ lọc, hội thoại đang mở, thả tim; tắt hiệu ứng trong Cài đặt nếu không thích.
- Tự động cập nhật: sẽ thấy ở bản kế tiếp, với thẻ ở góc dưới bên phải.

**Lỗi và giới hạn đã biết**

- Zalo hạn chế việc tìm theo số điện thoại. Ứng dụng dò chậm và tối đa 100 số mỗi ngày, nhưng tài khoản vẫn có thể bị hạn chế tạm thời.
- "Nhập từ Google" có thể báo chưa được phép cho tới khi quyền đọc danh bạ được bật cho ứng dụng; nhập bằng tệp thì không cần.
- Cập nhật tại chỗ trên Windows, đổi tên nhóm và dò số mới được kiểm tra tự động, chưa thử với máy và tài khoản thật.
- Người được Zalo đổi mã có thể hiện thành hai hội thoại.
- Bấm Ctrl+S đúng lúc danh sách công việc đang tải thì chưa lưu; bấm lại là được.

### Thêm mới

- **Danh bạ của bạn**: Ở trang Danh bạ, nhập danh bạ từ tệp .vcf/.csv hoặc từ Google để biết ai đang dùng Zalo, rồi nhắn tin hoặc kết bạn. Ứng dụng dò từng số, tối đa 100 số mỗi ngày, tạm dừng được và không tự gửi lời mời kết bạn. Tìm hội thoại được bằng tên và số trong danh bạ.
- **Ưu tiên tên danh bạ**: Công tắc trong Cài đặt để hiện tên trong danh bạ trước, tên Zalo bên cạnh. Tên bạn tự đặt trong ứng dụng luôn đứng đầu.
- **Tự động cập nhật**: Bản mới được tải và kiểm tra ở nền; xong thì một thẻ ở góc dưới bên phải cho bấm "Cập nhật và mở lại". Ứng dụng chỉ cài khi bạn bấm; tắt được ở phần cập nhật của Cài đặt.
- **Phím ↑/↓ chuyển hội thoại**: Dùng ở trang Tin nhắn và Cloud khi không gõ trong ô nào. Trong ô tìm kiếm, hai phím này đi qua các kết quả.

### Thay đổi

- **Chuyển động mượt hơn**: Công tắc, bộ lọc, nền hội thoại đang mở, thả tim và Tìm nhanh có chuyển động ngắn, theo nút Bật/Tắt và thanh tốc độ hiệu ứng trong Cài đặt.

### Sửa lỗi

- **Tên nhóm đổi trên điện thoại**: Ứng dụng đổi theo ngay hoặc ở lần tải danh sách nhóm kế tiếp. Tên bạn tự đặt cho nhóm vẫn được giữ.

## [0.29.0-beta.8] - 2026-12-27

Bản thử nghiệm thứ tám: ghi chú và công việc nổi trên mọi trang, kiểu giao diện "Chiều sâu" tùy chọn, tin thông báo ở góc và trang Dung lượng làm lại.

**Cách dùng thử**

1. Nên tạo một bản sao lưu trước khi cài.
2. Cài đè lên bản đang dùng rồi mở như bình thường. Dữ liệu và phiên đăng nhập giữ nguyên.
3. Nếu gặp lỗi khiến bạn không dùng tiếp được, cài lại v0.29.0-beta.7 từ trang Releases.

**Nên thử**

- Mở một ghi chú rồi chuyển sang Tin nhắn: kéo cửa sổ, thu nhỏ, ghim cạnh đoạn chat, gõ tiếng Việt trong đó.
- Cài đặt → Giao diện → Kiểu giao diện → "Chiều sâu", ở cả Sáng và Tối.
- Tin thông báo ở góc màn hình: tin ngắn, tin dài với "Xem thêm", trả lời ngay trong thẻ.
- Cài đặt → Dung lượng, mục "Trên máy này" và "Google Drive".
- Cuộc gọi, in ảnh, sao lưu và cập nhật từ Cài đặt.

**Lỗi và giới hạn đã biết**

- Người được Zalo đổi mã có thể hiện thành hai hội thoại.
- Các phần cần Windows thật (tin thông báo ở góc, cuộc gọi, in ảnh, Drive, cập nhật) mới được kiểm tra tự động.
- Kiểu "Chiều sâu" dùng thêm một chút CPU khi rê chuột trên máy ảo hoặc máy không có card đồ họa.
- Bấm Ctrl+S đúng lúc danh sách công việc đang tải thì chưa lưu; bấm lại là được.

### Thêm mới

- **Vừa chat vừa ghi**: Ghi chú và công việc đang mở nổi trên mọi trang, đi theo khi bạn chuyển sang Tin nhắn, Danh bạ hay trang khác. Kéo để dời chỗ, "–" để thu thành thanh nhỏ, ghim để đứng cạnh đoạn chat. Tạo công việc từ một tin nhắn không còn rời khỏi đoạn chat.
- **Ghi chú tự có màu và tiêu đề**: Mỗi ghi chú mới tự nhận một màu, đổi lại được ở nút bảng màu. Tiêu đề lấy từ dòng đầu của nội dung, ngay trên máy; khi bạn đã sửa thì ứng dụng không đổi nữa.
- **Đi đến tin nhắn**: Bấm chuột phải vào ảnh, video, tệp hoặc liên kết trong bảng thông tin hội thoại để cuộn tới đúng tin nhắn đó.
- **Kiểu giao diện "Chiều sâu"**: Chọn ở Cài đặt → Giao diện → Kiểu giao diện. Nền cửa sổ có màu chuyển nhẹ, nội dung mỗi trang nằm trong một tấm nổi bo góc, dùng được với cả Sáng và Tối. "Tiêu chuẩn" vẫn là mặc định và không đổi.

### Thay đổi

- **Tin thông báo ở góc màn hình**: Chữ to và rõ hơn, hiện tới 3 dòng, "Xem thêm" nằm ngay sau chữ. Số tin chưa đọc đứng cạnh tên ("3 tin mới"); thời gian còn lại là vòng tròn quanh nút đóng.
- **Trang "Dung lượng" trong Cài đặt**: Tên mới của "Quản lý dữ liệu", gồm hai mục "Trên máy này" và "Google Drive". Phần quản lý dung lượng trên Drive chuyển từ trang Sao lưu sang đây; nút "Quản lý dung lượng…" ở trang Sao lưu dẫn thẳng tới.

## [0.29.0-beta.7] - 2026-12-27

Bản thử nghiệm thứ bảy và là bản cuối của đợt thay nền giao diện. Giao diện cũ đã được gỡ, ứng dụng chỉ còn một giao diện.

**Cách dùng thử**

1. Nên tạo một bản sao lưu trước khi cài.
2. Cài đè lên bản đang dùng rồi mở như bình thường. Dữ liệu và phiên đăng nhập giữ nguyên.
3. Nếu gặp lỗi khiến bạn không dùng tiếp được, cài lại v0.29.0-beta.6 từ trang Releases. Bản đó vẫn mở được giao diện cũ bằng `--egui`.

**Nên thử**

- Dùng như hằng ngày, nhất là trong nhóm đông đang nhắn dồn dập và lúc vừa có mạng trở lại.
- Nút Đồng bộ ở cột bên trái và bảng đồng bộ nhanh.
- Ghi chú và Công việc: thêm tệp từ một hội thoại.
- Gõ tiếng Việt bằng UniKey hoặc EVKey trong khung chat, ghi chú và ô tìm kiếm.
- Cuộc gọi, popup tin nhắn ở góc, ghi chú dán trên màn hình, in ảnh, sao lưu và Google Drive.
- Cập nhật từ Cài đặt → Phiên bản ứng dụng, xem ứng dụng có tự mở lại không.

**Lỗi và giới hạn đã biết**

- Người được Zalo đổi mã có thể hiện thành hai hội thoại.
- Các phần cần Windows thật (cuộc gọi, popup góc, in ảnh, Drive, cập nhật) mới được kiểm tra tự động.

### Thay đổi

- **Chỉ còn một giao diện**: Giao diện cũ đã được gỡ, ứng dụng nhẹ hơn. Lối tắt có `--egui` hoặc `--gpui` vẫn mở được như bình thường. Dữ liệu và phiên đăng nhập giữ nguyên.
- **Khi máy không mở được cửa sổ**: Ứng dụng báo lý do và nhắc cập nhật trình điều khiển đồ họa, thay vì mở giao diện cũ.
- **Cài đặt**: Bỏ công tắc "Chỉ vẽ tin nhắn đang hiển thị", vì ứng dụng luôn làm như vậy.
- **Dev Inspector**: Công cụ xem log mạng của giao diện cũ không còn. Nhật ký chẩn đoán vẫn bật bằng `--dev`.
- **Chọn tệp hội thoại**: Ghi chú và Công việc dùng chung một cửa sổ chọn tệp từ lịch sử trò chuyện.
- **Nhiều tin tới cùng lúc**: Danh sách và khung chat cập nhật nhanh hơn khi nhóm đông nhắn dồn dập hoặc khi vừa có mạng trở lại.

### Sửa lỗi

- **Nút Đồng bộ**: Lại hiện phần trăm, chấm màu khi đang đồng bộ hoặc lần gần nhất gặp lỗi, và mở bảng đồng bộ nhanh ngay cạnh nút.
- **Làm mới hội thoại**: Báo lại kết quả khi xong, kể cả khi có hội thoại không tải được.
- **Tin chưa gửi được**: Báo rõ khi ứng dụng giữ tin lại vì ô soạn đang có bản nháp.
- **Ghi chú**: Emoji trên thẻ ghi chú hiện đủ màu.
- **Trình đọc màn hình**: Tin nhắn mới, thông báo ngắn, lỗi và trạng thái mất kết nối được đọc lên. Khi ứng dụng khoá và ẩn nội dung, chỉ đọc "Tin nhắn mới".

## [0.29.0-beta.6] - 2026-12-27

Bản sửa lỗi cho v0.29.0-beta.5: biểu tượng hiện lại trên Windows. Mở ứng dụng như bình thường vẫn là giao diện mới; thêm `--egui` vào lối tắt để về giao diện cũ.

**Nên thử**

- Nhìn lại các biểu tượng: cột bên trái, đầu khung chat, thanh soạn tin, khung thông tin nhóm, menu chuột phải và cửa sổ cuộc gọi, ở cả chế độ sáng và tối.
- Các mục nên thử của v0.29.0-beta.5 vẫn áp dụng.

### Sửa lỗi

- **Biểu tượng trên Windows**: Các biểu tượng ở nút, menu và danh sách hiện lại đầy đủ; trước đó chỉ thấy ô trống.
- **Danh bạ**: Xoá cuộc trò chuyện với một người bạn không còn làm người đó biến mất khỏi Danh bạ.

## [0.29.0-beta.5] - 2026-12-27

Bản thử nghiệm thứ năm của đợt thay nền giao diện. Từ bản này, mở ứng dụng như bình thường là vào giao diện mới.

**Cách dùng thử**

1. Nên tạo một bản sao lưu trước. Hai giao diện dùng chung dữ liệu và phiên đăng nhập, nên quay lại lúc nào cũng được.
2. Cài rồi mở như bình thường. Nếu lối tắt của bạn đang có `--gpui`, để nguyên cũng được.
3. Khi giao diện mới gặp trục trặc: thoát hẳn từ biểu tượng ở khay, bấm chuột phải vào lối tắt, chọn **Properties**, thêm một dấu cách và `--egui` vào cuối ô **Target**, rồi mở lại.

**Nên thử**

- Dùng giao diện mới làm chính vài ngày. Để ý xem có lần nào phải quay về giao diện cũ không, và vì việc gì.
- Gõ tiếng Việt bằng UniKey hoặc EVKey trong khung chat, ghi chú và ô tìm kiếm.
- Thu xuống khay hoặc để yên trên 15 phút rồi mở lại.
- Cuộc gọi, popup tin nhắn ở góc, ghi chú dán trên màn hình, in ảnh, sao lưu và Google Drive.
- Cài lại từ Cài đặt → Phiên bản ứng dụng khi có bản sau, xem ứng dụng có tự mở lại không.

**Lỗi và giới hạn đã biết**

- "Khởi động cùng Windows" luôn mở giao diện mới, kể cả khi bạn đang dùng giao diện cũ.
- Công tắc "Chỉ vẽ tin nhắn đang hiển thị" không có tác dụng trên giao diện mới, vì giao diện mới luôn làm như vậy.
- Người được Zalo đổi mã có thể hiện thành hai hội thoại.
- Các phần cần Windows thật (cuộc gọi, popup góc, in ảnh, Drive, cập nhật) mới được kiểm tra tự động.

### Thay đổi

- **Giao diện mới là mặc định**: Mở ứng dụng như bình thường là vào giao diện mới, không cần `--gpui`. Muốn về giao diện cũ thì thêm `--egui` vào lối tắt. Hai giao diện dùng chung dữ liệu và phiên đăng nhập. Nếu máy không mở được giao diện mới, ứng dụng tự mở giao diện cũ.

### Sửa lỗi

- **Tin bạn gửi từ điện thoại bị tính là tin mới**: Khi đang cuộn lên đọc tin cũ, nút cuộn xuống không còn đếm tin của chính bạn. Tin của bạn trong lịch sử nhóm và Cloud của tôi cũng không còn bị nhận nhầm là tin đến; tin đã lưu nhầm được hiện lại đúng bên khi hội thoại tải lịch sử.
- **"Xoá lịch sử trò chuyện"**: Ứng dụng hỏi trước, và chỉ xoá tin nhắn. Ghi chú nhóm và từ khoá theo dõi được giữ lại.
- **Tin trong "Đã lưu"**: Có nút "Bỏ hạn" để xoá hạn đã đặt mà vẫn giữ ghi chú.
- **Xoá dữ liệu cục bộ**: Khi phiên đăng nhập hết hạn giữa chừng, dữ liệu vẫn được xoá đúng tài khoản thay vì chỉ báo là đã xoá.
- **Ô thêm nhanh công việc (Ctrl+J)**: Dòng đang gõ không còn mất khi khoá ứng dụng hoặc khi hội thoại bị ẩn lại.
- **Giao diện mới trên Linux tối giản**: Không còn thoát ngay khi máy chưa cài phông chữ nào.
- **Giao diện mới trên Linux**: Biểu tượng cảm xúc hiện đủ màu, chế độ "Hệ thống" chọn đúng sáng hoặc tối, và cửa sổ mở đúng kích thước.
- **Giao diện mới**: Thanh trượt chỉnh được bằng phím mũi tên; đổi được kích thước cửa sổ "Danh sách nhắc hẹn" và cửa sổ xem trước tài liệu. Trên Windows, cửa sổ in ẩn và hiện cùng cửa sổ chính khi thu xuống khay.
- **Giao diện mới dùng ít bộ nhớ hơn khi không dùng tới**: Ảnh đã xem được trả lại khi cửa sổ ẩn, khoá hoặc để yên. Bộ đệm trên máy được tự dọn khi quá 64 MB.
- **Giao diện mới trên macOS**: Bộ cài kèm giao diện mới, với ba nút tròn bên trái, menu ứng dụng, thu về Dock khi đóng cửa sổ, ghim ghi chú trên cùng và mục "Quyền thông báo macOS" trong Cài đặt.

## [0.29.0-beta.4] - 2026-12-27

Bản thử nghiệm thứ tư của đợt thay nền giao diện. Giao diện mới nay có đủ các màn hình chính để dùng hằng ngày trên Windows. Mở như bình thường thì vẫn là giao diện cũ.

### Thêm mới

- **Cuộc gọi trên giao diện mới** (`--gpui`): Gọi và nhận cuộc gọi thoại, video, nhóm; trả lời nhanh, mời thêm người, chọn micro và camera.
- **Popup tin nhắn ở góc màn hình trên giao diện mới** (Windows): Trả lời nhanh, mở trò chuyện, và che nội dung khi khoá ứng dụng hoặc trò chuyện bị ẩn. Trên Linux, biểu tượng khay có chấm khi còn tin chưa đọc.
- **Số tin chưa đọc trên biểu tượng cửa sổ của giao diện mới** (Windows và Linux dùng X11).
- **Sao lưu, Google Drive và cập nhật trên giao diện mới**: Tự sao lưu và khôi phục; lưu ảnh, video, tệp lên Drive và xem dung lượng; tìm và cài bản mới. Khi công việc đang soạn chưa lưu, ứng dụng hỏi trước khi khởi động lại.
- **Ghi chú trên giao diện mới**: Bảng thẻ và cây trang, soạn theo khối, tìm kiếm, nhắc hẹn, đính kèm tệp, đưa tin nhắn vào ghi chú, thùng rác.
- **Công việc trên giao diện mới**: Danh sách, bảng và lịch; thêm nhanh, việc lặp lại, nhãn, tệp, nhắc hẹn, và tạo công việc từ tin nhắn.
- **Danh bạ**: Sắp xếp A-Z hoặc Z-A, lọc theo phân loại, và nút "•••" mở menu của hội thoại (ghim, phân loại, tắt thông báo…). Dùng được cả ở cửa sổ hẹp.
- **Dùng lại tên từ Zalo**: Bấm bút chì cạnh tên trong khung thông tin hội thoại để bỏ tên bạn đã đặt.
- **Dán ghi chú lên màn hình trên giao diện mới**: Sửa ngay trên ghi chú, ghim trên cùng, nhớ vị trí và ẩn khi khoá ứng dụng.
- **In ảnh trên giao diện mới**: Chọn máy in, khổ giấy, hướng, số bản, xoay, lật, màu, hoặc lưu trang in thành PNG.

**Cách dùng thử**

1. Nên tạo một bản sao lưu trước. Hai giao diện dùng chung dữ liệu và phiên đăng nhập, nên quay lại lúc nào cũng được.
2. Thoát hẳn ứng dụng: bấm chuột phải vào biểu tượng ở khay, chọn thoát.
3. Bấm chuột phải vào lối tắt 1807zalo, chọn **Properties**, thêm một dấu cách và `--gpui` vào cuối ô **Target**, rồi mở lại. Với bản portable, tạo lối tắt cho tệp `.exe` trước.
4. Muốn về giao diện cũ thì thoát hẳn rồi xoá `--gpui` khỏi lối tắt.

**Nên thử trên giao diện mới**

- Ghi chú và công việc: gõ tiếng Việt trong ô soạn, đặt nhắc hẹn gần giờ rồi chờ cửa sổ nhắc hiện ra.
- Cuộc gọi: gọi đi, nhận cuộc gọi thoại và video, đổi micro và camera, thu xuống khay khi đang gọi.
- Popup tin nhắn ở góc: trả lời nhanh, gõ dở rồi khoá bằng Ctrl+L, và thử với hai màn hình nếu có.
- Dán ghi chú lên màn hình, kéo sang chỗ khác, khoá rồi mở khoá.
- In một ảnh ra máy in thật, dọc và ngang.
- Sao lưu, kết nối Google Drive, tải một tệp lên rồi mở lại.
- Số tin chưa đọc trên thanh tác vụ, cả sau khi thu xuống khay rồi mở lại.

**Lỗi và giới hạn đã biết của giao diện mới**

- Thu xuống khay khi đang mở cửa sổ in thì cửa sổ in bị đóng.
- Thanh trượt chưa chỉnh được bằng phím mũi tên.
- Cửa sổ "Danh sách nhắc hẹn" và xem trước tài liệu chưa đổi cỡ được.
- Cuộc gọi, popup góc, ghi chú dán, in ảnh, Google Drive và cập nhật mới được kiểm tra tự động, chưa thử trên máy Windows thật.

### Thay đổi

- **Cài đặt riêng tư**: Bỏ công tắc "Không gửi trạng thái Đã nhận", vì ứng dụng không bao giờ gửi trạng thái này.
- **Danh bạ**: Tạm bỏ hai mục lời mời kết bạn và lời mời vào nhóm, vì ứng dụng chưa tải được lời mời nên hai mục này luôn trống.

### Sửa lỗi

- **Ghi chú và công việc của trò chuyện đang ẩn**: Được giấu hẳn cho tới khi bạn mở trò chuyện đó bằng mã PIN. Lời nhắc vẫn hiện nhưng không nêu nội dung.
- **Tên bạn đặt cho hội thoại**: Không còn bị tên từ Zalo ghi đè khi tải lại danh bạ.
- **Script đang viết**: Bấm "+ Mới" hoặc "Sửa" khi có phần chưa lưu thì ứng dụng hỏi trước, không còn xoá trắng ngay.
- **Rời nhóm không thành công**: Nhóm và tin nhắn không còn bị xoá khỏi máy khi Zalo từ chối hoặc mất mạng.
- **Người liên hệ được Zalo đổi mã**: Khi hội thoại chuyển sang mã mới, bản nháp, tệp chờ gửi, nhãn, ghim và các thiết lập đi theo.
- **Bấm Enter trên nút của cuộc gọi đến**: Chỉ chạy nút đang chọn, không nghe máy cùng lúc.
- **Gọi nhóm trên cửa sổ rất rộng**: Không còn bỏ sót người.
- **Màn hình khoá khi có cuộc gọi**: Khung báo cuộc gọi không còn đẩy nút "Quên mã khoá? Đăng xuất" khỏi màn hình.
- **Cuộc gọi ở giao diện sáng**: Đọc được chữ trạng thái camera.
- **Gọi lại ngay sau khi cúp máy**: Cửa sổ cuộc gọi mới không còn tự biến mất.
- **Cập nhật hoặc khôi phục khi đang gọi**: Không còn cắt ngang cuộc gọi. Ứng dụng nhắc kết thúc cuộc gọi trước.
- **Ghi chú đang sửa khi xoá dữ liệu cục bộ**: Phần chưa lưu được giữ thành ghi chú mới, và ứng dụng thoát được bình thường.
- **Đăng xuất khi đang gọi**: Kết thúc cuộc gọi trước khi đăng xuất.
- **Trả lời nhanh từ popup góc**: Không còn có thể tạo tin trùng hoặc để lại số chưa đọc.
- **Trả lời dở trong popup góc không còn mất**: Gõ trong popup được tính là đang dùng ứng dụng. Khi khoá hoặc thu xuống khay, phần đang gõ được giữ lại và hiện ra khi bạn quay lại.
- **Mở trò chuyện từ popup góc**: Chuyển về trang Tin nhắn khi đang ở trang khác.
- **Trò chuyện vừa bị ẩn**: Popup góc không còn lộ tên và nội dung.
- **Ghi chú dán màn hình**: Đang gõ thì ứng dụng không tự khoá.
- **Cửa sổ bản mới**: Ghi chú phiên bản không còn bị cắt khi đang tải.
- **Trang Cập nhật**: Nút không còn kẹt ở "Đang cập nhật…", và lỗi luôn hiện ra.
- **Lưu tệp lên Drive**: Dòng trạng thái dưới tệp đổi ngay sau khi bật.
- **Cửa sổ in ảnh**: Đóng khi đang in vẫn báo kết quả; "Thử lại" giữ góc xoay; Enter trên một nút không còn in cùng lúc; dùng cửa sổ in không bị tự khoá.

## [0.29.0-beta.3] - 2026-12-26

Bản thử nghiệm thứ ba của đợt thay nền giao diện. Mở như bình thường thì vẫn là giao diện cũ. Các bản sửa lỗi dưới đây có ở cả hai giao diện.

### Thêm mới

- **Giao diện mới (`--gpui`) có thêm nhiều màn hình**: Cài đặt, khoá ứng dụng và mã PIN ẩn trò chuyện, danh bạ, tìm người theo số điện thoại, nhiều tài khoản, nhật ký, Kho của Cloud, khung thông tin hội thoại, hồ sơ, phân loại và thư mục.
- **Giao diện mới làm được nhiều hơn với tin nhắn**: Thả cảm xúc, chia sẻ, ghim, đánh dấu sao, thu hồi, xoá, nhắc hẹn, hẹn giờ gửi, xem ảnh, phát video, mở và xem trước tài liệu, cửa sổ "Đã lưu".

**Cách dùng thử**

1. Nên tạo một bản sao lưu trước. Hai giao diện dùng chung dữ liệu và phiên đăng nhập, nên quay lại lúc nào cũng được.
2. Thoát hẳn ứng dụng: bấm chuột phải vào biểu tượng ở khay, chọn thoát.
3. Bấm chuột phải vào lối tắt 1807zalo, chọn **Properties**, thêm một dấu cách và `--gpui` vào cuối ô **Target**, rồi mở lại. Với bản portable, tạo lối tắt cho tệp `.exe` trước.
4. Muốn về giao diện cũ thì thoát hẳn rồi xoá `--gpui` khỏi lối tắt.

**Nên thử trên giao diện mới**

- Hai tài khoản: khi có tin mới ở tài khoản kia, xem số tin chưa đọc, âm báo và thông báo, cả khi đã khoá hoặc ẩn xuống khay.
- Chọn tệp ở một hội thoại, sang hội thoại khác rồi quay lại: tệp vẫn chờ ở chỗ cũ.
- Kéo và đổi cỡ cửa sổ "Đã lưu", "Lịch sử sửa", "Quản lý thư mục".
- Mở bản đồ, lăn chuột để phóng; mở ảnh thật lớn và để ý có bị khựng không.
- Các nhóm từng hiện tin của nhóm khác: mở lại và xem tin đã về đúng nhóm chưa.

**Giao diện mới chưa có**: gọi điện và nhận cuộc gọi, ghi chú, công việc, in ảnh, tệp trên Google Drive, sao lưu, kiểm tra bản cập nhật và thông báo nổi ở góc màn hình. Cần các phần này thì mở giao diện cũ.

### Thay đổi

- **Video, bản đồ và dấu trạng thái tin nhắn có kiểu mới**: Video tải ngay trên bong bóng. Bản đồ mở rộng phủ khung chat. Tin gửi đi dùng dấu tích, và chỉ báo "Đã nhận" khi có căn cứ.
- **Tệp và bản ghi âm chờ gửi ở lại đúng hội thoại**: Sang hội thoại khác thì chúng không đi theo nữa, và hiện lại khi quay về. Rời đi khi đang ghi âm thì micro dừng, đoạn đã thu được giữ.
- **"Đã lưu" giấu tin của hội thoại ẩn** cho tới khi nhập mã PIN, kể cả thông báo tới hạn.

### Đã bỏ

- **Mục "Báo xấu"** trong menu hội thoại và khung thông tin: Mục này chưa bao giờ gửi được gì cho Zalo. Hãy báo xấu trên Zalo điện thoại.

### Sửa lỗi

- **Tin của nhóm này hiện ở nhóm khác**: Không còn xảy ra, và tin đã lưu nhầm được đưa về đúng nhóm.
- **Nhiều tài khoản**: Ghi chú, script, kết quả tìm và việc xoá dữ liệu không còn lẫn sang tài khoản kia.
- **Lộ hội thoại ẩn**: Danh bạ, nhật ký, thông báo của tài khoản khác và ảnh, bản đồ, video đang mở không còn để lộ nội dung sau khi khoá.
- **Hẹn giờ và nhắc hẹn**: "Mai 8h" và "Tối nay" hiểu đúng ngày; sửa hoặc gửi ngay tin hẹn giờ không còn làm mất chữ hay mất tin.
- **Cửa sổ cuộc gọi**: Không còn bị cắt phần dưới; tên người trong cuộc gọi nhóm đọc được ở giao diện Sáng.
- **Báo kết quả đúng thật**: Thả cảm xúc, thu hồi, xoá, kết bạn, xoá script và tải nhật ký thất bại thì ứng dụng nói rõ.
- **Danh bạ**: Người lạ và tài khoản OA không còn bị tính là bạn bè; tên có dấu xếp đúng chữ cái.
- **Xoá hội thoại không thành** không còn làm mất chữ và tệp chưa gửi.
- **Dễ dùng hơn**: Phím Esc đóng được các cửa sổ còn thiếu, lăn chuột trên ảnh và bản đồ phóng vừa phải, đổi vị trí lưu trữ không làm đứng hình.

## [0.29.0-beta.2] - 2026-12-25

Bản thử nghiệm có giao diện mới để dùng thử trên Windows. Mở như bình thường thì vẫn là giao diện cũ. Gồm mọi thay đổi tới 0.28.4.

### Thêm mới

- **Giao diện mới, mở bằng `--gpui`**: Đăng nhập, khoá ứng dụng, danh sách hội thoại, đọc và gửi tin (chữ, ảnh, tệp, tin thoại, nhãn dán, emoji), trả lời, sửa tin, nhắc tên. Trông và dùng như giao diện cũ.

**Cách dùng thử**

1. Nên tạo một bản sao lưu trước. Hai giao diện dùng chung dữ liệu và phiên đăng nhập, nên quay lại lúc nào cũng được.
2. Thoát hẳn ứng dụng: bấm chuột phải vào biểu tượng ở khay, chọn thoát.
3. Bấm chuột phải vào lối tắt 1807zalo, chọn **Properties**, thêm một dấu cách và `--gpui` vào cuối ô **Target**, rồi mở lại. Với bản portable, tạo lối tắt cho tệp `.exe` trước.
4. Muốn về giao diện cũ thì thoát hẳn rồi xoá `--gpui` khỏi lối tắt.

**Giao diện mới chưa có**: gọi điện và nhận cuộc gọi, nhắc hẹn, tin hẹn giờ, thả cảm xúc, chia sẻ, thu hồi, xoá, ghim tin nhắn, xem ảnh phóng to, mở tệp và phát video, cài đặt, danh bạ, nhật ký, Kho, ghi chú, công việc, tự sao lưu và báo có bản cập nhật. Cần các phần này thì mở giao diện cũ.

### Thay đổi

- **Bong bóng "Đang soạn tin" gọn hơn**: Chữ và ba dấu chấm nằm chung một bong bóng. Trong danh sách hội thoại, ba dấu chấm hiện trên ảnh đại diện.

### Sửa lỗi

- **Mất chữ đang gõ**: Chữ gõ dở nay được giữ khi đổi tài khoản, đăng xuất hoặc thoát ứng dụng, và hiện lại khi mở lại.
- **Thiếu tin cũ**: Không còn nhảy qua một đoạn tin khi tải tin cũ hoặc chuyển qua lại giữa các hội thoại. Kết quả tìm trong hội thoại không còn thiếu và bấm vào là mở đúng tin.
- **Tài khoản đã hết phiên**: Xem được toàn bộ lịch sử đã lưu, và nút "Xem lịch sử đã lưu" hiện đúng khi mở ứng dụng.
- **Tin mới bị tính là đã đọc khi chưa xem**.
- **Lộ hội thoại ẩn**: Thông báo cảm xúc và từ khoá theo dõi không còn hiện nội dung của hội thoại ẩn.
- **"Báo xấu"**: Không còn báo đã gửi trong khi chưa gửi gì; ứng dụng hướng dẫn báo xấu trên Zalo điện thoại.
- **Nhãn dán**: Không gửi nhầm nhãn dán gợi ý đang bị che, không mất chữ khi đang sửa tin, mở được bộ nhãn khi còn từ khoá tìm, và có nút thử lại khi mạng lỗi.
- **Hiển thị**: Chữ đậm hiện đậm thật; sửa album thiếu giờ gửi, video và ảnh hiện bong bóng trống, danh sách nhắc tên che chữ đang gõ, cùng một số lỗi ở khối code, bản đồ và thẻ Zalo OA.

## [0.29.0-beta.1] - 2026-12-25

Bản thử nghiệm đầu tiên của đợt thay nền giao diện. Màn hình và cách dùng giữ nguyên; gồm mọi thay đổi tới 0.28.2.

### Thay đổi

- **Tách phần xử lý khỏi phần vẽ màn hình**: Tin nhắn, đồng bộ, cuộc gọi, ảnh, bảng màu và quy tắc giao diện nay chạy độc lập với thư viện đồ họa, để chuẩn bị cho giao diện mới. Dữ liệu và phiên đăng nhập không đổi định dạng.

## [0.28.4] - 2026-12-25

### Cải tiến

- **Biết khi nào đã hết tin lưu trên máy**: Trong chat 1-1, khi đã hiện mọi tin có trên máy, đầu hội thoại ghi rõ điều đó và có lối tắt để lấy tin cũ hơn từ điện thoại hoặc Zalo PC.
- **Nút "Tải thêm tin nhắn cũ" giải thích đúng hơn**: Chú thích nay nói rõ ứng dụng đọc tin trên máy trước, hết mới tải từ Zalo.

### Sửa lỗi

- **Mất một đoạn tin nhắn khi bấm "Tải thêm tin nhắn cũ"**: Sau khi chuyển sang hội thoại khác rồi quay lại, nút này có thể nhảy qua một đoạn ở giữa dù tin vẫn còn trên máy. Nay tin được tải lại liền mạch.

## [0.28.3] - 2026-12-25

### Sửa lỗi

- **Điện thoại vẫn báo chưa đọc sau khi đọc trên ứng dụng**: Xác nhận "đã xem" nay gồm mọi tin mới nhận và đủ thông tin của từng tin, thay vì chỉ tin cuối.
- **Menu "Đánh dấu đã đọc" chỉ có tác dụng trên máy**: Nay cũng báo "đã xem" lên Zalo, và hội thoại không hiện lại là chưa đọc sau khi mở lại ứng dụng.

## [0.28.2] - 2026-12-25

### Sửa lỗi

- **Đã đọc trên ứng dụng nhưng điện thoại vẫn báo chưa đọc**: Ứng dụng nay báo "đã xem" lên Zalo cho cả tin đến khi hội thoại đang mở, và khi mở hội thoại từ phím tắt, thông báo hay tìm kiếm; trước đây chỉ báo khi bấm vào danh sách. Xác nhận cũng gửi đúng mã tin và được gửi lại khi lỗi. Nếu bật **Không gửi trạng thái "Đã xem"** thì điện thoại vẫn giữ trạng thái chưa đọc.
- **Ứng dụng tắt hẳn sau khi cập nhật**: Bản mới nay tự mở lại sau khi bản cũ đóng xong. Nếu không mở được trên Windows, tệp chạy của bản cũ được khôi phục.
- **Tin bạn gửi trong nhóm hiện "đã xem" sai**: Thông báo có người vào, rời hoặc bị mời khỏi nhóm không còn làm các tin trước đó chuyển sang "đã xem", không kích hoạt cảnh báo từ khóa và giữ đúng thời gian.

## [0.28.1] - 2026-12-24

### Sửa lỗi

- **Tệp tự lưu lên Google Drive bị dừng với dòng "Tệp nằm ở máy chủ khác"**: Ứng dụng nay nhận ra đủ các máy chủ chứa tệp của Zalo, trong đó có `flchat.vn`, và tự lưu các tệp này. Tệp từng bị dừng vì lý do đó được tự thử lại.
- **Dòng trạng thái Drive hiện hai khung chú thích chồng nhau** khi rê chuột vào dòng bị cắt ngắn.

## [0.28.0] - 2026-12-24

### Tính năng mới

- **Tắt tự tải ảnh xem trước từ trang ngoài**: Mục mới trong **Cài đặt → Quyền riêng tư**, mặc định bật. Khi tắt, ứng dụng chỉ tự tải ảnh và thông tin liên kết từ máy chủ Zalo, nên trang ngoài không biết địa chỉ IP của bạn.

### Thay đổi

- **Bong bóng "đang soạn tin" dễ thấy hơn**: Ba chấm to hơn, nhún lên xuống và chuyển sang xanh, có tên người đang gõ bên cạnh ở cả chat riêng và nhóm.
- **Cầu Telegram bắt buộc có chủ**: `--tg-bridge` cần `--tg-owner` hợp lệ mới chạy. Trước đây thiếu hoặc gõ sai thì ai trong nhóm Telegram cũng gửi được tin Zalo bằng tài khoản của bạn.

### Sửa lỗi

- **Không hiện "đang soạn tin"**: Ứng dụng bỏ qua tín hiệu khi Zalo gửi ở dạng không mã hóa. Nay dạng này được đọc như các dạng còn lại.

### Bảo mật

- **Ảnh xem trước của liên kết không còn gọi được vào mạng nội bộ**: Ứng dụng từ chối địa chỉ nội bộ ghi trong liên kết hoặc khi bị chuyển hướng tới, và bỏ ảnh từ trang ngoài lớn hơn 20 MB.
- **Kết nối thời gian thực chỉ dùng `wss://` tới máy chủ Zalo**: Địa chỉ không mã hóa hoặc lạ bị bỏ qua, mã phiên không được gửi tới đó.
- **Cập nhật thư viện có lỗ hổng đã công bố**: `calamine`, `serde_json`, `tokio`, `url`, `cookie`.

## [0.27.2] - 2026-12-24

### Thay đổi

- **Lưu lên Google Drive từ tệp có sẵn trên máy**: Tài liệu và video bạn gửi đi, hoặc đã mở hay lưu về máy, được đưa lên Drive từ chính tệp đó, không tải lại từ Zalo. Nếu tệp đã bị sửa hoặc không còn trên máy, ứng dụng tải bản gốc về máy trước rồi mới đưa lên.

### Sửa lỗi

- **Một số tệp báo "Chưa có kết nối" khi lưu lên Google Drive dù mạng vẫn tốt**: Khi Zalo chuyển tệp sang máy chủ khác, ứng dụng chặn lại và báo nhầm là mất kết nối. Nay bấm **Lưu lên Drive** hoặc **Thử lại** thì tệp được tải giống như khi bấm **Mở**. Video được tải giống như khi bấm phát, và video đã phát trong ứng dụng được đưa lên từ bản có sẵn trên máy. Với tệp tự lưu, ứng dụng vẫn không tự tải từ máy chủ lạ và ghi rõ tên máy chủ.

## [0.27.1] - 2026-12-24

### Sửa lỗi

- **Tệp trong tin nhắn không có trạng thái Google Drive và không được tự lưu**: Phần lớn tệp, ảnh, video và tin thoại gửi hoặc nhận trực tiếp trong ứng dụng không được đưa vào danh sách lưu lên Drive. Nay các tệp này được nhận đúng, kể cả tệp cũ, và tệp của tin từ lúc bật tính năng sẽ tự được lưu bù.

## [0.27.0] - 2026-12-24

### Tính năng mới

- **Thấy ngay tệp đã lên Google Drive hay chưa**: Thẻ tài liệu luôn có một dòng trạng thái: chưa lưu, đang chờ, đang lưu, đã trên Drive, lỗi hoặc đã hết hạn trên Zalo. Tệp chưa lưu có nút **Lưu lên Drive** ngay trên thẻ. Với ảnh, video và tin thoại, nút hiện khi rê chuột. Danh sách **File** trong Thông tin hội thoại cũng có trạng thái và nút lưu.
- **Bật lưu tệp từ khung chat**: Bấm **Lưu lên Drive** khi chưa bật tính năng thì ứng dụng dẫn tới phần thiết lập, bật xong sẽ lưu luôn tệp vừa chọn.
- **Tải lên ngay cho một cuộc trò chuyện**: Thông tin hội thoại cho biết số tệp đang chờ và có nút tải lên ngay, không phải đợi lịch.
- **Giữ trên máy một tệp chỉ còn trên Drive**: Bấm chuột phải rồi chọn **Tải về và luôn giữ trên máy**, không cần mở tệp trước.
- **Đổi cách lưu ngay trong trang Dung lượng trên Drive**: Mỗi cuộc trò chuyện tốn nhiều nhất có ô chọn **Theo cài đặt chung**, **Luôn lưu** hoặc **Không lưu**.
- **Dùng chung kho tệp với máy khác**: Khi tài khoản đã có kho tệp từ máy khác, bấm **Nhập mật khẩu…** để khôi phục bản sao lưu mới nhất của máy đó.

### Thay đổi

- **Khôi phục trên máy mới rõ ràng hơn**: Màn kết quả có thêm số cuộc trò chuyện và số tệp đang nằm trên Drive. Danh sách bản sao lưu ghi rõ bản nào do máy khác tạo.
- **Enter trong ghi chú chỉ xuống dòng**: Trước đây mỗi lần Enter là một khối mới. Nay khối mới được tạo khi bấm **Thêm khối**, nút **+** cạnh khối hoặc Ctrl+Enter. Trong danh sách, Enter vẫn thêm mục; sau tiêu đề, Enter chuyển sang phần văn bản. Dán nhiều dòng chữ thường cũng nằm trong một khối. Phần mô tả công việc dùng chung cách gõ này.

### Sửa lỗi

- **Tin nhận được bị xếp nhầm cuộc trò chuyện**: Khi đồng bộ từ điện thoại, một số tin 1-1 gửi tới bạn có thể nằm ở một cuộc trò chuyện khác thay vì của người gửi. Nay tin luôn vào đúng chỗ.

## [0.26.0] - 2026-12-24

### Tính năng mới

- **Bấm vào tin để mở lại tệp từ Google Drive**: Tệp đã lên Drive có dòng "Trên Drive" dưới tin. Mở ảnh, video, ghi âm hoặc tài liệu thì ứng dụng lấy bản có sẵn trên máy, rồi tới Drive, sau cùng mới tới Zalo. Tệp đã hết hạn trên Zalo vẫn mở được, kể cả trên máy mới sau khi khôi phục. Có phần trăm tải và nút **Dừng**.
- **Tự dọn tệp trên máy sau khi đã lên Drive**: Video, tin thoại và tài liệu đã lên Drive được giữ trên máy 30 ngày kể từ lần mở gần nhất, rồi mở lại từ Drive khi cần. Đổi thành 7 ngày, xóa ngay hoặc không xóa tại **Cài đặt → Sao lưu**. Tệp chưa lên Drive, thư mục tải về và tệp gốc bạn đã gửi không bị đụng tới. Bấm chuột phải vào tin rồi chọn **Luôn giữ trên máy** để giữ hẳn một tệp.
- **Quản lý dung lượng trên Drive**: Xem kho tệp chiếm bao nhiêu theo loại, cuộc trò chuyện và tháng gửi, và chỗ còn trống trên Drive. Xóa được từng tháng, có thể tải về máy trước.
- **Hiệu ứng khi nhắn tin**: Tin bạn gửi trượt lên từ ô soạn tin, tin mới đến hiện dần, khung chat trôi nhẹ thay vì nhảy. Chỉ tin mới có hiệu ứng; mở hội thoại, tải tin cũ hay đồng bộ thì không.
- **Bong bóng "đang soạn tin"**: Khi người khác đang gõ, dưới tin cuối hiện ảnh đại diện và ba chấm nhấp nháy, thay cho dòng chữ phía trên ô soạn tin. Trong nhóm có kèm tên.
- **Tự tải tin nhắn cũ khi cuộn lên**: Gần tới đầu danh sách, ứng dụng tự tải thêm. Nút **Tải thêm tin nhắn cũ** vẫn còn để bấm khi cần.

### Thay đổi

- **Mở tài liệu đã lưu trên Drive**: Nút **Mở** mở tệp bằng ứng dụng trên máy. Tệp có thể chạy chương trình (như `.exe`) chỉ được hiện trong thư mục.
- **Cuộn chuột phản hồi nhanh hơn**: Mỗi nấc lăn hoàn tất nhanh gấp đôi. Trên Windows, độ dài mỗi nấc theo mục "số dòng mỗi lần cuộn" trong cài đặt chuột của máy.
- **Cuộn lên tin cũ mượt hơn**: Ứng dụng đo trước các tin sắp hiện ra nên không phải vẽ lại khung chat trong lúc cuộn.
- **Hiệu ứng nhỏ**: "Đã xem" sáng dần, tin được nhảy tới sáng lên rồi mờ dần, menu chuột phải và các biểu tượng cảm xúc trượt vào, nút cuộn xuống tin mới nhất hiện và ẩn dần. Tất cả theo mục **Cài đặt → Giao diện → Hiệu ứng chuyển động**.

### Sửa lỗi

- **Báo lỗi khi không tải được video hoặc ghi âm**: Trước đây ứng dụng im lặng hoặc hiện "Đang tải" mãi. Nay báo lý do, như tệp đã hết hạn, và bấm phát lại sẽ tải lại.
- **Nghe lại tin thoại**: Dùng bản đã tải thay vì tải lại mỗi lần bấm.

## [0.25.0] - 2026-12-24

### Tính năng mới

- **Chuyển sang máy mới giữ nguyên cài đặt và danh bạ**: Bản sao lưu nay có thêm cài đặt, danh bạ, hội thoại ghim, ẩn và tắt thông báo, mã PIN chat ẩn, trả lời nhanh, quy tắc trả lời tự động, sticker và bảng màu tùy chỉnh. Bản sao lưu mới cần phiên bản này trở lên để khôi phục; các bản cũ vẫn dùng được.
- **Hỏi khôi phục ngay lần đăng nhập đầu**: Trên máy chưa có dữ liệu, ứng dụng hỏi có lấy lại dữ liệu từ Google Drive hoặc tệp không. Khôi phục từ Drive xong, máy mới tự sao lưu hằng ngày với cùng mật khẩu.
- **Lưu ảnh, video và tệp lên Google Drive**: Bật tại **Cài đặt → Sao lưu**. Tệp được mã hóa trên máy rồi tải lên Drive của bạn; tệp giống nhau chỉ lưu một lần. Chat cá nhân và nhóm trong mục **Ưu tiên** tự lưu; mục **Khác** được hỏi một lần cho mỗi cuộc trò chuyện. Chọn được thời điểm tải lên, loại tệp và cách xử lý tệp lớn. Muốn lưu ngay một tệp, bấm chuột phải vào tin rồi chọn **Tải lên Drive ngay**. Bản này mới tải lên; mở lại tệp từ Drive sẽ có ở bản sau.

### Thay đổi

- **Cuộn bằng trackpad bám theo ngón tay**: Kéo đến đâu nội dung đi đến đó, không còn đi sau ngón tay hay trôi thêm khi dừng. Tốc độ trackpad chỉnh riêng tại **Cài đặt → Tin nhắn**, mặc định 1.3x.
- **Tốc độ cuộn chuột** mặc định là 1.8x (trước đây 2.2x). Máy đã lưu cài đặt giữ nguyên tốc độ cũ.

## [0.24.1] - 2026-12-24

### Sửa lỗi

- **Bấm vào tên được gắn (@)**: Mở đúng hồ sơ của người được gắn khi trong tin có hai người trùng tên, và trong tin có liên kết.
- **Gắn tên khi xóa bớt rồi gửi ngay**: Xóa một trong hai tên giống nhau rồi gửi liền vẫn giữ đúng người còn lại.
- **Đồng bộ từ điện thoại không còn bỏ sót tin ở giữa**: Trước đây, nếu ứng dụng vừa mở lại đã nhận vài tin mới thì lần đồng bộ sau bỏ qua các tin đến trong lúc tắt máy. Nay mỗi hội thoại được lấy tiếp từ lần đồng bộ hoàn tất gần nhất; hội thoại chưa từng đồng bộ được lấy từ đầu.
- **Nghe máy trên điện thoại thì máy tính ngừng đổ chuông**: Trước đây máy tính có thể đổ chuông lại sau khi bạn đã nghe trên điện thoại, kéo dài tới một phút hoặc để lại thẻ "Cuộc gọi nhỡ".
- **Icon tin nhắn tự xóa**: Thanh tiêu đề, menu "Thêm" và bảng thông tin dùng chung một icon đồng hồ bấm giờ. Bảng thông tin ghi thời gian dễ đọc ("1 giờ" thay cho "3600 giây") và nói rõ tính năng chỉ ẩn tin phía bạn, kể cả trong nhóm.
- **Xem lịch sử sửa**: Hiện lại các bản cũ của tin đã sửa, kể cả khi sửa nhiều lần. Trước đây danh sách này có thể trống.
- **Tin đã lưu và nhắc hẹn**: Vẫn gắn đúng tin sau khi tin được sửa hoặc nhận mã từ máy chủ.
- **Hiện "đang soạn thảo" khi người khác gõ tin**: Ứng dụng đọc được tín hiệu Zalo gửi về cho cả chat riêng và nhóm. Dòng này tắt ngay khi tin nhắn tới; trong nhóm, nếu chưa biết tên thì ghi "Có người đang soạn thảo…".
- **Ảnh trong tin nhắn không còn bị co, giãn**: Ảnh luôn giữ đúng tỉ lệ. Ảnh quá dọc hoặc quá nhỏ nằm giữa một khung nền trung tính thay vì bị kéo cho vừa.
- **Ảnh trong tin nhắn nét hơn**: Khi ảnh thu nhỏ của Zalo không đủ nét, ứng dụng hiện ảnh thu nhỏ trước rồi tự thay bằng bản nét. Việc này tốn thêm một ít dung lượng mạng.
- **Ảnh kèm chữ gọn hơn**: Ảnh tràn sát viền bong bóng, chữ xuống dòng theo bề rộng ảnh nên không còn khoảng trống bên cạnh. Ảnh ngang được hiển thị lớn hơn, và giờ gửi của ảnh thấp nằm dưới ảnh thay vì che nội dung.

## [0.24.0] - 2026-12-23

### Tính năng mới

- **Chọn chu kỳ sao lưu**: Hằng ngày, hằng tuần, hằng tháng hoặc chỉ khi bạn bấm. Nút **Sao lưu ngay** luôn dùng được, dù chọn chu kỳ nào.
- **Trang Sao lưu riêng trong Cài đặt**: Trên cùng cho biết dữ liệu đã được sao lưu chưa, lần gần nhất và lần tới. Thiết lập chỉ còn hai bước. Danh sách các bản sao lưu có nút **Khôi phục…** ngay từng dòng, và khôi phục xong có nút **Mở lại ngay**.

### Thay đổi

- **Lỗi cấu hình Google Drive** nay ghi rõ là chưa bật Google Drive API hay sai mã kết nối.

## [0.23.0] - 2026-12-23

### Tính năng mới

- **Tự động sao lưu hằng ngày**: Trong Cài đặt → Quản lý dữ liệu, bật một lần để ứng dụng tự tạo bản sao lưu có mật khẩu mỗi ngày khi đang mở. Bản sao lưu được lưu vào thư mục bạn chọn hoặc Google Drive, giữ 5 bản mới nhất của mỗi máy.
- **Kết nối Google Drive (đang thử nghiệm)**: Đăng nhập Google trên trình duyệt để lưu bản sao lưu lên Drive của bạn và khôi phục trên máy khác. Dữ liệu được mã hóa trước khi tải lên; ứng dụng chỉ thấy các tệp do chính nó tạo. Nút kết nối chỉ hiện ở bản đã đăng ký với Google, và trong giai đoạn thử nghiệm chỉ tài khoản được mời mới đăng nhập được.

## [0.22.1] - 2026-12-23

### Thay đổi

- **Dữ liệu trên máy được nâng cấp** để tin hẹn giờ giữ được người được gắn tên. Sau khi mở bản này, các bản 0.22.0 trở về trước không mở được dữ liệu đó nữa.

### Sửa lỗi

- **Gắn tên thành viên (@) trong nhóm**: Người được gắn tên nhận được thông báo và mọi người thấy tên nổi bật, thay vì chỉ thấy chữ `@Tên` thường. Áp dụng cho tin văn bản, trả lời, liên kết, chú thích ảnh, tin hẹn giờ và tin sửa lại. Chú thích có gắn tên được gửi thành tin riêng sau ảnh.
- **Nhắc tên từ thẻ thành viên**: Nhắc đúng người khi trong nhóm có hai người trùng tên, và vẫn gắn tên khi ô soạn đã có sẵn chữ `@Tên`.

## [0.22.0] - 2026-12-23

### Thay đổi

- **Menu chuột phải của tin nhắn gọn và rõ hơn**: Các mục được xếp lại theo nhóm: trả lời và sao chép, thao tác với ảnh/tệp, ghim và lưu, tạo ghi chú/công việc/lịch hẹn, cuối cùng là thu hồi và xóa. Công việc và lịch hẹn có biểu tượng riêng. Mục "Hẹn giờ / Nhắc hẹn" đổi tên thành **Hẹn giờ gửi tin nhắc…** vì mục này gửi tin vào hội thoại; muốn nhắc riêng mình, dùng **Nhắc tôi về tin này**.
- **Thêm thành viên nhóm**: Nút **Thêm thành viên** trong thông tin nhóm mở thẳng hộp mời, thay vì chỉ mở danh sách thành viên. Số thành viên hiện ngay ở tiêu đề mục.

### Sửa lỗi

- **Tìm bạn bè và hội thoại theo tên**: Gõ vài từ trong tên là ra, không cần liền nhau hay đúng thứ tự, ví dụ "MIC Linh" tìm được "MIC - Lê Tuấn Linh - TP TT CSKH". Tên khớp nhất hiện lên đầu danh sách hội thoại. Các ô tìm người, nhóm và hội thoại ở Danh bạ, Chuyển tiếp, Thêm vào nhóm, Ctrl+K, thành viên nhóm, ghi chú và công việc dùng chung cách tìm này, không cần gõ dấu.
- **Menu chuột phải của tin nhắn**: Không còn hai đường kẻ sát nhau, không còn hai mục sao chép ảnh trùng nhau, và menu của tin vị trí không còn bị tràn khỏi cạnh dưới cửa sổ.
- **Danh sách chưa đọc qua API/MCP**: Phần xem trước luôn lấy từ tin chưa đọc mới nhất, không lấy nhầm tin đã đọc.
- **Đánh dấu đã đọc qua API/MCP**: Khi Zalo từ chối, công cụ báo lỗi và không lưu mốc đã đọc.
- **Ghép lịch sử**: Không còn chậm dần khi cùng một tin được gộp nhiều lần.

## [0.21.0] - 2026-12-23

### Thêm mới

- **Kho Cloud**: Hội thoại **Cloud của tôi** có thêm nút **Tin nhắn | Kho** ở đầu khung. Kho hiện ảnh, video, file, link và ghi chú thành danh sách theo ngày, có tìm kiếm, sắp xếp và lọc theo loại. Bạn tạo thư mục rồi kéo mục vào, dùng menu "⋯", hoặc chọn nhiều mục để chuyển một lần. Mỗi mục nằm trong một thư mục; xóa thư mục không xóa tin. Thư mục chỉ lưu trên máy này theo từng tài khoản, không gửi lên Zalo. Kho chỉ hiện tin đã tải về máy; bấm **Tải thêm tin cũ** để lấy thêm.
- **Sao lưu mã hóa và khôi phục**: Trong **Cài đặt → Quản lý dữ liệu**, lưu tin nhắn, ghi chú, công việc và nhãn vào một tệp có mật khẩu (tùy chọn kèm ảnh, video, tệp), rồi khôi phục trên máy khác. Có thể đặt tệp trong thư mục Google Drive hoặc OneDrive. Việc khôi phục hoàn tất khi mở lại ứng dụng; tin hẹn giờ trong bản sao lưu được tạm dừng để tránh gửi trùng.

### Thay đổi

- **Khung soạn tin gọn hơn**: Ô nhập, công cụ và nút Gửi nằm chung một khung. Công cụ chia nhóm rõ ràng (ảnh, tệp, chụp màn hình | nhãn dán, ghi âm); hẹn giờ đứng cạnh nút Gửi. Nút Gửi đổi sang màu nhấn kèm chữ khi có nội dung, ví dụ "Gửi 2 ảnh".
- **Tệp đính kèm hiện ngay trong khung soạn tin**: Mỗi tệp có sẵn dấu bỏ chọn. Công tắc "Gửi ảnh HD" chỉ hiện khi có ảnh đang chờ gửi, không còn chiếm chỗ trên thanh công cụ.

## [0.20.0] - 2026-12-23

### Thêm mới

- **Tự động ghi âm cuộc gọi**: Bật trong **Cài đặt → Cài đặt chung → Âm thanh & Video cuộc gọi** để lưu mọi cuộc gọi thoại, video và nhóm thành tệp MP3 trên máy (kênh trái là bạn, kênh phải là người bên kia). Mặc định tắt; bật trước khi gọi, tệp chỉ bắt đầu từ lúc có người nghe máy. Khi đang ghi, cửa sổ cuộc gọi hiện dòng "Đang ghi âm cuộc gọi". Bên kia không được thông báo, hãy xin phép trước khi ghi âm.
- **Khử tiếng vọng khi gọi**: Khi gọi bằng loa ngoài, tiếng loa lọt vào micro được lọc bỏ, nên người bên kia ít nghe lại tiếng của chính họ và bản ghi âm sạch hơn. Đang thử nghiệm, mặc định tắt; bật trong **Cài đặt → Cài đặt chung → Âm thanh & Video cuộc gọi**.

### Thay đổi

- **Tin nhắn cuộc gọi gọn hơn**: Thẻ cuộc gọi chỉ còn một hàng: kết quả, thời lượng, giờ và nút gọi lại. Màu đỏ chỉ dành cho cuộc gọi đến bị nhỡ; huy hiệu trên icon cho biết gọi đến, gọi đi hay nhỡ.

### Sửa lỗi

- **Cuộc gọi thoại đến không còn bị báo là cuộc gọi video**: Trước đây mọi lời mời có kèm danh sách codec video đều bị coi là cuộc gọi video. Tin cuộc gọi đã lưu từ trước giữ nguyên nội dung cũ.
- **Tin cuộc gọi hiện đúng kết quả**: Cuộc gọi nhỡ hoặc bị bạn từ chối không còn hiện thành "Đã kết thúc", và giờ gọi trên thẻ gọi đi đã đọc được ở giao diện sáng. Khi bạn cúp máy trước lúc bên kia nghe, thẻ ghi "Bạn đã hủy".

## [0.19.0] - 2026-12-23

### Thay đổi

- **Chữ dễ đọc hơn trên màn hình 100%**: Chữ được căn nét ngang theo điểm ảnh, khoảng cách giữa các ký tự đều hơn, kể cả khi có dấu tiếng Việt chồng. Áp dụng cho cả font hệ thống lẫn Be Vietnam Pro.
- **Gợi ý trong ô nhập có màu xám**: Dòng gợi ý như "Tìm kiếm" không còn cùng màu với chữ đã gõ; dòng quá dài được rút gọn bằng dấu "…".

### Sửa lỗi

- **Tên hội thoại ở đầu khung chat bị cắt sớm**: Tên dùng hết phần trống cạnh nhãn "Nhóm", "Bạn bè"…; khi vẫn phải cắt, rê chuột để xem đủ.
- **Hàng tab bộ lọc bị cắt giữa chữ**: Tab không đủ chỗ (ví dụ "Người lạ") chuyển vào nút "…", có chấm đỏ khi bên trong có tin chưa đọc. Tab đang chọn luôn hiện.

## [0.18.0] - 2026-12-22

### Thêm mới

- **Chọn cảm xúc ngay trên tin nhắn**: Trỏ vào icon tim cạnh tin nhắn để chọn một trong 6 cảm xúc; bấm "+" để chọn thêm 18 cảm xúc khác.
- **Đọc nhanh tin dài ngay trong popup thông báo**: Tin dài có nút "Xem thêm" để mở nguyên văn, cuộn được và không tự tắt khi đang đọc.

### Thay đổi

- **Bong bóng tin nhắn gọn hơn**: Giờ gửi nằm cuối dòng chữ khi còn chỗ, cảm xúc gắn ở mép dưới bong bóng, phần trích dẫn và lề được thu gọn. Thẻ tập tin, ảnh và nhãn dán giữ cách trình bày cũ.
- **Popup thông báo gọn hơn**: Tên cuộc trò chuyện làm tiêu đề, bên dưới là người gửi và nội dung, có thêm giờ nhận. Số tin chưa đọc nằm ở góc avatar. Chỉ còn một nút "Mở chat", đổi thành "Gửi" khi bắt đầu gõ.

### Sửa lỗi

- **Hiện đúng cảm xúc nhận được**: Các cảm xúc ngoài 6 loại chọn nhanh (như 😂, 👌, 💔) không còn hiện thành dấu tròn hoặc thành trái tim.
- **Không còn mất chữ đang gõ trong popup**: Khi có tin từ cuộc trò chuyện khác, popup giữ nguyên người nhận và chữ đang gõ, tin mới chờ ở một dòng báo bên trên.
- **Bỏ chấm xanh "đang online" trong popup**: Chấm này luôn hiện kể cả khi người gửi không online.
- **Popup của tài khoản chạy nền không còn ô trả lời**: Ô này trước đây không gửi được tới đúng cuộc trò chuyện.
- **Danh thiếp hiển thị đúng**: Tin chia sẻ số điện thoại hiện thành thẻ danh thiếp có ảnh đại diện, tên, số điện thoại và nút sao chép số, thay vì một tấm ảnh kèm đoạn mã JSON. Các danh thiếp đã lưu từ trước cũng hiện đúng.

## [0.17.0] - 2026-12-22

### Thêm mới

- **Thêm thành viên vào nhóm**: Khung thông tin nhóm có nút "Thêm thành viên" để chọn một hoặc nhiều bạn bè chưa ở trong nhóm. Kết quả báo rõ ai đã vào nhóm, ai có thể đang chờ duyệt và ai không thêm được.
- **Chọn nơi lưu tập tin nhận được**: "Lưu về máy" mở hộp thoại chọn thư mục và tên tập tin, nhớ thư mục dùng lần trước, tải xong thì mở thư mục chứa tập tin. Thẻ tập tin có thêm nút "Mở thư mục", hiện nơi đã lưu và giờ gửi ngay trên thẻ. Ảnh và video vẫn lưu vào thư mục tải về như cũ.

### Sửa lỗi

- **Trang Ghi chú không còn trống khi đang gõ**: Thông báo "Bạn có một bản nháp chưa lưu" không còn chiếm hết trang và che danh sách ghi chú, và chỉ hiện khi cửa sổ ghi chú đã đóng.
- **Popup không còn bị nền tối che**: Sau khi đóng popup thành viên nhóm bằng cách bấm ra ngoài, lần mở sau popup vẫn sáng và bấm được. Hộp thoại chuyển tiếp tin nhắn, mã PIN ẩn trò chuyện và thông báo phiên bản mới cũng được sửa cùng lỗi.

## [0.16.0] - 2026-12-22

### Thêm mới

- **Ghi chú soạn theo khối**: Ghi chú gồm các khối như đoạn chữ, tiêu đề, danh sách, việc cần làm, trích dẫn, mã và ảnh. Gõ "/" để chọn loại khối, gõ nhanh kiểu Markdown, dán nhiều dòng thành nhiều khối, dán hoặc kéo thả ảnh vào chỗ đang soạn; khối có thể đặt màu nền.
- **Trang con và xem toàn trang**: Ghi chú có thể chứa trang con. "Toàn trang" hiện cây trang bên trái (kéo thả để sắp xếp, lối tắt Ghi nhanh / Gần đây / Có nhắc lịch) và mục lục trên màn hình rộng. Ctrl+P ở màn Ghi chú tìm trong mọi trang. Trang có thể gắn biểu tượng.
- **Trích tin nhắn vào ghi chú**: Menu của tin nhắn có mục "Trích vào ghi chú đang mở", thêm nội dung tin kèm liên kết về tin gốc.
- **Danh sách công việc, mục và việc con**: Gom việc theo danh sách và mục, kéo việc giữa các mục, thêm việc con có tiến độ. Khung chi tiết ở bên phải tự lưu khi ngừng sửa, có bình luận và lịch sử hoạt động lưu trên máy.
- **Dòng thời gian công việc**: Xem việc theo ngày, tuần hoặc tháng; kéo thanh để dời lịch, đặt việc này chờ việc khác.
- **Bộ lọc đã lưu và gửi công việc vào hội thoại**: Lưu lại cách lọc, nhóm và sắp xếp. Gửi tóm tắt công việc chỉ điền vào ô soạn tin, bạn tự bấm gửi. Bảng việc có thêm cột Địa điểm, Bắt đầu, Nhắc và kéo được bề rộng cột.

### Cải thiện

- **Tìm theo người gửi nhanh hơn**: Toán tử `from:` trong ô tìm kiếm không còn dò toàn bộ tin nhắn. Ứng dụng giữ một danh sách tên người gửi và chỉ mục theo tên, nên `from:tên` trả kết quả gần như tức thì kể cả khi lịch sử có hàng trăm nghìn tin. Kết quả giống hệt trước: vẫn khớp một phần tên, vẫn tính cả tên cũ của người đã đổi tên.
- **Đếm tin chưa đọc qua MCP/API nhanh hơn**: `zalo_list_unread` và `GET /api/v1/unread` không còn đọc mọi tin đến của mọi hội thoại; mỗi hội thoại nhảy thẳng tới tin sau mốc đã đọc (đo trên máy thử: 109 ms còn khoảng 1,4 ms với 200 nghìn tin, 2 nghìn hội thoại). Mã tin được so như số: bỏ qua số 0 đứng đầu, mã dài hơn 18 chữ số không được đếm; hai hội thoại cùng thời điểm tin mới nhất được xếp theo mã hội thoại.
- **Cái giá của hai chỉ mục trên**: lưu tin mới chậm hơn khoảng 28 % và lịch sử lớn thêm khoảng 10 MB cho mỗi 200 nghìn tin (đo trên máy thử, trong bộ nhớ).

### Lưu ý khi nâng cấp

- **Dữ liệu lên phiên bản 14**: Lần mở đầu tiên, dữ liệu lịch sử được nâng lên phiên bản 14 (thêm bảng việc, khối ghi chú, bộ lọc đã lưu, chỉ mục tên người gửi và chỉ mục tin chưa đọc; không sửa tin nào nên không tạo bản sao lưu). Sau đó các bản ứng dụng cũ hơn sẽ báo "Phiên bản dữ liệu mới hơn ứng dụng" và không mở hay nhập được tệp lịch sử này.

### Sửa lỗi

- **Quét chọn chữ trong tin nhắn**: Kéo chuột để chọn chữ trong tin nhắn rồi Ctrl+C lại hoạt động, kể cả khi chọn qua nhiều tin. Trước đó vùng chọn bị mất ngay khi bắt đầu kéo.
- **Trạng thái micro khi gọi 1-1**: Người bên kia thấy đúng micro của bạn đang bật hay tắt; trước đó trạng thái bị ngược.
- **Tin nhắn thoại gửi tới**: Tin thoại hiện đúng là "Tin nhắn thoại" kèm thời lượng và nghe được trên Windows, thay vì hiện đường link, tiêu đề "Video" hoặc sai thời lượng.
- **Trình xem ảnh**: Ảnh thu nhỏ trong dải ảnh không còn bị tải lại liên tục, nên ảnh không nhảy qua lại giữa nét và mờ.

## [0.15.0] - 2026-12-21

### Thêm mới

- **Báo lỗi đăng nhập rõ ràng**: Đăng nhập bằng mật khẩu thất bại thì hiện lý do bằng tiếng Việt kèm cách xử lý, thay cho thông báo lỗi kỹ thuật thô: không kết nối được máy chủ, máy chủ bận, đăng nhập quá nhiều lần, phiên bản ứng dụng chưa tương thích, không lấy được thông tin tài khoản, hoặc máy chủ từ chối (kèm mã lỗi). Bản phát hành ghi chi tiết lỗi vào tệp `login_errors.log` trong thư mục dữ liệu để hỗ trợ tra cứu; mật khẩu, cookie, khoá phiên và các thông tin nhạy cảm khác được che trước khi ghi.

### Giao diện

- **Biểu tượng thống nhất**: Các nút và nhãn trước đây dùng emoji (bảng thông tin hội thoại, kịch bản, hẹn giờ gửi, mục đã lưu, trình xem tệp, bong bóng tin nhắn, cảm xúc) nay dùng bộ biểu tượng Lucide chung. Ô tìm kiếm trong danh sách thành viên nhóm và trong xem trước tài liệu dùng khung tìm kiếm chuẩn.

- **Logo mới tông cam đồng**: Icon ứng dụng đổi sang logo Zalo màu cam đồng, chuyển màu chéo từ cam (#DA4C00) ở góc trên trái sang đồng sẫm ở góc dưới phải; bong bóng và chữ vẫn trắng. Ở cỡ nhỏ (thanh tiêu đề, khay hệ thống, icon ≤ 48px) chỉ giữ chữ "Z" phóng to cho dễ nhìn. Áp dụng cho cửa sổ, taskbar (kể cả badge tin chưa đọc), khay hệ thống, file `.exe` và các gói `.deb`/`.rpm`/AppImage/DMG. Logo được tạo lại bằng `scripts/generate_logo.py` từ logo Zalo gốc.

### Cải thiện

- **Giao diện không khựng khi lưu**: Lưu nháp, lời nhắc, lịch hẹn gửi tin, theo dõi nhóm, ghi chú nhóm và bảng ghi chú cá nhân (lưu thẻ, hoàn tác, sắp xếp, xoá vĩnh viễn) chạy ở nền thay vì trên luồng giao diện. Nháp vừa xoá không bị khôi phục nhầm; lưu thất bại thì có thông báo.

### Sửa lỗi

- **Sao chép tin ảnh**: "Sao chép tin nhắn" trên tin ảnh hoặc tệp ảnh nay chép chính bức ảnh vào bộ nhớ tạm (giống "Sao chép ảnh"), không còn chép chữ "[Hình ảnh]".
- **MCP: tin chưa đọc của hội thoại đã gắn**: `zalo_list_unread` cho client gắn với một hội thoại không còn trả về rỗng khi hội thoại đó nằm sau hơn 500 hội thoại chưa đọc khác.

## [0.14.1] - 2026-12-21

### Cải thiện

- **Nhập lịch sử không làm đứng ứng dụng**: "Nhập lịch sử" trong Cài đặt chạy ở nền, nên trong lúc nhập bạn vẫn cuộn, đọc và gõ tin bình thường; xong thì có thông báo số tin đã nhập. Mỗi lúc chỉ nhập một lần, và không thể nhập trong khi đang xoá dữ liệu cục bộ (hay ngược lại). Nếu bạn đã chuyển sang tài khoản khác khi việc nhập xong, ứng dụng chỉ báo kết quả, không đụng danh sách hội thoại đang mở.
- **Phím Esc đóng đúng cửa sổ**: Khi có nhiều cửa sổ hoặc bảng chồng lên nhau, Esc đóng cái mở sau cùng (ví dụ đóng hộp "Có gì mới" hay cài khoá ứng dụng trước, rồi mới đến Cài đặt). Ctrl+1..6 không chuyển trang khi đang có cửa sổ mở.
- **Chuyển trang nhất quán**: Rời trang Công việc khi đang sửa thì ứng dụng hỏi trước; ghi chú đang soạn được lưu trước khi chuyển trang. Đóng hộp "thêm tin vào ghi chú" thì quay về đúng trang trước đó.
- **Ít ghi đĩa hơn khi có nhiều tin đến**: Danh sách hội thoại được ghi xuống tệp tối đa 3 giây một lần thay vì sau mỗi lô tin; lỗi ghi được ghi vào nhật ký và thử lại.

### Sửa lỗi

- **Không mất thay đổi Cài đặt khi thoát**: Thay đổi Cài đặt vừa làm (kể cả khi đang kéo thanh trượt) được ghi ngay khi thoát ứng dụng, khi ứng dụng tự khởi động lại sau cập nhật và khi chuyển tài khoản.
- **Thông báo có nút Hoàn tác không bị mất** khi đang có nhiều thông báo lỗi được ghim; lỗi thật hiện ở mức "Lỗi" thay vì thông báo thường.
- **Không xoá được tài khoản đang nhập lịch sử**: "Xoá tài khoản đã lưu" bị từ chối, kèm thông báo, khi đang nhập lịch sử vào chính tài khoản đó; nếu không, việc nhập có thể tạo lại dữ liệu của tài khoản vừa xoá.
- **Thoát và chuyển tài khoản không chờ quá lâu**: Thời gian chờ ghi dữ liệu khi thoát hoặc chuyển tài khoản không còn có thể kéo dài gấp đôi. Xoá dữ liệu cục bộ của một tài khoản không còn bỏ dở danh sách hội thoại đang chờ ghi của tài khoản khác.

## [0.14.0] - 2026-12-21

### Thêm mới

- **Chọn nhiều tin nhắn để xóa**: Bấm chuột phải vào tin, chọn "Chọn nhiều tin nhắn" rồi bấm vào các tin cần chọn (album ảnh được chọn cả cụm). Thanh phía trên ô soạn tin cho xóa tất cả tin đã chọn ở phía bạn sau một bước xác nhận; Esc để hủy.
- **"Mở thư mục" cho tệp gửi tới**: Menu của tệp, video và tin thoại có mục "Mở thư mục", mở trình quản lý tệp và chọn sẵn tệp đã tải. Tệp chưa có trên máy thì được tải về rồi tự mở thư mục.
- **Sao chép ảnh**: Ảnh trong tin nhắn và trong trình xem ảnh phóng to có thêm "Sao chép ảnh", đưa ảnh vào bộ nhớ tạm để dán vào ứng dụng khác (Windows).
- **Băng báo kết nối**: Khi mất kết nối máy chủ tin nhắn, phía trên hội thoại hiện băng báo đang kết nối lại, kèm nút "Thử lại" để kết nối ngay.
- **Proxy cho cả kết nối tin nhắn**: Proxy HTTP và SOCKS5 trong cài đặt nay áp dụng cho cả kết nối websocket, không chỉ yêu cầu web. Proxy đã lưu mà không hợp lệ thì tài khoản bị chặn kết nối và có thông báo, không lặng lẽ đi thẳng.
- **Tải tệp bền hơn**: Tải tệp hiện tiến độ và có nút "Hủy". Mạng chập chờn thì tự thử lại và tải tiếp phần còn lại khi máy chủ hỗ trợ (có ETag mạnh); nếu không thì báo lỗi để tải lại từ đầu.
- **Thông báo không che mất lỗi**: Tối đa 3 thông báo hiện cùng lúc. Thông báo lỗi được ghim, không bị thông báo khác đè lên và không tự tắt, nên nút "Thử lại" vẫn còn đó. Cảnh báo hiện ở mức riêng và tự tắt sau 8 giây.
- **Tìm trong Cài đặt**: Ô "Tìm trong Cài đặt…" tìm theo tên tùy chọn (gõ không dấu cũng được) và cuộn tới đúng dòng. Thay đổi Cài đặt được gộp lại trước khi ghi xuống máy, không ghi liên tục khi kéo thanh trượt.
- **Phím tắt chuyển trang**: Ctrl+1..6 chuyển nhanh giữa các trang, kể cả từ trang Công việc. "Cloud của tôi" mở đúng hội thoại Cloud của tài khoản.
- **Trình đọc màn hình**: Các công tắc trong ứng dụng được trình đọc màn hình đọc đúng tên và trạng thái bật/tắt.

### Sửa lỗi

- **Gửi tin đúng thứ tự, không mất tin**: Tin gửi vào cùng một hội thoại đi đúng thứ tự. Nội dung đang gửi được lưu trước khi gửi, nên nếu ứng dụng tắt hoặc chuyển tài khoản giữa chừng, nội dung được đưa lại vào ô soạn và báo "không rõ đã gửi". Gửi liên kết lỗi mà không rõ máy chủ đã nhận chưa thì không tự gửi lại bản chữ, tránh tin trùng.
- **Trả lời tự động theo từng tài khoản**: Quy tắc trả lời tự động tách riêng cho mỗi tài khoản và chỉ trả lời tin đến của đúng tài khoản đó. Tin không có mã máy chủ thì không trả lời tự động.
- **Đăng nhập không làm đứng ứng dụng**: Đăng nhập QR hoặc mật khẩu không còn khóa các thao tác khác trong lúc chờ mạng. Bấm "Dùng mã QR khác" hoặc chuyển tài khoản giữa chừng thì lượt đăng nhập cũ bị bỏ, không ghi đè.
- **Không mất tin khi tắt ứng dụng**: Ứng dụng chỉ xác nhận tin với máy chủ sau khi đã ghi xong xuống máy, và chờ ghi xong trước khi thoát hoặc chuyển tài khoản.
- **Nhiều tài khoản**: Ảnh và tệp tải về luôn lưu vào thư mục của tài khoản đã yêu cầu. Chuyển tài khoản không còn có thể để giao diện kẹt ở trạng thái "đang chuyển".

### Khác

- CI chạy kiểm tra trên Windows cho mỗi pull request.

## [0.13.3] - 2026-12-21

### Sửa lỗi

- **Gợi ý nhắc tên (@)**: Bấm ↑/↓ trong danh sách gợi ý không còn làm mất mục đang chọn hay đóng danh sách; danh sách tự cuộn theo mục đang chọn khi có hơn 6 thành viên.

## [0.13.2] - 2026-12-20

### Sửa lỗi

- **Kết nối tin nhắn tự hồi phục**: Ứng dụng phát hiện kết nối nhận tin bị treo (không phản hồi quá 45 giây) và tự kết nối lại, thay vì im lặng không nhận tin mới. Khi máy chủ từ chối phiên đăng nhập, ứng dụng dừng thử lại và kiểm tra lại phiên trước khi báo hết hạn. Kết nối của tài khoản này không bao giờ bị dùng cho tài khoản khác khi chuyển tài khoản.
- **Thanh điều hướng tô sáng đúng mục**: "Cloud của tôi" chỉ sáng khi bạn mở nó bằng chính mục đó ở thanh bên trái. Mở Cloud từ danh sách tin nhắn thì "Tất cả tin nhắn" vẫn sáng; "Tất cả tin nhắn" cũng sáng ở mọi thẻ lọc (Cá nhân, Nhóm, Người lạ).
- **Thẻ "Phiên bản ứng dụng" trong Cài đặt**: Nút "Kiểm tra cập nhật" không còn bị bóp thành một cột chữ dọc khi khung hẹp. Các nút nằm ở hàng riêng, tự xuống dòng; nút xem ghi chú đổi thành "Có gì mới ở v…".
- **Ghi chú phát hành dễ đọc hơn**: Giữ đúng tiêu đề từng mục, mỗi thay đổi có tiêu đề in đậm và phần giải thích thụt lề bên dưới. Không còn hiện link dạng thô, danh sách PR tự sinh hay dòng "Full Changelog". Thông báo có bản mới chỉ liệt kê các tiêu đề ngắn.

## [0.13.1] - 2026-12-20

### Sửa lỗi

- **Nút trên thẻ tệp bấm lại có tác dụng**: "Mở", "Lưu về máy" và "Xem trước" trên tin nhắn tệp không còn bị bỏ qua khi bấm bằng chuột. Lỗi có từ 0.13.0, khi bật "Chỉ vẽ tin nhắn đang hiển thị (mượt hơn)": mỗi lần nhấn chuột, danh sách vẽ lại toàn bộ và xê dịch, nên nút không còn dưới con trỏ lúc nhả chuột. Nay danh sách chỉ vẽ lại toàn bộ khi bạn thật sự kéo chuột (bôi đen chữ, kéo thanh cuộn). Nếu đã tắt công tắc này để tránh lỗi, bạn có thể bật lại.
- **Nhiều tài khoản**: Lệnh gửi tin, thao tác trên tin nhắn, cuộc gọi, hội thoại và bạn bè gắn với tài khoản đã thực hiện chúng, nên chuyển tài khoản giữa chừng không còn làm kết quả rơi sang tài khoản khác. Chuyển tài khoản không phải chờ lượt tải tin đang chạy.
- **Hội thoại**: Xóa hội thoại xóa trên máy trước, xóa luôn dữ liệu liên quan và báo đúng kết quả.
- **Tin chưa đọc**: Mốc đã đọc chỉ tiến về phía trước, không còn lùi lại sau khi đồng bộ.
- **Soạn tin**: Bản nháp được giữ khi chuyển hội thoại từ kết quả tìm kiếm. Sửa tin dừng lại nếu thu hồi tin cũ không thành.
- **Bảo mật nhật ký**: Nhật ký kết nối, yêu cầu mạng và cầu nối Telegram không còn ghi dữ liệu nhạy cảm. Thông báo có bản cập nhật gửi qua thông báo hệ thống thay vì chạy lệnh PowerShell.

## [0.13.0] - 2026-12-18

### Công việc: sắp xếp, thao tác nhanh và chế độ Bảng

- **Thêm nhanh hiểu thêm cách viết**: "30 phút nữa", "sau 2 tiếng", "3 ngày nữa", "mốt", "chủ nhật", "thứ 6 tuần sau", "9 giờ 30", "lúc 14h", "chiều 3h", "3h chiều", "tối nay", "sáng mai". Gõ không dấu vẫn hiểu; chữ dễ nhầm khi bỏ dấu (mot, thu, toi…) chỉ được tính khi cả dòng không dấu. Giờ đã qua hôm nay thì hiểu là ngày mai. Chip xem trước ghi "· tự hiểu"; nút "Không phải ngày giờ" giữ nguyên các chữ đó trong tiêu đề.
- **Hạn ghi kiểu tương đối**: "Quá hạn 2 ngày" (đỏ), "17:00 · còn 2 giờ" và "Ngày mai, 09:00" (vàng), "T2, 21/12, 09:00 · còn 3 ngày".
- **Nhóm và sắp xếp**: Thêm nhóm "Sau 7 ngày"; việc đã xong và đã hủy dồn vào nhóm "Đã xong" ở cuối, thu gọn sẵn. Chọn "Nhóm: Hạn / Trạng thái / Ưu tiên / Nhãn / Hội thoại / Không nhóm" và "Sắp xếp: Hạn gần nhất / Ưu tiên cao trước / Mới tạo / Tên A–Z".
- **Menu chuột phải trên dòng**: Mở, Hoàn thành, Trạng thái, Ưu tiên, Hạn (Hôm nay, Ngày mai, Thứ 2 tới, Bỏ hạn), Mở tin gốc, Hủy công việc.
- **Bàn phím**: ↑/↓ chuyển dòng (cửa sổ chi tiết đang mở đi theo nếu chưa có thay đổi), Enter mở, Ctrl+Enter hoàn thành, "/" vào ô tìm, Esc bỏ chọn.
- **Chọn nhiều**: Ô vuông hiện khi rê chuột lên dòng (ô tròn vẫn là hoàn thành). Thanh "Đã chọn N" có Chọn cả trang, Hoàn thành, Ưu tiên, Hạn, Gắn nhãn, Hủy công việc. Việc nào không đổi được (việc lặp lại, đã đổi ở nơi khác) được bỏ qua và nêu lý do.
- **Chế độ Bảng**: Danh sách | Bảng | Lịch. Bảng có bốn cột Chưa làm, Đang làm, Chờ xử lý, Đã xong; kéo thẻ sang cột khác để đổi trạng thái.
- **Ctrl+J ở mọi màn hình**: Mở ô "Thêm công việc nhanh". Nếu đang mở một hội thoại thì có sẵn lựa chọn gắn hội thoại đó vào công việc. Enter thêm rồi đóng, Shift+Enter thêm và giữ ô mở.
- **Nhắc việc**: Cửa sổ nhắc có "Để sau: 10 phút · 30 phút · 1 giờ · Sáng mai" thay cho một nút "Để sau 15 phút".
- **Xóa công việc**: Công việc giờ xóa được từ menu "⋯" trong cửa sổ chi tiết, menu chuột phải trên dòng và nút "Xóa…" trên thanh chọn nhiều. Luôn có hộp xác nhận nêu số tệp đính kèm sẽ bị xóa theo; việc đã đổi ở nơi khác được giữ lại và nêu lý do.
- **Menu "⋯" gọn hơn**: Chỉ còn các thao tác trên cả công việc: Mở tin gốc, Gỡ liên kết tin gốc, Nhân bản công việc (Ctrl+D), Sao chép nội dung, Tệp trong hội thoại, Đánh dấu đã hủy, Xóa công việc. Bản sao mở ra chưa lưu, chưa hoàn thành và không mang tệp đính kèm. Bỏ mục "Thao tác" lặp lại ở cột phải. Menu chuột phải cũng có Nhân bản và Sao chép nội dung.
- **Sửa lỗi cửa sổ chi tiết**: Cửa sổ Công việc và Ghi chú không còn đè lên thanh điều hướng bên trái, kể cả khi Phóng to. "Thu về cỡ cũ" trả cửa sổ về đúng chỗ và cỡ trước khi phóng to; cửa sổ không nở rộng quá 792px (ghi chú) hay 1132px (công việc). Khi phóng to, nội dung nằm trong một cột giữa dễ đọc (ghi chú 760px, công việc 1100px).

### Ghi chú và Công việc dùng chung một kiểu điều khiển

- **Nút "Lọc" của Ghi chú**: Thành chip "Lọc · n" giống chip "Bộ lọc" của trang Công việc; các ô tích trong bảng lọc dùng cùng kiểu viền.
- **Ô tìm và mục menu**: Bộ lọc Hội thoại của Công việc, ô chọn Nhãn và Người liên quan trong cửa sổ chi tiết dùng chung ô tìm và mục menu với phần còn lại của ứng dụng.
- **Sửa lỗi hiển thị**: Danh sách trong "Quản lý nhãn" không còn bị ép còn 2 dòng; dòng hướng dẫn kéo để sắp xếp không còn hiện ô vuông; hàng nút của hộp nhập ghi chú không còn kéo dài hết chiều cao.

## [0.12.0] - 2026-12-18

### Ghi chú nhanh hơn, kiểu Sticky Notes

- **Thao tác ngay trên thẻ**: Ở tab Tất cả, rê chuột hoặc dùng Tab tới một thẻ để hiện Màu · Ghim · Lưu trữ · Xóa ở hàng dưới thẻ; phím P (ghim), E (lưu trữ), Delete (xóa) khi thẻ đang có tiêu điểm. Hàng này luôn giữ chỗ nên bảng không nhảy khi rê chuột, và bên trái ghi giờ sửa ("Sửa 14:20", "Sửa 12/12").
- **Hoàn tác**: Lưu trữ hoặc chuyển ghi chú vào thùng rác từ thẻ không còn phải mở ghi chú; thông báo có nút "Hoàn tác" trả lại ghi chú như cũ, kể cả lịch nhắc.
- **Lọc**: Nút "Lọc" cạnh ô tìm với Đã ghim, Có nhắc, Có tệp, Có checklist, Từ tin nhắn; nút hiện số bộ lọc đang bật.
- **Ctrl+Shift+N ở mọi màn hình**: Mở ghi chú mới trong cửa sổ nổi ngay trên màn đang dùng (Tin nhắn, Công việc…), không phải chuyển trang. Có trong bảng phím tắt Ctrl+/.
- **Sắp xếp tay**: Kéo thả thẻ hoặc Alt+mũi tên khi thẻ có tiêu điểm để đổi thứ tự trong nhóm Đã ghim / Ghi chú khác (khi không tìm kiếm hay lọc). Thứ tự được giữ khi sửa ghi chú; ghi chú mới vẫn lên đầu.
- **12 màu giấy**: Bảng màu pastel mới (Vàng, Xanh chanh, Xanh lá, Xanh ngọc, Xanh dương, Chàm, Tím, Hồng, Đỏ, Cam, Nâu, Xám) có màu nền và màu chữ riêng cho giao diện sáng và tối; màu đã chọn trước đây giữ nguyên.
- **Thêm nhãn tại chỗ**: Ô "+ Thêm nhãn" trong popover Nhãn của ghi chú tạo nhãn mới (hoặc dùng nhãn trùng tên) và gắn luôn.
- **Dán lên màn hình**: Menu ⋮ của ghi chú → "Dán lên màn hình" mở ghi chú thành cửa sổ riêng, mặc định luôn ở trên cùng, tối đa 8 cái. Mỗi cửa sổ nhớ vị trí, cỡ và chế độ luôn ở trên, mở lại khi khởi động. Sửa nội dung và đánh dấu checklist ngay trên cửa sổ; chỉ đọc khi cùng ghi chú đang mở trong ứng dụng. Ẩn khi khóa ứng dụng, tự gỡ khi ghi chú vào thùng rác.

## [0.11.0] - 2026-12-18

### Chat mượt hơn khi hội thoại có nhiều tin

- **Đo độ mượt chi tiết hơn** (`ui_slow.log`): Tách riêng thời gian gộp tin, lọc tìm kiếm, chuẩn bị và vẽ danh sách tin; đếm số tin đang giữ, số hàng được vẽ, số lượt vẽ lại và độ trễ của hàng đợi sự kiện. Cứ 10 giây ghi một dòng tóm tắt (p95, lớn nhất) nếu có khung hình quá 16,7 ms, và ghi một dòng thông tin máy (GPU, tỉ lệ màn hình, cỡ cửa sổ, mã commit) khi mở app. Vẫn chỉ ghi số và tên công đoạn, không ghi nội dung chat.
- **Cuộn chat nhẹ hơn khi có nhiều tin**: Kết quả tìm trong hội thoại và lọc tin gắn sao được tính một lần mỗi khi dữ liệu đổi, không tính lại mỗi khung hình; số kết quả trên thanh tìm lấy từ chính danh sách đó (nên khớp với danh sách đang hiện khi bật cả lọc sao). Tra tin được trích dẫn dùng bảng tra theo mã thay vì quét cả hội thoại cho từng bong bóng. Tên và ảnh thành viên nhóm chỉ dựng lại khi danh bạ hoặc thành viên đổi.
- **Chỉ vẽ tin nhắn gần màn hình, giữ đúng chỗ đang đọc** (`src/row_layout.rs`, `src/gui/chat_culling.rs`): Khung chat chỉ vẽ các tin trong vùng nhìn và thêm 400 điểm mỗi phía; phần còn lại được giữ chỗ bằng chiều cao đã đo hoặc ước lượng. Khi tin cũ được tải thêm, ảnh tải xong, bản dịch về hay tin mới đến, tin đang đọc đứng yên thay vì bị đẩy đi. Tin đang nhảy tới, tin đang mở menu hoặc đang dịch luôn được vẽ. Khi đang bôi đen chữ hoặc giữ chuột trái, khung chat tạm vẽ đầy đủ như cũ. Nút "cuộn xuống" hiện số tin mới đến khi đang xem tin cũ. Có công tắc "Chỉ vẽ tin nhắn đang hiển thị (mượt hơn)" trong Cài đặt, mặc định bật; nếu vị trí đọc bị giật qua lại liên tục, app tự tắt cách vẽ này cho cuộc trò chuyện đó đến khi mở lại app.
- **"Tải thêm" đọc tin cũ theo trang** (`src/store.rs`, `src/gui/worker.rs`): Từ lần bấm thứ hai, mỗi lần chỉ đọc 300 tin ngay dưới tin cũ nhất đã đọc từ SQLite, thay vì đọc lại toàn bộ `số tin đang có + 300` tin mới nhất; giao diện chỉ nhận trang mới. Tin cũ không có thời gian vẫn được nạp cùng lần đọc đầu. Hai câu tra mã tin phía máy (`cli_msg_id`) nay dùng chỉ mục thay vì quét cả cuộc trò chuyện.
- **Bấm trích dẫn mở được cả tin gốc chưa tải** (`src/history_jump.rs`): Nếu tin gốc chưa có trong khung chat, ứng dụng tìm nó trong tin nhắn đã lưu trên máy (theo mã tin và mã phía máy) rồi nạp liền mạch các tin từ tin gốc tới phần đang xem, tối đa 3.000 tin; xa hơn thì báo ngày gửi của tin gốc. Không có trên máy thì báo "Chưa có tin nhắn gốc trên thiết bị này". Sau khi nhảy có nút "Quay lại chỗ đang đọc". Nhảy tới tin của lời nhắc cũng dùng cách này. Tin vừa nạp không bị ghi lại vào SQLite và không chạy script tự động. Kèm theo: khi giao diện bỏ bớt tin cũ, lần "Tải thêm" kế tiếp đọc lại từ đầu thay vì đi tiếp con trỏ cũ, để không bỏ sót đoạn tin nào.
- **Đọc lịch sử từ máy nhanh hơn nhiều** (`src/hydrate_match.rs`): Khi dựng tin từ SQLite, mỗi tin không còn phải so với mọi tin đã dựng để tìm bản trùng; ứng dụng tra bảng theo mã và nội dung rồi mới áp đúng quy tắc khớp cũ. Mở lại 10.300 tin giảm từ vài giây xuống dưới 1 giây (đo trên dữ liệu giả).
- **Tìm trong hội thoại gồm cả tin cũ đã lưu trên máy** (`src/in_chat_db_search.rs`): Ngừng gõ 0,25 giây thì ứng dụng tìm thêm trong tin nhắn đã lưu của hội thoại ở luồng nền, theo đúng cách so khớp của tìm trong khung chat (chuỗi con, bỏ dấu, cả tên người gửi). Tin chưa có trong khung chat hiện thành danh sách dưới thanh tìm, mỗi lần tối đa 50 kết quả; số kết quả trên thanh tìm cộng cả hai phần. Khi chưa tìm hết, thanh ghi "Đã tìm tới ngày dd/mm/yyyy — N kết quả" kèm nút "Tìm tiếp tin cũ hơn". Bấm một kết quả sẽ mở tin đó trong khung chat. Lọc tin gắn sao lấy tin cũ từ danh sách "Đã lưu".
- **Trích dẫn trỏ tới mã trùng**: Khi nhiều tin cùng mang mã của tin gốc, bong bóng hiện nội dung trích đã lưu thay vì lấy bừa tin đầu tiên, và bấm vào sẽ báo không xác định được tin gốc.

## [0.10.0] - 2026-12-18

### Chi tiết Công việc và Ghi chú mở thành cửa sổ nổi

- **Cửa sổ nổi**: Mở hoặc tạo công việc, ghi chú thì hiện cửa sổ nổi giữa màn hình thay cho ngăn bên phải. Trang phía sau không bị phủ mờ và vẫn bấm được. Kéo để di chuyển, kéo góc để đổi cỡ. Thanh tiêu đề có tên mục và các nút Ghim, Thu nhỏ, Phóng to, Đóng.
- **Ghim thành cột phải**: Bấm Ghim trên thanh tiêu đề để chuyển cửa sổ thành cột bên phải như trước (cửa sổ rộng từ 1100px); bấm lại để trả về cửa sổ nổi. Thu nhỏ thành thanh nhỏ ở góc dưới phải; Phóng to phủ kín cửa sổ. Cửa sổ ứng dụng hẹp hơn 800px thì chi tiết phủ gần kín trên nền mờ.
- **Ghi chú**: "Ghi chú mới", Ctrl+N và ô "Ghi nhanh một ý…" mở cửa sổ ghi chú mới (con trỏ ở ô nội dung, checklist thì ở dòng đầu); đóng khi chưa gõ gì thì không tạo ghi chú. Bỏ ô soạn ngay trên bảng. Thanh công cụ chuyển xuống đáy cửa sổ, kèm "Sửa lần cuối …" và nút Đóng.
- **Công việc**: Cửa sổ rộng chia hai cột; cột phải có "Thêm vào công việc" và "Thao tác" (Mở tin gốc, Đánh dấu đã hủy).
- **Sửa lỗi**: Nút "Tạo ▾" và "Ghi chú mới ▾" không còn bị đảo mũi tên sang trái và cắt ở mép phải. Ô Ghi nhanh không còn xếp ngang làm chữ "Tự lưu" bị bóp dọc.
- **Tài liệu**: Hướng dẫn và checklist triển khai trong `docs/design/cua-so-noi-chi-tiet.md`.

## [0.9.1] - 2026-12-18

### Công việc và Ghi chú theo đúng thiết kế đã duyệt

- **Danh sách công việc**: Nút tách đôi "Tạo ▾" (Công việc Ctrl+N, Lịch hẹn, Tải lại). Ô tìm có một nút "Bộ lọc" gom Trạng thái, Ưu tiên, Nhãn, Hội thoại, kèm "Bỏ lọc" và số kết quả. Dòng công việc gọn, một dòng phụ "giờ · tiến độ · số tệp". Mỗi nhóm có dòng "Thêm công việc" điền sẵn ngày của nhóm. Enter thêm và giữ ô mở; Shift+Enter hoặc "Mở chi tiết" thêm rồi mở. Thêm nhanh dùng được cả khi ngăn chi tiết đang mở. Sau khi thêm có thông báo kèm nút "Hoàn tác".
- **Ngăn chi tiết công việc**: Công việc | Lịch hẹn ở đầu ngăn, dòng phụ nguồn tạo, menu ⋯ (Mở tin gốc, Gỡ liên kết tin gốc, Tệp trong hội thoại…, Đánh dấu đã hủy). Thuộc tính thành ô có nhãn nhỏ phía trên; thuộc tính chưa đặt nằm ở hàng "Thêm" dạng chip viền đứt. Chọn ngày bằng lịch tháng có chip nhanh và ô gõ "mai 9h", "20/12 17:00". Lịch hẹn ghi thời gian thành một cặp "09:30 → 10:30 · 1 giờ". Popover Nhãn tạo được nhãn mới; popover Liên quan có "Đã chọn" và "Gần đây". Checklist có "Ẩn mục đã xong", Enter thêm dòng mới. Tệp đính kèm thành lưới ô. Nút Lưu ghi kèm "Ctrl+S". Hộp "Bỏ thay đổi chưa lưu?" nêu tên công việc và có thêm nút Lưu.
- **Bảng ghi chú**: Nút tách đôi "Ghi chú mới ▾" (Ghi chú, Checklist, Ghi chú có ảnh). Kiểu xem Lưới | Danh sách. Lọc nhãn bằng chip "Mọi nhãn" và từng nhãn. Bấm ô "Ghi nhanh một ý…" để soạn ngay trên bảng: Esc hoặc bấm ra ngoài thì lưu, để trống thì bỏ. Thẻ có nguồn tin nhắn ghi "Từ tin nhắn của …". Thùng rác và Lưu trữ có dòng giải thích và nút Khôi phục, Xóa vĩnh viễn…, Bỏ lưu trữ ngay trên thẻ.
- **Ngăn soạn ghi chú**: Dòng trạng thái "Đã lưu lúc 14:32". Menu ⋮ có Tạo công việc từ ghi chú, Tệp trong hội thoại…, Gỡ nguồn tin nhắn, Bỏ thay đổi…. Popover nhắc có Sau 15 phút, Sau 30 phút, Hôm nay 18:30, Mai 08:00. Enter trong checklist thêm dòng. Tệp thành lưới ô. Tin gốc thành thẻ có "Mở trong hội thoại ↗". Hộp xóa và bỏ thay đổi nêu tên, số tệp và giờ đã lưu. Tự lưu lỗi thì có thông báo kèm "Thử lưu lại". Xem ảnh lớn chuyển ảnh bằng ←/→.
- **Hộp dùng chung**: "Chọn tệp hội thoại" thành một hộp hai cột (hội thoại | tệp), chọn rồi bấm Đính kèm. Cửa sổ nhắc ghi "Bạn có công việc đến hạn", dòng "Hạn 17:00 hôm nay · còn 15 phút" và nút "Để sau 15 phút". Quản lý phân loại hiện số mục của mỗi nhãn, sửa ngay trên dòng; hộp xóa phân loại nêu số mục bị gỡ.
- **Tài liệu**: Toàn bộ thiết kế và bảng đối chiếu nằm trong `docs/design/cong-viec-ghi-chu.md`.

## [0.9.0] - 2026-12-18

### Ngăn chi tiết Công việc và Ghi chú

- **Ngăn chi tiết gắn cạnh danh sách**: Trên cửa sổ rộng từ 1100px, chi tiết công việc và trình soạn ghi chú nằm cạnh danh sách, danh sách vẫn bấm được. Cửa sổ hẹp hơn thì ngăn phủ lên danh sách như trước. Đổi sang công việc khác khi còn thay đổi chưa lưu sẽ hỏi trước.
- **Chi tiết công việc**: Ô tích hoàn thành cạnh tiêu đề. Trạng thái, Ưu tiên, Nhãn, Nhắc & lặp và Liên quan thành hàng huy hiệu, mỗi huy hiệu mở bảng chọn riêng. Checklist có thanh tiến độ. Lưu (Ctrl+S) và Hủy nằm ở chân ngăn, kèm dòng "Có thay đổi chưa lưu".
- **Thêm nhanh công việc**: Gõ một dòng như "Gọi khách mai 9h #khách !cao" phía trên danh sách rồi nhấn Enter. Hiểu hôm nay, mai, ngày kia, T2–CN, thứ sáu, ngày dạng 20/12, giờ dạng 9h30, #nhãn và !khẩn / !cao / !tb / !thấp; hiện trước những gì đã hiểu trong lúc gõ.
- **Trình soạn ghi chú**: Ngăn tô theo màu ghi chú. Thanh công cụ toàn biểu tượng: nhắc, nhãn, checklist, màu, ảnh, tệp, tệp hội thoại, lưu trữ, menu ⋮ (thùng rác, khôi phục, xóa vĩnh viễn) và đóng. Ghim là biểu tượng cạnh tiêu đề; nhãn và lịch nhắc hiện thành chip bấm để gỡ; chân ngăn ghi ngày tạo và ngày sửa.
- **Hộp xác nhận**: Bỏ thay đổi, xóa vĩnh viễn ghi chú và xóa phân loại dùng hộp xác nhận ở giữa màn hình với nút đỏ.
- **Quản lý phân loại**: Chọn màu bằng sáu ô màu (kèm "Màu khác") thay cho ô nhập R G B; mỗi dòng có tay kéo và nút biểu tượng Lên, Xuống, Sửa, Xóa.

## [0.8.0] - 2026-12-18

### Giao diện Công việc và Ghi chú

- **Trang Công việc mới**: Đầu trang gọn với Danh sách | Lịch, Tải lại và nút Tạo mới. Bộ lọc thành chip có menu và số giá trị đang chọn. Dải tuần chọn ngày bằng chip; chip xem nhanh Quá hạn / Hôm nay / Sắp tới / Chưa có hạn kèm số đếm. Mỗi công việc là một thẻ: ô tích tròn, hạn (đỏ khi quá hạn), ưu tiên, tiến độ checklist, lặp và nhãn; bấm vào thẻ để mở.
- **Lịch tháng và tuần dễ đọc hơn**: Ô ngày có pill giờ + tiêu đề, hôm nay được khoanh, ngày chọn có viền. Màn hình rộng có cột "trong ngày" bên phải liệt kê đủ các mục của ngày đang chọn.
- **Chi tiết mở bên phải**: Công việc và ghi chú mở trong ngăn kéo bên phải thay cho hộp thoại giữa màn hình. Các trường xếp theo hàng (Loại, Trạng thái, Ưu tiên, Nhãn, Bắt đầu, Hạn, Lặp lại, Nhắc trước); nhắc trước chọn bằng chip.
- **Bảng Ghi chú dạng thẻ**: Thẻ xếp so le, phủ màu theo màu ghi chú, hiện checklist, lời nhắc, số tệp và nhãn. Thêm ô "Ghi nhanh một ý…" phía trên, nút đổi lưới/danh sách, chip lọc nhãn bỏ được từng nhãn. Màu ghi chú chọn bằng ô tròn; lỗi lưu hiện bằng banner đỏ.

## [0.7.0] - 2026-12-18

### Công việc

- **Chọn ngày giờ bằng lịch**: Trong popup Công việc, ô Bắt đầu và Hạn / Kết thúc có thêm nút lịch. Chọn nhanh Hôm nay, Ngày mai hoặc Thứ 2 tới; chọn ngày trên lịch tháng (tuần bắt đầu từ thứ Hai); nhập giờ dạng "17:00" hoặc "9h30". Vẫn gõ tay `DD/MM/YYYY HH:MM` như cũ. `Esc` đóng lịch trước rồi mới đóng popup.
- **Popup gọn và rõ hơn**: Loại (Công việc / Lịch hẹn) và kiểu lặp chuyển sang nút gộp một hàng; nút Lưu là nút chính nổi bật. Các nút, chip lọc và hàng thuộc tính dùng chung (`src/gui/controls.rs`) sẽ được áp dụng tiếp cho trang Công việc và Ghi chú.

### Trải nghiệm chat

- **Tin gửi đi hiện ngay**: Bong bóng xuất hiện lúc bấm gửi với trạng thái "Đang gửi…", không chờ máy chủ trả lời. Tin bị từ chối ghi "Lỗi gửi"; tin mất kết nối giữa chừng ghi "Chưa rõ đã gửi". Cả hai có nút "Gửi lại" và "Xoá"; ứng dụng không tự gửi lại để tránh gửi trùng.
- **Bớt khựng khi đang dùng**: Không còn trả RAM cho hệ điều hành lúc cửa sổ đang mở, chỉ làm khi thu nhỏ, ẩn xuống khay hoặc khoá. Lưu nháp, lưu bản cũ của tin đã sửa và kiểm tra script chạy ở luồng nền (`src/store_jobs.rs`).
- **Nhận tin không còn sao chép cả danh sách hội thoại**: Mỗi tin đến hoặc tin gửi đi chỉ chuyển các hội thoại vừa đổi sang luồng lưu (`src/persist_queue.rs`); SQLite cũng chỉ ghi những hội thoại đó. Danh sách đầy đủ vẫn được lưu định kỳ và sau các thao tác hàng loạt.
- **Gộp hội thoại trùng chỉ khi cần**: Sau khi nhận tin, ứng dụng chỉ kiểm tra hội thoại vừa đổi; lượt gộp toàn bộ chỉ chạy khi thật sự có trùng. Hội thoại đang mở không còn bị sao chép cả nội dung mỗi lần cập nhật.
- **Tìm kiếm không còn làm khựng khi gõ**: Danh sách hội thoại lọc theo tên ngay khi gõ; phần tìm trong tin nhắn chờ ngừng gõ 0,25 giây rồi mới chạy, phần tra SQLite chạy ở luồng nền (`src/message_search.rs`). Kết quả được giữ lại thay vì tính lại mỗi khung hình, và việc sắp xếp danh sách chỉ đọc thời điểm tin cuối một lần cho mỗi hội thoại.
- **Nhật ký khung hình chậm** (`ui_slow.log`): Ghi tên công đoạn và thời gian khi một khung hình quá 50 ms, không ghi nội dung chat.

## [0.6.0] - 2026-12-18

### Tính năng mới

- **Ghi chú**: Mục Ghi chú nằm dưới Tường nhà / Nhật ký trên thanh điều hướng. Ghi chú văn bản hoặc checklist, có màu, ghim, nhãn, lưu trữ, thùng rác, tìm kiếm, xem dạng lưới hoặc danh sách. Tự lưu khi ngừng gõ; lưu lỗi thì giữ bản nháp để thử lại.
- **Ảnh, tệp và tin nhắn trong ghi chú**: Thêm ảnh bằng hộp chọn, kéo thả hoặc `Ctrl+V`; đính kèm tệp trên máy (được sao chép vào thư mục riêng của tài khoản) hoặc tệp trong hội thoại. Menu chuột phải trên tin nhắn có "Thêm vào ghi chú"; nút "Mở tin nhắn" đưa về đúng tin gốc.
- **Task – Công việc và lịch hẹn**: Mục Task nằm dưới Ghi chú, hiện số việc quá hạn. Xem dạng danh sách theo ngày hoặc lịch ngày/tuần/tháng; lọc theo trạng thái, ưu tiên, nhãn và hội thoại. Popup tạo/sửa có checklist, ảnh, tệp, người và nhóm liên quan, `Ctrl+S` để lưu và hỏi lại trước khi bỏ thay đổi. Tạo nhanh từ tin nhắn bằng "Tạo công việc" hoặc "Tạo lịch hẹn".
- **Nhắc lịch**: Ghi chú và Task đặt được lời nhắc một lần hoặc lặp hằng ngày, hằng tuần (Task thêm hằng tháng). Bấm thông báo mở đúng mục. Lời nhắc lỡ khi app đã tắt được báo bù một lần khi mở lại đúng tài khoản.
- **Phân loại dùng chung**: Hội thoại, Ghi chú và Task dùng chung danh sách nhãn của từng tài khoản. Menu Phân loại có "+ Thêm phân loại" và "Quản lý phân loại" (đổi tên, đổi màu, kéo thả sắp xếp, xoá). Một mục gắn được nhiều nhãn. Phân loại cũ và bộ lọc thư mục cũ được chuyển sang tự động.
- **Khởi động cùng Windows**: Công tắc trong Cài đặt nay thật sự thêm hoặc gỡ app khỏi danh sách khởi động của Windows, và luôn hiện đúng trạng thái, kể cả khi đã tắt trong Task Manager. Gỡ cài đặt sẽ xoá mục khởi động. Thiết lập cũ chưa từng có tác dụng nên bị bỏ qua: ai muốn dùng cần bật lại. Công tắc không còn hiện trên macOS/Linux.
- **Có gì mới**: Hộp thoại cập nhật hiện ghi chú phát hành của bản mới. Sau khi nâng cấp, app hiện "Có gì mới" của bản đang dùng một lần, xem lại được trong Cài đặt kể cả khi ngoại tuyến.

### Cải tiến

- **Tắt Tường nhà / Nhật ký**: Công tắc mới trong Cài đặt → Giao diện (mặc định bật, lưu theo tài khoản). Khi tắt, app ẩn mọi lối vào Nhật ký và không tải bài viết, ảnh hay dữ liệu Nhật ký ngầm.
- **Ẩn dòng Cloud của tôi** khỏi danh sách hội thoại; mở Cloud từ thanh bên. Tin nhắn Cloud vẫn tìm kiếm được.
- **Biểu tượng mới** cho app: bong bóng chat với chữ "1807" dạng sóng âm.
- **Gọi nhóm** đổi nhãn "Họp Zavi" thành "Video Call".
- **Chuyển dữ liệu khi thêm tài khoản an toàn hơn**: Lịch sử cũ được sao chép bằng cơ chế sao lưu của SQLite và tệp gốc được giữ lại làm bản dự phòng.

### Sửa lỗi

- **Enter không gửi sau khi gắn thẻ @**: Chọn tên bằng chuột, `Tab` hoặc `Enter` giờ chốt thẻ một lần; `Enter` tiếp theo gửi tin như bình thường.
- **Popup tin nhắn cướp bàn phím**: Popup thông báo đầy đủ không còn lấy tiêu điểm khi bạn đang gõ.
- **App thoát khi đóng trình xem ảnh** lúc đang dùng trình đọc màn hình.
- **Toast, lời nhắc và cuộc gọi đến** vẫn hiện khi đang mở popup Task.
- **Tin nhắn hẹn giờ**: Không huỷ được tin đang gửi; app báo rõ khi không tìm thấy tin để huỷ hoặc gửi, và từ chối thời gian hẹn vượt giới hạn.

## [0.5.0] - 2026-12-16

### Giao diện

- **Cửa sổ hẹp vẫn dùng được**: Vùng chat luôn giữ tối thiểu 440px; Info Drawer tự chuyển sang dạng nổi khi không đủ chỗ. Khung soạn tin không còn bị cắt đáy: thanh công cụ một hàng, phần dư vào menu "…". Header chat gom nút vào menu khi hẹp nhưng vẫn giữ tên hội thoại.
- **Thang cỡ chữ thống nhất**: Năm bậc Caption 11 / Label 12 / Body 13,5 / Title 15 / Heading 18, không chữ nào nhỏ hơn 11px. Tuỳ chọn "Cỡ chữ" (90–125%) vẫn phóng to đều toàn bộ.
- **Tương phản tốt hơn**: Chữ màu nhấn dùng token riêng (`primary_text`), đạt WCAG AA trên mọi nền ở cả hai chế độ; chữ phụ trên hàng đang chọn/rê chuột đậm hơn; bong bóng nhận ở chế độ sáng có viền rõ.
- **Badge chưa đọc dạng pill** cao 18px, chứa vừa "99+"; tim cảm xúc vẽ bằng icon.
- **Chữ tiếng Việt hiển thị đúng dấu**: Văn bản gõ dạng tổ hợp (Unicode tổ hợp/NFD) được chuẩn hoá NFC khi hiển thị, dấu không còn tách khỏi chữ. Chữ ở chế độ sáng sắc nét hơn.
- **Màu đều theo theme**: Mọi màu trong giao diện lấy từ bảng màu hoặc hằng có tên, nên `theme.json` ghi đè được thêm: nền popover, lớp làm tối sau hộp thoại, băng cảnh báo, nút thành công.
- **Nhãn tiếng Việt**: Nút sao chép khối code thành "Sao chép" (đổi "Đã chép" 1,5 giây); "Copy tin nhắn", "Output", "Trigger" đã được Việt hoá.

### Bàn phím & trợ năng

- **Phím tắt mới**: `Ctrl+K` mở "Chuyển nhanh" (gõ tên không dấu cũng được), `Alt+↑/↓` sang hội thoại trước/sau, `Alt+Shift+↑/↓` sang hội thoại chưa đọc, `Ctrl+/` mở bảng phím tắt, `Esc` đóng lần lượt popover → Info Drawer → ô tìm kiếm. macOS dùng `Cmd`. Không đổi hội thoại khi bộ gõ đang soạn chữ.
- **Vòng focus khi dùng Tab**: Mọi nút và hàng có vòng focus 2px, chỉ hiện khi điều khiển bằng bàn phím.
- **Trình đọc màn hình (AccessKit)**: NVDA/Narrator, VoiceOver, Orca đọc được tên nút chỉ có icon, hàng hội thoại ("Nhóm …, 2 tin chưa đọc, 14:15, …") và bong bóng; tin mới và toast lỗi được đọc tự động. Khi app khoá và ẩn nội dung thông báo, chỉ đọc "Tin nhắn mới".
- **Vùng bấm tối thiểu 24px** cho nút nhỏ (✕, công tắc, nút trên pill) mà không đổi kích thước hiển thị.
- **Giảm chuyển động theo hệ điều hành**: Lần chạy đầu, tuỳ chọn chuyển động theo thiết lập "giảm chuyển động" của Windows/GNOME/macOS.

### Thông báo

- **Toast lỗi không tự tắt**: Báo lỗi (lưu tập tin, in ảnh, chuyển tiếp…) ở lại tới khi bấm ✕, có nút "Thử lại" khi làm lại được (lưu lại tập tin, lưu lại cài đặt). Toast thường vẫn tự tắt như cũ.

### Trang web dự án

- **Landing dễ đọc hơn**: Chữ phụ đạt tương phản AA, có vòng focus, link "Bỏ qua tới nội dung", giảm chuyển động theo trình duyệt. Font Be Vietnam Pro được lưu ngay trên trang, không còn tải từ Google Fonts.

### Kiểm tra tự động

- **Luật mới trong `scripts/check_invariants.py`**: R13 cấm viết cỡ chữ bằng số trong `src/gui*` (dùng `TextRole`), R14 cấm `Color32::from_rgb*` ngoài `theme.rs`/`tokens.rs`.
- **`docs/DESIGN.md` đồng bộ với code**: Test `tests/design_doc_sync.rs` báo lỗi khi màu hoặc cỡ chữ trong tài liệu lệch với code.

## [0.4.0] - 2026-12-16

### Giao diện

- **Thu gọn thanh điều hướng**: Nút mới cạnh tiêu đề "Tin nhắn" thu thanh điều hướng trái thành thanh biểu tượng; nút ở cuối thanh biểu tượng mở lại. Cột trượt mượt khi đổi và lựa chọn được ghi nhớ giữa các lần mở.
- **Chữ sắc nét hơn**: Viền chữ không còn bị loang mờ (đổi cách tính độ trong suốt của nét chữ sang cách egui dùng từ bản 0.31, qua bản vá `vendor/egui_glow`). Bộ cài Windows khai báo DPI Per-Monitor V2 ngay trong manifest.
- **Màu có chiều sâu hơn**: Bong bóng tin nhắn có bóng đổ nhẹ, đường viền rõ hơn, các lớp nền ở chế độ tối tách bậc rõ hơn; độ tương phản chữ vẫn đạt WCAG AA.

### Sửa lỗi

- **Biểu tượng bị thay bằng ký tự lạ**: Font hệ thống có ký tự riêng trùng mã với bộ biểu tượng Lucide (ví dụ Inter vẽ ô số 7 thay cho biểu tượng tải lại). Các ký tự đó giờ bị bỏ khỏi font hệ thống trước khi dùng.
- **Start menu / Desktop vẫn hiện "ctdozlite"**: Máy cài từ thời tên cũ và cập nhật trong app vẫn giữ lối tắt `ctdozlite.lnk` với logo cũ. App tự viết lại các lối tắt đó thành "1807zalo" với logo mới; bộ cài không dùng lại thư mục Start menu "ctdozlite" nữa. Mục đã ghim trong Start menu cần bỏ ghim và ghim lại.
- **Font theo hệ thống trên Linux/macOS**: Đường dẫn font từ `fc-match` được chấp nhận trên mọi hệ điều hành.

### Hiệu năng

- **Danh sách hội thoại cuộn nhẹ hơn**: Trạng thái từng dòng (ghim, tắt thông báo, ẩn, lưu trữ, nhãn) chỉ được tính cho các dòng đang hiển thị, và không còn duyệt toàn bộ tin nhắn của mọi hội thoại ở mỗi khung hình.

## [0.3.0] - 2026-12-16

### Đổi tên & nhận diện

- **Đổi tên ứng dụng thành `1807zalo`**: Tên cửa sổ, khay hệ thống, thông báo, file chạy (`1807zalo` / `1807zalo.exe`), bộ cài, gói `.deb`/`.rpm`/AppImage/DMG và tài liệu. Định danh mã hoá phiên (`session_vault`), khoá keychain và biến môi trường `CTDOZLITE_*` được giữ nguyên nên không ai bị đăng xuất.
- **Tự chuyển thư mục dữ liệu**: Ở lần chạy đầu tiên, macOS/Linux đổi tên thư mục dữ liệu `ctdozlite` thành `1807zalo`; Windows chuyển `%LOCALAPPDATA%\ctdozlite\storage.json` sang thư mục mới. Bộ cài Windows vẫn dùng AppId cũ nên khi nâng cấp sẽ cài vào thư mục cũ, giữ nguyên dữ liệu và xoá `ctdozlite.exe` cùng các lối tắt cũ.
- **Logo mới**: Ô vuông bo góc màu xanh Cisco, các thanh dọc nhịp sóng và chữ `1807`. Ở cỡ nhỏ (thanh tiêu đề, khay hệ thống, icon ≤ 32px) chỉ giữ các thanh dọc cho dễ nhìn. Logo được tạo lại bằng `scripts/generate_logo.py`.

### Giao diện

- **Font theo hệ thống (mặc định)**: Lựa chọn mới "Theo hệ thống" đọc font giao diện của máy (Windows: font hệ thống, thường là Segoe UI; macOS: San Francisco; Linux: font GNOME qua `fc-match`). Người đang dùng font mặc định cũ được chuyển sang lựa chọn này một lần; font Be Vietnam Pro vẫn có trong danh sách.
- **Mật độ hội thoại**: Cài đặt → Giao diện có thêm 3 mức Gọn / Tiêu chuẩn / Thoáng, áp dụng cho cả danh sách hội thoại (chiều cao dòng, cỡ avatar) và khung tin nhắn (khoảng cách, padding bong bóng).
- **Nhật ký & Danh bạ tự co dãn**: Cột danh sách thu hẹp dần theo cửa sổ. Khi cửa sổ quá hẹp, danh sách ẩn sau một nút và mở toàn khung khi bấm (kiểu danh sách – chi tiết). Thanh tab tự rút chữ thành icon (rê chuột để xem tên) thay vì bị cắt mép phải; cột bài đăng và thanh lọc danh bạ không còn tràn khung.

### Quy trình phát hành

- **Tách CI và phát hành** (`.github/workflows/ci.yml`, `.github/workflows/ci-release.yml`): Mỗi lần đẩy lên `main` hoặc mở PR chỉ chạy kiểm tra quy tắc và `cargo test` trên Linux, lượt mới huỷ lượt cũ. Gói cài đặt chỉ được build khi phát hành, trong một hàng chờ riêng không bị huỷ giữa chừng.
- **Phát hành tự động chỉ gồm Windows**: Gói Linux và macOS chỉ build khi chạy tay workflow Release và tick `linux` / `macos`, để việc phát hành không phải chờ máy macOS của GitHub.
- **Cổng duyệt trước khi phát hành**: Bước tạo tag và GitHub Release chờ duyệt trong môi trường `release`.
- **Script nâng phiên bản** (`scripts/release.py`): Một lệnh nâng phiên bản trong `Cargo.toml`, `Cargo.lock`, đổi mục `[Unreleased]` của CHANGELOG thành mục có ngày và chạy kiểm tra; `--check` dùng trong CI để bắt lệch phiên bản.
- **Quy ước đánh số SemVer** (`docs/adr/0003-changelog-policy.md`): Tăng số giữa khi có tính năng mới, số cuối khi sửa lỗi; bản thử nghiệm dạng `X.Y.Z-beta.N`.

## [0.2.0] - 2026-12-15

> **Bản phát hành đầu tiên của nhánh phát triển độc lập** tại [`nbzezo/1807zalo`](https://github.com/nbzezo/1807zalo). Từ bản này, ứng dụng kiểm tra và tải bản cập nhật từ GitHub Releases của repo này.

### Thay đổi nguồn cập nhật

- **Trình cập nhật trỏ về `nbzezo/1807zalo`** (`src/gui/worker.rs`, `.github/workflows/ci-release.yml`): Kiểm tra bản mới qua GitHub Releases API và `latest.json` của repo này; `latest.json` lấy đường dẫn tải từ `GITHUB_REPOSITORY`. Cập nhật kèm URL trong `Cargo.toml`, bộ cài Windows, gói `.rpm`, User-Agent bản đồ, mẫu báo lỗi và liên kết tải trong README/tài liệu.
- **Tự phát hành khi đổi phiên bản** (`.github/workflows/ci-release.yml`, `docs/adr/0003-changelog-policy.md`): Đưa phiên bản mới trong `Cargo.toml` cùng mục `CHANGELOG.md` tương ứng lên `main` là CI tự tạo tag `vX.Y.Z` và GitHub Release; không cần push tag bằng tay.

### Điểm nhấn giao diện & trải nghiệm (UI / UX)

- **Giao diện phong cách macOS** (`src/gui/theme.rs`, `src/gui/workspace.rs`, `src/gui/messages.rs`, `src/gui.rs`): Bảng màu sáng/tối mới (sidebar xám nhạt, vùng đọc trắng / than chì trung tính, đạt WCAG AA), sidebar nguồn 212px có nhãn ("Tin nhắn", "Khám phá", Đồng bộ, Cài đặt) ở cửa sổ ≥ 880px, hàng hội thoại đang chọn tô màu nhấn đặc, bong bóng bo 18px theo cụm không viền với tin gửi màu nhấn đặc chữ trắng, ô soạn tin dạng viên thuốc với nút gửi tròn, và ba nút đèn giao thông bên trái thanh tiêu đề trên macOS (`CTDOZLITE_WINDOW_CONTROLS=mac|win` để ghi đè). Kèm bộ test hồi quy `tests/macos_ui_regressions.rs`.

### Tính năng mới

- **Tìm kiếm tin nhắn nhanh bằng SQLite FTS5** (`src/store.rs`): Thêm chỉ mục `messages_fts` (tokenizer `unicode61 remove_diacritics 2`, chuẩn hóa `đ → d`) cho nội dung và tên người gửi, đồng bộ bằng trigger SQL và tự dựng lại cho dữ liệu cũ ở lần mở đầu tiên. `search_messages` và `search_messages_advanced` (ô tìm kiếm GUI, `zalo_search_messages`) tìm không dấu theo đầu từ trên chỉ mục, rồi quay về tìm chuỗi con `LIKE` khi không có kết quả. Không đổi `user_version`, nên bản cũ vẫn mở được cơ sở dữ liệu.
- **MCP/REST: tin chưa đọc, đánh dấu đã đọc, gửi tệp** (`src/api_mcp.rs`, `src/store.rs`): Công cụ `zalo_list_unread` (`GET /api/v1/unread`), `zalo_mark_read` (`POST /api/v1/threads/<id>/read`, gửi `seenv2` và lưu mốc đã đọc) và `zalo_send_file` (`POST /api/v1/messages/send-file`). Gửi tệp mặc định tắt; chỉ cho phép tệp trong `CTDOZLITE_MCP_FILE_ROOTS` (phân tách `;` trên Windows), chặn tệp nhạy cảm, luồng dữ liệu NTFS (`file:stream`), tệp trong thư mục dữ liệu ứng dụng và tệp trên 100 MB.
- **Quản lý tin nhắn hẹn giờ qua MCP** (`src/api_mcp.rs`): Bổ sung công cụ `zalo_list_scheduled` và `zalo_cancel_scheduled` (ngang hàng với REST `GET/DELETE /api/v1/scheduled`); khi chạy `--mcp --thread <id>`, agent chỉ xem/hủy được tin hẹn giờ của đúng hội thoại đã khóa.

### Bảo mật & Sửa lỗi

- **So sánh token Bearer constant-time** (`src/api_mcp.rs`): REST/MCP HTTP server so khớp `CTDOZLITE_API_TOKEN` bằng `subtle::ConstantTimeEq`, chấp nhận scheme `Bearer` không phân biệt hoa thường (RFC 7235), không đọc header từ dòng request, và phản hồi `401` kèm `WWW-Authenticate` + `Connection: close`.
- Sửa ký tự lạ trong mô tả tham số `when` của công cụ `zalo_schedule_message` và cập nhật trạng thái **Tin nhắn thoại** trong `docs/TINH_NANG.md` (đã có ghi âm & gửi trong GUI).

## [0.1.9-beta] - 2026-12-15

> **Bản thử nghiệm (Pre-release / Beta):** Phát hành cho người dùng bật kênh cập nhật Beta để trải nghiệm sớm giao diện Cài đặt mới, bộ chọn Nhãn dán/Emoji nổi và sửa bố cục khung chat. Bản này **không tự động nhắc cập nhật** cho người dùng bản ổn định (`0.1.8`).

### Điểm nhấn giao diện & trải nghiệm (UI / UX)

- **Làm mới giao diện Cài đặt** (`src/gui/modals.rs`, `src/gui/app_lock_ui.rs`, `src/gui/theme.rs`): Bố cục nhóm thẻ (grouped cards) đồng nhất Dark/Light Mode, thanh kéo tùy chỉnh gọn gàng (`settings_slider_row`), công tắc gạt & đường phân tách rõ ràng, cùng tối ưu bố cục Khóa PIN 4 số trong Cài đặt.
- **Bộ chọn Nhãn dán & Emoji nổi theo phong cách Zalo PC** (`src/gui/stickers.rs`, `src/gui.rs`, `src/gui/workspace.rs`): Chuyển từ ngăn kéo cố định sang popover nổi (`egui::Area`) với thanh đầu 1 hàng (`Sticker` / `Emoji` / `Kho`), tìm kiếm nhãn dán tích hợp, lưới 4/6 cột giữ tỉ lệ khung hình có chế độ mở rộng, tab Emoji Twemoji theo danh mục, thanh dock thumbnail bộ nhãn dán có nút `<`/`>`/`+`, và thanh gợi ý sticker theo ngữ cảnh (`Gợi ý`) tinh gọn.

### Sửa lỗi

- **Sửa triệt để lỗi cắt mép phải & sát mép dưới khung nhập liệu** (`src/gui/workspace.rs`): Cách ly vùng cuộn tin nhắn (`chat_scroll_host`) để tin nhắn rộng không làm phình `ui.available_width()` của `CentralPanel`, chuẩn hóa ngân sách bề rộng (`compute_composer_layout`) & chiều cao cơ sở (`COMPOSER_BASE_HEIGHT = 118.0`), cho phép thanh công cụ Row 1 tự xuống dòng trên cửa sổ hẹp (`horizontal_wrapped`) và bổ sung unit test hồi quy (`composer_layout_tests`, `sticker_popover_layout_tests`).

## [0.1.8] - 2026-12-15

### Điểm nổi bật & Tính năng mới

- **Nâng cấp toàn diện gọi thoại & gọi video (Call / Video Call):** Giải mã video nhận & PIP bằng OpenH264 native (hỗ trợ dọc tới 1080p, tự khôi phục IDR đầu tiên), tối ưu truyền webcam `640×480 @ 24fps` độ trễ thấp với `OutboundVideoQueue` FIFO trong từng GOP, bổ sung Audio RTCP `SR + SDES`, TWCC feedback, Audio/Video NACK retransmission, Opus in-band FEC, sửa trễ âm thanh TX/RX và ẩn nhật ký `[call]` / `call_trace.log` ở Production Mode.
- **In ảnh trực tiếp ngay trong ứng dụng (`#277`):** Cửa sổ in ảnh native chuyên biệt hỗ trợ xem trước trực tiếp (WYSIWYG), xoay/lật, ước tính DPI, 8 khổ giấy, lưới `1`/`2`/`4`/`9` ảnh, 3 chế độ màu (gồm chế độ Tài liệu làm trắng nền), xuất PNG và gửi lệnh trực tiếp qua Win32 GDI (Windows) / CUPS `lp` (macOS & Linux).

### Sửa lỗi & Ổn định sau bản beta

- **Hợp nhất chuẩn mã nhóm (`group_wire_id`):** Tự động chuẩn hóa định danh nhóm và di chuyển các bản ghi trùng tiền tố `g<gid>` ([PR #296](https://github.com/ctdoteam1110/ctdozlite/pull/296) bởi `@cypherdo37`, xử lý `#287`).
- **Phục hồi WebSocket Sync V2 & chống lặp lỗi `502`:** Khôi phục luồng kết nối Sync V2 sau ngắt mạng và loại bỏ thông báo lỗi `502` lặp lại ([PR #295](https://github.com/ctdoteam1110/ctdozlite/pull/295) bởi `@cuongdm75`).
- **Khôi phục lịch sử nhóm sau khởi động lại:** Hiển thị đầy đủ lịch sử tin nhắn nhóm đã lưu sau khi đóng/mở lại ứng dụng ([PR #264](https://github.com/ctdoteam1110/ctdozlite/pull/264) bởi `@ziq3`).
- **Giữ yên vị trí cuộn khung chat:** Không bị nhảy vị trí đọc khi gộp thêm tin nhắn mới hoặc tải thêm lịch sử cũ ([PR #270](https://github.com/ctdoteam1110/ctdozlite/pull/270) bởi `@ziq3`).
- **Giữ nguyên ngắt dòng trong tin nhắn văn bản thuần:** Hiển thị đúng các dòng xuống hàng trong bong bóng chat ([PR #292](https://github.com/ctdoteam1110/ctdozlite/pull/292) bởi `@teexiii`, xử lý `#291`).
- **Chọn thư mục trong Cài đặt không đơ giao diện:** Chuyển hộp thoại chọn thư mục lưu trữ/tải về ra luồng nền ([PR #283](https://github.com/ctdoteam1110/ctdozlite/pull/283) bởi `@thanhtrieunguyen`).
- **Đồng bộ album, bảo mật URL & kiểm chứng hệ thống:** Bảo toàn `media_group`/`media_size` khi đồng bộ album, failover máy chủ QR + che `computer_name` trong `redact_url`, sửa đọc body HTTP phân mảnh ở REST/MCP server, mở rộng bộ kiểm tra invariants `R9`–`R12` và bổ sung kiểm thử rollback cho trình tự cập nhật ([PR #294](https://github.com/ctdoteam1110/ctdozlite/pull/294), [PR #297](https://github.com/ctdoteam1110/ctdozlite/pull/297), [PR #300](https://github.com/ctdoteam1110/ctdozlite/pull/300)).

### Cảm ơn đóng góp

Cảm ơn [@cypherdo37](https://github.com/cypherdo37) ([PR #294](https://github.com/ctdoteam1110/ctdozlite/pull/294), [PR #296](https://github.com/ctdoteam1110/ctdozlite/pull/296), [PR #297](https://github.com/ctdoteam1110/ctdozlite/pull/297), [PR #300](https://github.com/ctdoteam1110/ctdozlite/pull/300)), [@cuongdm75](https://github.com/cuongdm75) ([PR #295](https://github.com/ctdoteam1110/ctdozlite/pull/295)), [@ziq3](https://github.com/ziq3) ([PR #264](https://github.com/ctdoteam1110/ctdozlite/pull/264), [PR #270](https://github.com/ctdoteam1110/ctdozlite/pull/270)), [@teexiii](https://github.com/teexiii) ([PR #292](https://github.com/ctdoteam1110/ctdozlite/pull/292)) và [@thanhtrieunguyen](https://github.com/thanhtrieunguyen) ([PR #283](https://github.com/ctdoteam1110/ctdozlite/pull/283)) đã đóng góp mã nguồn và kiểm thử cho bản phát hành `v0.1.8`.

## [0.1.8-beta] - 2026-12-12

> **Bản thử nghiệm (Pre-release / Beta):** Phát hành cho người dùng bật kênh cập nhật Beta hoặc muốn trải nghiệm sớm đợt nâng cấp lớn phần gọi thoại/gọi video. Bản này **không tự động nhắc cập nhật** cho người dùng bản ổn định (`0.1.7`).

### Điểm nhấn quan trọng — Cải thiện rất lớn phần gọi thoại & gọi video (Call / Video Call)

- **Giải mã video nhận & Local Preview bằng OpenH264 native** (`crates/native-video-codec`, `crates/native-video-ingress`, `src/media.rs`): Loại bỏ tiến trình phụ `ffmpeg` cho chiều nhận và khung PIP xem trước nội bộ; giải mã trực tiếp ở độ phân giải gốc phía gửi (hỗ trợ video dọc portrait lên tới 1080p và đầy đủ hệ màu mobile BT.601/BT.709 full/limited) kèm tự khôi phục ngay gói IDR đầu tiên khi mất gói mạng.
- **Tối ưu triệt để độ mượt, tốc độ phản hồi & chất lượng hình ảnh chiều gửi PC → Điện thoại** (`src/media.rs`): Bổ sung `OutboundVideoQueue` bảo toàn thứ tự P-frame strict FIFO trong từng GOP (chỉ nhảy tới IDR mới hơn khi có backlog, triệt tiêu lỗi rớt P-frame giữa GOP từng gây bão `PSFB/PLI`), gửi frame webcam ngay lập tức không bị mốc 41ms kìm, bật cờ độ trễ thấp cho FFmpeg (`-fflags nobuffer -flags low_delay -flush_packets 1`), nâng cấu hình webcam từ `320×240 @ 15fps` lên `640×480 @ 24fps` (`-preset veryfast -tune zerolatency`, `750k / maxrate 950k / bufsize 380k`, `keyint=24`), hạ `RTP_MAX_PAYLOAD = 1140` và nâng `VIDEO_REMB_BITRATE_BPS` lên `2.5 Mbps`.
- **Ổn định đường truyền âm thanh, hết trễ tiếng & hết cảnh báo "Đường truyền không ổn định"** (`src/media.rs`): Bổ sung Audio RTCP `SR + SDES` mỗi 1 giây, tính interarrival jitter theo chuẩn RFC 3550, gắn RTP TWCC header extension (ID 5) + gửi phản hồi `TWCC feedback` mỗi 200ms, bật Opus in-band FEC (`24 kbps`, `10%` loss), sửa triệt để trễ âm thanh TX/RX và triển khai bộ đệm phát lại **NACK retransmission** cho cả kênh **Audio** (`128` gói) lẫn **Video** (`256` gói, `outer=0x0f`).
- **Giao diện cuộc gọi & Bảo mật log ở Production Mode** (`src/gui/modals.rs`, `src/gui.rs`, `src/call.rs`): Tinh chỉnh bố cục thanh trên / cột nút cuộc gọi đến / panel dưới của cửa sổ cuộc gọi và ẩn hoàn toàn nhật ký `[call]` / `call_trace.log` khi chạy Production Mode (chỉ bật khi chạy `--dev` hoặc đặt `ZALO_CALL_TRACE=1`).

### Sửa lỗi & Cải tiến khác

- **In ảnh trực tiếp ngay trong ứng dụng (`#277`)** (`src/image_print.rs`, `src/gui/modals.rs`, `src/gui/worker.rs`, `src/gui/messages.rs`, `src/gui.rs`): Bổ sung cửa sổ in ảnh native riêng biệt (`zalo_dedicated_image_print_window`) mở từ nút `In` / `Ctrl+P` trong trình xem ảnh hoặc menu chuột phải trên ảnh chat, album ảnh, tệp ảnh và thẻ ảnh. Hỗ trợ xem trước trực tiếp (WYSIWYG), xoay/lật ảnh, ước tính độ phân giải in thực tế (`DPI`), hiển thị trạng thái máy in (mặc định / ngoại tuyến), 8 khổ giấy (`A4`, `A5`, `A6`, `A3`, `B5`, `Letter`, `10×15`, `13×18`), hướng giấy (`Tự động` / `Dọc` / `Ngang`), 3 chế độ màu (`In màu`, `Đen trắng`, `Tài liệu` tự làm trắng nền giấy & rõ nét chữ), xếp nhiều ảnh trên trang (`1` / `2` / `4` / `9` ảnh), `Vừa khung` / `Phủ kín`, 4 mức lề (`0` / `5` / `10` / `15` mm), thu phóng `25%–200%`, vị trí căn trang, chất lượng in (`Nháp` / `Tiêu chuẩn` / `Cao`), kẻ viền cắt ảnh, xuất trang in PNG (`Lưu PNG`) và gửi lệnh trực tiếp qua Win32 GDI (Windows) / CUPS `lp` (macOS & Linux).
- **Đồng bộ lịch sử & Album ảnh** (`src/sync_proto.rs`, `src/chat.rs`, `src/store.rs`, `src/gui/workspace.rs`, `src/gui/modals.rs`): Bảo toàn `media_group` và `media_size` khi giải mã Sync V2 / gộp hội thoại, chống ghép nhầm các tin nhắn ảnh/media khác `msg_id` khi hydrate SQLite, và bổ sung popover/tooltip Trung tâm đồng bộ trực tiếp trên thanh bên.
- **Đăng nhập QR & che thông tin nhạy cảm** (`src/qr.rs`, `src/session.rs`): Bổ sung failover qua các máy chủ đăng nhập và retry khi lỗi mạng tạm thời kèm thông báo tiếng Việt rõ ràng; che thêm tham số `computer_name` trong `redact_url`.
- **Local REST/MCP HTTP Server & An toàn GUI** (`src/api_mcp.rs`, `src/gui/poll_card.rs`): Sửa lỗi mất body JSON khi TCP gửi phân mảnh header/body trong `read_http_request` (đọc đủ `Content-Length`, giới hạn `64 KiB`, trả `400`/`413`) và loại bỏ `.expect()` / siết `.clamp()` an toàn trong `poll_card.rs`.

## [0.1.7] - 2026-12-12

### Điểm nổi bật & Tính năng mới

- **Đồng bộ lịch sử điện thoại Pure-Rust Phone Sync V2** ([PR #274](https://github.com/ctdoteam1110/ctdozlite/pull/274) bởi `@Keinamvy`): Triển khai trọn vẹn bộ mã hóa (`src/sync_v2_crypto.rs`), giải mã protobuf/chuẩn hóa (`src/sync_proto.rs`), máy trạng thái phiên (`src/sync_state.rs`) và gia cố Sync V1 hoàn toàn bằng Rust — không còn yêu cầu Wasmtime mặc định.
- **Trình xem trước tệp đa định dạng thuần Rust ngay trong app** (40+ định dạng): rasterize PDF trực tiếp bằng `hayro` (không cần PowerShell/WinRT), SVG/SVGZ bằng `resvg`, slide/Word trực quan (LibreOffice → `hayro` + fallback thumbnail OOXML), xem cây thư mục tệp nén (`.zip`, `.tar`, `.tgz`, `.tzst`, `.gz`, `.zst`) và xem mã nguồn/JSON/YAML/log có đánh số dòng & tô màu cú pháp.
- **Thẻ OA giàu nội dung (`ZInstant`) & đồng bộ Business Box:** Cải thiện hiển thị ảnh bìa, thẻ hành động OA và hiển thị đầy đủ các Official Account trong danh sách hội thoại.
- **Đồng bộ tắt thông báo hai chiều** theo chuẩn Zalo PC ([PR #269](https://github.com/ctdoteam1110/ctdozlite/pull/269) bởi `@thanhtrieunguyen`) và **lưu toàn bộ tệp tải về đúng thư mục `download_dir` đã cấu hình** ([PR #275](https://github.com/ctdoteam1110/ctdozlite/pull/275) bởi `@thanhtrieunguyen`).
- **Làm mờ mã QR hết hạn & kênh cập nhật Beta tự chọn:** Làm mờ mã QR khi hết hạn để tránh quét nhầm trên màn hình đăng nhập; hỗ trợ bật/tắt nhận bản thử nghiệm (`receive_beta_updates`) trong Cài đặt.

### Bảo mật & Cô lập dữ liệu đa tài khoản

- **Mã hoá phiên đăng nhập cục bộ (`session_vault`):** Bảo vệ thông tin phiên bằng DPAPI trên Windows và khóa theo máy/người dùng trên macOS/Linux thay vì lưu JSON thuần.
- **SQLite schema v8 + JSON tóm tắt & cô lập đa tài khoản:** Thêm bảng `storage_meta` khóa chủ sở hữu theo UIN (`ensure_storage_owner`), cột `cli_msg_id` cùng bước tự chữa bản ghi trùng và lỗi `sender_id`/`sender_name`, chuyển `accounts/<uin>_threads.json` sang dạng tóm tắt (`messages: []`), gắn `(account, epoch)` cho toàn bộ GUI/worker events, tuần tự hóa ghi nền FIFO và tách cấu hình ghim/tắt thông báo/ẩn/nhãn/thư mục hội thoại theo từng tài khoản.

### Sửa lỗi & Tối ưu RAM / CPU / Đa nền tảng

- **Sửa dán ảnh clipboard trên macOS** ([PR #273](https://github.com/ctdoteam1110/ctdozlite/pull/273) bởi `@NguyenThoaizippro`): Hỗ trợ phím tắt `Cmd+V` (`modifiers.command || modifiers.ctrl || modifiers.mac_cmd`) và trích xuất ảnh từ `NSImage` / `NSBitmapImageRep` pasteboard (ảnh chụp màn hình, TIFF, JPEG → PNG) qua AppKit JXA kèm unit test hồi quy.
- **Giảm RAM hoạt động xuống ~97 MB Working Set** (`< 100 MB`, tiết kiệm >94% so với Electron) nhờ nén nội dung lạnh bằng Zstd level 9 (`src/mem_compact.rs`), siết ngân sách `texture_lru` (`24 MB` active / `4 MB` tray), tự động dọn `cache/` giới hạn `64 MB`, siết `PRAGMA cache_size = -2000` và gọi OS working-set trim.
- Sửa bố cục danh sách tài khoản đã lưu trên màn hình đăng nhập, thẻ cuộc gọi, nhãn `Bạn bè`, thông báo Toast góc trên-phải và dọn gọn kho mã nguồn (`web-bundle/`, gom `re-notes/` vào `docs/re-notes/`).

### Cảm ơn đóng góp

Cảm ơn [@Keinamvy](https://github.com/Keinamvy) ([PR #274](https://github.com/ctdoteam1110/ctdozlite/pull/274)), [@NguyenThoaizippro](https://github.com/NguyenThoaizippro) ([PR #273](https://github.com/ctdoteam1110/ctdozlite/pull/273)) và [@thanhtrieunguyen](https://github.com/thanhtrieunguyen) ([PR #269](https://github.com/ctdoteam1110/ctdozlite/pull/269), [PR #275](https://github.com/ctdoteam1110/ctdozlite/pull/275)) đã đóng góp mã nguồn và kiểm thử cho bản phát hành `v0.1.7`.

## [0.1.7-beta] - 2026-12-11

> **Bản thử nghiệm (Pre-release / Beta):** Phát hành cho người dùng muốn trải nghiệm sớm các tối ưu RAM, bảo mật và trình xem trước tài liệu mới. Bản này **không tự động nhắc cập nhật** cho người dùng bản ổn định (`0.1.6`).

### Bảo mật

- Mã hoá lưu trữ phiên đăng nhập cục bộ bằng `session_vault` (DPAPI trên Windows, khóa theo máy/người dùng trên macOS/Linux) thay vì lưu JSON thuần dễ bị đánh cắp.

### Tối ưu RAM, CPU & Ổ cứng

- Giảm RAM hoạt động xuống **< 150 MB** (thực tế ~97 MB Working Set) nhờ nén trang xem trước bằng PNG trong `BoundedCache`, chỉ nạp texture GPU khi mở modal và xả ngay khi đóng, siết ngân sách `texture_lru` (`24 MB` active / `4 MB` tray), xả module JIT `wasmtime` khi nhàn rỗi, siết `PRAGMA cache_size = -2000`, tự động dọn ổ đĩa `cache/` giới hạn `64 MB` theo LRU và gọi OS working-set trim (`SetProcessWorkingSetSize` / `malloc_trim`).
- Nén nội dung lạnh bằng Zstd level 9 kèm từ điển giao thức Zalo (`src/mem_compact.rs`).

### Tính năng mới & Giao diện

- **Trình xem trước tệp đa định dạng thuần Rust ngay trong app** (40+ định dạng): rasterize PDF trực tiếp bằng `hayro` (không cần PowerShell/WinRT), SVG/SVGZ bằng `resvg`, slide/Word trực quan (LibreOffice → `hayro` + fallback thumbnail OOXML), xem cây thư mục tệp nén (`.zip`, `.tar`, `.tgz`, `.tzst`, `.gz`, `.zst`), xem mã nguồn/JSON/YAML/log có đánh số dòng & tô màu cú pháp.
- Sửa bố cục thẻ cuộc gọi (`Đã hủy cuộc gọi` không còn bị cắt mép phải), sửa viền nhãn `Bạn bè` trên header chat, chuyển Toast thông báo lên góc trên-phải kèm nút đóng `✕` và màu trạng thái ngữ nghĩa (không còn đè nút Gửi), sửa đồng bộ tên ứng dụng `Đăng nhập ctdozlite`, và khắc phục hàng loạt lỗi giao diện/UX khác.
- Tích hợp đồng bộ tắt thông báo hai chiều theo chuẩn Zalo PC ([PR #269](https://github.com/ctdoteam1110/ctdozlite/pull/269)) và lưu toàn bộ tải về đúng thư mục `download_dir` đã cấu hình ([PR #275](https://github.com/ctdoteam1110/ctdozlite/pull/275)).
- Dọn gọn kho mã nguồn (gỡ `web-bundle/`, `design-system/`, gom `re-notes/` vào `docs/re-notes/`).

## [0.1.6] - 2026-12-08

### Tính năng mới

- Nhập bản sao lưu cục bộ từ Zalo Desktop (`V2` archive) kèm khôi phục khóa tài khoản và media đính kèm ([PR #255](https://github.com/ctdoteam1110/ctdozlite/pull/255) bởi `@Leoaxo098`).
- Đồng bộ hai chiều hộp thư **Ưu tiên / Khác** ([PR #260](https://github.com/ctdoteam1110/ctdozlite/pull/260) bởi `@thanhtrieunguyen`).
- Hiển thị bản đồ trực tiếp trong tin nhắn chia sẻ vị trí ([PR #253](https://github.com/ctdoteam1110/ctdozlite/pull/253) bởi `@cuongdm75`).
- Hỗ trợ thu nhỏ xuống khay hệ thống (Minimize to Tray) ([PR #247](https://github.com/ctdoteam1110/ctdozlite/pull/247) bởi `@cuongdm75`) và tách mô-đun giải mã / thu nhận video native ([PR #225](https://github.com/ctdoteam1110/ctdozlite/pull/225), [PR #237](https://github.com/ctdoteam1110/ctdozlite/pull/237) bởi `@Leoaxo098`).

### Sửa lỗi & Tối ưu

- Sửa 5 lỗi giao diện, media và RAM khởi động ([#215](https://github.com/ctdoteam1110/ctdozlite/issues/215), [#216](https://github.com/ctdoteam1110/ctdozlite/issues/216), [#217](https://github.com/ctdoteam1110/ctdozlite/issues/217), [#218](https://github.com/ctdoteam1110/ctdozlite/issues/218), [#245](https://github.com/ctdoteam1110/ctdozlite/issues/245), [PR #271](https://github.com/ctdoteam1110/ctdozlite/pull/271)): bỏ spinner đè chữ trên thanh tiến trình, bỏ vạch dọc thừa/chấm tròn kép ở Toast, sửa deadlock pipe `ffmpeg` và bổ sung trạng thái lỗi + nút Thử lại cho trình xem ảnh, sửa hitbox/con trỏ bàn tay cho toàn bộ dòng bấm được, nạp tóm tắt hội thoại bất đồng bộ + phân trang lịch sử SQLite theo từng hội thoại và thêm disk cache PNG + giới hạn stream 32 MiB cho thumbnail video.
- Sửa lỗi phân trang tải tin nhắn cũ ([PR #248](https://github.com/ctdoteam1110/ctdozlite/pull/248) bởi `@cuongdm75`), stream tải tệp đính kèm + giới hạn giải nén gói đồng bộ + chống dán trùng clipboard ([PR #254](https://github.com/ctdoteam1110/ctdozlite/pull/254)), giới hạn giải nén ZIP khi xem trước tài liệu Office ([PR #249](https://github.com/ctdoteam1110/ctdozlite/pull/249) bởi `@Leoaxo098`), sửa khởi chạy sau khi cài bằng quyền Administrator trên Windows ([PR #256](https://github.com/ctdoteam1110/ctdozlite/pull/256) bởi `@Leoaxo098`), sửa nhập tiếng Việt IME không preedit trên Linux ([PR #258](https://github.com/ctdoteam1110/ctdozlite/pull/258) bởi `@nguyenphivn`), sửa nhận diện phần mở rộng tệp kèm hậu tố dung lượng ([PR #259](https://github.com/ctdoteam1110/ctdozlite/pull/259)), và sửa cập nhật AppImage trên Linux thay thế đúng file thay vì điểm gắn FUSE ([PR #243](https://github.com/ctdoteam1110/ctdozlite/pull/243) bởi `@ziq3`).

### Lưu ý & Giới hạn còn lại

- **Lưu ý về ảnh cũ:** Một số hình ảnh quá 14 ngày sẽ bị xoá khỏi CDN tạm của Zalo (Temp Server trả HTTP `404`). Các ảnh đã hết hạn trên CDN chỉ xem lại được nếu đã lưu cục bộ trước đó, khôi phục qua tính năng nhập bản sao lưu Zalo Desktop hoặc qua zCloud.
- Chờ các lượt tải đang chạy kết thúc trước khi đổi thư mục lưu trữ.

Cảm ơn `@Leoaxo098`, `@cuongdm75`, `@thanhtrieunguyen`, `@nguyenphivn`, `@ziq3` và `@Trinity030-dev` đã đóng góp mã nguồn và báo lỗi chi tiết.

## [0.1.5] - 2026-12-01

### Thay đổi

- Tái cấu trúc phần lớn ứng dụng. Các mô-đun GUI, TUI, xử lý tin nhắn, worker, đồng bộ lịch sử, tài khoản và lưu trữ đều được chỉnh sửa đáng kể.
- Sync V2 tái sử dụng module WASM đã biên dịch giữa các batch. Sync V1 phân biệt trạng thái điện thoại với lỗi đồng bộ. App giữ thêm URL ảnh gốc khi dữ liệu đồng bộ cung cấp.
- Trên Windows, mở lại cửa sổ đang chạy khi dùng cùng thư mục dữ liệu và ẩn thanh cửa sổ bị sót khi thu xuống khay ([PR #228](https://github.com/ctdoteam1110/ctdozlite/pull/228)).

### Sửa lỗi

- Bắt buộc SHA-256 hợp lệ và khớp trước khi cài cập nhật ([#232](https://github.com/ctdoteam1110/ctdozlite/issues/232)).
- REST/MCP qua HTTP yêu cầu `CTDOZLITE_API_TOKEN` khi khởi động. Client gửi token qua header `Authorization: Bearer <token>`.
- Báo lỗi nếu xóa tài khoản lưu không hoàn tất, giữ dữ liệu nguồn khi sao chép thư mục lưu trữ thất bại và tránh ghi đè khi tải file đính kèm trùng tên.
- Khôi phục tin hẹn giờ bị kẹt ở trạng thái đang gửi để người dùng kiểm tra. REST/MCP động chọn cơ sở dữ liệu theo tài khoản của phiên hiện tại.

### Giới hạn còn lại

- Ảnh cũ có thể không hiển thị nếu các URL đã lưu trả HTTP `404`. Chưa xác nhận phục hồi ảnh đầy đủ như Zalo PC.
- Chờ các lượt tải đang chạy kết thúc trước khi đổi thư mục lưu trữ. Tải file đính kèm lớn vẫn có thể dùng nhiều RAM.

Cảm ơn [@Trinity030-dev](https://github.com/Trinity030-dev) vì các báo cáo chi tiết về cập nhật, lưu trữ, tải tệp và cách ly tài khoản.

## [0.1.4] - 2026-11-28

### Added (Tính năng mới & Đóng góp cộng đồng)
- **Khóa ứng dụng bằng mã PIN 4 số (App Lock) (`src/app_lock.rs`, `src/gui/app_lock_ui.rs`, [#110](https://github.com/ctdoteam1110/ctdozlite/issues/110), [#211](https://github.com/ctdoteam1110/ctdozlite/issues/211)):** Bổ sung màn hình khóa PIN 4 số, modal thiết lập nhanh, nút khóa nhanh trên thanh tiêu đề (`Ctrl+L`), tự khóa khi rảnh/ngủ máy, ẩn nội dung thông báo khi khóa, cách ly cuộc gọi đến và sửa con trỏ nhập nhanh 4 ô PIN.
- **Trình quản lý bộ nhớ 3 tầng (Storage Manager) (`src/storage_manager.rs`, `src/gui/modals.rs`):** Quét và phân tách dung lượng dữ liệu gốc, media, bộ đệm và tệp hệ thống; hỗ trợ dọn dẹp an toàn và di chuyển thư mục lưu trữ (`relocate_storage_root`), đồng thời chuyển toàn bộ bộ kiểm thử ra khỏi `src/` vào thư mục `tests/`.
- **Chế độ thu gọn xuống khay hệ thống Windows (Close-to-Tray) ([PR #213](https://github.com/ctdoteam1110/ctdozlite/pull/213) bởi @Leoaxo098):** Cho phép đóng cửa sổ thu gọn xuống khay hệ thống Windows kèm thông báo tray tuân thủ chế độ ẩn nội dung, đồng thời sửa lỗi lưu `app_settings.json` trước khi đăng nhập.
- **Nút thả tim nhanh (`❤️`) & Tô sáng `@mention` chính xác theo UTF-16 ([PR #174](https://github.com/ctdoteam1110/ctdozlite/pull/174) bởi @minhngoc2512):** Thêm nút thả tim nhanh trực tiếp trên thanh hover tin nhắn; đọc chính xác vị trí `pos`/`len` UTF-16 từ metadata kèm kiểm tra ranh giới từ (`@An` không tô nhầm `@Anh`) và giữ fallback 5 từ tiếng Việt.
- **Chặn mở trùng cửa sổ theo thư mục dữ liệu ([PR #182](https://github.com/ctdoteam1110/ctdozlite/pull/182) bởi @minhngoc2512):** Đảm bảo mỗi thư mục dữ liệu chỉ chạy một tiến trình GUI duy nhất trên Linux/macOS và tự bật lại cửa sổ đang mở.

### Fixed (Sửa lỗi & Ổn định giao diện / đa nền tảng)
- **Giữ nguyên kích thước & tỷ lệ media khi đang tải + Vanish Tombstone ([PR #192](https://github.com/ctdoteam1110/ctdozlite/pull/192) bởi @minhngoc2512):** Lưu `media_size` vào SQLite, giữ chỗ đúng tỷ lệ cho ảnh/video/sticker/link để triệt tiêu nhảy thanh cuộn khi tải ảnh, và gia cố `VANISH_TOMBSTONE_JSON` cho tin nhắn tự xóa.
- **Sửa lỗi đa nền tảng Linux/macOS ([PR #207](https://github.com/ctdoteam1110/ctdozlite/pull/207), [PR #208](https://github.com/ctdoteam1110/ctdozlite/pull/208) bởi @ziq3):** Thoát ứng dụng sạch khi đóng cửa sổ trên Linux Wayland thay vì ẩn mất cửa sổ; chỉ hiển thị corner popup tùy chỉnh trên Windows để Linux/macOS dùng thông báo gốc hệ điều hành.
- **Triệt tiêu treo/giật giao diện & sửa lỗi hiển thị ([#156](https://github.com/ctdoteam1110/ctdozlite/issues/156), [#203](https://github.com/ctdoteam1110/ctdozlite/issues/203), [#205](https://github.com/ctdoteam1110/ctdozlite/issues/205), [#206](https://github.com/ctdoteam1110/ctdozlite/issues/206)):** Khắc phục deadlock khi double-click trả lời tin nhắn, lỗi menu chuột phải, nhấp nháy cuộn khung chat & texture thrashing; giữ đúng tỷ lệ ảnh và tên tác giả ở Nhật ký/Feed; hiển thị rõ nhãn trích dẫn ảnh/media; chuẩn hóa ID tắt thông báo nhóm; sửa tìm FFmpeg Windows & bảo vệ texture video cuộc gọi.

### Vinh danh đóng góp mới trong v0.1.4
- **@minhngoc2512:** [PR #192](https://github.com/ctdoteam1110/ctdozlite/pull/192) (giữ kích thước media & vanish tombstone), [PR #174](https://github.com/ctdoteam1110/ctdozlite/pull/174) (nút thả tim nhanh & `@mention` UTF-16), [PR #182](https://github.com/ctdoteam1110/ctdozlite/pull/182) (single-instance GUI).
- **@Leoaxo098:** [PR #213](https://github.com/ctdoteam1110/ctdozlite/pull/213) (Windows close-to-tray & pre-login settings), [PR #212](https://github.com/ctdoteam1110/ctdozlite/pull/212) (báo cáo & đề xuất sửa nhảy cuộn ảnh).
- **@ziq3:** [PR #207](https://github.com/ctdoteam1110/ctdozlite/pull/207) (Wayland quit-on-close), [PR #208](https://github.com/ctdoteam1110/ctdozlite/pull/208) (corner popup Windows-only), [PR #209](https://github.com/ctdoteam1110/ctdozlite/pull/209) (phát hiện deadlock double-click reply).

## [0.1.3] - 2026-11-23

### Added (Tính năng mới & Cộng đồng PRs)
- **Dual Sync di động iOS V2 + tự động chuyển Android V1 (`src/history_sync.rs`, `src/socket.rs`, `src/chat.rs`, [#155](https://github.com/ctdoteam1110/ctdozlite/issues/155), [#200](https://github.com/ctdoteam1110/ctdozlite/issues/200)):** Thử Sync V2 (`cmd 590`) trước và thăm dò 5,5 giây; nếu điện thoại Android không phản hồi sẽ tự động dọn phiên V2 (`cmd 591`) và kích hoạt Sync V1 (`pull_mobile_msg` `cmd 12000`). Đệm tối đa 32 khung WebSocket gửi đi trước khi `authed` hoàn tất (khắc phục lỗi vừa mở app bấm Đồng bộ bị rơi mất gói `cmd 590` và kẹt ở 10%), đồng thời loại bỏ lời gọi HTTP `12888` cũ không còn dùng ở Zalo PC.
- **Tích hợp 17 PR cộng đồng & cải tiến nền tảng từ `main`:**
  - **Linux XDG Data Dir & Tray Icon ([PR #168](https://github.com/ctdoteam1110/ctdozlite/pull/168), [PR #166](https://github.com/ctdoteam1110/ctdozlite/pull/166) bởi @minhngoc2512):** Lưu dữ liệu nhất quán tại `$XDG_DATA_HOME/ctdozlite` kèm di trú tự động; thêm biểu tượng khay hệ thống (StatusNotifierItem via `ksni`) hiển thị chấm đỏ chưa đọc và đóng xuống khay nền.
  - **Bình chọn nhóm (Group Polls) ([PR #193](https://github.com/ctdoteam1110/ctdozlite/pull/193)):** Hiển thị thẻ bình chọn nhóm trực tiếp và cho phép bầu chọn ngay trong ứng dụng.
  - **Emoji màu Twemoji & Font Open Sans ([PR #189](https://github.com/ctdoteam1110/ctdozlite/pull/189), [PR #180](https://github.com/ctdoteam1110/ctdozlite/pull/180)):** Nhúng gói Twemoji (`twemoji72.pack`), `NotoEmoji` và tùy chọn font `Open Sans`.
  - **Lưu ảnh/video về thư mục Downloads & Trình duyệt ảnh hội thoại ([PR #167](https://github.com/ctdoteam1110/ctdozlite/pull/167), [PR #177](https://github.com/ctdoteam1110/ctdozlite/pull/177)):** Tải trực tiếp ảnh/video vào thư mục `Downloads` hệ điều hành và xem duyệt toàn bộ ảnh trong cuộc trò chuyện qua `ImageViewerModal`.
  - **Dán ảnh `Ctrl+V` (`vendor/egui-winit`, [PR #165](https://github.com/ctdoteam1110/ctdozlite/pull/165))**, **Khử răng cưa avatar tròn & emoticon `/-code` ([PR #169](https://github.com/ctdoteam1110/ctdozlite/pull/169))**, **Menu chuột phải không viền & danh sách hội thoại gọn ([PR #173](https://github.com/ctdoteam1110/ctdozlite/pull/173))**, **Báo trạng thái đồng bộ chưa đầy đủ ([PR #162](https://github.com/ctdoteam1110/ctdozlite/pull/162) bởi @NamGTitm)**, **Gửi ID thật khi thả cảm xúc/trả lời trích dẫn ([PR #171](https://github.com/ctdoteam1110/ctdozlite/pull/171), [PR #190](https://github.com/ctdoteam1110/ctdozlite/pull/190))**, **Phân loại tệp âm thanh theo phần mở rộng ([PR #191](https://github.com/ctdoteam1110/ctdozlite/pull/191))**, **Tô sáng mention chính xác ([PR #161](https://github.com/ctdoteam1110/ctdozlite/pull/161))**, **Giới hạn nội dung popup thông báo ([PR #176](https://github.com/ctdoteam1110/ctdozlite/pull/176))** và **Chặn phát lại banner reaction cũ khi mở app ([PR #154](https://github.com/ctdoteam1110/ctdozlite/pull/154))**.

### Fixed (Sửa lỗi, Tối ưu RAM & CI/CD)
- **Tối ưu RAM, CPU & giảm luồng hệ thống ([#183](https://github.com/ctdoteam1110/ctdozlite/issues/183)):** Bảo vệ các texture đang hiển thị trên khung hình (`ResourceLru::insert_protecting` ngân sách 64 MB kết hợp `FRAME_TOUCHED_TEXTURES`), giới hạn kích thước giải mã ảnh (`target_decode_max_dim`: avatar `128px`, ảnh thường `720px`, HD `2048px`) và số tác vụ tải sticker đồng thời (`Semaphore(4)`), loại bỏ Tokio runtime thừa ở chế độ GUI (giảm ~39% số thread), đồng thời ghi `UNEXPECTED_EXIT` & stacktrace vào `crash.log`.
- **Mở Cài đặt tức thì không khựng (`src/media.rs`, `src/gui/modals.rs`, `src/gui/workspace.rs`):** Dò thiết bị micro/camera chạy nền không chặn UI (`list_media_devices_nonblocking`), loại bỏ thao tác chụp màn hình + làm mờ CPU đồng bộ khi mở Cài đặt, và sửa lỗi không mở được Cài đặt khi đang ở tab Danh bạ.
- **Sửa lỗi người dùng báo cáo & ổn định dữ liệu (`src/account_manager.rs`, `src/chat.rs`, `src/gui/worker.rs`):** Sửa lỗi bật/tắt thông báo hội thoại ([#199](https://github.com/ctdoteam1110/ctdozlite/issues/199)), gửi ảnh trong Mini App ([#196](https://github.com/ctdoteam1110/ctdozlite/issues/196)), thu hồi tin nhắn gửi đi, và cô lập snapshot đa tài khoản theo UIN.
- **Sửa lỗi Windows CI test & tối ưu pipeline CI/CD (`src/data_dir.rs`, `scripts/check_invariants.py`, `.github/workflows/ci-release.yml`):** Xử lý đúng đường dẫn POSIX `/data/xdg` trong unit test `data_dir` trên Windows, bổ sung cổng kiểm tra invariant `scripts/check_invariants.py`, thêm `concurrency` và gác cổng `needs: [prepare, test]` trước các job đóng gói đa nền tảng.

### Vinh danh đóng góp mới trong v0.1.3
- **@minhngoc2512:** Đóng góp loạt PR cải thiện Linux XDG data dir & tray icon (#166, #168), lưu ảnh/video Downloads (#167), trình duyệt ảnh (#177), avatar/emoticon (#169), UI menu/settings (#173), emoji màu (#189), Open Sans (#180), bình chọn nhóm (#193) và nhiều bản vá giao thức/UI khác.
- **@NamGTitm:** [PR #162](https://github.com/ctdoteam1110/ctdozlite/pull/162) (báo trạng thái đồng bộ lịch sử chưa đầy đủ).

## [0.1.2] - 2026-11-16

### Added (Tính năng mới & Cập nhật)
- **Đồng bộ tin nhắn Sync V2 di động tối ưu (`src/chat.rs`, `src/gui/modals.rs`):** Truyền `tempKey` quét mã QR vào gói `cmd 590` và kích hoạt song song phiên HTTP `cmd 12888`; thanh tiến trình đồng bộ hiển thị trực quan phần trăm `%`, trạng thái giải mã gói tin từ điện thoại và văn bản hướng dẫn rõ ràng.
- **Thẻ cuộc gọi chuyên nghiệp (Call Cards) (`src/history.rs`, `src/gui/messages.rs`):** Chuẩn hóa toàn bộ tin nhắn cuộc gọi thoại/video thành thẻ cuộc gọi có icon trực quan, phân biệt chiều cuộc gọi (đến, đi, nhỡ, đã hủy), thời lượng hiển thị chi tiết (ví dụ: `0 phút 20 giây`) và nút "Gọi lại".
- **Căn lề Album ảnh chuẩn xác (`src/gui/messages.rs`):** Khắc phục triệt để lỗi bong bóng lưới album ảnh gửi đi bị lệch giữa, tự động tính toán chính xác bề rộng hiển thị (`album_rendered_width`) và bám sát mép phải (flush right) đồng bộ với giao diện chung.
- **Gửi nhiều tệp và album ảnh dạng lưới ([PR #127](https://github.com/ctdoteam1110/ctdozlite/pull/127) bởi @gr219):** Hỗ trợ đính kèm nhiều tệp/thư mục, gom ảnh gửi đi thành album `groupLayoutId` và hiển thị lưới 2–3 cột gọn gàng trong bong bóng chat.
- **Tải Sync V2 WASM trực tiếp từ Zalo PC app.asar ([PR #145](https://github.com/ctdoteam1110/ctdozlite/pull/145) bởi @gr219):** Tự động phát hiện và trích xuất `libzproto_wasm` từ Zalo PC cài sẵn trên máy mà không cần tải thêm bên ngoài.
- **Console TUI Workspace & LLM Agent Loop ([PR #137](https://github.com/ctdoteam1110/ctdozlite/pull/137), [PR #144](https://github.com/ctdoteam1110/ctdozlite/pull/144) bởi @hoanglong149):** Mở rộng giao diện dòng lệnh TUI, tích hợp nhà cung cấp LLM, vòng lặp Agent tự động, khóa luồng MCP và cổng bảo mật riêng tư.
- **Cầu nối 2 chiều Telegram ↔ Zalo ([PR #143](https://github.com/ctdoteam1110/ctdozlite/pull/143) bởi @hoanglong149):** Hỗ trợ relay tin nhắn văn bản giữa Telegram bot và Zalo hội thoại kèm bộ đệm hạn ngạch LRU và cơ chế chống dội tin (echo-guard).
- **Trình chuyển đổi đa tài khoản nhanh (Multi-Account Switcher) ([PR #142](https://github.com/ctdoteam1110/ctdozlite/pull/142) bởi @ducseul):** Cho phép xem danh sách, chuyển đổi tức thì và quản lý phiên của nhiều tài khoản Zalo lưu trên máy.
- **Thiết kế lại Card tệp đính kèm & Tối ưu phát video ([PR #148](https://github.com/ctdoteam1110/ctdozlite/pull/148) bởi @Fin12n):** Giao diện thẻ tệp hiện đại, xử lý mượt mà luồng phát video và tinh chỉnh trải nghiệm xem trước tệp.
- **Xem trước tài liệu trong ứng dụng (`src/doc_preview.rs`):** Hỗ trợ đọc nhanh nội dung docx, xlsx, pptx, pdf, txt, csv, md ngay trong bong bóng chat.
- **Thư mục dữ liệu chuẩn macOS & Hoàn thiện CI/CD Cross-Platform (`tests/data_directory_cli.rs`, `.github/workflows/ci-release.yml`):** Tuân thủ đường dẫn dữ liệu chuẩn `Application Support/ctdozlite` trên macOS, đảm bảo toàn bộ pipeline build và kiểm thử đa nền tảng (Linux, Windows, macOS) chạy hoàn toàn 100% xanh.

### Fixed (Sửa lỗi & Tối ưu hiệu năng)
- **Sửa lỗi hiển thị chuỗi thời lượng số trần trên tin nhắn cuộc gọi cũ:** Nâng cấp migration cơ sở dữ liệu SQLite cục bộ để chuẩn hóa các tin nhắn lưu dạng chuỗi thô (`0:18`, `0:28`, ...) về định dạng tin nhắn cuộc gọi chuẩn kèm metadata.
- **Giảm tải CPU 100% khi chạy nền ([PR #136](https://github.com/ctdoteam1110/ctdozlite/pull/136) bởi @hoanglong149):** Khống chế chu kỳ vẽ lại poll-driven layout, lưu bộ đệm lọc/sắp xếp danh sách sidebar giúp ứng dụng hoạt động êm ái, tiết kiệm pin.
- **Bảo toàn URL khi chuyển tiếp liên kết Rich Link ([PR #134](https://github.com/ctdoteam1110/ctdozlite/pull/134) bởi @cuongdm75):** Đảm bảo giữ nguyên fallback văn bản chứa liên kết gốc khi chuyển tiếp tin nhắn preview sang người nhận khác.
- **Cải tiến dán nhiều tệp từ clipboard:** Dán cộng dồn tệp vào hàng chờ thay vì ghi đè, hỗ trợ trọn vẹn danh sách tệp từ File Explorer, macOS Finder và Linux file manager.

### Vinh danh đóng góp từ Cộng đồng & Tác giả (Authors & Contributors)
- **Đồng tác giả (Authors):** TIPC1110 (`tienichpc1110@gmail.com`) & Đỗ Thành ([@thanhdo1110](https://github.com/thanhdo1110)).
- **Cộng đồng đóng góp PRs xuất sắc cho v0.1.2:**
  - **@hoanglong149:** [PR #136](https://github.com/ctdoteam1110/ctdozlite/pull/136) (tối ưu CPU idle), [PR #137](https://github.com/ctdoteam1110/ctdozlite/pull/137) & [PR #144](https://github.com/ctdoteam1110/ctdozlite/pull/144) (Console TUI + LLM Agent Workspace), [PR #143](https://github.com/ctdoteam1110/ctdozlite/pull/143) (Telegram ↔ Zalo bridge).
  - **@gr219:** [PR #127](https://github.com/ctdoteam1110/ctdozlite/pull/127) (Đính kèm nhiều tệp & Album ảnh dạng lưới), [PR #145](https://github.com/ctdoteam1110/ctdozlite/pull/145) (Trích xuất Sync v2 WASM từ Zalo app.asar).
  - **@Fin12n:** [PR #148](https://github.com/ctdoteam1110/ctdozlite/pull/148) (Redesign file card UI, video playback & sync polish).
  - **@ducseul:** [PR #142](https://github.com/ctdoteam1110/ctdozlite/pull/142) (Multi-account switcher UI & account management).
  - **@cuongdm75:** [PR #134](https://github.com/ctdoteam1110/ctdozlite/pull/134) (Preserve URL on rich link forward fallback).
  - **@nguyenhoclaptrinh, @ziq3, @Leoaxo098:** Nghiên cứu và đề xuất vá lỗi Sync V2 mobile handshake, Windows console flash và reaction banner replay.

## [0.1.0] - 2026-11-09

### Added (Tính năng mới & Cập nhật)
- **Đồng bộ tin nhắn Sync v2 di động bằng Wasmtime (`src/zproto_host.rs`, `src/history_sync.rs`):** Nhúng trực tiếp engine WASM `libzproto_wasm` của Zalo PC thông qua runtime Wasmtime thuần Rust, loại bỏ hoàn toàn việc phụ thuộc vào Node.js bên ngoài khi thực hiện đồng bộ tin nhắn từ thiết bị di động (hỗ trợ bắt tay Curve25519/X25519, giải mã session key và streaming gói tin).
- **Giao thức ghim và bỏ ghim tin nhắn qua API máy chủ (`src/chat.rs`, `src/endpoints.rs`):** Tích hợp reverse-engineering các endpoint bảng tin Zalo (`friendboard-wpa` cho chat 1-1 và `groupboard-wpa` cho nhóm), cấu trúc hóa dữ liệu `MSG_TOPIC` với đầy đủ định danh tin nhắn (`global_msg_id`, `client_msg_id`).
- **Ghi nhận đóng góp từ cộng đồng:** Bổ sung các đóng góp tiêu biểu từ @gr219 (xử lý `file_done`, spawn helper ETXTBSY), @Leoaxo098 (khóa composer nhóm bị giới hạn), và @hoanglong149 (nghiên cứu WASM Sync v2) vào danh sách vinh danh và cập nhật quy mô codebase lên hơn 73.300+ dòng.

### Fixed (Sửa lỗi & Tinh chỉnh giao diện)
- **Sửa lỗi gửi lại thông báo và đếm lại tin nhắn chưa đọc khi mở lại ứng dụng ([#122](https://github.com/ctdoteam1110/ctdozlite/issues/122)):** Khi khởi động ứng dụng, nạp trực tiếp điểm đọc từ đúng cơ sở dữ liệu tài khoản (`accounts/<uin>_history.db`) thay vì file mặc định. Bổ sung bộ lọc so sánh `last_seen_id` khi đồng bộ nền để không bao giờ đếm lại các tin nhắn đã đọc thành tin chưa đọc.
- **Tối ưu hóa layout Responsive & ngăn vỡ khung chat trên màn hình nhỏ ([#123](https://github.com/ctdoteam1110/ctdozlite/issues/123)):** Khôi phục các điểm ngắt responsive (`is_compact_w`, `is_narrow_w`), tự động ẩn thanh thông tin drawer bên phải khi cửa sổ quá hẹp. Cho phép co giãn sidebar hội thoại linh hoạt theo tỷ lệ (tối đa 42% chiều rộng màn hình). Thêm cơ chế `.truncate()` ở tiêu đề chat để ngăn tràn chữ đè lên cụm nút gọi điện/video.
- **Ẩn các liên hệ chưa có tin nhắn trong danh sách chat chính:** Chỉ hiển thị những người dùng đã có phát sinh tin nhắn qua lại trong danh sách hội thoại bên trái (chuẩn hành vi Zalo gốc), ẩn các tài khoản danh bạ trống giúp sidebar gọn gàng hơn.
- **Sửa lỗi ký tự ô vuông (Tofu) và thiết kế lại popup thông báo:** Thay thế toàn bộ ký tự Unicode checkmark `✓` và dấu đóng `✕` không được font hỗ trợ bằng icon vector Lucide (`lucide::CHECK`, `lucide::X`). Mở rộng kích thước, padding và chiều cao thanh nhập liệu trong popup thông báo nổi góc màn hình.
- **Hợp nhất cảm xúc tin nhắn (Reaction):** Gộp các phản ứng cùng loại emoji thành một biểu tượng duy nhất kèm số lượng tổng, bổ sung hộp thoại chi tiết xem danh sách người thả cảm xúc.

## [0.0.9] - 2026-11-08

### Added (Tính năng mới & Cập nhật)
- **Họp nhóm Zavi trực tiếp (`src/call.rs`, `src/gui/workspace.rs`):** Tích hợp nút gọi nhóm "Họp Zavi" trên header thanh công cụ nhóm, hỗ trợ báo hiệu và kết nối luồng hội nghị đa điểm Zavi.
- **Popup thông báo nổi góc màn hình (Corner Notification) & Âm thanh báo (`src/gui/modals.rs`, `src/media.rs`):** Hiển thị thẻ thông báo tin nhắn mới ngoài desktop kèm nút mở chat nhanh, trả lời trực tiếp từ thông báo và phát âm thanh chuông báo tin nhắn (`play_notification_chime`).
- **Nút cuộn nhanh xuống tin nhắn mới nhất (`src/gui/workspace.rs`):** Tự động hiển thị nút mũi tên trôi ở góc dưới bên phải khung chat khi cuộn lên xem tin nhắn cũ, bấm để nhảy tức thì về tin nhắn mới nhất và triệt tiêu hiện tượng giật hình (flicker).
- **Hỗ trợ ghim tin nhắn cá nhân và đánh dấu sao cục bộ:** Bổ sung trường `is_pinned`, `is_starred` trong bong bóng tin nhắn và thanh thông báo tin ghim ở đầu cuộc trò chuyện.

### Fixed (Sửa lỗi)
- **Sửa lỗi đơ cuộc gọi video (Video call freeze):** Tinh chỉnh tiến trình bắt tay ZRTP và bộ đệm RTP/RTCP của luồng webcam/video, tự động đóng màn hình gọi khi đối phương đã nghe máy ở thiết bị khác.
- **Bảo mật & Tránh lộ tên file tạm:** Sửa lỗi đặt tên ảnh dán từ clipboard (`clip_preview_*`), ngăn ngừa rủi ro SSRF và loại trừ tệp lưu khóa riêng tư `sync_v2_keys.json` khỏi kho Git.
- **Tập tin đính kèm bất đồng bộ ([#85](https://github.com/ctdoteam1110/ctdozlite/issues/85)):** Đợi tín hiệu `file_done` trước khi hoàn tất gửi tệp đính kèm lớn, khắc phục lỗi HTTP 405 trên nút kẹp giấy.

## [0.0.8] - 2026-11-04

### Added (Tính năng mới & Cập nhật)
- **Hoàn thiện đồng bộ dữ liệu di động Android (`src/history_sync.rs`):** Hỗ trợ giải nén và giải mã toàn diện các tệp container `.db.crypt` (RSA 2048 + AES-256-CBC + LZMA2) từ bản sao lưu Zalo Android.
- **Nghiên cứu & Bắt tay Sync v2 iOS (Curve25519 / X25519 Double-Ratchet):** Triển khai giao thức bắt tay trao đổi khóa phiên cho việc đồng bộ từ thiết bị Apple iOS.
- **Quản lý đa tài khoản (Multi-Profile) (`src/account_manager.rs`):** Cho phép lưu trữ và chuyển đổi nhanh giữa nhiều tài khoản Zalo trên cùng một máy, lưu cơ sở dữ liệu tách biệt theo định danh (`accounts/<uin>_history.db`).
- **Xem Nhật ký mạng xã hội Zalo (`src/feed.rs`, `src/bin/view_feed.rs`):** Hỗ trợ nạp và đọc bảng tin nhật ký bạn bè từ cache SQLite cục bộ.

### Fixed (Sửa lỗi)
- **Khóa ô nhập liệu khi bị chặn chat trong nhóm ([#97](https://github.com/ctdoteam1110/ctdozlite/issues/97)):** Nhận diện cờ `posting_restricted` từ cấu hình nhóm Zalo và vô hiệu hóa thanh soạn thảo đối với thành viên không có quyền nhắn tin.
- **Tối ưu hóa khởi động với lịch sử chat lớn ([#44](https://github.com/ctdoteam1110/ctdozlite/issues/44)):** Tăng tốc mở ứng dụng bằng cơ chế nạp lịch sử phân trang `PRELOAD_MSGS` thay vì nạp toàn bộ tin nhắn vào RAM.

## [0.0.7] - 2026-11-03

### Fixed (Sửa lỗi & Tinh chỉnh giao diện)
- **Sửa lỗi gõ tiếng Việt Telex trên macOS bị nuốt dấu cách & lỗi phím Enter ([#71](https://github.com/ctdoteam1110/ctdozlite/issues/71)):** Bảo toàn ký tự khoảng trắng (`" "`) trong sự kiện `Event::Ime(ImeEvent::Commit(" "))` của macOS NSTextInputClient/egui trước đây bị lọc nhầm bởi `.is_empty()`, đồng thời gắn cờ `ime_Preedit_active` để phím `Enter` chỉ xác nhận từ đang gõ dấu thay vì gửi tin nhắn sớm.
- **Hiển thị trực tiếp ảnh trong hội thoại & Trình xem ảnh tích hợp ([#72](https://github.com/ctdoteam1110/ctdozlite/issues/72)):** Phóng to khung hiển thị ảnh trực tiếp trong bong bóng chat lên tối đa `340x320`, tự động ẩn chuỗi URL CDN thô (`https://...zdn.vn/...`) khi đã có ảnh đính kèm, và chuyển toàn bộ thao tác bấm vào ảnh hoặc liên kết ảnh sang mở `ImageViewerModal` ngay trong ứng dụng (hỗ trợ phóng to/thu nhỏ, sao chép ảnh vào clipboard và lưu về máy).
- **Tự động kích hoạt đồng bộ tin nhắn từ điện thoại ngay khi đăng nhập ([#73](https://github.com/ctdoteam1110/ctdozlite/issues/73)):** Tự động khởi chạy đồng bộ lịch sử đám mây kèm gửi gói yêu cầu WebSocket `cmd 12000` & `cmd 12888` tới điện thoại ngay sau khi đăng nhập QR/Mật khẩu hoặc khôi phục phiên mà không cần bấm nút thủ công.
- **Tải tệp đính kèm trực tiếp & giữ nguyên tên file gốc của người gửi ([#74](https://github.com/ctdoteam1110/ctdozlite/issues/74)):** Sửa thứ tự trích xuất tên tệp trong `parse_chat_message` (`src/chat.rs`) ưu tiên trường `title` trước `href` để không bao giờ lấy nhầm đường dẫn endpoint `renewMedia.doc` của Zalo CDN, đồng thời tải trực tiếp tệp về thư mục `Downloads` với đúng tên gốc của người gửi thay vì mở trình duyệt ngoài.

## [0.0.6] - 2026-11-02

### Added (Tính năng mới & Cập nhật)
- **Trang Danh bạ chuẩn Zalo PC (`src/gui/modals.rs`, `src/gui/workspace.rs`):** Hợp nhất hai nút Cá nhân và Nhóm chat trên thanh điều hướng trái thành mục **Danh bạ** duy nhất với 4 phân mục chuẩn Zalo Desktop (*Danh sách bạn bè*, *Danh sách nhóm và cộng đồng*, *Lời mời kết bạn*, *Lời mời vào nhóm và cộng đồng*), hỗ trợ gom nhóm theo chữ cái đầu (`A–Z`), tìm kiếm và lọc nhanh.
- **Khôi phục gói nhãn dán động "Mèo Ami Bụng Bự (GIF)" (`src/gui/stickers.rs`, `src/assets/ami_fat_cat/`):** Tích hợp bộ 15 sticker GIF động trong bảng chọn nhãn dán và hỗ trợ gửi/hiển thị trực tiếp dưới dạng ảnh động mượt mà.
- **Hiển thị văn bản định dạng giàu (Markdown & Zalo RTF `textProperties`) (`src/chat.rs`, `src/gui/messages.rs`):** Giải mã định dạng `styles` trong `params.textProperties` của Zalo PC/Mobile và hỗ trợ hiển thị trực tiếp **in đậm**, *in nghiêng*, ~~gạch ngang~~, `inline code`, khối mã (`code block`), trích dẫn (`blockquote`), tiêu đề và danh sách ngay trong bong bóng tin nhắn.
- **Đồng bộ trạng thái tắt thông báo (Mute) hai chiều ([#67](https://github.com/ctdoteam1110/ctdozlite/issues/67)), Đồng bộ tin nhắn từ điện thoại ([#68](https://github.com/ctdoteam1110/ctdozlite/issues/68)) & Hỗ trợ Đa tài khoản / Proxy ([#64](https://github.com/ctdoteam1110/ctdozlite/issues/64)).**

### Fixed (Sửa lỗi & Tinh chỉnh giao diện)
- **Cải tiến khung nhập tin nhắn đa dòng (`src/gui/workspace.rs`):** Tự động mở rộng chiều cao từ 1 lên tối đa 5 dòng (`34px` → `114px`) khi nhấn `Shift + Enter`, từ dòng thứ 6 trở đi tự cuộn dọc bên trong và khóa cứng chiều ngang để không bao giờ đẩy lệch cụm nút `🕒` và `Gửi`.
- **Thiết kế lại hộp thoại Hẹn giờ gửi tin nhắn & Nhắc hẹn (`src/gui/modals.rs`):** Chuyển sang thẻ nổi bo góc hiện đại có màn mờ nền (`backdrop`), lưới 4 nút chọn nhanh cân đối và băng thông báo vàng hổ phách độ tương phản cao.

## [0.0.5] - 2026-11-02

### Fixed (Sửa lỗi)
- **Sửa triệt để lỗi gộp nhầm/nhảy sai hội thoại khi tên Zalo trùng nhau ([#63](https://github.com/ctdoteam1110/ctdozlite/issues/63)):** Tách biệt hoàn toàn định danh theo `thread_id` thực tế trong `threads_represent_same_contact` (`src/chat.rs`), khôi phục lựa chọn hội thoại theo `t.id == prev.id` (`src/gui.rs`), giới hạn ánh xạ tên trong SQLite `hydrate_threads` (`src/store.rs`) chỉ cho `"Cloud của tôi"`, và ưu tiên `partner_id` khi tra cứu avatar cuộc gọi.
- **Sửa lỗi khởi tạo & kiểm tra gói cài đặt macOS native helpers ([#58](https://github.com/ctdoteam1110/ctdozlite/issues/58), [#20](https://github.com/ctdoteam1110/ctdozlite/issues/20)):** Xác thực kiến trúc `arm64`/`x86_64`/Universal và chữ ký ad-hoc cho `ctdozlite.app` trước khi đóng gói `.dmg`.
- **Mạng & Failover đa máy chủ tự động ([#27](https://github.com/ctdoteam1110/ctdozlite/issues/27)):** Tự động chuyển tiếp qua danh sách máy chủ dự phòng cho từng dịch vụ (`friend`, `group`, `group_poll`, `chat`, `msg`, `conversation`, `profile`) khi gặp lỗi kết nối hoặc HTTP 404/5xx.
- **Làm mới hội thoại minh bạch ([#23](https://github.com/ctdoteam1110/ctdozlite/issues/23)):** Đổi nhãn nút "Đã đồng bộ đám mây" trong hồ sơ thành "Làm mới hội thoại" và hiển thị chính xác số hội thoại/tin nhắn mới hoặc thông báo lỗi mạng thực tế.

### Added (Tính năng mới & Cập nhật)
- **Tự động kiểm tra, thông báo & cập nhật trực tiếp qua GitHub Releases API:** Tự động truy vấn `https://api.github.com/repos/ctdoteam1110/ctdozlite/releases/latest` khi khởi động và định kỳ mỗi 30 phút, gửi thông báo hệ điều hành (macOS Notification Center / Linux `notify-send` / Windows PowerShell toast), hiển thị thanh thông báo nổi và hộp thoại chi tiết danh sách sửa lỗi/cập nhật kèm nút **Cập nhật tự động ngay** (xác thực `SHA256SUMS.txt` + chữ ký số).
- **Hẹn giờ gửi tin nhắn & Nhắc hẹn ([#38](https://github.com/ctdoteam1110/ctdozlite/issues/38), [#24](https://github.com/ctdoteam1110/ctdozlite/issues/24)):** Bổ sung bảng `scheduled_messages` trong SQLite, bộ điều phối nền kiểm tra mỗi 2 giây trong worker, nút `🕒` cạnh ô nhập tin nhắn và hộp thoại quản lý tin nhắn hẹn giờ (`+15m`, `+1h`, `18:00 hôm nay`, `08:00 ngày mai` hoặc `YYYY-MM-DD HH:MM`).
- **REST API, MCP Server & Auto-Reply ([#35](https://github.com/ctdoteam1110/ctdozlite/issues/35)):**
  - Máy chủ MCP chuẩn JSON-RPC 2.0 qua `--mcp` (stdio) và `POST /api/v1/mcp` (`list_threads`, `get_messages`, `search_messages`, `send_message`, `schedule_message`, `list_scheduled`, `cancel_scheduled`, `list_autoreply_rules`).
  - Máy chủ HTTP REST API cục bộ (`127.0.0.1`) qua `--api-port <PORT>` hoặc `CTDOZLITE_API_PORT`.
  - Bộ quy tắc tự động trả lời (`autoreply_rules.json`) quản lý trực tiếp trong **Cài đặt → Tiện ích**.
- **Nhập (Migrate) lịch sử tin nhắn từ thư mục/máy khác ([#9](https://github.com/ctdoteam1110/ctdozlite/issues/9)):** Hỗ trợ gộp dữ liệu lịch sử từ file `.db`/`.sqlite`, `.json`/`.jsonl` hoặc toàn bộ thư mục vào `zalo_history.db` một cách idempotent.
- **Tùy biến Theme & Sticker Pack bằng JSON ([#7](https://github.com/ctdoteam1110/ctdozlite/issues/7)):** Hỗ trợ xuất/nạp bảng màu `theme.json` và bộ nhãn dán `custom_stickers.json` ngay trong **Cài đặt → Giao diện**.
- **Menu chuột phải quản lý hội thoại ([#5](https://github.com/ctdoteam1110/ctdozlite/issues/5), [#24](https://github.com/ctdoteam1110/ctdozlite/issues/24)):** Hỗ trợ Ghim/Bỏ ghim, Tắt/Bật thông báo, Ẩn/Hiện hội thoại, Hẹn giờ gửi tin nhắn và Xoá lịch sử cuộc trò chuyện.
- **Đóng gói cục bộ ([#15](https://github.com/ctdoteam1110/ctdozlite/issues/15)), Phân loại Release Notes ([#14](https://github.com/ctdoteam1110/ctdozlite/issues/14)) & Tối ưu CI ([#17](https://github.com/ctdoteam1110/ctdozlite/issues/17), [#13](https://github.com/ctdoteam1110/ctdozlite/issues/13), [#12](https://github.com/ctdoteam1110/ctdozlite/issues/12), [#10](https://github.com/ctdoteam1110/ctdozlite/issues/10)):** Thêm `packaging/package-local.sh`, `packaging/package-local.ps1`, `.github/release.yml`, manifest `latest.json` kèm SHA-256 và bộ test giao thức giải mã (`#19`, `#16`).

## [0.0.3] - 2026-04-19

### Added
- Đồng bộ lịch sử phân trang có lưu trạng thái (`src/history_sync.rs`) và giải mã gói sao lưu lịch sử Zalo PC (`src/history_backup.rs`).
- Trình tự cập nhật an toàn có kiểm tra mã băm SHA-256 và chữ ký tệp thực thi (`src/updater.rs`).
- Hỗ trợ tùy chọn `--data-dir` và biến môi trường `CTDOZLITE_DATA_DIR` (`src/paths.rs`).
