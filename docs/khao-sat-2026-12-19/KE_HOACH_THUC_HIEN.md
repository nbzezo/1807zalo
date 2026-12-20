# Kế hoạch thực hiện sau khảo sát kiến trúc (bàn giao cho Opus 5.5)

Tài liệu này dành cho người (hoặc mô hình) sẽ trực tiếp sửa mã. Nó tự đứng được: không cần đọc lại cuộc trao đổi đã sinh ra nó. Nền tảng là [BAO_CAO.md](BAO_CAO.md) cùng thư mục; mã định danh phát hiện (K1, D2, A1, W1, U1...) trùng với báo cáo đó.

- Mã nguồn gốc: nhánh `main`, commit `eeb6e26` (v0.13.0). Số dòng đúng tại commit đó. **Trước khi sửa một chỗ, mở lại đoạn mã để xác nhận**; nếu mã đã khác mô tả, dừng và báo lại thay vì đoán.
- Nền tảng phát hành: chỉ Windows.
- Bản này (bản 2) đã qua một vòng Codex đối chiếu với mã. Các chỗ kế hoạch ban đầu sai đã được sửa; mục 7 ghi lại những gì đã đổi để người làm hiểu vì sao thiết kế có dạng hiện tại.
- Mức chi tiết: Đợt 1 tới từng bước và từng ca kiểm thử. Đợt 2 ở mức thiết kế và tiêu chí xong. Đợt 3 chỉ nêu hướng, vì phải đo trước.

## 0. Luật chơi bắt buộc

### 0.1. Quy tắc của kho (trích `AGENTS.md`)

1. Chú thích và dòng log trong Rust viết **tiếng Anh**. Chuỗi hiện cho người dùng viết **tiếng Việt**.
2. Kiểm thử hồi quy đặt trong `tests/`, **không** thêm `#[cfg(test)]` vào `src/`. Dùng SQLite `:memory:`. Không gọi mạng (kể cả `127.0.0.1`), không đọc `session.json` thật.
3. Không đổi luồng mã hóa/ký khi chưa có bằng chứng trong `docs/re-notes/`. Không log và không commit `session.json`, `*.db`, cookie, `zpw_sek`, `zpw_enk`, IMEI.
4. **Không `git commit`, không `git push` khi chưa được chủ dự án đồng ý rõ ràng.** Khi được đồng ý, chỉ đẩy lên `origin` (`nbzezo/1807zalo`).
5. `scripts/check_invariants.py` cấm: `.unwrap()`/`.expect()` trong giao diện, cỡ chữ và màu viết cứng trong `src/gui*`, thêm `#[allow(...)]` mới, `sleep` trong giao diện.

### 0.2. Lệnh kiểm tra (PowerShell)

```powershell
$env:CMAKE_POLICY_VERSION_MINIMUM = "3.5"
```

```powershell
python -B scripts/check_invariants.py
```

```powershell
cargo test --locked
```

```powershell
cargo clippy --all-targets -- -D warnings
```

Clippy hiện không nằm trong CI nên có thể đã có cảnh báo cũ. Mục tiêu của mỗi việc là **không thêm cảnh báo mới**.

### 0.3. Cách làm cho mỗi việc

1. Mở các tệp nêu ở "Hiện trạng", xác nhận mô tả còn đúng.
2. Viết kiểm thử hồi quy **trước**, thấy nó đỏ, rồi mới sửa.
3. Sửa đúng phạm vi. Không tiện tay tái cấu trúc.
4. Chạy ba lệnh ở 0.2. Chỉ tin kết quả lệnh.
5. Báo cáo theo mẫu ở mục 6.
6. **Nhánh:** việc không phụ thuộc việc khác thì tách từ `main`. Việc có phụ thuộc thì chờ việc trước được gộp vào `main` rồi mới tách; nếu phải làm trước khi gộp, tách chồng lên nhánh của việc trước và ghi rõ trong báo cáo.

### 0.4. Kiểm thử trong kho này: ba điều phải biết

- **Không dựng được `ZaloGuiApp` trong kiểm thử.** Hàm tạo đọc cấu hình và khởi động luồng nền (`src/gui.rs:3329-3346`, `3803-3810`). Mọi hành vi giao diện cần kiểm phải được **tách thành hàm thuần hoặc cấu trúc thuần** đặt trong một mô-đun `pub` của thư viện (`src/lib.rs`), rồi kiểm từ `tests/`. `src/gui/worker.rs` là `pub(crate)`: hàm cần kiểm không được nằm trong đó.
- **`:memory:` qua đường dẫn mở một DB mới mỗi lần.** Hàm nào nhận `db_path` rồi tự mở kết nối (ví dụ các hàm trong `src/scheduler.rs`, `store_jobs`) không kiểm được bằng `:memory:`. Cách làm: tách biến thể nhận `&rusqlite::Connection` chứa logic, hàm cũ chỉ còn mở kết nối rồi gọi biến thể đó. `MessageStore.conn` là trường công khai (`src/store.rs:351-353`).
- **Kiểm thử dò chuỗi trong mã nguồn** chỉ là lớp chặn bổ sung, không thay cho kiểm hành vi.

### 0.5. Lối tắt bị cấm

- Nới hoặc xóa kiểm thử đang có để qua. Đặc biệt `tests/startup_history_regressions.rs` và `tests/fts_search_and_unread_regressions.rs` phải xanh nguyên trạng.
- Thêm `#[allow(...)]`, `unwrap()`, `expect()` để qua công cụ kiểm tra.
- Dùng `Option<AccountStamp>` hoặc `Default` để né việc phải đóng dấu ở mọi nơi dựng lệnh.
- Bọc lỗi bằng `let _ =` ở những chỗ tài liệu này yêu cầu xử lý kết quả.
- Sửa `vendor/`, `crates/`, hoặc thuật toán trong `param_cipher.rs`, `sync_v2_crypto.rs`, phần ký/mã hóa của `session.rs`.
- Đổi nội dung gói tin gửi lên máy chủ Zalo (tên trường, giá trị) khi việc không yêu cầu.

### 0.6. Phối hợp với Codex

Trước khi viết mã cho **T1**, **T7** và **T10b**, viết thiết kế nửa trang rồi nhờ Codex phản biện ở chế độ chỉ đọc:

```powershell
codex exec -s read-only "<mô tả thiết kế + câu hỏi phản biện>"
```

Việc hàng loạt có đặc tả rõ (đóng dấu `origin` ở các nơi dựng lệnh sau khi kiểu đã chốt, viết test theo mẫu) có thể giao Codex; khi giao phải ghi rõ các lối tắt bị cấm ở 0.5.

## 1. Thứ tự và phụ thuộc

| Thứ tự | Việc | Phát hiện | Công sức | Phụ thuộc |
|---|---|---|---|---|
| 1 | T0 – Lấy mốc kiểm tra | — | 1 giờ | — |
| 2 | T5 – Thông báo cập nhật dùng đường an toàn sẵn có | A9 | S | — |
| 3 | T6 – Lọc dữ liệu nhạy cảm khỏi log và lỗi | A10 | S–M | — |
| 4 | T2 – Chuyển hội thoại từ kết quả tìm kiếm giữ nháp | U1 | S–M | — |
| 5 | T4 – Mốc đã đọc chỉ tiến | D2 | M | — |
| 6 | N1 – `store_jobs` trả kết quả về nơi gọi | hạ tầng | S | — |
| 7 | N2 – `AccountStamp` và ảnh chụp tài khoản nhất quán | hạ tầng (K1) | S | — |
| 8 | T8 – Gom hàm xóa trạng thái theo tài khoản | K5 | M | — |
| 9 | T9 – Bỏ mở DB mỗi khung hình | D3 | S–M | N1, N2, T8 |
| 10 | T3 – Sửa tin dừng khi thu hồi lỗi | W1 | M | N2 |
| 11 | T1 – Ràng buộc tài khoản cho lệnh có tác dụng phụ | K1 | L | N2, T3, T8 |
| 12 | T7 – Chuyển tài khoản không chờ long-poll | K2 | M | T1 (phần 1) |
| 13 | T10a – Xóa hội thoại: đúng câu chữ, có kết quả, nguyên tử | W2, D4 | M | N1, T1 (phần 4) |
| 14 | T10b – Xóa hội thoại: dọn dữ liệu liên quan | D4 | M | T10a (câu 2, 6, 7 ở mục 5 đã được chủ dự án chốt) |

T5, T6, T2, T4, N1, N2, T8 độc lập với nhau. Nếu có hai phiên song song: một phiên làm N2 → T3 → T1, phiên kia làm T5, T6, T2, T4, N1, T8, T9. Hai phiên không được cùng sửa `src/gui.rs` phần `check_events` trong cùng thời điểm; phiên thứ hai chờ phiên thứ nhất gộp xong.

Ước lượng cả đợt: 3 đến 4 tuần cho một người.

---

## 2. Đợt 1 – Đúng tài khoản, không mất dữ liệu

### T0. Lấy mốc kiểm tra

Chạy ba lệnh ở 0.2 trên `main` nguyên trạng, ghi số test đạt và số cảnh báo Clippy. Nếu `cargo test` đỏ sẵn, dừng và báo.

---

### T5. Thông báo cập nhật dùng đường an toàn sẵn có (A9, phần nhỏ)

**Nhánh:** `fix/updater-toast-no-interpolation`

**Hiện trạng.** `src/updater.rs:860-890` tự dựng lệnh PowerShell bằng `format!`, ghép nội dung thông báo vào trong dấu nháy đơn và chỉ thoát ký tự `'`. Nội dung lấy từ ghi chú phát hành trên GitHub (`updater.rs:712-718`, `823-826`); tiêu đề là hằng số. PowerShell còn coi `‘` và `’` là dấu nháy đơn.

Trong khi đó `src/os_notify.rs:76-106` **đã có sẵn** cách làm đúng: lệnh là hằng số, dữ liệu truyền qua biến môi trường `CTDOZLITE_NOTIFY_TITLE` / `CTDOZLITE_NOTIFY_BODY`, kèm chú thích giải thích lý do.

**Cách làm.**

1. Cho `updater.rs` gọi hàm gửi thông báo của `os_notify` thay cho khối PowerShell riêng. Xóa `esc_title`, `esc_body` và khối `format!`.
2. Thêm vào `os_notify.rs` một hàm thuần, công khai, không phụ thuộc nền tảng: `pub fn sanitize_notification_text(s: &str, max_chars: usize) -> String` (bỏ ký tự điều khiển, cắt theo ký tự chứ không theo byte). Áp cho cả tiêu đề (64) và nội dung (256) ở mọi lời gọi đi qua `os_notify`.
3. Rà `rg "Command::new\(\"powershell\"" src` và `rg "Command::new\(\"cmd\"" src`. Lập bảng: chỗ nào ghép dữ liệu ngoài (từ mạng, tên người gửi, nội dung tin) vào chuỗi lệnh. Chỗ nào còn ghép thì sửa theo cùng cách; chỗ chỉ ghép đường dẫn nội bộ thì ghi lại, không sửa.

**Kiểm thử** (`tests/notification_text_regressions.rs`).

- `sanitize_notification_text`: bỏ `\n`, `\r`, `\0`, `\u{1b}`; cắt đúng số ký tự với chuỗi tiếng Việt có dấu và emoji; giữ nguyên `'`, `‘`, `’`, `$(`, `` ` `` (chúng vô hại khi đi qua biến môi trường).
- Lớp chặn: nội dung `src/updater.rs` không còn chứa `BalloonTipText = '`.

**Xong khi:** kiểm thử xanh; `updater.rs` không còn tự dựng lệnh PowerShell.

**Ngoài phạm vi:** ký số bản cập nhật (E8, Đợt 2).

---

### T6. Lọc dữ liệu nhạy cảm khỏi log và lỗi (A10)

**Nhánh:** `fix/redact-ws-trace-and-bridge-logs`

**Hiện trạng.** Dữ liệu nhạy cảm không chỉ lọt qua `trace()` mà còn qua **chuỗi lỗi** và **lý do đóng kết nối**, những thứ sau đó được ghi log ở nơi khác.

- `src/socket.rs:696-703`: `trace()` in stderr khi `ZCALL_WS_TRACE=1`.
- `src/socket.rs:1133-1139`: header phản hồi bắt tay được đưa vào chuỗi lỗi/dò vết.
- `src/socket.rs:1201`, `1210-1233`: nội dung gói (kể cả gói xác thực) được in 300 ký tự đầu; `return Err(anyhow!("auth rejected: {text}"))` mang nguyên văn nội dung.
- `src/socket.rs:1074-1092`: lý do đóng được chuyển tiếp tới `log_sync`.
- `src/session.rs:1344-1356`, `1712-1735`: URL, thân yêu cầu và phản hồi được truyền nguyên văn vào logger; `src/logger.rs:94-105` có đường ghi dump.
- `src/tg_bridge.rs:123` dựng URL chứa token bot; lỗi `reqwest` (có kèm URL) được in ở `tg_bridge.rs:219`, `557`, `715`. `TgClient` có `#[derive(Debug)]` với trường `token` (`tg_bridge.rs:100-119`).

**Cách làm.**

1. Trong `socket.rs`, thêm các hàm thuần **công khai**:
   - `pub fn redacted_envelope_summary(envelope: &serde_json::Value) -> String`: chỉ gồm `cmd`, `sub_cmd`, `encrypt`, `error_code` và độ dài; không có giá trị trường nào khác.
   - `pub fn redacted_header_names(names: impl Iterator<Item = String>) -> String`: chỉ tên header.
   - `pub fn redacted_auth_rejection(body: &str) -> String`: mã lỗi (nếu phân tích được) và độ dài.
2. Dùng ba hàm này **tại nơi dựng chuỗi lỗi và lý do đóng** (các dòng nêu trên), không chỉ tại `trace()`. Sau thay đổi, không chuỗi lỗi nào do `socket.rs` tạo ra chứa nội dung gói hay giá trị header.
3. Trong `session.rs`: tại hai khối nêu trên, ghi log theo dạng `phương thức + host + đường dẫn (không query) + mã trạng thái + độ dài`. Query của các API này chứa tham số đã mã hóa và khóa phiên; không ghi. Xem đường dump của logger: nếu dump chỉ bật bằng cờ gỡ lỗi rõ ràng thì giữ, thêm một dòng cảnh báo tiếng Anh ở đầu tệp dump rằng tệp chứa dữ liệu phiên; nếu dump có thể bật ngầm thì báo lại, không tự quyết.
4. Trong `tg_bridge.rs`: mọi lỗi `reqwest` đi qua `.map_err(|e| e.without_url())` (hàm có trong `reqwest` 0.12.28). Thay `derive(Debug)` của `TgClient` bằng `impl Debug` thủ công in `token: "<redacted>"`.

**Kiểm thử** (`tests/log_redaction_regressions.rs`), hoàn toàn ngoại tuyến.

- `redacted_envelope_summary` với gói mẫu có `"zpw_sek":"SECRET123"`, `"cookie":"zpsid=ABC"`: kết quả không chứa `SECRET123`, `ABC`, `zpw_sek`.
- `redacted_auth_rejection` với thân chứa chuỗi bí mật giả: không chứa chuỗi đó.
- `format!("{:?}", TgClient::new(<token giả "123:ABC">, ...))` không chứa `123:ABC`. Dùng `TgClient::new`; không dựng bằng cú pháp cấu trúc vì có trường riêng tư.
- Lỗi `reqwest` không cần mạng: dựng yêu cầu với URL sai định dạng qua `.build()` để lấy `reqwest::Error`, gắn URL giả bằng `.with_url(...)`, đưa qua hàm chuẩn hóa lỗi của bridge, khẳng định chuỗi kết quả không chứa `/bot123:ABC/`. **Không** mở socket, kể cả tới cổng đóng.

**Xong khi:** kiểm thử xanh; báo cáo có bảng các điểm ghi log đã rà và kết luận từng điểm.

---

### T2. Chuyển hội thoại từ kết quả tìm kiếm phải giữ nháp (U1)

**Nhánh:** `fix/search-hit-keeps-draft`

**Hiện trạng.**

- `src/gui/workspace.rs:2982-2987`: bấm một kết quả "tin nhắn khớp" gán thẳng `self.selected_thread_index = idx`. Đường bấm hội thoại thông thường (`workspace.rs:3005-3008`) gọi `switch_thread_with_draft` (`src/gui.rs:4796-4824`): lưu nháp cũ, nạp nháp mới, hủy trạng thái đang sửa tin.
- `idx` trong kết quả tìm kiếm **không** chắc còn đúng: danh sách kết quả được nhớ đệm tới 500 ms, dấu vân tay chỉ xét 64 hội thoại đầu (`workspace.rs:1791-1806`, `1829-1839`, `2002-2011`, `2948`). Danh sách hội thoại có thể đã đổi thứ tự giữa lúc dựng kết quả và lúc bấm.
- Có những chỗ khác chuyển hội thoại **sau khi chèn phần tử vào đầu danh sách** (`workspace.rs:6215-6235`; `src/gui/modals.rs:2802-2804`, `12069-12087`). Ở các chỗ này chỉ số của hội thoại cũ đã bị dịch đi; gọi `switch_thread_with_draft(0)` một cách máy móc sẽ lưu nháp vào **sai** hội thoại, vì hàm tìm hội thoại cũ qua `self.selected_thread_index` (`gui.rs:4800-4804`).

**Cách làm.**

1. Thêm hàm chuyển theo **ID**: `fn switch_to_thread_id(&mut self, old_tid: &str, new_tid: &str)`. Nó lưu nháp cho `old_tid` (không tra qua chỉ số), tìm vị trí hiện tại của `new_tid`, đặt chỉ số, nạp nháp của `new_tid`, và làm các việc còn lại như `switch_thread_with_draft`. `switch_thread_with_draft(new_index)` trở thành lớp vỏ mỏng: lấy ID cũ và ID mới rồi gọi hàm này.
2. Kết quả tìm kiếm mang theo **ID hội thoại** thay cho (hoặc kèm) chỉ số. Khi bấm: tra lại vị trí theo ID tại thời điểm bấm; không tìm thấy thì không làm gì. Kiểm lại quy tắc hội thoại ẩn có khóa: nếu hội thoại đích đang ẩn và chưa mở khóa, đi theo đúng đường mà cách bấm thông thường đang đi.
3. Ở ba chỗ chèn vào đầu danh sách: lấy ID hội thoại đang chọn **trước khi** chèn, rồi gọi `switch_to_thread_id(old_tid, new_tid)` sau khi chèn.
4. Rà mọi chỗ gán `self.selected_thread_index` trong `src/gui*`. Lập bảng ba cột: vị trí; là "người dùng chuyển hội thoại" hay "chỉnh chỉ số sau khi danh sách đổi"; đã qua hàm chuyển chưa. Chỉ sửa loại thứ nhất.

**Kiểm thử** (`tests/thread_switch_draft_regressions.rs`). Tách phần xử lý nháp thành hàm/cấu trúc thuần trong một mô-đun công khai (gợi ý `src/thread_draft.rs`), được `switch_to_thread_id` dùng thật. Đọc `save_current_draft`, `load_draft_for`, `clear_draft` (`gui.rs:4616-4648`) để giữ đúng hành vi ghi DB hiện có. Ca kiểm:

- A có nội dung đang soạn, sang B chưa có nháp → ô nhập rỗng, nháp A được giữ.
- B đã có nháp → ô nhập là nháp của B.
- Đang sửa một tin ở A (có nháp gốc trong `EditingMessage.draft`) rồi sang B → nháp gốc của A được giữ, trạng thái sửa bị hủy.
- Chèn hội thoại mới vào đầu danh sách rồi chuyển → nháp được lưu cho đúng ID hội thoại cũ.
- ID đích không còn trong danh sách → không đổi gì.
- Lớp chặn: khối `clicked_msg_hit` không còn gán trực tiếp `selected_thread_index`.

**Xong khi:** kiểm thử xanh; thử tay: soạn dở ở A, tìm một từ, bấm kết quả ở B, ô nhập trống; quay lại A, nháp còn nguyên.

---

### T4. Mốc đã đọc chỉ được tiến (D2)

**Nhánh:** `fix/monotonic-read-point`

**Hiện trạng.**

- RAM: `UnreadState::advance_seen` (`src/unread.rs:107-121`) chỉ nhận mốc dạng số và chỉ tiến, dùng `compare_ids` (`unread.rs:36-39`). Nhưng khi mốc cũ **không phải số** và mốc mới là số, `compare_ids` trả `None` nên mốc mới bị bỏ qua.
- Giao diện cố ý dùng ID không phải số làm mốc khi hội thoại chưa có ID số nào: `advance_thread_read_point` (`src/gui.rs:11815-11829`). Kiểm thử hiện có `tests/startup_history_regressions.rs:76-109` ghi và đọc lại mốc `"fixture-1"`. **Không được chặn mốc không phải số.**
- DB: `set_thread_read` (`src/store.rs:3360-3365`) ghi đè vô điều kiện. Câu SQL dùng chung nằm ở `upsert_thread_on_conn` (`store.rs:3249-3259`, phần `last_read_msg_id` ở `3331-3335`), được gọi cả từ `upsert_sync_batch` vốn đã ở trong một transaction (`store.rs:3493-3496`), và từ đường nạp lại (`store.rs:5049-5067`, `5095-5100`).
- Giao diện tạo một luồng hệ điều hành mới cho mỗi lần ghi (`gui.rs:5569-5573`, `6267-6277`; `src/gui/workspace.rs:3026-3034`), nên hai lần ghi có thể xong ngược thứ tự.
- Không có đường hợp lệ nào cần **lùi** mốc: "đánh dấu chưa đọc" thủ công dùng cờ và API riêng (`workspace.rs:3161-3168`, `src/chat.rs:12044-12066`).

**Quy tắc hợp nhất (một nguồn duy nhất).** Thêm vào `src/unread.rs`:

```rust
/// Returns the read point to keep when `new` arrives while `old` is stored.
pub fn merged_read_point<'a>(old: Option<&'a str>, new: &'a str) -> Option<&'a str>
```

| Mốc cũ | Mốc mới | Giữ |
|---|---|---|
| bất kỳ | rỗng | cũ |
| không có / rỗng | bất kỳ (kể cả không phải số) | mới |
| số | số | cái lớn hơn theo `compare_ids`; bằng nhau giữ cũ |
| số | không phải số | cũ |
| không phải số | số | mới |
| không phải số | không phải số | mới (không so được; giữ hành vi hiện tại) |

**Cách làm.**

1. `advance_seen` dùng `merged_read_point` cho trường hợp "cũ không phải số, mới là số" (hiện bị bỏ qua). Giữ nguyên việc `advance_seen` từ chối mốc mới không phải số; đường dự phòng trong `advance_thread_read_point` vẫn tự đặt như hiện nay.
2. DB: thực hiện quy tắc **trong một câu SQL** để không cần mở transaction mới (tránh transaction lồng trong `upsert_sync_batch`) và để nguyên tử giữa các kết nối. Viết một hằng chuỗi SQL dùng chung cho cả `set_thread_read` và `upsert_thread_on_conn`, dạng `CASE`:
   - "là số" = `x != '' AND x NOT GLOB '*[^0-9]*'`;
   - so sánh số = so `length(ltrim(x,'0'))` trước, rồi so `ltrim(x,'0')`.
   Không dùng hàm SQL tự đăng ký (tính năng `functions` của `rusqlite` không bật).
3. Lưu giá trị **như nhận được**, không chuẩn hóa. ID thật của Zalo không có số 0 ở đầu; `list_unread_threads` (`store.rs:3378-3398`) so độ dài chuỗi và **không** sửa trong việc này.
4. Thay ba chỗ `std::thread::spawn` bằng `crate::store_jobs::shared().submit(...)` (mẫu dùng ở `gui.rs:4646`, `6599`).

**Kiểm thử** (`tests/read_point_regressions.rs`, DB `:memory:`).

- Một **bảng ca chung** (đủ sáu dòng ở trên, cộng: `100`→`90`, `90`→`100`, `999`→`1000`, `1000`→`999`, `local_abc`→`100`, `100`→`local_abc`, không có→`fixture-1`). Chạy bảng này qua **cả** `merged_read_point` **lẫn** `set_thread_read` rồi đọc lại; hai kết quả phải trùng nhau. Đây là cách bảo đảm Rust và SQL không lệch.
- `upsert_thread` với mốc cũ hơn không làm lùi mốc đang có; với mốc rỗng không xóa mốc đang có.
- `upsert_sync_batch` chứa một hội thoại có mốc cũ hơn: không lỗi transaction, mốc không lùi.
- `advance_seen("100")` khi `last_seen_id = Some("local_abc")` → thành `100`.

**Xong khi:** kiểm thử mới xanh; `tests/startup_history_regressions.rs` và `tests/fts_search_and_unread_regressions.rs` xanh **không sửa**; không còn `thread::spawn` bao `set_thread_read`.

---

### N1. `store_jobs` trả kết quả về nơi gọi (hạ tầng)

**Nhánh:** `feat/store-jobs-reply`

**Hiện trạng.** `StoreJobs::submit` (`src/store_jobs.rs:56-69`) trả `()`. Nếu mở DB lỗi thì closure **không chạy**; nếu hàng đợi đã đóng thì chỉ ghi log. Nơi gọi nào chờ kết quả qua sự kiện do closure tự gửi sẽ kẹt mãi.

**Cách làm.** Thêm (không đổi `submit` cũ):

```rust
pub fn submit_with_reply<T: Send + 'static>(
    &self,
    db: String,
    label: &'static str,
    work: impl FnOnce(&mut MessageStore) -> anyhow::Result<T> + Send + 'static,
    reply: impl FnOnce(anyhow::Result<T>) + Send + 'static,
)
```

`reply` được gọi **đúng một lần trong mọi trường hợp**: không đưa được vào hàng đợi, mở DB lỗi, `work` trả lỗi, `work` thành công. Nơi gọi ở giao diện dùng `reply` để gửi `GuiEvent` và `request_repaint()`.

**Kiểm thử** (`tests/store_jobs_reply_regressions.rs`). `store_jobs` mở DB theo đường dẫn nên dùng tệp tạm (`tempfile` đã có trong dev-dependencies):

- Thành công → `reply(Ok(v))`.
- `work` trả lỗi → `reply(Err)`.
- Đường dẫn DB không mở được (thư mục không tồn tại) → `reply(Err)`, `work` không chạy.
- Thứ tự: hai việc nối tiếp nhận `reply` theo đúng thứ tự gửi.

---

### N2. `AccountStamp` và ảnh chụp tài khoản nhất quán (hạ tầng)

**Nhánh:** `feat/account-stamp`

**Hiện trạng.** `account_manager::active_uin()` và `account_epoch()` là hai lần đọc rời (`src/account_manager.rs:158-175`). `set_active_uin` chỉ tăng epoch **khi UIN thực sự đổi**: A→B→A tăng hai lần; đăng nhập lại cùng một UIN **không** tăng. `chat::matches_account_activation` (`src/chat.rs:15013`) và `session_matches_activation` (`src/gui/worker.rs:1426-1435`) đã tồn tại. Một số biến thể `WorkerCmd` đã mang cặp `uin` + `activation_gen` rời (`worker.rs:975-1005`).

**Cách làm.**

1. Trong `src/account_manager.rs` (mô-đun công khai):

```rust
/// Identity of the account activation that originated a side-effecting action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountStamp { pub uin: String, pub epoch: u64 }

impl AccountStamp {
    pub fn new(uin: impl Into<String>, epoch: u64) -> Self;
    /// Pure check; false when either uin is empty.
    pub fn matches(&self, active_uin: &str, active_epoch: u64) -> bool;
}

/// Reads uin and epoch under the same lock so the pair is consistent.
pub fn active_stamp() -> AccountStamp;
```

   `active_stamp` đọc epoch trong khi đang giữ khóa đọc của `ACTIVE_UIN` (epoch chỉ đổi khi đang giữ khóa ghi của nó), nên cặp giá trị nhất quán.
2. `session_matches_activation` nhận `&AccountStamp` (giữ hàm cũ làm lớp vỏ nếu có nhiều nơi gọi).
3. Chưa đóng dấu lệnh nào trong việc này; đó là T1 và T3.

**Kiểm thử** (`tests/account_stamp_regressions.rs`): khớp; khác UIN; khác epoch; UIN rỗng ở một phía; mô phỏng A→B→A (cùng UIN, epoch lớn hơn) **không** khớp.

**Ghi chú thiết kế.** Đăng nhập lại cùng UIN không đổi epoch, nên dấu cũ vẫn khớp. Điều này chấp nhận được: vẫn là cùng một tài khoản; phiên cũ nếu hết hạn sẽ bị máy chủ từ chối.

---

### T8. Gom hàm xóa trạng thái theo tài khoản (K5, bước nhỏ)

**Nhánh:** `refactor/reset-account-scoped-state`

**Hiện trạng.** Trạng thái gắn với tài khoản được xóa bằng các khối chép tay ở nhiều nơi trong `src/gui.rs`: `LoginSuccess` (khoảng 5951-6005), `LocalDataWiped` (khoảng 6648-6690), `AccountSwitched` (khoảng 6712-6800), đăng xuất và "bắt đầu thêm tài khoản" (khoảng 5462-5508, 6018-6042, 11460-11515). `LoginSuccess` còn được phát khi **làm mới cùng một UIN** (`src/gui/worker.rs:4582-4586`), trường hợp này không được xóa nháp.

Có những trường mà **mọi** khối đều quên, ví dụ: tệp đính kèm đang chờ gửi, trạng thái đang sửa tin, hộp chuyển tiếp, hộp xác nhận xóa, danh sách hội thoại ẩn đã mở khóa (`gui.rs:3035`, `3093`, `3201`, `5173-5188`, `5274-5282`; `src/gui/workspace.rs:10241-10261`). Chỉ lấy hợp của các khối hiện có sẽ bỏ sót chúng.

**Cách làm.**

1. **Kiểm kê từ toàn bộ cấu trúc** `ZaloGuiApp` (`gui.rs:2860-3279`, khoảng 314 trường), không phải từ các khối xóa. Với mỗi trường, phân loại: (a) dữ liệu của một tài khoản; (b) trạng thái giao diện đang trỏ vào dữ liệu của một tài khoản (hộp thoại đang mở, lựa chọn, tệp chờ gửi); (c) toàn cục (cài đặt, chủ đề, cửa sổ). Đưa bảng phân loại vào báo cáo.
2. Định nghĩa rõ các tình huống: `IdentityChanged` (đổi tài khoản, đăng nhập tài khoản khác), `SignedOut`, `LocalDataWiped`, `SameAccountRefresh`. Viết `fn reset_account_scoped_state(&mut self, why: ResetKind)`. `SameAccountRefresh` **không** xóa nháp, ô soạn, tệp chờ gửi.
3. Thay mọi khối chép tay bằng lời gọi hàm. Trường loại (a) và (b) mà trước đây bị quên: thêm vào hàm và **liệt kê trong báo cáo** là thay đổi hành vi.
4. Không đổi thứ tự các thao tác có tác dụng phụ (gửi lệnh cho worker, đổi `user_uin`, `active_account_epoch`).

**Kiểm thử** (`tests/account_reset_regressions.rs`).

- Đưa `ResetKind` và hàm quyết định "tình huống này xóa những nhóm nào" ra mô-đun công khai dưới dạng thuần, kiểm bảng: `SameAccountRefresh` không xóa nhóm nháp; ba tình huống còn lại xóa đủ.
- Lớp chặn: các nhánh nêu trên gọi `reset_account_scoped_state`; trong `check_events` không còn khối nào tự `.clear()` hàng loạt các bộ nhớ đệm đã kiểm kê.

**Xong khi:** kiểm thử xanh; báo cáo có bảng phân loại và danh sách trường mới được xóa.

---

### T9. Bỏ lần mở cơ sở dữ liệu ở mỗi khung hình (D3, phần nhỏ)

**Nhánh:** `fix/no-db-open-per-frame-privacy-toggle`. Cần N1, N2, T8.

**Hiện trạng.** `src/gui/workspace.rs:4694-4740`, mục "Workspace nhóm" trong ngăn thông tin nhóm. Mỗi khung hình khi mục đang mở:

```rust
let stored = crate::store::MessageStore::open(&dbp)
    .map(|st| crate::thread_script::privacy_allowed(&st, &ws_id))
    .unwrap_or(false);
```

Nếu luồng nền đang ghi, giao diện có thể đứng tới 5 giây (`busy_timeout`, `src/store.rs:641`). Chú thích tại chỗ nêu yêu cầu an toàn: mặc định TẮT, ghi DB xong mới lật giao diện. Quyền này còn có thể bị đổi từ ngoài giao diện: API cục bộ (`src/api_mcp.rs:1142-1151`) và TUI (`src/tui.rs:1460-1471`). Nơi **thi hành** quyền đọc thẳng DB và từ chối khi lỗi (`src/thread_script.rs:131-135`, `src/group_llm.rs:91`, `src/agent.rs:219`); giữ nguyên điều đó.

**Cách làm.**

1. Trạng thái hiển thị theo hội thoại:

```rust
enum PrivacyFlagView {
    Loading,
    Known(bool),
    Saving { previous: bool, target: bool },
    Failed,            // could not read; shown as off + disabled, with a retry
}
```

   Lưu trong `HashMap<String, (PrivacyFlagView, u64 /*request seq*/)>`.
2. Khi mục được vẽ mà chưa có khóa, **hoặc** khi người dùng mở lại ngăn/mục (để bắt thay đổi từ MCP/TUI): đặt `Loading`, tăng số thứ tự, gửi việc đọc qua `store_jobs::shared().submit_with_reply` (N1). Kết quả về qua một `GuiEvent` mang `AccountStamp` (N2), `thread_id`, số thứ tự. Bỏ qua sự kiện nếu dấu tài khoản không khớp hoặc số thứ tự không phải mới nhất. Lỗi đọc → `Failed`.
3. Vẽ: `Loading`, `Saving`, `Failed` → ô chọn **không bấm được**. `Loading` và `Failed` hiện ở trạng thái tắt. `Saving` hiện giá trị `previous` (chưa lật).
4. Khi bấm: chuyển sang `Saving`, gửi việc ghi (kèm `push_script_log` như hiện tại) qua `submit_with_reply`. Thành công → `Known(target)`. Thất bại → hiện `show_error_toast(format!("Lỗi lưu quyền riêng tư: {e}"), None)` rồi **đọc lại từ DB** (quay về `Loading`); không tự suy ra giá trị.
5. Xóa bảng trạng thái này trong `reset_account_scoped_state` (T8), với mọi `ResetKind` trừ `SameAccountRefresh`.

**Kiểm thử** (`tests/group_privacy_toggle_regressions.rs`).

- Máy trạng thái thuần (đặt trong mô-đun công khai): các chuyển tiếp ở trên; kết quả có số thứ tự cũ bị bỏ; kết quả khác dấu tài khoản bị bỏ; lỗi ghi dẫn về `Loading` chứ không về `Known(target)`.
- Hàm thuần "trạng thái → (giá trị hiển thị, có bấm được không)".
- Với DB `:memory:`: `privacy_allowed` mặc định `false`; sau khi ghi `true` là `true` (nếu chưa có kiểm thử tương đương).
- Lớp chặn: khối "Workspace nhóm" trong `workspace.rs` không còn `MessageStore::open`.

---

### T3. Sửa tin phải dừng khi thu hồi tin cũ thất bại (W1)

**Nhánh:** `fix/edit-stops-on-recall-failure`. Cần N2.

**Hiện trạng.**

- `WorkerCmd::EditMessageCommit` (`src/gui/worker.rs:6677-6740`): thu hồi tin cũ rồi gửi tin mới; kết quả thu hồi bị bỏ (`let _ = crate::chat::recall_message(...)`).
- Quy tắc hiện tại "ID rỗng hoặc bắt đầu bằng `out_`/`local_` thì bỏ qua thu hồi và gửi luôn" (`worker.rs:6692-6699`) **có thể tạo tin trùng**: một tin `out_...` có thể đã tới máy chủ nhưng chưa nhận được ID, hoặc đang ở trạng thái chưa rõ (`src/outgoing.rs:29-35`, `50-56`; `src/chat.rs:770-796`).
- Nhánh `RecallMessage` ngay phía trên (`worker.rs:6622-6676`) đã có cách phân loại kết quả thu hồi và đường cập nhật "đã thu hồi" cho RAM và DB (`worker.rs:6637-6655`, `chat.rs:272-278`).
- Phía giao diện (`src/gui/workspace.rs:8532-8545`, `10263-10300`): khi bắt đầu sửa, nội dung đang soạn được cất vào `EditingMessage.draft`; khi xác nhận sửa, `EditingMessage` bị lấy ra và nháp gốc được trả lại ô soạn. Nếu gửi lệnh vào kênh thất bại (`workspace.rs:10292-10300`), nội dung sửa mất mà giao diện vẫn báo đang lưu.
- `show_error_toast` nhận hai tham số: `show_error_toast(message, None)` (`src/gui.rs:11610`).

**Cách làm.**

1. **Chặn sửa khi chưa có định danh thu hồi đáng tin.** Hàm thuần công khai trong `src/outgoing.rs`:

```rust
pub fn can_edit(message: &ChatMessage) -> bool   // has a server id and is not unconfirmed
```

   Giao diện không hiện mục "Sửa" khi `can_edit` sai. Worker kiểm lại; nếu sai thì trả `EditFailed` với giai đoạn `NotEditable`. Bỏ hẳn nhánh "bỏ qua thu hồi rồi gửi luôn".
2. Sự kiện mới:

```rust
GuiEvent::EditFailed {
    origin: AccountStamp,
    thread_id: String,
    old_msg_id: String,
    new_text: String,
    stage: EditFailStage,     // NotEditable | RecallFailed | ResendFailed
    reason: String,
}
```

   `EditMessageCommit` và `MessageEdited` cũng mang `origin` (đóng dấu ở giao diện từ `self.user_uin`, `self.active_account_epoch`). Phần kiểm dấu phía worker cho lệnh này thuộc T1; ở đây chỉ cần mang trường đi và lọc sự kiện về theo dấu.
3. Worker:
   - Thu hồi thất bại (`Err`, hoặc `Ok` có mã lỗi qua `resp_error_code`) → **không gửi tin mới**; phát `EditFailed { stage: RecallFailed }`.
   - Thu hồi thành công, gửi mới thất bại → trước hết cập nhật tin cũ thành "đã thu hồi" bằng **đúng đường mà `RecallMessage` dùng** (RAM và DB), rồi phát `EditFailed { stage: ResendFailed }`.
4. Giao diện khi nhận `EditFailed` (sau khi lọc theo `origin`):
   - Nếu đang ở đúng hội thoại và không đang sửa tin khác: với `RecallFailed`/`NotEditable`, **vào lại chế độ sửa** cho tin đó với `new_text` điền sẵn, cất nội dung ô soạn hiện tại vào `EditingMessage.draft` như khi bắt đầu sửa bình thường. Với `ResendFailed` (tin cũ đã bị thu hồi, không còn gì để sửa): đặt `new_text` vào ô soạn nếu ô đang trống; nếu không trống thì nối `new_text` sau một dòng trống.
   - Nếu đang ở hội thoại khác: ghi `new_text` vào nháp của hội thoại gốc qua đúng API nháp (RAM và DB nhất quán, xem `gui.rs:4616-4648`); nháp đang có nội dung thì nối sau một dòng trống.
   - Thông báo (đều qua `show_error_toast(..., None)`):
     - `NotEditable`: `"Chưa thể sửa tin này vì máy chủ chưa xác nhận đã nhận tin."`
     - `RecallFailed`: `"Không sửa được tin nhắn vì thu hồi tin cũ thất bại. Nội dung mới vẫn được giữ lại."`
     - `ResendFailed`: `"Đã thu hồi tin cũ nhưng gửi nội dung mới thất bại. Nội dung mới đã được giữ lại trong ô soạn."`
5. Gửi lệnh vào kênh thất bại: không báo "đang lưu"; giữ nguyên chế độ sửa với nội dung người dùng vừa nhập và hiện `"Chưa gửi được yêu cầu sửa tin. Vui lòng thử lại."`
6. Thêm `EditFailed` vào `changes_message_data` (`gui.rs:2455-2476`) cho giai đoạn `ResendFailed`.

**Kiểm thử** (`tests/edit_message_regressions.rs`).

- `can_edit`: tin có ID máy chủ và đã xác nhận → đúng; ID rỗng, `out_...`, `local_...`, trạng thái đang gửi/chưa rõ/thất bại → sai.
- Hàm thuần quyết định bước sau thu hồi: thu hồi OK → gửi thay thế; mã lỗi → dừng; lỗi mạng → dừng.
- Hàm thuần xử lý nội dung khi lỗi (dùng mô-đun nháp tách ở T2 nếu đã có): ba giai đoạn × (cùng hội thoại, ô trống / cùng hội thoại, ô có nội dung / khác hội thoại, nháp trống / khác hội thoại, nháp có nội dung). Khẳng định không nội dung nào bị mất: nháp gốc, nội dung sửa, nội dung người dùng vừa gõ.
- Lớp chặn: nhánh `EditMessageCommit` không còn `let _ =` trước `recall_message`.

**Cần người kiểm tay:** hành vi với máy chủ thật (tin quá hạn thu hồi). Ghi rõ trong báo cáo là chưa kiểm.

---

### T1. Ràng buộc tài khoản cho mọi lệnh có tác dụng phụ (K1)

**Nhánh:** `fix/account-bound-side-effects` (bốn phần, mỗi phần một lần gộp). Cần N2, T3, T8. **Viết thiết kế và cho Codex phản biện trước khi viết mã.**

**Hiện trạng.**

- Lệnh gửi không mang danh tính tài khoản. `WorkerCmd::SendMessage { client_id, to_id, text, is_group }` (`src/gui/worker.rs:697-703`). Task lấy phiên **sau khi** được tạo: `let s = session_clone.lock().await.clone();` (`worker.rs:6212`).
- Gửi album lấy lại phiên cho từng tệp và cho chú thích (`worker.rs:7708-7728`, `7750-7763`).
- Bộ hẹn giờ: lấy đường dẫn DB theo tài khoản hiện tại (`worker.rs:2526-2544`), gọi `claim_due_scheduled_messages` **chuyển cả lô sang `sending`** (`src/scheduler.rs:481-508`), rồi mới lấy phiên (`worker.rs:2548-2549`) và gửi liên tiếp (`2560-2570`, dựng `SendMessage` ở `2583`). Tin kẹt ở `sending` sẽ bị chuyển thành `failed` ở lần khởi động sau (`scheduler.rs:535-539`).
- Kịch bản định kỳ lấy DB theo UIN trước khi chạy rồi mới gửi lệnh (`worker.rs:2774-2800`, `2839-2859`). Trả lời tự động dựng lệnh trong đường thăm dò (`worker.rs:4992-5013`).
- Có luồng hai bước qua giao diện: tác vụ nền chuẩn bị xong (ví dụ tệp đính kèm) rồi giao diện mới dựng lệnh gửi (`src/gui.rs:5054-5092`, `8794-8822`; `src/gui/workspace.rs:10943-10950`, `11281-11288`). Nếu đóng dấu lúc dựng lệnh gửi, kết quả chuẩn bị của A có thể được đóng dấu B.
- Chuyển tiếp tới nhiều đích là nhiều lệnh `Forward` rời; lời nhắn kèm là một `SendMessage` riêng (`src/gui/modals.rs:11849-11868`; `worker.rs:6392-6409`, `6452`).
- Kết quả về được áp theo ID hội thoại trên trạng thái giao diện hiện tại (`gui.rs:6813-6831`, `6882-6899`). `SendFailed` có thể đặt lại nội dung vào ô soạn của **hội thoại đang mở**, dù tin thuộc hội thoại khác (`gui.rs:7767-7798`).
- Bộ lọc sẵn có cho sự kiện đồng bộ (`gui.rs:5689-5707`) dùng `event_matches_active = !self.account_switch_in_flight && ...`. **Không dùng điều kiện này cho kết quả thao tác**: khi đang chuyển tài khoản mà việc chuyển thất bại, kết quả hợp lệ của tài khoản hiện tại sẽ bị vứt và echo kẹt ở "đang gửi".
- Chuyển tài khoản thất bại giữa chừng có thể để trạng thái lệch: `switch_to_account` (`src/account_manager.rs:628-629`) đã đổi tệp phiên trên đĩa trước khi worker nạp phiên (`worker.rs:3585-3606`); nhánh thất bại (`worker.rs:3646-3650`) chỉ phát `AccountSwitchFailed`, giao diện chỉ bỏ cờ (`gui.rs:6696-6700`).

Tất cả là suy luận từ mã, chưa tái hiện khi chạy.

**Nguyên tắc thiết kế.**

1. **Đóng dấu tại nguồn phát sinh hành động, mang xuyên suốt, không đóng dấu lại.**
   - Người dùng bấm trong giao diện → dấu lấy từ trạng thái giao diện lúc bấm: `AccountStamp::new(self.user_uin.clone(), self.active_account_epoch)`. Một hàm `fn stamp(&self) -> AccountStamp`.
   - Luồng hai bước (chuẩn bị → gửi): dấu lấy lúc người dùng khởi động bước một, đi theo lệnh chuẩn bị, quay về trong sự kiện kết quả, và được dùng nguyên vẹn cho lệnh gửi.
   - Bộ hẹn giờ, kịch bản định kỳ, trả lời tự động, API cục bộ: dấu lấy bằng `account_manager::active_stamp()` **cùng lúc** với việc chọn DB hoặc nhận yêu cầu, ở đầu lượt chạy.
2. **Worker kiểm trước khi gọi mạng.** Sau khi có bản sao phiên: `session_matches_activation(&s, &origin)`. Không khớp → không gọi mạng, phát sự kiện thất bại tương ứng (mang `origin`, lý do `StaleAccount`). Một hàm trợ giúp dùng chung; phần quyết định là hàm thuần đặt trong mô-đun công khai.
3. **Thao tác nhiều bước chụp phiên một lần** và kiểm dấu trước mỗi bước. Lệch giữa chừng → dừng, báo các bước còn lại là thất bại, không lặng lẽ bỏ.
4. **Lọc kết quả ở giao diện bằng đúng một điều kiện:** bỏ sự kiện khi `origin` khác `(self.user_uin, self.active_account_epoch)`. Không xét `account_switch_in_flight`. Trong lúc đang chuyển, giao diện vẫn mang danh tính A nên kết quả của A vẫn được áp; sau `AccountSwitched`, danh tính đổi và kết quả cũ tự bị bỏ.
5. **Không gửi mới trong lúc đang chuyển tài khoản.** Khi `account_switch_in_flight`: vô hiệu nút gửi và phím Enter trong ô soạn, hiện gợi ý `"Đang chuyển tài khoản…"`.
6. **Dùng một kiểu danh tính.** Các biến thể đã có cặp `uin` + `activation_gen` (`worker.rs:975-1005`) chuyển sang `AccountStamp`; không tồn tại hai cách song song.

**Kiểm kê biến thể (điểm xuất phát, phải tự đọc lại toàn bộ `enum WorkerCmd`, `worker.rs:640-1099`).**

| Nhóm | Biến thể cần `origin` | Sự kiện kết quả cần `origin` |
|---|---|---|
| 1. Gửi văn bản | `SendMessage`, `SendQuote` | `MessageSent`, `QuoteSent`, `SendFailed` |
| 2. Gửi tệp và nội dung khác | `PrepareAttachments`, `SendAttachments`, `SendSticker`, `SendVoice`, `Forward`, `TriggerScreenshot` (nếu dẫn tới gửi) | `AttachmentSent`, `StickerSent`, sự kiện tiến trình tải lên, kết quả chuẩn bị tệp |
| 3. Thao tác trên tin | `EditMessageCommit` (đã có trường từ T3), `RecallMessage`, `DeleteForMe`, `React`, `PinMessage`, `VotePoll` | `MessageEdited`, `EditFailed`, kết quả thu hồi/xóa/cảm xúc |
| 4. Thao tác trên hội thoại, bạn bè, cuộc gọi | `DeleteThread`, `LeaveGroup`, `SetThreadVanish`, `SendSeen`, `MarkThreadUnread`, `MuteThread`, `HideThread`, `PinThread`, `SetSplitPriorityInbox`, `UpdateArchivedThread`, `AddFriend`, `AcceptFriend`, `RejectFriend`, `UndoFriend`, `StartCall`, `AnswerCall`, `InviteGroupCallMembers`, `EndCall`, `ConfirmSyncMsg` | kết quả tương ứng |

Lệnh chỉ đọc (nạp lịch sử, tải ảnh, tìm kiếm, xem trước) không thuộc việc này. `SendTyping`: xét và ghi quyết định. Báo cáo phải có danh sách cuối cùng, gồm cả biến thể đã cân nhắc và loại ra.

**Chia phần.** Thêm một trường bắt buộc vào một biến thể buộc phải sửa **mọi nơi dựng nó** ngay trong lần biên dịch đó. Vì vậy mỗi phần gồm trọn một nhóm biến thể cùng toàn bộ nơi dựng và toàn bộ sự kiện kết quả của nhóm.

- **Phần 1 – nền móng và nhóm 1.**
  - Trạng thái nhất quán khi chuyển tài khoản thất bại: đọc `worker.rs:3568-3650` và `account_manager.rs:600-640`. Yêu cầu: sau một lần chuyển thất bại, tệp phiên trên đĩa, phiên trong worker, `active_uin`, epoch, và `user_uin`/`active_account_epoch` của giao diện đều chỉ cùng một tài khoản. `AccountSwitchFailed` mang theo `AccountStamp` hiện hành để giao diện đồng bộ lại. Nếu phải hoàn tác tệp phiên, làm trong `account_manager` và có kiểm thử với thư mục tạm.
  - Hàm trợ giúp kiểm dấu ở worker; bộ lọc ở giao diện; chặn gửi khi đang chuyển.
  - `SendMessage`, `SendQuote` và **mọi** nơi dựng: giao diện, bộ hẹn giờ (`worker.rs:2583`), kịch bản (`2854`), trả lời tự động (`5008`), lời nhắn kèm chuyển tiếp (`6452`), API cục bộ.
  - Bộ hẹn giờ: xem mục riêng bên dưới.
  - `SendFailed`: chỉ đặt lại nội dung vào ô soạn khi hội thoại đang mở **chính là** hội thoại của tin; nếu khác thì ghi vào nháp của hội thoại đó.
- **Phần 2 – nhóm 2.** Dấu đi xuyên qua `PrepareAttachments` → kết quả → `SendAttachments`. Album: chụp phiên một lần, kiểm dấu trước từng tệp và trước chú thích. Chuyển tiếp nhiều đích: lấy dấu **một lần** khi người dùng xác nhận hộp chuyển tiếp, dùng cho mọi lệnh `Forward` và lời nhắn kèm; mỗi lệnh tự kiểm và tự báo lỗi cho đích của mình.
- **Phần 3 – nhóm 3.** Gồm kiểm dấu phía worker cho `EditMessageCommit` (trường đã có từ T3); với thao tác hai bước thu hồi + gửi, kiểm dấu trước mỗi bước.
- **Phần 4 – nhóm 4.**

**Bộ hẹn giờ (thuộc phần 1).**

1. Lấy `origin = active_stamp()` cùng lúc xác định đường dẫn DB.
2. Lấy phiên và kiểm `session_matches_activation` **trước khi** gọi `claim_due_scheduled_messages`. Không khớp → bỏ lượt, chưa nhận tin nào.
3. Trước mỗi tin trong lô: kiểm lại dấu. Nếu lệch: trả các tin **chưa bắt đầu gửi** về `pending` bằng hàm mới `release_claimed(conn, ids)` (cập nhật có điều kiện `status = 'sending'`). Tin đã bắt đầu gọi mạng mà chưa có kết quả: để nguyên; không tự gửi lại.
4. Tách các hàm của `scheduler.rs` thành biến thể nhận `&Connection` (xem 0.4) để kiểm được.

**Hành vi khi phát hiện lệch.** Người dùng đã rời tài khoản A; echo "đang gửi" của A không còn trên màn hình (danh sách đã nạp lại; echo chưa xác nhận không được lưu DB, `src/store.rs:5134-5139`). Không hiện thông báo trong ngữ cảnh B. Ghi một dòng log tiếng Anh mức cảnh báo, không có nội dung tin, không có UIN đầy đủ. Giữ tin chưa gửi qua lần đổi tài khoản là phạm vi của hộp thư đi (E5, Đợt 2).

**Kiểm thử** (`tests/account_bound_commands_regressions.rs`).

- Hàm quyết định của worker (thuần): bảng ca gồm khớp, khác UIN, khác epoch, phiên chưa đăng nhập, A→B→A.
- Vòng nhiều bước (thuần, nhận một "nguồn epoch" giả): N bước, epoch đổi sau bước k → đúng k bước chạy, N−k bước nhận `StaleAccount`.
- Bộ hẹn giờ với `Connection` `:memory:`: nhận 3 tin; lệch dấu sau tin thứ nhất → tin 2 và 3 về `pending`, tin 1 giữ trạng thái của nó; `release_claimed` không đụng tin đang `pending` hay `failed`.
- Bộ lọc giao diện (thuần): kết quả cùng dấu được nhận **kể cả khi** cờ đang chuyển bật; khác dấu bị bỏ.
- Quyết định nơi đặt lại nội dung của `SendFailed` (thuần): cùng hội thoại → ô soạn; khác hội thoại → nháp của hội thoại đó.
- Chuyển tài khoản thất bại (thư mục tạm, không mạng): sau thất bại, `active_stamp()` và tệp phiên chỉ cùng một tài khoản.
- Lớp chặn: danh sách tên biến thể trong bảng kiểm kê đều có trường `origin`.

**Bẫy.**

- Không dùng `Option<AccountStamp>` hay `Default`. Trình biên dịch chỉ ra mọi nơi dựng lệnh là điều mong muốn.
- Không đổi nội dung gói tin gửi lên máy chủ.
- `session_matches_active` (`worker.rs:25`) giữ nguyên cho các nơi gọi cũ.

---

### T7. Chuyển tài khoản không bị chặn bởi long-poll (K2)

**Nhánh:** `fix/switch-account-not-blocked-by-longpoll`. Cần T1 phần 1. **Viết thiết kế và cho Codex phản biện trước khi viết mã.**

**Hiện trạng.**

- Vòng thăm dò điều khiển cuộc gọi giữ khóa trạng thái suốt một lời gọi mạng (`src/gui/worker.rs:3187-3191`), hạn 35 giây. Vòng thăm dò tin nhắn tương tự với `poll_state`, hạn 12 giây (`worker.rs:4797-4800`).
- `WorkerCmd::SwitchAccount` chạy ngay trong vòng nhận lệnh và chờ đúng hai khóa đó để đặt lại (`worker.rs:3610-3611`). Trong lúc chờ, vòng `cmd_rx.recv()` (`worker.rs:3421`) không phát được lệnh nào.
- Trạng thái thăm dò có **nhiều nơi ghi**: làm mới thay toàn bộ bằng `fresh_ps` (`worker.rs:4699-4713`), đăng nhập (`4379-4383`, `8187-8192`, `8716-8719`), đồng bộ từ điện thoại (`src/history_sync.rs:2529-2532`). Vì vậy **không** dùng cách "sao chép ra, gọi mạng, ghi lại nếu epoch không đổi": cách đó mất cập nhật khi hai nơi ghi cùng thế hệ, và có khe hở giữa lúc kiểm epoch và lúc ghi.
- Việc giữ khóa qua lời gọi mạng trong cùng một thế hệ tài khoản thực chất đang **xếp hàng** các lượt thăm dò; giữ nguyên tính chất đó.
- Sự kiện VoIP được đẩy vào `CallBridge` trước khi kiểm thế hệ (`worker.rs:3192-3197`); một số task con được tạo trước bước lọc cuối (`3262-3275`, `4801-4819`).
- `PollState` và `CtrlPollState` đều `Clone` (`src/chat.rs:8091-8095`, `src/call.rs:880-884`); bộ đếm `current_poll_reset_epoch()` có sẵn (`worker.rs:1120-1133`).

**Thiết kế: mỗi thế hệ tài khoản sở hữu trạng thái thăm dò riêng.**

1. Kiểu mới trong một mô-đun công khai (gợi ý `src/generation_cell.rs`):

```rust
/// Holds the state of the current account generation. Replacing it never waits for
/// holders of the previous generation's lock.
pub struct GenerationCell<T> { current: std::sync::RwLock<std::sync::Arc<tokio::sync::Mutex<T>>> }

impl<T> GenerationCell<T> {
    pub fn new(value: T) -> Self;
    /// Handle to the current generation's state. Cheap; never awaits.
    pub fn current(&self) -> std::sync::Arc<tokio::sync::Mutex<T>>;
    /// Installs a fresh state for a new generation. Never awaits.
    pub fn replace(&self, fresh: T);
}
```

   Khóa `RwLock` chuẩn chỉ giữ trong lúc sao chép hoặc thay một `Arc`, không bao giờ qua `await`.
2. `poll_state` và `ctrl_poll_state` trở thành `Arc<GenerationCell<...>>`.
3. Mỗi nơi dùng: lấy `let cell = poll_state.current();` ở đầu lượt, rồi `cell.lock().await` như hiện nay (kể cả giữ qua lời gọi mạng). Các nơi ghi trong cùng thế hệ vẫn xếp hàng với nhau qua cùng một `Mutex`.
4. Các điểm **đổi thế hệ** (chuyển tài khoản `worker.rs:3610-3611`; đặt lại khi phát hiện UIN đổi ở `3183-3186`; bắt đầu đăng nhập mới) gọi `.replace(Default::default())` thay cho `*x.lock().await = Default::default()`. Lượt thăm dò cũ còn đang chạy sẽ ghi vào trạng thái đã bị bỏ, vô hại.
5. Lập bảng **mọi** nơi khóa hai trạng thái này (dùng `rg "poll_state|ctrl_poll_state|cps\b|poll_clone"` trong `worker.rs` và `history_sync.rs`), phân loại: dùng trong thế hệ (giữ `lock().await`) hay đổi thế hệ (chuyển sang `replace`). Đưa bảng vào báo cáo.
6. Kết quả của lượt thăm dò thuộc thế hệ cũ phải bị bỏ **trước mọi tác dụng phụ**: chụp `account_manager::active_stamp()` ở đầu lượt; sau lời gọi mạng, nếu dấu không còn hiện hành thì bỏ cả lô, không đưa vào `CallBridge`, không tạo task con, không gửi `GuiEvent`. Task con được tạo từ một lô hợp lệ mang theo dấu và tự kiểm lại trước khi gây tác dụng.
7. `SwitchAccount` vẫn chạy trong vòng nhận lệnh.
8. Kiểm kê thêm: nơi nào giữ khóa `session` (`tokio::Mutex<Session>`) qua một lời gọi mạng. Đã biết: đường đăng nhập (`worker.rs:4222-4245`, `4300`, `8080-8087`). `SwitchAccount` cũng chờ khóa này (`worker.rs:3599`). Nếu sửa được bằng mẫu sẵn có "sao chép phiên ra rồi thả khóa" (`let s = session.lock().await.clone();`) mà không đổi luồng đăng nhập thì sửa; nếu phải đổi luồng đăng nhập thì **không** làm trong việc này, ghi lại thành phát hiện riêng.

**Kiểm thử** (`tests/generation_cell_regressions.rs`, `tokio::test`).

- Một task giữ khóa của thế hệ hiện tại và chờ trên một `oneshot`; trong lúc đó `replace()` trả về ngay (bọc trong `tokio::time::timeout` rất ngắn với `start_paused = true`), và `current().lock()` của thế hệ mới lấy được ngay.
- Sau `replace`, task cũ ghi vào trạng thái cũ → trạng thái mới không đổi.
- Hai nơi ghi **cùng thế hệ** chạy nối tiếp, không mất cập nhật (dùng `Barrier`/`oneshot` để ép thứ tự).
- Hàm thuần "lô kết quả có được áp không" theo dấu tài khoản.
- Lớp chặn: nhánh `SwitchAccount` không còn `poll_state.lock().await` hay `ctrl_poll_state.lock().await`.

**Cần người kiểm tay:** đổi tài khoản qua lại khi mạng chậm; cuộc gọi đến vẫn đổ chuông sau khi đổi; tin mới vẫn về sau khi đổi.

---

### T10a. Xóa hội thoại: đúng câu chữ, có kết quả, nguyên tử (W2, D4)

**Nhánh:** `fix/delete-conversation-honest`. Cần N1 và T1 phần 4. **Không đổi phạm vi dữ liệu bị xóa**; phần đó là T10b.

**Hiện trạng.**

- Hộp xác nhận (`src/gui/workspace.rs:10425-10436`): `"Toàn bộ tin nhắn cục bộ trong cuộc trò chuyện này sẽ bị xoá và không thể hoàn tác."`
- Sau xác nhận (`workspace.rs:10476-10506`): xóa DB trong một luồng mới, bỏ lỗi; xóa khỏi danh sách trong RAM, **nếu không thấy theo ID thì xóa theo chỉ số cũ `del_idx`**; gửi `WorkerCmd::DeleteThread`; hiện ngay `"Đã xoá hội thoại ..."`.
- Worker (`src/gui/worker.rs:4082-4097`) gọi `chat::delete_conversation` (`src/chat.rs:14183-14233`, API phía máy chủ với `"onlyMe": 1`) và bỏ kết quả.
- `MessageStore::delete_thread` (`src/store.rs:3157-3178`): bốn lệnh `DELETE` rời, hai lệnh cuối bỏ lỗi. Hàm này có **ba nơi gọi**: xóa hội thoại (`workspace.rs:10482`), và hai đường khác là "xóa lịch sử" và "rời nhóm" (`workspace.rs:6031`, `10596`).
- Hàng đợi ghi `persist-threads` độc lập (`worker.rs:3397-3420`, `3523-3527`; `src/persist_queue.rs:104-116`) có thể đang giữ một lô chứa hội thoại vừa xóa và ghi nó trở lại.
- Tham số tên `last_cli_msg_id` đang nhận giá trị `m.id` (`workspace.rs:2556-2557`, `2824-2829`, `10502`) trong khi tin có trường `client_message_id` riêng. Đây là điểm **chưa xác minh** về giao thức: ghi lại trong báo cáo, **không** đổi gói tin.

**Cách làm.**

1. `delete_thread`: bọc bốn lệnh hiện có trong một transaction; lỗi nào cũng hoàn tác và trả lên. Phạm vi bảng giữ nguyên. Ba nơi gọi đều hưởng tính nguyên tử, không nơi nào đổi hành vi.
2. Thứ tự với hàng đợi ghi: việc xóa đi **qua cùng hàng đợi `persist-threads`** (thêm một loại việc "xóa hội thoại" vào hàng đợi đó), sau khi giao diện đã bỏ hội thoại khỏi danh sách trong RAM. Các lô đã xếp hàng trước được ghi trước rồi mới tới lệnh xóa; các lô sau không còn chứa hội thoại đó. Tệp tóm tắt `<uin>_threads.json` được ghi lại sau khi xóa xong.
3. Máy trạng thái của thao tác, mỗi bước mang `AccountStamp` và một mã thao tác:
   - Giao diện bỏ hội thoại khỏi RAM → gửi việc xóa cục bộ.
   - Xóa cục bộ **thành công** → khi đó mới gửi `WorkerCmd::DeleteThread` lên máy chủ; hiện `"Đã xoá hội thoại \"{tên}\""`.
   - Xóa cục bộ **thất bại** → không gọi máy chủ; `show_error_toast(format!("Không xoá được dữ liệu cuộc trò chuyện trên máy: {e}"), None)`; yêu cầu nạp lại danh sách để hội thoại hiện lại.
   - Máy chủ **thất bại** (phân loại ba trường hợp như T3) → `show_error_toast("Đã xoá trên máy này, nhưng chưa xoá được trên tài khoản Zalo. Cuộc trò chuyện có thể xuất hiện lại sau khi đồng bộ.", None)`.
4. Trong RAM: bỏ phương án dự phòng theo `del_idx`; không thấy ID thì không xóa gì. Giữ lựa chọn hiện tại **theo ID** (xóa một dòng phía trên không được làm đổi hội thoại đang mở). Nếu xóa chính hội thoại đang mở: chọn hội thoại kế bên và dọn ô soạn, nháp trong RAM, trạng thái sửa tin, tệp chờ gửi của hội thoại đã xóa.
5. Câu trong hộp xác nhận (mô tả đúng hành vi hiện tại; đổi nếu chủ dự án chọn phương án khác ở câu 1 mục 5):
   `"Cuộc trò chuyện sẽ bị xoá khỏi máy này và khỏi danh sách trò chuyện trên tài khoản Zalo của bạn (chỉ phía bạn; người kia vẫn giữ tin nhắn). Không thể hoàn tác."`

**Kiểm thử** (`tests/delete_thread_regressions.rs`, DB `:memory:`).

- Nguyên tử: tạo trigger `RAISE(ABORT)` trên `group_watch` trong kiểm thử → `delete_thread` trả lỗi và `messages` của hội thoại còn nguyên.
- Hội thoại đối chứng không bị ảnh hưởng; FTS không còn trả tin của hội thoại đã xóa.
- Thứ tự hàng đợi (tách phần xử lý hàng đợi thành hàm nhận `&mut MessageStore` và một dãy việc): dãy `[ghi lô có T, xóa T]` → T không còn; dãy `[xóa T, ghi lô không có T]` → T không còn.
- Hàm thuần chọn lại hội thoại sau khi xóa: xóa dòng phía trên, phía dưới, chính dòng đang mở, dòng cuối cùng, ID không tồn tại.
- Hàm thuần máy trạng thái: cục bộ lỗi → không có lệnh máy chủ.

**Cần người kiểm tay:** tác dụng của `onlyMe: 1` trên thiết bị khác của cùng tài khoản.

---

### T10b. Xóa hội thoại: dọn dữ liệu liên quan (D4)

Chủ dự án đã chốt ba quyết định (19/12/2026): **hủy** tin hẹn giờ chưa gửi; mục "Tin đã lưu" **giữ đánh dấu và hiện "Tin gốc đã bị xoá"**; **xóa** tệp nhớ đệm cầu Telegram. Viết thiết kế và cho Codex phản biện trước khi viết mã.

**Yêu cầu thiết kế.**

1. **Ba thao tác, ba chính sách.** "Xóa hội thoại", "xóa lịch sử" và "rời nhóm" hiện dùng chung `delete_thread`. Không mở rộng `delete_thread`. Thêm hàm riêng cho xóa hội thoại, ví dụ `delete_conversation_data(account_id, thread_id, policy)`, gọi `delete_thread` bên trong cùng transaction. Hai thao tác còn lại giữ nguyên trừ khi chủ dự án yêu cầu.
2. **Kiểm kê bảng** bằng cách đọc mọi `CREATE TABLE` trong `src/store.rs`, `src/scheduler.rs`, `src/labels.rs`, `src/personal_notes.rs`, `src/personal_tasks.rs`. Điểm đã biết cần xử lý đúng:

| Bảng | Lưu ý | Chính sách đề xuất |
|---|---|---|
| `drafts`, `message_reminders`, `message_edits` | khóa theo hội thoại (`store.rs:1811-1842`) | Xóa |
| `thread_vanish` | `store.rs:729-733` | Xóa |
| `thread_data`, `thread_script_logs`, `thread_scripts` | | Xóa |
| `shared_label_links` | **không có cột `thread_id`**; khóa ghép `account_id`, `target_kind='thread'`, `target_id` (`labels.rs:54-61`, `233-238`) | Xóa liên kết, giữ nhãn |
| `backup_media`, `backup_unknown_records` | theo `msg_id`; kiểm xem xóa `messages` đã kéo theo chưa (`store.rs:880-888`, `1877-1893`) | Bảo đảm bị xóa cùng tin |
| `bridge_files` | có tệp nhớ đệm ngoài DB (`store.rs:5021-5033`) | **Xóa** dòng trong DB và tệp nhớ đệm tương ứng. Xóa tệp **sau khi** transaction commit; lỗi xóa tệp chỉ ghi log, không hoàn tác DB. Chỉ xóa tệp nằm trong thư mục nhớ đệm của cầu, không theo đường dẫn tùy ý lấy từ DB |
| `scheduled_messages` | do `scheduler.rs` tự tạo, **có thể chưa tồn tại** khi mở `MessageStore` (`scheduler.rs:53-78`) | **Hủy** tin `pending` của hội thoại (xóa dòng hoặc chuyển sang trạng thái hủy, theo cách `scheduler.rs` đang làm khi người dùng tự hủy). Kiểm lại trạng thái trong transaction; không đụng tin đang `sending`. Hộp xác nhận ghi số tin sẽ bị hủy |
| `saved_items` | nội dung, người gửi, tên hội thoại lấy qua `LEFT JOIN` tới tin gốc (`store.rs:1795-1801`, `2356-2373`); xóa tin gốc là mục đã lưu **trống** | **Giữ** dòng `saved_items`. Màn hình "Tin đã lưu" hiện dòng đó với nội dung `"Tin gốc đã bị xoá"` (kiểu chữ phụ), vẫn cho bỏ lưu, không cho nhảy tới tin. Nhắc hẹn gắn với mục đã lưu (`due_saved_items`, `store.rs:2357-2380`) không được bắn thông báo trống: bỏ qua hoặc hiện cùng câu trên |
| Ghi chú, công việc cá nhân có nguồn từ hội thoại | | Giữ |

3. Hộp xác nhận nêu đúng những gì sẽ mất. Khi có tin hẹn giờ chờ gửi, thêm dòng: `"{n} tin hẹn giờ gửi tới cuộc trò chuyện này sẽ bị huỷ."`

**Kiểm thử.** Hàm thuần dựng nội dung hiển thị cho mục đã lưu mất tin gốc; hàm thuần dựng câu xác nhận có/không có tin hẹn giờ; tin hẹn giờ `sending` không bị đụng; tệp nhớ đệm cầu bị xóa (thư mục tạm) và đường dẫn nằm ngoài thư mục nhớ đệm bị từ chối. Một hội thoại có dữ liệu ở mọi bảng trên và một hội thoại đối chứng; sau khi xóa, từng bảng đúng theo chính sách; đối chứng nguyên vẹn; DB chưa từng dùng lịch gửi (không có bảng `scheduled_messages`) không gây lỗi.

---

## 3. Đợt 2 – Kết nối và luồng gửi/nhận tin cậy

Mỗi việc cần một bản thiết kế nửa trang và một vòng phản biện chỉ đọc của Codex trước khi viết mã. Việc đụng tới giao thức phải đối chiếu `docs/re-notes/`. Kiểm thử không được mở socket; phần mạng tách sau một `trait` hoặc dùng luồng trong bộ nhớ (`tokio::io::duplex`).

| Mã | Việc | Thiết kế tóm tắt | Xong khi | Công sức |
|---|---|---|---|---|
| E1 | Proxy cho WebSocket và SOCKS5 (A1) | Bật tính năng `socks` của `reqwest`. Trong `socket.rs`, khi tài khoản có proxy: mở TCP tới proxy (HTTP `CONNECT` hoặc `tokio-socks`), rồi `client_async_tls` trên luồng đó thay cho `connect_async` (`socket.rs:1131`). Áp cho cả tài khoản nền. Proxy lỗi → báo lỗi và thử lại **qua proxy**. Các client tạm (`chat.rs:4535`, `worker.rs:9469`, `9757`, `10290`, `10329`) lấy proxy từ phiên. | Phần bắt tay proxy là hàm nhận một luồng `AsyncRead + AsyncWrite`, kiểm bằng `tokio::io::duplex` với proxy giả trong bộ nhớ; khi có proxy, hàm chọn đường nối không bao giờ trả về "kết nối trực tiếp". | M |
| E2 | Phát hiện socket treo (A4) | Hạn 15 giây quanh bắt tay. Ghi `last_rx`; im lặng quá 45 giây → đóng và nối lại. Backoff có độ lệch ngẫu nhiên. Lỗi từ chối xác thực thành lỗi có kiểu: dừng vòng nối lại, phát sự kiện hết hạn phiên **mang `AccountStamp`**. | Máy trạng thái thuần + đồng hồ `tokio` tạm dừng. | S–M |
| E3 | Trạng thái kết nối hiện rõ (U2) | `enum ConnectionState { Online, Reconnecting, Offline, SessionExpired }` theo tài khoản. Dải báo mỏng phía trên tiêu đề khung chat, nút "Thử lại", tự ẩn khi phục hồi. Dùng `TextRole` và bảng màu. | Hàm chuyển trạng thái thuần có kiểm thử; không ghi vào `status_msg`. | S–M |
| E4 | Đường tải tệp riêng (A2) | Không hạn tổng; hạn "không nhận dữ liệu" 30 giây mỗi lần đọc; ghi tệp `.part`; sự kiện tiến độ; mã hủy. Tiếp tục bằng `Range` chỉ khi máy chủ báo hỗ trợ. Phạm vi: tải tệp đính kèm (`worker.rs:8803-8837`, `9603-9708`); đồng bộ lịch sử đã có hạn riêng. | Vòng đọc–ghi nhận một `Stream` giả: chậm quá 35 giây vẫn xong; ngừng 30 giây → lỗi rõ; hủy → xóa `.part`. | M |
| E5 | Hàng đợi gửi theo hội thoại + hộp thư đi bền (A5, A6) | FIFO theo `(AccountStamp, thread_id)`; hội thoại khác nhau vẫn song song. Lấy xem trước link lúc soạn. Bảng `outbox` theo tài khoản (migration có phiên bản). Khi mở lại: đối soát theo `client_id` trước khi cho gửi lại; không tự gửi lại tin "chưa rõ". | Thứ tự gọi giữ nguyên khi lệnh đầu chậm; đóng mở DB → tin chờ còn; tin đã có trong lịch sử → không gửi lại. | M–L |
| E6 | Trả lời tự động đúng chỗ (A7) | **Xác nhận lỗi bằng chạy thật trước.** Một điểm móc "tin đến" chung cho socket và HTTP; khử trùng theo `(tài khoản, msg_id)` (hiện nằm ngoài điều kiện `is_fresh`); thời gian nghỉ theo hội thoại; trần mỗi phút; đi qua E5. Quy tắc thuộc tài khoản nào: theo câu 4 mục 5. | Hàm thuần: tin trùng ID không trả lời hai lần; hai bot đối đáp bị chặn. | M |
| E7 | Nhắc hẹn, cầu Telegram, ghi khi thoát (W3, W4, W5) | W3: mô hình "nhận rồi xác nhận sau hiển thị" của ghi chú (`personal_notes.rs:332-342`, `415-432`); sự kiện mang `AccountStamp`. W4: chỉ tăng offset và ghi `tgseen` sau khi thành công; chạy thử không ghi gì; lỗi giữa lô không được bị tin sau "đè qua"; có danh sách thử lại. W5: vé xác nhận sau commit cho `persist-threads`; thoát chờ có giới hạn. | Mỗi mục một tệp kiểm thử. | M mỗi mục |
| E8 | Ký số bản cập nhật (A9, phần lớn) | CI ký `SHA256SUMS` bằng Ed25519; khóa công khai nhúng trong ứng dụng. Cần kế hoạch chuyển tiếp. **Chủ dự án tạo và giữ khóa bí mật.** | Chữ ký sai → từ chối. | M |
| E9 | Kiểm tra tự động trên PR (W6) | Thêm job Windows vào `.github/workflows/ci.yml` (hiện chỉ có ở `ci-release.yml`); Clippy theo kiểu chỉ chặn cảnh báo mới. | PR thử cho thấy hai job chạy. | S–M |
| E10 | Tách khóa phiên khỏi luồng đăng nhập | Phát hiện từ T7 nếu chưa xử lý được ở đó. | Không còn `session.lock()` giữ qua lời gọi mạng. | M |

Thứ tự gợi ý: E2 → E3 → E1 → E4 → E5 → E6 → E7 → E9 → E8.

## 4. Đợt 3 – Hiệu năng và cấu trúc

**Không tối ưu khi chưa đo.** Việc đầu tiên là lấy số:

1. Ghi một phiên chat thật bằng `ui_perf` (cuộn hội thoại dài, nhận tin dồn dập, tìm kiếm). `ui_slow.log` hiện có chỉ ghi màn hình đăng nhập.
2. `EXPLAIN QUERY PLAN` cho các truy vấn chính trên DB thử có dữ liệu giả số lượng lớn.
3. Sửa `tests/performance_baseline.rs` để đo đúng `search_messages_advanced`.
4. `PRAGMA freelist_count` trên một máy dùng lâu ngày.

| Mã | Việc | Ghi chú thiết kế |
|---|---|---|
| P1 | Chặn `UPDATE` thừa (D1, bước 1) | Bỏ qua `UPDATE` ở `store.rs:3044-3079` khi **giá trị sau cùng** của `raw_json`, `text`, `msg_type` bằng giá trị đang có (tính sau logic `backup_wire`, thu hồi, tin tự xóa). Thêm `WHEN OLD.text IS NOT NEW.text OR OLD.sender_name IS NOT NEW.sender_name` vào trigger FTS, kèm migration `DROP TRIGGER` + tạo lại (`ensure_fts_schema` thoát sớm khi bảng FTS đã có). |
| P2 | Ghi theo tin thay đổi (D1, bước 2) | Tập ID "bẩn" theo hội thoại trong `PersistBatch`; giữ lần ghi đầy đủ định kỳ để đối soát. |
| P3 | Migration có phiên bản cho mọi bảng (D3) | Đưa schema nhãn, ghi chú, công việc, lịch gửi vào thang `user_version`. Sao lưu tệp DB trước bước viết lại dữ liệu. Chạy một lần khi kích hoạt tài khoản, ở luồng nền. Không dùng cờ "đã chạy theo đường dẫn". |
| P4 | Đưa truy cập DB khỏi luồng giao diện (D3) | Đã biết: `gui.rs:4597`, `4607`, `4922`, `4930`, `5134`; `gui/personal_notes.rs:905`, `999`, `1283`, `1509`; `gui/shared_labels.rs:56`, `80`, `115`; `gui/workspace.rs:8555`, `12570`. Dùng N1. Quy tắc bất biến viết theo ngữ cảnh gọi, không theo tên tệp (có chỗ mở DB trong luồng nền hợp lệ). |
| P5 | Ngân sách xử lý sự kiện mỗi khung (K6) | Dừng rút sau khoảng 8 ms rồi `request_repaint()`. Đo độ dài hàng đợi và tuổi sự kiện. Gộp `LiveThreadsUpdated` nhưng giữ đủ từng tin. Làm mờ QR, dựng font, quét thư mục tài khoản ở màn hình đăng nhập (`gui.rs:10351`) ra nền. |
| P6 | Danh sách hội thoại và bố cục (U6, U7) | Số phiên bản dữ liệu thay cho hạn 500 ms; `last_ts` lưu trên hội thoại; bảng tra ID → vị trí; phiên bản bố cục theo từng hội thoại. |
| P7 | Hàm gọi API thống nhất (A3, A8) | `Session::call(endpoint, body) -> Result<Value, ApiError>`: chọn host, mã hóa, giải mã (thất bại là lỗi), mã lỗi có kiểu, một điểm xử lý hết hạn phiên có kiểm dấu tài khoản, xô token theo tài khoản. Chuyển từng nhóm endpoint. **Không đổi thuật toán mã hóa.** |
| P8 | Tách hàm lớn (K5) | Sau khi các việc trên ổn định. `render_chat_workspace`, `render_settings_modal`, `spawn_session_worker`, `check_events`. Gom trạng thái theo tài khoản vào một cấu trúc con để `reset` là một phép gán. Mỗi lần tách không đổi hành vi. |
| P9 | Trải nghiệm (U3, U4, U5, U8, U9, U10, U11, U12) | Hàng đợi thông báo có ghim lỗi; tìm kiếm giữ `msg_id` và có ba trạng thái; `enum Page` + ngăn xếp lớp phủ; ô tìm trong Cài đặt; bảng thuật ngữ tiếng Việt. |
| P10 | SQLite làm nguồn chuẩn, thu gọn DB (D5, D7) | Lập bảng trường của `threads.json` so với bảng `threads` và quy tắc ưu tiên trước. Thu gọn chỉ làm nếu số đo trang trống đáng kể. |

Việc tài liệu làm kèm bất kỳ lúc nào: cập nhật `docs/KIEN_TRUC_HE_THONG.md` (đang ghi v0.1.7, 13 mô-đun, 64 MB), `docs/DA_BIET.md` (trỏ sai kho), thêm mục "mô hình đe dọa": Khóa ứng dụng chỉ chặn giao diện, lịch sử trên đĩa không mã hóa.

## 5. Câu hỏi cần chủ dự án quyết

| # | Câu hỏi | Ảnh hưởng | Mặc định nếu chưa trả lời |
|---|---|---|---|
| 1 | Xóa hội thoại: (a) giữ như nay, xóa cả trên máy lẫn trên tài khoản Zalo (chỉ phía mình), chỉ sửa câu chữ; hay (b) tách hai lựa chọn "Xoá trên máy này" / "Xoá trên tài khoản"? | T10a | (a) |
| 2 | Khi xóa hội thoại, tin hẹn giờ chưa gửi tới hội thoại đó: hủy hay giữ? | T10b | **Đã chốt: hủy** |
| 3 | Proxy của một tài khoản lỗi: chặn kết nối và báo lỗi, hay cho rơi về kết nối trực tiếp? | E1 | Chặn và báo lỗi |
| 4 | Quy tắc trả lời tự động áp cho mọi tài khoản hay từng tài khoản? | E6 | Từng tài khoản |
| 5 | Có tạo và giữ một khóa ký bản phát hành không? | E8 | Chưa làm E8 |
| 6 | Khi xóa hội thoại, mục "Tin đã lưu" trỏ tới tin trong đó: (a) xóa theo; (b) giữ đánh dấu và hiện "tin gốc đã bị xoá"; (c) sao chép nội dung vào mục đã lưu để giữ được? | T10b | **Đã chốt: (b) giữ đánh dấu, hiện "Tin gốc đã bị xoá"** |
| 7 | Khi xóa hội thoại, tệp nhớ đệm của cầu Telegram (`bridge_files`) thuộc hội thoại đó: xóa hay giữ? | T10b | **Đã chốt: xóa** |

## 6. Mẫu báo cáo sau mỗi việc

```
Việc: T<n> – <tên>
Nhánh: <tên nhánh> (tách từ: main / <nhánh khác>)
Tệp đã đổi: ...
Kiểm thử đã thêm: tests/<tệp>.rs (<số ca>)
Kết quả:
  check_invariants.py: đạt / lỗi (dán đầu ra)
  cargo test --locked: <đạt>/<tổng>
  cargo clippy: <số cảnh báo> (mốc ban đầu: <số>)
Bảng kiểm kê (nếu việc yêu cầu): ...
Khác với kế hoạch: ...
Thay đổi hành vi người dùng thấy được: ...
Chưa kiểm được: ... (lý do)
Chờ duyệt để commit: có
```

## 7. Những gì đã sửa so với bản đầu (sau vòng Codex đối chiếu mã)

Ghi lại để người làm không quay về các thiết kế đã bị bác.

| Việc | Bản đầu | Vì sao sai | Bản này |
|---|---|---|---|
| T1 | Đóng dấu khi giao diện dựng lệnh | Luồng hai bước và tác vụ nền: kết quả của A có thể được đóng dấu B | Đóng dấu tại nguồn, mang xuyên suốt |
| T1 | Lọc kết quả bằng điều kiện có `account_switch_in_flight` | Chuyển tài khoản thất bại làm mất kết quả hợp lệ | Chỉ so dấu; chặn gửi mới khi đang chuyển; xử lý trạng thái sau khi chuyển thất bại |
| T1 | Bộ hẹn giờ: "bỏ qua lượt, không đánh dấu đã gửi" | Lô đã bị chuyển sang `sending` trước đó; bỏ qua là kẹt rồi thành `failed` | Kiểm trước khi nhận; trả tin chưa gửi về `pending` |
| T1 | Ba lần gộp theo loại lệnh | Trường bắt buộc buộc sửa mọi nơi dựng lệnh cùng lúc | Bốn phần theo nhóm, mỗi phần trọn nơi dựng và sự kiện |
| T2 | Dùng lại chỉ số `idx` | Kết quả tìm kiếm được nhớ đệm; có chỗ chèn vào đầu danh sách trước khi chuyển | Chuyển theo ID |
| T3 | Tin `out_`/`local_` thì gửi thay thế luôn | Tin có thể đã tới máy chủ → tin trùng | Chặn sửa khi chưa có ID máy chủ |
| T3 | Nối nội dung vào nháp | Nháp gốc nằm trong `EditingMessage.draft` và bị mất | Vào lại chế độ sửa; quy định thứ tự khôi phục |
| T4 | Bỏ mốc mới không phải số | Giao diện cố ý dùng; kiểm thử hiện có sẽ đỏ | Bảng quy tắc sáu dòng |
| T4 | Mở transaction trong `set_thread_read` | Đường dùng chung đã nằm trong transaction | Một câu SQL `CASE`, kiểm chéo với hàm Rust |
| T5 | Viết lại lệnh PowerShell | `os_notify.rs` đã có đường an toàn | Dùng lại |
| T6 | Chỉ sửa `trace()` | Dữ liệu còn lọt qua chuỗi lỗi và logger của `session.rs` | Lọc tại nơi dựng lỗi |
| T7 | Sao chép trạng thái ra, ghi lại nếu epoch không đổi | Nhiều nơi ghi; có khe hở giữa kiểm và ghi | Mỗi thế hệ một trạng thái (`GenerationCell`) |
| T8 | Lấy hợp các khối xóa hiện có | Có trường mà mọi khối đều quên; `LoginSuccess` còn dùng cho làm mới cùng UIN | Kiểm kê từ toàn bộ cấu trúc; có `ResetKind` |
| T9 | `Option<bool>` + `submit` | `submit` không báo lỗi; không phân biệt đang đọc/đang ghi/lỗi; quyền có thể đổi từ MCP/TUI | Máy trạng thái bốn trạng thái, N1, đọc lại khi mở |
| T10 | Mở rộng `delete_thread` | Hàm có ba nơi gọi; hàng đợi ghi có thể ghi lại hội thoại; `saved_items` mất nội dung | Tách T10a (không đổi phạm vi) và T10b (chờ quyết định) |
| Chung | Kiểm thử dựng `ZaloGuiApp`; `:memory:` cho bộ hẹn giờ; thử cổng đóng `127.0.0.1` | Không dựng được; mỗi lần mở là DB mới; vẫn là thao tác mạng | Mục 0.4 |
