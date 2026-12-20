# E5 — Hàng đợi gửi theo hội thoại và hộp thư đi bền (A3) (nhánh feat/thread-send-queue)

**Vấn đề.**
- Mỗi lần gửi chữ chạy trong một tác vụ riêng. Hai tin gõ nhanh trong cùng hội thoại có thể tới máy chủ theo thứ tự ngược lại, nhất là khi tin đầu có liên kết và phải chờ lấy bản xem trước.
- Nếu ứng dụng tắt giữa lúc đang gửi, không còn dấu vết nào của tin đó.

**Thiết kế.**
- `send_queue.rs`, kiểu `SendLanes`:
  - Mỗi làn là một khóa (tài khoản, epoch, hội thoại) với kênh FIFO và một tác vụ chạy lần lượt.
  - Thứ tự `submit` chính là thứ tự chạy. Các làn khác nhau chạy song song.
  - Một job panic thì làn vẫn chạy tiếp. Làn rảnh 60 giây thì tự kết thúc; việc xóa làn và gửi job vào làn cùng giữ một khóa nên không có kẽ hở.
- Lệnh `SendMessage` của worker không `tokio::spawn` nữa mà nộp vào làn.
- Xem trước liên kết lúc soạn:
  - Kết quả `ParseLinkPreview` được giữ trong bộ đệm theo (tài khoản, URL), tối đa 64 mục.
  - Khi gửi, dùng bản trong bộ đệm. Chưa có thì chờ tối đa 3 giây rồi dùng bản tối giản, nên một trang chậm không giữ cả làn.
- Hộp thư đi (`outbox.rs`, nằm trong DB của tài khoản):
  - Bảng `outbox` có phiên bản riêng (`outbox_meta`, hiện là v1). Gặp phiên bản mới hơn thì từ chối.
  - Ghi một dòng trước khi gửi; xóa dòng khi đã biết kết quả (cả thành công lẫn thất bại, vì thất bại đã được trả về giao diện).
  - Khi đăng nhập hoặc chuyển tài khoản, `ReconcileOutbox` đối soát các dòng còn sót:
    - Tin đã có trong `messages` với cùng `cli_msg_id` thì bỏ dòng.
    - Phần còn lại báo về giao diện qua `SendFailed` với trạng thái `DeliveryUnknown`. Nội dung được đưa lại vào ô soạn để người dùng tự xem rồi gửi lại.
    - **Không bao giờ tự gửi lại**, vì có thể tạo bản thứ hai ở phía người nhận.

**Kiểm thử** (`tests/send_queue_regressions.rs`):
- FIFO trong một làn ngay cả khi job đầu chậm.
- Các làn khác không phải chờ.
- Job panic không làm đứng làn; làn rảnh tự kết thúc.
- Phiên bản bảng outbox.
- Đối soát: tin đã lưu bị bỏ, tin còn lại báo đúng một lần.
- Bộ đệm xem trước tách theo tài khoản.
- Quét mã worker và giao diện.

**Phạm vi.** Hàng đợi hiện áp cho gửi chữ (gồm trả lời tự động sau khi gộp E6). Trích dẫn, nhãn dán và tệp vẫn đi đường riêng.

## Bản 2 sau phản biện

Sửa theo phản biện Codex (các mục S và #8):
- **Ghi trước khi xếp hàng (#2, #3).** Lệnh `SendMessage` bắt đầu ghi dòng outbox ngay trong nhánh worker, trước khi nộp job vào làn (`begin_outbox`, chạy trên luồng chặn nên không giữ vòng lặp worker). Job chờ việc ghi xong rồi mới gửi; ghi lỗi thì không gửi, báo `SendFailed` (Failed, lời nhắn tiếng Việt) và trả lại chữ.
- **Không xóa khi drop (#4).** Bỏ `OutboxEntry`/`Drop`. Kết quả đã biết mới chốt, có chờ: thành công thì xóa dòng; lỗi thì đổi trạng thái thành `failed` hoặc `unknown` và giữ đến khi giao diện nhận. Job bị hủy hay panic chỉ bỏ dấu "đang chạy", dòng vẫn `pending`.
- **Đối soát (#5, #6, #9).** Bảng outbox lên v2 (thêm cột `state`). `reconcile` chạy trong một giao dịch, dưới khóa của tập "đang gửi" toàn tiến trình, nên các lần đối soát chạy lần lượt và không bao giờ phán xét một tin đang chờ hay đang gửi (kể cả khi chuyển A → B → A). Chỉ coi là đã gửi khi `messages` có bản gửi đi (`is_outgoing = 1`) cùng `cli_msg_id` và cùng hội thoại (dạng gốc hoặc chuẩn hóa). Dòng chưa rõ được giữ lại và báo lại ở mỗi lần đối soát cho tới khi giao diện xác nhận. Trước khi báo, worker kiểm lại tài khoản; tài khoản đã đổi thì không báo, dòng vẫn nằm đó.
- **Giao diện xác nhận.** Khi nhận `SendFailed`, giao diện đánh dấu tin hoặc đưa chữ về; xong thì xếp việc xóa dòng (`ack_outbox`) vào hàng ghi của store, sau việc lưu nháp, nên chữ đã nằm trên đĩa trước khi dòng bị xóa. Dùng hàng ghi của store thay cho một `WorkerCmd` mới để giữ đúng thứ tự đó.
- **Không đè nháp (#6).** Nếu ô soạn hoặc nháp của hội thoại đã có chữ, giao diện không đưa chữ vào, không nối thêm, và không xác nhận: dòng được giữ và đưa lại ở lần đối soát sau. Chọn cách giữ lại vì nối vào nháp có thể làm người dùng gửi nhầm cả hai đoạn. Tin đã đưa lại trong phiên này được nhớ theo client id, nên lần báo trùng chỉ xác nhận, không đưa chữ lần hai.
- **Đối soát khi khởi động (#1).** Mở ứng dụng với phiên đã lưu cũng gửi `ReconcileOutbox`, trước `RefreshThreads`.
- **Kiểm lại ngay trước khi gửi (#7).** Lệnh giữ thế hệ poll lúc nhận. Ngay trước request (sau khi chờ ghi outbox và chờ xem trước liên kết), `session_for_send` kiểm lại thế hệ poll, tài khoản, epoch và cờ đang chuyển tài khoản, rồi lấy phiên mới nhất để gửi. Lỗi hết phiên dùng `expire_if_current_gen`, nên lỗi của thông tin đăng nhập cũ không đăng xuất thông tin mới của cùng tài khoản.
- **Liên kết không tự gửi lại khi chưa rõ (#8).** `send_link_message_with_client_id` chỉ gửi lại dạng chữ khi chắc chắn liên kết chưa tới: máy chủ từ chối, hoặc request chưa rời máy (`outgoing::link_fallback_allowed`, tức `failure_state` trả `Failed`). Hết thời gian, mất kết nối hay lỗi 5xx thì trả lỗi; lỗi này được `failure_state` xếp là `DeliveryUnknown`. Nội dung gửi đi không đổi.
- **Không ghi khi phiên bản đã đúng (#10).** `ensure_schema` chỉ đọc khi bảng đã ở v2; nâng cấp chạy trong một giao dịch.
- **Không lộ nội dung (#13).** `Unresolved` tự viết `Debug`, chỉ in độ dài của nội dung.
- **#15.** Trả chú thích của `parse_link_metadata` về đúng chỗ.
- Clippy: bỏ ép kiểu thừa `unix_now() as i64`.

**Kiểm thử thêm** (`tests/send_queue_regressions.rs`): mở store đã đúng phiên bản thì không ghi gì (`total_changes`); nâng cấp v1 → v2 giữ dòng; khớp sai thread hoặc tin nhận vào không được tính là đã gửi; dòng ở lại tới khi xác nhận; tin đang gửi không bị đối soát và không xác nhận được; job bị hủy hoặc panic để lại dòng `pending`; ghi lỗi không để lại dấu "đang gửi"; đối soát lỗi giữa chừng không xóa gì (trigger); `Debug` không in nội dung; điều kiện gửi lại dạng chữ của liên kết; quét mã cho thứ tự ghi → xếp hàng → kiểm lại → gửi, đối soát lúc khởi động và xác nhận ở giao diện. `tests/test_message_forward.rs` đổi ca từ chối liên kết thành HTTP 200 kèm `error_code` (từ chối rõ ràng); HTTP 500 nay không còn tự gửi lại.

**Chưa làm (để sau, mục H):** #11 phối hợp với cổng xóa dữ liệu; #12 bộ đệm xem trước sau khi đăng xuất.

## Bản 3 sau phản biện lần 2

- **Tin bị chặn trước khi vào hàng (#1).** Bộ lọc chung của worker (tài khoản không còn hoạt động hoặc đang chuyển tài khoản) giờ gán client id cho `SendMessage`, rồi ghi tin vào outbox của đúng tài khoản gốc ở trạng thái `failed` (`keep_dropped_send`, `outbox::record_failed`). Việc ghi xong mới báo lỗi về giao diện. Giao diện bỏ qua sự kiện cũng không mất chữ: lần đối soát sau của tài khoản đó sẽ đưa lại.
- **Chỉ xóa dòng khi chữ đã nằm trên đĩa (#2).** Ghi nháp và xóa dòng outbox là một giao dịch SQLite trên hàng ghi của store (`MessageStore::recover_outbox_draft` → `outbox::recover_to_draft`). Ghi nháp lỗi thì dòng vẫn còn. Kết quả về giao diện qua `OutboxDraftRecovered`; chỉ khi đã lưu xong, chữ mới hiện ở ô soạn hoặc bản nháp trong bộ nhớ. Tin còn echo (chỉ nằm trong RAM) thì không xác nhận, dòng được giữ. Dòng chỉ bị xóa khi tin đã được xác nhận, hoặc khi người dùng bấm gửi lại hay bỏ tin lỗi đó.
- **Không đè nháp đã lưu (#3).** Câu lệnh ghi nháp chỉ ghi khi nháp trong SQLite đang trống. Đã có nháp thì giữ nguyên cả nháp lẫn dòng outbox, và báo cho người dùng. Ô soạn hoặc nháp đang mở mà có chữ thì không gửi yêu cầu khôi phục.
- **Kiểm lại trước khi gửi bản chữ thay liên kết (#4).** `chat::send_link_message_guarded` hỏi worker (`session_for_send`: tài khoản, epoch, thế hệ poll, cờ chuyển tài khoản) ngay trước request gửi chữ. Không còn hợp lệ thì không gửi và trả về lỗi từ chối của liên kết. Nội dung gửi đi không đổi; `send_link_message_with_client_id` vẫn là hàm bọc cũ.
- **Kiểm thử (#5)** trên `:memory:`: khôi phục ghi nháp và xóa dòng cùng lúc; nháp đã có thì giữ nguyên cả hai; ghi nháp lỗi thì giữ dòng; xóa dòng lỗi thì không ghi nháp (cùng giao dịch); tin đang gửi không bị khôi phục; tin bị chặn sớm được giữ ở trạng thái `failed`; nhánh gửi chữ thay liên kết hỏi lại trước khi gửi (phiên không có máy chủ, URL không hợp lệ, không có mạng). Thêm các phép quét mã cho phần nối dây trong worker và giao diện.
- Còn lại (đã chấp nhận): nếu người dùng gõ vào ô soạn trong vài mili giây giữa lúc gửi yêu cầu khôi phục và lúc nhận kết quả, chữ khôi phục được nối thêm vào sau phần đã gõ.

## Bản 4 sau phản biện lần 3

- **Chuyển hội thoại lúc đang khôi phục không xóa được nháp (#1).** Chọn cách đơn giản: trong lúc một lần khôi phục vào hội thoại X còn chờ hàng ghi của store, việc lưu nháp khi rời X dùng `MessageStore::merge_draft` thay cho `set_draft`. Ô soạn trống thì không xóa gì; có chữ thì nối sau nháp đã lưu (`thread_draft::merge_text`), không thay thế. Hàng ghi chạy tuần tự nên lần lưu này luôn chạy sau bản nháp do khôi phục ghi. Khi có kết quả `Restored`, giao diện luôn lưu lại bản đã gộp, kể cả khi trùng với chữ khôi phục. Không giữ dòng outbox tới lúc giao diện nhận, vì cách đó phải thêm một bước xác nhận nữa và vẫn còn kẽ hở khi tắt ứng dụng.
- **Báo trễ không làm sống lại chữ đã bỏ (#2).** Xác nhận (bỏ hoặc gửi lại tin lỗi, tin đã được xác nhận) không xóa dòng ngay mà đổi thành dấu `acked`, xóa luôn nội dung. Dấu này giữ một ngày; `reconcile` bỏ qua và dọn dấu cũ. Trong giao dịch, `recover_to_draft` đọc dòng trước: gặp dấu `acked` thì trả `Missing`, không ghi nháp. Tin của đường gửi không dùng outbox (ví dụ trích dẫn) không có dòng nào, nên vẫn được khôi phục như trước.
- **Tách "đang chờ" và "đã khôi phục" (#3).** `outbox::RecoveryBook` (có kiểm thử riêng). Mọi phản hồi đều kết thúc trạng thái chờ, kể cả phản hồi thuộc tài khoản không còn hiển thị. Chỉ `Restored` mới được nhớ là đã khôi phục.
- **Nháp chỉ có trích dẫn cũng là nháp (#4).** Cả SQLite (`reply_ref` khác rỗng) lẫn phần kiểm tra ở giao diện (`draft_reply_map`, `replying_to`) đều coi đó là có nháp, nên giữ nguyên nháp và dòng.
- **Kiểm thử (#5)** trên `:memory:` và hàm thuần: báo trễ sau khi đã xác nhận; tin không được outbox theo dõi; nháp chỉ có trích dẫn; chuyển hội thoại trong lúc khôi phục (lưu ô soạn trống, rồi lưu chữ vừa gõ); `merge_text`; `RecoveryBook`.

## Bản 5 sau phản biện lần 4

- **Gửi tin khác lúc đang khôi phục không xóa nháp khôi phục.** Khi hội thoại đang chờ khôi phục, `send_with_echo` không xóa nháp vô điều kiện mà dùng `MessageStore::delete_draft_if_text`: chỉ xóa khi nháp đã lưu đúng là chữ vừa gửi. Nháp do khôi phục ghi vẫn còn khi người dùng gửi một tin khác.
- **Kết quả khôi phục hiện ở ô soạn đang mở cũng được lưu xuống đĩa.** `show_recovered_draft` lưu nội dung ô soạn (hoặc phần chữ đang tạm cất khi sửa tin), kèm trích dẫn đang chọn, bằng `persist_draft`. Như vậy chữ không chỉ nằm trong RAM.
- Kiểm thử: khôi phục → gửi chữ khác → xóa nháp sau khi gửi → giao diện nhận kết quả và lưu lại; nháp khôi phục vẫn còn. Gửi đúng chữ đó thì nháp bị xóa.
- Trả chú thích của `changes_message_data` về đúng chỗ.
