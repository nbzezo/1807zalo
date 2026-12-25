# 51 — Xác nhận "đã xem" gửi đi (`seenv2`)

Nguồn: mã `zca-js` 2.4.0 (`dist/apis/sendSeenEvent.js`), đọc ngày 2026-12-25.
Chưa đối chiếu với gói tin thật của Zalo PC.

- Chat riêng: `POST {chat}/api/message/seenv2`, tham số `{msgInfos}`. Nhóm: `POST {group}/api/group/seenv2`,
  tham số `{msgInfos, imei}`. `msgInfos` là **chuỗi JSON**.
- `msgInfos` = `{data: [...], senderId: <uid người kia>}` (chat riêng) hoặc `{data: [...], grid: <mã nhóm>}`.
- Mỗi mục trong `data`: `cmi` = `cliMsgId` của tin, `gmi` = `msgId`, `si` = uid người gửi,
  `di` = `"0"` khi gửi cho mình, hoặc mã nhóm, `mt` = `msgType` (chuỗi, ví dụ `webchat`),
  `st`/`at`/`cmd`/`ts` = `0`.
- Tin được báo là tin **nhận được**, không phải tin mình gửi.
- Máy chủ trả mốc đã đọc theo hội thoại trong `clearUnreads[]` (`idTo`, `lastMsgId`, `isGroup`), nên chỉ gửi
  tin nhận mới nhất. Đây là suy luận từ dạng dữ liệu, chưa đo.
- Trước đây ứng dụng gửi `cmi` bằng `gmi` và thiếu các trường còn lại.
