# Phản biện kiến trúc 1807zalo — vòng 2

Sau khi đối chiếu mã nguồn, tôi đánh giá **Claude phát hiện đúng nhiều vấn đề quan trọng mà khảo sát trước của tôi bỏ sót**, đặc biệt là proxy WebSocket, thời hạn tải tệp, auto-reply và việc giữ mutex xuyên suốt long-poll.

Tuy nhiên, tôi phản đối giải pháp khởi tạo schema một lần theo đường dẫn ở A13, phản đối thứ tự triển khai ở B4 và cho rằng một số kết luận về hiệu năng đang vượt quá bằng chứng.

Đây là đánh giá tĩnh. Tôi chỉ đọc mã nguồn, tài liệu, workflow, mã kiểm thử và mã thư viện đã có sẵn trên máy. Không sửa file, build, chạy test, gọi mạng hoặc mở dữ liệu nhạy cảm.

## A. Phản biện 14 phát hiện của Claude

### A1. Proxy bỏ qua WebSocket và thiếu hỗ trợ SOCKS5

**Phán quyết: Đồng ý — Cao.**

**Bằng chứng:** `Cargo.toml:28-30`, `src/session.rs:685-695,884-895`, `src/socket.rs:1035-1069,1131`, `src/background_accounts.rs:205`, `src/gui/worker.rs:2946`.

Cả socket active và passive đều đi qua `run_once()` rồi gọi trực tiếp `connect_async(req)`. Mã `reqwest-0.12.28/src/connect.rs:786-792` cũng xác nhận nhánh SOCKS phụ thuộc feature `socks`, hiện chưa được bật.

**Cách sửa:** Bật hỗ trợ SOCKS cho HTTP, bổ sung kết nối WebSocket qua proxy và không tự động chuyển sang kết nối trực tiếp khi proxy đã được cấu hình nhưng gặp lỗi.

Lưu ý rằng việc bỏ qua proxy ứng dụng chưa đủ để khẳng định IP công cộng thực luôn bị lộ nếu máy đang sử dụng VPN hoặc định tuyến khác.

### A2. Tải tệp bị giới hạn 35 giây

**Phán quyết: Đồng ý — Cao đối với tải tệp đính kèm qua HTTP.**

**Bằng chứng:** `src/session.rs:738-739,1510-1524`, `src/gui/worker.rs:8803-8837,9603-9663,9683-9708`, `src/history_sync.rs:2752,3140,3512,3649`.

`reqwest-0.12.28/src/async_impl/client.rs:1435-1442` xác nhận timeout bao gồm thời gian đọc toàn bộ response body. Nhánh tải attachment sử dụng client mặc định và không ghi đè timeout, dù đã stream xuống đĩa và dọn tệp tải dở.

**Cách sửa:** Dùng chính sách timeout riêng cho tải tệp, giới hạn thời gian không nhận được dữ liệu, bổ sung tiến độ và hủy tải. Resume cần kiểm tra khả năng hỗ trợ của máy chủ.

Claude nói quá rộng khi áp dụng kết luận cho mọi download. Backup cục bộ có đường riêng và tải dữ liệu đồng bộ đã có timeout 60 giây.

### A3. Tin nhắn có thể gửi sai thứ tự

**Phán quyết: Đồng ý — Trung bình–Cao.**

**Bằng chứng:** `src/gui/worker.rs:6202-6229,6294-6307,6352-6359`, `src/chat.rs:4637-4669`, `src/gui.rs:4696-4716`, `src/outgoing.rs:117-122`.

Mỗi lệnh gửi tạo một task độc lập. Tin đầu chứa URL có thể đang chờ metadata trong lúc tin thứ hai đã gọi API gửi, dù giao diện vẫn hiển thị đúng thứ tự local echo.

**Cách sửa:** FIFO theo `(account, epoch, thread_id)`, giữ khả năng gửi song song giữa các hội thoại. Bao phủ cả tin trích dẫn và những loại gửi khác cần bảo toàn thứ tự.

### A4. Auto-reply không hoạt động khi WebSocket kết nối

**Phán quyết: Đồng ý — Trung bình–Cao.**

**Bằng chứng:** `src/gui/worker.rs:2474-2492,3091-3104,4953-4966,4992-5004`, `src/api_mcp.rs:23,53-67,76-94`.

Matcher của auto-reply chỉ được gọi trong `PollMessages`, trong khi bộ lập lịch bỏ qua polling khi socket kết nối. Đáng chú ý hơn, auto-reply còn nằm ngoài điều kiện `is_fresh`, nên fingerprint chống gửi lại sự kiện GUI không bảo vệ việc trả lời tự động.

**Cách sửa:** Đưa đánh giá quy tắc vào luồng xử lý tin đến chung của WS và HTTP, khử trùng theo tài khoản và ID tin, thêm cooldown và kiểm tra epoch trước khi gửi.

Quy tắc hiện còn được lưu dùng chung. Cần quyết định rõ phạm vi tài khoản trước khi kích hoạt trên mọi luồng nhận tin.

### A5. Chuyển tài khoản chặn vòng xử lý lệnh

**Phán quyết: Đồng ý — Cao.**

**Bằng chứng:** `src/gui/worker.rs:3185-3191,3421-3422,3568-3612,3635-3638,4797-4800`, `src/chat.rs:8335-8336`, `src/call.rs:1142-1168`.

Hai mutex được giữ trong lúc chờ mạng và `SwitchAccount` đợi trực tiếp trong vòng nhận lệnh. Chat polling có timeout 12 giây, còn control polling đi qua HTTP client mặc định 35 giây, nên độ trễ hàng chục giây là khả thi.

**Cách sửa:** Cho mỗi thế hệ tài khoản sở hữu trạng thái polling riêng, hủy hoặc loại bỏ kết quả của thế hệ cũ. Tránh chỉ chuyển toàn bộ `SwitchAccount` sang một task độc lập vì có thể tạo thêm race khi đổi phiên.

Đây là hiện tượng chặn **command dispatch**. Các task đã chạy và luồng vẽ GUI vẫn có thể tiếp tục.

### A6. `ResourceLru::touch` tuyến tính và sai ngân sách tài liệu

**Phán quyết: Điều chỉnh — Thấp–Trung bình.**

**Bằng chứng:** `src/media_resources.rs:323-345,357-365`, `src/gui.rs:3559,4081-4095,9421-9425`, `docs/KIEN_TRUC_HE_THONG.md:73-74`.

`VecDeque::retain` đúng là O(n), nhưng GUI đã khử trùng texture được chạm trong từng frame bằng `HashSet`. Chi phí thực tế là O(k × n), với k là số texture khác nhau được chạm, chưa có số đo chứng minh đây là nút thắt đáng kể.

**Cách sửa:** Đồng bộ tài liệu với ngân sách 24 MiB và đo chi phí trước. Nếu đáng kể, cập nhật thứ tự LRU theo lô mỗi frame hoặc dùng cấu trúc hỗ trợ cập nhật O(1).

Không có căn cứ để tự động tăng ngân sách lên 64 MiB.

### A7. Giữ Ctrl hoặc Shift gây repaint liên tục

**Phán quyết: Đồng ý — Thấp–Trung bình.**

**Bằng chứng:** `src/gui/messages.rs:654-685`, `src/gui/workspace.rs:9161-9167`, `src/gui/personal_notes.rs:1720`, `src/gui/personal_task_files.rs:329`.

Khi cửa sổ có focus, chỉ cần giữ Ctrl hoặc Shift là đủ để yêu cầu repaint sau 16 ms. Cơ chế này phục vụ workaround cho clipboard trên Windows, và không yêu cầu người dùng thực sự nhấn V hoặc Insert.

**Cách sửa:** Giảm tần suất polling hoặc giới hạn theo ngữ cảnh nhập liệu, đồng thời giữ khả năng dán ảnh và `Shift+Insert`. Chưa thể kết luận tốc độ vẽ thực tế luôn đạt 60 FPS.

### A8. JSON và SQLite cùng lưu trạng thái hội thoại

**Phán quyết: Điều chỉnh — Trung bình–Cao, công sức L.**

**Bằng chứng:** `src/persist_queue.rs:100-119`, `src/store.rs:719-728,3920-3962,5090-5101`, `src/chat.rs:948-987,2214-2255,2350-2380`.

SQLite và JSON có phần dữ liệu chồng lấn, nhưng JSON còn chứa metadata như avatar, pinned, muted, hidden và thông tin thành viên mà bảng `threads` tám cột chưa thể tái tạo đầy đủ. SQLite đã có transaction và JSON được ghi atomic riêng, song hai bước không cùng một giao dịch và lỗi ghi JSON bị bỏ qua.

**Cách sửa:** Đồng ý hướng SQLite làm nguồn dữ liệu chuẩn. Trước tiên cần lập danh sách trường, quy tắc ưu tiên khi dữ liệu khác nhau, migration và khả năng khôi phục sau gián đoạn.

Không nên xóa JSON hoặc xem nó là cache có thể bỏ ngay trong phiên bản hiện tại.

### A9. Database không thu nhỏ và phụ thuộc rowid của FTS

**Phán quyết: Điều chỉnh — Trung bình.**

**Bằng chứng:** `src/store.rs:665-669,707-716,768-775,830-843,880-883,898-909`, `src/gui/worker.rs:2622-2630`, `src/backup.rs:17-20,608,872-876,904-919`.

Ứng dụng đã chạy `wal_checkpoint(TRUNCATE)`, `optimize` và `shrink_memory` định kỳ, nhưng chưa có cơ chế chủ động thu nhỏ file SQLite chính. Phụ thuộc rowid của FTS là rủi ro được chính mã nguồn ghi nhận.

**Cách sửa:** Đo số trang trống và dung lượng có thể thu hồi trước khi cung cấp chức năng compact. Nếu thực hiện `VACUUM`, phải cô lập truy cập, kiểm tra dung lượng đĩa và có cơ chế phục hồi FTS nếu ứng dụng dừng giữa hai bước.

Tôi chưa đồng ý chuyển BLOB ra filesystem. Hiện chúng hưởng lợi từ transaction, khóa ngoại, trigger dọn dữ liệu và đọc ghi tăng dần. Chuyển ra file sẽ phát sinh bài toán nhất quán mới.

### A10. Nội dung release note được nội suy vào PowerShell

**Phán quyết: Đồng ý — Trung bình, nên sửa sớm.**

**Bằng chứng:** `src/updater.rs:712-718,823-826,860-885`, `src/release_notes.rs:68-80,83-99`, `src/gui.rs:8138-8145`.

Nội dung từ release được xử lý Markdown rồi ghép trực tiếp vào mã PowerShell, trong khi bước escape chỉ xử lý dấu nháy đơn ASCII. Đây là ranh giới xử lý dữ liệu bên ngoài không an toàn, dù khả năng khai thác thực tế phụ thuộc nguồn release và cấu hình thông báo.

**Cách sửa:** Dùng API thông báo native Windows hoặc PowerShell script cố định nhận dữ liệu qua kênh riêng. Tránh tiếp tục mở rộng danh sách ký tự escape.

Tôi xác nhận vấn đề qua mã tĩnh, chưa xác minh hành vi thực thi trên PowerShell bằng thử nghiệm.

### A11. Người dùng khó nhận biết mất kết nối

**Phán quyết: Đồng ý — Cao về UX.**

**Bằng chứng:** `src/gui.rs:6638-6641`, `src/gui/modals.rs:1522-1527,4266-4268`, `src/gui/worker.rs:4524-4536,4888-4899`.

Hai vị trí hiển thị `status_msg` tìm thấy còn phụ thuộc trạng thái đang đồng bộ lịch sử. Vì nhiều tác vụ khác cũng ghi vào biến này, thông báo mất kết nối có thể bị thay thế trước khi người dùng nhìn thấy.

**Cách sửa:** Tách trạng thái kết nối theo tài khoản thành `ConnectionState`, hiển thị banner khi lỗi kéo dài và tự ẩn khi phục hồi. Phân biệt mất WebSocket nhưng HTTP còn hoạt động với mất kết nối hoàn toàn.

### A12. CI thiếu Clippy và Windows

**Phán quyết: Điều chỉnh — Trung bình.**

**Bằng chứng:** `.github/workflows/ci.yml:5-10,25-46`, `.github/workflows/ci-release.yml:7-9,359-378,391-417`, `.github/workflows/native-video-codec.yml:19-25,40-42`, `README.md:66-68`.

CI thông thường chỉ chạy trên Linux và chưa có Clippy. Tuy nhiên, workflow phát hành đã chạy đầy đủ `cargo test --locked` trên Windows, còn workflow codec có ma trận Windows, Linux và macOS.

**Cách sửa:** Thêm Windows vào CI pull request, ít nhất cho các thay đổi ảnh hưởng Windows, và thêm Clippy. Nếu tồn tại nhiều cảnh báo cũ, áp dụng cơ chế ngăn phát sinh cảnh báo mới trước khi bắt buộc toàn bộ.

### A13. Dùng guard khởi tạo schema một lần theo đường dẫn

**Phán quyết: Phản đối giải pháp và thứ tự đề xuất — vấn đề gốc có thật.**

**Bằng chứng:** `src/store.rs:632-644,676-703`, `src/personal_notes.rs:164-165,208-214`, `src/personal_tasks.rs:224-225,256`, `src/gui/worker.rs:3696-3705`, `src/gui.rs:4595-4609,4920-4931`.

Mỗi lần mở thực sự chạy các bước kiểm tra schema trước fast-path. Tuy nhiên, guard toàn tiến trình theo đường dẫn sẽ sai khi DB bị xóa rồi tạo lại cùng tên, và đặc biệt sai với nhiều kết nối `:memory:` độc lập.

Tôi cũng đếm được **116 vị trí gọi trực tiếp `MessageStore::open(` trong `src/`**. Con số 128 là kết quả khớp tiền tố, bao gồm các hàm `open_no_migrate`, `open_no_migrate_checked` và `open_for_backup_account`.

**Thứ tự tôi đề xuất:**

1. Đưa schema của labels, notes và tasks vào migration có phiên bản lưu trong chính DB.
2. Giữ PRAGMA và kiểm tra phiên bản cần thiết theo từng connection.
3. Di chuyển các thao tác SQLite đồng bộ đang chạy trên GUI sang worker.
4. Thêm invariant ngăn phát sinh truy cập DB đồng bộ trong đường render.
5. Sau đó đánh giá việc tái sử dụng connection dài hạn.

Cấm `MessageStore::open` theo tên file GUI quá thô. Ví dụ `src/gui/workspace.rs:10479-10483` đã mở DB trong background thread.

### A14. Bỏ UPDATE không thay đổi và giảm cập nhật FTS

**Phán quyết: Điều chỉnh — Đồng ý làm trước dirty-set, công sức S–M.**

**Bằng chứng:** `src/store.rs:776-798,3033-3113,5133-5159`, `src/gui.rs:5016-5042`.

Điều kiện `WHEN OLD.text IS NOT NEW.text OR OLD.sender_name IS NOT NEW.sender_name` là cải tiến hợp lý. Tuy nhiên, `ensure_fts_schema` trả về ngay khi bảng FTS tồn tại, nên chỉ sửa câu `CREATE TRIGGER IF NOT EXISTS` sẽ không cập nhật trigger trên DB hiện hữu.

Ngoài ra, giá trị cuối cùng của `raw_json`, `text` và `msg_type` còn phụ thuộc logic giữ `backup_wire`, thu hồi và tombstone. So sánh đơn giản với dữ liệu đầu vào có thể làm sai hành vi.

**Cách sửa:** Migration thay trigger cũ, thêm điều kiện bỏ qua UPDATE khi kết quả cuối cùng không thay đổi, giữ độc lập logic nâng cấp tên người gửi.

Tôi đồng ý đây là bước tối ưu đầu tiên. Tôi chưa đồng ý nhận định nó loại bỏ phần lớn chi phí, vì vòng duyệt, truy vấn nhận diện alias, đọc JSON và `INSERT OR IGNORE` vẫn tồn tại.

---

## B. Xử lý các bất đồng với báo cáo trước

### B1. Khóa chính `msg_id` toàn cục

**Phán quyết: Điều chỉnh — Hạ Cao xuống Trung bình, giữ rủi ro mất dữ liệu có điều kiện.**

**Bằng chứng:** `src/store.rs:707-709,2871-2880,2975-2997,3034-3043,3113`, `src/backup.rs:742-767`, `tests/backup_crypto.rs:1140-1188`.

Claude đúng khi yêu cầu bằng chứng về tần suất va chạm thực tế. Tuy nhiên, cơ chế bỏ qua bản ghi khi va chạm là xác định từ SQL, và repo đã có regression test mô phỏng ID trùng giữa hai hội thoại trong quá trình nhập backup.

Đường nhập backup thậm chí đã có giải pháp tạo định danh lưu trữ thay thế, giữ lại ID gốc.

**Quyết định mới của tôi:**

- Chưa migration toàn bộ khóa chính.
- Thêm bộ đếm xung đột theo loại nguồn, không ghi nội dung hay ID nhạy cảm.
- Thêm regression test cho hai lần upsert trực tiếp khác thread nhưng cùng ID.
- Nếu phát hiện va chạm, ưu tiên bảo toàn cả hai bản ghi bằng định danh lưu trữ riêng trước khi cân nhắc đổi toàn bộ schema.

Giả thuyết chưa xác minh là **tần suất xảy ra trong dữ liệu thực**. Hành vi SQL khi xảy ra va chạm đã có đủ bằng chứng.

### B2. Mã hóa lịch sử SQLite

**Phán quyết: Điều chỉnh — Đồng ý hoãn triển khai, phản đối lý do kỹ thuật tuyệt đối.**

**Bằng chứng:** `Cargo.toml:46`, `Cargo.lock:3416-3417,5087-5088`, `src/gui.rs:5145-5158`, `src/store.rs:636-644,707-716`, `src/account_manager.rs:529-540`.

App Lock bảo vệ giao diện khi người khác sử dụng máy, nhưng không ngăn đọc trực tiếp file lịch sử vì SQLite vẫn được mở theo cách thông thường. Mức ưu tiên mã hóa phụ thuộc mô hình đe dọa và cách người dùng chia sẻ thiết bị.

Tôi đã kiểm tra thêm mã thư viện cục bộ đúng phiên bản khóa.

| Bằng chứng | Kết luận |
|---|---|
| `rusqlite-0.32.1/Cargo.toml:191-210` | Có feature `bundled-sqlcipher` và `backup`. |
| `libsqlite3-sys-0.30.1/build.rs:129-143` | Build bundled có bật FTS5. |
| `libsqlite3-sys-0.30.1/sqlcipher/sqlite3.c:82102-82105` | Backup bị từ chối khi một phía mã hóa và phía kia không mã hóa. |

Vì vậy, SQLCipher có chi phí tích hợp đáng kể, đặc biệt với migration đang dùng `source.backup()`. Chưa có cơ sở kết luận SQLCipher không tương thích toàn bộ tổ hợp tính năng.

**Quyết định mới:** Hoãn việc triển khai L, viết tài liệu mô hình đe dọa và giới hạn App Lock trước. Ưu tiên correctness, cách ly tài khoản và bảo toàn dữ liệu.

### B3. Unbounded channel giữa worker và GUI

**Phán quyết: Điều chỉnh — Trung bình, có thể tăng lên Cao nếu đo được backlog kéo dài.**

**Bằng chứng:** `src/gui.rs:11,2482-2499,3369,5651-5667,5733-5749,6101-6132,8875`, `src/gui/worker.rs:2119,3097-3104,4958-4965`.

Tôi đồng ý không thay toàn bộ channel bằng bounded channel một cách cơ học. Tuy nhiên, giới hạn thời gian drain mỗi frame chỉ bảo vệ độ phản hồi GUI, trong khi hàng đợi vẫn có thể tăng vô hạn nếu tốc độ sản xuất vượt tốc độ xử lý.

**Cách sửa theo thứ tự:**

1. Đặt ngân sách xử lý sự kiện mỗi frame và yêu cầu repaint khi còn tồn đọng.
2. Đo tuổi sự kiện, độ dài hàng đợi và dung lượng payload.
3. Gộp `LiveThreadsUpdated` theo tài khoản, epoch và thread, giữ đủ từng tin nhắn.
4. Áp dụng backpressure có chọn lọc nếu số đo cho thấy cần thiết.

Không được dùng cách chỉ giữ sự kiện cuối cùng vì `LiveThreadsUpdated` có thể mang các tập tin nhắn khác nhau.

### B4. Có nên phát hành năm bản sửa nhỏ trước account/epoch binding?

**Phán quyết: Phản đối thứ tự, đồng ý sửa cả năm.**

**Bằng chứng trọng yếu:** `src/gui/worker.rs:697-710,6202-6216`, `src/gui.rs:4696-4716,6813-6829,11442-11456`, `src/outgoing.rs:103-114`.

Lệnh gửi thiếu UIN và epoch, task lấy session sau khi được spawn, còn sự kiện xác nhận gửi tìm hội thoại theo ID trên trạng thái GUI hiện tại. Vì vậy, việc chuyển tài khoản đúng thời điểm có thể gây gửi bằng phiên sai hoặc xác nhận vào hội thoại của tài khoản khác.

Đây là rủi ro vượt ranh giới tài khoản. Tôi không chấp nhận trì hoãn nó chỉ để hoàn thành một nhóm việc nhỏ hơn.

| Việc | Bằng chứng | Đánh giá |
|---|---|---|
| E1. Click kết quả tìm kiếm bỏ qua draft | `src/gui/workspace.rs:2982-3007`, `src/gui.rs:4796-4823` | **S.** Đồng ý sửa ngay. Có thể mang nháp sang hội thoại khác. |
| B2. Read point bị lùi | `src/store.rs:3331-3335,3360-3365,5049-5067`, `src/unread.rs:28-39` | **S–M.** Sửa cả hai đường ghi, dùng quy tắc so sánh ID hiện có và xử lý riêng ID không phải số. |
| D3. Edit bỏ qua kết quả thu hồi | `src/gui/worker.rs:6691-6713`, `src/chat.rs:7151-7179` | **S.** Dừng gửi bản thay thế nếu thu hồi thất bại, giữ nội dung để người dùng xử lý. |
| D7. Telegram tiến offset khi lỗi | `src/tg_bridge.rs:619-638,674-712` | **M.** Cần sửa cả offset và `tgseen`, tránh bỏ qua bản ghi lỗi khi bản ghi sau thành công. |
| D4. Dialog xóa hội thoại | `src/gui/workspace.rs:10433-10436,10476-10506`, `src/gui/worker.rs:4082-4097`, `src/chat.rs:14202-14233` | **S cho câu chữ, M cho hành vi.** API gửi `onlyMe: 1`, nhưng GUI mô tả xóa cục bộ và báo thành công trước khi biết kết quả máy chủ. |

Riêng D7 còn có vấn đề `dry_run` vẫn có thể ghi `tgseen` và offset. D4 còn dùng index cũ làm phương án dự phòng khi không tìm được thread ID, có nguy cơ xóa nhầm phần tử giao diện sau khi danh sách thay đổi.

Tôi chấp nhận phát hành trước E1 hoặc D3 nếu bản sửa đã sẵn sàng độc lập. Tôi phản đối biến cả năm thành điều kiện tiên quyết để bắt đầu bảo vệ account/epoch.

---

# C. Danh sách ưu tiên thống nhất

Thứ tự dưới đây phản ánh rủi ro đối với người dùng, khả năng mất dữ liệu, phạm vi ảnh hưởng và chi phí triển khai. Cột cuối phân biệt đồng thuận về vấn đề với bất đồng còn lại về cách giải quyết.

| # | Tên việc | Lý do xếp hạng | Công sức | Đồng thuận |
|---:|---|---|:---:|---|
| 1 | Ràng buộc tài khoản và epoch cho gửi, sửa, xóa và kết quả trả về | Ngăn thao tác bằng sai tài khoản và cập nhật nhầm lịch sử. | M | **Còn tranh luận.** Tôi giữ vị trí đầu tiên. |
| 2 | Bảo đảm proxy cho WebSocket và SOCKS5 | Vi phạm kỳ vọng riêng tư của người dùng đa tài khoản. | M | **Thống nhất** |
| 3 | Loại bỏ nội suy release note vào PowerShell | Rủi ro bảo mật có thể giảm bằng thay đổi nhỏ, độc lập. | S | **Thống nhất** |
| 4 | Sửa click tìm kiếm, thu hồi khi edit và xác nhận xóa | Ngăn gửi nhầm nội dung, tạo tin trùng và hiểu sai phạm vi xóa. | S–M | **Thống nhất** |
| 5 | Tách trạng thái long-poll khỏi đường chuyển tài khoản | Tránh chặn xử lý lệnh hàng chục giây và giảm race khi đổi phiên. | M | **Thống nhất** |
| 6 | Bảo đảm read point chỉ tiến | Tránh trạng thái chưa đọc xuất hiện lại sau ghi dữ liệu cũ. | S–M | **Thống nhất** |
| 7 | Sửa timeout tải tệp và bổ sung tiến độ, hủy tải | Lỗi có thể tái hiện theo điều kiện mạng và kích thước tệp. | M | **Thống nhất** |
| 8 | Sửa Telegram offset và đánh dấu đã xử lý | Ngăn mất tin chuyển tiếp sau lỗi tạm thời. | M | **Còn tranh luận.** Tôi đánh giá M vì phải xử lý retry và tính nhất quán cả batch. |
| 9 | FIFO gửi theo tài khoản và hội thoại | Bảo toàn thứ tự tin có URL, tin thường và tin trích dẫn. | M | **Thống nhất** |
| 10 | Hợp nhất auto-reply WS/HTTP, chống lặp | Khôi phục tính năng khi kết nối bình thường và giảm trả lời trùng. | M | **Thống nhất** |
| 11 | Hiển thị trạng thái kết nối độc lập | Giúp người dùng biết khi nào ứng dụng không nhận được tin. | S–M | **Thống nhất** |
| 12 | Chặn UPDATE dư thừa và migration trigger FTS | Giảm khuếch đại ghi SQLite trước khi tái cấu trúc persist. | S–M | **Thống nhất** |
| 13 | Đếm xung đột `msg_id` và kiểm thử bảo toàn dữ liệu | Xác minh rủi ro trước migration khóa chính tốn kém. | S | **Thống nhất** |
| 14 | Giới hạn thời gian drain GUI và gộp sự kiện nhận tin | Giữ giao diện phản hồi trong các đợt nhận nhiều tin. | M | **Còn tranh luận.** Tôi yêu cầu đo thêm backlog và giới hạn bộ nhớ khi cần. |
| 15 | Bổ sung Windows và Clippy cho CI pull request | Phát hiện lỗi đặc thù Windows trước khi đến giai đoạn phát hành. | S–M | **Thống nhất** |

**Nhóm sau Top 15:** migration schema có phiên bản, loại bỏ SQLite đồng bộ khỏi GUI, hợp nhất metadata hội thoại, compact DB an toàn, tối ưu LRU, giảm repaint Windows và mã hóa lịch sử theo mô hình đe dọa.

## Những điểm Claude sai về mặt thực tế hoặc kết luận quá mức

| Mục | Nội dung cần đính chính |
|---|---|
| A1 | WebSocket bỏ qua proxy ứng dụng là đúng. Khẳng định luôn lộ IP thực còn phụ thuộc định tuyến hệ điều hành và VPN. |
| A2 | Không phải mọi download đều chịu deadline 35 giây. History sync có timeout riêng 60 giây và backup cục bộ không đi qua HTTP. |
| A4 | Đã có kiểm tra `!m.is_outgoing` chống tự trả lời chính mình ở mức cơ bản. Vẫn thiếu cooldown, khử trùng và chống hai bot trả lời qua lại. |
| A6 | `touch` chạy cho tập texture được chạm đã khử trùng, không chạy cho toàn bộ texture trong cache mỗi frame. |
| A7 | Yêu cầu repaint sau 16 ms không chứng minh tốc độ thực tế luôn là 60 FPS. |
| A8 | JSON đã được ghi atomic riêng và SQLite có transaction. Điểm yếu là tính nhất quán giữa hai nơi lưu. |
| A9 | 512 MiB là giới hạn cho từng media, không phải tổng BLOB trong DB. Giới hạn tổng được kiểm tra theo archive là 20 GiB. Đã có bảo trì WAL định kỳ. |
| A12 | Repo đã có Windows test trong workflow release. Windows là nền tảng phát hành tự động mặc định, còn Linux và macOS có đường phát hành thủ công. |
| A13 | 128 là số khớp tiền tố `MessageStore::open` trong `src/`. Số vị trí gọi trực tiếp `MessageStore::open(` là 116. Guard theo đường dẫn không an toàn khi tái tạo DB. |
| A14 | Sửa định nghĩa trigger chưa đủ cho DB hiện hữu. Chưa có số đo chứng minh hai guard loại bỏ phần lớn tổng chi phí persist. |
| B1 | Va chạm ID đã được mô phỏng trong regression test backup. Điều chưa biết là tần suất va chạm thật trên đường nhận tin thông thường. |
| B2 | SQLCipher không mặc nhiên loại trừ FTS5 và backup. Có giới hạn cụ thể khi sao lưu giữa DB mã hóa và DB plaintext. |
| B3 | Frame budget không giới hạn lượng bộ nhớ hàng đợi. Bounded channel cũng không mặc nhiên gây deadlock. |
| B4 | Telegram offset cần xử lý cả `tgseen`, thứ tự batch và retry, nên đánh giá toàn bộ năm việc đều S là lạc quan. |

## Kết luận

Tôi thay đổi ba đánh giá lớn so với báo cáo trước của mình.

- **Hạ ưu tiên migration khóa chính `msg_id`**, đo xung đột và bảo toàn dữ liệu trước.
- **Hoãn mã hóa toàn bộ lịch sử**, giữ yêu cầu tài liệu hóa giới hạn bảo mật của App Lock.
- **Ưu tiên tối ưu UPDATE và trigger FTS** trước khi đầu tư dirty-set cấp từng tin nhắn.

Tôi vẫn giữ quan điểm **cách ly tài khoản và epoch là rủi ro correctness quan trọng nhất**. A5 càng củng cố kết luận này vì thời gian chuyển tài khoản kéo dài làm cửa sổ xảy ra race lớn hơn. Đây là việc cần giải quyết trước khi mở rộng hàng đợi gửi, auto-reply hoặc các tác vụ nền đa tài khoản.