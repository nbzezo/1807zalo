# Rà soát kế hoạch Đợt 1

**Kết luận: Chưa nên bàn giao nguyên trạng.** T1, T3, T4, T7, T9 và T10 có những điểm có thể gây mất dữ liệu, sai tài khoản hoặc làm hỏng kiểm thử hiện có.

Đã đối chiếu trực tiếp mã nguồn và dependency cục bộ. Không sửa tệp, build, chạy test, sử dụng mạng hay mở tệp bị cấm. Bỏ qua CodeGraph vì chỉ mục là `codegraph.db`, thuộc phạm vi cấm đọc.

Quy ước bên dưới: `KH` là `docs/khao-sat-2026-12-19/KE_HOACH_THUC_HIEN.md`.

## Mục 0, 1 và 5 — Quy tắc và phụ thuộc

| Vấn đề | Bằng chứng (path:line) | Sửa kế hoạch thế nào |
|---|---|---|
| Mỗi nhánh tách từ `main`, phát hành độc lập, nhưng nhiều tác vụ phụ thuộc mã chưa gộp. | KH:46,74–80 | Tách nhánh sau khi dependency đã vào `main`, hoặc quy định rõ nhánh xếp chồng. |
| T1 thiếu phụ thuộc T3 vì yêu cầu `EditFailed`. T1 và T3 cùng sửa nhánh sửa tin. | KH:76,80,142,344,360 | Ghi T1 phụ thuộc T8 và T3. Không triển khai đồng thời phần sửa tin. |
| T9 chỉ phụ thuộc T8 nhưng cần cơ chế nhận diện phiên và trả kết quả DB mà kế hoạch chưa cung cấp. | KH:75,290–295; `src/store_jobs.rs:35–69` | Tách hạ tầng trả kết quả DB thành việc chung trước T9/T10. Đưa `AccountStamp` lên trước T9. |
| Ba lần gộp T1 không độc lập về biên dịch. Thêm trường bắt buộc vào `SendMessage` và `MessageSent` buộc sửa ngay cả scheduler, script, tự động trả lời và forward. | KH:357–361; `src/gui/worker.rs:2583,2854,5008,6452` | Chia theo nhóm lệnh cùng **toàn bộ nơi tạo lệnh và sự kiện** của nhóm đó. |
| T10 vừa yêu cầu chờ quyết định, vừa cho làm ngay phần chứa chính quyết định ấy. | KH:433,444,457,466–468,531–532 | Chỉ làm trước phần khảo sát và transaction không đổi hành vi. Chốt chính sách trước khi mở rộng phạm vi xóa. |

## T0 — Lấy mốc kiểm tra

Không có vấn đề.

## T1 — Ràng buộc tài khoản và thế hệ phiên

| Vấn đề | Bằng chứng (path:line) | Sửa kế hoạch thế nào |
|---|---|---|
| **Chụp từ GUI đúng với thao tác trực tiếp**, nhưng sai nếu dữ liệu đến từ tác vụ nền của A rồi GUI B mới dựng lệnh. | `src/gui.rs:5054–5092,8794–8822`; `src/gui/workspace.rs:10943–10950,11281–11288` | Chụp dấu ngay khi khởi tạo tác vụ, truyền xuyên suốt qua kết quả trung gian và outbox. Không đóng dấu lại khi nhận kết quả. |
| Script định kỳ lấy DB theo UIN trước khi chạy, sau đó mới gửi lệnh. Đọc tài khoản hiện tại lúc gửi có thể biến nội dung A thành lệnh của B. | `src/gui/worker.rs:2774–2800,2839–2859` | Mang `origin` cùng DB và snapshot ngay từ đầu lượt chạy. |
| Epoch chỉ tăng khi UIN thay đổi. Hai lần đọc UIN và epoch riêng biệt không tạo thành một snapshot nhất quán. | `src/account_manager.rs:158–175`; `src/gui/worker.rs:1426–1435` | Sửa mô tả epoch. Thêm API đọc cặp UIN/epoch dưới cùng khóa. Xác định riêng yêu cầu đăng nhập lại cùng UIN. |
| **Lọc bằng `event_matches_active` sẽ làm mất kết quả hợp lệ khi đang chuyển tài khoản nhưng chuyển thất bại.** Chỉ so với GUI cũng có khoảng thời gian GUI còn A trong khi worker đã sang B. | `src/gui.rs:5689–5707,6696–6712,11442–11455`; `src/account_manager.rs:628–629` | Tách bộ lọc kết quả thao tác khỏi bộ lọc đồng bộ. Tạm giữ kết quả khi đang chuyển, xử lý lại khi thất bại, hủy kết quả cũ khi thành công. Chặn gửi mới trong lúc chuyển. |
| Chuyển thất bại sau khi `switch_to_account` thành công có thể để manager ở B, GUI ở A. `AccountSwitchFailed` chỉ bỏ cờ. | `src/account_manager.rs:628–629`; `src/gui/worker.rs:3585–3606,3646–3650`; `src/gui.rs:6696–6700` | Bổ sung rollback hoặc phục hồi nhất quán phiên, UIN và epoch. Đây là điều kiện để `AccountStamp` hoạt động đúng. |
| **Scheduler đã chuyển cả lô sang `sending` trước khi kiểm phiên.** Bỏ qua lượt không đưa tin về `pending`. Cơ chế phục hồi chuyển sang `failed`. | `src/gui/worker.rs:2531–2562`; `src/scheduler.rs:481–508,535–539` | Hoàn trả có điều kiện `sending → pending` cho những tin chưa bắt đầu gửi, kể cả phần còn lại của lô. Không tự gửi lại tin có kết quả mạng chưa rõ. |
| Dải enum ghi thiếu 149 dòng. Bỏ sót nhiều lệnh, kể cả `DeleteThread`, `SetThreadVanish`, `SendSeen`. Nhánh thu hồi tên `RecallMessage`. | `src/gui/worker.rs:640–1099,728,957–1008,1091–1099` | Đọc hết enum. Hợp nhất các trường `uin/activation_gen` đã có thay vì thêm hai nguồn định danh song song. |
| Forward nhiều đích thực tế là nhiều lệnh độc lập, lời nhắn kèm lại là `SendMessage` riêng. Không thể chụp một phiên cho toàn bộ thao tác theo thiết kế hiện tại. | `src/gui/modals.rs:11849–11868`; `src/gui/worker.rs:6392–6409` | Dùng một lệnh theo lô hoặc quy định rõ tính nhất quán từng lệnh, cùng dấu nguồn và xử lý lỗi từng đích. |
| Thiếu `QuoteSent`, các trạng thái tiến trình, kết quả script và một số đường gửi trực tiếp. `SendFailed` còn có thể đặt nội dung vào ô soạn của hội thoại khác cùng tài khoản. | `src/gui.rs:6882–6899,7767–7798`; `src/gui/worker.rs:4992–5013,6225–6229,7708–7715` | Kiểm kê cả sự kiện trung gian và kết quả. Chỉ khôi phục văn bản vào đúng hội thoại. Tự động trả lời phải dùng epoch của lượt poll. |
| Kiểm thử scheduler bằng `:memory:` qua API nhận đường dẫn sẽ mở DB mới mỗi lần. Worker cũng là mô-đun `pub(crate)`. | `src/scheduler.rs:53–63,482`; `src/gui.rs:46` | Tách hàm nhận `&Connection` và logic quyết định công khai dùng chung với production. |

## T2 — Chuyển hội thoại và giữ nháp

| Vấn đề | Bằng chứng (path:line) | Sửa kế hoạch thế nào |
|---|---|---|
| Khẳng định `idx` luôn được tính trong cùng khung hình không đúng. Kết quả được cache 500 ms, fingerprint chỉ xét 64 hội thoại đầu và hội thoại đang chọn. | `src/gui/workspace.rs:1791–1806,1829–1839,2002–2011,2948,2982` | Lưu ID trong kết quả tìm kiếm và xác định lại vị trí khi bấm. Kiểm tra lại khóa hội thoại ẩn. |
| Thay máy móc phép gán bằng `switch_thread_with_draft(0)` sau `insert(0, ...)` có thể lưu nháp vào sai hội thoại vì chỉ số cũ đã dịch. | `src/gui/workspace.rs:6215–6235`; `src/gui/modals.rs:2802–2804,12069–12087`; `src/gui.rs:4800–4819` | Lưu nháp trước khi thay đổi danh sách hoặc bảo toàn ID hội thoại cũ rồi chuyển. |
| Test headless được dẫn không dựng `ZaloGuiApp`. Constructor thật đọc cấu hình và khởi động worker. | `tests/chat_culling_headless.rs:19–57`; `src/gui.rs:3329–3346,3803–3810` | Chọn luôn phương án hàm thuần. Kiểm cả trường hợp B đã có nháp, đang sửa tin và chèn hội thoại mới. |

## T3 — Dừng sửa tin khi thu hồi thất bại

| Vấn đề | Bằng chứng (path:line) | Sửa kế hoạch thế nào |
|---|---|---|
| **Quy tắc `local_only → gửi thay thế` có thể tạo tin trùng.** `out_` có thể là tin đã được gửi nhưng chưa có ID máy chủ, hoặc đang gửi/chưa rõ kết quả. | `src/outgoing.rs:29–35,50–56`; `src/gui/worker.rs:6622–6633,6692–6699`; `src/chat.rs:770–796` | Phân biệt trạng thái giao nhận. Chặn sửa khi chưa có định danh thu hồi đáng tin cậy. Không mặc định gửi thêm tin. |
| `EditFailed` thiếu trạng thái thu hồi đã thành công hay chưa, ID lưu trữ và timestamp cần cho cập nhật DB. | KH:142–148; `src/gui/worker.rs:6637–6655`; `src/chat.rs:272–278` | Mô hình hóa rõ giai đoạn lỗi. Dùng lại đường `mark_outgoing_recalled` và cập nhật RAM khi thu hồi thành công nhưng gửi lại thất bại. |
| Nháp trước khi sửa nằm trong `EditingMessage.draft`, bị lấy ra rồi mất khi commit. Nối vào `draft_map` cũng có thể bị lần lưu ô soạn tiếp theo ghi đè. | `src/gui/workspace.rs:8532–8545,10263–10300`; `src/gui.rs:4616–4648` | Bảo toàn nháp gốc, nội dung sửa và nội dung người dùng vừa nhập. Quy định thứ tự khôi phục, lưu RAM và DB nhất quán. |
| Gửi lệnh vào channel thất bại vẫn mất nội dung và báo đang lưu. T3 chưa có bảo vệ tài khoản trước T1. | `src/gui/workspace.rs:10292–10300`; KH:70,76 | Xử lý lỗi enqueue. Mang dấu tài khoản ngay từ sự kiện lỗi đầu tiên hoặc chỉ phát hành cùng phần tương ứng của T1. |
| `show_error_toast` cần hai tham số. | `src/gui.rs:11610` | Dùng `show_error_toast(message, None)`. |

## T4 — Mốc đã đọc chỉ tiến

| Vấn đề | Bằng chứng (path:line) | Sửa kế hoạch thế nào |
|---|---|---|
| **Bỏ mọi ID mới không phải số sẽ làm hỏng kiểm thử đang có.** GUI chủ động dùng ID không phải số khi chưa có mốc số. | `tests/startup_history_regressions.rs:76–109`; `src/gui.rs:11815–11829` | Cho phép lưu mốc không phải số khi chưa có mốc, giữ mốc số trước dữ liệu không so sánh được. Không sửa yếu kiểm thử cũ. |
| RAM không tự thay mốc cũ không phải số bằng số mới. `compare_ids` trả `None` khiến `advance_seen` bỏ qua. | `src/unread.rs:107–121`; `src/store.rs:5049–5067` | Dùng chung quy tắc hợp nhất cho RAM, hydrate và DB. Thêm ca `local_abc → 100`. |
| SQL thực sự nằm ở `upsert_thread_on_conn`. `upsert_sync_batch` gọi thẳng hàm này. Thêm transaction vô điều kiện sẽ tạo transaction lồng nhau. | `src/store.rs:3249–3259,3331–3335,3493–3496,5095–5100` | Hợp nhất tại đường dùng chung, dùng transaction hiện hữu hoặc savepoint phù hợp. Bảo đảm đọc–so sánh–ghi nguyên tử cả giữa các connection. |
| Cho phép lưu dạng `0101` trong khi SQL unread so độ dài chuỗi có thể làm sai số chưa đọc. | KH:186,195; `src/store.rs:3389–3395` | Chuẩn hóa mốc số trước khi lưu và kiểm tra `list_unread_threads` với số 0 đầu. |

**Không tìm thấy đường hợp lệ cần lùi mốc số.** Đánh dấu chưa đọc thủ công dùng cờ và API riêng (`src/gui/workspace.rs:3161–3168`, `src/chat.rs:12044–12066`). Đồng bộ mốc đọc dùng `advance_seen` (`src/unread.rs:74–90,219`).

## T5 — Thông báo cập nhật PowerShell

| Vấn đề | Bằng chứng (path:line) | Sửa kế hoạch thế nào |
|---|---|---|
| Mô tả cả tiêu đề và nội dung đều lấy từ ghi chú phát hành chưa chính xác. Tiêu đề là hằng. Cơ chế an toàn đề xuất đã tồn tại trong `os_notify`. | `src/updater.rs:823–826`; `src/os_notify.rs:76–106` | Dùng chung phần gửi thông báo Windows hiện có, bổ sung lọc ký tự điều khiển. |
| Hàm thuần đặt trong nhánh Windows hoặc để private sẽ không kiểm được từ integration test đa nền tảng. | `src/updater.rs:860–890`; `.github/workflows/ci.yml:39–46` | Tách hàm chuẩn bị dữ liệu công khai, không phụ thuộc Windows. Chỉ đặt phần tạo tiến trình sau `cfg`. |

## T6 — Lọc dữ liệu nhạy cảm

| Vấn đề | Bằng chứng (path:line) | Sửa kế hoạch thế nào |
|---|---|---|
| Chỉ thay nội dung `trace` chưa đủ. Header và auth body được đưa vào lỗi, close reason được chuyển tiếp tới `log_sync`. | `src/socket.rs:1074–1092,1133–1139,1201,1230–1233` | Làm sạch ngay khi dựng lỗi và lý do đóng kết nối, trước mọi đường ghi log. |
| `session.rs` còn truyền URL, body và phản hồi nguyên văn vào logger, cũng có đường dump. | `src/session.rs:1344–1356,1712–1735`; `src/logger.rs:94–105` | Bổ sung kiểm tra đầu ra thực tế của logger, dump và lỗi trả lên. Chỉ ghi metadata an toàn. |
| Test `TgClient { token, .. }` không dựng được vì `client` private. Test `trace_summary` nhận metadata nên không thể trực tiếp nhận gói mẫu như mô tả. | `src/tg_bridge.rs:100–119`; KH:242,248–249 | Dùng `TgClient::new` với token giả. Kiểm hàm chuyển gói/header/lỗi giả thành chuỗi an toàn, công khai cho `tests/`. |
| Thử cổng đóng `127.0.0.1` vẫn là thao tác mạng. Vị trí `tg_bridge.rs:679` là lỗi gửi tệp Zalo, không phải lỗi Telegram trực tiếp. | KH:14,238,250; `src/tg_bridge.rs:674–679` | Dựng lỗi request bằng URL sai qua `build()` rồi gắn URL giả bằng `with_url`. Không mở socket. |

`reqwest::Error::without_url()` **có thật** trong phiên bản khóa `0.12.28` (`Cargo.lock:4948–4949`, mã nguồn crate `src/error.rs:74–88`).

## T7 — Chuyển tài khoản không chờ long-poll

| Vấn đề | Bằng chứng (path:line) | Sửa kế hoạch thế nào |
|---|---|---|
| **Mẫu kiểm epoch trước `lock().await` có race.** Reset có thể xảy ra giữa kiểm tra và ghi, khiến trạng thái cũ ghi đè trạng thái mới. | KH:404–410; `src/gui/worker.rs:3609–3611` | Lấy khóa ghi trước, kiểm lại account, reset epoch và phiên bản trạng thái ngay trong vùng khóa. |
| Có nhiều writer thực tế. Refresh thay toàn bộ `fresh_ps` mà không đổi reset epoch. Đăng nhập và đồng bộ điện thoại cũng dùng chung poll state. | `src/gui/worker.rs:4379–4383,4699–4713,8187–8192,8716–8719`; `src/history_sync.rs:2529–2532` | Bao phủ tất cả writer. Tuần tự hóa các lượt poll cùng phiên hoặc dùng phiên bản tăng trên mọi lần ghi/reset. Không chỉ sao chép các trường con trỏ. |
| Chỉ sửa hai vòng poll vẫn còn giữ khóa qua mạng ở đăng nhập và đồng bộ điện thoại. Đăng nhập còn giữ khóa `Session` qua nhiều `await`. | `src/gui/worker.rs:4222–4245,4300,4379–4383,8080–8087,8187–8192`; `src/history_sync.rs:2530–2531` | Mở rộng phạm vi kiểm tra khóa, phân biệt rõ hết chặn bởi poll và hết chặn bởi khóa phiên. |
| VoIP được chuyển vào `CallBridge` trước khi kiểm phiên. Một số tác vụ đồng bộ đã được tạo trước lúc lọc kết quả cuối. | `src/gui/worker.rs:3192–3197,3262–3275,4801–4819` | Chặn toàn bộ batch cũ trước mọi tác dụng phụ, kiểm lại trong task con. |
| Test chỉ đổi epoch khi Future đang chờ chưa bắt được race giữa kiểm tra và lấy khóa, hoặc hai writer cùng epoch. | KH:419–423; `src/gui/worker.rs:4707–4713` | Thêm test cạnh tranh bằng barrier/oneshot, hai writer cùng phiên và reset đúng lúc ghi lại. Helper phải truy cập được từ `tests/`. |

Đã xác nhận các API được đề cập đều có sẵn:

- `PollState: Clone` — `src/chat.rs:8091–8095`.
- `CtrlPollState: Clone` — `src/call.rs:880–884`.
- `current_poll_reset_epoch()` — `src/gui/worker.rs:1120–1133`.
- `tokio::test(start_paused = true)` — `Cargo.toml:29,100–104`, đã dùng tại `tests/sync_v2_protocol_regressions.rs:1520`.

## T8 — Gom trạng thái theo tài khoản

| Vấn đề | Bằng chứng (path:line) | Sửa kế hoạch thế nào |
|---|---|---|
| Chỉ lấy hợp các trường đang được xóa ở ba nhánh sẽ bỏ sót trường mà cả ba cùng quên. Đáng chú ý là tệp chờ gửi, sửa tin, chuyển tiếp, xác nhận xóa và hội thoại ẩn đã mở khóa. | `src/gui.rs:3035,3093,3201,5173–5188,5274–5282,6769–6800`; `src/gui/workspace.rs:10241–10261` | Kiểm kê từ toàn bộ `ZaloGuiApp`. Bắt buộc kiểm cả trường không xuất hiện trong ba khối reset. |
| Bỏ sót logout và bắt đầu thêm tài khoản. `LoginSuccess` còn được dùng khi refresh cùng UIN. | `src/gui.rs:5462–5508,5951–6005,6018–6042,11460–11515`; `src/gui/worker.rs:4582–4586` | Định nghĩa rõ reset theo đổi danh tính, logout, wipe và refresh. Không xóa nháp khi refresh cùng tài khoản. |
| Dò mã ba lời gọi không chứng minh dữ liệu nhạy cảm thực sự bị xóa. | KH:268; `src/gui.rs:3329–3346,3803–3810` | Tách nhóm trạng thái thuần để kiểm hành vi từ `tests/`. Giữ dò mã làm lớp bổ sung. |

## T9 — Bỏ mở DB mỗi khung hình

| Vấn đề | Bằng chứng (path:line) | Sửa kế hoạch thế nào |
|---|---|---|
| **`submit` trả `()`.** Closure có thể tự gửi sự kiện, nhưng nếu mở DB lỗi thì closure không chạy. Hàng đợi đóng cũng chỉ ghi log. GUI có thể kẹt `None` vĩnh viễn. | `src/store_jobs.rs:35–41,56–69`; `src/gui.rs:6598–6609` | Thêm API trả kết quả bao phủ lỗi enqueue, mở DB và thực thi. Gửi sự kiện và yêu cầu repaint cho mọi kết quả. |
| `Option<bool>` không phân biệt đang đọc, đang ghi và lỗi. Khi tắt quyền thất bại, giữ `true` vô thời hạn mâu thuẫn với yêu cầu kiểm lại DB. | `src/gui/workspace.rs:4694–4732`; `src/store.rs:2123–2131` | Có trạng thái đang đọc, đã xác nhận, đang ghi, lỗi. Khóa thao tác khi chờ, đọc lại khi lỗi, hiển thị rõ nếu chưa xác nhận tắt thành công. |
| Cache chỉ theo thread, lọc theo UIN không chống A→B→A, wipe cùng tài khoản hoặc kết quả cũ đến muộn. MCP và TUI cũng có thể thay quyền ngoài GUI. | `src/api_mcp.rs:1142–1151`; `src/tui.rs:1460–1471`; `src/gui/worker.rs:3694–3699` | Mang account epoch, số thứ tự yêu cầu và thế hệ reset. Làm mới khi mở lại ngăn hoặc khi có thay đổi ngoài GUI. |

Đọc bất đồng bộ **tương thích với fail-closed** nếu quyền thực thi vẫn đọc DB, mặc định từ chối khi lỗi và không dùng cache GUI để cấp quyền (`src/thread_script.rs:131–135`, `src/group_llm.rs:91`, `src/agent.rs:219`).

## T10 — Xóa hội thoại

| Vấn đề | Bằng chứng (path:line) | Sửa kế hoạch thế nào |
|---|---|---|
| **Mở rộng `delete_thread` sẽ thay đổi cả “Xóa lịch sử” và “Rời nhóm”.** Hai đường này có thể vô tình xóa nháp, lịch gửi, script và nhãn. | `src/gui/workspace.rs:6020–6042,10476–10506,10590–10620` | Tách rõ ba loại thao tác và chính sách tương ứng. Không mở rộng ngầm hành vi của mọi caller. |
| Thiếu `thread_vanish`, thiếu chính sách `bridge_files`, thiếu kiểm tra cascade `backup_unknown_records`. | `src/store.rs:729–733,880–888,1877–1893,5021–5033` | Bổ sung từng bảng, xử lý riêng tệp cache ngoài DB và kiểm cả hai bảng backup. `bridge_sent` không có khóa hội thoại trực tiếp. |
| `scheduled_messages` được tạo riêng bởi scheduler, không bảo đảm tồn tại khi mở `MessageStore`. | `src/store.rs:690–765`; `src/scheduler.rs:53–78` | Khởi tạo schema trên cùng connection hoặc kiểm tra bảng tồn tại. Test cả DB chưa từng dùng lịch gửi. |
| `shared_label_links` dùng khóa ghép, không có cột `thread_id`. `delete_thread` hiện không nhận account. | `src/labels.rs:54–61,233–238`; `src/store.rs:3157` | Truyền account đã xác minh, xóa đúng `account_id`, `target_kind='thread'`, `target_id`. |
| **Giữ `saved_items` không giữ được nội dung tin.** Text, sender và tên hội thoại được lấy qua `LEFT JOIN`, sau xóa sẽ rỗng. | `src/store.rs:1795–1801,2356–2373` | Chốt giữ bản sao nội dung hay chỉ giữ bookmark với thông báo tin gốc đã xóa. Bổ sung câu hỏi vào mục 5. |
| Đếm lịch chờ có thể bao gồm `sending` và `failed`. Scheduler có thể đã claim trước khi xác nhận xóa. | `src/scheduler.rs:396–409,463–475,482–508` | Xác định trạng thái được hủy, kiểm lại trong transaction. Không hứa hủy tin đang gửi. |
| Transaction DB không ngăn hàng đợi persist độc lập ghi lại hội thoại từ snapshot cũ. | `src/gui/worker.rs:3397–3420,3523–3527`; `src/persist_queue.rs:104–116`; `src/store_jobs.rs:35–41` | Đồng bộ thứ tự xóa với persist, vô hiệu hóa snapshot cũ và cập nhật cache danh sách sau commit. |
| Chưa quy định thứ tự kết quả local/server, lỗi mở DB, lỗi enqueue và trường hợp server thành công nhưng local thất bại. | KH:461,469–470; `src/store_jobs.rs:38–41,67–69` | Chốt máy trạng thái thao tác. Với phương án mặc định, commit local thành công rồi mới yêu cầu server. Gắn `origin` và ID thao tác vào cả hai kết quả. |
| Xóa đúng ID vẫn có thể đổi hội thoại đang chọn nếu xóa dòng phía trước. Nháp, nội dung soạn và cache của hội thoại đã xóa chưa được dọn. | `src/gui/workspace.rs:10485–10505`; `src/gui.rs:4616–4648` | Giữ lựa chọn theo ID, xử lý riêng khi xóa hội thoại đang mở, dọn trạng thái liên quan sau commit. |
| Giá trị truyền dưới tên `last_cli_msg_id` hiện lấy từ `m.id`, trong khi có trường `client_message_id` riêng. | `src/gui/workspace.rs:2556–2557,2824–2829,10502`; `src/chat.rs:186,14197–14207` | Ghi nhận điểm chưa xác minh về định danh giao thức. Không tự đổi payload khi chưa có bằng chứng. |

**Không phát hiện bảng nào trong danh sách dự kiến của T10 là tên bảng không tồn tại.** Vấn đề nằm ở schema khởi tạo riêng, loại khóa và chính sách còn thiếu. Test transaction bằng trigger `RAISE(ABORT)` hoàn toàn khả thi vì `MessageStore.conn` công khai (`src/store.rs:351–353`).

## Phải sửa trước khi bàn giao

1. Sửa T1 để dấu tài khoản đi xuyên suốt từ nguồn phát sinh thao tác, kể cả script và kết quả trung gian.
2. Quy định xử lý chuyển tài khoản thất bại, rollback và kết quả gửi đang chờ.
3. Sửa scheduler để hoàn trả tin đã claim nhưng chưa bắt đầu gửi.
4. Thiết kế lại T7 cho mọi writer, kiểm phiên bản bên trong khóa ghi.
5. Tách chính sách xóa hội thoại, xóa lịch sử và rời nhóm. Chốt phạm vi dữ liệu được giữ.
6. Bổ sung cơ chế trả kết quả DB đầy đủ và phối hợp với hàng đợi persist.
7. Sửa T4 để tương thích ID không phải số, transaction hiện hữu và kiểm thử startup.
8. Sửa T3 để không gửi trùng, không mất nháp và phản ánh đúng trạng thái thu hồi.
9. Mở rộng T8/T9 cho trạng thái bị bỏ sót, kết quả bất đồng bộ cũ và quyền riêng tư thay đổi ngoài GUI.
10. Cập nhật sơ đồ phụ thuộc, ranh giới từng lần gộp và các API kiểm thử công khai, hoàn toàn ngoại tuyến.