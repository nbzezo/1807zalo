# Kế hoạch triển khai 1807zalo — bản chốt

> Viết khi giao diện còn dùng egui: các đường dẫn `src/gui*` bên dưới là của giao diện cũ, đã gỡ ngày 27/12/2026. Mã tương ứng nay ở `src/gpui_ui/`, xem [Kiến trúc hệ thống](KIEN_TRUC_HE_THONG.md).

## Quy tắc giao diện áp dụng cho toàn bộ kế hoạch

- Bắt buộc áp dụng [UI UX Pro Max](https://github.com/nextlevelbuilder/ui-ux-pro-max-skill/blob/main/.claude/skills/ui-ux-pro-max/SKILL.md) khi thiết kế, triển khai và nghiệm thu mọi giao diện mới hoặc sửa đổi. Dùng [hướng dẫn cho desktop](https://github.com/nextlevelbuilder/ui-ux-pro-max-skill/blob/main/.claude/skills/ui-ux-pro-max/references/quick-reference.md) phù hợp với Rust và egui. Giữ bố cục mockup đã duyệt, dùng bảng màu, TextRole và thành phần sẵn có của ứng dụng.
- Viết tiếng Việt ngắn gọn, ưu tiên nhãn chữ. Không dùng emoji trang trí hoặc đặt biểu tượng trước từng tiêu đề, dòng mô tả. Chỉ dùng biểu tượng nhất quán khi giúp nhận biết thao tác. Nút chỉ có biểu tượng phải có tên truy cập và chú thích.
- Kiểm tra từng màn hình ở chế độ sáng, tối và khi thu hẹp cửa sổ. Văn bản thông thường đạt độ tương phản tối thiểu 4,5:1, dấu hiệu điều khiển và trạng thái quan trọng đạt 3:1. Không dùng riêng màu để phân biệt nhãn, ưu tiên hay lỗi.
- Kiểm tra thứ tự Tab, dấu hiệu tiêu điểm, thao tác bàn phím thay cho kéo thả và việc trả tiêu điểm khi đóng popup. Trường nhập có nhãn rõ ràng, lỗi hiện cạnh trường liên quan. Thông báo tự động không làm gián đoạn thao tác.

## Thứ tự triển khai

1. **Ưu tiên cao** (mục 6). Tái hiện và sửa hai lỗi nhập tin nhắn. Kiểm tra cả tình huống popup xuất hiện giữa lúc chọn tên và gửi câu trả lời.
2. **Điều hướng** (mục 4 và 7). Cho tắt Nhật ký và ẩn dòng Cloud trùng ở cột giữa. Kiểm tra cả hai bố cục trước khi thêm tab.
3. **Phân loại dùng chung** (mục 8). Chuyển dữ liệu cũ và kiểm tra bộ lọc hội thoại, thư mục, chuyển tiếp trước khi dùng nhãn cho hai tab mới.
4. **Ghi chú** (mục 1–3). Hoàn thiện bảng thẻ kiểu Google Keep, liên kết tin nhắn, tệp và nhắc lịch.
5. **Task** (mục 5). Dùng lại nhãn, tệp và nhắc lịch. Hoàn thiện danh sách, lịch và popup theo mockup đã duyệt.
6. **Thông báo cập nhật** (mục 9). Hiển thị tính năng mới theo phiên bản trước và sau khi nâng cấp.
7. **Nghiệm thu tích hợp** (mục 10). Kiểm tra dữ liệu sau khi nâng cấp, đổi tài khoản và khởi động lại.

Ghi chú, Task và nhãn lưu cục bộ theo tài khoản Zalo. Giữ nguyên cơ chế đồng bộ tin nhắn hiện tại. Không bổ sung đồng bộ đa thiết bị hay gửi lời mời cho người được gắn.

## 1. Bảng ghi chú và trình chỉnh sửa

- Đặt Ghi chú ngay dưới Tường nhà / Nhật ký bạn bè ở cả thanh biểu tượng và thanh điều hướng có chữ. Giữ bố cục hiện tại của ứng dụng, dùng vùng nội dung chính cho bảng ghi chú.
- Có Tất cả, Lưu trữ, Thùng rác, bộ lọc Nhãn, tìm theo tiêu đề và nội dung, chuyển giữa lưới tự điều chỉnh số cột và danh sách. Hiện Đã ghim trước Ghi chú khác, mới sửa trước trong mỗi nhóm.
- Ô Tạo ghi chú mở rộng để nhập văn bản hoặc checklist. Nhấn thẻ để mở hộp thoại chỉnh sửa. Cho phép đổi màu, ghim, đánh dấu từng việc, lưu trữ, khôi phục và xác nhận xóa vĩnh viễn. Các thao tác khi rê chuột cũng truy cập được bằng bàn phím.
- Dùng theme sáng/tối và TextRole hiện có. Tự lưu sau khi ngừng nhập và khi đóng. Nếu lưu lỗi, giữ bản nháp và cho thử lại, không chuyển bản nháp sang tài khoản khác.

## 2. Ảnh, tệp và liên kết hội thoại

- Thanh công cụ gồm Thêm ảnh, Đính kèm, Nhãn, Nhắc lịch và Đóng. Nhận nhiều ảnh qua hộp chọn, kéo thả hoặc Ctrl+V. Xem trước ở đầu ghi chú, mở lớn và gỡ từng ảnh.
- Đính kèm cho chọn tệp từ máy hoặc từ cuộc hội thoại. Với ảnh và tệp trên máy, mặc định sao chép vào thư mục riêng của tài khoản để còn mở được khi bản gốc di chuyển. Chỉ dọn bản sao không còn tham chiếu sau khi lưu thành công. Không xóa bản gốc.
- Từ ghi chú, chọn cuộc trò chuyện rồi tìm và chọn tệp. Theo chiều ngược lại, dùng **Thêm vào ghi chú** trên tin nhắn văn bản hoặc tệp, chọn ghi chú có sẵn hoặc tạo mới. Cho sửa phần văn bản trước khi lưu và giữ liên kết về tin gốc.
- Tệp hội thoại chỉ lưu mã hội thoại, mã tin nhắn, định danh tệp nếu có và tên hiển thị. Không sao chép nội dung hoặc lưu URL tải tạm. Hiển thị tên tệp, nguồn và nút **Mở tin nhắn** để chuyển đến đúng tin gốc và làm nổi bật tin đó.
- Khi tệp hết hạn, giữ tên và cho về tin gốc nếu còn. Khi tin bị thu hồi hoặc mất quyền truy cập, báo không khả dụng và cho gỡ liên kết. Phân biệt lỗi tải tạm thời để người dùng thử lại.

## 3. Nhãn và nhắc lịch

- Gắn nhiều nhãn cho ghi chú và lọc theo danh sách nhãn dùng chung ở mục 8.
- Tận dụng bộ chọn thời gian và thông báo hiện có. Mỗi ghi chú có một lịch, cho đặt, sửa, hủy và nhắc lại. Mặc định nhắc một lần, có tùy chọn lặp hằng ngày hoặc hằng tuần theo giờ địa phương.
- Hiển thị ngày giờ trên thẻ. Nhấn thông báo mở đúng ghi chú. Tôn trọng cài đặt ẩn nội dung khi khóa. Khi ứng dụng đã thoát, báo bù một lần khi mở lại đúng tài khoản, sau đó tính kỳ kế tiếp. Lưu trữ vẫn giữ lịch, chuyển vào thùng rác thì hủy lịch.

## 4. Công tắc Tường nhà / Nhật ký bạn bè

- Thêm công tắc trong Cài đặt → Giao diện, mặc định bật để giữ hành vi hiện tại. Lưu theo tài khoản và đọc trước khi dựng giao diện. Khi tắt, ẩn cả hai nút điều hướng và các lối vào từ hồ sơ, danh bạ, hội thoại. Ghi chú nằm ngay dưới Cloud của tôi, không chừa khoảng trống.
- Nếu đang xem Nhật ký, đóng trang và về Tin nhắn. Chặn tải ngay trước khi gom dữ liệu từ hội thoại trong trigger_feed_timeline_load và trước khi worker xử lý lệnh đang chờ. Không dựng trang, tải ảnh, truy vấn SQLite, gọi mạng hoặc đặt lịch vẽ lại riêng cho Nhật ký khi tắt.
- Hủy tác vụ riêng đang chạy nếu có thể, kiểm tra tín hiệu hủy giữa các bước không thể ngắt ngay. Loại kết quả cũ kể cả sau khi bật lại nhanh hoặc đổi tài khoản. Giải phóng bộ nhớ riêng của bài viết, hồ sơ, ảnh và trạng thái tải. Giữ nguyên dữ liệu trên đĩa, bộ nhớ đệm dùng chung và worker nhắn tin.
- Bật lại chỉ hiện các lối vào. Chờ người dùng mở Nhật ký mới tải dữ liệu.
- Kiểm thử tắt trước khởi động, tắt khi đang tải, bật lại nhanh và đổi tài khoản. Dùng bộ đếm giả xác nhận không phát sinh lượt quét, tải hoặc lịch vẽ lại riêng khi tắt. So sánh CPU, RAM và I/O khi rảnh sau khi tác vụ cũ kết thúc. Xác nhận Tin nhắn và Ghi chú vẫn hoạt động.

## 5. Task – Công việc và lịch hẹn cá nhân

### Danh sách và lịch

- Đặt Task ngay dưới Ghi chú ở cả hai thanh điều hướng. Hiện số công việc quá hạn, loại trừ việc đã hoàn thành hoặc đã hủy.
- Dùng toàn bộ chiều rộng vùng nội dung. Chế độ Danh sách có thanh chọn ngày theo tuần, nhóm Quá hạn, Hôm nay, Ngày mai, Sắp tới và Chưa có hạn. Đánh dấu hoàn thành ngay bằng ô chọn. Phân biệt lịch hẹn bằng biểu tượng lịch và khoảng giờ.
- Chế độ Lịch hỗ trợ ngày, tuần, tháng. Đặt công việc theo hạn và lịch hẹn theo khoảng bắt đầu–kết thúc. Tìm theo nội dung, lọc theo trạng thái, ưu tiên, nhãn và cuộc hội thoại.

### Tạo và chỉnh sửa bằng popup

- Nút **Tạo mới** cho chọn Công việc hoặc Lịch hẹn. Nhấn một mục trong danh sách hoặc lịch để sửa. Dùng chung popup giữa màn hình, làm mờ nền, không mở bảng bên phải. Nội dung dài cuộn bên trong, giữ nút lưu và hủy trong tầm nhìn.
- Menu chuột phải của tin nhắn có **Tạo công việc**, **Tạo lịch hẹn** cạnh **Thêm vào ghi chú**. Điền sẵn nội dung, người gửi, hội thoại và liên kết tệp để người dùng chỉnh trước khi lưu. Hiện trích dẫn và nút **Mở tin nhắn** về đúng nguồn. Dùng cách xử lý tệp và nguồn không còn khả dụng ở mục 2.
- Ctrl+S để lưu. Khi có thay đổi chưa lưu, nút Hủy, dấu X, Esc và thao tác rời popup để mở tin nhắn đều cần xác nhận trước khi bỏ thay đổi. Nếu lưu lỗi, giữ dữ liệu để thử lại. Khi đóng, giữ ngày đã chọn, bộ lọc và vị trí cuộn.

### Thông tin và nhắc lịch

- Tiêu đề bắt buộc, loại, mô tả, nhãn, ảnh, tệp, nguồn tin nhắn và checklist. Tự tính tiến độ theo số mục hoàn thành khi có checklist.
- Trong popup tạo và sửa công việc hoặc lịch hẹn, trường **Cá nhân và nhóm liên quan** cho tìm theo tên trong danh bạ và danh sách nhóm Zalo. Có thể chọn nhiều người và nhiều nhóm cùng lúc, hiển thị từng lựa chọn dưới dạng thẻ có nút gỡ. Gắn nhóm không tự thêm từng thành viên.
- Trạng thái gồm Chưa làm, Đang làm, Chờ xử lý, Hoàn thành, Đã hủy. Mức ưu tiên gồm Khẩn cấp, Cao, Trung bình, Thấp.
- Công việc có ngày giờ bắt đầu và hạn hoàn thành tùy chọn. Lịch hẹn có địa điểm và yêu cầu giờ kết thúc sau giờ bắt đầu.
- Nếu nhập cả hai mốc cho công việc, hạn không được trước lúc bắt đầu. Chỉ bật nhắc và lặp khi có mốc tính lịch. Với lịch tháng thiếu ngày đã chọn, dùng ngày cuối tháng đó rồi trở lại ngày gốc khi có thể.
- Nhắc trước hạn công việc hoặc giờ bắt đầu lịch hẹn 5, 15, 30 phút, 1 giờ hoặc tùy chỉnh. Hỗ trợ lặp hằng ngày, tuần, tháng. Dùng lại cơ chế nhắc ở mục 3, thông báo Windows mở đúng popup. Dừng nhắc cho kỳ đã hoàn thành hoặc đã hủy.
- Lưu cục bộ theo tài khoản trong SQLite, tách dữ liệu Task khỏi ghi chú. Lưu từng liên kết theo loại (cá nhân hoặc nhóm) và ID, độc lập với tin nhắn nguồn. Gắn người hoặc nhóm chỉ để tham chiếu, không tự gửi tin nhắn hay lời mời.

### Nghiệm thu Task

- Gắn đồng thời nhiều người và nhóm, kể cả khi trùng tên. Kiểm tra không gắn trùng, lưu rồi mở lại, gỡ riêng từng thẻ và giữ nguyên liên kết tin nhắn nguồn.
- Thử cả hai loại mục từ nút Tạo mới và từ tin nhắn có tệp. Kiểm tra liên kết về tin gốc, nguồn bị thu hồi, lưu lỗi, phím tắt, cảnh báo bỏ thay đổi và khôi phục vị trí danh sách.
- Kiểm tra chuyển ngày/tuần/tháng, lọc, việc chưa có hạn, đếm quá hạn, tiến độ checklist và khoảng giờ không hợp lệ. Dùng thời gian giả để kiểm tra nhắc lặp, tránh báo trùng và mở đúng mục theo tài khoản.

## 6. Sửa lỗi nhập tin nhắn

Hai giả thuyết dưới đây dựa trên việc đọc mã. Tái hiện bằng dữ liệu giả trước khi sửa, sau đó chạy lại cùng kịch bản để xác nhận.

### 6.1. Enter không gửi sau khi gắn thẻ

- Trong src/gui/workspace.rs, extract_active_mention_query đọc từ dấu @ cuối đến con trỏ, chấp nhận tối đa ba từ. Sau khi chọn tên bằng bàn phím hoặc chuột, cả hai nhánh đều xóa trạng thái ẩn gợi ý. Tên đã chọn kèm dấu cách vẫn khớp sau khi trim. Nếu gợi ý xuất hiện lại, Enter có thể chọn tên lần nữa và chosen_mention chặn gửi. Trường hợp đã gõ thêm nội dung không còn khớp cần kiểm tra riêng trạng thái con trỏ và tiêu điểm.
- Dùng chung bước xác nhận tên cho chuột, Tab và Enter. Ghi nhận vị trí @ và tên đã chốt trong bản nháp, đặt con trỏ sau khoảng trắng và giữ tiêu điểm ô chat. Không mở lại gợi ý từ cùng thẻ khi gõ tiếp. Cho phép gợi ý khi sửa tên hoặc bắt đầu @ mới. Cập nhật hoặc bỏ dấu mốc khi sửa văn bản, gửi, xóa hoặc đổi hội thoại.
- Chỉ dùng Enter chọn tên khi đang có truy vấn chưa chốt với gợi ý hợp lệ. Các lần sau tuân theo phím gửi đã cấu hình. Giữ nguyên xử lý bộ gõ và xuống dòng.
- Kiểm thử chọn bằng chuột, Tab, Enter với tên tiếng Việt nhiều từ, @All và hai thẻ liên tiếp. Thử gửi ngay, gõ thêm nội dung ngắn trùng phần đầu tên khác và câu dài, cả khi trả lời trích dẫn. Xác nhận gửi đúng một lần, đúng người, đủ nội dung. Kiểm tra Shift+Enter, chế độ Ctrl+Enter và Enter khi bộ gõ đang ghép chữ.

### 6.2. Popup tin nhắn làm mất tiêu điểm khi đang gõ

- Trong src/gui/modals.rs, popup thu gọn đã dùng with_active(false), còn popup đầy đủ có ô trả lời nhanh chưa đặt tùy chọn này. Phân biệt cửa sổ Windows mất kích hoạt với ô soạn thảo egui mất tiêu điểm khi tái hiện.
- Đặt with_active(false) cho popup đầy đủ. Khi hiện, cập nhật hoặc tự đóng, popup không được giành bàn phím. Chỉ chuyển tiêu điểm khi người dùng chủ động bấm trả lời nhanh hoặc mở hội thoại. Không ép ô chat lấy lại tiêu điểm mỗi khung hình vì có thể làm gián đoạn ứng dụng khác.
- Kiểm tra trên Windows với cả hai kiểu popup, một và nhiều thông báo liên tiếp, khi đang gõ tiếng Việt giữa câu hoặc chọn văn bản. Gõ tiếp được ngay, giữ đúng vị trí con trỏ và bản nháp, Enter gửi đúng hội thoại. Thử thêm khi đang gõ ở ứng dụng khác, bấm trả lời nhanh và mở tin gốc. Nếu vẫn lỗi, kiểm tra sự kiện kích hoạt cửa sổ và tiêu điểm egui trước khi thay đổi xử lý cửa sổ hệ thống.

## 7. Ẩn dòng Cloud của tôi trong danh sách hội thoại

- Giữ nút Cloud của tôi ở thanh bên. Khi không tìm kiếm, loại hội thoại Cloud khỏi danh sách giữa ở mọi bộ lọc, kể cả khi đang chọn hoặc đã ghim. Không tính Cloud vào số ghim hiển thị.
- Nhận diện theo send2me_id không rỗng của tài khoản, tránh ẩn nhầm hội thoại cùng tên. Chỉ lọc khi hiển thị, giữ nguyên dữ liệu, trạng thái ghim và khả năng tìm kiếm tin nhắn Cloud.
- Kiểm tra mở Cloud từ thanh bên, gửi tệp, chuyển hội thoại rồi mở lại. Dòng Cloud không xuất hiện lại khi có tin mới. Nếu chỉ Cloud được ghim thì không hiện Ghim (1).

## 8. Phân loại tùy chỉnh dùng chung

- Hội thoại, Ghi chú và Task dùng chung danh sách nhãn theo từng tài khoản. Mỗi mục có thể gắn nhiều nhãn độc lập. Gắn nhãn cho hội thoại không tự gắn cho công việc hoặc ghi chú tạo từ đó.
- Cuối menu **Phân loại** thêm **+ Thêm phân loại** và **Quản lý phân loại**. Cho nhập tên, chọn màu, đổi tên, đổi màu, kéo thả sắp xếp và xóa. Không nhận tên trống hoặc trùng sau khi bỏ khoảng trắng hai đầu và so sánh không phân biệt hoa thường.
- Đánh dấu các nhãn đang gắn trong menu. Bấm từng nhãn để gắn hoặc gỡ độc lập. **Bỏ phân loại** gỡ tất cả nhãn khỏi riêng hội thoại đó. Hiển thị các chấm màu theo thứ tự đã sắp xếp.
- Dùng cùng danh sách và màu ở bộ lọc hội thoại, thư mục, cửa sổ chuyển tiếp, Ghi chú và Task. Khi chọn nhiều nhãn để lọc, hiển thị mục khớp ít nhất một nhãn. Không chọn nhãn thì không giới hạn kết quả theo nhãn.
- Lưu nhãn trong SQLite theo tài khoản với ID ổn định, tên, màu và thứ tự. Liên kết từng đối tượng và bộ lọc thư mục bằng ID để đổi tên không mất liên kết. Trước khi xóa, xác nhận phạm vi ảnh hưởng trên cả ba khu vực. Chỉ xóa nhãn và các tham chiếu đến nhãn đó, giữ nguyên nội dung và nhãn khác.
- Lần đầu khởi tạo cho từng tài khoản, giữ sáu nhãn mặc định cùng màu hiện tại và chuyển các phân loại cũ từ thread_labels của đúng tài khoản, kể cả tên ngoài danh sách mặc định. Chuyển cả bộ lọc thư mục cũ. Chỉ đánh dấu hoàn tất khi giao dịch thành công. Mở lại không tạo trùng hoặc khôi phục nhãn đã chủ động xóa.
- Kiểm thử chuyển dữ liệu cũ, lỗi giữa chừng và chạy lại, đổi tài khoản, gắn nhiều nhãn, lọc và chuyển tiếp. Kiểm tra đổi tên, màu, thứ tự và xóa nhãn đang dùng ở cả ba khu vực sau khi mở lại ứng dụng.

## 9. Thông báo cập nhật và tính năng mới theo phiên bản

- Dùng văn bản đơn giản cho thông báo hệ điều hành, hộp thoại cập nhật và phần xem lại sau khi cài. Không dùng emoji hay biểu tượng trang trí. Ví dụ tiêu đề “Đã có phiên bản mới”, bên dưới ghi số phiên bản và mỗi thay đổi một dòng ngắn. Trong nội dung lấy từ GitHub, bỏ biểu tượng trang trí đầu dòng khi hiển thị, giữ nguyên tên tính năng và nội dung có nghĩa.

- Dùng lại bộ kiểm tra GitHub Releases khi khởi động, mỗi 30 phút và khi người dùng kiểm tra thủ công. Tôn trọng lựa chọn nhận bản beta. Không tạo thêm tác vụ kiểm tra nền.
- Khi có phiên bản mới, hiển thị phiên bản đang dùng, phiên bản mới và nội dung **Có gì mới?** trong hộp thoại cập nhật hiện có. Giữ các lựa chọn **Cập nhật ngay**, **Để sau**, **Bỏ qua bản này** và **Xem trên GitHub**. Chỉ tải và cài khi người dùng chọn cập nhật, giữ bước xác thực tệp hiện có.
- Mỗi bản phát hành có ghi chú tiếng Việt trên GitHub Releases, chia theo **Tính năng mới**, **Cải tiến** và **Sửa lỗi**. Dùng chung nội dung trong hộp thoại và Cài đặt. Ẩn nhóm rỗng. Nếu thiếu ghi chú, báo chưa có mô tả và cho mở trang phát hành đúng phiên bản.
- Khi kiểm tra tự động, chỉ thông báo một lần cho mỗi phiên bản trong một lần chạy, kể cả thông báo ngắn trong ứng dụng. Chỉ gửi thông báo hệ điều hành nếu người dùng đã bật. Khi đang gõ hoặc ứng dụng bị khóa, giữ dấu báo cập nhật và hoãn hộp thoại đến khi người dùng ngừng soạn hoặc mở khóa. Không chiếm tiêu điểm.
- **Để sau** giữ dấu báo và cho nhắc lại khi khởi động lần tiếp theo. **Bỏ qua bản này** tắt nhắc tự động riêng cho phiên bản đó. Kiểm tra thủ công vẫn xem được bản đã bỏ qua.
- Sau nâng cấp, hiện **Có gì mới trong phiên bản đang dùng** một lần khi mở ứng dụng. Lưu ghi chú theo phiên bản trước khi khởi động lại để xem được khi ngoại tuyến. Chỉ hiển thị nếu phiên bản thực tế khớp bản đã tải. Lưu phiên bản đã xem ở cấp ứng dụng để đổi tài khoản không làm hiện lại. Cho xem lại trong Cài đặt. Không hiển thị nội dung của bản mới hơn thay cho bản đã cài.
- Kiểm thử bằng phản hồi giả cho bản ổn định, beta, thiếu mô tả, mất mạng, kiểm tra lặp, bỏ qua và có bản mới hơn. Kiểm tra khi đang gõ, tắt thông báo hệ điều hành, nâng cấp thành công, nâng cấp thất bại và mở lại ngoại tuyến.

## 10. Lưu trữ và nghiệm thu

- Mở rộng SQLite của từng tài khoản trong MessageStore bằng bảng personal_notes, bảng tệp đính kèm và liên kết với nhãn dùng chung ở mục 8. Lưu trạng thái checklist có thứ tự, màu, ghim, lưu trữ, thời điểm sửa và xóa, hạn nhắc và quy tắc lặp. Tách khỏi group_notes. Khởi tạo an toàn trên cơ sở dữ liệu cũ.
- Trước khi đổi tài khoản, hoàn tất tự lưu Ghi chú và xử lý Task chưa lưu như khi đóng popup. Nếu lưu thất bại, giữ bản nháp để thử lại hoặc cho người dùng chủ động bỏ thay đổi. Sau khi đổi, xóa trạng thái giao diện, ảnh xem trước và lịch chờ của tài khoản trước. Kiểm tra lại tài khoản khi mở từ liên kết hoặc thông báo.
- Dùng chung cơ chế nhắc cho Ghi chú và Task. Khi ứng dụng chạy dưới khay hệ thống, vẫn nhắc đúng hạn. Thông báo không chiếm tiêu điểm. Kiểm tra nhắc bù sau nhiều kỳ, lặp qua cuối tháng và mở đúng mục khi bấm thông báo.
- Thử xuyên suốt từ một tin nhắn có tệp, tạo ghi chú và Task, gắn cùng nhãn rồi đổi tên nhãn. Kiểm tra bộ lọc cả ba nơi, gỡ nhãn riêng một mục và mở lại tin gốc. Sau khi đổi tài khoản rồi quay lại, dữ liệu và liên kết phải còn đúng.
- Kiểm thử trong tests/ với SQLite :memory:, tệp tạm, thời gian và tin nhắn giả. Bao phủ lưu lại và mở lại, lỗi ghi, cách ly tài khoản, lọc nhãn, checklist, khôi phục, dọn tệp, liên kết hai chiều, tin bị thu hồi, tệp hết hạn, nhắc lặp và chống báo trùng.
- Kiểm tra thủ công hai thanh điều hướng, cửa sổ hẹp/rộng, sáng/tối, thao tác bàn phím, kéo thả và dán ảnh. Chạy python -B scripts/check_invariants.py, cargo test --locked và cargo clippy --all-targets -- -D warnings. Không dùng mạng thật hay phiên đăng nhập thật trong kiểm thử.
