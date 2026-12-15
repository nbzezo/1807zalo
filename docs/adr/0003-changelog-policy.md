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

## Cập nhật 2026-12-15: Tự phát hành khi đổi phiên bản

Thay cho quy tắc cũ (người phát hành phải tự push tag `vX.Y.Z` trùng phiên bản `Cargo.toml`):

1. Muốn phát hành, đổi `version` trong `Cargo.toml` (kèm `Cargo.lock`) và thêm mục `## [X.Y.Z] - YYYY-MM-DD` vào `CHANGELOG.md`, rồi đưa lên `main`.
2. Ở lần push lên `main`, workflow `ci-release.yml` thấy chưa có tag `vX.Y.Z` thì build đủ gói, tự tạo tag `vX.Y.Z` trên đúng commit đó và phát hành GitHub Release kèm `SHA256SUMS.txt` và `latest.json`.
3. Thiếu mục CHANGELOG cho phiên bản đó thì workflow chỉ cảnh báo và không phát hành. Tag đã tồn tại thì không phát hành lại.
4. Phiên bản có hậu tố (ví dụ `0.3.0-beta`) phát hành dạng Pre-release; phiên bản không hậu tố là bản ổn định mới nhất.
5. Push tag `vX.Y.Z` bằng tay và chạy `workflow_dispatch` với `publish` vẫn dùng được như trước.
