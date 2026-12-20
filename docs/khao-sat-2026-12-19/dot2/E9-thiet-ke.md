# E9 — Job Windows trên PR (W6) (nhánh ci/windows-pr-job)

**Vấn đề.** `ci.yml` (chạy cho mỗi push và PR) chỉ có job Linux. Windows, nền tảng duy nhất được phát hành, chỉ được kiểm trong `ci-release.yml`. Clippy không chạy trên CI.

**Thiết kế.**
- Thêm job `windows` (runs-on `windows-latest`), chạy song song với job Linux (không có `needs`). Các bước:
  - Bất biến (`check_invariants.py`).
  - `cargo clippy --locked --all-targets -- -D warnings`.
  - `cargo test --locked`.
- "Chỉ chặn cảnh báo mới": main đang sạch Clippy (lệnh kiểm tra cục bộ chạy `-D warnings` và đạt), nên `-D warnings` chính là chặn mọi cảnh báo mới. Không cần tệp nền.

**Kiểm thử.** `tests/ci_workflow_regressions.rs` đọc `ci.yml`.

**Giới hạn.** Không kiểm được job thật chạy trên GitHub nếu không push, và việc push chưa được phép. Cần một PR thử khi chủ dự án cho push.
