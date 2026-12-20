# Khảo sát kiến trúc 1807zalo v0.13.0 (19/12/2026)

Báo cáo này tổng hợp hai lượt khảo sát độc lập trên cùng mã nguồn (commit `eeb6e26`): một của Claude, một của Codex (`gpt-6.3-astra`), sau đó là một vòng phản biện chéo. Cả hai chỉ đọc mã, không build, không chạy test, không gọi mạng và không mở dữ liệu phiên hay cơ sở dữ liệu thật. Vì vậy mọi nhận định về hiệu năng là suy ra từ mã, chưa có số đo.

Bản gốc của Codex nằm cùng thư mục: [vòng 1 – khảo sát](codex-vong-1-khao-sat.md) và [vòng 2 – phản biện](codex-vong-2-phan-bien.md).

## 1. Kết luận chính

Nền tảng kỹ thuật của dự án tốt hơn mức trung bình: phân trang lịch sử theo khóa, FTS5 bỏ dấu, ảo hóa danh sách tin, mô hình tin gửi đi có trạng thái "chưa rõ", giới hạn tài nguyên media, cô lập dữ liệu theo tài khoản. Vấn đề là các cơ chế tốt này chưa được áp dụng đều. Ba nhóm rủi ro nổi lên:

1. **Sai tài khoản và mất dữ liệu trong các thao tác bất đồng bộ.** Lệnh gửi tin, gửi album, hẹn giờ không mang theo tài khoản và thế hệ phiên; chuyển tài khoản đúng lúc có thể gửi bằng phiên khác. Một số luồng (sửa tin, xóa hội thoại, nhắc hẹn, cầu Telegram) bỏ qua kết quả lỗi.
2. **Kết nối chưa đáng tin ở các ca biên.** Proxy theo tài khoản chỉ áp cho HTTP, không áp cho WebSocket; tải tệp bị cắt sau 35 giây; socket treo không được phát hiện; người dùng gần như không thấy khi mất mạng.
3. **Chi phí tăng theo lượng dữ liệu đã nạp.** Mỗi tin mới làm ghi lại toàn bộ tin đang giữ trong RAM của hội thoại đó; cơ sở dữ liệu được mở lại ở khoảng 116 chỗ, một số ngay trên luồng giao diện.

Việc tách các tệp lớn (5 hàm dài 2.000 đến 10.000 dòng) là cần nhưng không nên làm trước. Cả hai bên thống nhất: sửa các lỗi đúng/sai có kiểm thử hồi quy trước, rồi mới tái cấu trúc.

## 2. Những gì đang làm tốt (nên giữ)

| Khu vực | Điểm tốt |
|---|---|
| Lưu trữ | Phân trang `(ts, rowid)` dùng đúng chỉ mục; WAL + `synchronous=NORMAL` + `busy_timeout`; FTS5 bỏ dấu tiếng Việt; từ chối mở DB có phiên bản mới hơn ứng dụng; ghi JSON kiểu tạm–fsync–đổi tên |
| Kết nối | Một cookie jar dùng chung; client tải riêng có danh sách host tin cậy; đổi host dự phòng không thử lại lỗi nghiệp vụ; backoff 1–30 giây; hàng đợi trước xác thực có giới hạn |
| Gửi tin | Echo `out_<client_id>`, đối chiếu theo ID máy khách hoặc máy chủ, tách `Failed` và `DeliveryUnknown` để không tự gửi lại khi chưa rõ |
| Giao diện | Danh sách tin ảo hóa với bộ nhớ đệm chiều cao theo chữ ký dòng; vẽ lại theo sự kiện, không có timer thăm dò; giải mã ảnh ở luồng nền; `ui_perf.rs` đo từng giai đoạn |
| Bảo mật | API cục bộ chỉ nghe `127.0.0.1`, bắt buộc token, so sánh thời gian hằng; phiên được mã hóa bằng DPAPI; khóa đồng bộ được xóa khỏi bộ nhớ |
| Quy trình | 14 quy tắc bất biến tự động, 111 tệp kiểm thử tích hợp, kịch bản phát hành có kiểm tra phiên bản |

## 3. Phát hiện chi tiết

Quy ước công sức: **S** khoảng nửa ngày đến 2 ngày, **M** 3–7 ngày, **L** từ 2 tuần. Cột "Nguồn" cho biết bên nào phát hiện; mọi mục dưới đây đã được bên còn lại mở mã kiểm tra, trừ khi ghi "giả thuyết".

### 3.1. Kiến trúc tổng thể

| # | Vấn đề | Bằng chứng | Tác động | Đề xuất | Công sức | Nguồn |
|---|---|---|---|---|---|---|
| K1 | Lệnh có tác dụng phụ không mang tài khoản và thế hệ phiên (epoch). Task lấy phiên hiện hành sau khi được tạo; kết quả gửi được áp theo ID hội thoại trên trạng thái giao diện hiện tại. | `src/gui/worker.rs:6202-6216`, `7715-7728` (album lấy lại phiên cho từng tệp), `2526-2549` (hẹn giờ); `src/gui.rs:6813-6831` | Chuyển tài khoản đúng lúc có thể gửi phần còn lại của album hoặc tin hẹn giờ bằng tài khoản khác. Chưa tái hiện khi chạy. | Một cấu trúc `{account, epoch, request_id}` đi kèm mọi lệnh gửi/sửa/xóa và sự kiện trả về; kiểm tra trước khi thực thi và trước khi cập nhật giao diện. | M–L | Codex |
| K2 | `SwitchAccount` chạy ngay trong vòng nhận lệnh và chờ hai mutex đang bị giữ xuyên suốt một lần long-poll. | `src/gui/worker.rs:3185-3191`, `3610-3611`, `4797-4800` | Trong lúc chờ (tới 12–35 giây) không lệnh nào được phát đi: gửi tin, tải lịch sử, tải ảnh đều đứng. Giao diện vẫn vẽ. | Mỗi thế hệ tài khoản sở hữu trạng thái thăm dò riêng; không giữ mutex qua lời gọi mạng. Không nên chỉ đẩy cả `SwitchAccount` sang task riêng vì tạo thêm tranh chấp. | M | Claude |
| K3 | Runtime nền chỉ có 2 luồng nhưng có việc chặn chạy thẳng trên đó: băm MD5 cả tệp, đọc tệp đồng bộ, gọi `ffprobe`/`ffmpeg`, SQLite của bộ hẹn giờ mỗi 2 giây. | `src/gui/worker.rs:2139-2142`, `2530-2544`; `src/chat.rs:3550`, `3836`, `3904` | Gửi một video lớn có thể làm trễ socket và mọi lệnh khác. | Bọc phần chặn trong `spawn_blocking` có giới hạn đồng thời; cân nhắc 4 luồng. | M | Cả hai |
| K4 | Worker chỉ bắt đầu nhận lệnh sau khi nạp dữ liệu ban đầu và gọi xong `get_server_info`. | `src/gui/worker.rs:2455-2469`, `3421` | Mạng yếu: cửa sổ đã hiện nhưng mã QR và thao tác đầu phải chờ. | Mở vòng nhận lệnh sớm, hai việc kia chạy thành task có trạng thái riêng. | M | Codex |
| K5 | Hàm và cấu trúc quá lớn: `render_chat_workspace` 10.328 dòng, `spawn_session_worker` 7.224 dòng, `render_settings_modal` 4.127 dòng, `check_events` 3.240 dòng; `ZaloGuiApp` có 314 trường. Khối "xóa trạng thái khi đổi danh tính" bị chép ở 3 nhánh. | `src/gui/workspace.rs:299`, `src/gui/worker.rs:2118`, `src/gui/modals.rs:2919`, `src/gui.rs:5637`, `2860-3279` | Thêm một bộ nhớ đệm theo tài khoản mà quên xóa ở một trong ba chỗ là rò dữ liệu giữa tài khoản. Khó rà soát, biên dịch chậm. | Bước nhỏ trước: gom `reset_account_scoped_state()`. Sau đó tách theo luồng nghiệp vụ đã có kiểm thử. | S rồi L | Cả hai |
| K6 | Vòng rút sự kiện của giao diện không có giới hạn thời gian; một số xử lý nặng chạy ngay trong đó (làm mờ ảnh QR, dựng lại font, gộp hội thoại). | `src/gui.rs:5652-5659`, `5925`, `6112` | `ui_slow.log` ghi khung hình 133 ms chỉ vì một sự kiện. | Ngân sách khoảng 8 ms mỗi khung rồi yêu cầu vẽ lại; đo độ dài hàng đợi; gộp `LiveThreadsUpdated` nhưng giữ đủ từng tin. | M | Cả hai |
| K7 | Tài liệu kiến trúc đã cũ: ghi v0.1.7, "13 module giao diện" (thực tế 37), ngân sách texture 64 MB (mã là 24 MB), `DA_BIET.md` trỏ sang kho khác. | `docs/KIEN_TRUC_HE_THONG.md:3`, `73`; `src/gui.rs:3559` | Người mới (và cả AI) đọc tài liệu sẽ hiểu sai hệ thống. | Cập nhật một lượt sau khi chốt các thay đổi đợt 1. | S | Cả hai |

### 3.2. Cơ sở dữ liệu

| # | Vấn đề | Bằng chứng | Tác động | Đề xuất | Công sức | Nguồn |
|---|---|---|---|---|---|---|
| D1 | Ghi theo hội thoại chứ không theo tin thay đổi. Giao diện sao chép cả hội thoại; bộ ghi chạy `UPDATE` cho từng tin đã tồn tại mà không kiểm tra có đổi hay không; trigger FTS xóa rồi chèn lại chỉ mục mỗi lần. | `src/gui.rs:5031-5042`, `src/store.rs:5134-5158`, `3044-3079`, `793-797` | Một tin mới trong hội thoại đang giữ N tin gây N lần đọc + ghi + cập nhật FTS. Khóa ghi lâu, WAL phình. | Bước 1 (S–M): bỏ qua `UPDATE` khi kết quả cuối không đổi và thêm điều kiện `WHEN` cho trigger. Phải có migration thay trigger cũ vì `ensure_fts_schema` thoát sớm khi bảng FTS đã tồn tại. Bước 2 (L): chỉ gửi tập tin "bẩn". | S–M rồi L | Cả hai |
| D2 | Mốc đã đọc có thể bị ghi lùi: mỗi lần đọc tạo một luồng hệ điều hành mới, SQL ghi đè vô điều kiện. | `src/gui.rs:5569-5573`, `6267-6277`; `src/store.rs:3360-3365` | Tin đã đọc hiện lại là chưa đọc sau khi khởi động lại; MCP báo số khác giao diện. | Đưa qua hàng đợi `store_jobs` có thứ tự; SQL chỉ cập nhật khi ID mới lớn hơn (xử lý riêng ID không phải số). | S–M | Cả hai |
| D3 | Khoảng 116 chỗ gọi `MessageStore::open`; mỗi lần mở chạy lại PRAGMA và ba hàm `ensure_schema` trước khi kiểm tra phiên bản. Một số chỗ nằm trên luồng giao diện, có một chỗ chạy **mỗi khung hình** khi mở mục "Workspace nhóm". | `src/store.rs:690-703`; `src/gui/workspace.rs:4697-4700`; `src/gui.rs:4597`, `4922`, `5134`; `src/gui/personal_notes.rs:905`, `1509` | Vài mili giây mỗi lần; tệ nhất là giao diện đứng tới 5 giây (`busy_timeout`) khi luồng nền đang ghi một lô lịch sử. | Sửa ngay chỗ chạy mỗi khung hình bằng bộ nhớ đệm (S). Sau đó: đưa schema nhãn/ghi chú/công việc vào migration có phiên bản; chuyển truy cập DB của giao diện sang worker; thêm quy tắc bất biến; cuối cùng mới xét kết nối sống lâu. | S rồi M | Cả hai |
| D4 | Xóa hội thoại gồm bốn lệnh rời, bỏ qua lỗi hai lệnh cuối, và để lại dữ liệu ở các bảng nháp, nhắc hẹn, lịch sử sửa, tin đã lưu, lịch gửi. | `src/store.rs:3157-3178`, `1811-1842`; `src/scheduler.rs:65-77` | Sau khi xóa vẫn còn nội dung cũ, nhắc hẹn hoặc tin hẹn giờ sẽ tự gửi. | Một transaction; định rõ bảng nào xóa, bảng nào giữ; hỏi người dùng về lịch gửi. | M | Cả hai |
| D5 | Trạng thái hội thoại có hai nơi lưu: `<uin>_threads.json` và bảng `threads` (8 cột). Hai lần ghi không cùng giao dịch, lỗi ghi JSON bị bỏ qua. | `src/persist_queue.rs:112-115`; `src/store.rs:719-728` | Crash giữa hai bước làm hai bên lệch nhau; mã đối soát tồn tại để vá. Mỗi lô ghi lại cả tệp JSON. | Hướng tới SQLite là nguồn chuẩn. Trước hết lập danh sách trường và quy tắc ưu tiên; chưa bỏ JSON ngay. Tạm thời: gộp ghi JSON vài giây một lần và ghi log khi lỗi. | S rồi L | Claude (Codex điều chỉnh) |
| D6 | Tìm kiếm rơi về quét toàn bảng khi FTS không có kết quả; các bộ lọc `is:starred`, `has:`, `from:` dùng `LIKE`/`INSTR` trên JSON. Bài đo hiệu năng lại đo hàm khác với hàm giao diện dùng. | `src/store.rs:2555-2633`, `3201-3202`; `tests/performance_baseline.rs:30-40` | Chậm trên lịch sử lớn (chạy nền nên không treo). Kết quả giữa từ có thể biến mất khi FTS tìm được một kết quả tiền tố khác. | Dùng cột `sender` của FTS cho `from:`; thêm cột thật cho gắn sao/ghim/loại media; đo đúng `search_messages_advanced`. | M | Cả hai |
| D7 | Tệp DB không bao giờ co lại: không có `VACUUM`, và `VACUUM` còn làm hỏng FTS vì FTS bám vào rowid ngầm của bảng có khóa chính dạng chữ. | `src/store.rs:774-775`, `880-883` | Xóa hội thoại hay media sao lưu không trả lại dung lượng đĩa. | Đo số trang trống trước. Nếu đáng kể: chức năng "thu gọn" = `VACUUM` + `rebuild_fts` có cô lập truy cập và kiểm tra đĩa trống. Chưa chuyển BLOB ra tệp. | M | Claude (Codex điều chỉnh) |
| D8 | `msg_id` là khóa chính toàn DB, trong khi logic đối chiếu giả định theo hội thoại; va chạm thì `INSERT OR IGNORE` bỏ qua im lặng. | `src/store.rs:707-718`, `2975-2997`; `src/backup.rs:741-766` | Có thể mất tin nếu hai hội thoại trùng ID. Tần suất thật chưa biết. | Chưa đổi schema. Thêm bộ đếm va chạm theo nguồn và kiểm thử hồi quy. | S | Codex (đã hạ mức sau phản biện) |
| D9 | Lịch sử chat và tệp tóm tắt lưu dạng thường; chỉ tệp phiên được mã hóa. Khóa ứng dụng chỉ chặn giao diện. | `src/store.rs:636-644`; `src/session_vault.rs:59-74` | Ai đọc được thư mục dữ liệu là đọc được lịch sử. | Hoãn mã hóa (L). Viết rõ mô hình đe dọa và giới hạn của Khóa ứng dụng trong tài liệu. | S (tài liệu) | Codex (đã hạ mức sau phản biện) |

### 3.3. Luồng kết nối API

| # | Vấn đề | Bằng chứng | Tác động | Đề xuất | Công sức | Nguồn |
|---|---|---|---|---|---|---|
| A1 | Proxy theo tài khoản không áp cho WebSocket (cả tài khoản đang dùng lẫn tài khoản nền). Giao diện nhận `socks5://` nhưng `reqwest` được build không có tính năng `socks`. | `src/socket.rs:1131`; `src/session.rs:688`; `Cargo.toml:28` | Người dùng tin rằng mỗi tài khoản đi một proxy, thực tế mọi socket đi cùng đường mạng của máy. SOCKS5 không thể hoạt động. | Bật `socks`; nối WebSocket qua proxy (HTTP CONNECT hoặc `tokio-socks`); khi proxy lỗi thì báo lỗi, không tự rơi về kết nối trực tiếp. | M | Claude |
| A2 | Tải tệp đính kèm dùng client API có hạn tổng 35 giây tính cả thân phản hồi; không tiếp tục được, không tiến độ, không hủy. | `src/session.rs:738-739`; `src/gui/worker.rs:8829`, `9683-9708` | Tệp nào tải lâu hơn 35 giây đều bị cắt và xóa (khoảng trên 40 MB ở đường 10 Mbps). Đồng bộ lịch sử có hạn riêng 60 giây. | Đường tải riêng: không hạn tổng, hạn "không nhận dữ liệu" khoảng 30 giây, sự kiện tiến độ, nút hủy; tiếp tục bằng `Range` nếu máy chủ hỗ trợ. | M | Claude |
| A3 | Không có một đường gọi API thống nhất. Chuỗi mã hóa–gửi–giải mã–kiểm lỗi bị chép lại (74 chỗ `encoded_params`, 78 chỗ `maybe_decrypt`, chỉ 29 chỗ kiểm `error_code`); giải mã thất bại trả về dữ liệu gốc như thể thành công; thân rỗng được coi là thành công. | `src/session.rs:1736-1739`, `1791-1805`, `1838-1863`; `src/chat.rs:6931`, `2809-2820` | Một số thao tác báo "đã gửi" khi chưa có bằng chứng máy chủ nhận. Hết hạn phiên chỉ được xử lý ở 4 chỗ chép tay. | `Session::call(endpoint, body) -> Result<Value, ApiError>` làm đủ: chọn host, mã hóa, giải mã (lỗi giải mã là lỗi), mã lỗi có kiểu, một điểm xử lý hết hạn phiên có kiểm tra epoch. Chuyển dần từng nhóm endpoint. | L, làm dần | Cả hai |
| A4 | WebSocket thiếu phát hiện treo: không có hạn bắt tay, không theo dõi "lần cuối nhận dữ liệu", backoff không có độ lệch ngẫu nhiên, bị từ chối xác thực vẫn thử lại mãi mà không báo hết hạn phiên. | `src/socket.rs:346-350`, `1131`, `1160-1189`, `1233`; `src/gui/worker.rs:2479` | Sau khi máy ngủ dậy hoặc đổi Wi-Fi, ứng dụng trông như đang trực tuyến nhưng không nhận tin; đường HTTP dự phòng cũng không chạy vì socket vẫn báo "đã nối". | Hạn bắt tay 15 giây; im lặng quá khoảng 45 giây thì nối lại; thêm jitter; lỗi xác thực là điểm dừng và phát sự kiện hết hạn phiên. | S–M | Cả hai |
| A5 | Mỗi lệnh gửi là một task độc lập; tin có đường link phải chờ lấy xem trước rồi mới gửi. | `src/gui/worker.rs:6211-6216` | "Tin có link" rồi "ok" có thể đến người nhận theo thứ tự ngược. | Hàng đợi FIFO theo `(tài khoản, epoch, hội thoại)`; lấy xem trước link lúc soạn. Làm sau K1. | M | Claude |
| A6 | Tin đang gửi không được lưu bền: nháp bị xóa trước khi gửi xong, tin chưa xác nhận bị loại khỏi đường ghi DB. | `src/gui.rs:4703-4717`; `src/store.rs:5134-5139` | Đóng ứng dụng hoặc crash lúc đang gửi là mất nội dung đã soạn. | Bảng "hộp thư đi" theo tài khoản; khi mở lại thì đối soát trước khi cho gửi lại. | M–L | Codex |
| A7 | Trả lời tự động chỉ được xét trong đường HTTP dự phòng, mà đường này bị bỏ qua khi socket đang nối. Khi có chạy thì không có thời gian nghỉ, không chống lặp. | `src/gui/worker.rs:2479`, `4992-4999` | Trong trạng thái bình thường tính năng gần như không chạy; khi chạy có nguy cơ hai bot trả lời qua lại. Cần xác nhận khi chạy thật. | Một điểm "tin đến" chung cho socket và HTTP; khử trùng theo ID tin, nghỉ theo hội thoại, trần mỗi phút; quyết định quy tắc thuộc tài khoản nào. | M | Claude |
| A8 | Không có nhịp độ chung với máy chủ Zalo: 16 lượt tải đồng thời, thăm dò dự phòng 1,2 giây không lùi khi lỗi, hẹn giờ gửi dồn liên tiếp. | `src/gui/worker.rs:2476`, `2560-2570`, `3359` | Rủi ro bị hạn chế tài khoản khi dùng tự động hóa. Chưa có bằng chứng thực tế. | Xô token theo tài khoản đặt trong hàm gọi API thống nhất (A3). | M | Claude |
| A9 | Bản cập nhật có kiểm toàn vẹn nhưng không có xác thực nguồn: SHA-256 lấy từ chính bản phát hành. Nội dung ghi chú phát hành được ghép vào lệnh PowerShell, chỉ thoát dấu nháy ASCII. | `src/updater.rs:800-802`, `863-866` | Nếu kho hoặc token phát hành bị chiếm, mọi máy khách chạy mã lạ. Đường ghép PowerShell là một ranh giới dữ liệu ngoài không an toàn. | Việc nhỏ làm ngay: truyền nội dung thông báo qua biến môi trường hoặc API thông báo gốc. Việc vừa: ký `SHA256SUMS` bằng Ed25519/minisign và nhúng khóa công khai. | S và M | Cả hai |
| A10 | Chế độ dò vết WebSocket (`ZCALL_WS_TRACE=1`) in cả gói xác thực và header bắt tay. Cầu Telegram in lỗi kèm URL có token bot. | `src/socket.rs:696-703`, `1133-1138`, `1210-1233`; `src/tg_bridge.rs:123`, `715` | Người dùng bật dò vết rồi gửi log đi là lộ dữ liệu phiên. Trái quy tắc "không log cookie/khóa" trong `AGENTS.md`. | Chỉ ghi mã lệnh, kích thước, độ trễ, loại lỗi; `without_url()` cho lỗi Telegram. | S | Cả hai |
| A11 | API cục bộ không giới hạn số kết nối, hạn thời gian tính theo từng lần đọc, một lỗi `accept` làm dừng cả máy chủ, lỗi khởi động bị nuốt. | `src/api_mcp.rs:1557-1578`, `1635-1669`; `src/gui/worker.rs:2504-2511` | Công cụ tích hợp lỗi có thể giữ nhiều kết nối; người dùng không biết vì sao API không chạy. | Trần kết nối, hạn cho cả yêu cầu, hiện lỗi khởi động. | S–M | Codex |

### 3.4. Luồng nghiệp vụ

| # | Vấn đề | Bằng chứng | Tác động | Đề xuất | Công sức | Nguồn |
|---|---|---|---|---|---|---|
| W1 | Sửa tin = thu hồi rồi gửi lại, nhưng kết quả thu hồi bị bỏ qua. | `src/gui/worker.rs:6691-6727` | Thu hồi lỗi mà gửi mới thành công: người nhận thấy hai tin, người gửi thấy một. | Thu hồi lỗi thì dừng, giữ nội dung mới làm nháp, báo trạng thái thật. | S | Codex |
| W2 | Hộp xác nhận xóa hội thoại nói "xoá tin nhắn cục bộ" nhưng worker còn gọi API xóa phía máy chủ (`onlyMe: 1`) và bỏ qua kết quả; giao diện báo thành công trước. | `src/gui/workspace.rs:10433-10436`, `10476-10506`; `src/gui/worker.rs:4082-4097`; `src/chat.rs:14202-14233` | Người dùng làm một việc rộng hơn điều họ hiểu. Ảnh hưởng trên thiết bị khác chưa kiểm chứng. | Sửa câu chữ ngay (S); tách "xóa trên máy này" và "xóa trên tài khoản", chỉ báo thành công khi có kết quả (M). | S rồi M | Codex |
| W3 | Nhắc hẹn tin nhắn bị xóa khỏi DB trước khi giao diện hiển thị; lỗi xóa bị bỏ qua. Ghi chú cá nhân đã có mô hình "nhận rồi xác nhận" đúng. | `src/store.rs:2507-2540`; `src/personal_notes.rs:332-342` | Crash ngay sau khi xóa là mất nhắc hẹn. | Dùng lại mô hình giao–xác nhận của ghi chú. | M | Codex |
| W4 | Cầu Telegram tăng offset và đánh dấu "đã xem" kể cả khi gửi sang Zalo lỗi hoặc đang chạy thử. | `src/tg_bridge.rs:619-623`, `693-712` | Tin chuyển tiếp lỗi bị bỏ qua vĩnh viễn; chạy thử làm lệch tiến độ lần chạy thật. | Chỉ xác nhận sau khi thành công; chạy thử không ghi trạng thái; có danh sách thử lại. | M | Codex |
| W5 | Thoát ứng dụng chỉ chờ `StoreJobs`, không chờ hàng đợi `persist-threads`; giao diện coi "đã đưa vào hàng đợi" là đã lưu. | `src/gui.rs:5005-5013`, `9013-9014`; `src/gui/worker.rs:3397-3420` | Thay đổi cuối có thể chưa xuống đĩa khi thoát nhanh hoặc chuyển tài khoản. | Vé xác nhận sau commit và hàng rào chờ theo tài khoản, có giới hạn thời gian. | M | Codex |
| W6 | Kiểm tra tự động trên PR chỉ chạy Linux và không có Clippy, dù `AGENTS.md` liệt kê Clippy là lệnh chuẩn và bản phát hành mặc định là Windows. Kiểm thử Windows chỉ chạy ở bước phát hành. | `.github/workflows/ci.yml:25-46`; `.github/workflows/ci-release.yml:359-417` | Lỗi riêng Windows chỉ lộ ra khi sắp phát hành. | Thêm job Windows cho PR và Clippy theo kiểu "không thêm cảnh báo mới". | S–M | Claude (Codex điều chỉnh) |
| W7 | Chuỗi phát hành tải `appimagetool` từ kênh `continuous`; kịch bản đóng gói cục bộ truyền phiên bản khác với CI. | `.github/workflows/ci-release.yml:275-277`; `packaging/package-local.ps1:23-26` | Khó tái tạo bản phát hành. Ít ảnh hưởng vì chỉ phát hành Windows. | Ghim phiên bản và mã băm công cụ; dùng chung logic chuẩn hóa phiên bản. | S | Codex |

### 3.5. Trải nghiệm người dùng

| # | Vấn đề | Bằng chứng | Tác động | Đề xuất | Công sức | Nguồn |
|---|---|---|---|---|---|---|
| U1 | Bấm một kết quả tìm kiếm tin nhắn đổi thẳng chỉ số hội thoại, bỏ qua hàm lưu/nạp nháp mà cách bấm thông thường dùng. | `src/gui/workspace.rs:2982-2987` so với `3005-3008`; `src/gui.rs:4796-4824` | Đang soạn cho A, bấm kết quả thuộc B, nội dung soạn dở vẫn nằm trong ô nhập và có thể gửi nhầm cho B. | Mọi đường chuyển hội thoại đi qua `switch_thread_with_draft`. | S | Codex |
| U2 | Mất kết nối gần như vô hình: sự kiện chỉ ghi vào `status_msg`, biến này chỉ hiện trong hộp đồng bộ và một thẻ cài đặt, lại bị nhiều việc khác ghi đè. | `src/gui.rs:6638-6641`; `src/gui/modals.rs:1522-1527`, `4266-4268` | Người dùng chỉ biết mất mạng khi một tin gửi lỗi. | `ConnectionState` theo tài khoản (Trực tuyến / Đang nối lại / Ngoại tuyến / Hết phiên) và một dải báo mỏng phía trên khung chat, tự ẩn khi phục hồi. | S–M | Claude |
| U3 | Chỉ có một ô thông báo nổi; thông báo mới ghi đè thông báo lỗi đang ghim. 236 lời gọi `show_toast` so với 29 `show_error_toast`; nhiều lỗi chỉ phân biệt bằng biểu tượng ⚠️. | `src/gui.rs:11536-11553`; `src/gui/modals.rs:1344` | Lỗi có nút "Thử lại" biến mất khi có thông báo khác; lỗi thật tự tắt sau 4 giây. | Hàng đợi tối đa 3 thông báo, lỗi được ghim; tham số mức độ thay cho biểu tượng. | M | Cả hai |
| U4 | Tìm kiếm toàn cục loại trùng theo **nội dung** và không giữ ID tin; không phân biệt "đang tìm", "không có kết quả", "lỗi đọc dữ liệu". | `src/message_search.rs:9-15`, `85-94`; `src/gui.rs:4659-4671`; `src/gui/workspace.rs:2968-2977` | Hai tin "Đã nhận" ở hai hội thoại chỉ hiện một; bấm vào không nhảy đúng tin; máy chậm hiện "không tìm thấy" khi chưa tìm xong. | Giữ `msg_id` + `thread_id`, loại trùng theo định danh, nhảy tới đúng tin; thêm ba trạng thái. | M | Codex |
| U5 | Việc nặng trên luồng giao diện: màn hình đăng nhập quét thư mục tài khoản mỗi khung hình; dán ảnh mã hóa PNG tại chỗ; kết thúc ghi âm chờ `ffmpeg`. | `src/gui.rs:10351-10353`; `src/gui/messages.rs:713-728`; `src/gui/workspace.rs:12012-12021` | Cửa sổ khựng khi dán ảnh lớn hoặc gửi đoạn thoại dài. Log ghi 20–46 ms CPU mỗi khung ở màn hình đăng nhập. | Nhớ đệm danh sách tài khoản; chuyển mã hóa ảnh và âm thanh sang nền, có trạng thái tiến trình. | M | Cả hai |
| U6 | Danh sách hội thoại: bộ nhớ đệm hết hạn theo thời gian 500 ms, dấu vân tay chỉ xét 64 hội thoại đầu, khóa sắp xếp quét lại mọi tin của từng hội thoại; khi đang tìm thì quét toàn bộ tin trong RAM mỗi 500 ms trên luồng giao diện. Việc gộp hội thoại tìm tuyến tính và sao chép tập ID. | `src/gui/workspace.rs:1790-1961`; `src/gui.rs:6119-6184` | Gõ tìm kiếm giật khi lịch sử lớn; thứ tự danh sách có thể chậm nửa giây. | Số phiên bản dữ liệu thay cho hạn thời gian; lưu `last_ts` trên hội thoại; bảng tra ID → vị trí. | M | Cả hai |
| U7 | Phiên bản dữ liệu dùng cho bố cục tăng trước khi lọc theo tài khoản/hội thoại. | `src/gui.rs:5660-5663`; `src/gui/workspace.rs:11422-11449` | Đang đọc lịch sử dài vẫn bị dựng lại bố cục vì tin ở nhóm khác. | Phiên bản theo từng hội thoại. | M | Codex |
| U8 | Điều hướng trang là bốn cờ bật/tắt rời; phím tắt chết ở trang Công việc; phím Esc được xử lý ở khoảng 37 chỗ; "Cloud của tôi" được tìm theo tên hiển thị. | `src/gui/workspace.rs:12992-13043`, `13323`, `13018` | Hành vi bàn phím thiếu nhất quán. | `enum Page` và một ngăn xếp lớp phủ giữ quyền Esc; thêm Ctrl+1..5; dùng `send2me_id`. | M | Claude |
| U9 | Cài đặt: 10 thẻ trong một hàm 4.127 dòng, không có ô tìm, 35 lần ghi tệp cài đặt kể cả khi đang kéo thanh trượt. | `src/gui/modals.rs:2919-7045`, `3258-3267` | Khó tìm tùy chọn; ghi đĩa thừa. | Mỗi thẻ một hàm; ô tìm theo nhãn; gộp ghi sau khoảng 300 ms. | M | Claude |
| U10 | Từ ngữ lẫn thuật ngữ kỹ thuật và tiếng Anh: "Workspace nhóm", "LLM đọc ảnh/file", "Thêm vào folder", "Info Drawer", "Giao thức Feed (Cmd 50001)", lỗi thô `"Lỗi đăng nhập: {err}"`. | `src/gui/workspace.rs:4689`, `4703`, `2655`; `src/gui/navigation.rs:49`; `src/gui/modals.rs:15133`; `src/gui.rs:6046` | Người dùng văn phòng khó hiểu. | Bảng thuật ngữ + một lượt rà soát. Việc hàng loạt có đặc tả rõ, phù hợp giao Codex. | S | Claude |
| U11 | Giữ Ctrl hoặc Shift khi cửa sổ có tiêu điểm là yêu cầu vẽ lại mỗi 16 ms (mẹo cho việc dán ảnh trên Windows). | `src/gui/messages.rs:671-685` | Tốn CPU khi gõ chữ hoa hoặc chọn bằng Shift. Chưa đo. | Chỉ thăm dò khi ô soạn có tiêu điểm, hoặc giảm tần suất. | S | Claude |
| U12 | Công tắc tự vẽ trong Cài đặt chưa khai báo vai trò và trạng thái cho trình đọc màn hình. | `src/gui/modals.rs:205-228`; `src/gui/theme.rs:1881-1918` | Trình đọc màn hình khó biết công tắc thuộc tùy chọn nào (giả thuyết). | Gắn nhãn, vai trò, trạng thái. | S–M | Codex |

## 4. Kết quả tranh luận giữa hai bên

Vòng 2, Codex được yêu cầu mở lại mã và cố bác bỏ 14 phát hiện của Claude cùng 4 điểm Claude không đồng ý.

**Codex xác nhận** các mục mình đã bỏ sót: proxy WebSocket (A1), hạn 35 giây (A2), thứ tự gửi (A5), trả lời tự động (A7), chuyển tài khoản chặn vòng lệnh (K2), ghép PowerShell (A9), mất kết nối vô hình (U2).

**Codex đổi ý sau phản biện:**

- Khóa chính `msg_id` (D8): hạ từ Cao xuống Trung bình, bỏ đề xuất đổi schema, thay bằng đếm va chạm.
- Mã hóa lịch sử (D9): đồng ý hoãn, chỉ viết mô hình đe dọa.
- Ghi lặp SQLite (D1): đồng ý làm bộ chặn `UPDATE` trước, tập "bẩn" sau.

**Claude đổi ý sau phản biện:**

- Bỏ đề xuất "chạy `ensure_schema` một lần theo đường dẫn" (D3). Codex chỉ ra nó sai khi DB bị xóa rồi tạo lại và với nhiều kết nối `:memory:` trong kiểm thử. Thay bằng migration có phiên bản.
- Quy tắc cấm `MessageStore::open` theo tên tệp giao diện là quá thô (có chỗ mở DB trong luồng nền hợp lệ).
- Số chỗ gọi là 116, không phải 128. Giới hạn 512 MiB là cho từng media, không phải tổng. Kiểm thử Windows có chạy ở bước phát hành.
- Bộ chặn `UPDATE` cần migration thay trigger cũ và không chắc loại được "phần lớn" chi phí.
- Không tăng ngân sách texture lên 64 MB khi chưa đo; `ResourceLru::touch` hạ xuống Thấp–Trung bình.
- Chưa chuyển BLOB sao lưu ra tệp ngoài.

**Còn khác quan điểm:**

| Điểm | Claude | Codex |
|---|---|---|
| Thứ tự làm | Phát hành trước các sửa nhỏ, độc lập, người dùng thấy ngay (U1, W1, D2, câu chữ W2). | Ràng buộc tài khoản/epoch (K1) phải bắt đầu ngay, không chờ nhóm việc nhỏ. |
| Hàng đợi không giới hạn (K6) | Ngân sách thời gian mỗi khung là đủ ở mức này. | Cần đo thêm độ dài hàng đợi; ngân sách khung không chặn được bộ nhớ tăng. |
| Cầu Telegram (W4) | Việc nhỏ. | Cỡ M vì phải xử lý thử lại và thứ tự trong lô. |

Hai quan điểm về thứ tự không loại trừ nhau: U1 và W1 mỗi việc chỉ chạm một chỗ, có thể làm song song với K1. Lộ trình dưới đây xếp theo cách đó.

## 5. Lộ trình đề xuất

### Đợt 1 – Đúng tài khoản, không mất dữ liệu (khoảng 2–3 tuần)

Mỗi việc kèm một kiểm thử hồi quy trong `tests/`.

1. K1 – ràng buộc tài khoản và epoch cho gửi, album, hẹn giờ, sửa, xóa và sự kiện trả về. **(M–L, bắt đầu ngay)**
2. U1 – kết quả tìm kiếm đi qua `switch_thread_with_draft`. **(S)**
3. W1 – sửa tin dừng khi thu hồi lỗi. **(S)**
4. W2 – sửa câu chữ hộp xóa hội thoại; D4 – xóa trong một transaction. **(S + M)**
5. D2 – mốc đã đọc chỉ tiến. **(S–M)**
6. A9 (phần nhỏ) – bỏ ghép chuỗi vào PowerShell; A10 – lọc dò vết và token. **(S)**
7. K2 – chuyển tài khoản không chờ long-poll. **(M)**
8. D3 (phần nhỏ) – bỏ lần mở DB mỗi khung hình ở `workspace.rs:4697`. **(S)**

### Đợt 2 – Kết nối và luồng gửi/nhận tin cậy (khoảng 3–4 tuần)

1. A1 – proxy cho WebSocket và SOCKS5.
2. A4 – phát hiện socket treo; U2 – dải báo trạng thái kết nối.
3. A2 – đường tải tệp riêng có tiến độ và hủy.
4. A5 – hàng đợi gửi theo hội thoại; A6 – hộp thư đi bền.
5. A7 – trả lời tự động chạy ở cả hai đường nhận, có chống lặp.
6. W3, W4, W5 – nhắc hẹn, cầu Telegram, xác nhận ghi khi thoát.
7. W6 – Windows và Clippy trên PR.

### Đợt 3 – Hiệu năng và cấu trúc (liên tục)

1. **Đo trước**: ghi một phiên chat thật bằng `ui_perf` (log hiện tại chỉ có màn hình đăng nhập), chạy `EXPLAIN QUERY PLAN`, đo đúng hàm tìm kiếm giao diện dùng.
2. D1 – chặn `UPDATE` thừa + migration trigger; sau đó ghi theo tập tin thay đổi.
3. D3 – migration có phiên bản cho mọi bảng, đưa truy cập DB khỏi luồng giao diện.
4. K6, U5, U6, U7 – ngân sách sự kiện, việc nặng ra nền, bộ nhớ đệm theo phiên bản.
5. A3 – hàm gọi API thống nhất, chuyển dần; A8 đặt nhịp độ trong đó.
6. K5 – tách các hàm lớn theo ranh giới đã ổn định; U3, U4, U8, U9, U10.
7. D5, D7 – SQLite làm nguồn chuẩn, thu gọn DB (sau khi có số đo).

## 6. Điều chưa kiểm chứng

- **Hiệu năng thật.** Chưa có số đo CPU, RAM, thời gian khung khi cuộn chat hay khi đồng bộ; `ui_slow.log` trong kho chỉ ghi màn hình đăng nhập. Mọi mức "Cao" về hiệu năng là suy luận từ mã.
- **Các tình huống tranh chấp đa tài khoản** (K1) chưa được tái hiện; đây là suy luận có cơ sở từ luồng mã.
- **Hành vi máy chủ Zalo**: tác dụng của xóa hội thoại trên thiết bị khác, phản hồi rỗng, chống gửi trùng, việc máy khách chính thức có giữ `lp_control` khi socket đang nối hay không.
- **Trả lời tự động** (A7): kết luận từ việc chỉ có một chỗ gọi trong worker; cần chạy thật để xác nhận.
- **Chuỗi PowerShell** (A9): xác nhận qua mã, chưa thử khai thác.
- Chưa rà từng dòng: codec gốc trong `crates/`, bản vá `vendor/egui*`, `call.rs`, `sync_proto.rs`, `param_cipher.rs`, TUI.
- Chưa chạy `cargo test`, Clippy hay `check_invariants.py` trong đợt khảo sát này.

## 7. Ghi chú ngoài phạm vi

- `src/gui/workspace.rs:13593` có `#[cfg(test)] mod composer_layout_tests` nằm trong `src/`, trái quy tắc đặt kiểm thử trong `AGENTS.md`.
- Nhiều chú thích tiếng Việt trong `gui.rs`, `workspace.rs`, `store.rs`, trái quy ước "chú thích tiếng Anh".
- Thư mục gốc kho có `app_settings.json`, `sync_debug.log`, `ui_slow.log`, `zalo_history.db` (không bị Git theo dõi) do chạy ứng dụng ngay trong thư mục mã nguồn.
