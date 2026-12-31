# 51 — Xác nhận "đã xem" gửi đi (`seenv2`)

Nguồn:
- mã `zca-js` 2.4.0 (`dist/apis/sendSeenEvent.js`, `removeUnreadMark.js`), đọc ngày 2026-12-25;
- phần mô tả PR 72 và 75 của `linhsayshii/olazpc-rust` (chỉ đọc bản tóm tắt qua tìm kiếm, chưa đọc mã).

Chưa đối chiếu với gói tin thật của Zalo PC.

- Chat riêng: `POST {chat}/api/message/seenv2`. Nhóm: `POST {group}/api/group/seenv2`. Tham số
  `{msgInfos, imei}`; `msgInfos` là **chuỗi JSON**. `zca-js` bỏ `imei` ở chat riêng, `olazpc-rust` thì gửi.
- `msgInfos` = `{data: [...], senderId: <uid người kia>}` (chat riêng) hoặc `{data: [...], grid: <mã nhóm>}`.
- Mỗi mục trong `data`: `cmi` = `cliMsgId` của tin, `gmi` = `msgId`, `si` = uid người gửi,
  `di` = `"0"` khi gửi cho mình, hoặc mã nhóm, `mt` = `msgType` (chuỗi, ví dụ `webchat`),
  `st`/`at`/`cmd`/`ts` = giá trị của tin, `-1` khi không có. `zca-js` gửi `0` cho cả bốn.
- Tin được báo là tin **nhận được**. Mỗi tin một mục, tối đa 50 mục một lần (giới hạn của `zca-js`).
- Bản 0.28.2 (theo `zca-js`: chỉ tin mới nhất, bốn trường bằng `0`, không `imei` ở chat riêng) **không** xóa
  dấu chưa đọc trên điện thoại, theo người dùng báo ngày 2026-12-25.
- Bỏ dấu chưa đọc đặt tay: `/api/conv/removeUnreadMark` cần thêm `convsUserData` / `convsGroupData` =
  `[{id, ts}]`.
- Chiều nhận, khi tài khoản đọc ở máy khác: gói tin mang `clearUnreads` = `[{idTo, lastMsgId, isGroup}]`
  (hình dạng theo mã Zalo PC, xem `read_points` trong `src/unread.rs`). Với nhóm còn có `cmd 522`,
  `groupSeens` = `[{groupId, msgId, seenUids}]`; `seenUids` có uid của chính mình khi mình đọc ở máy khác
  (`zca-js` 2.4.0, `dist/models/SeenMessage.js`). `cmd 502` `seens` = `[{idTo, msgId, realMsgId}]` không nói
  ai đọc nên không dùng. Chưa đối chiếu với gói tin thật; `sync_debug.log` ghi `read elsewhere, N conversations`.
- `sync_debug.log` có dòng `seen: accepted …` hoặc `seen: failed …`, không kèm mã người dùng.
- Gửi lỗi thì thử lại sau 3, 15, 60, 300 và 900 giây; máy chủ trả mã lỗi thì chỉ thử 3 lần (`deliver` trong
  `src/seen_receipt.rs`). Hết lượt thì gửi lại khi người dùng mở lại hội thoại.
- Đọc dấu chưa đọc đặt tay: `GET {conversation}/api/conv/getUnreadMark` (lệnh 12011 của Zalo PC), trả về
  `convsGroup` và `convsUser` = `[{id, …}]`. Thiếu một trong hai danh sách thì bỏ cả câu trả lời. Hỏi sau khi
  đăng nhập và sau mỗi lần làm mới danh sách. Chưa đối chiếu với gói tin thật.
