# Cửa sổ nổi cho chi tiết Công việc và Ghi chú

Thiết kế đã duyệt: canvas "Nhập task và ghi chú kiểu Keep / Trello", trang **Popup chi tiết (bản sửa)**
(artboard P-TaskModal, P-TaskNew, P-NoteModal, P-NoteNew, P-Dock, P-Fixes, P-Narrow).
Thay cho ngăn chi tiết bên phải của bản 0.9.0–0.9.1.

## Hành vi

| Trạng thái | Khi nào | Trông thế nào |
| :--- | :--- | :--- |
| Cửa sổ nổi (mặc định) | Mở/tạo công việc hoặc ghi chú, cửa sổ rộng ≥ 800px | Cửa sổ giữa màn hình, không phủ mờ; bảng/danh sách phía sau vẫn bấm được. Kéo để di chuyển, kéo góc để đổi cỡ. Công việc 760px, ghi chú 600px. |
| Ghim thành cột phải | Bấm nút ghim trên thanh tiêu đề, cửa sổ ≥ 1100px | Cột phải như bản cũ; nút ghim sáng; bấm lại thì trở về cửa sổ nổi. |
| Thu nhỏ | Bấm "–" | Thanh nhỏ ở góc dưới phải (tránh thanh điều hướng bên trái): biểu tượng, tên, ⌃ mở lại, ✕ đóng. Mở mục khác thì tự mở lại cửa sổ. |
| Phóng to | Bấm nút phóng to | Phủ kín cửa sổ ứng dụng (lề 16px); bấm lại về cỡ cũ. |
| Màn hẹp | Cửa sổ < 800px | Gần phủ kín (lề 12px) trên nền mờ; bấm nền mờ để đóng; thu nhỏ được, không có ghim/phóng to. |
| Trên trang khác | Chuyển trang khi mục đang mở | Cửa sổ đi theo và nổi trên trang mới: mặc định ở bên phải, rộng 420px, chừa ô soạn tin; đoạn chat hẹp thì nằm trên danh sách hội thoại. Màn hẹp thì thu thành thanh nhỏ. Ở Tin nhắn ghim được thành cột. Ghi chú và công việc mở cùng lúc được, cửa sổ vừa bấm nằm trên. |

Thanh tiêu đề (cao 40px): biểu tượng loại, tên mục (hoặc "Công việc mới" / "Ghi chú không tiêu đề"),
rồi Ghim · Thu nhỏ · Phóng to · Đóng. Esc đóng như nút Đóng (ghi chú tự lưu; công việc còn thay
đổi thì hỏi). Khi đang thu nhỏ, Esc không đóng mục. Trên trang khác, Esc và Ctrl+S chỉ dành cho cửa sổ khi con trỏ
đang ở trong nó.

Lựa chọn ghim/thu nhỏ/phóng to nhớ riêng cho Công việc và Ghi chú trong phiên chạy.

## Checklist triển khai

### A. Lỗi góc đầu trang (P-Fixes)
- [x] A1. `split_button` cấp phát một khối liền, chữ luôn bên trái, mũi tên bên phải, kể cả trong hàng phải-sang-trái.
- [x] A2. Bo 8px ở hai đầu ngoài, vạch ngăn mảnh ở giữa, hover tô đúng nửa đang trỏ.
- [x] A3. Nút không sát mép phải: đầu trang Công việc và Ghi chú chừa lề phải.
- [x] A4. Bỏ ô soạn tại chỗ trên bảng Ghi chú (nguyên nhân chữ "Tự lưu" bị bóp dọc).

### B. Khung cửa sổ dùng chung (`controls::detail_pane`)
- [x] B1. Mặc định là cửa sổ nổi không phủ mờ, căn giữa, kéo di chuyển, kéo góc đổi cỡ, cỡ tối thiểu 380×320.
- [x] B2. Thanh tiêu đề: biểu tượng, tên cắt gọn, Ghim, Thu nhỏ, Phóng to, Đóng (có nhãn trợ năng).
- [x] B3. Ghim → cột phải (SidePanel) khi cửa sổ ≥ 1100px; nút ghim sáng, bấm lại thả ra.
- [x] B4. Thu nhỏ → thanh nhỏ góc dưới phải có ⌃ và ✕.
- [x] B5. Phóng to → phủ kín, bấm lại về cỡ cũ.
- [x] B6. Cửa sổ < 800px → tấm gần phủ kín trên nền mờ, bấm nền để đóng.
- [x] B7. Màu ghi chú tô cả cửa sổ.
- [x] B8. `Pane` báo `closed` (nút ✕ hoặc nền mờ) và `shown` (đang hiện nội dung) cho nơi gọi.
- [x] B9. Mở mục khác khi đang thu nhỏ thì tự mở lại cửa sổ.
- [x] B10. Danh sách/bảng phía sau chỉ bị khóa khi đang ở dạng tấm màn hẹp.

### C. Ghi chú (P-NoteModal, P-NoteNew)
- [x] C1. Mở ghi chú có sẵn: cửa sổ 600px, tên ghi chú trên thanh tiêu đề.
- [x] C2. Thân: tiêu đề + ghim lên đầu bảng, nội dung, checklist, tệp, tin gốc, trạng thái lưu.
- [x] C3. Thanh công cụ chuyển xuống đáy: Nhắc, Nhãn, Checklist, Màu, Ảnh, Tệp, Lưu trữ, ⋮, rồi nút "Đóng" bên phải.
- [x] C4. Dòng "Tạo … · Sửa lần cuối …" ở đáy.
- [x] C5. "Ghi chú mới", Ctrl+N, ô "Ghi nhanh một ý…": mở cửa sổ ghi chú mới (không soạn tại chỗ).
- [x] C6. Nút checklist ở ô Ghi nhanh và menu "Checklist": mở cửa sổ với một dòng checklist, con trỏ ở dòng đó.
- [x] C7. "Ghi chú có ảnh": mở cửa sổ rồi mở hộp chọn ảnh (giữ như cũ).
- [x] C8. Đóng ghi chú mới chưa gõ gì: không tạo ghi chú.
- [x] C9. Esc / ✕ / Đóng: tự lưu rồi đóng.

### D. Công việc (P-TaskModal, P-TaskNew)
- [x] D1. Xem/sửa trong cửa sổ 760px, tên công việc trên thanh tiêu đề.
- [x] D2. Bỏ nút ✕ trùng trong thân (đã có trên thanh tiêu đề); giữ ⋯ và "Mở tin gốc".
- [x] D3. Cửa sổ rộng ≥ 680px: hai cột, cột phải 200px "Thêm vào công việc" (các mục chưa đặt) và "Thao tác" (Mở tin gốc, Đánh dấu đã hủy).
- [x] D4. Hẹp hơn: hàng chip "Thêm" như cũ.
- [x] D5. Tạo mới: cùng cửa sổ, thanh tiêu đề "Công việc mới", nút "Tạo công việc Ctrl+S".
- [x] D6. Đóng khi còn thay đổi: hỏi như cũ.

### E. Hoàn tất
- [x] E1. Invariants, build, clippy sạch.
- [x] E2. CHANGELOG, tăng phiên bản, commit, push main, chờ workflow phát hành.
- Không chạy bộ test và chưa chụp màn hình đối chiếu (theo yêu cầu bỏ test lần này).

## Chưa làm trong lần này
- Nhớ vị trí/cỡ/ghim sau khi tắt ứng dụng (eframe đang tắt tính năng persistence; hiện chỉ nhớ trong phiên).
