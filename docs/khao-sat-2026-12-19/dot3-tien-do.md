# Tiến độ Đợt 3 – Hiệu năng và cấu trúc (phiên cloud)

- Nhánh: `claude/confident-allen-fzlh16` (nhánh được chỉ định cho phiên), tách từ `origin/main` = 93bdae0.
- Môi trường: Linux, 4 lõi. Không có Codex hay jev: thay bằng tự soát và subagent soát độc lập (mục 5 của yêu cầu phiên).

## Chuẩn bị môi trường

- Build lần đầu hỏng vì thiếu `alsa-sys`. Đã cài bằng `apt-get`, theo danh sách gói của `.github/workflows/ci.yml`:
  - `libasound2-dev`, `pkg-config`, `nasm`, `cmake`;
  - `libxcb-render0-dev`, `libxcb-shape0-dev`, `libxcb-xfixes0-dev`, `libxkbcommon-dev`;
  - `libssl-dev`, `libgtk-3-dev`;
  - và `libwayland-dev`, `libx11-dev`, `libxcursor-dev`, `libxrandr-dev`, `libxi-dev`, `libgl1-mesa-dev`, `libfontconfig1-dev`, `libdbus-1-dev`.
- `.cargo/config.toml` đã đặt `CMAKE_POLICY_VERSION_MINIMUM=3.5`.

## Phối hợp với nhóm A/B (kiểm lúc bắt đầu)

- `origin/handoff/dot1-nhom-ab` chỉ có một commit tài liệu bàn giao (2c61f7f). **A1, A2, F-T7-3 chưa vào `origin/main`.**
- Theo mục 4 của yêu cầu phiên, các việc sau được làm sau cùng hoặc hoãn:
  - P1, P2, P3, P10 hoãn vì đụng đúng migration và trigger mà A1 sửa. P2 nằm trong chuỗi P1→P2→P3→P10.
  - P8 dừng vì A2 và F-T7-3 chưa vào `main`.
- Kiểm lại trước mỗi việc bằng `git fetch`.

## Nhật ký

| Bước | Trạng thái | Ghi chú |
|---|---|---|
| Đo nền | xong | `dot3/do-nen.md`, `dot3/huong-dan-do-tren-may.md`. Thêm công cụ `db_stats` và `storage_stats`. Sửa `performance_baseline` để đo `search_messages_advanced`. Có DB giả 200k tin / 2k hội thoại. |
| P5 | xong | `dot3/P5-*`. Có subagent phản biện thiết kế: 6 điểm, đã xử lý (một điểm bác vì sai). |
| P6 | đo xong, không sửa mã | `dot3/P6-so-do.md`. Dựng lại danh sách ≤ 1,4 ms; tra ID khoảng 8,5 µs. Không đáng làm khi so với rủi ro "nhiều chỗ ghi". Có điều kiện mở lại. |
| P4 | xong (một phần theo thiết kế) | `dot3/P4-*`. Luật R15 đếm chỗ mở SQLite trên luồng giao diện theo ngữ cảnh gọi: 40 → 36. Chuyển 4 lần làm mới chỉ đọc sang `store_jobs`. Phản biện subagent: 1 lỗi thật (chuông tự gửi), đã sửa. |
| P9 | xong một phần | `dot3/P9-*`. Làm U4 (tìm kiếm giữ ID tin, 3 trạng thái) và U10 (từ ngữ). U3, U8, U9 chờ P8; U11, U12 không kiểm được trên Linux. |
| P7 | xong lát đầu | `dot3/P7-*`. `ApiError` có kiểu, `Session::call_get`/`call_post`, nhóm hồ sơ mạng xã hội. Gói tin giống từng byte. Phản biện subagent: 2 điểm hành vi, đã sửa. |
| Tài liệu | xong | KIEN_TRUC_HE_THONG (thêm mục mô hình đe doạ), DA_BIET sinh lại, AGENTS.md có R15. |
| P4 đợt 2 | xong | `dot3/P4b-*`. R15 36 → 32: ghi "Đã lưu" qua `store_jobs`, đọc "Lịch sử sửa" qua `store_reads`. |
| P4 đợt 3 | xong (chờ PR) | `dot3/P4c-*`. R15 32 → 26: nháp và nhắc hẹn đọc qua `store_reads` có sổ ghi thay đổi (nháp đã xoá không quay lại); xoá nhắc hẹn và theo dõi từ khoá nhóm qua `store_jobs`/`store_reads`. Phản biện subagent: 1 lỗi thật (sổ ghi bị đặt lại khi xoá dữ liệu máy), đã sửa. |
| P4 đợt 4 | xong (chờ PR) | `dot3/P4d-*`. R15 26 → 13: lịch gửi, huỷ lịch, nhắc hẹn, ghi chú nhóm, xác nhận xoá hội thoại qua `store_writes`/`store_reads`; thao tác bảng ghi chú cá nhân qua `note_jobs`. Phản biện subagent: 1 lỗi thật (bấm "Hẹn giờ" hai lần xếp hai tin), đã sửa, cùng 4 điểm nhỏ. |
| P7 đợt 2 | xong | `dot3/P7b-*`. Nhóm kết bạn (7 lời gọi) qua `call_*_payload`; `ApiError::Transport` giữ nguyên lỗi gốc. Phản biện subagent: 1 thay đổi hành vi (giải mã hỏng thành lỗi), giữ có chủ đích và ghi lý do. |
| P7 đợt 3 | xong | `dot3/P7c-*`. Nhóm cài đặt hội thoại (ghim, chưa đọc, tắt thông báo, ẩn, xoá, rời nhóm, lưu trữ: 11 lời gọi). Thêm `call_*_payload_at` cho endpoint có dự phòng. Phản biện subagent: gói tin giống từng byte, không thêm thay đổi hành vi ngoài "giải mã hỏng thành lỗi". |
| P7 đợt 4 | xong | `dot3/P7d-*`. Nhóm gửi tin và trạng thái (gõ phím, đã xem, cảm xúc, xoá phía tôi, thu hồi, tin văn bản/nhóm, trích dẫn, nhãn dán, liên kết: 15 lời gọi). Hàm gửi tin và cảm xúc qua `call_post_sent`: giải mã hỏng giữ phong bì thô như cũ để tránh gửi trùng. Phản biện subagent: gói tin giống từng byte, không có đường gửi trùng mới; chuyển cảm xúc sang giữ hành vi cũ. Nhánh `perf/dot3-p7d`. |
| P7 đợt 5 (P7e) | xong | `dot3/P7e-*`. Nhóm bảng tin, ghim tin và bình chọn (9 lời gọi trong 6 hàm; bỏ `board_post_json` không dùng). Ghim tin qua `call_post_sent` và hàm mới `call_get_sent`, giữ phong bì thô khi giải mã hỏng để tránh ghim trùng. Phản biện subagent: gói tin giống từng byte; danh sách bảng tin không còn coi giải mã hỏng là "không có ghim" và xoá cờ ghim tại máy. Nhánh `perf/dot3-p7e`. |
| P7 đợt 6 (P7f) | xong | `dot3/P7f-*`. Nhóm đọc nhóm và hồ sơ (`fetch_group_profiles`, `get_groups`, `get_mini_profiles`, `get_cloud_messages`, `get_user_settings`: 5 lời gọi). Thêm `call_get_no_params*` cho GET không có `params`. Giải mã hỏng thành lỗi; mọi người gọi bỏ qua lỗi mà không xoá dữ liệu tại máy. Tin trên đám mây không còn coi giải mã hỏng là "hết lịch sử". Phản biện subagent: gói tin giống từng byte. Nhánh `perf/dot3-p7f` (từ `perf/dot3-p7e`). |
| P1 | xong | `dot3/P1-*`. A1 đã vào `main`. Ghi lại 1.000 tin không đổi: 164–185 → 13 ms, 13.625 → 0 lượt đổi dòng. Chặn `UPDATE` thừa, thêm `WHEN` cho trigger FTS, dùng bộ nhớ đệm câu lệnh (chi phí chính do đo phát hiện). Phản biện subagent: 1 lỗi thật (NULL), đã sửa. |
| P3 | xong | `dot3/P3-*`. Thang `user_version` lên 10: mọi bảng (nhãn, hộp thư đi, ghi chú, công việc, lịch gửi) qua thang; sao lưu `.vN.bak` trước bước viết lại; chạy ở luồng nền khi kích hoạt tài khoản. Phản biện subagent: 5 điểm, sửa 3 (kèm test), 2 ghi lại. Nhánh `perf/dot3-p3`. |
| P8 chặng 1 | xong, chờ duyệt | `dot3/P8-*`. Nhánh `refactor/dot3-p8`. `render_chat_workspace` 10.532 → 64 dòng; `render_settings_modal` 4.173 → 450 dòng (10 tab, `SettingsActions`). Hàm bố cục thuần có test đặc tả. Phản biện subagent: không thấy thay đổi hành vi. `handle_events`, `spawn_session_worker` và gom trạng thái theo tài khoản chờ P2 vào `main` (chặng 2). |
| P2 | xong, PR #11 | `dot3/P2-*`. Nhánh `perf/dot3-p2`, tách từ main e0b5e29 (đã có P1, P3). Sổ dấu vân tay theo tin ở GUI: lô chỉ mang tin đổi và tin mới nhất; đối soát ở lô đầu mỗi lượt, rồi mỗi 200 lô hoặc 10 phút; lô ghi lỗi được luồng ghi giữ lại (theo lượt tài khoản và thế hệ xoá dữ liệu, tối đa 3 lần). Tin mới ở hội thoại 2.000 tin, phía ghi: 7,4 → 0,22 ms. Phản biện subagent: 2 lỗi thật (lô giữ lại sống qua xoá dữ liệu; thứ tự gộp lô đủ) và 2 rủi ro, đã sửa kèm test; 2 rủi ro ghi thành giới hạn. Đột biến: 25/26 bị bắt (1 tương đương). |
| P2b | xong, chờ duyệt commit | `dot3/P2b-*`. Nhánh `perf/dot3-p2b`. `upsert_thread_on_conn` và `upsert_thread_vanish_on_conn` qua `prepare_cached`. Lô "cả danh sách" phía ghi: 28 → 1,6 ms (200 hội thoại), 289 → 16,7 ms (2.000); lô tin mới 0,2–0,3 → 0,03–0,08 ms. |
| P8 chặng 2 | xong, chờ duyệt | `dot3/P8b-*`, `P8-thiet-ke.md` mục 5. Nhánh `refactor/dot3-p8-stage2` (từ 344eacb). Gom trạng thái theo tài khoản vào `account_state.rs` (7 nhóm, 114 trường, reset = phép gán; 6 trường giữ bộ đếm/dung lượng ở ngoài). `handle_events` 3.447 → 277, `spawn_session_worker` 8.026 → 1.630. Phản biện subagent: 2 lỗi thật trong mã `cfg(windows)`, đã sửa kèm test; thêm kiểm chéo đích Windows. |
| P9b | xong, chờ duyệt commit | `dot3/P9b-*`. Nhánh `ux/dot3-p9b`. U9: ô "Tìm trong Cài đặt…" (70 nhãn, cuộn tới hàng) và gộp ghi tệp cài đặt (300 ms, tối đa 1 s). U3: hàng đợi tối đa 3 thông báo, lỗi ghim không bị đè, mức "Cảnh báo" 8 s (24 lời gọi). U8 lát nhỏ: `enum Page`, Ctrl+1..6, phím chạy ở trang Công việc, Cloud theo `send2me_id`; ngăn xếp Esc để sau. U12: công tắc khai báo CheckBox, tên và trạng thái cho AccessKit. U11 để lại (chủ dự án chọn). Phản biện subagent: 5 lỗi thật + 3 rủi ro, đã sửa kèm test. Đột biến 26/26. |
| P10 | xong phần làm được, PR #15 | `dot3/P10-*`. Nhánh `perf/dot3-p10`, tách từ main ade2c9a, rồi đưa lên main 0e5a452 (đã có P2b qua PR #13 và P8 chặng 2 qua PR #14). Kiểm kê: SQLite giữ 8 trường; 14 trường + thứ tự danh sách chỉ có trong JSON; quy tắc ưu tiên hiện có đã là "SQLite thắng" cho mọi trường SQLite có (6 test đặc tả). Làm ngay: gộp ghi `threads.json` 3 giây một lần (`persist_queue::serve`, ô chờ), ghi log khi lỗi, thứ tự an toàn với ghi thẳng, xoá hội thoại, xoá dữ liệu, chuyển tài khoản, đăng xuất. 2.000 hội thoại, phía ghi: 6,3–7,2 → 3,0–3,6 ms/lô. Phản biện subagent: 4 rủi ro và 1 nit, đã sửa kèm test. Đột biến: 18/21 bị bắt, 2 tương đương, 1 chưa kiểm được. **Chủ dự án quyết (2026-12-21):** giữ khoảng gộp 3 giây, chưa bỏ JSON. Thu gọn DB vẫn chờ số `freelist_count` trên máy dùng lâu (Q4). |
| P10c | xong, chờ duyệt | `dot3/P10c-*`. Nhánh `fix/p10-wait-budget-discard`. Hai điểm mức thấp từ review PR #15: `wait_settled` giữ một ngân sách cho cả lô và danh sách (thoát 3 s không còn thành 6 s); `discard_thread_list` chỉ bỏ hàng chờ của đúng tài khoản. Test P10 dựa vào thời gian thực được làm chắc hơn. Test 1851 đạt / 0 lỗi; clippy 0 trên Linux và windows-gnu. |
