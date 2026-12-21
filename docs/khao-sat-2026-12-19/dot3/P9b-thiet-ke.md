# P9b – Thiết kế

Số liệu: xem `P9b-kiem-ke.md`. Thứ tự làm: U9 → U3 → U8 → U12 → U11. Mỗi mục tách logic thuần thành module không phụ thuộc egui, rồi test trong `tests/`.

Mục 6 liệt kê các câu hỏi. Mỗi câu ghi rõ đáp án mặc định (khuyến nghị). Nếu chủ dự án chọn khác thì sửa theo đáp án đó.

## 1. U9 – Cài đặt

### 1a. Ô tìm theo nhãn

Logic thuần trong `src/gui/settings_search.rs` (`pub mod`):
- `SETTINGS_INDEX: &[SettingsEntry { tab: SearchTab, label: &str, keywords: &str }]`. Có 68 nhãn cố định của các hàng `settings_*_row` và tiêu đề mục. Thêm vài nhãn vẽ riêng: "Gợi ý nhắc tên", "Camera", "Micro", "Phím tắt gửi tin nhắn". Thêm từ khoá phụ, ví dụ "proxy", "font", "âm thanh".
- `search(query, limit) -> Vec<&SettingsEntry>`:
  - so khớp không phân biệt hoa thường và không cần dấu (`fold_vn_search`, giống Ctrl+K);
  - mọi từ của truy vấn phải xuất hiện trong nhãn hoặc từ khoá;
  - nhãn bắt đầu bằng truy vấn xếp trước; hoà thì giữ thứ tự thẻ.
- `SearchTab` là bản sao thuần của `SettingsTab` (enum đó ở `gui.rs`, không công khai cho test). Một hàm ở `modals.rs` đổi qua lại hai enum. Dùng `match` đầy đủ để trình dịch bắt khi thêm thẻ mới.

Thay đổi người dùng thấy:
- Ô nhập ở đầu thanh thẻ bên trái, dưới chữ "Cài đặt", gợi ý **"Tìm trong Cài đặt…"**.
- Khi có chữ, danh sách thẻ được thay bằng danh sách kết quả, tối đa 12 dòng. Mỗi dòng có nhãn (chữ thường) và tên thẻ (chữ nhỏ, mờ).
- Không có kết quả: **"Không tìm thấy cài đặt phù hợp."**
- Bấm một kết quả: chuyển sang thẻ đó và cuộn tới đúng mục hoặc hàng. Ô tìm giữ nguyên chữ; xoá chữ thì danh sách thẻ hiện lại.
- Esc khi ô tìm đang có chữ thì xoá chữ trước. Esc lần nữa mới đóng Cài đặt.

Test:
- tìm không dấu: "am thanh" ra "Âm thanh thông báo";
- nhiều từ;
- xếp hạng;
- truy vấn rỗng không ra kết quả;
- test ghim nguồn: mọi `label` trong chỉ mục có mặt nguyên văn trong `modals.rs` hoặc `app_lock_ui.rs`;
- test đầy đủ: mọi tiêu đề `settings_section_header(..., "…")` cố định trong `settings_tab_*` đều có trong chỉ mục.

### 1b. Gộp lần ghi tệp cài đặt

Logic thuần trong `src/gui/settings_search.rs`: `SaveDebouncer` (đặt chung tệp cho gọn; có thể tách riêng).
- `mark(now)`: đánh dấu có thay đổi.
- `due(now) -> bool`: đúng khi đã qua **300 ms** kể từ lần `mark` cuối, hoặc **1 s** kể từ lần `mark` đầu tiên chưa ghi. Mốc 1 s để lúc kéo thanh trượt liên tục vẫn ghi đều.
- `take()`: lấy và xoá cờ.
- `delay_until_due(now)`: thời gian còn lại, dùng cho `request_repaint_after`.
- Thời gian là `f64` giây lấy từ `ctx.input(|i| i.time)` của egui. Không thêm `Instant::now()` (R7).

Nối vào `ZaloGuiApp`:
- `fn save_settings_soon(&mut self, ctx)`: `mark` rồi `request_repaint_after(delay)`.
- Mỗi khung hình gọi `flush_settings_if_due(ctx)`: nếu `due` thì `settings.save()`.
- Chỉ đổi **30 lời gọi trong `settings_tab_*`** sang `save_settings_soon`. 49 lời gọi còn lại giữ ghi ngay, vì có thể nằm trên đường thoát, chuyển tài khoản hoặc "Thử lại".
- Đóng Cài đặt (Esc, nút X, bấm ra ngoài) vẫn ghi ngay như cũ, và xoá cờ chờ.
- `on_exit` và `begin_windows_quit` đã ghi đầy đủ, nên thay đổi đang chờ không mất khi thoát bình thường. Nếu ứng dụng bị giết hoặc sập trong vòng 300 ms sau khi đổi, thay đổi đó mất.

Người dùng không thấy khác. Đĩa được ghi ít hơn khi kéo thanh trượt.

Test (thời gian giả):
- chưa tới 300 ms thì chưa ghi;
- đổi liên tục thì tối đa 1 s ghi một lần;
- `take` xoá cờ;
- không `mark` thì không bao giờ `due`;
- đồng hồ lùi (giá trị `now` nhỏ hơn) không gây ghi sai và không gây treo.

## 2. U3 – Hàng đợi thông báo

Logic thuần trong `src/gui/toast.rs` (thêm vào module có sẵn): `ToastQueue<A>`. `A` là gói hành động (retry/undo/reveal), để test được mà không cần kiểu của `gui.rs`.

```
pub struct ToastEntry<A> { pub id: u64, pub text: String, pub kind: ToastKind, pub action: Option<A>, pub shown_at: f64 }
impl<A> ToastQueue<A> {
    pub fn push(&mut self, text, kind, action, now) -> u64
    pub fn dismiss(&mut self, id) -> Option<ToastEntry<A>>
    pub fn expire(&mut self, now, has_action: impl Fn(&A)->bool)
    pub fn hold(&mut self, id, now)        // pause the countdown while hovered
    pub fn clear(&mut self)
    pub fn visible(&self) -> &[ToastEntry<A>]
}
```

Quy tắc:
1. Tối đa **3** thông báo cùng lúc (Q1). Mới nhất ở trên cùng; khi Công việc hoặc Ghi chú đang mở thì mới nhất ở dưới cùng, vì ô thông báo neo góc dưới.
2. Đủ 3 mà có thông báo mới: bỏ **thông báo không phải lỗi cũ nhất**. Nếu cả 3 đều là lỗi thì bỏ lỗi cũ nhất. Lỗi mới luôn hiện.
3. Lỗi ghim **đến khi người dùng bấm X hoặc "Thử lại"** (như hiện nay, Q2).
4. Thông báo mới **trùng chữ và trùng mức** với một thông báo đang hiện thì không thêm dòng. Dòng cũ được làm mới: đếm lại giờ, thay hành động.
5. Thời gian sống giữ như cũ (`toast_lifetime_ms`). Mức mới `Warning` (Q3): 8 s.
6. Rê chuột lên thông báo nào thì chỉ thông báo đó dừng đếm.
7. Khoá máy: xoá cả hàng đợi (như `lock_now` hiện nay). Che chữ khi khoá giữ nguyên (`prepare_toast_payload`).

Mức độ:
- `ToastKind` thêm `Warning`.
- Màu và biểu tượng chọn theo mức: `Error` → `danger_text` + `BAN`; `Warning` → `warning` + `INFO`; `Success` → `accent_online` + `CHECK`.
- `Info` giữ cách đoán theo chữ như cũ, để 210 lời gọi chưa đổi không bị đổi màu.
- Hàm mới `show_toast_kind(msg, kind)`. `show_toast` = `show_toast_kind(msg, Info)`.
- Đổi 16 lời gọi có `⚠`/`❌` và 8 lời gọi có chữ "lỗi"/"thất bại"/"không thể" sang `Warning` (Q3). Chữ hiển thị giữ nguyên.

Thay đổi người dùng thấy:
- có thể thấy tối đa 3 thông báo xếp chồng, cách nhau 8 px;
- lỗi có nút "Thử lại" không còn bị thông báo khác đè mất;
- thông báo cảnh báo ⚠️ hiện 8 s thay vì 4 s, màu cảnh báo;
- đóng một thông báo không đóng các thông báo khác.

Đọc màn hình: mỗi thông báo một vùng live riêng (theo `id`), lỗi vẫn khẩn cấp.

Test:
- giới hạn 3;
- thứ tự bỏ (thông tin trước lỗi);
- lỗi không hết hạn;
- gộp trùng;
- `hold` dừng đếm;
- `dismiss` theo id không đụng dòng khác;
- `expire` với hành động thì 6 s;
- che chữ khi khoá.

## 3. U8 – Điều hướng (lát nhỏ, Q4)

Logic thuần trong `src/gui/navigation.rs` (module có sẵn):

```
pub enum Page { Messages, Cloud, Contacts, Feed, Notes, Tasks }
pub fn current_page(flags: PageFlags) -> Page   // flags = the 5 existing booleans
pub fn page_for_digit(digit: u8, feed_enabled: bool) -> Option<Page>
pub fn shortcuts_allowed(page: Page, note_editor_open: bool) -> ShortcutScope
```

Lát này làm:
1. `enum Page` và `current_page` đọc từ 5 cờ hiện có. **Chưa thay 5 cờ**, vì 28 chỗ gán nằm trong module Ghi chú/Công việc và `gui.rs`. Mọi chỗ chuyển trang đi qua một hàm `nav_open_page(Page)`, hàm này gọi lại các `nav_open_*` có sẵn.
2. **Ctrl+1..6** (Q4): 1 Tin nhắn, 2 Cloud của tôi, 3 Danh bạ, 4 Nhật ký, 5 Ghi chú, 6 Công việc. Khi Nhật ký tắt, Ctrl+4 không làm gì. Số cố định, không đổi theo thứ tự hiện trên thanh, để nhớ được. Trên macOS là Cmd+1..6 (`Modifiers::COMMAND`).
3. Ctrl+K, Ctrl+/ và Ctrl+1..6 chạy ở **mọi trang, kể cả Công việc**. Alt+↑/↓ và Esc xoá ô tìm chỉ chạy ở trang Tin nhắn/Cloud. Bấm chọn một hội thoại bằng Ctrl+K từ trang khác thì chuyển về trang Tin nhắn.
4. Không xử lý khi đang gõ tiếng Việt (IME) hoặc trình soạn ghi chú đang mở (như cũ).
5. `nav_open_cloud` tìm theo `send2me_id` (`chat::is_cloud_thread`). Chỉ khi `send2me_id` rỗng mới quay về so tên. Đổi tương tự cho chỗ tô đậm mục Cloud và đếm bạn bè trong `render_source_list_nav`.
6. Bảng phím tắt (Ctrl+/) thêm dòng **"Ctrl+1 … Ctrl+6 — Chuyển trang: Tin nhắn, Cloud, Danh bạ, Nhật ký, Ghi chú, Công việc"**.

Để sau, chờ chủ dự án đồng ý (Q4):
- thay 5 cờ bằng một trường `page: Page`;
- ngăn xếp lớp phủ giữ quyền Esc. Bản nháp:
  - `OverlayStack` với `push(kind)`, `pop(kind)`, `top()`;
  - mỗi khung hình chỉ lớp trên cùng được `consume_key(Esc)`;
  - đổi 27 chỗ `key_pressed(Escape)` sang hỏi ngăn xếp.

  Việc này đụng 44 chỗ trong 11 tệp và cần thử bằng tay từng cửa sổ, nên rủi ro cao.

Test:
- `current_page` cho mọi tổ hợp cờ (thứ tự ưu tiên giống `is_contacts_nav` hiện nay: Công việc > Ghi chú > Nhật ký > Danh bạ > Cloud > Tin nhắn);
- `page_for_digit` khi Nhật ký bật/tắt;
- phạm vi phím theo trang;
- phím mới không trùng `EXISTING_SHORTCUTS`;
- test ghim nguồn: `handle_navigation_shortcuts` không còn `if self.tasks_ui.open { return; }`, và `nav_open_cloud` dùng `is_cloud_thread`.

## 4. U12 – Công tắc cho trình đọc màn hình

- `render_toggle_switch(ui, value, label, pal)`: thêm tham số `label`. Sau khi vẽ thì gọi `resp.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, enabled, *value, label))`. AccessKit sẽ thấy vai trò CheckBox, có tên, và trạng thái `toggled` = bật/tắt.
- Phần khai báo tách thành hàm công khai `gui::a11y_widgets::describe_switch(resp, label, on)` để test gọi được. Tệp mới, vì `a11y.rs` cam kết không phụ thuộc egui.
- `settings_toggle_row` truyền `title`. 3 hàng trong Tiện ích truyền nhãn đang vẽ ("Gợi ý nhắc tên", …). 4 hàng ở `app_lock_ui.rs` truyền nhãn của hàng.
- Không đổi hình vẽ.

Test (headless, theo kiểu `tests/accesskit_focus.rs`):
- nút có vai trò `CheckBox`, tên đúng, `toggled` = `True`/`False`;
- bấm (giả lập sự kiện chuột) thì `toggled` đổi;
- test ghim nguồn: `render_toggle_switch` gọi `describe_switch`, và mọi nơi gọi đều truyền nhãn.

## 5. U11 – Thăm dò khi giữ Ctrl/Shift

Đề xuất: **để lại** (Q5, ghi trong báo cáo, không hỏi riêng nếu chủ dự án đồng ý mặc định). Lý do:
- "Chỉ thăm dò khi ô soạn có tiêu điểm" làm hỏng việc dán ảnh khi tiêu điểm không nằm ở ô soạn. Hiện nay dán ảnh vào hội thoại không cần tiêu điểm ở ô soạn.
- "Giảm tần suất" (ví dụ 50 ms) có thể bỏ lỡ lần bấm V ngắn. Độ dài một lần bấm phím thật chỉ đo được trên Windows.
- Logic thuần (`ClipboardPasteGate::poll`) đã có test. Phần cần đổi nằm trong `#[cfg(windows)]`, trên Linux không dịch được và không đo được CPU.

Nếu chủ dự án muốn làm thì làm tối thiểu:
- tách `paste_poll_interval(ctrl, shift) -> Option<Duration>` thành hàm thuần, có test;
- chỉ Shift (không có Ctrl) thì thăm dò 50 ms thay vì 16 ms. Shift chỉ cần cho Shift+Insert, mà Insert hiếm khi bấm nhanh hơn 50 ms;
- ghi rõ là chưa kiểm trên Windows.

## 6. Câu hỏi cho chủ dự án

| # | Câu hỏi | Mặc định đề xuất |
|---|---|---|
| Q1 | Tối đa mấy thông báo cùng lúc? | 3 |
| Q2 | Lỗi ghim đến khi nào? | Đến khi bấm X hoặc "Thử lại" (giữ như hiện nay) |
| Q3 | 24 lời gọi `show_toast` mang ⚠️ hoặc chữ "lỗi" xử lý thế nào? | Mức mới "Cảnh báo": màu cảnh báo, tự tắt sau 8 s |
| Q4 | Phím chuyển trang và phạm vi U8 lần này | Ctrl+1..6 cố định; làm lát nhỏ (Page, Ctrl+số, phím chạy ở Công việc, Cloud theo `send2me_id`); ngăn xếp Esc và bỏ 5 cờ để sau |
| Q5 | U11 | Để lại, ghi rõ lý do |

## 7. Quyết định của chủ dự án (2026-12-21, hỏi trong phiên)

- Q1, Q2: tối đa 3 thông báo; lỗi ghim đến khi bấm X hoặc "Thử lại".
- Q3: thêm mức "Cảnh báo", tự tắt sau 8 s.
- Q4: Ctrl+1..6 cố định. U8 chỉ làm lát nhỏ; ngăn xếp Esc và việc bỏ 5 cờ để sau.
- Q5: U11 để lại.

## 8. Chỉnh sau khi cài đặt và phản biện

- Quy tắc 2 của U3 chỉnh lại: một lỗi đang ghim chỉ nhường chỗ cho một lỗi mới hơn. Nếu cả 3 chỗ đều là lỗi, thông báo thường hoặc cảnh báo mới **không hiện** (vẫn ghi vào dòng trạng thái như cũ). Bản đầu bỏ lỗi cũ nhất cho mọi thông báo mới, trái với quyết định Q2.
- Quy tắc 4 của U3: thông báo trùng được làm mới thì chuyển lên vị trí mới nhất, để không bị bỏ ngay sau đó.
- U8:
  - Ctrl+1..6 không chạy khi giữ Alt (AltGr trên bàn phím châu Âu), khi Cài đặt đang mở hoặc khi có menu bật lên;
  - "đang ở Cloud" chỉ đúng khi hội thoại đang chọn là Cloud;
  - Ctrl+K từ trang Công việc/Ghi chú chỉ nhận chọn nếu đã chuyển được về trang Tin nhắn;
  - trên trang Công việc, khi bảng phím tắt mở, Esc đóng bảng và các phím ↑/↓/Enter/Ctrl+Enter/"/" không đi xuống danh sách công việc phía sau.
- U9:
  - các hàng vẽ riêng (Tiện ích, Khoá ứng dụng) có neo cuộn;
  - ẩn xuống khay thì ghi ngay thay đổi đang chờ.
- U12: không viết test "bấm thì trạng thái đổi" vì `render_toggle_switch` là hàm nội bộ. Test kiểm vai trò, tên và trạng thái qua `describe_switch`, cộng với test ghim nguồn: hàm vẽ gọi `describe_switch` và mọi nơi gọi đều truyền nhãn.
