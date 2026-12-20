# Báo cáo rà soát kiến trúc ctdozlite

## 1. Kết luận tổng quan

Tôi đã rà soát mã nguồn ở chế độ **chỉ đọc**, không sửa file, không chạy build, kiểm thử hoặc gọi mạng. Không truy cập dữ liệu phiên đăng nhập, cơ sở dữ liệu thực hay nhật ký chứa thông tin nhạy cảm.

Phiên bản trong repository hiện là **0.13.0**, tên package `zalo1807`, binary `1807zalo` (`Cargo.toml:2-3`, `Cargo.toml:110-112`). Một số tài liệu vẫn phản ánh kiến trúc của những phiên bản cũ.

Ứng dụng đã có nền tảng kỹ thuật khá tốt, đặc biệt là phân trang lịch sử, FTS5, quản lý phiên, giới hạn tài nguyên media và cơ chế kiểm tra tài khoản khi đồng bộ. Tuy nhiên, những cơ chế này chưa được áp dụng đồng đều giữa các chức năng.

**Ba rủi ro lớn nhất cần xử lý trước khi tiếp tục mở rộng tính năng:**

1. Gửi tin, gửi tệp và xử lý kết quả bất đồng bộ có thể sử dụng sai tài khoản khi người dùng chuyển tài khoản.
2. Một số thao tác xóa, gửi lại, nhắc hẹn và chuyển tiếp Telegram có thể làm mất dữ liệu hoặc báo thành công chưa chính xác.
3. Chi phí xử lý tăng theo số lượng hội thoại và tin nhắn đã nạp, kể cả khi người dùng chỉ đang xem một hội thoại.

Báo cáo ưu tiên tình huống sử dụng Windows hằng ngày, nhiều tài khoản, lịch sử lớn, nhóm hoạt động liên tục và kết nối mạng không ổn định.

### Quy ước đánh giá

| Ký hiệu | Ý nghĩa |
|---|---|
| **Cao** | Có khả năng mất dữ liệu, sai tài khoản, lộ thông tin hoặc ảnh hưởng chức năng cốt lõi |
| **Trung bình** | Ảnh hưởng hiệu năng, độ ổn định hoặc gây khó khăn đáng kể khi bảo trì |
| **Thấp** | Bất tiện hoặc thiếu nhất quán có phạm vi ảnh hưởng nhỏ |
| **S** | Khoảng 0,5–2 ngày công |
| **M** | Khoảng 3–7 ngày công |
| **L** | Khoảng 2–4 tuần công hoặc hơn |

Thời gian là ước lượng kỹ thuật, bao gồm viết kiểm thử hồi quy cơ bản. Các hệ quả chưa được tái hiện khi chạy được đánh dấu **giả thuyết**.

---

## 2. Đối chiếu năm tài liệu hiện có

| Hạng mục đã được đề cập | Trạng thái hiện tại | Bằng chứng |
|---|---|---|
| Tách các file lớn | **Còn mở.** Đã tách một số module phụ trợ, nhưng các hàm điều phối chính vẫn rất lớn. | `docs/DE_XUAT_NANG_CAP.md:26-27`, `src/gui/worker.rs:2118`, `src/gui/workspace.rs:299` |
| Clippy và ghim toolchain | **Còn mở.** CI chạy kiểm tra invariant và test, vẫn dùng stable. Con số 194 lỗi cũ chưa được xác minh lại. | `docs/DE_XUAT_NANG_CAP.md:23-25`, `.github/workflows/ci.yml:30-46`, `.github/workflows/ci-release.yml:164-176` |
| Kiểm tra Bearer bằng thời gian hằng | **Đã làm.** | `docs/DE_XUAT_NANG_CAP.md:12`, `src/api_mcp.rs:1600-1622` |
| Giới hạn kết nối REST, kiểm tra Host | **Còn mở.** | `docs/DE_XUAT_NANG_CAP.md:33-35`, `src/api_mcp.rs:1635-1669` |
| Chữ ký xác thực bản cập nhật | **Còn mở.** SHA-256 hiện đã bắt buộc và có kiểm tra định dạng. | `docs/DE_XUAT_NANG_CAP.md:31-32`, `src/updater.rs:162`, `src/updater.rs:215-219` |
| FTS5 | **Đã làm.** Có trigger và xây dựng chỉ mục cho dữ liệu cũ. | `docs/DE_XUAT_NANG_CAP.md:52`, `src/store.rs:776-818` |
| Chuyển tìm kiếm SQLite khỏi UI | **Tài liệu đã cũ.** Tìm kiếm toàn cục và trong hội thoại đều đã có đường chạy nền. | `docs/DE_XUAT_NANG_CAP.md:76`, `src/gui.rs:4651-4673`, `src/gui/in_chat_db_search.rs:41-58` |
| Quét `LIKE` khi FTS không có kết quả | **Còn mở.** | `docs/DE_XUAT_NANG_CAP.md:77`, `src/store.rs:2555-2569` |
| MCP unread, mark-read, gửi file, quản lý lịch gửi | **Đã làm về mặt mã nguồn.** Độ tương thích với máy chủ thật chưa được xác minh. | `docs/DE_XUAT_NANG_CAP.md:50`, `src/api_mcp.rs:908`, `src/api_mcp.rs:941`, `src/api_mcp.rs:1017`, `src/api_mcp.rs:1052-1075` |
| Giới hạn unread khi chưa có mốc đọc | **Vẫn còn.** Đây là lựa chọn có chủ đích trong mã. | `docs/DE_XUAT_NANG_CAP.md:79-80`, `src/store.rs:3370-3395` |
| Chỉnh sửa tin nhắn | **Đã làm một phần.** Hiện dùng thu hồi rồi gửi lại. | `docs/DE_XUAT_NANG_CAP.md:96`, `src/gui/worker.rs:6691-6727` |
| Tin thoại không phụ thuộc ffmpeg | **Còn mở một phần.** Có MP3 dự phòng, AAC vẫn cần ffmpeg. | `docs/DE_XUAT_NANG_CAP.md:97`, `src/audio.rs:408-429`, `src/audio.rs:489-507` |
| Sao lưu mã hóa toàn bộ ứng dụng | **Còn mở.** Đã hỗ trợ nhập bản sao lưu Zalo Desktop có mã hóa. | `docs/DE_XUAT_NANG_CAP.md:99`, `src/backup.rs:1052-1092`, `src/gui/modals.rs:4316-4339` |
| Thu hồi, dán ảnh, tải lịch sử | **Đã có triển khai.** Kế hoạch production cần cập nhật. | `docs/KE_HOACH_PRODUCTION.md:22-36`, `src/chat.rs:7117`, `src/gui/messages.rs:814-831`, `src/gui/workspace.rs:7914-7938` |
| Dùng socket đã bắt tay cho cuộc gọi, điều khiển mic | **Đã nối ở mức mã nguồn.** Chất lượng cuộc gọi thực tế chưa kiểm chứng. | `docs/KE_HOACH_PRODUCTION.md:40-46`, `src/call.rs:3468-3490`, `src/media.rs:605`, `src/media.rs:669` |
| Badge, tiêu đề cửa sổ, yêu cầu chú ý | **Đã làm.** | `docs/KE_HOACH_PRODUCTION.md:52-53`, `src/gui.rs:6539-6551`, `src/gui/workspace.rs:3010-3017` |
| UI responsive, typography, màu, focus, phím tắt | **Đã triển khai nền tảng.** R13 và R14 hiện dành cho font và màu, nên đề xuất dùng R13 giới hạn kích thước file đã cũ. | `docs/KE_HOACH_UI_UX.md:457-473`, `src/gui/responsive.rs:78`, `src/gui/navigation.rs:66-86`, `scripts/check_invariants.py:691-692` |
| Toast lỗi và AccessKit | **Đã làm một phần.** Vẫn có khoảng trống ở một số luồng lỗi và widget tự vẽ. | `docs/KE_HOACH_UI_UX.md:471-475`, `Cargo.toml:42`, `src/gui/toast.rs:23-25`, `src/gui/theme.rs:640-657` |
| Đo hiệu năng | **Đã có mốc debug, còn thiếu mốc release thực tế.** | `docs/PERFORMANCE_BASELINE.md:23-33`, `tests/performance_baseline.rs:8-43` |
| Danh sách lỗi đã biết | **Đã cũ trong repository.** Có workflow sinh lại trang tài liệu, nhưng chưa xác minh nội dung đã xuất bản. | `docs/DA_BIET.md:3-8`, `.github/workflows/docs.yml:43`, `.github/workflows/pages.yml:40` |

Điểm quan trọng là kế hoạch nâng cấp trước đây đã giải quyết được khá nhiều vấn đề. Các phát hiện dưới đây tập trung vào phần còn thiếu hoặc những rủi ro phát sinh từ cách triển khai hiện tại.

---

# 3. Kiến trúc tổng thể

## A1. Các module lớn đang tập trung quá nhiều trách nhiệm

**Vấn đề:** Ranh giới giữa giao diện, điều phối nghiệp vụ, giao thức và lưu trữ chưa đủ rõ ràng.

**Bằng chứng:** Số dòng thực tế tại thời điểm khảo sát:

| File | Số dòng | Trách nhiệm đang tập trung |
|---|---:|---|
| `src/gui/modals.rs` | 17.466 | Cài đặt, cuộc gọi, thông báo, xem và in ảnh, video |
| `src/chat.rs` | 15.564 | Mô hình tin, hợp nhất dữ liệu, cache, HTTP, upload, nhóm |
| `src/gui/workspace.rs` | 13.646 | Sidebar, danh sách tin, composer, quản lý nhóm và script |
| `src/gui.rs` | 12.287 | Trạng thái ứng dụng, sự kiện, tài khoản, đăng nhập |
| `src/gui/worker.rs` | 10.351 | Runtime, hàng đợi, đồng bộ, gửi tin, cập nhật |
| `src/store.rs` | 6.090 | Schema, migration, dữ liệu tin, tìm kiếm, nháp, script |

Các điểm thể hiện sự pha trộn trách nhiệm nằm tại `src/chat.rs:1739`, `src/chat.rs:2215`, `src/chat.rs:3538`, `src/chat.rs:14183`, `src/gui/modals.rs:2919`, `src/gui/modals.rs:8242`, `src/gui/modals.rs:12804`, `src/gui/workspace.rs:10628`.

**Tác động:** Lập trình viên sửa một chức năng phải hiểu nhiều trạng thái không liên quan. Rủi ro bỏ sót kiểm tra tài khoản, xử lý lỗi hoặc cập nhật cache tăng lên.

**Mức độ:** Trung bình.

**Đề xuất:** **L.** Tách trước theo luồng nghiệp vụ có lỗi thực tế, gồm gửi tin, thao tác hội thoại, đồng bộ và lưu dữ liệu. Mỗi lần tách giữ nguyên API công khai và bổ sung kiểm thử hành vi. Rủi ro chính là thay đổi thứ tự xử lý sự kiện trong quá trình di chuyển mã.

## A2. Nhiều hàng đợi không giới hạn và UI xử lý sự kiện đến khi hết

**Vấn đề:** Khi tốc độ nhận sự kiện cao hơn khả năng xử lý, ứng dụng thiếu cơ chế kiểm soát áp lực hàng đợi.

**Bằng chứng:** Kênh GUI dùng `channel()` tại `src/gui.rs:3369`. Kênh lệnh worker dùng `unbounded_channel` tại `src/gui/worker.rs:2119`, kênh ghi dữ liệu tại `src/gui/worker.rs:3397-3398`, WebSocket tại `src/socket.rs:1054-1056`. GUI đọc liên tục bằng `try_recv()` tại `src/gui.rs:5651-5663` và kết thúc vòng xử lý tại `src/gui.rs:8871-8875`.

**Tác động:** Người dùng nhóm đông hoặc đang đồng bộ có thể gặp tăng RAM và độ trễ thao tác. Mức tăng thực tế là **giả thuyết**, chưa có phép đo tải.

**Mức độ:** Cao.

**Đề xuất:** **M–L.** Phân loại sự kiện cần bảo toàn, sự kiện có thể gộp và trạng thái chỉ cần giá trị mới nhất. Giới hạn thời gian xử lý sự kiện mỗi frame và đo tuổi sự kiện bằng hệ thống `ui_perf` hiện có. Rủi ro là làm mất thứ tự giữa các sự kiện phụ thuộc nhau.

## A3. Quy tắc bảo vệ tài khoản được triển khai không đồng đều

**Vấn đề:** Một số lệnh sử dụng tài khoản và thế hệ phiên đăng nhập để xác minh, trong khi các lệnh khác chỉ mang ID hội thoại.

**Bằng chứng:** Hàm kiểm tra chuẩn đã tồn tại tại `src/gui/worker.rs:1426-1435`. Đồng bộ được kiểm tra tại `src/gui.rs:5691-5708`. Ngược lại, lệnh gửi tin lấy phiên hiện hành khi tác vụ bắt đầu tại `src/gui/worker.rs:6202-6214`, lệnh gửi trích dẫn tại `src/gui/worker.rs:6352-6366`. Kết quả gửi được áp dụng theo hội thoại tại `src/gui.rs:6813-6831`.

**Tác động:** **Giả thuyết có cơ sở:** khi chuyển tài khoản đúng lúc tác vụ đang chờ, kết quả của tài khoản A có thể tác động đến hội thoại cùng ID của tài khoản B.

**Mức độ:** Cao.

**Đề xuất:** **M–L.** Chuẩn hóa một cấu trúc chứa `account_id`, `epoch` và `request_id` cho các lệnh có tác dụng phụ và sự kiện trả về. Bắt buộc kiểm tra trước khi thực thi và trước khi cập nhật UI. Rủi ro là loại nhầm kết quả hợp lệ khi người dùng chuyển A → B → A.

## A4. Khởi động worker phụ thuộc tuần tự vào SQLite và một yêu cầu mạng

**Vấn đề:** Worker chưa tiếp nhận vòng lặp lệnh chính cho đến khi hoàn thành nạp dữ liệu ban đầu và gọi `get_server_info`.

**Bằng chứng:** GUI gửi lệnh refresh, QR và kiểm tra cập nhật ngay khi tạo app tại `src/gui.rs:3810-3819`. Worker chờ nạp dữ liệu tại `src/gui/worker.rs:2455-2465`, tiếp tục chờ HTTP tại `src/gui/worker.rs:2469`, sau đó mới đến `cmd_rx.recv()` tại `src/gui/worker.rs:3421`. HTTP có timeout 35 giây tại `src/session.rs:738-739`.

Ngoài ra, có hai nơi phát lệnh `RefreshThreads` lúc khởi động tại `src/gui.rs:3815` và `src/gui/worker.rs:2898-2900`.

**Tác động:** Người dùng mạng yếu có thể nhìn thấy cửa sổ nhưng phải chờ QR hoặc thao tác khởi tạo khác. Có khả năng phát sinh yêu cầu refresh trùng.

**Mức độ:** Cao.

**Đề xuất:** **M.** Khởi động bộ nhận lệnh sớm, chạy nạp tóm tắt và lấy cấu hình máy chủ thành các tác vụ có trạng thái độc lập, gộp yêu cầu refresh cùng tài khoản. Rủi ro là thao tác được thực hiện trước khi những dữ liệu phụ thuộc sẵn sàng.

## A5. Nhiều tác vụ cạnh tranh trên runtime chỉ có hai luồng xử lý

**Vấn đề:** Một số tác vụ bất đồng bộ vẫn trực tiếp chạy SQLite, đọc file hoặc tính checksum đồng bộ.

**Bằng chứng:** Runtime được cấu hình hai luồng tại `src/gui/worker.rs:2139-2142`. Scheduler gọi SQLite trực tiếp tại `src/gui/worker.rs:2530-2544`. Upload đọc file và tính checksum tại `src/chat.rs:3550-3551`, `src/chat.rs:3836-3846`. Sau khi nhập một batch lịch sử, worker gọi hàm nạp lại hội thoại đồng bộ tại `src/gui/worker.rs:65-69`.

**Tác động:** Upload file lớn, thao tác trên ổ chậm hoặc SQLite bị khóa có thể làm trễ xử lý điều khiển, thông báo và kết nối.

**Mức độ:** Cao.

**Đề xuất:** **M.** Chuyển các đoạn chặn luồng sang nhóm tác vụ I/O có giới hạn đồng thời, tận dụng `spawn_blocking` như đường backfill tại `src/gui/worker.rs:5895-5914`. Rủi ro là tạo quá nhiều tác vụ nền nếu chuyển một cách cơ học.

## A6. Quản lý phụ thuộc native và bản vá vendor cần một quy trình kiểm tra thống nhất

**Vấn đề:** Ứng dụng phụ thuộc đồng thời vào hai crate nội bộ, hai bản vá egui và các helper native với quy trình kiểm thử riêng.

**Bằng chứng:** `Cargo.toml:12-19`, `Cargo.toml:68-69`, `Cargo.toml:100-103`, `.github/workflows/native-video-codec.yml:40-42`, `.github/workflows/ci-release.yml:474-486`.

**Tác động:** Nâng egui hoặc thay đổi codec có thể ảnh hưởng nhập liệu, hiển thị chữ, cuộc gọi và đóng gói theo nền tảng. **Giả thuyết:** một thay đổi tương thích ở crate riêng vẫn có thể gây lỗi khi tích hợp ứng dụng.

**Mức độ:** Trung bình.

**Đề xuất:** **M.** Lập danh sách bản vá vendor, phiên bản gốc, lý do giữ bản vá và kiểm thử bắt buộc khi nâng phiên bản. Ghép kiểm tra tích hợp native vào điều kiện phát hành tương ứng. Rủi ro là tăng thời gian CI.

---

# 4. Thiết kế cơ sở dữ liệu

## B1. Khóa chính tin nhắn có phạm vi toàn database nhưng nhiều thao tác lại giả định phạm vi hội thoại

**Vấn đề:** `msg_id` là khóa duy nhất toàn database, trong khi logic đối chiếu và hợp nhất thường sử dụng cả `thread_id`.

**Bằng chứng:** Schema tại `src/store.rs:707-718`. Kiểm tra tin trong cùng hội thoại tại `src/store.rs:2871-2879`, sau đó `INSERT OR IGNORE` tại `src/store.rs:2975-2997`. Đường nhập backup đã có xử lý trường hợp ID thuộc hội thoại khác tại `src/backup.rs:741-766`.

**Tác động:** **Giả thuyết:** nếu hai nguồn cung cấp cùng ID cho hai hội thoại khác nhau, bản ghi thứ hai có thể bị bỏ qua mà không phát sinh lỗi rõ ràng. Mã backup cho thấy trường hợp xung đột này đã được tính đến ở ít nhất một luồng.

**Mức độ:** Cao.

**Đề xuất:** **L.** Trước tiên bổ sung phát hiện và thống kê xung đột. Xác định rõ phạm vi duy nhất của ID theo từng nguồn. Nếu cần, dùng khóa nội bộ ổn định và ràng buộc duy nhất theo hội thoại, giữ nguyên ID giao thức. Rủi ro là làm sai liên kết trích dẫn, media, tin đã lưu và dữ liệu backup.

## B2. Mốc đã đọc có thể bị ghi lùi

**Vấn đề:** Trạng thái chưa đọc trong RAM chỉ cho phép tiến lên, nhưng SQLite cho phép ghi đè bằng mốc cũ.

**Bằng chứng:** `UnreadState::advance_seen` có so sánh thứ tự tại `src/unread.rs:107-121`. SQL cập nhật không kiểm tra thứ tự tại `src/store.rs:3331-3335` và `src/store.rs:3360-3365`. GUI tạo luồng ghi riêng tại `src/gui.rs:6267-6277` và `src/gui/workspace.rs:3026-3034`.

**Tác động:** Hai lần đọc hoàn thành ghi ngược thứ tự có thể khiến tin đã đọc xuất hiện lại sau khi khởi động hoặc khiến MCP báo số lượng khác GUI.

**Mức độ:** Cao.

**Đề xuất:** **S–M.** Đưa quy tắc so sánh ID vào SQL cập nhật mốc đọc và dùng chung cho mọi đường ghi. Tách riêng nghiệp vụ đánh dấu chưa đọc thủ công. Rủi ro là xử lý sai ID không phải số hoặc ID có số 0 ở đầu.

## B3. Ghi một hội thoại thay đổi vẫn có thể ghi lại toàn bộ tin đang giữ trong RAM

**Vấn đề:** Đơn vị cập nhật hiện là hội thoại, chưa phải tập tin nhắn thực sự thay đổi.

**Bằng chứng:** GUI clone hội thoại thay đổi tại `src/gui.rs:5031-5042`, định kỳ clone toàn bộ tại `src/gui.rs:5005-5022`. Hàm lưu duyệt mọi tin tại `src/store.rs:5134-5158`. Một tin đã tồn tại vẫn có thể trải qua truy vấn, hợp nhất JSON và cập nhật tại `src/store.rs:3033-3079`. Trigger FTS xóa và thêm lại chỉ mục khi cập nhật nội dung tại `src/store.rs:793-799`.

**Tác động:** Một tin mới trong hội thoại đã tải hàng nghìn tin có thể kéo theo lượng công việc SQLite lớn hơn nhiều mức cần thiết, làm tăng CPU, WAL và thời gian giữ khóa.

**Mức độ:** Cao.

**Đề xuất:** **L.** Theo dõi tập ID tin mới, sửa, thu hồi và thay đổi metadata. Ghi theo batch các thay đổi này, giữ snapshot đầy đủ cho khôi phục và đối soát định kỳ. Bổ sung điều kiện để trigger FTS chỉ chạy khi giá trị thực sự đổi. Rủi ro là bỏ sót cập nhật reaction hoặc metadata.

## B4. Mở database thường xuyên kéo theo kiểm tra schema và tranh chấp khóa

**Vấn đề:** Nhiều đường truy cập mở kết nối mới và thực hiện khởi tạo schema ngay cả khi chỉ đọc một giá trị.

**Bằng chứng:** `MessageStore::open` luôn gọi `ensure_schema` tại `src/store.rs:676-703`. Schema ghi chú và công việc khởi tạo transaction tại `src/personal_notes.rs:164-165`, `src/personal_tasks.rs:224-225`. `StoreJobs` mở lại database cho mỗi job tại `src/store_jobs.rs:35-40`. Khóa lưu trữ dùng chung toàn tiến trình tại `src/chat.rs:2136-2167`.

SQLite đã có WAL, giới hạn cache và timeout chờ khóa 5 giây tại `src/store.rs:641`, `src/store.rs:656-661`.

**Tác động:** Chi phí mở kết nối và tranh chấp ghi tăng theo số tài khoản, đặc biệt khi đồng bộ lịch sử song song với lưu nháp và nhắc hẹn.

**Mức độ:** Trung bình.

**Đề xuất:** **M.** Chạy migration khi kích hoạt tài khoản, tái sử dụng kết nối trên luồng ghi theo tài khoản và sử dụng kết nối đọc riêng. Thu hẹp khóa toàn cục thành khóa theo tài khoản ở những nơi an toàn. Rủi ro là giữ kết nối cũ trong lúc chuyển tài khoản hoặc xóa dữ liệu.

## B5. Một số truy vấn bỏ qua lợi ích của chỉ mục hoặc có kết quả thiếu nhất quán

**Vấn đề:** Tìm kiếm và truy vấn tin đã lưu còn thực hiện lượng công việc không cần thiết.

**Bằng chứng:**

- Có chỉ mục `idx_saved_due` tại `src/store.rs:1802-1803`, nhưng `due_saved_items` tải toàn bộ danh sách, join và sắp xếp rồi mới lọc trong Rust tại `src/store.rs:2357-2380`.
- FTS dùng tìm tiền tố tại `src/store.rs:307-325`, chỉ chuyển sang tìm chuỗi con khi không có kết quả tại `src/store.rs:2555-2569`.
- Tìm kiếm nâng cao lọc bằng `LOWER`, `LIKE`, `INSTR` trên nội dung và JSON tại `src/store.rs:2583-2633`.
- Benchmark hiện đo `search_messages`, trong khi GUI sử dụng `search_messages_advanced`, theo `tests/performance_baseline.rs:30-40` và `src/gui.rs:4657-4661`.

**Tác động:** Với cùng một truy vấn, kết quả tìm chuỗi giữa từ có thể biến mất khi FTS tìm được một kết quả tiền tố khác. Chi phí truy vấn trên lịch sử lớn chưa được benchmark hiện tại phản ánh đầy đủ.

**Mức độ:** Trung bình.

**Đề xuất:** **M.** Đưa điều kiện hạn nhắc vào SQL, xác định rõ chế độ tìm theo từ và tìm chuỗi con, bổ sung benchmark cho đúng truy vấn GUI. Rủi ro là thay đổi tập kết quả mà người dùng đã quen.

## B6. Xóa hội thoại chưa bảo đảm tính nguyên tử và vòng đời dữ liệu liên quan

**Vấn đề:** Xóa hội thoại gồm nhiều câu SQL độc lập và chưa bao phủ mọi bảng chứa nội dung liên quan.

**Bằng chứng:** `delete_thread` tại `src/store.rs:3157-3178` xóa messages, threads, group notes và group watch, bỏ qua lỗi của hai thao tác cuối. Các bảng drafts, message reminders và lịch sử sửa vẫn có nội dung riêng tại `src/store.rs:1811-1842`. Tin hẹn giờ nằm trong bảng riêng tại `src/scheduler.rs:65-77`.

**Tác động:** Có thể còn nội dung cũ, nhắc hẹn hoặc lịch gửi sau khi xóa hội thoại. Nếu một câu lệnh thất bại giữa chừng, trạng thái database có thể không đồng nhất.

**Mức độ:** Cao.

**Đề xuất:** **M.** Định nghĩa chính sách giữ và xóa cho từng loại dữ liệu, thực hiện các thay đổi liên quan trong một transaction. Với lịch gửi, yêu cầu người dùng lựa chọn rõ ràng. Rủi ro là xóa nhầm ghi chú hoặc dữ liệu người dùng muốn giữ.

## B7. Bảo vệ dữ liệu lưu trên máy chưa bao phủ lịch sử trò chuyện

**Vấn đề:** Cơ chế bảo vệ phiên và cơ chế bảo vệ nội dung trò chuyện có mức độ khác nhau.

**Bằng chứng:** Phiên có cơ chế vault tại `src/session_vault.rs:59-74`. SQLite được mở bằng kết nối thông thường tại `src/store.rs:636-644`, lưu `text` và `raw_json` tại `src/store.rs:707-716`. Bản tóm tắt lưu nội dung xem trước tại `src/chat.rs:2351-2367` và được serialize ra JSON tại `src/chat.rs:2375-2379`.

**Tác động:** Người có quyền đọc dữ liệu ứng dụng trên máy có thể tiếp cận lịch sử hoặc nội dung xem trước nếu không có lớp bảo vệ khác từ hệ điều hành.

**Mức độ:** Cao đối với tài khoản chứa dữ liệu công việc nhạy cảm.

**Đề xuất:** **L.** Xây dựng chế độ mã hóa dữ liệu cục bộ tùy chọn, bao gồm database, chỉ mục tìm kiếm, cache xem trước và tệp đính kèm. Xác định cơ chế khôi phục trước khi triển khai. Rủi ro lớn nhất là mất khả năng truy cập dữ liệu khi mất khóa hoặc chuyển máy.

---

# 5. API, giao thức và kết nối

## C1. WebSocket có backoff nhưng thiếu cơ chế phát hiện kết nối treo toàn diện

**Vấn đề:** Kết nối có thể duy trì trạng thái đã xác thực dù không còn nhận được dữ liệu hữu ích.

**Bằng chứng:** Backoff từ 1 đến 30 giây tại `src/socket.rs:154-156`, `src/socket.rs:339-350`. Handshake chờ trực tiếp tại `src/socket.rs:1131`, vòng lặp gửi ping và chờ dữ liệu tại `src/socket.rs:1160-1189`. Worker bỏ qua timeout chờ sự kiện tại `src/gui/worker.rs:2950-2955`, `src/gui/worker.rs:3140-3145`. HTTP fallback bị bỏ qua khi socket đang báo kết nối tại `src/gui/worker.rs:2479-2481`.

**Tác động:** **Giả thuyết:** sau sleep, đổi Wi-Fi hoặc lỗi NAT, ứng dụng vẫn hiển thị trực tuyến nhưng nhận tin chậm cho đến khi tầng mạng trả lỗi.

**Mức độ:** Cao.

**Đề xuất:** **M.** Áp dụng thời hạn riêng cho handshake, xác thực và ghi socket. Theo dõi thời điểm nhận phản hồi hợp lệ, đánh dấu kết nối suy giảm và kích hoạt HTTP đối soát khi cần. Thêm jitter cho reconnect nhiều tài khoản. Rủi ro là reconnect quá sớm khi máy chủ ít lưu lượng.

## C2. Nhật ký chẩn đoán WebSocket có thể chứa dữ liệu nhạy cảm

**Vấn đề:** Cơ chế trace tùy chọn ghi trực tiếp dữ liệu giao thức và thông tin xác thực trước khi lọc.

**Bằng chứng:** Trace xuất ra stderr khi được bật tại `src/socket.rs:696-703`. Đường xử lý ghi header phản hồi handshake tại `src/socket.rs:1133-1138`, ghi envelope và nội dung phản hồi xác thực tại `src/socket.rs:1210-1233`.

**Tác động:** Người dùng bật chế độ chẩn đoán rồi chia sẻ đầu ra có nguy cơ làm lộ dữ liệu phiên. Tôi chỉ kiểm tra mã tạo nhật ký, không xem nhật ký thực tế.

**Mức độ:** Cao.

**Đề xuất:** **S–M.** Chỉ cho phép ghi mã lệnh, trạng thái, kích thước, độ trễ và loại lỗi. Áp dụng bộ lọc thống nhất trước khi định dạng chuỗi. Rủi ro là giảm thông tin phục vụ chẩn đoán giao thức.

## C3. Phản hồi HTTP thành công chưa luôn đồng nghĩa với việc máy chủ chấp nhận tin nhắn

**Vấn đề:** Một số phản hồi không đầy đủ có thể được chuyển thành trạng thái gửi thành công.

**Bằng chứng:** HTTP trả nội dung rỗng được chuyển thành phản hồi thành công chung tại `src/session.rs:1736-1739`. `maybe_decrypt` trả lại dữ liệu ban đầu nếu xử lý thất bại tại `src/session.rs:1791-1805`. Hàm gửi văn bản kiểm tra mã lỗi dạng số rồi trả `Ok` tại `src/chat.rs:2809-2820`. Worker lấy ID mặc định rỗng và phát `MessageSent` tại `src/gui/worker.rs:1204-1213`, `src/gui/worker.rs:6299-6308`.

**Tác động:** Người dùng có thể thấy trạng thái đã gửi trong trường hợp chưa có đủ bằng chứng chấp nhận từ máy chủ. Tần suất phản hồi như vậy là **giả thuyết**.

**Mức độ:** Cao.

**Đề xuất:** **M.** Tách cách xác nhận phản hồi theo loại endpoint. Dùng ba trạng thái rõ ràng gồm đã xác nhận, bị từ chối và chưa xác định. Tận dụng đối soát qua WebSocket bằng client ID. Rủi ro là phân loại nhầm các endpoint hợp lệ không trả ID.

## C4. Xử lý hết hạn phiên có nhiều bản sao với mức kiểm tra khác nhau

**Vấn đề:** Việc đánh dấu hết hạn và đăng xuất được lặp lại trong nhiều nhánh worker.

**Bằng chứng:** Nhánh refresh xác minh lại tài khoản và epoch sau khi nhận khóa tại `src/gui/worker.rs:4487-4508`. Nhánh polling tại `src/gui/worker.rs:4857-4875` và gửi tin tại `src/gui/worker.rs:6320-6334` kiểm tra trước khi khóa rồi chỉ kiểm tra còn đăng nhập hay không khi đã giữ khóa.

**Tác động:** **Giả thuyết:** một phản hồi hết hạn của phiên trước có thể làm gián đoạn phiên mới nếu việc chuyển tài khoản diễn ra giữa hai bước kiểm tra.

**Mức độ:** Cao.

**Đề xuất:** **S–M.** Dùng một hàm xử lý hết hạn phiên duy nhất, xác minh chủ sở hữu và epoch ngay trong vùng khóa trước khi thay đổi trạng thái. Rủi ro là phát sinh vòng đăng nhập lại nếu xử lý sai các lỗi mạng tạm thời.

## C5. Giới hạn REST hiện kiểm soát kích thước tốt hơn thời gian và số lượng kết nối

**Vấn đề:** Server tạo tác vụ cho từng kết nối và áp dụng timeout theo từng lần đọc, chưa có hạn mức tổng cho toàn bộ yêu cầu.

**Bằng chứng:** `src/api_mcp.rs:1557-1578` áp dụng timeout 5 giây cho mỗi `read`. `src/api_mcp.rs:1635-1645` tạo tác vụ mới sau `accept`. Xác thực chỉ diễn ra sau khi đã đọc yêu cầu tại `src/api_mcp.rs:1662-1669`. Lỗi khởi động server GUI bị bỏ qua tại `src/gui/worker.rs:2504-2511`.

**Tác động:** Một ứng dụng tích hợp cục bộ hoạt động lỗi có thể giữ nhiều tác vụ, socket và bộ nhớ trong thời gian dài. Người dùng cũng khó biết vì sao API không khởi động.

**Mức độ:** Trung bình.

**Đề xuất:** **S–M.** Giới hạn số kết nối đồng thời, áp deadline cho toàn yêu cầu, xác thực sớm sau phần header, thêm kiểm tra Host và hiển thị lỗi khởi động API. Rủi ro là giới hạn quá thấp cho tác vụ MCP hợp lệ chạy song song.

## C6. Pipeline media chưa thống nhất giới hạn bộ nhớ và xử lý file

**Vấn đề:** Đường upload chính đã chia chunk nhưng một số đường dự phòng và Telegram vẫn tải toàn bộ file vào RAM.

**Bằng chứng:** Upload dùng chunk 1 MiB tại `src/chat.rs:3585-3608`; nhánh dự phòng đọc toàn bộ ảnh tại `src/chat.rs:3729-3732`. Telegram tải toàn bộ dữ liệu trước khi kiểm tra quota tại `src/tg_bridge.rs:660-670` và `src/tg_bridge.rs:770-774`. Trong khi đó Sync V2 đã kiểm tra cả kích thước khai báo lẫn kích thước tích lũy tại `src/history_sync.rs:3678-3698`.

**Tác động:** Người gửi nhiều file lớn hoặc dùng Telegram bridge có thể gặp tăng RAM, chậm giao diện và vượt giới hạn mong muốn trước khi quota được kiểm tra.

**Mức độ:** Cao.

**Đề xuất:** **M.** Dùng chung cơ chế tải theo luồng có giới hạn số byte, file tạm và hủy tác vụ. Chuyển đọc file đồng bộ ra khỏi runtime mạng. Rủi ro là làm thay đổi cách tạo multipart và thứ tự upload.

## C7. Tài khoản nền vẫn phải sao chép danh sách và chờ lưu từng frame

**Vấn đề:** Mỗi frame trò chuyện của tài khoản nền tạo bản sao danh sách hội thoại đã biết, sau đó chờ quá trình phân giải tên và ghi SQLite.

**Bằng chứng:** Mỗi tài khoản được tạo tác vụ riêng tại `src/background_accounts.rs:133-140`. Vòng xử lý clone danh sách tại `src/background_accounts.rs:205-212`, kiểm tra hội thoại mới bằng tìm kiếm tuyến tính tại `src/background_accounts.rs:217-231`, chờ thao tác lưu tại `src/background_accounts.rs:245-259`. Lỗi lưu bị bỏ qua.

**Tác động:** Chi phí tăng theo số tài khoản và số hội thoại. Người dùng có thể nhận thông báo nhưng không tìm thấy tin tương ứng trong lịch sử cục bộ nếu ghi thất bại.

**Mức độ:** Trung bình.

**Đề xuất:** **M.** Lưu chỉ mục hội thoại theo ID, chỉ tạo đối tượng cho hội thoại có thay đổi, gộp batch ghi và ghi nhận số lần lưu lỗi theo tài khoản. Rủi ro là ảnh hưởng chống trùng thông báo sau reconnect.

---

# 6. Luồng nghiệp vụ

## D1. Gửi hẹn giờ và gửi album có thể sử dụng sai tài khoản

**Vấn đề:** Tài khoản tạo công việc chưa được ràng buộc xuyên suốt quá trình gửi.

**Bằng chứng:** Scheduler lấy database của tài khoản hiện tại tại `src/gui/worker.rs:2526-2544`, sau đó mới clone phiên tại `src/gui/worker.rs:2548-2549`. Hàm `session_matches_active` chỉ so phiên với tài khoản đang hoạt động tại `src/gui/worker.rs:24-27`.

Với album, worker duyệt từng file tại `src/gui/worker.rs:7695-7698`, lấy lại phiên cho từng file tại `src/gui/worker.rs:7715-7728` và lấy tiếp phiên khi gửi chú thích tại `src/gui/worker.rs:7750-7763`.

**Tác động:** **Giả thuyết nghiêm trọng:** người dùng chuyển từ A sang B khi gửi album có thể khiến các file tiếp theo được gửi từ B. Lịch gửi của A cũng có thể được xử lý bằng phiên B nếu tài khoản đổi đúng thời điểm.

**Mức độ:** Cao.

**Đề xuất:** **M.** Chụp tài khoản và epoch ngay khi nhận công việc. Kiểm tra lại trước từng lần gửi, tạm dừng công việc khi tài khoản thay đổi và giữ phần chưa gửi. Rủi ro là gửi trùng khi khôi phục công việc bị gián đoạn.

## D2. Tin chưa gửi thành công không có bản lưu bền vững

**Vấn đề:** Bản nháp bị xóa trước khi hoàn tất gửi, trong khi các tin chưa xác nhận bị loại khỏi đường lưu lịch sử.

**Bằng chứng:** `send_with_echo` thêm echo rồi xóa nháp trước khi đưa lệnh vào worker tại `src/gui.rs:4703-4717`. Các trạng thái chưa xác nhận được định nghĩa tại `src/outgoing.rs:28-40` và bị loại khi persist tại `src/store.rs:5134-5139`. Gửi lại tạo một lần gửi mới tại `src/gui.rs:4725-4739`.

**Tác động:** Nếu đóng ứng dụng hoặc bị crash trong lúc gửi, người dùng có thể mất nội dung đã soạn. Khi trạng thái truyền không rõ ràng, gửi lại có thể tạo tin trùng.

**Mức độ:** Cao.

**Đề xuất:** **M–L.** Thêm bảng hộp thư đi cục bộ theo tài khoản với client ID, hội thoại, nội dung, thời điểm và trạng thái. Khi mở lại, đối soát trước khi cho phép gửi lại. Rủi ro là tự gửi trùng hoặc lưu nội dung nhạy cảm lâu hơn cần thiết.

## D3. Chức năng sửa tin bỏ qua kết quả thu hồi tin cũ

**Vấn đề:** Worker tiếp tục gửi nội dung mới ngay cả khi thu hồi tin cũ thất bại.

**Bằng chứng:** Kết quả `recall_message` bị bỏ qua tại `src/gui/worker.rs:6691-6699`. Sau đó worker gửi tin mới và phát `MessageEdited` tại `src/gui/worker.rs:6700-6727`. GUI thay nội dung và ID của tin cũ tại `src/gui.rs:7256-7273`.

**Tác động:** Nếu thu hồi thất bại nhưng gửi mới thành công, phía người nhận có thể thấy hai tin trong khi phía người gửi chỉ thấy một. Nếu thu hồi thành công nhưng gửi mới thất bại, nội dung gốc có thể đã mất khỏi cuộc trò chuyện.

**Mức độ:** Cao.

**Đề xuất:** **S–M.** Xử lý riêng kết quả từng bước, giữ nội dung mới dưới dạng nháp khi thất bại và hiển thị trạng thái thật của từng tin. Rủi ro là cần xử lý thêm trường hợp máy chủ chưa xác nhận thu hồi.

## D4. Hộp xác nhận xóa hội thoại chưa mô tả đầy đủ hành động thực tế

**Vấn đề:** Giao diện chỉ thông báo xóa dữ liệu cục bộ, nhưng worker còn gửi yêu cầu xóa lịch sử lên máy chủ.

**Bằng chứng:** Nội dung xác nhận tại `src/gui/workspace.rs:10425-10435`. Sau xác nhận, UI xóa danh sách trong RAM, gửi `DeleteThread` và báo thành công tại `src/gui/workspace.rs:10476-10506`. Worker bỏ qua kết quả HTTP tại `src/gui/worker.rs:4082-4097`. Đường giao thức gọi API xóa hội thoại với `onlyMe` tại `src/chat.rs:14202-14233`.

**Tác động:** Người dùng có thể thực hiện thao tác vượt quá phạm vi họ hiểu từ hộp xác nhận. Ảnh hưởng thực tế trên thiết bị khác là **giả thuyết**, cần xác minh bằng tài khoản thử nghiệm.

**Mức độ:** Cao.

**Đề xuất:** **M.** Phân tách rõ xóa dữ liệu trên máy và xóa lịch sử phía tài khoản. Chỉ báo thành công sau khi nhận kết quả tương ứng, hiển thị lỗi và cho phép khôi phục danh sách khi cần. Rủi ro là lịch sử đã xóa cục bộ có thể được đồng bộ trở lại.

## D5. Hàng đợi ghi lịch sử chưa có xác nhận hoàn tất khi chuyển tài khoản hoặc thoát

**Vấn đề:** GUI coi batch đã được tiếp nhận là đủ để cập nhật trạng thái lưu, trong khi worker vẫn có thể bỏ qua hoặc ghi thất bại.

**Bằng chứng:** GUI cập nhật baseline ngay khi gửi vào kênh tại `src/gui.rs:5005-5013`. Worker kiểm tra tài khoản trước khi chuyển batch tại `src/gui/worker.rs:3523-3528` và kiểm tra lần nữa khi ghi tại `src/gui/worker.rs:3403-3408`. Luồng thoát Windows chờ settings tại `src/gui.rs:12084-12102`; `on_exit` chỉ flush `StoreJobs` rồi thoát tiến trình tại `src/gui.rs:9013-9014`. Luồng `persist-threads` là hàng đợi riêng tại `src/gui/worker.rs:3397-3420`.

**Tác động:** Các thay đổi cuối cùng có thể chưa được lưu khi người dùng thoát nhanh hoặc chuyển tài khoản. Đường backfill đã có cơ chế giữ batch lỗi tại `src/gui/worker.rs:5939-5949`, nhưng đường ghi thông thường chưa có bảo đảm tương đương.

**Mức độ:** Cao.

**Đề xuất:** **M.** Bổ sung xác nhận ticket sau commit, hàng rào chờ hoàn tất cho từng tài khoản và hàng đợi thử lại có giới hạn. Rủi ro là làm chậm thoát ứng dụng khi ổ đĩa gặp lỗi.

## D6. Nhắc hẹn tin nhắn chưa có cơ chế xác nhận đã hiển thị

**Vấn đề:** Nhắc hẹn được đọc và xóa trước khi GUI xác nhận đã hiển thị thành công.

**Bằng chứng:** Hàm `claim_due_reminders` đọc danh sách, thực hiện `DELETE` riêng và bỏ qua lỗi tại `src/store.rs:2507-2540`. Worker chỉ gửi danh sách lên GUI sau đó tại `src/gui/worker.rs:2744-2760`. GUI đưa vào danh sách RAM và tạo thông báo tại `src/gui.rs:8063-8089`.

Ghi chú cá nhân đã có cơ chế nhận và xác nhận sau hiển thị tại `src/personal_notes.rs:332-342`, `src/personal_notes.rs:415-432`.

**Tác động:** Crash sau khi xóa có thể làm mất nhắc hẹn. Nếu xóa thất bại, nhắc hẹn có thể xuất hiện lại. Sự kiện `ReminderDue` cũng chưa mang định danh tài khoản như `NoteReminderTick`.

**Mức độ:** Cao.

**Đề xuất:** **M.** Tái sử dụng mô hình giao nhận của ghi chú, gồm ID lần giao, trạng thái chờ và xác nhận sau hiển thị. Rủi ro là thông báo lặp khi ứng dụng đóng đúng lúc xác nhận.

## D7. Telegram bridge đánh dấu đã xử lý ngay cả khi gửi lỗi hoặc chạy thử

**Vấn đề:** Tiến độ nhận dữ liệu Telegram được cập nhật độc lập với kết quả chuyển tiếp thành công.

**Bằng chứng:** Offset được tăng trước khi xử lý tại `src/tg_bridge.rs:619-623`. Lỗi gửi chỉ được ghi log tại `src/tg_bridge.rs:693-704`. Cờ đã xem và offset vẫn được lưu tại `src/tg_bridge.rs:706-712`, kể cả sau nhánh chạy thử.

Chiều ngược lại, `flush_queue` trả ID bằng 0 khi gửi thất bại tại `src/tg_bridge.rs:212-225`, nhưng vòng xử lý vẫn cập nhật cache tại `src/tg_bridge.rs:595-617`.

**Tác động:** Tin chuyển tiếp thất bại có thể bị bỏ qua vĩnh viễn. Chạy thử có thể làm thay đổi tiến độ của lần chạy thực tế tiếp theo.

**Mức độ:** Cao đối với người sử dụng bridge.

**Đề xuất:** **M.** Tách chế độ chạy thử khỏi toàn bộ ghi trạng thái nghiệp vụ. Lưu công việc chờ chuyển tiếp, chỉ xác nhận hoàn tất sau thành công và giữ danh sách lỗi để thử lại có kiểm soát. Rủi ro là chuyển tiếp trùng nếu chưa đối soát được kết quả trước đó.

## D8. Chuỗi phát hành có khoảng trống về nguồn gốc và khả năng tái tạo

**Vấn đề:** Quy trình phát hành còn phụ thuộc vào công cụ thay đổi theo thời gian và có khác biệt giữa đóng gói thủ công với CI.

**Bằng chứng:**

- Workflow tải `appimagetool` từ kênh `continuous` và thực thi ngay tại `.github/workflows/ci-release.yml:275-277`.
- Workflow tạo bảng checksum và manifest từ cùng tập artifact tại `.github/workflows/ci-release.yml:537-541`, `.github/workflows/ci-release.yml:568-578`.
- CI truyền phiên bản số riêng cho installer Windows tại `.github/workflows/ci-release.yml:91-99`, `.github/workflows/ci-release.yml:382`.
- Script đóng gói cục bộ chỉ truyền `MyAppVersion` tại `packaging/package-local.ps1:23-26`, trong khi `packaging/windows/installer.iss:8-9` và `packaging/windows/installer.iss:39-44` sử dụng phiên bản số.

**Tác động:** Khó tái tạo chính xác bản phát hành và có khả năng gặp lỗi đóng gói phiên bản beta cục bộ. SHA-256 hiện kiểm tra toàn vẹn nhưng chưa cung cấp bằng chứng độc lập về nguồn phát hành.

**Mức độ:** Cao.

**Đề xuất:** **M.** Ghim phiên bản và checksum công cụ đóng gói, dùng chung logic chuẩn hóa phiên bản, ký manifest phát hành và xác minh trước khi cài. Rủi ro là làm gián đoạn cập nhật khi chuyển đổi khóa hoặc định dạng manifest.

---

# 7. Trải nghiệm người dùng và hiệu năng giao diện

## E1. Chọn kết quả tìm kiếm có thể mang bản nháp sang hội thoại khác

**Vấn đề:** Đường điều hướng từ kết quả tìm kiếm thay đổi trực tiếp chỉ số hội thoại mà bỏ qua quy trình lưu và nạp nháp.

**Bằng chứng:** Nhấn kết quả tìm kiếm gán `selected_thread_index` tại `src/gui/workspace.rs:2982-2987`. Nhấn hội thoại thông thường sử dụng `switch_thread_with_draft` tại `src/gui/workspace.rs:3005-3008`. Hàm này thực hiện lưu nháp, nạp nháp và đặt lại trạng thái hội thoại tại `src/gui.rs:4796-4824`.

**Tác động:** **Giả thuyết có mức độ nghiêm trọng cao:** người dùng đang soạn nội dung cho A, chọn kết quả tìm kiếm thuộc B, rồi gửi nhầm nội dung đang có trong ô soạn.

**Mức độ:** Cao.

**Đề xuất:** **S.** Chuyển mọi đường điều hướng hội thoại qua một hàm chung, bao gồm kết quả tìm kiếm, phím tắt, thông báo và nhắc hẹn. Rủi ro là làm thay đổi vị trí cuộn hoặc focus hiện tại.

## E2. Tìm kiếm toàn cục loại kết quả theo nội dung và không giữ ID tin nhắn

**Vấn đề:** Hai tin giống nội dung nhưng thuộc hội thoại khác nhau có thể bị gộp thành một kết quả.

**Bằng chứng:** `DbHit` chỉ chứa hội thoại, văn bản và thời gian tại `src/message_search.rs:9-15`. Hàm gộp bỏ qua kết quả có text trùng tại `src/message_search.rs:85-94`. GUI cũng bỏ ID khi chuyển kết quả tại `src/gui.rs:4662-4667`. Khi click chỉ chuyển hội thoại và sao chép truy vấn tại `src/gui/workspace.rs:2943-2949`, `src/gui/workspace.rs:2982-2987`.

Kiểm thử hiện có kiểm tra loại lặp theo văn bản tại `tests/message_search.rs:54-64`.

**Tác động:** Các câu phổ biến như “Đã nhận”, “OK”, nội dung chuyển khoản hoặc mẫu thông báo có thể thiếu kết quả. Người dùng khó nhảy chính xác đến tin cần tìm.

**Mức độ:** Cao.

**Đề xuất:** **M.** Giữ `msg_id` và `thread_id` xuyên suốt kết quả tìm kiếm. Loại trùng theo định danh tin, sau đó dùng cơ chế mở đúng tin đã có tại `src/gui.rs:4947-4958`. Rủi ro là kết quả lặp nếu ID local và ID máy chủ chưa được hợp nhất.

## E3. Tìm kiếm chưa phân biệt đang tải, không có kết quả và lỗi SQLite

**Vấn đề:** Giao diện có thể hiển thị thông báo không tìm thấy trong lúc tìm kiếm chưa hoàn thành hoặc database gặp lỗi.

**Bằng chứng:** Có debounce 250 ms tại `src/message_search.rs:4-6`. Khi chưa có kết quả, `db_hits()` trả danh sách rỗng tại `src/message_search.rs:63-68`. Lỗi SQLite cũng bị đổi thành danh sách rỗng tại `src/gui.rs:4659-4671`. Giao diện hiển thị trạng thái không tìm thấy dựa trên hai danh sách rỗng tại `src/gui/workspace.rs:2968-2977`.

**Tác động:** Người dùng có thể kết luận nhầm rằng lịch sử đã mất hoặc truy vấn sai, đặc biệt trên máy chậm.

**Mức độ:** Trung bình.

**Đề xuất:** **S.** Bổ sung trạng thái chờ nhập, đang tìm, có kết quả, không có kết quả và thất bại. Cung cấp nút thử lại cho lỗi đọc dữ liệu. Rủi ro là hiển thị trạng thái cũ khi người dùng gõ nhanh.

## E4. Một số thao tác nặng vẫn chạy trực tiếp trên UI

**Vấn đề:** Đường đọc cài đặt nhóm, đăng nhập, dán ảnh và kết thúc ghi âm còn thực hiện I/O hoặc mã hóa ngay trong quá trình xử lý giao diện.

**Bằng chứng:**

- Workspace nhóm mở SQLite trong khi dựng checkbox tại `src/gui/workspace.rs:4694-4705`.
- Màn hình login gọi `list_saved_accounts` mỗi lần render tại `src/gui.rs:10351-10353`; hàm này duyệt thư mục và đọc hồ sơ tại `src/account_manager.rs:384-440`.
- Dán bitmap được xử lý trên UI tại `src/gui.rs:11713-11725`, ghi PNG tại `src/gui/messages.rs:713-728`.
- Kết thúc ghi âm gọi `stop_and_encode()` tại `src/gui/workspace.rs:12012-12021`, sau đó chờ tiến trình ffmpeg tại `src/audio.rs:525-540`.

**Tác động:** Đăng nhập nhiều tài khoản, dán ảnh độ phân giải cao hoặc gửi đoạn thoại dài có thể làm cửa sổ tạm ngừng phản hồi.

**Mức độ:** Cao.

**Đề xuất:** **M.** Cache danh sách tài khoản khi mở màn hình đăng nhập, tải quyền nhóm khi đổi hội thoại, chuyển mã hóa ảnh và âm thanh sang tác vụ nền có trạng thái tiến trình. Rủi ro là kết quả hoàn thành sau khi người dùng chuyển hội thoại hoặc hủy thao tác.

## E5. Danh sách hội thoại vẫn duyệt nhiều dữ liệu ngoài vùng nhìn thấy

**Vấn đề:** Sidebar đã bỏ qua phần vẽ ngoài màn hình nhưng vẫn cấp phát layout cho từng dòng và tính lại thứ tự định kỳ.

**Bằng chứng:** Cache hết hạn sau 500 ms và clone danh sách khi trúng cache tại `src/gui/workspace.rs:1829-1839`. Quá trình sắp xếp duyệt tin nhắn để lấy timestamp tại `src/gui/workspace.rs:1928-1938`. Vòng lặp tạo vùng tương tác trước khi kiểm tra hiển thị tại `src/gui/workspace.rs:2051-2092`.

Đáng chú ý, sắp xếp dùng timestamp từ `messages`, trong khi dữ liệu khởi động chủ yếu nằm ở `presentation.last_message_ts` tại `src/store.rs:3943-3958` và phần xử lý hộp người lạ đã sử dụng cả hai giá trị tại `src/gui/workspace.rs:2058-2065`.

**Tác động:** Danh sách nhiều nghìn hội thoại có thể làm tăng thời gian frame. **Giả thuyết:** thứ tự các hội thoại chưa nạp tin có thể không phản ánh chính xác thời gian mới nhất trong một số trạng thái.

**Mức độ:** Trung bình.

**Đề xuất:** **M.** Dùng timestamp tóm tắt đã cập nhật khi merge, xác định phạm vi dòng cần dựng theo viewport và thay cache hết hạn theo thời gian bằng phiên bản dữ liệu. Rủi ro là sai vị trí cuộn khi ghim hoặc chèn các dòng đặc biệt.

## E6. Phiên bản dữ liệu dùng cho layout vẫn bị vô hiệu hóa quá rộng

**Vấn đề:** Sự kiện thay đổi tin của hội thoại khác vẫn có thể làm mất hiệu lực cache của hội thoại đang xem.

**Bằng chứng:** `changes_message_data` bao gồm nhiều loại sự kiện tại `src/gui.rs:2455-2476`. GUI tăng phiên bản trước khi lọc tài khoản và hội thoại tại `src/gui.rs:5660-5663`. `ThreadVersion` kiểm tra 512 tin cuối mỗi frame và toàn bộ danh sách khi có thay đổi hoặc sau 60 frame tại `src/thread_version.rs:21-24`, `src/thread_version.rs:83-94`. Layout được dựng lại khi khóa phiên bản đổi tại `src/gui/workspace.rs:11422-11449`. Quote index cũng phụ thuộc phiên bản này tại `src/quote_index.rs:227-237`.

**Tác động:** Người đang đọc lịch sử dài có thể bị ảnh hưởng bởi tin nhắn liên tục ở các nhóm khác, dù danh sách tin chính đã hỗ trợ culling.

**Mức độ:** Trung bình.

**Đề xuất:** **M.** Theo dõi phiên bản theo từng hội thoại, chỉ tăng sau khi xác định dữ liệu thực sự thay đổi. Giữ cơ chế fingerprint làm công cụ đối soát trong giai đoạn chuyển đổi. Rủi ro là giao diện không cập nhật nếu bỏ sót một đường thay đổi dữ liệu.

## E7. Toast lỗi có thể bị ghi đè và tạo repaint kéo dài

**Vấn đề:** Toast lỗi không tự hết hạn nhưng dùng chung một vị trí trạng thái với mọi thông báo khác.

**Bằng chứng:** `show_toast` ghi đè nội dung, loại và hành động tại `src/gui.rs:11536-11553`. `show_error_toast` sử dụng cùng trạng thái tại `src/gui.rs:11610-11620`. Thời gian sống lỗi là vô hạn tại `src/gui/toast.rs:23-25`. Overlay tiếp tục yêu cầu repaint sau 60 ms tại `src/gui/modals.rs:2457-2467`. Một số lỗi gửi thoại vẫn dùng toast thông thường tại `src/gui/workspace.rs:12037-12047`.

**Tác động:** Lỗi quan trọng có thể biến mất khi xuất hiện thông báo mới. Khi lỗi vẫn hiện, ứng dụng có thể tiếp tục đánh thức giao diện dù không có thay đổi cần vẽ.

**Mức độ:** Trung bình.

**Đề xuất:** **S–M.** Tách hàng đợi lỗi khỏi thông báo thông thường, giữ hành động thử lại và chỉ hẹn repaint khi cần animation, hover hoặc hết hạn. Rủi ro là tích tụ quá nhiều thông báo nếu không gộp lỗi trùng.

## E8. AccessKit và TUI còn thiếu tính nhất quán trong tương tác

**Vấn đề:** Một số điều khiển tự vẽ chưa gắn trực tiếp nhãn và trạng thái truy cập, còn TUI tiếp tục vẽ theo vòng lặp cố định.

**Bằng chứng:** Các bubble đã có nhãn truy cập tại `src/gui/messages.rs:6597`, `src/gui/messages.rs:6805`. Tuy nhiên, toggle trong settings vẽ nhãn riêng tại `src/gui/modals.rs:205-228`, phần switch tự vẽ tại `src/gui/theme.rs:1881-1918` chưa khai báo rõ vai trò và trạng thái bật/tắt trong helper này. TUI gọi `terminal.draw` và đợi sự kiện 30 ms tại `src/tui.rs:3060-3065`.

**Tác động:** **Giả thuyết:** trình đọc màn hình có thể khó nhận biết công tắc gắn với cài đặt nào. TUI tạo công việc vẽ lặp lại khi người dùng không thao tác.

**Mức độ:** Trung bình.

**Đề xuất:** **M.** Gắn nhãn tiếng Việt, vai trò và trạng thái cho widget tự vẽ. Cho phép kích hoạt bằng bàn phím. Chuyển TUI sang vẽ khi dữ liệu thay đổi hoặc đến hạn animation. Rủi ro là mất cập nhật trạng thái thời gian hoặc tạo vùng focus trùng.

---

# 8. Top 10 ưu tiên

Thứ tự dưới đây dựa trên nguy cơ mất dữ liệu, sai tài khoản, phạm vi người sử dụng bị ảnh hưởng và chi phí triển khai.

| # | Việc cần làm | Phát hiện | Mức độ | Công sức |
|---:|---|---|---|---|
| 1 | Ràng buộc tài khoản và epoch cho toàn bộ thao tác gửi, album, scheduler và kết quả trả về | A3, D1, C4 | Cao | M–L |
| 2 | Sửa luồng chuyển hội thoại từ kết quả tìm kiếm để bảo toàn bản nháp | E1 | Cao | S |
| 3 | Làm rõ phạm vi xóa hội thoại, kiểm tra kết quả và xóa dữ liệu theo transaction | D4, B6 | Cao | M |
| 4 | Bổ sung hộp thư đi bền vững, trạng thái chưa xác định và đối soát trước khi gửi lại | D2, C3 | Cao | M–L |
| 5 | Bảo đảm hoàn tất ghi dữ liệu khi chuyển tài khoản, thoát và xử lý lỗi SQLite | D5, B2 | Cao | M |
| 6 | Sửa cơ chế xác nhận chuyển tiếp Telegram và giao nhận nhắc hẹn | D6, D7 | Cao | M |
| 7 | Loại dữ liệu nhạy cảm khỏi trace và xác thực nguồn bản cập nhật | C2, D8 | Cao | S–M |
| 8 | Phát hiện WebSocket treo, cải thiện reconnect và tránh chặn khởi động | C1, A4 | Cao | M |
| 9 | Giảm ghi lặp SQLite, chuẩn hóa định danh tin và hạn chế tranh chấp khóa | B1, B3, B4 | Cao | L |
| 10 | Giảm công việc trên UI và runtime, giới hạn hàng đợi, tối ưu tìm kiếm và layout | A2, A5, E2–E6 | Cao | L |

## Lộ trình triển khai đề xuất

### Đợt 1 — Bảo toàn dữ liệu và tài khoản

Ưu tiên các thay đổi có phạm vi nhỏ, dễ kiểm chứng:

- Sửa chuyển hội thoại từ kết quả tìm kiếm.
- Bảo vệ gửi album và lịch gửi bằng tài khoản cùng epoch.
- Chặn ghi lùi mốc đã đọc.
- Xử lý đầy đủ kết quả thu hồi khi sửa tin.
- Sửa việc Telegram đánh dấu thành công khi gửi lỗi.
- Loại nội dung nhạy cảm khỏi trace.

### Đợt 2 — Ổn định luồng gửi và nhận

- Hộp thư đi bền vững.
- Xác nhận commit khi lưu tin.
- Khôi phục công việc bị gián đoạn.
- Thống nhất xử lý hết hạn phiên.
- Theo dõi sức khỏe WebSocket.
- Giới hạn hàng đợi và tài nguyên media.

### Đợt 3 — Hiệu năng và tái cấu trúc

- Ghi dữ liệu theo thay đổi của từng tin.
- Chuyển hoàn toàn tác vụ chặn luồng khỏi UI.
- Tối ưu sidebar và cache theo từng hội thoại.
- Hoàn thiện benchmark release.
- Tách module theo những ranh giới nghiệp vụ đã ổn định.

Tôi không khuyến nghị bắt đầu bằng việc chia đồng loạt sáu file lớn. Các lỗi về tài khoản, vòng đời dữ liệu và xác nhận tác vụ cần được xác định bằng kiểm thử hồi quy trước khi thay đổi cấu trúc module.

---

# 9. Điểm chưa kiểm chứng

Do phạm vi khảo sát chỉ đọc, những nội dung sau chưa thể kết luận bằng thực nghiệm.

| Nội dung | Giới hạn kiểm chứng |
|---|---|
| Hiệu năng thực tế | Chưa đo CPU, RAM, p95/p99 thời gian frame, tốc độ mở ứng dụng, thời gian chờ khóa SQLite hoặc dung lượng WAL. |
| Baseline hiện có | Tài liệu ghi nhận trung vị tải 100 tin là 1,841 ms và tìm kiếm là 61,599 ms trên debug với 10.000 tin giả. Không thể suy ra hiệu năng release từ số liệu này (`docs/PERFORMANCE_BASELINE.md:25-33`). |
| Tính duy nhất của `msg_id` | Chưa xác minh hợp đồng định danh giữa dữ liệu máy chủ, tin local, Sync V2 và bản sao lưu thực tế. |
| Lỗi cạnh tranh đa tài khoản | Chưa tái hiện việc gửi album, nhận phản hồi hoặc hẹn giờ đúng lúc chuyển tài khoản. |
| Tương thích giao thức | Chưa xác minh phản hồi HTTP bất thường, tình trạng mất ACK, tác dụng xóa hội thoại trên thiết bị khác hoặc khả năng chống gửi trùng phía máy chủ. |
| Đồng bộ lịch sử | Chưa chạy nhập backup lớn, mất mạng giữa batch, dữ liệu thiếu trang hoặc quá trình đồng bộ bị gián đoạn. |
| SQLite và migration | Chưa chạy `EXPLAIN QUERY PLAN`, migration trên các phiên bản cũ, kiểm tra toàn vẹn hoặc mô phỏng ổ đĩa đầy. |
| Gọi thoại và video | Chưa đo jitter, mất gói, độ trễ, chất lượng cuộc gọi nhóm hoặc khả năng tương thích thiết bị âm thanh. |
| UX thực tế | Chưa kiểm tra Windows DPI, nhiều màn hình, IME tiếng Việt, NVDA, Narrator, trạng thái tray và độ phản hồi của từng viewport. |
| Phát hành | Chưa xác minh cấu hình phê duyệt GitHub Environment, kết quả CI gần nhất, installer thực tế hoặc artifact đã xuất bản. |
| Tình trạng kiểm thử | Đã đọc các đường mã và một số bộ kiểm thử liên quan, không thực thi test, build, Clippy hoặc script invariant. |
| Phạm vi đọc mã | Đã tập trung vào các luồng trọng yếu của năm khu vực được yêu cầu. Chưa kiểm toán từng dòng của toàn bộ codec native, bản vá vendor, thuật toán media và các công cụ phụ trợ. |

**Kết luận cuối:** Repository đã có đủ nền tảng để tiếp tục phát triển thành ứng dụng desktop ổn định. Khoản đầu tư có giá trị lớn nhất hiện nay là thống nhất quyền sở hữu dữ liệu theo tài khoản, bảo đảm các thao tác có thể phục hồi khi thất bại và giảm công việc lặp lại trên đường xử lý tin nhắn. Đây cũng là ba điều kiện giúp việc tách các module lớn sau này an toàn hơn.