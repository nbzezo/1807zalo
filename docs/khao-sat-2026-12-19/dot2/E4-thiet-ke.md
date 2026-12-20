# E4 — Tải tệp đính kèm bền (A2) (nhánh feat/resilient-file-download)

**Vấn đề.** Việc tải tệp dùng client HTTP chung của phiên, vốn giới hạn **35 giây cho cả request**. Tệp lớn trên mạng chậm vì thế luôn hỏng. Người dùng không thấy tiến độ, không hủy được, và tải lỗi giữa chừng thì phải tải lại từ đầu.

**Thiết kế.**
- `Session::download_client()`: dùng chung cookie và proxy của tài khoản, có hạn chót kết nối 10 giây, **không có hạn tổng**.
- Module mới `download.rs`:
  - `pump(stream, file, received, idle, cancel, on_progress)` chép một luồng byte bất kỳ xuống đĩa.
  - Mỗi lần đọc chờ tối đa `IDLE_TIMEOUT` = 30 giây.
  - Hủy (`watch`) dừng ngay, kể cả khi đang chờ khúc dữ liệu tiếp theo.
  - Báo tiến độ sau mỗi 256 KB.
- Ghi vào `<tên>.part`:
  - Tên cuối cùng được giữ chỗ trước bằng `create_unique_file_atomic`, nên tên luôn duy nhất.
  - Chỉ đổi `.part` thành tên thật khi tải xong.
  - Lỗi hoặc hủy thì xóa cả `.part` lẫn tên đã giữ chỗ.
- Tải tiếp bằng `Range`:
  - Chỉ khi máy chủ báo `Accept-Ranges: bytes`, lỗi thuộc loại tạm thời (đứng quá lâu hoặc đứt luồng), và câu trả lời là `206` với `Content-Range` bắt đầu đúng ở byte đã có.
  - Trả `200` gửi lại cả tệp thì bị từ chối, để tệp không bị hỏng.
  - Tối đa 3 lần tải tiếp.
- Giao diện:
  - Thêm sự kiện `DownloadStarted`, `DownloadProgress` và `DownloadFinished`.
  - Mỗi lượt tải hiện một dòng thông báo "Đang tải …" có nút **Hủy**, nút này gửi `WorkerCmd::CancelDownload { id }`.
  - Thông báo kết quả cuối vẫn là `FileDownloaded` như cũ.

**Kiểm thử** (`tests/download_regressions.rs`, luồng trong bộ nhớ, đồng hồ dừng):
- Tải chậm 80 giây vẫn xong.
- Đứng 30 giây thì báo lỗi rõ ràng và không để lại tệp.
- Hủy dừng ngay và xóa `.part`.
- Đứt luồng thì tải tiếp, ghi nối đúng phần còn lại.
- Luật cho phép hoặc từ chối `Range`.
- Quét mã worker và client.

**Ngoài phạm vi.** `SaveMedia` (lưu ảnh/video) vẫn đi đường cũ.

## Bản 2 sau phản biện

Codex đánh trượt bản 1. Bản 2 sửa các mục S:
- **Tệp (#1, #5):** `download::reserve` tạo cả tên cuối lẫn `.part` bằng `create_new`. Trùng `.part` thì bỏ chỗ giữ tên và thử tên kế tiếp, không bao giờ mở hay xóa tệp có sẵn. Guard `TransferFiles` chỉ xóa đúng hai tệp lượt tải tạo ra, và nằm trong future nên tác vụ bị hủy (abort/drop) vẫn dọn. Mục trong bảng hủy (`Registry`/`Registration`) và thông báo `DownloadFinished` cũng gỡ bằng guard khi drop.
- **Tài khoản (#2):** hai chỗ gửi `DownloadFile` mang `origin` (AccountStamp). Worker ghi thế hệ poll lúc nhận lệnh; dưới khóa phiên, `session_still_owns` kiểm tài khoản, việc đang chuyển và thế hệ (đăng nhập lại cùng UIN cũng bị chặn) trước khi lấy client. Sự kiện tải mang `origin`, giao diện bỏ sự kiện không thuộc tài khoản đang hiện. `replace_poll_generation` (chuyển tài khoản, đăng xuất, hết hạn) và `RequestQr` (thêm tài khoản) hủy mọi lượt tải đang chạy.
- **Chờ header (#3):** cả request đầu lẫn request tải tiếp đều chờ header tối đa 30 giây và hủy được ngay. Chờ khóa phiên cũng hủy được. Kiểm hủy trước mỗi lần thử lại và ngay trước khi đổi tên `.part`.
- **Tải tiếp (#4):** chỉ tải tiếp khi lần đầu có `Accept-Ranges: bytes` và ETag mạnh. Request gửi `Range` + `If-Range`. Câu trả lời phải là `206`, cùng ETag, `Content-Range` đầy đủ bắt đầu đúng byte đã có và chạy tới hết cùng tổng, `Content-Length` khớp. Tệp chỉ được công bố khi đủ độ dài đã báo (`Incomplete` nếu thiếu).
- **Lỗi đĩa (#6):** lỗi ghi hoặc flush là lỗi cuối, không tải tiếp. Số byte đã nhận chỉ tăng sau khi ghi xong nên không cần đọc metadata.
- **URL (#7):** lỗi reqwest bỏ URL (`without_url()`); `DownloadError` tự viết `Debug` chỉ in loại lỗi; lỗi tạo client không in chi tiết.
- **Giao diện (#8, #10):** thông báo tiến độ nằm trong `ScrollArea` cao tối đa 132 px, mỗi dòng có id riêng theo lượt tải, tên tệp dài bị rút gọn còn 48 ký tự. Bỏ `request_repaint` thừa (GuiTx đã tự gọi). Sửa hai lỗi clippy (`&pal`, hàm nằm sau module test: `progress_text` chuyển sang `download.rs`).
- **Kiểm thử:** `tests/download_regressions.rs` chạy bộ điều phối thật (`download::download`/`transfer`) với máy chủ giả trong bộ nhớ, đồng hồ dừng: header treo, hủy khi chờ header/đọc/thử lại/trước khi công bố, abort tác vụ, trùng `.part`, range lỗi/ngắn/khác tổng, ETag thiếu/yếu/đổi, thân ngắn, lỗi đĩa, hết lượt thử lại, kiểm tài khoản và thế hệ, bảng hủy, `Debug` không lộ chuỗi.
