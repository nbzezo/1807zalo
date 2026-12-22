# Đợt 4: chia lát triển khai (theo quyết định chủ dự án 2026-12-21)

Phạm vi lấy từ quyết định ghi ở cuối ba tài liệu thiết kế. **Trigram không làm** trong đợt này. **QR để sau.**

**Cập nhật 2026-12-21 (chủ dự án duyệt trực tiếp):**
- **Bỏ L1a (F-B).** `from:` giữ nguyên như hiện nay cho tới L2.
- Thứ tự làm là L1d → L1b → L1c. Mỗi lát một nhánh mới từ `origin/main` và một PR. Không merge, không sửa `CHANGELOG`.

Ràng buộc chung cho mọi lát:
- Không sửa `src/gui/modals.rs` hay `persist_queue` (phiên khác đang sửa).
- Test đặt trong `tests/`, dùng `:memory:`, không gọi mạng.
- Chạy đủ ba lệnh kiểm tra của `AGENTS.md`.
- Mỗi lát một nhánh và một PR vào `main`.

## Thứ tự và phụ thuộc

```text
L1b  MCP unread: lọc theo thread_id   ─┐  độc lập, làm ngay trên cloud, song song được
L1c  Bộ phân loại lỗi đăng nhập (B)   ─┤
L1d  Công cụ đo trên bản sao DB thật  ─┘
            │
            ▼  chủ dự án chạy L1d trên Windows (Q6) → số thật
L2   Bước thang 11: F-A + A3 (+ CHANGELOG, sửa schema_ladder:206)   ← chờ số thật để chốt
            │
            ▼
L2b  Sửa câu "0,27 s" trong báo cáo Đợt 3 (có thể gộp vào L2)

L3   Mã lỗi đăng nhập mới (sai mật khẩu / captcha / khoá)  ← chờ evidence re-notes của chủ dự án
```

## Các lát

| Lát | Nội dung | Tệp chạm | Phụ thuộc | Cloud làm ngay? | Ước lượng |
|---|---|---|---|---|---|
| ~~L1a~~ | **Đã bỏ** (chủ dự án, 2026-12-21). `from:` giữ nguyên tới L2. | — | — | — | — |
| **L1b** | `list_unread_threads` nhận thêm `only_thread: Option<&str>`. MCP khoá theo hội thoại thì truyền `thread_id`, bỏ cách "lấy 500 rồi lọc". | `src/store.rs`, `src/api_mcp.rs`, `tests/api_mcp_regressions.rs` | — | Có | S |
| **L1c** | `src/login_error.rs` (phân loại theo kiểu) và `login.rs` dùng `check_api_error`. Kèm thay đổi phía GUI: `LoginFailed(LoginFailure)` hiện tiêu đề và gợi ý; detail ghi log; nút "Sao chép chi tiết kỹ thuật"; hàm `clear_login_feedback()`. Sửa 3 test neo (đã duyệt). | `src/login_error.rs` (mới), `src/login.rs`, `src/gui/worker.rs`, `src/gui.rs`, `src/lib.rs`, 3 test cũ + `tests/login_error_classify.rs` | — | Có (không chạy được GUI thật; chỉ test nguồn và test thuần) | M |
| **L1d** | `db_stats` in thêm `max_numeric_msg_id_len`. Bài đo nhận đường dẫn qua `DOT4_BENCH_DB`: chép DB vào tệp tạm, chạy các phép đo F-A/A3/chèn trên **tệp WAL** với `configure_connection` như app thật, rồi xoá bản chép. Viết hướng dẫn cho Windows. | `src/storage_stats.rs`, `src/bin/db_stats.rs`, `tests/dot4_design_bench.rs`, `docs/khao-sat-2026-12-19/dot4/huong-dan-do.md` | — | Có (viết và chạy thử trên DB giả); số thật do chủ dự án đo | S |
| **L2** | Bước thang 11, `rewrites_data: false`. Gồm: bảng `sender_names` + trigger, chỉ mục `(sender_name, ts)`, chỉ mục `idx_messages_unread_num`. Viết lại `from:` theo F-A, có nhánh rơi về khi thiếu bảng. Viết lại `list_unread_threads` theo A3 (`CROSS JOIN`, khoá phụ). Sửa `schema_ladder_regressions.rs:206`. Ghi `CHANGELOG.md`: "app cũ không mở được DB đã nâng". | `src/store_migration.rs`, `src/store.rs`, tests, `CHANGELOG.md` | L1d (chủ dự án chốt số thật); L1b nên gộp trước để tránh xung đột `store.rs` | Có, sau khi chốt | M |
| **L2b** | Sửa câu "0,27 s" trong `dot3-bao-cao-cuoi.md`. | docs | L2 | Có | XS |
| **L3** | Thêm mã lỗi đã có bằng chứng vào `LoginFailureKind`. Ví dụ `WrongCredentials` và `CaptchaRequired`, kèm câu tiếng Việt. | `src/login_error.rs`, tests | Evidence trong `docs/re-notes/` (chủ dự án); L1c | Sau khi có evidence | S |

## Ghi chú phối hợp

- **L1c và `modals.rs:11519`.** Dòng này xoá `login_status_msg`. Thiết kế đã thêm một chỗ kiểm phụ trong `gui.rs`: `login_failure` chỉ hiện khi `login_status_msg` rỗng. Nhờ vậy L1c không phải sửa `modals.rs`. Khi phiên đang sửa `modals.rs` xong, đổi dòng đó sang `clear_login_feedback()` trong một commit riêng.
- **L1b và L2 cùng sửa `store.rs`,** ở các hàm khác nhau. Nên gộp L1b trước, rồi mới mở L2.
- **L2 chạm đường ghi `messages`** (thêm chỉ mục và trigger). P1 đã tối ưu đường này. Bài test `total_changes()` của P1 phải vẫn xanh. Nếu số thật trên Windows cho thấy chi phí chèn lớn hơn nhiều so với +28 %, chủ dự án có thể chỉ làm A3 (+14 %) và giữ `from:` như hiện nay.
- **Thứ tự chủ dự án duyệt:** L1d → L1b → L1c. L1d đi đầu để chủ dự án đo (`huong-dan-do.md`) trong lúc cloud làm các lát còn lại.

## Cập nhật 2026-12-22

- **F-A đã làm**, theo yêu cầu trực tiếp của chủ dự án, **ở bậc thang 14** (không phải 11): các bậc 11–13 đã dùng cho danh sách việc, khối ghi chú và bộ lọc đã lưu (PR #35).
  - Bước 14 `sender_names_index`, `rewrites_data: false`: bảng `sender_names`, hai trigger, chỉ mục `idx_messages_sender_name_ts`. `from:` dùng truy vấn con; thiếu bảng (DB mở không qua thang) thì dùng `LIKE` cũ.
  - Test: `tests/search_from_operator.rs` (so khớp với `LIKE` cũ trên 19 truy vấn, kế hoạch truy vấn dùng chỉ mục, trigger, nâng v13 → v14); `schema_ladder_regressions.rs` khẳng định `SCHEMA_VERSION == 14`.
  - `CHANGELOG.md` ghi rằng app cũ không mở được DB đã nâng.
- **F-B không làm**: F-A thay nó, đúng như quyết định ngày 21/12.
- **A3 cũng đã làm, gộp vào bước 14** (chủ dự án yêu cầu): chỉ mục `idx_messages_unread_num`, `unread_threads_sql!` dùng `CROSS JOIN` và so `CAST(... AS INTEGER)`, thêm khoá phụ `t.thread_id`. Test `tests/unread_threads_query.rs` (so với truy vấn cũ trên 4 hạt ngẫu nhiên × 4 giới hạn, kế hoạch truy vấn, ba khác biệt đã duyệt ở Q2, thiếu chỉ mục). Số đo trên bản sao DB thật (L1d) vẫn chưa có; +28 % chi phí chèn là số đo trên `:memory:`.
- `from:x từ_khoá` (kết hợp với từ FTS) vẫn chậm như trước (mục 2.2 của thiết kế), chưa ép thứ tự.

