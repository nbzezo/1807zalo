# Kế hoạch: kiểu giao diện "Chiều sâu"

> Trạng thái: **bước 1 (màu) và bước 2 (chiều sâu) đã gộp vào `claude/ecstatic-volta-wgrxhp`** 27/12/2026. Bước 3 chưa làm.
> Bản mẫu: canvas "1807zalo: đề xuất giao diện Windows học từ macOS" (riêng tư của người duyệt).
> Đường dẫn tệp trong tài liệu này lấy từ nhánh `claude/ecstatic-volta-wgrxhp` tại `9cde90a`.
> S11 có thể đổi tên tệp; khi bắt đầu phải đối chiếu lại.

## 1. Mục tiêu

Thêm một **kiểu giao diện** thứ hai, có chiều sâu thị giác, làm lựa chọn bên cạnh giao diện hiện
tại. Người đang dùng không thấy gì thay đổi cho đến khi tự chọn.

- **Chế độ** (đã có): Sáng / Tối / Hệ thống, trường `theme_mode`.
- **Kiểu** (mới): Tiêu chuẩn / Chiều sâu, trường `theme_style`, mặc định Tiêu chuẩn.

Hai lựa chọn độc lập: "Hệ thống + Chiều sâu" tự đổi sáng/tối theo máy và giữ kiểu. Nút mặt
trời/mặt trăng trên thanh tiêu đề chỉ đổi chế độ.

## 2. Quyết định đã chốt

| Việc | Quyết định |
|---|---|
| Tên hiển thị | "Tiêu chuẩn" và "Chiều sâu". Không dùng chữ "macOS" (tránh nhầm với nút cửa sổ kiểu macOS của S10.2 và bản cài cho máy Mac) |
| Frontend | Chỉ GPUI. Không làm trên egui |
| Thời điểm | Sau S11.1. Tách nhánh từ nhánh tích hợp GPUI, không từ `main` |
| Nút cửa sổ | Không đổi theo kiểu; vẫn theo hệ điều hành và `CTDOZLITE_WINDOW_CONTROLS` |
| Mica / Acrylic | Không có trong bản đầu (Windows 10 và Linux không có; nền trong khó giữ tương phản) |
| Bố cục | Không đổi cấu trúc; chỉ đổi cách vẽ khi kiểu là Chiều sâu |
| Thứ tự | Màu → Chiều sâu → Chuyển động; mỗi bước một lượt duyệt riêng |
| Chuyển động | Việc riêng, vì áp dụng cho cả kiểu Tiêu chuẩn |

Khác bản mẫu đầu tiên, đã bỏ: thẻ trắng nổi cho hội thoại đang chọn (giữ nền màu nhấn), chuyển sắc
trên bong bóng, ô tìm trên thanh tiêu đề, các bậc bo góc 9/14/22.

## 3. Điều kiện bắt đầu

- [x] S11.1 đã gộp; egui không còn trong cây mã.
- [x] Người duyệt xác nhận bắt đầu; đã báo phiên chuyển GPUI trước khi viết mã.
- [x] Đối chiếu lại đường dẫn tệp ở mục 4–6 với cây mã lúc đó.
- [ ] `python -B scripts/check_invariants.py`, `cargo test --locked` và
      `cargo test --features gpui-tests` xanh trên nhánh gốc trước khi sửa.

## 4. Bước 1: lựa chọn Kiểu và bảng màu

Kết quả nhìn thấy: Cài đặt có hàng "Kiểu giao diện"; chọn Chiều sâu thì màu đổi, hình khối chưa đổi.

### 4.1. Cài đặt

- `src/app_core/settings.rs`: thêm `theme_style: ThemeStyle` cạnh `theme_mode`, `#[serde(default)]`.
  `ThemeStyle { Classic, Depth }` đặt ở `src/ui_core/appearance.rs`, ghi dạng `"classic"` / `"depth"`,
  **giá trị lạ đọc thành `Classic`** (bản mới hơn ghi giá trị khác thì bản này không hỏng).
- `src/backup_extras.rs`: thêm `"theme_style"` vào danh sách khoá được sao lưu.
- Test: `tests/backup_extras_regressions.rs` (đi và về), test mới cho giá trị lạ và tệp cũ thiếu trường.

### 4.2. Token và bảng màu

- `src/ui_core/tokens.rs`: thêm `DEPTH_LIGHT`, `DEPTH_DARK` (`PaletteTokens` đủ 37 trường) và
  `styled(dark, style)`. Giữ `palette(dark)` cho nơi đang gọi.
- Ba điểm màu của nền chuyển sắc là hằng trong `tokens::fixed` (R14):
  `DEPTH_LIGHT_BACKDROP`, `DEPTH_DARK_BACKDROP`.
- `src/ui_core/palette.rs`: giữ `built_in(dark)`; thêm `built_in_styled(dark, style)` và cho
  `load_with_custom_override` nhận kiểu. `ThemePalette` **chỉ chứa màu**, không thêm trường kiểu.
- `theme.json`: kiểu Tiêu chuẩn đọc `dark` / `light` như cũ; kiểu Chiều sâu đọc `depth_dark` /
  `depth_light`. Tệp mẫu xuất ra có đủ bốn mục. Tệp cũ không đổi nghĩa.
- Màu nhấn và màu bong bóng người dùng tự đặt (`apply_custom_colors`) áp dụng cho cả hai kiểu.

Giá trị chính (đủ bảng ở `src/ui_core/tokens.rs`), đã qua test tương phản. Bong bóng gửi đi không dùng
`#0068FF` như bản mẫu, vì giờ gửi màu nhạt trên nền đó dưới 4,5:1:

| Token | Chiều sâu sáng | Chiều sâu tối |
|---|---|---|
| Nền chuyển sắc (165°) | `#E6EEF8` → `#EEF2F8` → `#F6F1EE` | `#1A2431` → `#1B2029` → `#25202A` |
| `bg_app`, `bg_sidebar` (màu đặc dự phòng) | `#EEF2F8` | `#1B2029` |
| `bg_chat_canvas` | `#FFFFFF` | `#17191E` |
| `bg_elevated` | `#FFFFFF` | `#2F343E` |
| `bg_popover` | `#FDFDFE` | `#272B33` |
| `bg_input` | `#EDF0F5` | `#292D35` |
| `bubble_in_bg` | `#FFFFFF` | `#292D35` |
| `bubble_out_bg` | `#005FE8` | `#005FE8` |
| `text_primary` / `secondary` / `muted` | `#1B1D22` / `#474E5C` / `#565E6D` | `#F1F3F6` / `#C3C9D3` / `#A4ACB9` |

Các trường còn lại lấy từ `LIGHT` / `DARK` rồi chỉnh cho đạt test.

### 4.3. GPUI

- Chỗ vẽ biết kiểu qua `ThemePalette::is_deep`, cạnh `is_dark` (bước 2). Không cần Global riêng, và các hàm
  bóng giữ nguyên tham số.
- `AppSettings::palette` tự lấy kiểu từ cài đặt, nên `shell.rs` và `launch.rs` không phải sửa.
- `src/gpui_ui/views/settings_look.rs`: hàng "Kiểu giao diện" ngay dưới "Chế độ hiển thị", hai thẻ
  xem trước, dùng `Press` với vai trò `RadioButton` như hàng chế độ. Dùng lại `SettingsEvent::Look`.
- `src/ui_core/settings_search.rs`: thêm mục để ô tìm trong Cài đặt thấy "Kiểu giao diện".

### 4.4. Test và tài liệu

- `tests/theme_contrast_regressions.rs`: chạy mọi cặp hiện có cho cả bốn bảng. Thêm: chữ chính,
  chữ phụ, chữ mờ và chữ màu nhấn đạt 4,5:1 trên **cả ba điểm màu** của nền chuyển sắc.
- `tests/design_doc_sync.rs`: nhận thêm tiền tố `depth-dark-` / `depth-light-`.
- `tests/gpui_theme.rs`: đổi kiểu thì bảng màu đang dùng đổi; kiểu Tiêu chuẩn cho đúng bảng cũ.
- `docs/DESIGN.md`: thêm màu vào frontmatter và mục "Kiểu Chiều sâu".

### 4.5. Nghiệm thu

- Kiểu Tiêu chuẩn: ảnh chụp các màn hình chính **không đổi một điểm ảnh** so với trước.
- Đổi kiểu có hiệu lực ngay, không cần khởi động lại; lưu và nạp lại đúng.
- Tệp cài đặt và bản sao lưu của bản cũ nạp bình thường.

## 5. Bước 2: chiều sâu

Kết quả nhìn thấy: nền liền mạch, vùng nội dung là tấm trong nhẹ gần như cùng một nền với danh sách, ô soạn tin nổi.

### 5.1. Việc làm (chỉ khi kiểu là Chiều sâu)

| Việc | Chỗ sửa dự kiến |
|---|---|
| Vẽ nền chuyển sắc một lần ở gốc cửa sổ | `shell.rs` (thay cho `.bg(bg_app)` ở gốc) |
| Thanh tiêu đề, điều hướng, danh sách hội thoại để nền xuyên qua, bỏ đường kẻ ngăn | `title_bar.rs`, `views/nav.rs`, `views/inbox.rs` |
| Vùng nội dung thành tấm bo 12, trong nhẹ (55% sáng, 45% tối), không bóng (người dùng chọn 28/12/2026), cách mép phải và đáy 8 | `views/workspace.rs`, `views/chat.rs`, `views/chat_header.rs` |
| Ô soạn tin nổi bo 18, có bóng (hiện bo 12, nền `bg_input`) | `views/composer_view.rs` |
| Bảng thông tin nằm trong tấm, nền nhạt hơn một bậc | `views/info_panel.rs` |
| Thang bóng ba mức `elevation(1..=3)` | `gpui_ui/theme.rs` |
| Các trang khác (Ghi chú, Công việc, Danh bạ, Cloud, Nhật ký) dùng chung tấm nội dung | `views/*_page.rs`, soát từng trang |

Thang bóng (điểm, trước khi nhân cỡ chữ):

| Mức | Dùng cho | Sáng | Tối |
|---|---|---|---|
| 1 | Ô lọc đang chọn, thẻ nhỏ | 0/1 mờ 2, đen 10% | 0/1 mờ 2, đen 40% |
| 2 | Ô soạn tin, menu, chú giải | mức 1 + 0/8 mờ 24, đen 10% | mức 1 + 0/10 mờ 28, đen 38% |
| 3 | Cửa sổ lớn: Cài đặt, tìm nhanh, chia sẻ, hồ sơ | 0/2 mờ 6 + 0/28 mờ 70, đen 30% | 0/2 mờ 8 + 0/32 mờ 80, đen 62% |

Bóng của kiểu Tiêu chuẩn (`popup_shadow`, `sheet_shadow`…) giữ nguyên số.

### 5.2. Ràng buộc

- GPUI không cắt nội dung theo góc bo: phần tử nào phủ kín góc của tấm thì phải tự bo (`SHEET_RADIUS`) hoặc
  để tấm lộ ra (`theme::through`). Trang mới dùng `theme::sheet` và trừ `Columns::gap` khi tính bề rộng.
- Người dùng tự đặt `bg_app` trong theme.json thì màu đó thay nền chuyển sắc.
- Chỉ dùng bậc bo góc đã có trong `DESIGN.md` (4/6/8/10/11/12/16/18).
- Cửa sổ 480×360 vẫn dùng được: dưới ngưỡng hẹp, lề của tấm về 0 và tấm hết bo. Soát quy tắc
  No-Clip cho thanh công cụ ô soạn tin và tiêu đề hội thoại.
- Cửa sổ phóng to và khung không có bộ ghép hình trên Linux: nền và bóng không lệch.
- Ảnh nền hội thoại (`use_avatar_as_wallpaper`) nằm trong tấm, bo theo tấm.

### 5.3. Đo hiệu năng (bắt buộc trước khi duyệt)

Phiên GPUI chưa đo nền chuyển sắc lớn và bóng trên tấm hiện thường trực. Đo cả hai kiểu, cùng nội dung:

| Phép đo | Máy | Ngưỡng |
|---|---|---|
| CPU khi rảnh 30 giây | Windows có GPU; Windows máy ảo không GPU; Linux Xvfb dựng hình phần mềm | Chiều sâu không quá Tiêu chuẩn 10% và vẫn gần 0 |
| CPU khi rê chuột liên tục 10 giây | như trên | không quá Tiêu chuẩn 25% |
| Cuộn 500 tin | như trên | không rớt khung hình thấy được |
| Bộ nhớ thường trú | như trên | tăng dưới 10 MB |

Vượt ngưỡng thì lùi theo thứ tự: bóng mức 2 còn một lớp → nền chuyển sắc thành màu đặc `bg_app`.

Kết quả trên Linux Xvfb, dựng hình phần mềm, 1440×900, bản tối (Windows chưa đo):

| Phép đo | Tiêu chuẩn | Chiều sâu |
|---|---|---|
| Để yên 10 giây, không có hoạt ảnh | dưới 0,1% một nhân | dưới 0,1% một nhân |
| Rê chuột trong Chat đang có hoạt ảnh tải, 6 giây, trung bình ba lượt | khoảng 49% một nhân | khoảng 62% một nhân (+27%) |
| Bộ nhớ thường trú | 227 MB | 226 MB |

Đo lại sau khi gộp, bản tối ưu, cửa sổ 1300×800, rê chuột dày trong Chat, sáu lượt mỗi kiểu: Tiêu chuẩn khoảng 15%
một nhân, Chiều sâu khoảng 20% (+39%, thêm khoảng 6% một nhân); bóng mức 2 còn một lớp chỉ giảm về +34%. Vượt
ngưỡng 25%, nhưng chỉ đo được khi vẽ bằng CPU. Người dùng quyết định ngày 27/12/2026 chưa tối ưu cho máy không có
card đồ họa, nên giữ nguyên nền và bóng. Số đo trên Windows có card đồ họa còn thiếu vì môi trường dựng không có.

Bản đầu dùng hai lớp `linear_gradient` tốn hơn gấp đôi mỗi khung hình. Bản hiện tại (`theme::backdrop`) ghép nền
từ các dải màu đặc, vì GPUI bỏ qua phần bị che của hình chữ nhật đặc, còn chuyển sắc và ảnh thì phải trộn từng
điểm. Khi có nền này, gốc cửa sổ không tô `bg_app` nữa để khỏi tô hai lần. Đã thử và bỏ: ảnh vẽ sẵn (+37%), ô
màu 64 điểm (nhẹ nhất nhưng thấy bậc), tự cắt phần bóng bị tấm che (gần như không lợi).

### 5.4. Nghiệm thu

- Kiểu Tiêu chuẩn vẫn không đổi điểm ảnh nào.
- Ảnh chụp bốn tổ hợp (sáng/tối × hai kiểu) ở 480×360, 1020×700 và phóng to, cho các trang chính.
- `docs/DESIGN.md`: quy tắc Flat-By-Default ghi rõ ngoại lệ cho kiểu Chiều sâu; thêm thang bóng.

## 6. Bước 3: chuyển động (việc riêng, cả hai kiểu)

Bước này đổi cả giao diện Tiêu chuẩn nên cần lượt duyệt riêng.

| Hiệu ứng | Thời lượng | Chỗ sửa |
|---|---|---|
| Núm công tắc trượt, nảy nhẹ | 220 ms | `components/toggle.rs` |
| Ô lọc (Ưu tiên / Khác…) trượt | 320 ms | `components/segmented.rs`, `components/tab_bar.rs`, `views/inbox.rs` |
| Nền hội thoại đang chọn chuyển sang hàng mới | 200 ms | `views/thread_row.rs`, `views/inbox.rs` |
| Thả tim: phóng 125% rồi về | 300 ms | `views/message_cards.rs`, `views/incoming.rs` |
| Tìm nhanh hiện từ 96% bề ngang, rõ dần | 200 ms | `views/quick_switch.rs` |

- Thời lượng và đường cong là hằng và hàm thuần trong `src/chat_motion.rs` (thêm đường cong nảy),
  có test trong `tests/chat_motion_regressions.rs`.
- Phần dùng chung để vẽ nằm ở `gpui_ui/motion.rs`: vài khối màu do GPU vẽ, vị trí đo ngay trong khung
  hình; khi đứng yên không thêm gì vào cảnh vẽ.
- GPUI không phóng to được cả khối, nên cửa sổ Tìm nhanh nở theo bề ngang; chữ giữ nguyên cỡ.
- Mọi hiệu ứng đi qua `chat_motion::Motion`: theo nút Bật/Tắt và thanh tốc độ; tắt thì đổi tức thì.
- **Hiệu ứng phải tự dừng khi xong.** Không được giữ vòng vẽ lại: CPU khi rảnh vẫn gần 0.
- Danh sách hội thoại là danh sách ảo: nền đang chọn chỉ chuyển khi cả hai hàng đang hiện, còn lại
  đổi tức thì.

## 7. Kiểm tra

```bash
python -B scripts/check_invariants.py
```

```bash
cargo test --locked
```

```bash
cargo test --locked --features gpui-tests
```

```bash
cargo clippy --all-targets -- -D warnings
```

- Soát hình: chạy app với
  `--data-dir <thư mục tạm>` dưới Xvfb có trình quản lý cửa sổ ghép hình, bọc trong `unshare -n -r`
  để không ra mạng. Không dùng phiên đăng nhập thật.
- Bản phát hành Windows phải dựng trên Windows (bộ đổ bóng HLSL); từ Linux chỉ `cargo check` được.
  Phần Windows do CI và người duyệt thử trên máy thật.
- Người duyệt xem trên Windows sau mỗi bước: bốn tổ hợp, ba cỡ cửa sổ, Cài đặt, hộp thoại, menu.

## 8. Rủi ro

| Rủi ro | Cách giảm |
|---|---|
| S11 đổi tên tệp, plan lệch | Đối chiếu lại ở mục 3 trước khi sửa |
| Nền chuyển sắc và bóng làm tốn CPU/GPU | Đo theo 5.3, có đường lùi |
| Chữ trên nền chuyển sắc thiếu tương phản | Test trên cả ba điểm màu (4.4) |
| GPUI 0.3.0 trước 1.0, API có thể đổi | Chỉ dùng hình chữ nhật đặc, `BoxShadow`, `with_animation` đã có trong cây mã |
| Hai kiểu làm tăng công soát mỗi thay đổi giao diện | Kiểu chỉ rẽ nhánh ở `theme.rs` và vài điểm vẽ đã liệt kê; không rẽ nhánh bố cục |
| Kiểu Tiêu chuẩn vô tình đổi | So ảnh điểm-ảnh ở mỗi bước |

## 9. Khối lượng tương đối

| Bước | Khối lượng | Ghi chú |
|---|---|---|
| 1. Màu | Nhỏ đến vừa | Phần lớn là token, test, tài liệu |
| 2. Chiều sâu | Vừa | Nhiều trang phải soát; có đo hiệu năng |
| 3. Chuyển động | Nhỏ đến vừa | Năm hiệu ứng độc lập, làm lẻ được |

## 10. Ngoài phạm vi

Mica / Acrylic, đổi cấu trúc bố cục, đổi nút cửa sổ, chuyển sắc trên bong bóng, giao diện TUI.
