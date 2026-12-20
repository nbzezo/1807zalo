# P5 – Ngân sách xử lý sự kiện mỗi khung (thiết kế)

## Hiện trạng (đã mở mã, `main` = 93bdae0)

- `ZaloGuiApp::check_events` (`src/gui.rs`, khoảng dòng 6644) rút **hết** hàng đợi `event_rx` trong một khung. Một đợt tin dồn (nhóm đông, nối lại sau mất mạng) làm khung đó dài bằng tổng thời gian xử lý mọi sự kiện.
- Mỗi `LiveThreadsUpdated` chạy một lượt xử lý đầy đủ. Ngoài phần trộn từng hội thoại, mỗi lượt còn có phần việc cố định tỉ lệ với **số hội thoại** chứ không với số tin:
  - dựng `live_ids` (sao chép mọi ID hội thoại);
  - `deduplicate_touched`;
  - tìm lại hội thoại đang chọn theo ID;
  - `refresh_vanish_watch`;
  - `persist_changed_threads`: sao chép hội thoại bị chạm kèm toàn bộ tin, `list_order` (sao chép mọi ID), `publish_known_threads` (sao chép ID + tên mọi hội thoại);
  - `maybe_refresh_board_pins`.
- Màn hình đăng nhập (`render_login_screen`) và thẻ tài khoản trong Cài đặt (`modals.rs`, khoảng dòng 3842) gọi `account_manager::list_saved_accounts` **mỗi khung**. Hàm này quét thư mục `accounts/` rồi đọc và giải mã từng tệp phiên (DPAPI + AES-GCM trên Windows).
- Làm mờ QR (`blur_qr_color_image`) chạy trên luồng giao diện khi nhận `QrReady`. Mỗi mã QR chạy một lần. Chỉ chuyển ra nền nếu số đo cho thấy đáng làm.

## Thiết kế

1. **Ngân sách 8 ms** (`src/event_budget.rs`, thuần, kiểm được):
   - `EventBudget::exhausted(now, handled)` trả về đúng khi đã xử lý ít nhất một sự kiện và đã quá 8 ms.
   - Trước mỗi lần lấy sự kiện, `check_events` kiểm ngân sách. Nếu hết: thử lấy **một** sự kiện để biết hàng đợi còn hay không.
     - Còn: cất sự kiện đó vào `deferred_event`, gọi `ctx.request_repaint()` rồi dừng.
     - Hết: dừng, không vẽ thêm khung thừa.
   - Khung sau lấy `deferred_event` trước `event_rx`, nên thứ tự sự kiện giữ nguyên.
2. **Gộp `LiveThreadsUpdated`** (`coalesce_following`):
   - Sau khi lấy một `LiveThreadsUpdated`, rút tiếp các sự kiện **liền sau** cùng loại, cùng `(account, epoch)`, nối `threads` theo thứ tự, tối đa 64 lô.
   - **(Bản 2, sau phản biện)** Chỉ gộp khi mọi hội thoại của lô đầu và của lô được gộp đều đã có sẵn đúng ID trong danh sách. Xem mục phản biện, phát hiện 1.
   - Sự kiện đầu tiên không gộp được được trả lại vào `deferred_event` và xử lý ngay ở vòng sau. Không sự kiện nào bị bỏ hay đảo thứ tự.
   - Lô gộp được đi qua đúng các phép lọc cũ: kiểm tài khoản và lượt, `without_pending_deletes`.
   - Lô gộp tương đương với việc worker tự gửi một lô lớn hơn. Worker vốn đã gửi lô nhiều hội thoại, và cùng một hội thoại có thể xuất hiện hai lần trong lô: vòng `for nt in updates` trộn tuần tự, nên lần sau thấy kết quả của lần trước. Vì vậy mọi tin của mọi lô vẫn được trộn.
3. **Danh sách tài khoản đã lưu** (`src/saved_accounts_cache.rs`, thuần):
   - `request(uin, now)` cấp vé nạp (vé của thế hệ mới nhất) khi:
     - chưa có danh sách;
     - đổi tài khoản đang hiện;
     - sau `invalidate()`;
     - danh sách cũ quá 3 giây.
   - Không cấp vé mới khi đã có lượt nạp đang chạy (trừ khi lượt đó treo quá 3 giây).
   - Luồng nền gọi `list_saved_accounts` rồi gửi `GuiEvent::SavedAccountsLoaded`.
   - `install` chỉ nhận vé mới nhất, mỗi vé một lần: lượt nạp bắt đầu trước khi danh sách bị đổi thì bị bỏ.
   - Gọi `invalidate()` sau khi đăng nhập thành công, chuyển tài khoản xong, xoá tài khoản đã lưu và đăng xuất.

## Tự phản biện

- **Thứ tự sự kiện.**
  - Hoãn theo ngân sách chỉ dời phần còn lại sang khung sau.
  - `deferred_event` luôn được lấy trước kênh.
  - Gộp chỉ nhận các sự kiện liền kề. Gặp sự kiện khác loại thì dừng, nên `LiveThreadsUpdated` không bao giờ vượt qua một sự kiện nằm giữa (ví dụ `AccountSwitched`).
- **Chuyển tài khoản giữa chừng.**
  - Chỉ gộp khi `(account, epoch)` trùng nhau. Lô của lượt khác dừng việc gộp và đi qua phép kiểm lượt như cũ.
  - Phép kiểm lượt chạy sau khi gộp, trên lô đã gộp. Mọi phần trong lô cùng một dấu nên kết quả giống kiểm từng lô.
- **Khác biệt hành vi.**
  - Bí danh hội thoại (`threads_represent_same_contact`): khi hai lô cách nhau có A và B là bí danh của nhau, `update_ids` của lô gộp chứa cả A lẫn B, nên B không trộn vào A ở nhánh bí danh. B được đẩy vào danh sách, rồi `deduplicate_touched` gộp lại theo đúng đường mà một lô gồm A và B vốn đi. Tin không mất.
  - Một lô gộp chỉ hiện một thông báo popup thay vì nhiều cái nối nhau. Đây là điều mong muốn.
  - `persist_changed_since_full` tăng chậm hơn, nên lần ghi đầy đủ định kỳ thưa hơn theo thời gian. Lần ghi theo thay đổi vẫn chứa mọi hội thoại bị chạm.
- **Đo tuổi sự kiện** (`ui_perf`).
  - `take_oldest_event_age` xoá mốc khi bắt đầu rút. Nếu dừng sớm, mốc được đặt lại bằng thời điểm gửi cũ (`keep_oldest_event`), nên khung sau không báo tuổi thấp hơn thật.
- **Luồng giao diện bị chặn.**
  - Một sự kiện đơn lẻ nặng vẫn chạy trọn: ngân sách không cắt giữa sự kiện.
  - Gộp có trần 64 lô để không kéo dài vô hạn khi hàng đợi không bao giờ rỗng.
- **Danh sách tài khoản.**
  - Khung đầu tiên chưa có danh sách nên khu vực tài khoản trống trong vài khung, và thẻ Cài đặt hiện "Đang tải…".
  - Thay đổi do cửa sổ khác gây ra được thấy chậm tối đa 3 giây.
  - Luồng nền chết thì sau 3 giây vé được cấp lại.
  - `is_current` phụ thuộc UIN đang hiện. Đổi UIN thì danh sách được nạp lại.
- **Không gọi mạng, không đổi giao thức, không đụng schema.**

## Kết quả phản biện độc lập (subagent, chỉ đọc mã và thiết kế)

| # | Phát hiện | Mức | Xử lý |
|---|---|---|---|
| 1 | Gộp lô làm sai nhánh bí danh. `update_ids` của lô gộp chứa cả A và B, nên B (bí danh của A, ở lô sau) không được trộn vào A. `live_ids` coi cả hai là chuẩn, nên `deduplicate_threads` cũng không gộp. Kết quả: thêm dòng hội thoại trùng và đếm chưa đọc khác. **Lập luận "dedupe gộp lại" ở bản đầu là sai.** | Vừa | **Đổi bất biến cho đơn giản hơn:** chỉ gộp khi mọi hội thoại của mọi lô (kể cả lô đầu) đã có sẵn đúng ID trong danh sách (`fold_live_batch`). Những hội thoại đó luôn đi nhánh "tìm thấy theo ID", là nhánh không phụ thuộc `update_ids`. Lô có hội thoại mới hoặc bí danh thì không gộp. Có test và đã thử đột biến (bỏ phép kiểm thì test đỏ). |
| 2 | Lô bị hoãn sang khung sau, nếu người dùng bấm chuyển tài khoản hoặc đăng xuất ngay trong khung đó, sẽ trượt phép kiểm lượt và không bao giờ vào danh sách hay đĩa. | Vừa | Thêm `drain_event_backlog(ctx)`, rút hết hàng đợi không theo ngân sách. Gọi trước chuyển tài khoản và thêm tài khoản (menu hồ sơ, Cài đặt) và trước khi xác nhận đăng xuất. Khe hở "sự kiện tới ngay sau khi rút" vẫn có như trước Đợt 3; F-T7-3 (`SwitchHold`, nhóm A) xử lý loại này. |
| 3 | Sự kiện trong ô hoãn phải là sự kiện thô, phải đi lại qua `accept_login_attempt_event`. | Thấp | Ô hoãn chỉ nhận sự kiện thô: sự kiện hoãn theo ngân sách, và sự kiện bị từ chối khi gộp. `fold_live_batch` chỉ nhận `LiveThreadsUpdated` thô, sự kiện bọc `ForLoginAttempt` bị trả lại. Test `login_lock_regressions` (không có `self.` giữa lấy và lọc) vẫn xanh nguyên trạng. |
| 4 | Khi đặt lại mốc tuổi sự kiện phải giữ mốc **cũ hơn**. | Thấp | `keep_oldest_event` dùng `fetch_update` lấy giá trị nhỏ nhất khác 0. |
| 5 | Vé nạp không duy nhất: một lượt treo và lượt cấp lại cùng thế hệ thì dùng thay nhau được. | Thấp | Chấp nhận: hai lượt cùng thế hệ đọc cùng một trạng thái, không có `invalidate` xen giữa. Tài liệu mô-đun nói rõ "vé của thế hệ mới nhất". |
| 6 | Chưa gọi `invalidate()` ở mọi chỗ đổi danh sách tài khoản. | Thấp | Gọi `invalidate()` trong `refresh_saved_credentials_cache` và `refresh_account_menu_accounts`. Hai hàm này đã được gọi sau cả hai chỗ xoá (cả `Ok` lẫn `Err`), sau `LocalDataWiped` và khi đăng xuất. Thêm `invalidate()` ở `LoginSuccess` và `AccountSwitched`. Ý "`has_any_saved_credentials` chạy mỗi khung" là sai: dòng `modals.rs:6898` chỉ chạy khi bấm "Khoá ngay" (biểu thức `&&` dừng sớm). |

Các điểm subagent xác nhận đúng:
- chỉ gộp sự kiện liền kề;
- thứ tự sự kiện được giữ;
- kiểm lượt một lần trên lô gộp;
- cùng ID xuất hiện hai lần vẫn trộn tuần tự;
- `history_window_edge` không bị ảnh hưởng;
- không đoạn mã nào sau `check_events` giả định hàng đợi đã rỗng.
