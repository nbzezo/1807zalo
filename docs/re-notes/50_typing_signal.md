# 50 — Tín hiệu "đang soạn tin" nhận về

Nguồn: mã `zca-js` 2.4.0 (`dist/apis/listen.js`, `dist/models/Typing.js`), đọc ngày 2026-12-23.
Chưa đối chiếu với gói tin thật.

- WebSocket `cmd 602`, `subCmd 0`: phần `data` sau giải mã có mảng `actions[]`, không phải `controls[]`.
- Mỗi mục có `act_type: "typing"`; `act` là `"typing"` (chat riêng) hoặc `"gtyping"` (nhóm).
- `data` của mục là **chuỗi JSON thiếu cặp ngoặc nhọn ngoài cùng**, phải thêm `{` `}` trước khi đọc.
- Chat riêng: mã hội thoại là `uid`. Nhóm: mã hội thoại là `gid`, người gõ là `uid`.
- Theo ghi chú của `zca-js` (26/02/2025), nhóm chỉ có hai người thì Zalo không gửi tín hiệu này.
- Vỏ gói tin có `encrypt` từ 0 đến 3. Với `encrypt = 0`, `data` vẫn là **chuỗi JSON**, phải đọc như
  ba kiểu còn lại (`decodeEventData` trong `dist/utils.js`; gói đăng nhập `cmd 1` cũng vậy). Đọc ngày
  2026-12-24. Chưa biết Zalo dùng kiểu nào cho `cmd 602`.
- Mỗi khi dạng gói `cmd 602` thay đổi, `sync_debug.log` có dòng `WS 602: data=… actions=… typing=…`,
  không kèm mã người dùng. `typing=0` nghĩa là gói đã tới nhưng ứng dụng không đọc được.
