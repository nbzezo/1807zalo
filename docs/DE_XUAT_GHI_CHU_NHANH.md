# Đề xuất nâng cấp Ghi chú — học từ "Ghi chú nhanh" của CRM

> Viết khi giao diện còn dùng egui: các đường dẫn `src/gui*` bên dưới là của giao diện cũ, đã gỡ ngày 27/12/2026. Mã tương ứng nay ở `src/gpui_ui/`, xem [Kiến trúc hệ thống](KIEN_TRUC_HE_THONG.md).

Nguồn tham khảo: `nbzezo/crm_project`, thư mục `client/src/components/quickNotes/`
(`QuickNotesBoard.tsx`, `QuickNoteCard.tsx`, `QuickNoteWindows.tsx`, `palette.ts`,
`useMasonrySpan.ts`) và `client/src/components/layout/QuickCreateFab.tsx`.

So sánh với Ghi chú hiện tại của 1807zalo: `src/gui/personal_notes.rs`, `src/personal_notes.rs`,
`src/note_draft.rs`, `docs/design/cua-so-noi-chi-tiet.md`.

## 1. Tóm tắt UI/UX của Ghi chú nhanh bên CRM

| Nhóm | Cách CRM làm |
| :--- | :--- |
| Lối vào | Mở như Microsoft Sticky Notes: bảng nổi **đè lên màn hình đang dùng**, không chuyển trang. Mở từ thanh trên, nút nổi (FAB), menu "Thêm", kết quả tìm kiếm, popup nhắc hạn, và phím **Ctrl+Shift+N** ở mọi màn hình. |
| Thanh đầu bảng | Một hàng: tiêu đề · ô tìm (bo tròn, trễ 250 ms) · Tất cả / Lưu trữ / Thùng rác · nút **Lọc** có số bộ lọc đang bật · Lưới / Danh sách (chỉ biểu tượng, có nhãn trợ năng) · nút **+** tròn · Đóng. |
| Bộ lọc phụ | Popover: Đã ghim, Có nhắc, Có tệp, Có checklist, Đã gắn CRM, rồi các tag dạng chip. Nút Lọc đổi màu và hiện số khi có bộ lọc. |
| Thẻ | Nền "giấy ghi chú" màu pastel; tiêu đề (hoặc "Ghi chú không tiêu đề"), xem trước tới 12 dòng; dòng meta: giờ sửa, chuông nhắc, liên kết, số tệp, `#tag`. |
| Thao tác nhanh trên thẻ | Rê chuột (và tiêu điểm bàn phím) hiện cụm nút góc phải: **Đổi màu · Lưu trữ · Ghim · Xóa**. Xóa không hỏi mà hiện toast **"Đã xóa ghi chú · Hoàn tác"**. Trong Thùng rác: Khôi phục · Xóa vĩnh viễn (có xác nhận); thẻ chỉ xem, không mở sửa. |
| Sắp xếp | Kéo thả sắp tay trong cùng nhóm Đã ghim / Ghi chú khác; có cảm biến bàn phím và câu đọc cho trình đọc màn hình ("ghi chú thứ 3"). Cập nhật lạc quan rồi lưu `before/after`. |
| Lưới | Masonry thật: mỗi thẻ chỉ chiếm đúng chiều cao, **không** dùng `dense` để thứ tự nhìn thấy đúng thứ tự thật. |
| Bảng màu | 12 màu pastel (Vàng, Xanh chanh, Xanh lá, Xanh ngọc, Xanh dương, Chàm, Tím, Hồng, Đỏ, Cam, Nâu, Xám), mỗi màu có cặp nền/chữ riêng cho sáng và tối. Ghi chú chưa chọn màu tự nhận màu theo `id % 12` (ổn định), có nút "Dùng lại màu tự động". |
| Soạn | Nhiều cửa sổ ghi chú mở cùng lúc, mỗi cửa sổ kéo/đổi cỡ, **nhớ vị trí và cỡ theo từng ghi chú**, ghim nổi trên cùng, thu nhỏ thành **chồng bong bóng tròn** góc dưới phải (bấm mở lại, chuột phải đóng). Tự lưu sau 800 ms, lưu ngay khi đóng, tự hủy ghi chú rỗng khi đóng. |
| Tag | Thêm tag ngay trong menu "…" bằng ô "+ Thêm tag" và Enter; gỡ bằng nút × trên chip. |
| Chuyển đổi | "Chuyển thành trang tài liệu/CRM Note": lưu ngay phần đang gõ (bỏ qua trễ) rồi mới chuyển. |

## 2. Những gì 1807zalo đã có (không cần làm lại)

Bảng Tất cả / Lưu trữ / Thùng rác, lưới ↔ danh sách, Đã ghim trước Ghi chú khác, ô "Ghi nhanh một ý…"
có checklist và ảnh, Ctrl+N trên bảng, cửa sổ nổi chi tiết có ghim cột phải / thu nhỏ / phóng to,
tự lưu khi ngừng gõ và khi đóng, không tạo ghi chú khi đóng ghi chú mới rỗng (C8), nhãn dùng chung,
nhắc lịch, ảnh/tệp/tệp hội thoại, nguồn tin nhắn, chuyển thành công việc, toast có nút Hoàn tác
(đang dùng cho Task).

## 3. Khoảng trống và đề xuất áp dụng

Xếp theo giá trị / công sức. Mọi chuỗi giao diện tiếng Việt, comment và log tiếng Anh; màu mới đặt
trong `tokens.rs`/`theme.rs` (R14), cỡ chữ qua `TextRole` (R13); test mới đặt dưới `tests/` với SQLite
`:memory:`.

### Đợt 1 — thao tác nhanh, ít rủi ro

**N1. Cụm thao tác nhanh trên thẻ ở tab Tất cả.** Hiện chỉ tab Lưu trữ/Thùng rác có nút trên thẻ; tab
Tất cả phải mở cửa sổ mới ghim/lưu trữ/xóa được.
- Khi rê chuột hoặc thẻ có tiêu điểm bàn phím, hiện ở góc trên phải: **Màu · Ghim · Lưu trữ · Xóa**
  (`icon_button` có tên truy cập và chú thích). Biểu tượng ghim vẫn hiện thường trực khi thẻ đã ghim.
- Chừa chỗ cho cụm nút **chỉ ở dòng đầu** của tiêu đề (CRM dùng ô "trôi"), không thụt cả thẻ — thẻ
  hẹp nhất 240 px.
- Mở rộng `CardAction` thêm `Pin`, `Archive`, `Trash`, `Color(NoteColor)`; tái dùng đường cập nhật
  `card_action` sẵn có (giữ chặn "ghi chú đang mở trong ngăn soạn").
- Phím tắt khi thẻ có tiêu điểm: Enter mở, `P` ghim, `E` lưu trữ, Delete xóa (gợi ý trong chú thích).

**N2. Xóa có Hoàn tác thay vì hỏi.** Chuyển vào thùng rác là đảo được, nên không hỏi mà hiện toast
"Đã chuyển ghi chú vào thùng rác · Hoàn tác" qua `show_toast_with_undo` (thêm
`UndoAction::TrashNote { account, id, revision }`). Lưu trữ cũng có Hoàn tác. Chỉ **Xóa vĩnh viễn**
mới hỏi xác nhận như hiện tại. Lưu ý: chuyển vào thùng rác hủy lịch nhắc — Hoàn tác phải khôi phục lịch.

**N3. Popover Lọc có đếm.** Thêm nút **Lọc** cạnh ô tìm, popover gồm: Đã ghim, Có nhắc, Có tệp,
Có checklist, Từ tin nhắn; phần Nhãn chuyển vào đây nếu hàng chip nhãn quá dài (giữ hàng chip khi ≤ 6
nhãn). Nút đổi sang màu chính và hiện số bộ lọc đang bật. Lọc chạy trong RAM trên danh sách đã nạp.

**N4. Dòng meta giờ sửa trên thẻ.** Thêm "Sửa 14:20" / "Sửa 12/12" (`TextRole::Caption`) cùng hàng
chuông, kẹp tệp, nhãn — giúp nhận ra ghi chú vừa đụng tới khi sắp tay (N6).

**N5. Ghi chú nhanh từ mọi màn hình.** Ctrl+N hiện chỉ chạy trên bảng Ghi chú. Thêm
**Ctrl+Shift+N** toàn cục: mở cửa sổ nổi "Ghi chú mới" ngay trên màn đang đứng (Tin nhắn, Task…),
không chuyển trang; đóng thì quay lại đúng chỗ cũ. Thêm mục này vào menu "Tạo mới" của thanh điều
hướng và vào bảng phím tắt. Không chiếm phím khi ô soạn tin nhắn đang giữ tiêu điểm và có phím trùng.

### Đợt 2 — bố cục và màu

**N6. Sắp xếp tay bằng kéo thả + bàn phím.**
- Thêm cột `sort_key REAL` vào `personal_notes` (migration, mặc định theo `updated_at_ms` để giữ thứ
  tự cũ); `list()` đổi thành `ORDER BY pinned DESC, sort_key DESC, id DESC`.
- Kéo chỉ trong cùng nhóm Đã ghim / Ghi chú khác; thả khác nhóm thì bỏ qua. Lưu bằng khoảng giữa hai
  thẻ kề (`(before + after) / 2`), chuẩn hóa lại khi khoảng quá nhỏ.
- Thay thế bàn phím bắt buộc theo quy tắc NOTES_PLAN: **Alt+↑/↓** (danh sách) và **Alt+←/→** (lưới)
  khi thẻ có tiêu điểm; toast ngắn "Đã chuyển lên vị trí 3".
- Ngưỡng kéo 6 px để không cướp cú bấm mở thẻ.
- Quyết định cần chốt: sửa nội dung có đẩy thẻ lên đầu không. Đề xuất: **không** (giống CRM) khi người
  dùng đã từng sắp tay; thêm lựa chọn sắp xếp "Mới sửa trước / Thứ tự tự sắp" ở menu hiển thị.

**N7. Bảng màu pastel 12 màu, có cặp sáng/tối.**
- Mở rộng `NoteColor` (serde giữ tên cũ `Red/Orange/Yellow/Green/Blue/Purple` để dữ liệu cũ không cần
  migrate) thêm Lime, Teal, Indigo, Pink, Brown, Gray. Có thể dùng thẳng giá trị hex trong `palette.ts`
  của CRM, đặt trong `tokens.rs` dưới dạng cặp `{bg, text}` cho mỗi theme — thay `note_accent` đang
  mượn màu nhãn (`DEFAULT_LABELS`).
- Kiểm tra tương phản chữ ≥ 4,5:1 trên từng nền ở cả hai theme bằng test tại `tests/`.
- Giữ "Mặc định" là nền trung tính (không bật màu tự động theo id như CRM — trên nền Zalo nhiều màu
  sẽ rối); ghi rõ màu không phải tín hiệu duy nhất.

**N8. Thêm nhãn ngay trong popover Nhãn.** Ô "+ Thêm nhãn" cuối danh sách, Enter tạo nhãn mới trong
danh mục dùng chung (mục 8) và gắn luôn; trùng tên thì chọn nhãn có sẵn.

### Đợt 3 — "Sticky Notes" trên máy tính

**N9. Nhiều ghi chú mở cùng lúc + nhớ vị trí từng cửa sổ.** Hiện mỗi tài khoản chỉ có một bản nháp
(`drafts: HashMap<account, Draft>`), mở ghi chú khác thì thay cửa sổ.
- Cho tối đa 4 cửa sổ ghi chú, mỗi cửa sổ một `NoteDraft` và hàng đợi tự lưu riêng; cửa sổ được bấm
  lên trên cùng.
- Lưu vị trí/cỡ/ghim theo `note_id` vào cài đặt của tài khoản (không lưu nội dung), mở lại đúng chỗ;
  kẹp vào vùng làm việc khi đổi màn hình.
- Thu nhỏ thành **chồng bong bóng tròn màu theo ghi chú** ở góc dưới phải (xếp chồng, rê chuột thì
  xòe ra), thay cho thanh nhỏ một mục hiện nay; nhãn truy cập "Khôi phục {tiêu đề}", có nút đóng hiện
  bằng bàn phím (không chỉ chuột phải).

**N10. Bật ra thành ghi chú dán màn hình (tùy chọn).** Nút "Bật ra cửa sổ riêng" tạo một viewport egui
thật (`show_viewport_immediate`, như popup nhắc lịch đã làm), có tùy chọn **Luôn ở trên cùng** — dùng
được khi thu nhỏ Zalo, đúng tinh thần Sticky Notes của Windows. Chỉ bật trên Windows/Linux đã kiểm thử;
tôn trọng "ẩn nội dung khi khóa" (nội dung che đi khi ứng dụng khóa).

## 4. Không nên chép

- Tự gán màu theo `id % 12` cho mọi ghi chú (lý do ở N7).
- Tìm kiếm trễ 250 ms: lọc ở 1807zalo chạy trong RAM, phản hồi ngay là tốt hơn.
- "Chuyển thành CRM Note/trang tài liệu": đã có tương đương là "Tạo công việc từ ghi chú"; nếu cần,
  thêm "Gửi vào hội thoại" sau, áp dụng cùng nguyên tắc **lưu ngay phần đang gõ trước khi chuyển**.
- Bảng phủ mờ toàn màn hình của CRM: 1807zalo dùng vùng nội dung chính, giữ nguyên.

## 5. Nghiệm thu đề xuất

- N1/N2: thao tác trên thẻ không mở cửa sổ; Tab tới được từng nút; Xóa → Hoàn tác khôi phục cả nhãn,
  tệp và lịch nhắc; thẻ đang mở trong cửa sổ thì báo như hiện tại.
- N3: số trên nút Lọc khớp số bộ lọc; đổi tài khoản thì xóa bộ lọc.
- N5: Ctrl+Shift+N trong Tin nhắn mở ghi chú mới mà không đổi màn; đóng rỗng không tạo ghi chú.
- N6: kéo và Alt+mũi tên cho cùng kết quả, giữ sau khởi động lại; không kéo được giữa hai nhóm;
  test thứ tự `sort_key` và chuẩn hóa dưới `tests/`.
- N7: dữ liệu màu cũ đọc đúng; test tương phản cho 12 màu × 2 theme.
- N9: 4 cửa sổ tự lưu độc lập; đóng ứng dụng khi còn bản nháp lỗi vẫn giữ theo đúng tài khoản; vị trí
  nhớ đúng sau khởi động lại.
- Chạy `python -B scripts/check_invariants.py`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test --locked`; kiểm tra sáng/tối và khi thu hẹp cửa sổ.

## 6. Trạng thái triển khai

| Mục | Trạng thái | Ghi chú |
| :--- | :--- | :--- |
| N1 | Xong | Hàng dưới thẻ luôn giữ chỗ (kiểu Keep) nên rê chuột không làm bảng nhảy; bên trái là giờ sửa, bên phải Màu · Ghim · Lưu trữ · Xóa. Phím P / E / Delete khi thẻ có tiêu điểm. |
| N2 | Xong | Lưu trữ và chuyển vào thùng rác từ thẻ có "Hoàn tác"; hoàn tác trả lại nguyên ghi chú, kể cả lịch nhắc, nếu ghi chú chưa bị đổi tiếp. |
| N3 | Xong | Nút "Lọc · n" cạnh ô tìm. |
| N4 | Xong | "Sửa 14:20" / "Sửa 12/12" / "Sửa 12/12/2025". |
| N5 | Xong | Ctrl+Shift+N ở mọi màn hình; có trong bảng phím tắt Ctrl+/. |
| N6 | Xong | Kéo thả hoặc Alt+mũi tên khi không có tìm kiếm/bộ lọc; cột `sort_key` không đổi `revision` nên bản nháp đang mở không bị xung đột. Ghi chú mới vẫn lên đầu. |
| N7 | Xong | 12 màu giấy trong `tokens.rs`, test tương phản ≥ 4,5:1 cho cả hai theme. |
| N8 | Xong | Ô "+ Thêm nhãn" trong popover Nhãn của cửa sổ ghi chú. |
| N9 | Làm theo cách khác | Cửa sổ soạn trong ứng dụng vẫn một ghi chú một lúc (đổi kiến trúc bản nháp quá rủi ro). Nhu cầu "nhiều ghi chú trên màn hình, nhớ vị trí" được đáp ứng bằng N10: tối đa 8 ghi chú dán màn hình, mỗi cái nhớ vị trí, cỡ và chế độ luôn ở trên theo tài khoản, mở lại sau khi khởi động. Thu nhỏ dùng nút của hệ điều hành thay cho chồng bong bóng. |
| N10 | Xong | Menu ⋮ của ghi chú → "Dán lên màn hình". Sửa nội dung và đánh dấu checklist ngay trên cửa sổ; chỉ đọc khi cùng ghi chú đang mở trong ứng dụng; ẩn khi khóa ứng dụng hoặc đổi tài khoản; tự gỡ khi ghi chú vào thùng rác. |

Kiểm thử tự động: `tests/note_board_quick_notes.rs`. Chưa kiểm tra bằng mắt trên máy thật (môi trường build không có màn hình và tài khoản Zalo): cần thử sáng/tối, thu hẹp cửa sổ, kéo thả, và cửa sổ dán màn hình trên Windows.
