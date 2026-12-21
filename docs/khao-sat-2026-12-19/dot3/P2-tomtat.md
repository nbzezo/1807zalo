Việc: P2 – Ghi theo tin thay đổi (D1, bước 2)
Nhánh: perf/dot3-p2 (tách từ: main e0b5e29, đã có P1 qua PR #7 và P3 qua PR #8)

Tệp đã đổi:
- `src/persist_queue.rs`
  - `PersistLedger` (sổ dấu vân tay theo tin, gắn `(uin, epoch)`), `LedgerUpdate`, `plan` / `plan_now` / `commit` / `reset` / `forget_thread`.
  - `RetryQueue` giữ lô ghi lỗi (theo lượt tài khoản và thế hệ xoá dữ liệu, tối đa `RETRY_LIMIT` = 3 lần).
  - `PersistBatch::absorb` gộp theo từng tin.
  - `write_from`: lỗi SQLite thì để lại lô cho lần sau. `write` giữ nguyên chữ ký.
  - Hằng `RECONCILE_EVERY_BATCHES` = 200, `RECONCILE_EVERY` = 10 phút.
- `src/store.rs`: `is_persisted_message`, dùng chung cho `persist_threads_inner` và sổ (không đổi hành vi).
- `src/gui.rs`
  - `persist_threads_async` và `persist_changed_threads` cùng đi qua `persist_planned`. Sổ chỉ ghi nhận khi `submit_persist_batch` thành công.
  - Bỏ `persist_baseline`, `persist_changed_since_full`, `FULL_PERSIST_EVERY`.
  - `send_clear_job` gọi `forget_thread`; `reset_account_scoped_state` gọi `reset()`.
- `src/gui/worker.rs`: luồng `persist-threads` dùng `RetryQueue` cùng `history_wipe_gen`. `Clear`/`Delete` bỏ hội thoại đó khỏi lô đang giữ.
- `src/gui/workspace.rs`: xoá hội thoại gọi `forget_thread`.
- Tài liệu: `P2-kiem-ke.md`, `P2-thiet-ke.md`, `P2-so-do.md`, `P2-red.txt`, `P2-truoc.txt`, `P2-sau.txt`, `P2-test.txt`, `P2-clippy.txt`, `P2-invariants.txt`, `P2-dot-bien.txt`, `P2-tomtat.md`.

Kiểm thử đã thêm:
- `tests/persist_dirty_messages.rs` (19 ca):
  - lô đầu mỗi lượt đối soát; tin không đổi không gửi xuống;
  - tin sửa, thu hồi, biến mất, đổi người gửi, cảm xúc, gắn sao, tin mới vẫn ghi;
  - đổi tên hội thoại thì gửi lại cả hội thoại; lô không vào được hàng đợi thì tin vẫn bẩn; tin gửi được xác nhận cùng mã vẫn ghi;
  - gộp lô giữ mọi tin bẩn; bản sau thắng; lô đủ ghi sau các hội thoại chỉ có ở lô trước;
  - lô lỗi giữ tập bẩn và tickets đúng; lô giữ lại không sang lượt tài khoản khác; bị bỏ sau khi xoá dữ liệu trên máy; bị bỏ sau 3 lần lỗi liên tiếp;
  - xoá lịch sử hay xoá hội thoại làm sổ và lô giữ lại quên hội thoại;
  - đối soát mỗi 200 lô và sau 10 phút, và lần đối soát chữa được dòng bị mất;
  - các bản sao cùng khoá được gửi cùng nhau;
  - đổi bất kỳ trường nào được serde ghi ra (42 trường, cộng 9 trường lồng nhau đổi giữa hai giá trị có mặt) đều làm tin bẩn;
  - mã nguồn GUI và worker nối sổ và hàng giữ lô đúng thứ tự.
- `tests/persist_retry_writer.rs` (1 ca, tempdir vì `write_from` mở DB theo đường dẫn): lô lỗi được giữ và ghi cùng lô kế; lô của lượt cũ bị bỏ, không ghi vào tài khoản mới.
- `tests/persist_dirty_baseline.rs` (bài đo, `#[ignore]`): cách cũ và cách mới trong cùng một lần chạy.
- `tests/thread_persist_batches.rs`: sửa 2 khẳng định theo ngữ nghĩa gộp mới (xem "Khác với kế hoạch").

Kết quả:
  check_invariants.py: đạt, 0 vi phạm (P2-invariants.txt). Có lúc vượt R7 (thêm `Instant::now()` trong GUI) và R6 (chú thích `//`): đã chuyển giờ vào `persist_queue::plan_now` và đổi chú thích thành doc comment.
  cargo test --locked --no-fail-fast: 1712 đạt / 0 lỗi / 11 bỏ qua (P2-test.txt). Mốc sau P3: 1692 đạt / 10 bỏ qua (P3-tomtat). Thêm 20 ca và 1 bài đo bỏ qua.
  cargo clippy --all-targets -- -D warnings: 0 cảnh báo (mốc ban đầu: 0) (P2-clippy.txt).

Đỏ trước (P2-red.txt):
- 11/14 ca đầu đỏ trên API khung giữ hành vi cũ.
- 3 ca xanh ngay vì hành vi cũ (gửi cả hội thoại) vốn thoả chúng: tin chưa đẩy lên hàng đợi vẫn bẩn, đổi tên gửi lại cả hội thoại, tin được xác nhận vẫn ghi.
- Các ca thêm sau phản biện và `persist_retry_writer` được viết sau cài đặt. Kiểm thử đột biến xác nhận chúng bắt đúng lỗi.

Số đo (P2-so-do.md, release, 3 lần):
- Tin mới ở hội thoại bận, phía luồng ghi:
  - 500 tin: 2,0 ms → 0,19 ms;
  - 2.000 tin: 7,4 ms → 0,22 ms;
  - số tin gửi xuống: 515 hoặc 2.015 → 1.
- Thao tác cả danh sách, phía luồng ghi: 43–50 ms → 27 ms (200 hội thoại); 430–445 ms → 278–294 ms (2.000 hội thoại).
- Phía giao diện:
  - cả danh sách rẻ hơn 10–25%;
  - tin mới ngang hoặc đắt hơn 0,03–0,15 ms (băm thay cho sao chép).
- Bản đầu (băm toàn bộ JSON serde) làm giao diện chậm gấp đôi, đã tối ưu (xem lịch sử trong P2-so-do).

Kiểm thử đột biến (26 đột biến trên các điểm đánh dấu bẩn chính; P2-dot-bien.txt):
- Bị bắt: không phát hiện thay đổi, bỏ tin mới nhất, bỏ ngữ cảnh hội thoại, ghi sổ trước khi nộp, gộp thay vì hợp, bỏ hay đảo hội thoại khi gộp lô đủ, `keep` rỗng, giữ tickets, bỏ kiểm tài khoản hay thế hệ, bỏ giới hạn thử lại, `forget_thread` rỗng (cả hai phía), bỏ từng điều kiện đối soát, `write_from` bỏ lô lỗi, không gộp bản sao trùng khoá, bỏ từng loại trường trong dấu vân tay, không đặt lại bộ đếm khi ghi thành công.
- Sống sót: M20 (ghi sổ cả tin chưa xác nhận). Đây là đột biến tương đương: `delivery` và `id` nằm trong dấu vân tay, nên tin được xác nhận vẫn bẩn. Bộ lọc chỉ để sổ gọn.
- Lần chạy đầu, M23–M25 (bỏ nội dung `unread_policy`, `reaction_summaries`, `oa_card`) sống sót vì ca phủ trường chỉ đổi từ "trống" sang "có". Đã thêm ca đổi giữa hai giá trị có mặt.

Phản biện độc lập (subagent, chỉ đưa mã và yêu cầu):
- Lỗi 1: lô giữ lại sống qua "Xoá dữ liệu trên máy" (không đổi `epoch`), sẽ ghi tin đã xoá vào DB mới. Đã sửa: gắn thế hệ `history_wipe_gen`. Có test và đột biến M11.
- Lỗi 2: gộp với lô đủ ghi các hội thoại chỉ có ở lô trước **sau** lô sau. Khi hai mã cùng ghi vào một hội thoại (`g123`/`123`), bản cũ sẽ thắng. Đã sửa thứ tự. Có test và M7.
- Rủi ro 3: lô không bao giờ ghi được sẽ chặn mọi lô sau. Đã thêm `RETRY_LIMIT` = 3. Có test, M12 và M26.
- Rủi ro 6: bản sao trùng khoá trong một hội thoại thì bản cũ thắng. Đã sửa: gửi mọi bản sao theo thứ tự. Có test và M19.
- Rủi ro 7: luồng giao diện chậm hơn. Đã đo và tối ưu dấu vân tay; bài đo nay so cách cũ và cách mới trong cùng lần chạy.
- Rủi ro 4 và 5 ghi thành giới hạn đã biết (P2-thiet-ke mục 5):
  - `wait_settled` không chờ lô giữ lại;
  - bản tóm tắt danh sách có thể tạm dựa vào tin đã rời RAM khi hai lô bị gộp.
- Góp ý test: thứ tự `drain` trong ca gộp đã đổi sang FIFO thật. Thêm `persist_retry_writer` chạy `write_from` thật.

Bảng kiểm kê: P2-kiem-ke.md.
- Có 25 chỗ gọi ghi cả danh sách và 13 chỗ ghi theo hội thoại.
- Có khoảng 70 chỗ sửa tin trong RAM trên 15 mô-đun. Vì quá nhiều chỗ để đánh dấu tay, P2 chọn dấu vân tay nội dung.
- Có 6 lối ghi DB không qua hàng đợi, và 7 điểm phải quên sổ hoặc lô giữ lại.

Khác với kế hoạch:
- Tập ID bẩn không được đánh dấu ở chỗ sửa. Nó được tính bằng so dấu vân tay với lần gửi trước (lý do ở P2-thiet-ke mục 1). Tập này nằm trong `PersistBatch` dưới dạng `threads[i].messages`: chỉ tin bẩn, cộng tin mới nhất của hội thoại, vì bản tóm tắt danh sách và `last_ts` đọc tin đó.
- `PersistBatch::absorb` đổi ngữ nghĩa: gộp theo từng tin thay vì thay cả hội thoại hay cả danh sách. Hai khẳng định cũ trong `tests/thread_persist_batches.rs` được sửa theo.
- Đối soát định kỳ: 200 lô (con số cũ) **hoặc** 10 phút, và luôn ở lô đầu mỗi lượt tài khoản.
- Không đổi schema, `user_version` vẫn là 10.

Thay đổi hành vi người dùng thấy được: không có. Chỉ có lô ghi nhẹ hơn.
- Một thay đổi ngầm: trước đây mỗi lô đủ ghi đè lại mọi tin trong RAM, nên vô tình chữa các dòng mà lối ghi khác đã đổi hay xoá.
- Nay việc đó chỉ còn ở lần đối soát. Tin đã xoá trong DB mà RAM còn giữ không bị hồi sinh ngay nữa.

Chưa kiểm được:
- Số đo trên máy người dùng với DB tệp lớn.
- Chạy giao diện thật (cần cửa sổ và phiên đăng nhập).
- Lô giữ lại khi thoát ứng dụng vẫn mất như trước P2, vì `on_exit` không gửi lô cuối.

Gợi ý tiếp: `upsert_thread_on_conn` chưa dùng `prepare_cached`. Đây là phần lớn chi phí còn lại của lô cả danh sách (khoảng 135 µs mỗi hội thoại).

Chờ duyệt để commit: có
