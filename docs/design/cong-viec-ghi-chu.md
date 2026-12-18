# Thiết kế trang Công việc và Ghi chú

Bản mô tả đầy đủ thiết kế đã duyệt ngày 18/12/2026 (canvas "Nhập task và ghi chú kiểu Keep / Trello"), viết lại thành chữ để đối chiếu với mã. Mỗi mục có mã số (CV-…, GC-…, CH-…) và một ô trạng thái:

- `[x]` mã đã đúng thiết kế
- `[~]` mới đúng một phần (ghi rõ phần thiếu)
- `[ ]` chưa làm

Trạng thái ghi theo mã sau đợt sửa ngày 18/12/2026 (chưa commit, trên nền `1837566` / v0.9.0). Bản đối chiếu trước đợt sửa: 16 đúng, 30 một phần, 19 chưa làm.

## 0. Quy ước chung

| Thứ | Giá trị |
| :-- | :-- |
| Màu nhấn | `#0068FF` (người dùng có thể đổi trong Cài đặt; mã luôn lấy từ bảng màu) |
| Chữ | `#1D1D1F` chính, `#4B5160` phụ, `#646B78` mờ |
| Viền | `#D9DDE4`; nền `#ECEEF2` trang, `#F7F8FA` phụ, `#FFFFFF` thẻ; nền nhóm nút `#E8EAEE` |
| Nguy hiểm | `#C31818` |
| Chữ | Be Vietnam Pro 13,5/19 |
| Bo góc | 6 nút biểu tượng, 8 nút / ô nhập / huy hiệu, 11 chip, 12 thẻ / popup / hộp thoại |
| Bóng popup | `0 8px 24px rgba(15,23,42,.14)` |
| Màu ghi chú | đỏ `#FDECEC`, cam `#FEF1E8`, vàng `#FCF6E1`, lá `#E9F8EF`, dương `#EBF2FE`, tím `#F6EEFE` |

- [x] **CH-01** Mọi màu và cỡ chữ lấy từ bảng màu và `TextRole` (luật R13, R14).
- [x] **CH-02** Ngăn chi tiết (công việc, ghi chú) nằm bên phải, gắn cạnh danh sách khi cửa sổ đủ rộng; cửa sổ hẹp thì phủ lên danh sách trên nền mờ.
- [~] **CH-03** Ngăn chi tiết rộng đúng bề rộng, nội dung không tràn qua lề phải 16px. *Đã dựng lại ngăn theo bề rộng ngăn; chưa chụp màn hình để đối chiếu lại lề 16px.*
- [x] **CH-04** Nút biểu tượng 30×30, có tên cho trình đọc màn hình (tooltip).

## 1. Công việc — danh sách (cột trái)

Mockup: "Thành phần · Cột danh sách + thêm nhanh", "Công việc · Danh sách + ngăn chi tiết".

- [x] **CV-01** Đầu trang: "Công việc" + số mục; bên phải: Danh sách | Lịch, nút tạo.
- [x] **CV-02** Nút tạo là nút tách đôi **"Tạo ▾"**: bấm phần chữ tạo công việc ngay; bấm mũi tên mở menu *Công việc (Ctrl+N) / Lịch hẹn / Tải lại danh sách* (popup 1).
- [x] **CV-03** Ô tìm "Tìm tiêu đề, mô tả, checklist" và **một nút Bộ lọc** cạnh ô tìm; số bộ lọc đang bật hiện trên nút.
- [x] **CV-04** Popover bộ lọc (popup 9): nhóm Trạng thái (Chưa xong, Chưa làm, Đang làm, Chờ xử lý, Đã xong), Ưu tiên, Nhãn, Hội thoại; áp dụng ngay; chân popover "Bỏ lọc" và "N bộ lọc · M công việc".
- [x] **CV-05** Chip xem nhanh "Tất cả · Hôm nay · Sắp tới · Quá hạn" kèm số đếm.
- [x] **CV-06** Dòng công việc gọn (không viền thẻ): ô tích, tiêu đề, một dòng phụ "giờ · tiến độ · số tệp" (ví dụ "17:00 · 2/5 · 2 tệp", lịch hẹn "09:30 – 10:30 · Phòng họp 3").
- [x] **CV-07** Nhóm theo hạn (Quá hạn, Hôm nay, Ngày mai, Sắp tới, Chưa có hạn) kèm số đếm.
- [x] **CV-08** Dòng **"Thêm công việc"** ở cuối mỗi nhóm; bấm vào mở ô thêm nhanh ngay trong nhóm, **điền sẵn ngày của nhóm**.
- [x] **CV-09** Ô thêm nhanh hiểu "mai 9h #nhãn !cao" và hiện chip "Mai, 09:00 · Khách hàng · Ưu tiên cao" trước khi lưu.
- [x] **CV-10** Enter: thêm và **giữ ô mở** cho việc tiếp theo; Shift+Enter hoặc nút "Mở chi tiết": tạo rồi mở ngăn chi tiết; nút ✕ "Hủy thêm nhanh".
- [x] **CV-11** Thêm nhanh dùng được cả khi ngăn chi tiết đang mở.
- [x] **CV-12** Lịch tháng và cửa sổ hẹp 480px giữ thiết kế đã chốt trước đó.

## 2. Công việc — ngăn chi tiết

Mockup: "Thành phần · Ngăn chi tiết công việc", "Công việc · Ngăn chi tiết khi là Lịch hẹn".

- [x] **CV-20** Đầu ngăn: nút chọn **Công việc | Lịch hẹn** ở đầu; dòng phụ "trong nhóm *Hôm nay* · tạo từ tin nhắn 16/12" (công việc mới: "… mới · chưa lưu"); bên phải: *Mở tin gốc* (khi có), **⋯**, *Đóng ngăn chi tiết*.
- [x] **CV-21** Menu **⋯** (popup 4): Mở tin gốc, Gỡ liên kết tin gốc, Tệp trong hội thoại…, Đánh dấu đã hủy.
- [x] **CV-22** Ô tích "Hoàn thành công việc" + tiêu đề không viền.
- [x] **CV-23** Hàng thuộc tính dạng **ô có nhãn nhỏ phía trên, giá trị bên dưới** (bo 8, nền `#E8EAEE`): Nhãn (chip màu), Hạn ("Hôm nay 17:00 · còn 2 giờ"), Trạng thái, Ưu tiên, Nhắc ("15 phút trước"), Liên quan (vòng tròn tên viết tắt).
- [x] **CV-24** Hàng **"Thêm"** gồm chip viền đứt cho thuộc tính chưa đặt: + Ngày bắt đầu, + Lặp lại, + Địa điểm, + Checklist, + Tệp (lịch hẹn: + Nhãn, + Ưu tiên, + Lặp lại, + Checklist, + Tệp). Thuộc tính chỉ hiện khi đã đặt.
- [x] **CV-25** Huy hiệu **Hạn / Bắt đầu** mở popover ngày (popup 5): chip Hôm nay, Ngày mai, Thứ 2 tới, Bỏ hạn; lưới tháng; ô Giờ; gõ được "mai 9h", "20/12 17:00". **Bỏ hai ô gõ DD/MM/YYYY HH:MM.**
- [x] **CV-26** Popover **Nhắc & lặp** (popup 6): Lặp lại (Một lần, Hằng ngày, Hằng tuần, Hằng tháng), Nhắc trước hạn (Không nhắc, 5, 15, 30 phút, 1 giờ, hoặc số phút), hai dòng chú thích.
- [x] **CV-27** Popover **Trạng thái** (popup 2) và **Ưu tiên** (popup 3); kỳ lặp không chọn được Hoàn thành / Đã hủy.
- [x] **CV-28** Popover **Nhãn** (popup 7): danh sách có ô tích; gõ tên chưa có thì hiện "Tạo nhãn “…”"; dòng cuối "Quản lý phân loại…".
- [x] **CV-29** Popover **Liên quan** (popup 8): ô tìm; "Đã chọn · N"; "Gần đây"; mỗi dòng có vòng tên viết tắt, tên và loại (Cá nhân / Nhóm); tối đa 48 kết quả.
- [x] **CV-30** **Mô tả**: chữ không khung, placeholder "Thêm ghi chú cho công việc".
- [x] **CV-31** **Checklist** "2/5" + thanh tiến độ + nút **"Ẩn mục đã xong"**; dòng cuối "Thêm mục · Enter thêm dòng tiếp" (Enter ở một mục tạo mục mới bên dưới).
- [~] **CV-32** **Tệp đính kèm · N** dạng lưới ô: biểu tượng loại (DOC, XLS, ảnh thu nhỏ), tên, dung lượng; ô cuối "Thêm hoặc kéo thả tệp". *Đã là lưới ô với loại tệp, tên, ô "Thêm hoặc kéo thả tệp"; **chưa hiện dung lượng** vì tệp đính kèm chưa lưu kích thước.*
- [x] **CV-33** **Tin gốc**: vòng tên người gửi, "Tên · Hội thoại · giờ", trích dẫn; bấm để mở.
- [x] **CV-34** Chân ngăn: "Có thay đổi chưa lưu" bên trái; Hủy và **Lưu** bên phải.
- [x] **CV-35** Nút Lưu ghi kèm phím tắt "Ctrl+S" ngay trên nút; lịch hẹn mới: nút "Tạo lịch hẹn", dòng phụ "Ctrl+S để lưu · Esc để đóng".
- [x] **CV-36** Lịch hẹn: thời gian là **một cặp** "T6, 19/12 · 09:30 → 10:30 · 1 giờ" (bắt buộc); Địa điểm là thuộc tính; Ưu tiên chuyển xuống hàng "Thêm".

## 3. Công việc — popup và hộp thoại

- [x] **CV-40** Đóng ngăn khi còn thay đổi chưa lưu: hộp thoại giữa màn "Bỏ thay đổi chưa lưu?", nêu tên công việc; nút Bỏ thay đổi (đỏ), Tiếp tục sửa, Lưu (popup 10).
- [x] **CV-41** Lần lưu trước chưa có kết quả: hộp "Lần lưu trước chưa có kết quả" với Đóng và Thử lưu lại (popup 10).
- [x] **CV-42** Thông báo góc dưới phải (popup 11): lỗi giữ đến khi đóng, có "Thử lại"; thông tin tự tắt sau 4 giây; sau thêm nhanh: "Đã tạo “…”" kèm **Hoàn tác**.

## 4. Ghi chú — bảng

Mockup: "Ghi chú · Bảng + ngăn soạn", "Ghi chú — soạn tại chỗ kiểu Keep", "Ghi chú · Thùng rác".

- [x] **GC-01** Đầu trang: "Ghi chú" + số ghi chú; kiểu xem Lưới | Danh sách (nhóm nút); nút tách đôi **"Ghi chú mới ▾"** (popup 1: Ghi chú Ctrl+N, Checklist, Ghi chú có ảnh; phần chữ đặt con trỏ vào ô Ghi nhanh).
- [x] **GC-02** Tất cả | Lưu trữ | Thùng rác.
- [x] **GC-03** Hàng lọc nhãn dạng chip: **Mọi nhãn**, rồi từng nhãn có chấm màu; nút "Quản lý phân loại".
- [x] **GC-04** Ô **Ghi nhanh một ý…** kèm nút Ghi chú dạng checklist, Ghi chú có ảnh.
- [~] **GC-05** Bấm ô Ghi nhanh: **ô mở rộng ngay trên bảng** (tiêu đề, nội dung, checklist "Mục mới · Enter để thêm dòng", chip nhắc / nhãn, thanh biểu tượng, "Tự lưu", Đóng). Esc hoặc bấm ra ngoài: lưu và thu về thẻ; ghi chú trống thì bỏ. Mở ghi chú có sẵn vẫn dùng ngăn soạn bên phải. *Ô mở rộng tại chỗ có tiêu đề, nội dung/checklist, nhãn, màu, "Tự lưu", Đóng; Esc / bấm ra ngoài lưu, trống thì bỏ. **Chưa có chip nhắc lịch và nút ảnh trong ô** (đặt nhắc và thêm ảnh trong ngăn soạn).*
- [x] **GC-06** Thẻ ghi chú: nền màu ghi chú, tiêu đề, nội dung, checklist ("☐ 2 · ☑ 1"), giờ nhắc, nhãn, giờ sửa; ghim ở góc; nhóm "Đã ghim" / "Ghi chú khác" kèm số; bố cục cột kiểu Keep.
- [x] **GC-07** Thẻ có nguồn tin nhắn hiện "Từ tin nhắn của …".
- [x] **GC-08** Thùng rác: dòng giải thích ở đầu ("Ghi chú ở đây không hiện trên bảng và không nhắc lịch…"); ô "Tìm trong thùng rác"; mỗi thẻ có "Xóa dd/mm", nút **Khôi phục** và **Xóa vĩnh viễn…** ngay trên thẻ; trạng thái trống "Thùng rác trống / Ghi chú đã xóa sẽ nằm ở đây."
- [x] **GC-09** Lưu trữ dùng cùng bố cục, nút "Bỏ lưu trữ" thay Khôi phục, không có Xóa vĩnh viễn.

## 5. Ghi chú — ngăn soạn

Mockup: "Thành phần · Ngăn soạn ghi chú".

- [x] **GC-20** Ngăn rộng ~420px, nền theo màu ghi chú.
- [x] **GC-21** Thanh biểu tượng theo thứ tự: Nhắc lịch, Nhãn, Thêm checklist, Màu nền, Thêm ảnh, Đính kèm tệp, Lưu trữ, ⋮ Thêm thao tác, Đóng ngăn soạn.
- [x] **GC-22** Dòng trạng thái "Đã lưu lúc 14:32 · tự lưu khi bạn gõ"; lỗi: "Chưa lưu được".
- [x] **GC-23** Tiêu đề không viền + nút Ghim / Bỏ ghim bên phải.
- [x] **GC-24** Chip nhắc "Hôm nay 16:30 · Một lần" (✕ Hủy lịch nhắc) và chip nhãn (✕ Gỡ nhãn).
- [x] **GC-25** Nội dung không viền; checklist có ô tích, gạch ngang mục xong.
- [x] **GC-26** Checklist "Mục mới" ở cuối; Enter ở một mục tạo mục mới bên dưới.
- [~] **GC-27** Tệp đính kèm · N dạng lưới (ảnh thu nhỏ bấm để xem lớn; tệp: loại, tên, "248 KB · Mở tệp"). *Đã là lưới ô, ảnh bấm để xem lớn; **chưa hiện dung lượng tệp** (chưa lưu kích thước).*
- [x] **GC-28** Tin gốc: vòng tên, "Tên · Hội thoại", trích dẫn, "Mở trong hội thoại ↗".
- [x] **GC-29** Chân: "Tạo 12/12/2026 · Sửa lần cuối 14:32 · Esc để đóng".
- [x] **GC-30** Menu ⋮ (popup 2): Tạo công việc từ ghi chú, Tệp trong hội thoại…, Gỡ nguồn tin nhắn, Bỏ thay đổi…, Chuyển vào thùng rác.
- [x] **GC-31** Popover Nhắc lịch (popup 3): "Nhắc lúc" với chip Sau 15 phút, Sau 30 phút, Hôm nay 18:30, Mai 08:00; ô gõ "+30m, 18:30, 25/12 09:00 · Giờ địa phương"; Lặp lại; chú thích; Hủy lịch, Hủy, Áp dụng.

## 6. Ghi chú — hộp thoại

- [x] **GC-40** Xóa vĩnh viễn (popup 4): "Xóa vĩnh viễn ghi chú này?", nêu tên và số tệp; Hủy, Xóa vĩnh viễn (đỏ).
- [x] **GC-41** Bỏ thay đổi (popup 5): "Bỏ mọi thay đổi chưa lưu?", "Ghi chú quay về bản đã lưu lúc …"; Tiếp tục sửa, Bỏ thay đổi.
- [x] **GC-42** Tự lưu thất bại (popup 6): thông báo góc "Chưa lưu được ghi chú. Nội dung vẫn giữ trong ngăn soạn." kèm Thử lưu lại.
- [~] **GC-43** Xem ảnh lớn (popup 7): phủ tối, tên tệp, "1 / 2 · 420 KB", ←/→ chuyển ảnh, Esc đóng. *←/→ chuyển giữa các ảnh của ghi chú, hiện "1 / 2"; **chưa hiện dung lượng**.*

## 7. Hộp thoại dùng chung

- [~] **HC-01** Tệp trong hội thoại (hộp 12): **một hộp hai cột**, hội thoại bên trái, tệp bên phải (loại, tên, "248 KB · Việt · 16/12 14:15"); "Tìm tiếp phần cũ hơn"; chú thích lịch sử trên máy; chân "Đã chọn 1 tệp", Hủy, Đính kèm. *Hộp hai cột, chọn rồi Đính kèm (bấm đúp để đính ngay); dòng tệp ghi "Người gửi · 16/12 14:15", **chưa có dung lượng**.*
- [x] **HC-02** Cửa sổ nhắc lịch hệ điều hành (hộp 13): "Bạn có công việc / ghi chú đến hạn", tiêu đề, dòng hạn "Hạn 17:00 hôm nay · còn 15 phút"; nút Mở công việc / Mở ghi chú, Đóng, và hàng **Để sau: 10 phút · 30 phút · 1 giờ · Sáng mai** (09:00 hôm sau). *Hoãn nhắc lại khi ứng dụng còn chạy (không ghi vào cơ sở dữ liệu).*
- [x] **HC-03** Quản lý phân loại (hộp 14): dòng có tay kéo ⋮⋮, chấm màu, tên, **số mục**; **sửa ngay trên dòng** (ô tên + dải màu + Hủy / Lưu); cuối "Thêm phân loại"; nút Xong.
- [x] **HC-04** Xóa phân loại (hộp 15): "Xóa phân loại “…”?", nêu số mục bị gỡ; Hủy, Xóa phân loại (đỏ).

## 8. Tổng kết đối chiếu (sau đợt sửa 18/12/2026)

Đếm theo mã số ở trên: **59 đúng, 6 một phần, 0 chưa làm** trên 65 mục.

Phần còn thiếu:

- Dung lượng tệp ("248 KB") ở lưới tệp, hộp chọn tệp hội thoại và trình xem ảnh: tệp đính kèm hiện chưa lưu kích thước. Muốn hiện thì phải thêm trường kích thước vào dữ liệu tệp đính kèm (đổi lược đồ), nên để thành một việc riêng.
- Ô Ghi nhanh tại chỗ chưa có chip nhắc lịch và nút ảnh; hai việc này làm trong ngăn soạn.
- CH-03 cần chụp lại màn hình ngăn chi tiết để xác nhận lề phải.
