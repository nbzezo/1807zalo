# 1807zalo

**[Tiếng Việt](README.md)** · **[English](docs/i18n/README_EN.md)** · **[한국어](docs/i18n/README_KO.md)** · **[日本語](docs/i18n/README_JA.md)** · **[简体中文](docs/i18n/README_ZH.md)**

[![Release](https://img.shields.io/github/v/release/nbzezo/1807zalo?label=release)](https://github.com/nbzezo/1807zalo/releases/latest)
[![CI](https://github.com/nbzezo/1807zalo/actions/workflows/ci.yml/badge.svg)](https://github.com/nbzezo/1807zalo/actions/workflows/ci.yml)
[![Website](https://img.shields.io/badge/website-nbzezo.github.io%2F1807zalo-0068FF.svg)](https://nbzezo.github.io/1807zalo/)
[![Platform](https://img.shields.io/badge/platform-Windows-blue.svg)](https://github.com/nbzezo/1807zalo/releases/latest)
[![Rust](https://img.shields.io/badge/rust-stable-orange.svg)](https://www.rust-lang.org/)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)

Ứng dụng Zalo cho máy tính viết bằng **Rust** (`eframe`/`egui`, kèm giao diện terminal `ratatui`). Kết nối thẳng tới API và WebSocket của Zalo Web/PC: **không Electron, không Chromium, không Node.js**. Ngoài nhắn tin, ứng dụng có thêm **Ghi chú** và **Công việc** gắn với hội thoại.

`1807zalo` là nhánh phát triển độc lập từ [`ctdoteam1110/ctdozlite`](https://github.com/ctdoteam1110/ctdozlite) (tên cũ `ctdozlite`, đổi tên từ `v0.3.0`).

- **Tải về:** [Bản mới nhất](https://github.com/nbzezo/1807zalo/releases/latest) · [Hướng dẫn cài đặt](docs/CAI_DAT.md) · [Bắt đầu nhanh](docs/BAT_DAU_NHANH.md)
- **Trước khi mở Issue:** [Tính năng & giới hạn](docs/TINH_NANG.md) · [Lỗi đã biết](docs/DA_BIET.md) · [Xử lý sự cố](docs/KHAC_PHUC_SU_CO.md)

> [!CAUTION]
> **Miễn trừ trách nhiệm:** Dự án chỉ phục vụ học tập và nghiên cứu tương thích giao thức, **phi thương mại** (không thu phí, không quảng cáo, không thu thập dữ liệu) và **không liên kết với VNG / Zalo**. Xem mục [Pháp lý & ghi công](#pháp-lý--ghi-công).

## Ảnh chụp màn hình

| Tin nhắn | Ghi chú |
| :---: | :---: |
| ![Khung tin nhắn nhóm với thông tin nhóm bên phải](docs/assets/screenshots/chat.png) | ![Bảng ghi chú dạng lưới với nhãn và ô ghi nhanh](docs/assets/screenshots/ghi-chu.png) |

<sub>Ảnh chụp từ bản `v0.13.3` trên Windows 11, chế độ sáng. Tên, ảnh đại diện và nội dung đã được làm mờ.</sub>

## Có gì mới

Bản mới nhất: **[`v0.13.3`](https://github.com/nbzezo/1807zalo/releases/tag/v0.13.3)** (21/12/2026). Xem đầy đủ trong [CHANGELOG](CHANGELOG.md).

- **`0.13.x`**: Công việc có chế độ **Bảng** (kéo thẻ giữa Chưa làm / Đang làm / Chờ xử lý / Đã xong), thêm nhanh hiểu cách viết tự nhiên ("3h chiều mai", "thứ 6 tuần sau"), chọn nhiều, menu chuột phải, `Ctrl+J` ở mọi màn hình. Kết nối nhận tin tự kết nối lại khi bị treo; thao tác không còn rơi sang tài khoản khác khi chuyển tài khoản giữa chừng; nhật ký không ghi dữ liệu nhạy cảm.
- **`0.12.0`**: Ghi chú kiểu Sticky Notes: 12 màu giấy, thao tác ngay trên thẻ, hoàn tác, lọc, sắp xếp bằng kéo thả, dán ghi chú lên màn hình thành cửa sổ riêng, `Ctrl+Shift+N` ở mọi màn hình.
- **`0.11.0`**: Hội thoại nhiều tin cuộn mượt hơn (chỉ vẽ tin gần màn hình), "Tải thêm" đọc theo trang, bấm trích dẫn mở được cả tin gốc chưa tải, tìm trong hội thoại gồm cả tin cũ đã lưu.
- **`0.6.0` – `0.10.0`**: Thêm **Ghi chú** và **Công việc / Lịch hẹn** (danh sách, lịch ngày/tuần/tháng, nhắc lịch, nhãn dùng chung với hội thoại), cửa sổ chi tiết nổi, khởi động cùng Windows, hộp "Có gì mới" sau khi cập nhật, tin gửi đi hiện ngay với trạng thái "Đang gửi…".
- **`0.3.0` – `0.5.0`**: Đổi tên thành `1807zalo` và logo mới, font theo hệ thống, mật độ hội thoại, thu gọn thanh điều hướng, thang cỡ chữ thống nhất, phím tắt (`Ctrl+K`, `Ctrl+/`), hỗ trợ trình đọc màn hình.

**Sắp có** (đã vào `main`, chưa phát hành): băng báo mất kết nối kèm nút "Thử lại", proxy áp dụng cho cả kết nối tin nhắn, tải tệp có tiến độ, nút Hủy và tải tiếp khi mạng chập chờn, gửi tin đúng thứ tự và không mất tin khi tắt ứng dụng.

## Tính năng

- **Nhắn tin:** Chat 1-1, nhóm, Cloud của tôi; trả lời trích dẫn, chuyển tiếp, thả cảm xúc, ghim, thu hồi, sửa tin, bình chọn, `@nhắc tên`, tin hẹn giờ, trả lời tự động theo từng tài khoản; dán ảnh bằng `Ctrl+V`; xem trước PDF, Word, Excel, PowerPoint, CSV, tệp nén, mã nguồn.
- **Ghi chú:** Văn bản hoặc checklist, màu, ghim, nhãn, ảnh và tệp đính kèm, tạo từ tin nhắn, nhắc lịch, lưu trữ, thùng rác, dán lên màn hình.
- **Công việc & lịch hẹn:** Danh sách theo hạn, chế độ Bảng, lịch ngày/tuần/tháng, ưu tiên, nhãn, việc lặp, nhắc việc, gắn với hội thoại và tin gốc.
- **Lịch sử & tìm kiếm:** Đồng bộ lịch sử từ điện thoại (Sync V2 thuần Rust, dự phòng Sync V1), lưu SQLite riêng cho từng tài khoản, tìm tin không dấu (SQLite FTS5).
- **Nhiều tài khoản:** Dữ liệu, tệp tải về và thao tác tách theo tài khoản; chuyển tài khoản không cần đăng xuất.
- **Gọi thoại & video 1-1:** Âm thanh `cpal` + `opus`, video H.264, không cần `ZaloCall.exe`.
- **Bảo mật:** Phiên đăng nhập mã hóa trên máy (DPAPI trên Windows), khóa PIN (`Ctrl+L`), tự khóa khi máy rảnh, ẩn nội dung thông báo.
- **Tự động hóa:** REST/MCP cục bộ (tin chưa đọc, gửi tin, gửi tệp, tin hẹn giờ), kịch bản Rhai, cầu nối Telegram ↔ Zalo, trợ lý AI dùng endpoint LLM tự chọn.
- **Giao diện:** Sáng/tối, font theo hệ thống, ba mức mật độ, phím tắt (`Ctrl+/` xem toàn bộ), hỗ trợ NVDA/Narrator; tự cập nhật từ GitHub Releases.

Trạng thái chi tiết của từng tính năng: [docs/TINH_NANG.md](docs/TINH_NANG.md).

## Cài đặt

Tải tại **[GitHub Releases](https://github.com/nbzezo/1807zalo/releases/latest)** (Windows 10/11, x86_64):

| Tệp | Cách dùng |
| :--- | :--- |
| `1807zalo-<phiên bản>-setup-windows-x86_64.exe` | Bộ cài: tạo lối tắt Start menu, có gỡ cài đặt |
| `1807zalo-<phiên bản>-portable-windows-x86_64.exe` | Bản chạy ngay, không cần cài |
| `1807zalo-<phiên bản>-portable-windows-x86_64.zip` | Bản chạy ngay, nén kèm giấy phép |
| `SHA256SUMS.txt` | Mã băm để kiểm tra tệp tải về |

Kiểm tra mã băm trong PowerShell:

```powershell
Get-FileHash .\1807zalo-0.13.3-setup-windows-x86_64.exe -Algorithm SHA256
```

Sau khi cài, ứng dụng tự kiểm tra bản mới từ GitHub Releases (Cài đặt → Phiên bản ứng dụng).

> [!NOTE]
> Bản phát hành chỉ có Windows. Gói Linux (`.deb`, `.rpm`, `.AppImage`, `.tar.gz`) và macOS (`.dmg`) chưa được phát hành; có thể tự biên dịch theo hướng dẫn bên dưới.

### Lệnh dòng lệnh thường dùng

| Lệnh | Chức năng |
| :--- | :--- |
| `1807zalo` | Mở giao diện đồ họa (mặc định) |
| `1807zalo --egui` | Mở giao diện cũ, khi giao diện mới gặp trục trặc |
| `1807zalo --tui --qr` | Mở giao diện terminal, đăng nhập bằng mã QR |
| `1807zalo --data-dir <thư mục>` | Dùng thư mục riêng cho phiên, dữ liệu, media và bộ nhớ đệm |
| `1807zalo --print-data-dir` | In thư mục dữ liệu đang dùng |
| `1807zalo --proxy <url>` | Kết nối qua proxy HTTP hoặc SOCKS5 |
| `1807zalo --check-update` | Kiểm tra bản mới |
| `1807zalo --dev` | Bật khay chẩn đoán mạng |
| `1807zalo --logout` | Đăng xuất và xóa phiên lưu trên máy |
| `1807zalo --version` | In phiên bản |

Phím tắt và các cờ khác: [docs/HUONG_DAN_SU_DUNG.md](docs/HUONG_DAN_SU_DUNG.md).

<details>
<summary><b>Tự biên dịch từ mã nguồn</b></summary>

Cần **Rust stable**, **CMake 3.15+** và trình biên dịch C/C++ (để biên dịch tĩnh `libopus` và `sqlite3`). Với CMake 4.x, đặt `CMAKE_POLICY_VERSION_MINIMUM=3.5`.

Windows (PowerShell):

```powershell
git clone https://github.com/nbzezo/1807zalo.git
cd 1807zalo
$env:CMAKE_POLICY_VERSION_MINIMUM = "3.5"
cargo build --release --locked --bin 1807zalo
```

Kết quả: `target\release\1807zalo.exe`.

Linux (Ubuntu/Debian), chưa được kiểm thử thường xuyên:

```bash
sudo apt install -y build-essential cmake pkg-config libasound2-dev libxcb-render0-dev \
  libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libxkbcommon-x11-dev libssl-dev libgtk-3-dev zenity xclip wl-clipboard
CMAKE_POLICY_VERSION_MINIMUM=3.5 cargo build --release --locked --bin 1807zalo
```

Kiểm tra trước khi gửi PR:

```bash
python -B scripts/check_invariants.py
cargo test --locked
cargo clippy --all-targets -- -D warnings
```

</details>

## Bảo mật & quyền riêng tư

> [!CAUTION]
> - `session.json` (đã mã hóa bằng `session_vault`) chứa phiên đăng nhập `zpw_sek`, `zpw_enk` và IMEI. **Không gửi, đính kèm vào Issue hay commit** `session.json`, `*.db`, `app_settings.json`, `*.log`. Nếu lỡ lộ, vào Zalo trên điện thoại → *Cài đặt → Tài khoản và bảo mật → Lịch sử đăng nhập* để đăng xuất thiết bị đó. Chi tiết: [SESSION_SECURITY.md](SESSION_SECURITY.md).
> - Ứng dụng chỉ kết nối tới máy chủ Zalo và GitHub (để kiểm tra cập nhật). Nội dung chat chỉ đi tới bên thứ ba khi bạn tự bật **Trợ lý AI** hoặc **Cầu nối Telegram ↔ Zalo**.

## Tài liệu

| Tài liệu | Nội dung |
| :--- | :--- |
| [Tính năng & giới hạn](docs/TINH_NANG.md) | Trạng thái thực tế của từng tính năng |
| [Cài đặt](docs/CAI_DAT.md) · [Sử dụng](docs/HUONG_DAN_SU_DUNG.md) · [Sao lưu](docs/HUONG_DAN_SAO_LUU_ZALO.md) | Cài đặt, kiểm tra SHA-256, phím tắt, cờ dòng lệnh, sao lưu dữ liệu |
| [Kiến trúc](docs/KIEN_TRUC_HE_THONG.md) · [Giao thức](docs/GIAO_THUC_ZALO.md) · [Thiết kế giao diện](docs/DESIGN.md) | Luồng UI/worker, SQLite WAL, mã hóa tham số, bảng màu và cỡ chữ |
| [Xử lý sự cố](docs/KHAC_PHUC_SU_CO.md) · [Cầu nối Telegram](docs/CAU_TELEGRAM_ZALO.md) | Mã lỗi thường gặp, thiết lập cầu nối |
| [AGENTS.md](AGENTS.md) · [SESSION_SECURITY.md](SESSION_SECURITY.md) | Quy tắc đóng góp, bảo mật và kiểm tra tự động |

## Pháp lý & ghi công

`1807zalo` cảm ơn **VNG Corporation** và đội ngũ **Zalo** đã xây dựng nền tảng nhắn tin phục vụ hàng chục triệu người dùng Việt Nam.

- **Không sở hữu thương hiệu, không phân phối lại mã gốc:** Ứng dụng được viết lại độc lập bằng Rust nhằm nghiên cứu tương thích giao thức. Dự án không sở hữu thương hiệu `Zalo` (chỉ dùng để mô tả tương thích) và không đóng gói mã máy hay tài nguyên gốc của Zalo.
- **Tài nguyên bên thứ ba:** Bộ ảnh `src/assets/ami_fat_cat/` thuộc về họa sĩ gốc và sẽ được gỡ ngay khi chủ sở hữu yêu cầu.
- **Phản hồi trong 72 giờ:** Mọi yêu cầu hợp pháp (gỡ bỏ, đổi tên, điều chỉnh nội dung) gửi qua [GitHub Issues](https://github.com/nbzezo/1807zalo/issues) đều được phản hồi trong vòng 72 giờ.

**Ghi công dự án gốc:** Phần lõi (giao thức, gọi thoại/video, đồng bộ lịch sử, giao diện `egui`, REST/MCP) đến từ [`ctdozlite`](https://github.com/ctdoteam1110/ctdozlite) do **TIPC1110**, **Đỗ Trung Thành** cùng hơn 100 người đóng góp xây dựng. Danh sách đầy đủ: [Bảng vàng contributors của ctdozlite](https://ctdozlite.ctdo.net/contributors.html).

## Giấy phép

Phân phối theo giấy phép kép **[MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE)**.
