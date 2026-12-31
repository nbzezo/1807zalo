# Hướng dẫn sử dụng 1807zalo

Tài liệu tóm tắt các tùy chọn dòng lệnh, thao tác trên giao diện đồ họa (GUI) và bảng phím tắt của giao diện terminal (TUI).

---

## 1. Tham số dòng lệnh (CLI Flags)

| Tham số | Ý nghĩa | Ví dụ |
|---|---|---|
| `--data-dir <PATH>` | Chọn thư mục lưu phiên, cache, log và cơ sở dữ liệu; đường dẫn tương đối tính từ thư mục khởi chạy. | `1807zalo --data-dir ./local-data --gui` |
| `--set-data-dir <PATH>` | Windows: kiểm tra và lưu thư mục dữ liệu cho những lần chạy sau. Không chuyển dữ liệu. | `1807zalo --set-data-dir "D:\ZaloData"` |
| `--reset-data-dir` | Windows: bỏ đường dẫn đã lưu để thử lại thư mục mặc định. Giữ lựa chọn sao chép đã ghi nhớ. | `1807zalo --reset-data-dir` |
| `--profile <TÊN>` | Chạy hồ sơ dữ liệu riêng trong thư mục con `profiles/<tên>`. | `1807zalo --profile work --gui` |
| `--print-data-dir` | Chuẩn bị và in thư mục dữ liệu rồi thoát, không mở giao diện hay kết nối mạng. | `1807zalo --print-data-dir` |
| `--gui` | Chạy chế độ giao diện đồ họa (mặc định nếu không truyền tham số). | `1807zalo --gui` |
| `--tui` | Chạy chế độ giao diện dòng lệnh trong terminal. | `1807zalo --tui` |
| `--qr` | Yêu cầu tạo mã QR đăng nhập ngay khi khởi động TUI. | `1807zalo --tui --qr` |
| `--dev` | Bật nhật ký chẩn đoán. | `1807zalo --dev` |
| `--api-port <PORT>` | Mở REST/MCP HTTP trên `127.0.0.1:<PORT>`. Cần đặt `CTDOZLITE_API_TOKEN` và gửi `Authorization: Bearer <token>` trong mỗi yêu cầu. | `1807zalo --gui --api-port 8765` |
| `--mcp` | Chạy máy chủ Model Context Protocol (JSON-RPC 2.0 trên stdio). | `1807zalo --mcp` |
| `--logout` | Xóa phiên đăng nhập hiện tại (`session.json`) rồi thoát. | `1807zalo --logout` |
| `--phone <SỐ>` | Điền sẵn số điện thoại khi thử đăng nhập bằng mật khẩu. | `1807zalo --tui --phone 0912345678` |
| `--pass <MK>` | Điền sẵn mật khẩu. | `1807zalo --tui --phone 0912345678 --pass ...` |
| `--dump` | Lưu các gói phản hồi JSON ra thư mục `dump/` để phục vụ phân tích. | `1807zalo --dump` |
| `--version` / `-V` | In phiên bản rồi thoát mà không khởi tạo thư mục dữ liệu. | `1807zalo --version` |

### Công cụ MCP / REST cho tin chưa đọc, đánh dấu đã đọc và gửi tệp

| Công cụ MCP | REST tương ứng | Chức năng |
| :--- | :--- | :--- |
| `zalo_list_unread` | `GET /api/v1/unread?limit=50` | Liệt kê hội thoại có tin chưa đọc (dựa trên mốc đã đọc lưu cục bộ), kèm số tin và tin mới nhất |
| `zalo_mark_read` | `POST /api/v1/threads/<id>/read` (body tùy chọn `{"msg_id": "...", "is_group": true}`) | Gửi xác nhận "đã xem" lên Zalo và lưu mốc đã đọc. Nếu bật **Ẩn trạng thái đã xem** thì chỉ lưu cục bộ |
| `zalo_send_file` | `POST /api/v1/messages/send-file` (body `{"to_id", "file_path", "caption", "is_group"}`) | Gửi ảnh/video/tệp từ máy (tối đa 100 MB) |
| `zalo_list_scheduled` / `zalo_cancel_scheduled` | `GET /api/v1/scheduled` / `DELETE /api/v1/scheduled/<id>` | Xem và hủy tin hẹn giờ |

`zalo_send_file` **mặc định tắt**. Để bật, khai báo các thư mục được phép gửi trong biến `CTDOZLITE_MCP_FILE_ROOTS` (trên Windows phân tách bằng `;`). Agent chỉ gửi được tệp nằm trong các thư mục này. Tệp nhạy cảm (`session.json`, `*.db`, cookie, khóa, `*.log`) và tệp trong thư mục dữ liệu của ứng dụng luôn bị chặn. Ví dụ PowerShell trên Windows:

```powershell
$env:CTDOZLITE_API_TOKEN = "chuoi-bi-mat-dai"
$env:CTDOZLITE_MCP_FILE_ROOTS = "C:\Users\ban\Documents\GuiZalo;D:\BaoCao"
.\1807zalo.exe --gui --api-port 8765
```

Khi chạy `--mcp --thread <id>`, mọi công cụ trên chỉ thao tác được với đúng hội thoại đã khóa.

---

Thư mục dữ liệu mặc định (phiên đăng nhập, lịch sử tin nhắn, cache, cài đặt) tùy theo hệ điều hành:

| Hệ điều hành | Thư mục mặc định |
| :--- | :--- |
| macOS | `~/Library/Application Support/1807zalo` |
| Linux | `$XDG_DATA_HOME/1807zalo`, nếu không đặt thì `~/.local/share/1807zalo` |
| Windows | Thư mục làm việc hiện tại (như cũ) |

Trên macOS và Linux, mở app từ menu ứng dụng hay từ terminal ở bất kỳ thư mục nào đều dùng chung một bộ dữ liệu. `--profile <tên>` dùng thư mục con `profiles/<tên>`. `--data-dir` ghi đè mọi lựa chọn trên. Thư mục mặc định trên macOS/Linux và thư mục chỉ định bằng `--data-dir` có quyền `0700` trên Unix. Nếu thư mục không ghi được, chương trình báo lỗi trước khi mở dữ liệu.

**Chuyển dữ liệu cũ trên Linux:** trước đây bản Linux lưu dữ liệu vào thư mục làm việc (thường là `~` khi mở từ menu). Lần đầu chạy bản mới, nếu thư mục mặc định còn trống, chương trình tự **sao chép** dữ liệu cũ từ thư mục làm việc hoặc `~` (chọn nơi dùng gần nhất) sang thư mục mới. Chỉ các tệp dữ liệu của app được sao chép (`session*.json`, `zalo_history.db`, `accounts/`, `app_settings.json`, `stickers_cache/`, …); log và tệp khác không bị đụng tới. Bản gốc được giữ nguyên, có thể tự xóa sau khi kiểm tra. Không sao chép khi đã dùng `--data-dir`.

**Thư mục dự phòng trên Windows:** nếu chưa lưu đường dẫn và không thể chuẩn bị thư mục dữ liệu mặc định, app dùng `%LOCALAPPDATA%\Programs\1807zalo`. Thư mục mặc định là thư mục làm việc (ví dụ thư mục cài đặt trong `Program Files`) hoặc thư mục con `profiles/<tên>` khi dùng `--profile`. Đường dẫn đã lưu được ưu tiên hơn thư mục mặc định. Khi phát hiện dữ liệu cũ, app hỏi bạn muốn sao chép hay bắt đầu mới. Đóng các phiên 1807zalo đang dùng dữ liệu cũ trước khi sao chép. Tùy chọn **Không hỏi lại** ghi nhớ lựa chọn cho lần dùng thư mục dự phòng tiếp theo. App giữ nguyên dữ liệu gốc và dừng nếu không thể sao chép an toàn.

Đường dẫn dự phòng được lưu trong `%LOCALAPPDATA%\1807zalo\storage.json`. Dùng `--set-data-dir` để đổi đường dẫn lâu dài, `--reset-data-dir` để xóa đường dẫn đã lưu, hoặc `--data-dir` để ghi đè cho một lần chạy. Nếu cần chọn cách xử lý dữ liệu cũ, hãy mở giao diện hoặc dùng TUI tương tác. `--print-data-dir` không mở hộp thoại.

`--version` không chuẩn bị thư mục dữ liệu. Có thể dùng `--data-dir` để chọn lại thư mục đã có dữ liệu.

## 2. Giao diện đồ họa (GUI)

### 2.1. Đăng nhập
1. Chạy `./target/release/1807zalo --gui`.
2. Mở ứng dụng Zalo trên điện thoại, quét mã QR hiển thị trên màn hình và bấm **Đăng nhập**. Khi mã QR hết hạn (180s), ứng dụng tự động làm mờ mã để tránh quét nhầm và cho phép tạo mã mới.
3. Sau khi xác nhận, phiên làm việc được mã hoá và lưu vào `session.json` (bảo vệ bằng `session_vault` từ `v0.1.7`: Windows DPAPI; khóa theo máy/người dùng trên macOS/Linux). Ở những lần mở tiếp theo, ứng dụng tự nạp lại phiên này mà không cần quét lại mã QR.

### 2.2. Nhắn tin & Gợi ý Sticker tự động
- **Tìm kiếm, hộp thư Ưu tiên / Khác & tắt thông báo 2 chiều:** Sử dụng ô tìm kiếm phía trên danh sách bên trái (hỗ trợ tìm tiếng Việt không dấu), lọc theo tab *Tất cả*, *Ưu tiên*, *Khác* (`#260`), *Cá nhân*, *Nhóm*, và đồng bộ trạng thái tắt thông báo hai chiều với Zalo PC (`#269`).
- **Gợi ý nhãn dán khi đang gõ:**
  - Khi nhập từ khóa hoặc cụm từ ngắn trong ô chat (`xin chào`, `cảm ơn`, `ok`, `haha`, `buồn`, `khóc`, `nhớ`, `cố lên`, `mệt quá`, `đi chơi`, `trà sữa`...), ứng dụng tự động truy vấn API sticker của Zalo và hiển thị dải gợi ý phía trên khung soạn thảo.
  - Bấm trực tiếp vào sticker để gửi, hoặc dùng phím mũi tên `↑` để chọn lên thanh gợi ý, `←` / `→` để di chuyển, `Enter` để gửi và `Esc` để đóng.
  - Bấm biểu tượng kính lúp ở góc phải thanh gợi ý để mở toàn bộ kết quả tìm kiếm của từ khóa đó trong bảng Sticker Picker.
- **Kho nhãn dán (Sticker Picker):**
  - Bấm biểu tượng nhãn dán cạnh ô nhập tin nhắn để mở bảng chọn.
  - Tab **Tìm kiếm** tự động tìm nhãn dán ngay khi gõ từ khóa mà không cần bấm Enter.
  - Tab **Kho nhãn** cho phép duyệt và ghim các bộ nhãn dán từ máy chủ Zalo.
- **Tương tác trên tin nhắn:**
  - Rê chuột lên bong bóng tin nhắn để dùng nhanh nút **Thả tim (`❤️`)**, **Trả lời**, **Chuyển tiếp** hoặc mở menu mở rộng (`...`). Trỏ vào icon tim để chọn cảm xúc khác, bấm `+` để xem thêm.
  - Nhấp chuột phải vào bong bóng tin nhắn để chọn đầy đủ cảm xúc (reaction), trả lời trích dẫn, chuyển tiếp, sao chép nội dung, ghim, đánh dấu sao, thu hồi tin nhắn với mọi người hoặc xóa ở phía cá nhân.
  - Hỗ trợ dán ảnh trực tiếp từ clipboard (`Ctrl+V` trên Windows/Linux, `Cmd+V` & `NSImage` trên macOS `#273`), xem trước 40+ định dạng tài liệu (PDF/SVG/Office/tệp nén/mã nguồn), lưu tệp đúng thư mục `download_dir` (`#275`), thẻ OA `ZInstant`, bình chọn nhóm (Group Polls) và mở trình duyệt ảnh toàn hội thoại (`ImageViewerModal`).
- **Nút `+` trên ô nhập tin nhắn** mở những thứ gửi vào trò chuyện từ một cửa sổ riêng:
  - **Bình chọn** (chỉ trong nhóm): viết câu hỏi, từ 2 đến 20 phương án, chọn lúc kết thúc và các tùy chọn. Người tạo bấm `…` trên thẻ để **Kết thúc bình chọn**; kết thúc rồi thì không mở lại được. Nhóm chỉ cho trưởng nhóm và phó nhóm tạo thì mục này mờ đi và ghi rõ lý do.
  - **Danh thiếp:** chọn một hoặc nhiều người, hoặc danh thiếp của chính bạn. Số điện thoại chỉ gửi kèm khi bạn bật **Gửi kèm số điện thoại**. Thẻ chưa gửi được có nút **Gửi lại**.
  - **Nhắc hẹn chung:** cả nhóm, hoặc cả hai người, thấy nhắc hẹn và được Zalo báo khi đến giờ. Người tạo sửa hoặc hủy ngay trên thẻ; người khác bấm **Thêm vào lịch hẹn của tôi** để có một công việc riêng. Xem lại ở **Thông tin → Danh sách nhắc hẹn**. Muốn nhắc riêng mình thì dùng nút `🕒` như trước.
  - **Số tài khoản:** gửi một tài khoản ngân hàng đã lưu trên Zalo của bạn, hoặc thêm tài khoản mới. Thẻ có nút chép số và **Phóng to mã** để quét bằng ứng dụng ngân hàng. Khi người khác gửi, hãy so tên chủ tài khoản trong ứng dụng ngân hàng trước khi chuyển tiền.
  - Mất mạng đúng lúc đang tạo hoặc gửi thì ứng dụng không tự gửi lại, mà nhắc bạn xem trong trò chuyện trước, để khỏi bị trùng.

### 2.3. Bảo mật PIN 4 số, Đa tài khoản, Khay hệ thống & Bộ nhớ
- **Khóa ứng dụng (App Lock PIN4):** Bật trong **Cài đặt → Quyền riêng tư** (hoặc modal thiết lập nhanh), hỗ trợ khóa tức thì bằng phím tắt `Ctrl+L` / nút ổ khóa trên thanh tiêu đề, tự động khóa khi không tương tác hoặc ngủ máy, ẩn nội dung thông báo và cách ly cuộc gọi khi đang khóa.
- **Thông tin cá nhân và mã QR:** Bấm tên bạn ở góc trên bên trái, chọn **Thông tin cá nhân** để đổi tên Zalo, lời giới thiệu, ngày sinh, giới tính và ảnh đại diện (kéo và phóng to để chọn phần ảnh, hoặc dùng lại ảnh cũ). Chọn **Mã QR của tôi** để người khác quét kết bạn; mã chép, lưu hoặc gửi vào trò chuyện được. Tài khoản kinh doanh chỉ đổi được lời giới thiệu ở đây.
- **Thiết bị đang đăng nhập:** **Cài đặt → Tài khoản** liệt kê điện thoại và các máy đang liên kết. Zalo có khi chỉ cho biết số máy. Muốn đăng xuất một máy lạ thì làm trên điện thoại, rồi đổi mật khẩu Zalo.
- **Lời mời và gợi ý kết bạn:** Trang **Danh bạ → Lời mời và gợi ý** có lời mời đã nhận (Đồng ý, Từ chối) và những người có thể bạn quen (Kết bạn, hoặc ✕ để ẩn). Ẩn gợi ý chỉ có tác dụng trên máy này.
- **Quản lý bộ nhớ 3 tầng (Storage Manager):** Mở trong **Cài đặt → Lưu trữ** để xem dung lượng dữ liệu gốc, media, cache, dọn dẹp hoặc di chuyển thư mục lưu trữ.
- **Danh bạ của bạn:** Trong trang **Danh bạ → Danh bạ của bạn**, bấm **Nhập từ Google** (chỉ có ở bản phát hành có mã kết nối Google) hoặc **Nhập tệp .vcf / .csv**. Ứng dụng hỏi Zalo từng số một, cách nhau khoảng 20–40 giây và tối đa 100 số mỗi ngày, rồi chia thành **Đã là bạn**, **Có Zalo, chưa kết bạn** và **Chưa dùng Zalo hoặc ẩn tìm kiếm**. Số đã có kết quả không bị hỏi lại; tắt ứng dụng rồi mở lại thì dò tiếp. Khi Zalo từ chối, việc dò tự nghỉ ít nhất 6 giờ. Ứng dụng không tự gửi lời mời kết bạn. Tìm kiếm khớp tên Zalo, tên danh bạ và số điện thoại. Mặc định tên Zalo đứng trước; bật **Cài đặt → Cài đặt chung → Ưu tiên tên danh bạ** để đổi lại, còn tên gợi nhớ bạn tự đặt luôn đứng đầu. Danh bạ nằm trong cơ sở dữ liệu của tài khoản, nên cũng có trong bản sao lưu đã mã hóa.
- **Sao lưu:** Trong **Cài đặt → Sao lưu**, bấm **Thiết lập sao lưu**, chọn nơi lưu rồi đặt mật khẩu (ít nhất 10 ký tự). Bản sao lưu gồm tin nhắn, ghi chú (kèm tệp đính kèm), công việc, nhãn, danh bạ, cài đặt, hội thoại ghim/ẩn/tắt thông báo, mã PIN chat ẩn, trả lời nhanh, quy tắc trả lời tự động, sticker và bảng màu tùy chỉnh của tài khoản đang mở; bật **Kèm ảnh, video, tệp và ghi âm** nếu muốn lưu cả tệp đa phương tiện. Bản sao lưu không chứa phiên đăng nhập, khóa đồng bộ, khóa ứng dụng và những thứ gắn với từng máy (thư mục lưu tệp, micro/camera, máy in, proxy, máy chủ và khóa AI). Quên mật khẩu thì không ai mở lại được.
  - **Chu kỳ sao lưu:** hằng ngày, hằng tuần, hằng tháng (30 ngày) hoặc **Chỉ khi tôi bấm**. Ứng dụng tự sao lưu khi giao diện đang mở, thử lại sau một giờ nếu lỗi, và giữ 5 bản mới nhất của máy này. Nút **Sao lưu ngay** dùng được bất cứ lúc nào.
  - **Google Drive:** bấm **Kết nối Google Drive…**, đăng nhập trên trình duyệt và đánh dấu quyền lưu tệp. Bản sao lưu nằm trong thư mục **1807zalo Backup**. Ứng dụng chỉ thấy các tệp do chính nó tạo. Bản tự biên dịch không có mã Google sẽ không hiện lựa chọn này.
  - **Lưu ảnh, video và tệp lên Drive:** có khi nơi lưu là Google Drive. Tệp được mã hóa trên máy, tên tệp trên Drive là chuỗi ngẫu nhiên. Danh mục tệp và khóa mở tệp nằm trong bản sao lưu có mật khẩu.
    - Mặc định chỉ tự lưu tệp của tin đến hoặc gửi **từ lúc bật**. Chat cá nhân và nhóm trong mục **Ưu tiên** tự lưu; mục **Khác** hỏi một lần. Nếu không chia hai mục, chat cá nhân tự lưu còn nhóm thì hỏi.
    - Đổi riêng từng cuộc trò chuyện trong **Thông tin hội thoại → Lưu tệp lên Drive**. **Luôn lưu** lấy cả các tệp cũ còn tải được từ Zalo.
    - Tệp lớn hơn 100 MB được hỏi trước; đổi ngưỡng và cách xử lý trong Cài đặt.
    - Thẻ tài liệu luôn cho biết tệp đã lên Drive hay chưa. Tệp chưa lưu có nút **Lưu lên Drive** trên thẻ; với ảnh, video và tin thoại, nút hiện khi rê chuột. Nếu chưa bật tính năng, nút này dẫn tới phần thiết lập và tệp được lưu sau khi bật xong.
    - Tài liệu và video bạn đã gửi, mở hoặc lưu về máy được đưa lên từ chính tệp trên máy, nếu tệp chưa bị sửa. Nếu máy chưa có, ứng dụng tải từ Zalo về trước. Nếu vẫn không lưu được, bấm **Mở** hoặc **Lưu về máy** rồi **Thử lại**.
    - **Thông tin hội thoại** cho biết bao nhiêu tệp đang chờ. Bấm **Tải lên ngay** để không phải đợi lịch; tệp lớn vẫn được hỏi trước.
    - Tệp đã lên Drive có dòng **Trên Drive**. Bấm mở, phát hoặc lưu như bình thường: ứng dụng dùng bản trên máy trước, rồi tới Drive, sau cùng là Zalo. Không cần nhập lại mật khẩu. Bấm **Dừng** để hủy tải.
    - Ảnh cũ không còn trên Zalo hiện ô **Ảnh nằm trên Google Drive**; nhấn vào để tải về. Ứng dụng không tự tải các ảnh này khi bạn cuộn qua.
    - Tệp có thể chạy chương trình (như `.exe`, `.bat`) không được mở thẳng; ứng dụng chỉ mở thư mục chứa tệp.
    - **Giữ bản trên máy sau khi đã lên Drive:** 30 ngày (mặc định), 7 ngày, xóa ngay hoặc không xóa, tính từ lần mở gần nhất; mở lại là tính lại từ đầu. **Xóa ngay** nghĩa là khoảng một giờ sau khi mở. Áp dụng cho video, tin thoại và tài liệu mà ứng dụng tải về để mở. Ứng dụng chỉ xóa khi Drive còn đúng tệp đó và đã có bản sao lưu chứa khóa mở tệp. Tệp chưa lên Drive, thư mục tải về và tệp gốc bạn đã gửi không bị đụng tới.
    - Muốn giữ hẳn một tệp trên máy, bấm chuột phải vào tin và chọn **Luôn giữ trên máy**, hoặc **Tải về và luôn giữ trên máy** nếu tệp chỉ còn trên Drive.
    - **Quản lý dung lượng…** cạnh nút **Sao lưu ngay** (hoặc **Cài đặt → Dung lượng → Google Drive**) cho biết kho tệp chiếm bao nhiêu theo loại, cuộc trò chuyện và tháng gửi, và chỗ còn trống trên Drive. Bấm **Xóa…** ở một tháng để lấy lại chỗ. Ứng dụng nói rõ bao nhiêu tệp không còn trên máy, và có nút **Tải về máy trước**. Tệp đã xóa không tự tải lên lại. Ô chọn bên cạnh mỗi cuộc trò chuyện đổi cách lưu của riêng cuộc trò chuyện đó.
    - Khi Drive đầy, ứng dụng ngừng tải lên và báo trong Cài đặt; không tệp đang chờ nào bị xóa.
    - Khi bạn thu hồi tin đã gửi, hoặc tin tự xóa, tệp trên Drive cũng bị xóa nếu không còn tin nào dùng.
    - Máy thứ hai cần khôi phục bản sao lưu trước khi bật, để dùng chung khóa.
  - **Khôi phục:** ở mục **Các bản sao lưu**, bấm **Khôi phục…** cạnh bản cần lấy (hoặc **Khôi phục từ tệp…**), nhập mật khẩu, rồi bấm **Mở lại ngay**. Tin nhắn được gộp với dữ liệu trên máy; ghi chú, công việc, nhãn và cài đặt được thay bằng bản đã chọn. Mã PIN và hội thoại đang ẩn trên máy vẫn giữ nguyên. Dữ liệu trước khi khôi phục được giữ ở `accounts/<uin>/before_restore/` tới lần khôi phục sau hoặc khi xoá dữ liệu cục bộ.
  - **Chuyển sang máy khác:** đăng nhập đúng tài khoản Zalo. Ở lần đăng nhập đầu, ứng dụng hỏi có lấy lại dữ liệu từ Google Drive hoặc tệp `.1807backup` không; khôi phục từ Drive xong, máy mới tự sao lưu hằng ngày với cùng mật khẩu. Nếu đã chọn **Bắt đầu mới**, vào **Cài đặt → Sao lưu**, bấm **Khôi phục dữ liệu cũ…**.
  - Máy mới cần phiên bản bằng hoặc mới hơn máy cũ. Bản sao lưu do phiên bản cũ tạo vẫn khôi phục được, nhưng không có cài đặt và danh bạ.
  - Tin hẹn giờ trong bản sao lưu bị tạm dừng để không gửi trùng; hãy kiểm tra và hẹn lại. Quy tắc trả lời tự động cũng được tắt trên máy mới để hai máy không cùng trả lời.
  - Mật khẩu và quyền truy cập Drive được mã hóa theo máy. Xóa dữ liệu cục bộ sẽ tắt sao lưu và quên kết nối; các bản đã tạo vẫn còn.
- **Đa tài khoản (Multi-Account Switcher):** Quản lý và chuyển đổi tức thì giữa các tài khoản đã đăng nhập với cơ sở dữ liệu SQLite v8 khóa theo UIN (`storage_meta`), snapshot JSON summary-only (`accounts/<uin>_threads.json`) và cài đặt ghim/nhãn riêng biệt.
- **Thu gọn xuống khay hệ thống (Close-to-Tray) & Kênh Beta:** Bật Close-to-Tray trong Cài đặt trên Windows (`#213`) hoặc Linux X11 (`#166`). Trong **Cài đặt → Thông tin**, có thể bật tùy chọn **Nhận bản cập nhật thử nghiệm (Beta / Pre-release)** ngoài kênh ổn định mặc định.
- **Tự động cập nhật:** Khi có bản mới, ứng dụng tải và kiểm tra tệp trong nền; thanh tiêu đề hiện "Đang tải bản mới…". Tải xong, một thẻ nhỏ ở góc dưới bên phải cho bấm **Cập nhật và mở lại** hoặc **Để sau** (bấm "Bản mới đã sẵn sàng" trên thanh tiêu đề để mở lại thẻ). Ứng dụng không bao giờ tự cài khi chưa bấm. Bản portable trên Windows và AppImage trên Linux tự mở lại sau khi cài, nếu thư mục chứa ứng dụng cho phép ghi; các trường hợp khác (macOS, bản cài vào thư mục hệ thống) thẻ hiện **Mở bộ cài** và cần tự mở lại ứng dụng. Tắt ở **Cài đặt → Cập nhật → Tự động cập nhật** để quay về cách hỏi trước khi tải.

### 2.4. Gọi thoại và gọi video 1-1
- Trong cuộc trò chuyện cá nhân, bấm biểu tượng điện thoại hoặc máy quay ở góc phải thanh tiêu đề hội thoại để bắt đầu cuộc gọi.
- Thiết bị thu âm (Mic) và máy ảnh (Camera) có thể chọn trực tiếp trong cửa sổ cuộc gọi hoặc tại mục **Cài đặt -> Cài đặt chung**.
- **Khử tiếng vọng (thử nghiệm):** mặc định tắt, giúp người bên kia không nghe lại tiếng của họ khi bạn dùng loa ngoài. Bật/tắt tại **Cài đặt -> Cài đặt chung -> Âm thanh & Video cuộc gọi**, có hiệu lực ngay trong cuộc gọi.
- **Tự động ghi âm cuộc gọi:** bật tại **Cài đặt -> Cài đặt chung -> Âm thanh & Video cuộc gọi**. Thiết lập áp dụng từ cuộc gọi tiếp theo; tệp bắt đầu từ lúc có người nghe máy. Mỗi cuộc gọi được lưu thành một tệp MP3 (kênh trái: bạn, kênh phải: người bên kia) trong thư mục `media/<tài khoản>/calls` của vị trí lưu trữ; bấm **Mở thư mục ghi âm** để xem. Muốn nghe lại, mở hội thoại và bấm nút phát trên thẻ cuộc gọi. Có thể tua hoặc nghe nhanh 1,5× và 2×. Cuộc gọi không ai nghe máy hoặc ngắn hơn 1 giây không tạo tệp. Bên kia không được thông báo, hãy xin phép trước khi ghi âm.

---

## 3. Giao diện dòng lệnh (TUI)

Khởi chạy:
```bash
./target/release/1807zalo --tui --qr
```

| Phím tắt | Chức năng |
|---|---|
| `↑` / `↓` hoặc `k` / `j` | Di chuyển giữa các cuộc trò chuyện trong danh sách bên trái |
| `Enter` | Gửi tin nhắn đang soạn hoặc chuyển con trỏ vào ô nhập |
| Gõ ký tự bất kỳ | Tự động đưa con trỏ vào ô soạn thảo |
| `Esc` | Rời ô soạn thảo, quay lại danh sách hội thoại |
| `Tab` | Chuyển đổi qua lại giữa danh sách hội thoại và ô nhập |
| `r` | Đồng bộ lại danh bạ và tin nhắn mới |
| `h` | Tải thêm lịch sử tin nhắn của nhóm đang chọn |
| `x` | Đăng xuất và xóa `session.json` |
| `l` | Mở bảng xem log mạng (khi chạy kèm cờ `--dev`) |
| `q` | Thoát ứng dụng |

---

## 4. Tiện ích kiểm thử dòng lệnh (`test_fetch`)

Binary phụ `test_fetch` dùng để kiểm tra nhanh kết nối API trên phiên đã lưu mà không cần mở giao diện:

```bash
# Kiểm tra phiên và in danh sách hội thoại
cargo run --release --bin test_fetch

# Gửi thử tin nhắn cá nhân
cargo run --release --bin test_fetch -- --send <USER_ID> "Nội dung tin nhắn"

# Gửi thử tin nhắn nhóm
cargo run --release --bin test_fetch -- --send-group <GROUP_ID> "Nội dung tin nhắn"
```
