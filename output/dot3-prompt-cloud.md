Bạn là phiên Claude Code trên cloud. Nhiệm vụ: triển khai **Đợt 3 – Hiệu năng và cấu trúc** của kho `nbzezo/1807zalo` (ứng dụng Zalo native viết bằng Rust, tên nhị phân `1807zalo`). Hãy tự chủ làm hết các bước. Chỉ dừng lại hỏi khi gặp đúng những điểm dừng ghi ở mục 7.

## 1. Đọc trước khi làm
1. `AGENTS.md`: quy tắc của kho và bảng luật mà `scripts/check_invariants.py` kiểm.
2. `docs/khao-sat-2026-12-19/KE_HOACH_THUC_HIEN.md`:
   - mục 0 (luật chơi, lối tắt bị cấm, ba điều cần biết khi viết kiểm thử);
   - mục 4 (Đợt 3: P1–P10, phần "Không tối ưu khi chưa đo");
   - mục 6 (mẫu báo cáo).
3. `docs/khao-sat-2026-12-19/dot1-bao-cao-cuoi.md`, `dot2-bao-cao-cuoi.md`, `ton-nho-tien-do.md`: để biết những gì đã có sẵn, ví dụ `store_jobs::submit_with_reply` (N1), `AccountStamp` (N2), `GenerationCell`, outbox.
4. `docs/PERFORMANCE_BASELINE.md`, `tests/performance_baseline.rs`.

Số dòng trong kế hoạch có thể đã lệch. Mở mã để xác nhận hiện trạng trước khi sửa.

## 2. Môi trường cloud: khác với máy chủ dự án
- **Không có Codex, không có jev.** Bỏ qua mọi bước "Codex phản biện" và "jev chấm" trong tài liệu, thay bằng tự soát ở mục 5.
- Máy là Linux. Lệnh kiểm tra:
  ```bash
  export CMAKE_POLICY_VERSION_MINIMUM=3.5
  python3 -B scripts/check_invariants.py
  cargo clippy --all-targets -- -D warnings
  cargo test --locked --no-fail-fast
  ```
  - Nếu build thiếu thư viện hệ thống (X11, Wayland, fontconfig, ALSA…), tự cài bằng `apt` rồi ghi lại trong tiến độ.
  - Test chỉ chạy trên Windows (junction, khoá tệp) thì bỏ qua là bình thường.
  - `location_map_integration` có test đo thời gian thực, có thể chập chờn. Được coi là đạt nếu chạy riêng thì qua.
- **Không có tài khoản Zalo, `session.json` hay DB thật.** Vì vậy hai bước đo 1 (`ui_perf` trên phiên chat thật) và 4 (`PRAGMA freelist_count` trên máy dùng lâu) trong mục 4 của kế hoạch không làm được trên cloud:
  - viết sẵn công cụ hoặc hướng dẫn đo để chủ dự án chạy trên Windows;
  - bản thân phiên này đo bằng dữ liệu giả số lượng lớn (bước 2 và 3).
- Tuyệt đối không mở mạng tới máy chủ Zalo. Kiểm thử không mở socket, kể cả `127.0.0.1`.

## 3. Git (chủ dự án cho phép trước những việc sau)
- Làm trên một nhánh riêng tách từ `origin/main` mới nhất. **Được commit và push nhánh đó** lên `origin` (`nbzezo/1807zalo`; gọi `gh` luôn kèm `-R nbzezo/1807zalo`).
- Mỗi việc P một commit (hoặc vài commit nhỏ). Cuối phiên mở **một PR vào `main`** và **không tự merge**.
- Không push lên `main`, không force-push, không đụng nhánh của phiên khác.
- Không commit `session.json`, `*.db`, cookie, `zpw_sek`, `zpw_enk`, IMEI, `1807zalo.lock`, `output/`.
- Kết thúc commit bằng dòng `Co-Authored-By` theo quy ước của kho.

## 4. Phối hợp với phiên cloud khác đang chạy (nhóm A/B của Đợt 1)
Nhánh `handoff/dot1-nhom-ab` (xem `ban-giao-nhom-ab.md`, `thiet-ke-nhom-a.md`) đang làm các việc sau:
- **A1:** thêm migration (tăng `user_version`), bảng dấu đã xoá và **trigger BEFORE INSERT trên `messages`, `message_edits`, `bridge_files`** trong `store.rs`;
- **A2, F-T7-3/4/5:** sửa `gui.rs` (vòng lặp sự kiện, `SwitchHold`), `worker.rs`, `chat.rs`, `history_sync.rs`, `persist_queue.rs`.

Để tránh hai phiên đè nhau:
- Trước mỗi việc P, chạy `git fetch` rồi rebase hoặc gộp `origin/main` mới nhất.
- **P1 (trigger FTS + migration), P3 (thang `user_version`), P10 (SQLite làm nguồn chuẩn)** đụng đúng chỗ A1 sửa. Chỉ làm sau khi A1 đã vào `origin/main`. Nếu chưa vào thì làm các việc khác trước. Đánh số migration nối tiếp số của A1, không dùng lại số đó.
- **P8 (tách hàm lớn trong `gui.rs`, `worker.rs`)** để cuối cùng. Chỉ làm khi A2 và F-T7-3 đã vào main. Nếu chưa vào thì dừng ở P7 và ghi lý do trong báo cáo.
- Nếu gộp main gặp xung đột nặng với mã của nhóm A/B thì giữ hành vi của bên đó, chỉnh việc P của mình theo.

## 5. Cách làm mỗi việc (thay cho Codex/jev)
1. **Đo trước.** Ghi số trước và sau vào `docs/khao-sat-2026-12-19/dot3/Px-so-do.md`. Không có số "trước" thì không được tối ưu.
2. **Thiết kế nửa trang** `dot3/Px-thiet-ke.md` cho mọi việc đụng schema/migration, luồng, tách luồng giao diện hay lớp gọi API (P1, P3, P4, P5, P7, P10).
   - Sau khi viết, **tự phản biện như một người soát khó tính**: thứ tự migration, rollback khi lỗi giữa chừng, khoá lưu trữ theo tài khoản, chuyển tài khoản giữa chừng (`AccountStamp`/lượt), dữ liệu cũ đến muộn, luồng giao diện bị chặn.
   - Nếu có công cụ subagent thì giao một subagent soát độc lập: đưa nó mã và thiết kế, không đưa kết luận của bạn.
   - Ghi kết quả phản biện vào cuối tệp thiết kế.
3. Viết test trong `tests/` trước, thấy đỏ, lưu đầu ra vào `dot3/Px-red.txt`. Việc thuần hiệu năng không có "đỏ" thì thay bằng test bảo toàn hành vi cùng một benchmark.
4. Sửa đúng phạm vi. Chạy đủ ba lệnh và lưu đầu ra (`dot3/Px-test.txt`, `-clippy.txt`, `-invariants.txt`).
5. **Tự soát mã** trước khi commit: đọc lại diff như người soát. Với logic quan trọng, thử đột biến: đảo một điều kiện thì test phải đỏ.
6. Nếu tự soát hai lần liền vẫn thấy lỗi ở cùng một chỗ: dừng vá, tìm một bất biến đơn giản hơn hoặc thu hẹp phạm vi, ghi lại quyết định.
7. Tóm tắt theo mẫu mục 6 của kế hoạch vào `dot3/Px-tomtat.md`. Cập nhật `docs/khao-sat-2026-12-19/dot3-tien-do.md` sau mỗi việc.

## 6. Thứ tự đề xuất
1. **Đo nền:**
   - sửa `tests/performance_baseline.rs` để đo đúng `search_messages_advanced`;
   - tạo DB giả lớn (ví dụ 200k tin, 2k hội thoại) cho `EXPLAIN QUERY PLAN` các truy vấn chính;
   - viết hướng dẫn đo `ui_perf` và `freelist_count` cho chủ dự án vào `dot3/huong-dan-do-tren-may.md`.
2. **P5:** ngân sách xử lý sự kiện mỗi khung (~8 ms). Gộp `LiveThreadsUpdated` nhưng giữ đủ từng tin. Đưa việc nặng ở màn hình đăng nhập ra luồng nền.
3. **P6:** danh sách hội thoại và bố cục (số phiên bản dữ liệu, bảng tra ID → vị trí).
4. **P4:** đưa truy cập DB khỏi luồng giao diện, dùng `store_jobs::submit_with_reply`. Thêm luật vào `check_invariants.py` viết theo ngữ cảnh gọi, không theo tên tệp.
5. **P9:** trải nghiệm. Chuỗi hiện cho người dùng viết tiếng Việt; màu và cỡ chữ lấy từ bảng màu và `TextRole`.
6. **P7:** `Session::call`. **Không đổi thuật toán mã hoá hay ký**, không đổi tên trường hay giá trị trong gói tin. Chuyển từng nhóm endpoint một.
7. **P1 → P2 → P3 → P10:** chỉ khi A1 đã vào main (mục 4). P10 bắt đầu bằng bảng đối chiếu các trường của `threads.json` với bảng `threads`. Chỉ thu gọn DB khi số đo trang trống cho thấy đáng làm.
8. **P8:** cuối cùng (mục 4). Mỗi lần tách không đổi hành vi.

Kèm theo bất cứ lúc nào: cập nhật `docs/KIEN_TRUC_HE_THONG.md`, sửa đường dẫn kho trong `docs/DA_BIET.md`, thêm mục "mô hình đe doạ" (Khoá ứng dụng chỉ chặn giao diện; lịch sử trên đĩa không mã hoá).

## 7. Khi nào dừng lại hỏi chủ dự án
- Một việc buộc phải đổi giao thức hoặc mã hoá, hoặc phải gọi mạng thật.
- Migration có thể làm mất dữ liệu người dùng khi chạy giữa chừng mà không có cách sao lưu hay hoàn tác.
- Xung đột với nhánh nhóm A/B mà không giữ được hành vi của cả hai bên.
- Các trường hợp khác: tự quyết theo kế hoạch, ghi lý do vào tiến độ, rồi làm tiếp.

## 8. Kết thúc phiên
- Viết `docs/khao-sat-2026-12-19/dot3-bao-cao-cuoi.md` gồm:
  - bảng việc, commit, số đo trước và sau;
  - các việc hoãn;
  - những gì cần chủ dự án đo hoặc kiểm tay trên Windows.
- Push nhánh, mở PR vào `main` kèm báo cáo đó, không merge.
- Ngôn ngữ: chú thích và log trong Rust viết tiếng Anh; tài liệu, báo cáo và chuỗi giao diện viết tiếng Việt.
