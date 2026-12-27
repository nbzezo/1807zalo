# Hướng dẫn cài đặt 1807zalo

Tải bản mới nhất tại **[GitHub Releases](https://github.com/nbzezo/1807zalo/releases)**. Mỗi bản phát hành đính kèm đầy đủ gói cho Linux, Windows và macOS; tên file chứa số phiên bản (dạng `x.y.z`).

> Trong các lệnh bên dưới, thay `<version>` bằng số phiên bản trong tên file bạn đã tải.

## Yêu cầu đồ họa

Cửa sổ vẽ bằng card đồ họa: DirectX 11 trên Windows 10/11, Vulkan hoặc OpenGL ES trên Linux, Metal trên macOS 11 trở lên. Máy ảo Windows không có card đồ họa vẫn mở được. Trên Linux, nếu cửa sổ không hiện thì cài `mesa-vulkan-drivers`; xem thêm [Khắc phục sự cố](KHAC_PHUC_SU_CO.md).

## Kiểm tra toàn vẹn (khuyến nghị)

Tải kèm `SHA256SUMS.txt`, đặt cùng thư mục với gói cài rồi chạy:

```bash
sha256sum -c SHA256SUMS.txt --ignore-missing
```

## Linux

Binary Linux được liên kết tĩnh `libopus`, `sqlite3` và `rustls`, hỗ trợ cả distro đời mới lẫn đời cũ (`glibc >= 2.31`).

### Debian / Ubuntu / Linux Mint / Kali / Pop!_OS / Zorin (glibc 2.35+)

Tải `1807zalo_<version>_amd64.deb`:

```bash
sudo apt install ./1807zalo_<version>_amd64.deb
```

### Debian 11 / Ubuntu 20.04 / Linux Mint 20 (glibc 2.31+)

Tải `1807zalo_<version>_legacy_glibc2.31_amd64.deb`:

```bash
sudo apt install ./1807zalo_<version>_legacy_glibc2.31_amd64.deb
```

### Fedora / RHEL / Rocky Linux / AlmaLinux / CentOS Stream / openSUSE

Tải `1807zalo-<version>-1.x86_64.rpm`:

```bash
sudo dnf install ./1807zalo-<version>-1.x86_64.rpm
```

Trên hệ dùng `yum` hoặc `zypper`, thay `dnf` bằng trình quản lý gói tương ứng.

### AppImage (chạy ngay, không cần quyền root)

Tải `1807zalo-<version>-x86_64.AppImage`:

```bash
chmod +x 1807zalo-<version>-x86_64.AppImage
./1807zalo-<version>-x86_64.AppImage
```

Nếu hệ thống thiếu FUSE 2, chạy trực tiếp không cần mount:

```bash
./1807zalo-<version>-x86_64.AppImage --appimage-extract-and-run
```

### Arch Linux / Manjaro / EndeavourOS / Gentoo / Void / NixOS / distro khác (`.tar.gz`)

Tải `1807zalo-<version>-linux-x86_64.tar.gz` (hoặc bản `-legacy-glibc2.31` cho máy cũ):

```bash
tar -xzf 1807zalo-<version>-linux-x86_64.tar.gz
cd 1807zalo-<version>-linux-x86_64
./install.sh
```

Gói `.tar.gz` kèm sẵn `install.sh` và `uninstall.sh`.

## Windows (x64)

- **Bộ cài đặt:** `1807zalo-<version>-setup-windows-x86_64.exe` — chạy và làm theo hướng dẫn.
- **Bản chạy ngay (Portable):** `1807zalo-<version>-portable-windows-x86_64.exe` hoặc gói nén `1807zalo-<version>-portable-windows-x86_64.zip` — không cần cài đặt.

Nếu Windows SmartScreen hoặc Microsoft Defender cảnh báo ứng dụng mã nguồn mở chưa mua chứng chỉ EV Code Signing thương mại:
1. Đối chiếu mã băm SHA-256 của file tải về với `SHA256SUMS.txt` trên trang GitHub Releases (`Get-FileHash .\1807zalo-<version>-setup-windows-x86_64.exe -Algorithm SHA256`).
2. Chọn **More info → Run anyway** (hoặc dùng bản `portable-windows-x86_64.exe` / `.zip`). Từ bản `v0.1.0`, bộ cài Inno Setup đã chuyển sang chuẩn nén `zip/9` không đóng khối đặc (`SolidCompression=no`), nhúng đầy đủ `VS_VERSIONINFO` + `RT_MANIFEST` (`asInvoker`) và giữ bảng ký hiệu PE để tránh cảnh báo nhầm (false positive) của bộ máy học Microsoft Defender (#58).

## Tự động thông báo & cập nhật qua GitHub Releases API

`1807zalo` tích hợp sẵn bộ kiểm tra và cập nhật tự động qua REST API chính thức của GitHub (`https://api.github.com/repos/ctdoteam1110/ctdozlite/releases/latest`, kèm fallback sang `latest.json`):
- **Khi khởi động & định kỳ mỗi 30 phút:** Ứng dụng tự động truy vấn GitHub Releases API ở luồng nền.
- **Thông báo tức thì:** Khi phát hiện phiên bản mới (`vLatest > vCurrent`), ứng dụng tự động bắn thông báo hệ thống (OS Notification trên macOS / Windows / Linux), hiển thị huy hiệu **🚀 Cập nhật mới** trên thanh tiêu đề, thanh thông báo ở đầu khung chat và mở hộp thoại **Có bản cập nhật mới** kèm tóm tắt Changelog & nút **⬇ Cập nhật ngay**.
- **Kênh thử nghiệm (Beta / Pre-release, từ `v0.1.7`):** Mặc định ứng dụng chỉ theo dõi bản ổn định (`releases/latest`). Bạn có thể bật tùy chọn **Nhận bản cập nhật thử nghiệm (Beta)** trong **Cài đặt → Thông tin** để nhận trước các bản pre-release.
- **Xác minh SHA-256 và hoàn tác:** Từ v0.1.5, trình cập nhật từ chối gói có SHA-256 thiếu, sai định dạng hoặc không khớp. Nếu gặp lỗi, tải gói từ GitHub Releases và đối chiếu với `SHA256SUMS.txt` trước khi cài thủ công.
- **Kiểm tra từ dòng lệnh (CLI):**
  ```bash
  1807zalo --check-update
  ```

## macOS (Apple Silicon M1/M2/M3/M4 & Intel)

- **Mac Apple Silicon (Chip M1 / M2 / M3 / M4 — ARM64):** Tải `1807zalo-<version>-macos-arm64.dmg`.
- **Mac Intel (`x86_64`):** Tải `1807zalo-<version>-macos-x86_64.dmg`.
- **Bản Universal (chạy chung cho cả chip M & Intel):** Tải `1807zalo-<version>-macos.dmg`.

Mở file `.dmg` vừa tải và kéo `1807zalo.app` vào `/Applications`.

Nếu macOS chặn ứng dụng chưa ký Apple Developer ID trả phí, bấm chuột phải vào app và chọn **Open**, hoặc chạy:

```bash
xattr -dr com.apple.quarantine /Applications/1807zalo.app
```
## Gỡ cài đặt

| Nền tảng | Cách gỡ |
|---|---|
| Debian / Ubuntu (`.deb`) | `sudo apt remove 1807zalo` |
| Fedora / RHEL (`.rpm`) | `sudo dnf remove 1807zalo` |
| `.tar.gz` | Chạy `./uninstall.sh` trong thư mục đã giải nén |
| AppImage | Xoá file `.AppImage` |
| Windows | Gỡ trong **Settings → Apps**, hoặc xoá file portable |
| macOS | Xoá `1807zalo.app` khỏi `/Applications` |

## Tự biên dịch & đóng gói cục bộ từ mã nguồn

Xem mục **Tự biên dịch từ mã nguồn** trong [README](../README.md#tự-biên-dịch-từ-mã-nguồn-windows--linux--macos).

Để tự đóng gói bộ cài `.dmg` (macOS), `.tar.gz` (Linux) hoặc `.exe` (Windows) trên máy cá nhân với số phiên bản tự động đọc từ `Cargo.toml` (không làm bẩn sentinel `0.0.0` trong `packaging/macos/Info.plist` và `packaging/windows/installer.iss`):

- **macOS / Linux:**
  ```bash
  ./packaging/package-local.sh
  ```
- **Windows (PowerShell):**
  ```powershell
  pwsh -File packaging\package-local.ps1
  ```

Gói sinh ra nằm trong thư mục `dist/`.

