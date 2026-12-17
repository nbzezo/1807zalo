# Bàn giao cho Claude — tạm dừng P31

> **Đã tiếp tục ở P32 (17/12/2026).** Nội dung dưới đây là trạng thái lúc tạm dừng P31, giữ làm lịch sử. Trạng thái hiện tại: [IMPLEMENTATION_PROGRESS.md](IMPLEMENTATION_PROGRESS.md) và [NOTES_ACCEPTANCE.md](NOTES_ACCEPTANCE.md).

Ngày 17/12/2026. Người dùng yêu cầu tạm dừng để Claude tiếp tục. Workspace: `C:\X1 Gen7 _ Document\1807zalo`.

## Điều bắt buộc

- Giữ TOÀN BỘ tracked/untracked changes của P1–P31. Không reset/checkout/clean, không commit/push, không agent hoặc coding song song. Không mở phiên mới khi chưa được yêu cầu.
- Đọc AGENTS.md, docs/NOTES_PLAN.md, docs/IMPLEMENTATION_PROGRESS.md và docs/NOTES_ACCEPTANCE.md. Làm tuần tự, mỗi process test/check/build kết thúc rồi mới chạy process tiếp. Không cargo fmt --all.
- CodeGraph có index nhưng cuối P31 báo auto-sync DISABLED do writer lock; phải đọc mã hiện tại trực tiếp để xác minh. Không tự index lại.
- Rust comments/log English; UI/errors Vietnamese; TextRole/palette. Regression dưới tests/, SQLite :memory:, fake time/temp data, không real session/profile/secrets/live external network. Không thay cipher/signing semantics thiếu capture evidence. Không suppress lint hoặc tăng ratchet.
- Nếu automatic approval review từ chối thì không retry/workaround; ghi đúng lý do và báo người dùng. P31 không gặp review rejection.

## Trạng thái kiểm tra

- P30 MÃ TRƯỚC P31: full suite ngoài sandbox 886 PASS / 0 fail / 1 benchmark ignore, 96 targets; invariants R1–R14, diff check, cargo build --locked đạt. Các kết quả này KHÔNG chứng minh mã P31.
- P31 ban đầu tái hiện đủ 185 diagnostics: `target/p31-clippy.jsonl`, stderr tương ứng. Log cũ P30: `target/notes-plan-clippy.log`.
- Sau sửa, lượt 3 còn 25 diagnostics ở lib; đã xử lý tiếp. Lượt 4 không phát diagnostics lib, đi tiếp vào integration tests và DỪNG tại `tests/ui_media_issue_regressions.rs:171`, lint `clippy::manual_find` trong helper tìm python/python3. Chưa biết các target sau còn lỗi gì.
- Lượt cuối: `target/p31-clippy-4.jsonl`, `target/p31-clippy-4-stderr.log`, exit 1. Không coi Clippy toàn repo đạt.
- CHƯA chạy tests/invariants/diff-check/build sau các sửa P31. Phải kiểm tra lại toàn bộ, đặc biệt source-contract tests và các helper được include/extract từ source.
- Đã thu kết quả exec session cuối. `Get-Process cargo,rustc,clippy-driver,link,lld-link` không có process tại thời điểm bàn giao. Không có agent hoặc UI automation đang chạy.

## Những gì P31 đã sửa (cần review và verify)

- 112 nhóm gợi ý MachineApplicable đã rà soát: cast/borrow/clone thừa, map_or, chars replace, is_multiple_of, as_chunks, div_ceil, boolean/conditional, deprecated fetch_update -> try_update, Vec conversions… Không dùng cargo clippy --fix hoặc cargo fmt --all.
- Chủ động BỎ gợi ý MachineApplicable cho `media::is_usable_ffmpeg_file`: Clippy trên Windows đề nghị xóa nhánh Unix permission. Sửa thủ công trả `meta.is_file()` cuối hàm và GIỮ kiểm tra execute bits trên Unix.
- Clamp UI dùng bounds hằng có thứ tự và GIỮ phép min/max đầu để bảo toàn NaN fallback cũ. Ví dụ `x.min(260).max(110)` -> `x.min(260).clamp(110,260)`; max/min tương tự. Cần invariants và regression kiểm tra.
- Gom tham số liên quan thành tuple destructuring: ZRTP cmd/sub_cmd; feed cursor IDs; passcode mode/hint; avatar center/radius; texture key/tex/bytes; worker gui_tx/ctx; Windows ffmpeg directories; RTP header fields; thread-script trigger/arg. Đã sửa callers trong src. Wire serialization/body không chủ ý thay đổi.
- Thêm `NativeVideoForward`, `DocumentPreview`, `ChatBubble` structs cho những hàm có nhiều tham số. ChatBubble giữ lifetime riêng cho MapCacheState. Nơi gọi dùng trường có tên. `bubble_context_menu` chỉ bỏ `_has_interactive_card` thực sự không dùng; GIỮ display_sender bằng tuple `(idx, _display_sender)` vì field này vẫn dùng. Compile lib lượt cuối không còn lỗi.
- Aliases: ZrtpInitResponse, LinkCardFields (tránh trùng public LinkMetadata sẵn có), KnownThreadSnapshot, PersistedMessageFingerprint, DiscoveredConversations, EffectiveReactionCounts, CachedModels, Decoder, HistoryLoadMap, QuoteMedia, WindowsFfmpegDirectories.
- Box payload `LocalPageOutcome::Loaded(Box<Option<Thread>>)` và `BgEvent::AttachmentSent.msg: Box<ChatMessage>`; unwrap box tại receiver, giữ behavior.
- Xóa private dead helpers `handle_sticker_fetch_failure` (giữ bản _ex đang dùng), `toggle_saved_for`, `draw_icon_pause`; xóa field MentionProfileSheet.thread_id không đọc và initializer. Cần rà tests/source contracts có phụ thuộc chuỗi helper bị xóa.
- Rename `CompactText::from_str` -> `CompactText::new`, sửa caller production và `tests/mem_compact_regressions.rs`.
- Sort Reverse keys, c-string clipboard literals giữ pointer cast, docs rỗng/sai chỗ, file_ext assignment không được đọc, RTCP padding resize, iterator find AUD, enumerate tile loops, TUI help vec initialization, updater identical branches. Không thêm dependency/lint allow.
- Script thao tác tạm trong target/: `p31_group_args.py`, `p31_struct_args.py`, `p31_small_fixes.py`, `p31_aliases.py`, `p31_more_fixes.py`, `p31_final_lints.py`, suggestions JSON. Đây là lịch sử thao tác, KHÔNG chạy lại mù: nhiều script không idempotent hoặc đã áp dụng một phần trước lỗi. Chỉ sửa mã hiện tại trực tiếp.
- Hai lượt compile trung gian phát hiện struct bị đặt sai vị trí, alias trùng tên và display_sender bị bỏ nhầm; đã sửa trước lượt 4. Không gọi các lượt đó đạt. Có một OSError Invalid argument tạm thời khi ghi workspace.rs; kiểm tra file còn nguyên rồi ghi riêng thành công, không có auto-review rejection.

## Việc tiếp theo theo thứ tự

1. Sửa `manual_find` tại tests/ui_media_issue_regressions.rs:171; chạy lại `cargo clippy --all-targets --locked -- -D warnings` và xử lý đến khi tất cả target đạt. CMAKE_POLICY_VERSION_MINIMUM=3.5, CARGO_BUILD_JOBS=1. Không chạy chồng.
2. Review diff P31 để bảo đảm refactor tương đương, thứ tự arguments/callers đúng, public API và source-contract tests được cập nhật có ý nghĩa. Không giảm assertions chỉ để xanh. Protocol/crypto giữ semantics; chạy fixtures/capture-based tests hiện có.
3. Chạy invariants, tests phù hợp rồi full suite. ACL/junction Windows từng cần ngoài sandbox; không skip tests. Nếu escalation bị review từ chối thì dừng đúng instruction.
4. Hoàn thiện nghiệm thu native trong profile cô lập; checklist còn nguyên tại NOTES_ACCEPTANCE.md. Chưa có bằng chứng native mới từ P31.
5. Khi mã ổn định, chạy gate cuối tuần tự và build --locked. Cập nhật docs bằng kết quả thực tế, không lấy số P30 để claim mã P31.

## Native feasibility đã phát hiện

- Đã đọc Computer Use skill/guidance/confirmations trong P31, CHƯA khởi tạo helper hoặc thao tác UI.
- P30 inventory thấy bản cài đặt thật đang mở với dữ liệu thật; không chạm nó để test bản mới.
- `--offline` trong main KHÔNG đủ để khẳng định GUI không mạng: GUI branch chạy trước đường xử lý offline TUI, `ZaloGuiApp::new` luôn spawn_session_worker rồi enqueue RefreshThreads/RequestQr và CheckForUpdates.
- Vì vậy CHƯA launch app mới hoặc tạo fake session. Cần một harness/profile cô lập với fake worker/local storage injection đủ rõ trước nghiệm thu; không dùng session.json thật, không tự động auth/security, không suy offline từ tên cờ.
- Computer Use dùng @oai/sky qua node_repl; phải đọc skill trước automation, chọn đúng returned window. Policy yêu cầu xác nhận lúc xóa dữ liệu qua native UI, không tự bỏ qua chỉ vì fixture.

## Các phần plan còn chưa nghiệm thu

Toàn bộ checklist Windows tại NOTES_ACCEPTANCE.md: themes/hẹp/hai layouts; Tab/focus/CtrlS/Esc/dirty-save; mention/IME/send; popup không steal focus; picker/drop/file+bitmap paste/viewer/history; Task form/related/recurrence; tray/lock/ACK/account activation; restart/switch/data; update offline/success/failure; contrast và CPU/RAM/I/O sau tắt feed. Các model/worker tests P30 không thay bằng chứng native. Chưa đánh dấu NOTES_PLAN hoàn tất.
