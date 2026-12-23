# 50 — Tín hiệu "đang soạn tin" nhận về

Nguồn: mã `zca-js` 2.4.0 (`dist/apis/listen.js`, `dist/models/Typing.js`), đọc ngày 2026-12-23.
Chưa đối chiếu với gói tin thật.

- WebSocket `cmd 602`, `subCmd 0`: phần `data` sau giải mã có mảng `actions[]`, không phải `controls[]`.
- Mỗi mục có `act_type: "typing"`; `act` là `"typing"` (chat riêng) hoặc `"gtyping"` (nhóm).
- `data` của mục là **chuỗi JSON thiếu cặp ngoặc nhọn ngoài cùng**, phải thêm `{` `}` trước khi đọc.
- Chat riêng: mã hội thoại là `uid`. Nhóm: mã hội thoại là `gid`, người gõ là `uid`.
- Theo ghi chú của `zca-js` (26/02/2025), nhóm chỉ có hai người thì Zalo không gửi tín hiệu này.
