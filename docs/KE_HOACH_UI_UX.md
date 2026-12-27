# Kế hoạch triển khai cải thiện UI/UX — `1807zalo`

> Viết khi giao diện còn dùng egui: các đường dẫn `src/gui*` bên dưới là của giao diện cũ, đã gỡ ngày 27/12/2026. Mã tương ứng nay ở `src/gpui_ui/`, xem [Kiến trúc hệ thống](KIEN_TRUC_HE_THONG.md).

> Nguồn: đợt review bằng bộ quy tắc `ui-ux-pro-max` (2026-12-16) và mockup
> "1807zalo – Thang cỡ chữ đề xuất". Tài liệu này là kế hoạch, chưa có mã nào được sửa.
>
> Phạm vi: app desktop egui (`src/gui*`), trang landing (`ctdozlite_landing/`), tài liệu thiết kế
> (`docs/DESIGN.md`), kiểm tra tự động (`scripts/check_invariants.py`, `tests/`).
> Không gồm: TUI `ratatui`, giao thức, crypto.

## 0. Nguyên tắc chung cho mọi PR

- **Một PR cho một mục tiêu**, mỗi PR tự đứng được và có thể revert riêng.
- **Theo `AGENTS.md`:** chuỗi hiển thị bằng tiếng Việt, comment và log bằng tiếng Anh; test đặt trong
  `tests/`, không dùng `#[cfg(test)]` trong `src/`; không gọi mạng, không đọc `session.json` thật;
  không commit hay push khi chưa được đồng ý.
- **Logic cần test thì tách thành hàm thuần trong một module `pub`**, theo mẫu đang có:
  `gui::responsive`, `gui::appearance` và `system_font` đều được `tests/rebrand_appearance_regressions.rs`
  gọi trực tiếp. `theme.rs` là `mod theme` riêng tư, nên dữ liệu cần test sẽ đặt ở module mới `pub`.
- **Cổng kiểm tra trước khi xin merge** (chạy đủ cả năm):

  ```bash
  python -B scripts/check_invariants.py
  ```

  ```bash
  cargo build --locked
  ```

  ```bash
  cargo test --locked
  ```

  ```bash
  cargo clippy --all-targets -- -D warnings
  ```

  ```bash
  cargo build --release --locked --bin ctdozlite
  ```

  Lưu ý: `docs/DE_XUAT_NANG_CAP.md` ghi clippy đang có lỗi cũ. Mỗi PR chỉ cần không thêm cảnh báo mới
  ở file mình chạm vào; việc dọn clippy là việc riêng.
- **Kiểm tra bằng mắt (thủ công, trên Windows):** mỗi PR có đổi giao diện phải đính kèm ảnh chụp
  Dark và Light ở **1020×700** và **480×360**, với Cỡ chữ **90%** và **125%** (theo Narrow-Pane Rule và
  Both Modes Rule trong `docs/DESIGN.md`).

## 1. Thứ tự và phụ thuộc

| Đợt | PR | Nội dung | Phụ thuộc | Rủi ro | Cỡ ước tính |
|---|---|---|---|---|---|
| 0 | PR-0a | Ngân sách chiều rộng: giữ vùng chat ≥ 440px, Info Drawer tự chuyển sang dạng nổi | — | Trung bình | ~250 dòng |
| 0 | PR-0b | Khung soạn tin không bị cắt đáy: đo chiều cao thật, thanh công cụ một hàng + menu "Thêm" | — | Trung bình | ~250 dòng |
| 0 | PR-0c | Header chat ở chiều rộng hẹp: giữ tên hội thoại, gom nút vào menu | PR-0a | Thấp | ~120 dòng |
| 1 | PR-1 | Module token màu + sửa tương phản | — | Thấp | ~300 dòng |
| 1 | PR-2 | Sửa nhanh chuỗi và icon (nút Sao chép) | — | Rất thấp | ~20 dòng |
| 1 | PR-3 | Landing: tương phản, focus, giảm chuyển động, tự host font | — | Thấp | ~250 dòng CSS/HTML |
| 2 | PR-4 | Nền móng thang cỡ chữ + ratchet R13 | — | Thấp | ~250 dòng |
| 2 | PR-5a…e | Chuyển 900 chỗ đặt cỡ chữ sang token, theo lô | PR-4 | Trung bình (bố cục) | 5 PR, mỗi PR 100–250 chỗ |
| 3 | PR-6 | Vòng focus bàn phím | PR-1 | Trung bình | ~200 dòng |
| 3 | PR-7 | Phím tắt điều hướng hội thoại | — | Thấp | ~350 dòng |
| 3 | PR-8 | Toast lỗi không tự tắt + "Thử lại" | — | Thấp | ~200 dòng |
| 3 | PR-9 | Theo thiết lập "giảm chuyển động" của hệ điều hành | — | Thấp | ~150 dòng |
| 4 | PR-10 | Gom màu viết cứng về palette + ratchet R14 | PR-1 | Trung bình | 175 chỗ, chia 2–3 PR |
| 4 | PR-11 | Bật AccessKit (trình đọc màn hình) + nhãn nút | PR-6 | Cao (phụ thuộc mới) | ~300 dòng + `Cargo.lock` |
| 4 | PR-12 | Rà vùng bấm tối thiểu 24px | PR-5 | Thấp | ~100 dòng |
| 4 | PR-13 | Đồng bộ `docs/DESIGN.md` với code bằng test | PR-1, PR-4 | Thấp | ~150 dòng |

Số hiệu R13/R14 là số kế tiếp sau R12 hiện có. Nếu ratchet kích thước file mà `docs/DE_XUAT_NANG_CAP.md`
đề xuất được làm trước và lấy R13, các luật dưới đây dời lên một số.

---

## Đợt 0 — Lỗi bố cục khi thu nhỏ cửa sổ (ưu tiên cao nhất)

**Hiện tượng** (ảnh chụp người dùng, cửa sổ ~1026×705, sidebar điều hướng đang thu gọn, Info Drawer mở):
vùng chat chỉ còn ~270px; tên hội thoại bị cắt còn "Vợ …"; thanh công cụ soạn tin rớt xuống hàng thứ hai
(nút hẹn giờ nằm riêng một hàng); ô nhập tin bị cắt ở mép dưới cửa sổ.

**Nguyên nhân trong code**

| # | Chỗ | Vấn đề |
|---|---|---|
| 1 | `workspace.rs:372`, `3292`, `6165` | Info Drawer gắn cố định (`SidePanel::right`) khi **cửa sổ** ≥ 880px, không xét vùng chat còn lại bao nhiêu. Ở 1026px: rail 62 + danh sách ~380 (người dùng kéo) + drawer 277 → chat chỉ còn ~300px trừ viền. |
| 2 | `workspace.rs:908-909` | Giới hạn rộng tối đa của danh sách hội thoại là `screen_w - left_rail_w - 320`, chỉ chừa 320px cho chat và **không trừ drawer**. |
| 3 | `workspace.rs:7694`, `COMPOSER_BASE_HEIGHT = 118` | Chiều cao dành cho khung soạn tin là hằng số, giả định thanh công cụ chỉ một hàng. Thanh công cụ dùng `horizontal_wrapped` (`workspace.rs:9377`), nên khi hẹp nó xuống hai hàng, cao thêm ~32px, và ô nhập bị đẩy ra ngoài đáy cửa sổ. |
| 4 | `workspace.rs:7686` | Số ký tự mỗi dòng ước theo 7,5px/ký tự cố định, nên sai khi đổi Cỡ chữ (zoom) hoặc khi gõ tiếng Việt có dấu; chiều cao thêm cho nhiều dòng cũng là ước lượng. |
| 5 | `workspace.rs:126-150` | Cụm nút trên header (tìm, tin tự xoá, gọi thoại, gọi video, drawer) giữ nguyên số nút ở mọi chiều rộng, nên tên hội thoại bị ép còn vài ký tự. |

### Quyết định đã chốt (2026-12-16)

Đã duyệt trên mockup "Bố cục cửa sổ hẹp" (canvas "1807zalo – Thang cỡ chữ đề xuất", trang 2):

| # | Câu hỏi | Quyết định |
|---|---|---|
| 1 | Thiếu chỗ cho ba cột thì làm gì? | **Phương án A:** Info Drawer chuyển sang dạng nổi đè lên chat; danh sách hội thoại giữ nguyên chiều rộng. Không dùng phương án B (tự co danh sách). |
| 2 | Vùng chat hẹp nhất bao nhiêu? | **`MIN_CHAT_WIDTH = 440px`.** |
| 3 | Thanh công cụ soạn tin khi hẹp? | **Luôn một hàng.** Nút không vừa gom vào nút "…" mở menu. Thứ tự giữ lại: Nhãn dán & Emoji → Gửi ảnh → Đính kèm → Ghi âm → Chụp màn hình → HD → Hẹn giờ (HD và Hẹn giờ vào menu trước). Vùng chat từ 290px trở lên hiện đủ 7 nút như hiện nay. |

### PR-0a. Ngân sách chiều rộng cho vùng làm việc

**Quy tắc mới** (thứ tự ưu tiên khi thiếu chỗ):
1. Vùng chat luôn rộng ít nhất `MIN_CHAT_WIDTH = 440px`.
2. Danh sách hội thoại **giữ nguyên chiều rộng người dùng đã kéo**; mở drawer không làm danh sách co lại.
3. Info Drawer chỉ gắn cạnh khi còn đủ chỗ cho cả ba cột; nếu không, nó tự hiện dạng **nổi** (trượt đè lên
   vùng chat, nền mờ phía sau, `Esc` hoặc bấm ra ngoài để đóng) — đúng dạng đang dùng khi cửa sổ < 880px.
4. Khi tự chuyển sang dạng nổi vì thiếu chỗ (thu nhỏ cửa sổ, hoặc mở app ở cửa sổ hẹp), drawer **tự đóng** để
   không che chat, nhưng **không ghi đè** lựa chọn "mở drawer" người dùng đã lưu; nới cửa sổ ra đủ rộng thì
   drawer mở lại và gắn cạnh theo lựa chọn đã lưu.

Áp vào ví dụ trong ảnh (1026px, rail 62, danh sách 380, drawer 277): chat chỉ còn 307 < 440 → drawer
chuyển sang dạng nổi, chat rộng ~584px. Drawer (rộng `0,27 × cửa sổ`, kẹp 276–340px) chỉ gắn cạnh từ khoảng **1208px** (rail thu gọn) hoặc
**1372px** (sidebar có nhãn 212px) với danh sách 380px.

**Việc cần làm**
1. Trong `src/gui/responsive.rs` (đã là `pub mod`, đang có test), thêm:
   - `pub const MIN_CHAT_WIDTH: f32 = 440.0;`
   - `pub enum DrawerPlacement { Hidden, Docked(f32), Overlay(f32) }`
   - `pub fn drawer_placement(screen_w, remaining_w, open)`: `remaining_w` là chiều rộng còn lại sau rail và
     danh sách (đo bằng `ctx.available_rect()` sau khi vẽ hai panel trái), nên dùng đúng chiều rộng danh sách
     người dùng đã kéo.
   - `pub fn info_drawer_width(screen_w)` (công thức cũ 0,85/0,27, kẹp 240–340 / 276–340).
   - `pub fn drawer_open_after_mode_change(...)`: quy tắc tự đóng / mở lại ở mục 4.
   - `pub fn conversation_list_max_width(screen_w, rail_w, list_min_w)`.
2. Giới hạn rộng tối đa của danh sách đổi thành `screen_w - rail_w - MIN_CHAT_WIDTH` (tối đa 420, không nhỏ
   hơn mức tối thiểu). Theo quyết định A, giới hạn này **không** trừ drawer: drawer không gắn được thì nổi.
3. Hai nhánh hiển thị drawer ở `workspace.rs:6120-6170` chọn theo `DrawerPlacement`, không theo
   `is_compact_w`. Nhánh `Esc` để đóng ở `workspace.rs:3283` cũng theo `Overlay`.
4. Mốc 880px/620px giữ cho sidebar điều hướng và chế độ rail của danh sách; chỉ riêng drawer chuyển sang
   quy tắc ngân sách.
5. Cập nhật mục Layout trong `docs/DESIGN.md`: "Info Drawer gắn cạnh khi chat còn ≥ 440px, ngược lại hiện
   nổi".

**Test** — thêm vào `tests/rebrand_appearance_regressions.rs` (đã test `responsive`) hoặc file mới
`tests/workspace_layout_regressions.rs`:
- Trường hợp trong ảnh (1026, 62, 380, mở) → `Overlay`, `chat_w ≥ 440`.
- 1400px, rail 62, danh sách 380, mở → `Docked`.
- Tổng `rail + list + drawer gắn + chat` không bao giờ vượt `screen_w`, với mọi `screen_w` từ 480 đến 2560
  (bước 10px) và mọi chiều rộng danh sách hợp lệ.
- Mở hay đóng drawer không đổi `list_w`.
- 480×360 (cửa sổ nhỏ nhất) vẫn cho `chat_w > 0` và danh sách ở dạng rail.

### PR-0b. Khung soạn tin không bị cắt đáy

**Việc cần làm**
1. **Thanh công cụ luôn một hàng:** bỏ `horizontal_wrapped` ở `workspace.rs:9377`. Tính số nút vừa chỗ từ
   chiều rộng hàng; nút không vừa gom vào một nút **"Thêm" (…)** mở menu, theo thứ tự ưu tiên giữ lại đã chốt:
   Nhãn dán & Emoji → Gửi ảnh → Đính kèm → Ghi âm → Chụp màn hình → HD → Hẹn giờ.
   - Nút còn hiện giữ nguyên thứ tự trái sang phải như hôm nay; chỉ bớt nút ở cuối danh sách ưu tiên.
   - Vạch ngăn giữa Chụp màn hình và Ghi âm chỉ vẽ khi cả hai nút cùng hiện.
   - Trong menu, HD hiện dạng bật/tắt kèm trạng thái ("Đang bật"); Hẹn giờ mở hộp hẹn giờ như nút hiện tại.
   - Hàm thuần `toolbar_layout(row_w) -> ToolbarLayout { visible, overflowed, show_divider }` đặt trong
     `responsive.rs`; cỡ nút, khoảng cách và thứ tự ưu tiên là hằng số cùng module.
2. **Đo chiều cao thật thay cho hằng số:** sau mỗi frame lưu chiều cao thực tế của khung soạn tin vào
   `ctx.data` (theo `thread_id`); frame sau dùng số đo đó trong `compute_chat_stream_height`.
   `COMPOSER_BASE_HEIGHT` chỉ còn là giá trị cho frame đầu tiên. Khi số đo đổi, gọi `request_repaint` một lần
   để tránh nhấp nháy.
3. **Ước dòng theo font thật:** thay `7,5px/ký tự` bằng layout galley của nội dung đang gõ (đã có font và
   zoom), giới hạn 5 dòng như hiện tại, quá thì ô nhập tự cuộn.
4. **Khung soạn tin luôn nằm trong cửa sổ:** vùng tin nhắn nhận phần còn lại sau khi trừ khung soạn tin, sàn
   48px như `compute_chat_stream_height` hiện có; khung soạn tin không bao giờ bị đẩy ra ngoài.

**Test** — `tests/composer_layout_regressions.rs`:
- Chat 268px: hiện 5 nút (Nhãn dán & Emoji, Gửi ảnh, Đính kèm, Chụp màn hình, Ghi âm) cộng nút "…";
  menu chứa đúng HD và Hẹn giờ.
- Chat ≥ 290px: hiện đủ 7 nút, không có nút "…".
- `toolbar_layout` ở 240, 268, 290, 320, 440, 652px: luôn vừa một hàng, có nút "Thêm" khi thiếu chỗ, nút Emoji
  luôn còn.
- Với mọi chiều cao cửa sổ ≥ 360 và chiều cao khung soạn tin đo được ≤ 50% cửa sổ:
  `vùng tin nhắn + khung soạn tin ≤ chiều cao khả dụng`.
- Test cũ trong `workspace.rs` (`compute_composer_layout`) giữ nguyên kết quả.

### PR-0c. Header chat ở chiều rộng hẹp

- Tên hội thoại được giữ tối thiểu ~140px (hoặc toàn bộ tên nếu ngắn hơn) trước khi cụm nút được vẽ.
- Thiếu chỗ thì gom theo thứ tự: Tìm trong hội thoại → Tin tự xoá → Gọi video vào menu "…"; Gọi thoại và nút
  Info Drawer luôn còn.
- Dòng phụ ("Đã kết bạn", "8 thành viên…") cắt bằng dấu "…" thay vì cắt cứng; tooltip hiện đủ.
- Hàm thuần `header_actions_fit(avail_w, title_min_w, buttons) -> (visible, overflowed)` trong
  `responsive.rs`; thay `compute_chat_header_actions_width*`.

**Test:** ở 300, 440, 600px tên còn ≥ 140px; nút drawer không bao giờ bị gom vào menu.

**Kiểm tra bằng mắt cho cả Đợt 0** (bắt buộc, trên Windows): kéo cửa sổ liên tục từ 1400px xuống 480px với
drawer mở và đóng, sidebar thu gọn và có nhãn, Cỡ chữ 90% và 125%; quay video ngắn hoặc chụp ở 1400, 1372, 1208,
1026, 880, 620, 480px. Không có mốc nào được phép cắt khung soạn tin hay ép chat dưới 440px khi drawer
gắn cạnh.

---

## Đợt 1 — Sửa nhanh, ít rủi ro

### PR-1. Module token màu và sửa tương phản

**Vấn đề** (số đo theo WCAG 2.1, cần ≥ 4.5:1 cho chữ thường, ≥ 3:1 cho viền và thành phần UI):

| Cặp màu | Hiện tại | Sau khi sửa |
|---|---|---|
| Dark: `primary #2563EB` dùng làm màu chữ trên canvas/sidebar (17 chỗ `.color(pal.primary)`) | 3.04–3.19 | `primary_text #60A5FA` ≈ 5–5.5 |
| Light: `primary` trên `bg_selected` | 3.88 | `primary_text #0055D4` ≈ 5.1 |
| Muted trên hàng đang chọn (Dark/Light) | 4.39 | dùng `text_secondary` khi hàng được chọn |
| Light: muted trên hàng hover | 4.45 | đậm muted thêm một bậc hoặc dùng `text_secondary` |
| Light: bong bóng nhận `#EEF0F3` trên canvas trắng | 1.14 (mờ ranh giới) | thêm viền `bubble_in_border` ≥ 1.5:1 hoặc canvas `#F5F7FA` |

**Việc cần làm**

1. Tạo `src/gui/tokens.rs` (`pub mod tokens` trong `src/gui.rs`): chứa hai bảng hằng `DARK` và `LIGHT`
   dạng `[u8; 3]` có tên trường, và hàm thuần `contrast_ratio(a, b) -> f32` theo công thức WCAG.
   Module chỉ chứa dữ liệu và toán, không phụ thuộc egui.
2. `ThemePalette::dark()` / `light()` trong `theme.rs` đọc từ `tokens` thay vì tự viết RGB. Hành vi ghi đè
   bằng `theme.json` giữ nguyên.
3. Thêm hai trường palette: `primary_text` và `text_on_selected_muted`, có trong cả hai chế độ và trong
   danh sách khoá của `theme.json` (cả hàm xuất file mẫu ở `theme.rs:389`).
4. Đổi 17 chỗ `.color(pal.primary)` dùng làm chữ sang `pal.primary_text`. Chỗ dùng `primary` làm nền hoặc
   viền giữ nguyên.
5. Danh sách hội thoại và menu: khi hàng ở trạng thái chọn hoặc hover, chữ phụ dùng `text_on_selected_muted`.
6. Bản Light: đặt `bubble_in_border` khác `bubble_in_bg`.

**Test** — `tests/theme_contrast_regressions.rs`:
- Mỗi cặp chữ/nền trong bảng trên đạt ≥ 4.5 ở cả hai chế độ.
- Viền focus (`primary_hover`) trên `bg_input` đạt ≥ 3.
- `contrast_ratio` cho kết quả chuẩn với các cặp mẫu (trắng/đen = 21, cùng màu = 1).

**Xong khi:** không còn cặp nào dưới ngưỡng trong bảng; ảnh chụp danh sách hội thoại có hàng đang chọn ở
cả hai chế độ.

### PR-2. Sửa nhanh chuỗi và icon

- `src/gui/messages.rs:2018`: `"📋 Copy"` → icon Lucide `copy` cộng chữ **"Sao chép"**; tooltip đổi thành
  "Sao chép đoạn code". Sau khi bấm, đổi nhãn thành "Đã chép" trong khoảng 1,5 giây.
- Rà nhanh các nhãn nút còn tiếng Anh trong `src/gui*` bằng grep chuỗi ASCII thuần trong `RichText::new`
  và `button(`. Chỉ sửa nhãn hiển thị, không đụng log.

**Test:** thêm vào `tests/font_icon_and_shortcut_regressions.rs` một test xác nhận nhãn nút sao chép là tiếng
Việt (hằng số hoá nhãn thành `pub const`).

### PR-3. Trang landing

| Việc | File | Chi tiết |
|---|---|---|
| Tương phản chữ phụ | `index.html` (và biến CSS dùng chung) | Dark `--text-muted: #5C6370` (2.32) → `#8B929E` (≈4.6); Light `#A0A1A7` (2.47) → `#6B6E76` (≈4.8). Cập nhật `ctdozlite_landing/DESIGN.md`. |
| Vòng focus | cả 5 trang | `:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }` cho `a`, `button`, `summary`, `[tabindex]`. |
| Link bỏ qua | cả 5 trang | `<a class="skip" href="#main">Bỏ qua tới nội dung</a>`, chỉ hiện khi nhận focus; thêm `id="main"` cho vùng nội dung. |
| Giảm chuyển động | `contributors`, `disclaimer`, `issues`, `privacy` | Chép khối `@media (prefers-reduced-motion: reduce)` đang có ở `index.html`. |
| Tự host font | cả 5 trang | Tải woff2 Be Vietnam Pro (400/600/700, subset `latin`+`vietnamese`) vào `ctdozlite_landing/assets/fonts/`, khai báo `@font-face` với `font-display: swap`, bỏ link `fonts.googleapis.com`. Kèm file giấy phép OFL. |
| Thống nhất nhận diện | `index.html`, `DESIGN.md` landing | Màu nhấn landing chuyển sang xanh của app (`#2563EB` Dark / `#0068FF` Light), font chữ chính Be Vietnam Pro; giữ tông nền Atom One Dark nếu muốn. Bước này đổi diện mạo trang, nên làm cuối PR và cần bạn duyệt ảnh. |

**Test** — `tests/landing_a11y.py` (chạy như các file `.py` đang có trong `tests/`, chỉ đọc file, không mạng):
- Mỗi trang có `:focus-visible`, `prefers-reduced-motion` và link bỏ qua.
- Không còn chuỗi `fonts.googleapis.com`.
- Tính tương phản của các biến `--text*` trên `--bg*` ở cả hai theme, phải ≥ 4.5.

---

## Đợt 2 — Thang cỡ chữ

Thiết kế chi tiết và so sánh trước/sau nằm trong mockup. Tóm tắt:

| Token | Cỡ / dòng (pt egui) | Dùng cho |
|---|---|---|
| `Caption` | 11 / 15 | giờ, trạng thái gửi, badge, nhãn nhóm, tiêu đề mục sidebar |
| `Label` | 12 / 16 | xem trước tin, tab, tên người gửi |
| `Body` | 13,5 / 19 | nội dung bubble, ô soạn tin, ô tìm kiếm, tên hội thoại, mục điều hướng |
| `Title` | 15 / 20 | tên hội thoại trên header, tiêu đề hộp thoại |
| `Heading` | 18 / 24 | tiêu đề trang Cài đặt, màn hình trống, đăng nhập QR |

Ngoại lệ có tên: `EmojiJumbo` (tin chỉ có emoji), `AvatarInitial` (chữ cái avatar, theo cỡ avatar),
`Mono` (khối code), `IconGlyph` (glyph Lucide, theo cỡ icon).

**Về tuỳ chọn "Cỡ chữ":** app đã có sẵn (Cài đặt → Giao diện, 90/100/110/125%, `settings.font_scale` →
`ctx.set_zoom_factor`, chặn trong 0,5–3,0). Kế hoạch **dùng lại tuỳ chọn này**, không thêm thanh trượt
thứ hai. Mockup đã được sửa lại cho khớp (90/100/110/125%).

### PR-4. Nền móng

1. Tạo `src/gui/type_scale.rs` (`pub mod type_scale`):
   - `pub enum TextRole { Caption, Label, Body, Title, Heading, EmojiJumbo, AvatarInitial, Mono }`
   - `pub const fn size(role) -> f32`, `pub const fn line_height(role) -> f32`
   - `pub const MIN_TEXT_SIZE: f32 = 11.0`
   - `pub fn map_legacy_size(px: f32) -> TextRole`: bảng quy đổi dùng cho migration và test.
2. Trong `theme.rs`, thêm helper dựng `FontId` từ `TextRole` và độ đậm (`Regular` hoặc `SemiBold`; SemiBold
   dùng `FontFamily::Name("semibold")` đang có ở `theme.rs:585`).
3. Thêm phần mở rộng cho `RichText` để viết `RichText::new(t).role(TextRole::Caption)`.
4. Ratchet **R13 `font-size-literal-ratchet`** trong `scripts/check_invariants.py`:
   - Đếm `.size(<số>)`, `FontId::proportional(<số>)`, `FontId::monospace(<số>)`, `FontId::new(<số>` trong mã
     production của `src/gui*`, trừ `theme.rs` và `type_scale.rs`.
   - Hằng `MAX_FONT_SIZE_LITERALS = 900` (số đếm hiện tại); vượt thì báo lỗi, kèm gợi ý dùng `TextRole`.
   - Mỗi PR-5x hạ hằng số này xuống đúng số còn lại.
   - Thêm luật vào bảng "Automated Rule Enforcement" trong `AGENTS.md`.

**Test** — `tests/type_scale_regressions.rs`:
- Mọi token chữ thường ≥ `MIN_TEXT_SIZE`.
- Thang tăng dần đúng thứ tự Caption < Label < Body < Title < Heading.
- `map_legacy_size` quy đổi đúng các mốc: 7,5 / 8,8 / 9,5 / 10,5 → `Caption`; 12,2 → `Label`;
  13,8 → `Body`; 14,5 → `Title`; 18 → `Heading`.
- Chiều cao dòng ≥ 1,3 × cỡ chữ.

### PR-5a…e. Chuyển theo lô

Quy đổi chung:

| Cỡ cũ | Số chỗ | Token mới |
|---|---|---|
| 7,5–10,8 | 59 | `Caption`, hoặc đổi sang icon nếu là glyph trang trí |
| 11–11,8 | 283 | `Caption` (meta) hoặc `Label` (chữ phụ có nghĩa) — chọn theo vai trò |
| 12–12,8 | 350 | `Label` |
| 13–14,2 | 163 | `Body` |
| 14,5–16,5 | 37 | `Title` |
| 17–22 | 8 | `Heading` hoặc ngoại lệ có tên |

| PR | Phạm vi | Ghi chú bố cục |
|---|---|---|
| 5a | 59 chỗ dưới 11px | Badge chưa đọc thành pill cao 18px, rộng tối thiểu 18px, chứa được "99+" (`workspace.rs:1469, 2151`). Trái tim trên chấm cảm xúc (`workspace.rs:2192, 2500`) vẽ bằng icon thay cho ký tự 7,5px. Nhãn "Trưởng nhóm" (`workspace.rs:4420`) và "nháp" (`workspace.rs:2430`) lên 11px. |
| 5b | `src/gui/workspace.rs` | Danh sách hội thoại, sidebar, header. Chiều cao hàng tính từ galley, không cố định. |
| 5c | `src/gui/messages.rs`, `poll_card.rs`, `reactions_dialog.rs` | Bubble, meta, pill cảm xúc. Giữ No-Clip Rule: kiểm hàng pill trên bubble sticker 116px. |
| 5d | `src/gui/modals.rs` | Cài đặt, hộp thoại, xem ảnh, in ảnh. File lớn nhất (18k dòng), có thể tách 2 PR. |
| 5e | Phần còn lại (`gui.rs`, `app_lock_ui.rs`, `stickers.rs`, `attachments.rs`…) | Hạ `MAX_FONT_SIZE_LITERALS` về 0, rồi đổi R13 thành luật cấm hẳn. |

Mỗi lô: chỉ đổi cỡ chữ, không đổi màu hay logic; ảnh chụp trước/sau ở 480×360 và 1020×700, Cỡ chữ 125%.

---

## Đợt 3 — Tương tác và bàn phím

### PR-6. Vòng focus bàn phím

- Hiện chỉ ô nhập (`styled_input_frame`, `theme.rs:572`) có viền focus. 186 chỗ `Sense::click()` vẽ tay
  không hiện focus khi Tab tới.
- Thêm helper `paint_focus_ring(ui, &response, rect, rounding, pal)` trong `theme.rs`: nét 2px màu
  `primary_hover`, lệch ra ngoài 2px, chỉ vẽ khi `response.has_focus()` và lần nhập gần nhất là bàn phím
  (để click chuột không hiện vòng).
- Đặt `visuals.widgets.*` cho widget egui chuẩn để nút thường cũng có vòng cùng kiểu.
- Áp dụng theo nhóm: hàng hội thoại, mục sidebar, nút icon header, nút trên thanh hover bubble, pill cảm xúc,
  mục Cài đặt.

**Test:** tương phản vòng focus đã nằm trong PR-1. Thêm test cho hàm thuần quyết định có vẽ vòng hay không
(`should_show_focus_ring(has_focus, last_input_was_keyboard)`).

### PR-7. Phím tắt điều hướng hội thoại

Phím đang dùng (không được trùng): `Ctrl+Q`, `Ctrl+L`, `Ctrl+P`, `Ctrl+F` (trong chat), `Alt+A`,
`Ctrl+Shift+A`, `Ctrl+Shift+X`, `Esc`, và `M`/`V`/`R`/`]` trong cửa sổ gọi và xem ảnh. `Ctrl+K` và `Ctrl+/`
đang trống.

| Phím | Hành động |
|---|---|
| `Ctrl+K` | Mở hộp "Chuyển nhanh": gõ tên (không dấu cũng được, dùng lại chuẩn hoá FTS), ↑/↓ để chọn, Enter để mở |
| `Alt+↑` / `Alt+↓` | Sang hội thoại trước / sau trong danh sách đang hiển thị |
| `Alt+Shift+↑` / `Alt+Shift+↓` | Sang hội thoại chưa đọc trước / sau |
| `Esc` | Đóng lần lượt: popover → Info Drawer → hộp tìm kiếm |
| `Ctrl+/` | Bảng tra phím tắt |

Trên macOS dùng `Cmd` thay `Ctrl` (theo `modifiers.command` như các phím hiện có).

- Hàm thuần trong module mới `pub mod gui::navigation`:
  `next_conversation(ids, current, Direction, unread_only, is_unread) -> Option<usize>` và
  `quick_switch_matches(query, items, limit)`.
- Không đổi phím khi đang soạn tin có IME (xem `tests/ime_commit_integration.rs`).

**Test** — thêm vào `tests/font_icon_and_shortcut_regressions.rs`: đi qua đầu/cuối danh sách, danh sách rỗng,
không có tin chưa đọc, tìm không dấu ("ha long" khớp "Hạ Long"), không trùng bảng phím đang có.

### PR-8. Toast lỗi không tự tắt

- Hiện có 197 lời gọi `show_toast`, khoảng 20 trong đó báo lỗi ("Không thể…", "Lỗi tải về…") và tự tắt sau
  3,2–4,8 giây (`modals.rs:2160`).
- Thêm `enum ToastKind { Info, Success, Error }` và `show_error_toast(msg, retry: Option<RetryAction>)`.
- Toast lỗi: không tự tắt, có nút ✕, có nút "Thử lại" nếu có hành động, dùng `danger`, đặt sẵn để
  AccessKit đọc như thông báo (PR-11).
- Hàm thuần `toast_lifetime_ms(kind, text_len, has_action) -> Option<u64>` (`None` nghĩa là không tự tắt).
- Đổi khoảng 20 chỗ gọi lỗi. Chế độ khoá app và "ẩn nội dung thông báo" phải giữ nguyên
  (`prepare_toast_payload`).

**Test** — `tests/toast_regressions.rs`: lỗi không tự tắt; Info vẫn 3,2/4,8/6 giây như cũ; khi app khoá,
nội dung vẫn bị che.

### PR-9. Theo thiết lập "giảm chuyển động" của hệ điều hành

- Chỉ dùng để đặt giá trị **mặc định ở lần chạy đầu** (chưa có file cài đặt); người dùng đổi trong Cài đặt
  thì giữ lựa chọn của họ.
- Windows: `SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION)` qua `windows-sys` đã có (cùng cách
  `system_font.rs:289`).
- Linux: `gsettings get org.gnome.desktop.interface enable-animations`, parse như
  `parse_gsettings_font_family`.
- macOS: `defaults read com.apple.universalaccess reduceMotion` (theo hướng hiện tại ưu tiên Windows,
  phần macOS có thể để sau).
- Hàm thuần `parse_enable_animations(raw) -> Option<bool>` và `default_animations_enabled(os_reduce_motion)`.

**Test:** parse các chuỗi `true`, `false`, `'true'`, rỗng, rác; mặc định đúng khi không đọc được.

---

## Đợt 4 — Nền tảng dài hạn

### PR-10. Gom màu viết cứng về palette

- Ngoài `theme.rs` còn 175 chỗ `Color32::from_rgb` hoặc `from_rgba_*`: `modals.rs` 84, `messages.rs` 46,
  `workspace.rs` 38, `gui.rs` 7, `app_lock_ui.rs` 2. Các màu này không ghi đè được bằng `theme.json`.
- Phân loại từng chỗ:
  (a) đã có token tương đương → dùng token;
  (b) màu trạng thái mới → thêm trường palette cho cả hai chế độ;
  (c) màu được phép viết cứng (ba nút macOS, màu avatar trong `avatar_color_for`, màu thương hiệu bên thứ ba)
  → chuyển thành `const` có tên trong `tokens.rs`.
- Ratchet **R14 `palette-only-ratchet`**: đếm `Color32::from_rgb*` ngoài `theme.rs` và `tokens.rs`, hạ dần về 0.

**Test:** test của PR-1 mở rộng cho các token mới; `theme.json` mẫu xuất ra có đủ khoá mới.

### PR-11. Bật AccessKit (trình đọc màn hình)

- Bật feature `accesskit` cho `eframe` trong `Cargo.toml`.
  Cập nhật `Cargo.lock` (cần mạng tới crates.io).
- Gắn tên tiếng Việt cho nút chỉ có icon và widget vẽ tay bằng `response.widget_info(...)`. Hiện có 223
  `on_hover_text` có thể dùng lại làm tên.
- Hàng hội thoại đọc thành: "Nhóm Dự án Hạ Long, 2 tin chưa đọc, 14:15, Phạm Quốc Việt: …".
- Tin mới và toast lỗi (PR-8) được báo qua vùng thông báo (live region).
- **Rủi ro cần đo trước khi merge:** kích thước binary (hiện ~47,6 MB, ~17,2 MB khi strip), RAM lúc chờ
  (~97 MB), thời gian build. Trên Linux kéo thêm `zbus`. Nếu tăng quá ngưỡng chấp nhận được, cân nhắc chỉ bật
  trên Windows bằng `cfg`.
- **Kiểm tra thủ công:** NVDA trên Windows 11 (bắt buộc), Narrator; Orca/VoiceOver nếu có máy.

**Test:** hàm thuần dựng nhãn truy cập cho hàng hội thoại và bubble (`accessible_row_label(...)`).

### PR-12. Vùng bấm tối thiểu

- Ngưỡng WCAG 2.2 cho con trỏ: ≥ 24×24px (hoặc đủ khoảng cách).
- Rà `small_button`, nút trên thanh hover bubble, nút ✕ của toast, nút trên pill; menu ngữ cảnh 28px là đạt.
- Thêm `pub const MIN_HIT_TARGET: f32 = 24.0` trong `type_scale.rs` hoặc `responsive.rs`, và helper nới vùng
  bấm mà không đổi kích thước vẽ.

### PR-13. Đồng bộ `docs/DESIGN.md` với code

- Hiện tài liệu đã lệch code (ví dụ `dark-border` ghi `#34363B`, code là `#383A40`).
- Test `tests/design_doc_sync.rs`: đọc frontmatter YAML của `docs/DESIGN.md`, so từng khoá màu với
  `gui::tokens` và từng mục `typography` với `gui::type_scale`. Lệch thì test đỏ, ghi rõ khoá nào.
- Cập nhật mục Typography của `DESIGN.md` bằng bảng 5 bậc và quy tắc "không dưới 11px".

---

## 2. Ngoài phạm vi kế hoạch này

- Tách các file lớn (`modals.rs`, `workspace.rs`…) và dọn clippy: đã có trong `docs/DE_XUAT_NANG_CAP.md`.
  Nên làm trước PR-5d và PR-10 nếu được, vì hai PR đó chạm nhiều vào `modals.rs`.
- Giao diện TUI (`src/tui.rs`).
- Thiết kế lại bố cục hoặc thêm tính năng mới.

## 3. Rủi ro chung và cách giảm

| Rủi ro | Cách giảm |
|---|---|
| Đổi cỡ chữ làm vỡ bố cục ở cửa sổ hẹp | Chia lô PR-5, ảnh chụp 480×360 bắt buộc, chiều cao tính từ galley |
| Người dùng đã có `theme.json` riêng | Trường mới có giá trị mặc định khi thiếu khoá; không đổi tên khoá cũ |
| Xung đột merge vì file lớn | Làm PR-5d và PR-10 ngay sau khi tách file, hoặc chia nhỏ theo khu vực |
| AccessKit tăng kích thước và RAM | Đo trước, có phương án chỉ bật trên Windows |
| Phím tắt mới trùng phím của hệ điều hành hoặc bộ gõ | Kiểm với UniKey/EVKey và IME tiếng Việt của Windows |

## 4. Theo dõi tiến độ

- [x] PR-0a Ngân sách chiều rộng, drawer tự chuyển dạng nổi (chờ kiểm tra bằng mắt trên Windows)
- [x] PR-0b Khung soạn tin không bị cắt đáy (chờ kiểm tra bằng mắt trên Windows)
- [x] PR-0c Header chat ở chiều rộng hẹp (chờ kiểm tra bằng mắt trên Windows)
- [x] PR-1 Token màu và tương phản (chờ kiểm tra bằng mắt trên Windows)
- [x] PR-2 Nút Sao chép và nhãn tiếng Việt (chờ kiểm tra bằng mắt trên Windows)
- [x] PR-3 Landing: tương phản, focus, link bỏ qua, giảm chuyển động, tự host Be Vietnam Pro (bước "Thống nhất nhận diện" màu nhấn chưa làm, chờ duyệt ảnh)
- [x] PR-4 Nền móng thang cỡ chữ + R13 (chờ kiểm tra bằng mắt trên Windows)
- [x] PR-5a Chữ dưới 11px, badge dạng pill, tim bằng icon
- [x] PR-5b `workspace.rs`
- [x] PR-5c `messages.rs` và thẻ liên quan
- [x] PR-5d `modals.rs`
- [x] PR-5e Phần còn lại, R13 thành luật cấm (ngưỡng 0) — cả Đợt 2 chờ kiểm tra bằng mắt trên Windows
- [x] PR-6 Vòng focus (chờ kiểm tra bằng mắt trên Windows)
- [x] PR-7 Phím tắt điều hướng (chờ thử với UniKey/EVKey và IME trên Windows)
- [x] PR-8 Toast lỗi
- [x] PR-9 Giảm chuyển động theo hệ điều hành (phần Windows chưa biên dịch thử được trong container)
- [x] PR-10 Màu về palette + R14 (ngưỡng 0)
- [x] PR-11 AccessKit (chờ thử NVDA/Narrator trên Windows và đo RAM)
- [x] PR-12 Vùng bấm tối thiểu
- [x] PR-13 Đồng bộ `DESIGN.md`
