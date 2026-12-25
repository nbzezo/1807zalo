# ADR 0003: Chính sách Changelog & Release Notes

- **Trạng thái:** Đã chấp nhận (Accepted)
- **Issues liên quan:** [#14](https://github.com/ctdoteam1110/ctdozlite/issues/14), [#16](https://github.com/ctdoteam1110/ctdozlite/issues/16), [#20](https://github.com/ctdoteam1110/ctdozlite/issues/20)

## Bối cảnh

Dự án cần cả ghi chú phát hành tự động trên trang GitHub Releases lẫn tệp `CHANGELOG.md` được biên tập rõ ràng trong kho mã nguồn.

## Quyết định

1. **Tự động phân nhóm trên GitHub Releases (`.github/release.yml`):**
   - Các Pull Request được phân loại tự động theo nhãn (`feat`/`enhancement`, `fix`/`bug`, `perf`, `docs`, `ci`/`build`/`release`, và `*`).
   - Phần mở đầu của mỗi GitHub Release dẫn liên kết trực tiếp tới `docs/CAI_DAT.md` và `docs/TINH_NANG.md`.
2. **Tệp `CHANGELOG.md` trong kho mã:**
   - Duy trì theo định dạng [Keep a Changelog](https://keepachangelog.com/vi/1.1.0/), tóm tắt các thay đổi hướng tới người dùng cuối theo từng phiên bản `Cargo.toml`.

## Cập nhật 2026-12-15: Quy trình phát hành

Thay cho quy tắc cũ (người phát hành phải tự push tag `vX.Y.Z` trùng phiên bản `Cargo.toml`, và mọi lần đẩy lên `main` đều build đủ 9 gói cài đặt).

### Đánh số phiên bản (SemVer 2.0.0, giai đoạn 0.x)

- Tăng số giữa (`0.2.0 → 0.3.0`) khi có tính năng mới hoặc thay đổi hành vi; tăng số cuối (`0.2.0 → 0.2.1`) khi chỉ sửa lỗi.
- Bản thử nghiệm dùng hậu tố có số thứ tự: `0.3.0-beta.1`, `0.3.0-beta.2`, … rồi `0.3.0`. Bản có hậu tố phát hành dạng Pre-release và chỉ nhắc cập nhật cho người bật kênh Beta.
- Phiên bản mới luôn phải lớn hơn phiên bản trước theo thứ tự SemVer, để trình cập nhật nhận ra bản mới.

### Ghi thay đổi hằng ngày

- Mỗi thay đổi hướng tới người dùng được ghi vào mục `## [Unreleased]` trong `CHANGELOG.md` cùng commit/PR với thay đổi đó.
- Workflow `ci.yml` chạy `check_invariants.py`, `scripts/release.py --check` và `cargo test` cho mọi lần đẩy lên `main` và mọi PR; lượt mới hơn huỷ lượt cũ trên cùng nhánh. Không build gói cài đặt ở bước này.

### Phát hành

1. Chạy `python3 scripts/release.py patch` (hoặc `minor`, `major`, `X.Y.Z`, `X.Y.Z-beta.N`). Script nâng phiên bản trong `Cargo.toml` và `Cargo.lock`, đổi `[Unreleased]` thành `## [X.Y.Z] - <hôm nay>`, rồi chạy `check_invariants.py` và `cargo test`. Script từ chối khi `[Unreleased]` trống hoặc phiên bản mới không lớn hơn phiên bản hiện tại.
2. Commit `Cargo.toml`, `Cargo.lock`, `CHANGELOG.md` và đưa lên `main`.
3. Workflow `ci-release.yml` chạy vì `Cargo.toml` thay đổi. Thấy chưa có tag `vX.Y.Z`, nó chạy lại test và build gói **Windows** (`.exe`, `.zip`). Bản phát hành tự động chỉ có Windows.
4. Bước phát hành chờ người duyệt bấm **Approve** trong môi trường `release` (GitHub → Settings → Environments → `release` → Required reviewers). Sau khi duyệt, workflow tạo tag `vX.Y.Z` trên đúng commit đó và GitHub Release kèm `SHA256SUMS.txt` và `latest.json`.
5. Các pipeline phát hành chạy lần lượt, không bao giờ bị huỷ giữa chừng.

Bản thử nghiệm từ một nhánh khác `main`: chạy tay `ci-release.yml` trên nhánh đó và tick `publish`. Workflow từ chối phát hành bản ổn định ngoài `main`.

### Gói Linux và macOS (theo yêu cầu)

- Linux (`.deb`, `.rpm`, `.AppImage`, `.tar.gz`) và macOS (`.dmg`) không build tự động. Máy macOS của GitHub có thể phải chờ rất lâu, và việc phát hành không nên phụ thuộc vào nó.
- Khi cần, vào **Actions → Release → Run workflow** trên `main`, tick `linux` và/hoặc `macos`. Tick thêm `publish` nếu muốn phát hành luôn (chỉ khi phiên bản đó chưa có release); không tick `publish` thì chỉ build gói để tải về từ trang Artifacts của lượt chạy.
- Bản phát hành không có gói Linux/macOS: ứng dụng trên Linux/macOS vẫn báo có phiên bản mới nhưng không hiện nút cập nhật, vì không có gói phù hợp.

### Trường hợp đặc biệt

- Tag đã tồn tại: không phát hành lại. Thiếu mục CHANGELOG cho phiên bản hiện tại: `ci.yml` báo lỗi và không phát hành.
- Một job build lỗi hoặc bị huỷ: chạy lại các job lỗi của lượt đó (Re-run failed jobs) hoặc chạy tay `ci-release.yml` với `publish`.
- Chạy tay `ci-release.yml` không bật `publish`: chỉ build gói để thử, không phát hành. Push tag `vX.Y.Z` bằng tay vẫn phát hành như trước.
