# Đợt 3 – Hiệu năng và cấu trúc: báo cáo cuối

Nhánh: `claude/confident-allen-fzlh16` (từ `origin/main` mới nhất). PR vào `main`, **chưa merge**.
Phiên cloud Linux: không có tài khoản Zalo, `session.json` hay DB thật. Không mở mạng tới Zalo; test không mở socket.

## 1. Bảng việc

| Việc | Commit | Trước | Sau | Tài liệu |
|---|---|---|---|---|
| Đo nền | `191f040` | `performance_baseline` không đo `search_messages_advanced`; chưa có công cụ đếm `freelist` | Có đo đường tìm kiếm GUI. DB giả 200k tin / 2k hội thoại kèm EXPLAIN QUERY PLAN 9 câu. Có `db_stats` (chỉ đọc, không in nội dung). | `dot3/do-nen.md`, `dot3/huong-dan-do-tren-may.md` |
| P5 – ngân sách sự kiện | `1eb2841` | 20 lô live vào cùng nhóm: 20 lượt × 8,7 ms ≈ 174 ms trong một khung. `list_saved_accounts` chạy mỗi khung trên luồng giao diện (78 µs với 10 tài khoản, cộng DPAPI trên Windows). | 1 lượt gộp ≈ 8,7 ms; khung dừng ở 8 ms. Danh sách tài khoản đọc trên luồng nền, mỗi 3 giây hoặc khi đổi. | `dot3/P5-*` |
| P6 – danh sách hội thoại | `3e75dd3` | Dựng lại ≤ 1,35 ms (2k hội thoại / 210k tin); tra ID ~8,5 µs | Không đổi mã (dưới ngưỡng đáng làm). Có điều kiện mở lại. | `dot3/P6-*` |
| P4 – DB khỏi luồng giao diện | `b8150e8` | 40 chỗ mở SQLite từ luồng giao diện; 0,7–0,9 ms mỗi lần làm mới | 36 chỗ (ratchet R15). Bốn lần làm mới chỉ đọc chạy trên `store_jobs`. | `dot3/P4-*` |
| P4 đợt 2 | `2ea6a42` | 36 chỗ mở SQLite từ luồng giao diện | 32 chỗ. Ghi "Đã lưu" (sao, bỏ lưu, ghi chú/hạn) qua `store_jobs`; "Lịch sử sửa" đọc qua `store_reads` | `dot3/P4b-*` |
| P4 đợt 3 | (PR) | 32 chỗ; làm mới nháp có thể khôi phục nháp vừa xoá | 26 chỗ. Nháp, nhắc hẹn, theo dõi từ khoá nhóm qua `store_reads`/`store_jobs`; sổ ghi thay đổi chặn lượt đọc cũ ghi đè | `dot3/P4c-*` |
| P4 đợt 4 | (PR) | 26 chỗ | 13 chỗ. Lịch gửi, nhắc hẹn, ghi chú nhóm, xác nhận xoá hội thoại, thao tác bảng ghi chú cá nhân chạy trên luồng ghi; nút chờ lượt ghi trước để không xếp trùng | `dot3/P4d-*` |
| P9 – trải nghiệm (U4, U10) | `d555cd5` | Tìm kiếm gộp tin trùng chữ ở hai hội thoại; bấm không tới đúng tin; lỗi đọc DB hiện như "không tìm thấy" | Giữ `msg_id`; có 3 trạng thái; bấm mở đúng tin; đổi một số nhãn sang tiếng Việt | `dot3/P9-*` |
| P7 – hàm gọi API (lát đầu) | `00b5676` | 89 chỗ tự giải mã, lỗi giải mã bị nuốt | `ApiError` có kiểu; `Session::call_get`/`call_post`; nhóm hồ sơ mạng xã hội đã chuyển; gói tin giữ nguyên từng byte | `dot3/P7-*` |
| P7 đợt 2 | `80836c7` | 85 chỗ tự giải mã; lỗi mạng mất nguyên nhân gốc khi qua `ApiError` | 78 chỗ; nhóm kết bạn (7 lời gọi) qua lời gọi chung; lỗi mạng giữ nguyên nguyên nhân | `dot3/P7b-*` |
| P7 đợt 3 | `d3bd0be` | 78 chỗ tự giải mã, 70 chỗ tự mã hoá tham số | 67 và 59 chỗ; nhóm cài đặt hội thoại (11 lời gọi), kể cả endpoint có dự phòng qua `call_*_payload_at` | `dot3/P7c-*` |
| P7 đợt 4 | (nhánh `perf/dot3-p7d`) | 67 chỗ tự giải mã, 59 chỗ tự mã hoá tham số | 52 và 44 chỗ; nhóm gửi tin và trạng thái (15 lời gọi). Hàm gửi tin giữ hành vi cũ khi giải mã hỏng (`call_post_sent`), không mở đường gửi trùng | `dot3/P7d-*` |
| P7 đợt 5 (P7e) | (nhánh `perf/dot3-p7e`) | 52 chỗ tự giải mã, 44 chỗ tự mã hoá tham số | 45 và 35 chỗ; nhóm bảng tin, ghim tin và bình chọn (9 lời gọi). Ghim tin giữ hành vi cũ khi giải mã hỏng (`call_post_sent` / `call_get_sent`) | `dot3/P7e-*` |
| P7 đợt 6 (P7f) | (nhánh `perf/dot3-p7f`) | 45 chỗ tự giải mã, 35 chỗ tự mã hoá tham số | 40 và 32 chỗ; nhóm đọc nhóm và hồ sơ (5 lời gọi). Giải mã hỏng thành lỗi, không xoá dữ liệu tại máy; tin trên đám mây không còn đánh dấu nhầm "hết lịch sử" | `dot3/P7f-*` |
| P1 – chặn ghi thừa | `a6a4360` | Ghi lại 1.000 tin không đổi: 164–185 ms, 13.625 lượt đổi dòng | 13 ms, 0 lượt đổi dòng (DB tệp: ~900 → 57 ms cho 5.000 tin) | `dot3/P1-*` |
| Tài liệu chung | `7354ba5` | — | KIEN_TRUC_HE_THONG cập nhật; có mục mô hình đe doạ; DA_BIET sinh lại đúng repo; AGENTS.md có R15 | — |

Mỗi việc có tệp `-red.txt` (đỏ trước), `-test.txt`, `-clippy.txt`, `-invariants.txt` (nếu có sửa mã). Lần chạy cuối:
- `check_invariants` 0 vi phạm;
- `clippy -D warnings` sạch;
- `cargo test` 1618 đạt, 0 lỗi, 10 bỏ qua (bài đo và test chỉ chạy trên Windows).

Phản biện độc lập bằng subagent (đưa mã, không đưa kết luận):
- **P5:** 6 điểm. Một lỗi thật ở nhánh bí danh khi gộp lô đã được thiết kế lại.
- **P4:** 1 lỗi thật, đã sửa: mất chuông và thông báo "Đã gửi tự động" khi làm mới thành bất đồng bộ.
- **P4 đợt 3:** 1 lỗi thật, đã sửa: sổ ghi thay đổi nháp bị đặt lại về 0 khi xoá dữ liệu máy; nay nằm ngoài trạng thái theo tài khoản.
- **P4 đợt 4:** 1 lỗi thật, đã sửa: bấm "Hẹn giờ" hai lần trước khi lượt ghi đầu xong có thể xếp và gửi hai tin. Thêm 4 điểm nhỏ đã sửa (nhắc hẹn trùng, "Gửi ngay" theo danh sách cũ, chặn thao tác bảng quá rộng, mở ghi chú đang lưu dở).
- **P7:** gói tin và mã hoá được xác nhận không đổi. Hai điểm hành vi đã sửa: giữ `SessionError` để nhận ra hết phiên, và giữ điều kiện `error_code == 0`.

## 2. Việc hoãn

| Việc | Lý do | Điều kiện làm tiếp |
|---|---|---|
| P2, P3 (thang `user_version`), P10 (SQLite là nguồn chuẩn) | Trước đây chờ A1. A1 nay đã vào `main` (P1 đã làm xong sau đó), nên các việc này có thể bắt đầu. P2 dựa trên P1. | Làm tiếp theo thứ tự P2 → P3 → P10. |
| P8 (tách hàm lớn trong `gui.rs`/`worker.rs`) | A2 và F-T7-3 chưa vào `main`. | Cả hai vào `main`. |
| P9: U3, U8, U9 | Đụng các hàm lớn thuộc P8. | Sau P8. |
| P9: U11 (vẽ lại 16 ms khi giữ Ctrl/Shift) | Mẹo dán ảnh chỉ có trên Windows; không kiểm được độ trễ dán trên Linux. | Đo trên Windows. |
| P9: U12 (công tắc cho trình đọc màn hình) | Cần trình đọc màn hình để kiểm. | — |
| "Workspace nhóm" | Hai test có sẵn dùng chuỗi này làm mốc; đổi cần sửa test. | Chủ dự án quyết. |
| P4 phần còn lại (13 chỗ) | "Gửi ngay" lịch hẹn, ghi chú cá nhân (8: lưu/flush làm cổng chặn, đọc danh sách, ngăn soạn), cửa sổ ghi chú dán, nhãn chung (2), tra số điện thoại, `new`. Lý do từng chỗ: `dot3/P4d-tomtat.md`. Lưu ghi chú nhóm tự động còn dùng luồng riêng ngoài hàng đợi chung (có từ trước). | Thiết kế lại người gọi; R15 giữ ratchet. |
| P7 phần còn lại | Điểm xử lý hết phiên duy nhất có kiểm dấu tài khoản và xô token đụng `worker.rs` (P8, nhóm A/B). Còn 32 chỗ chưa chuyển (sau P7f; còn tải tệp, gửi nhiều bước, đồng bộ điện thoại, nhãn dán, đọc tin/nhóm có đường `plain_params` dự phòng). | Chuyển từng nhóm; `ApiError::is_auth()` là móc sẵn. |

## 3. Chủ máy cần đo hoặc kiểm trên Windows

Theo `dot3/huong-dan-do-tren-may.md`:
1. **`ui_slow.log` trên phiên chat thật:**
   - `events p95`, `events_deferred`, `events_coalesced` khi nhóm đông nhắn liên tục (P5);
   - khung bấm nút "Đã lưu" trước và sau (P4);
   - `workspace/filter` p95; nếu ≥ 4 ms thì mở lại P6.
2. **`db_stats` trên máy dùng lâu:** `freelist_count`, `free_percent`. Ngưỡng làm P10: free ≥ 20 % **và** ≥ 50 MB.
3. **Chi phí DPAPI** khi đọc danh sách tài khoản (P5) với nhiều tài khoản đã lưu.
4. **Bấm thử trên giao diện:**
   - kết quả tìm kiếm toàn cục mở đúng tin;
   - dòng "Đang tìm…" và dòng báo lỗi;
   - chuông "Đã gửi tự động" khi tin hẹn giờ gửi;
   - Nhật ký và hồ sơ bạn bè (nhóm P7) vẫn tải như cũ.
5. **Dọn nhánh:** nhánh `perf/dot3` trên origin bị đẩy nhầm (cùng commit `1eb2841`). Xoá từ phiên cloud thất bại vì proxy ngắt kết nối. Vui lòng xoá tay.

## 4. Việc đề xuất (ngoài P1–P10)

- **Tìm kiếm `LIKE` dự phòng và `from:` quét toàn bảng**: khoảng 0,27 s trên 200k tin. Hướng sửa:
  - FTS5 trigram cho mảnh giữa từ;
  - chỉ mục `(sender_id, ts)` cho `from:`.
- **`list_unread_threads`** mất 216 ms trên 2k hội thoại (MCP/TUI). Hướng sửa: lưu bộ đếm chưa đọc theo hội thoại.
- **Bộ phân loại lỗi đăng nhập** để thay chuỗi lỗi thô `"Lỗi đăng nhập: {err}"` (U10).
