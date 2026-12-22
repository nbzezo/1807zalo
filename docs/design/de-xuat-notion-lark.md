# Đề xuất bố cục: Ghi chú kiểu Notion, Công việc kiểu Lark

Bản đề xuất ngày 21/12/2026, viết trên nền v0.13.3. Mockup trên canvas
"Đề xuất bố cục Ghi chú (kiểu Notion) và Công việc (kiểu Lark)" (năm bảng: Ghi chú · Phương án
lai, Ghi chú · Mở toàn trang, Ghi chú · Thành phần trình soạn, Công việc · Danh sách theo mục,
Công việc · Bảng và Dòng thời gian).

Đây là đề xuất, **chưa phải thiết kế đã duyệt**. Mỗi mục có mã (NB-…, CL-…) để chốt từng phần;
khi duyệt thì chuyển sang ô trạng thái như `cong-viec-ghi-chu.md`. Bốn câu hỏi lớn về hướng đi
đã chốt ngày 21/12/2026 (mục 4) và đã ghi vào các mục bên dưới.

Mọi chuỗi giao diện tiếng Việt, comment và log tiếng Anh; màu qua bảng màu / `tokens::fixed`
(R14), cỡ chữ qua `TextRole` (R13); đọc/ghi SQLite từ luồng giao diện đi qua `store_jobs` (R15);
test mới đặt dưới `tests/` với SQLite `:memory:`. Không thêm emoji trang trí (biểu tượng trang là
chữ cái + màu, không có bộ chọn emoji).

## 0. Vì sao đổi

| Hiện tại | Vấn đề | Hướng mới |
| :-- | :-- | :-- |
| Ghi chú kiểu Keep: thẻ trên bảng, mở cửa sổ nổi 600px; nội dung là **một ô chữ** `body` + **checklist riêng**. | Ghi chú dài (biên bản họp, quy trình, mẫu trả lời) không có tiêu đề, danh sách, khối thu gọn; không xếp được ghi chú theo chủ đề; checklist luôn nằm tách khỏi đoạn văn liên quan. | **Lai hai cách**: bảng thẻ Keep vẫn là màn chính để ghi và lướt; bấm thẻ mở trình soạn khối kiểu Notion trong cửa sổ nổi hiện có (hoặc toàn trang); ghi chú có trang con. |
| Công việc: một danh sách phẳng nhóm theo hạn; bảng theo trạng thái; lịch; chi tiết trong cửa sổ nổi 760px. | Không gom được việc theo dự án / khách hàng; không có việc con có hạn riêng; mở chi tiết che danh sách; không có lịch sử thay đổi. | Bố cục Lark: cột **Danh sách công việc**, **Mục** trong danh sách, bảng có cột, **việc con**, ngăn chi tiết bên phải có **Bình luận / Hoạt động**, thêm kiểu xem **Dòng thời gian**. |

Giữ nguyên những gì đã tốt: nhãn dùng chung, nhắc lịch, nguồn tin nhắn, tệp/ảnh/tệp hội thoại,
màu ghi chú, ghim lên màn hình, Lưu trữ / Thùng rác; Công việc / Lịch hẹn, trạng thái, ưu tiên,
lặp, thêm nhanh “mai 9h #nhãn !cao”, Ctrl+J, thao tác hàng loạt, phím ↑/↓.

## 1. Ghi chú — phương án lai Keep + Notion (đề xuất chọn)

Cần cả hai: cái nhanh, trực quan của Google Keep và cái chi tiết, đủ công cụ của Notion. Cách
hài hòa: **một ghi chú, ba cách xem**, chuyển qua lại không mất gì.

| Cách xem | Khi nào | Giống |
| :-- | :-- | :-- |
| **Thẻ** trên bảng | Ghi một ý, lướt tìm, tích việc, đổi màu, ghim | Keep |
| **Cửa sổ soạn** (cửa sổ nổi hiện có) | Bấm một thẻ; sửa đầy đủ bằng khối; ghim thành cột phải khi cần vừa sửa vừa nhìn bảng | Keep (mở thẻ thành cửa sổ) + trình soạn Notion |
| **Toàn trang** | Ghi chú dài, có trang con, cần mục lục | Notion |

Không có hai loại ghi chú: ghi chú bắt đầu là một thẻ ba dòng, thêm khối dần thành trang, thêm
trang con thì thành **sổ tay** — thẻ của nó vẫn nằm trên bảng.

### 1.1 Màn chính: bảng thẻ (mockup “Ghi chú · Phương án lai”)

- **NB-40** Màn mở đầu của Ghi chú là bảng thẻ như hiện tại (đã ghim trước, lưới cột tự co giãn,
  hàng chip nhãn, Lưới / Danh sách). Cột trái hẹp 220px kiểu Keep, thu gọn được (Ctrl+\\): Tất cả
  ghi chú, Có nhắc lịch, Từ tin nhắn, **Sổ tay** (ghi chú có trang con, bấm để lọc bảng theo sổ),
  Nhãn, Lưu trữ, Thùng rác.
- **NB-41** Ô **Ghi nhanh** mở rộng ngay trên bảng (như GC-05) nhưng đã hiểu khối: gõ `[]` thành
  việc cần làm, `-` thành danh sách, `/` mở menu khối rút gọn; thanh dưới có Nhắc, Nhãn, Màu, Ảnh,
  Việc cần làm, “Tự lưu”, **Mở trình soạn đầy đủ** (mở cửa sổ soạn, giữ nguyên chữ đang gõ) và
  Đóng.
- **NB-42** Thẻ là **bản xem trước của khối**: tiêu đề, tối đa 3 khối chữ đầu (tiêu đề phụ, đoạn
  văn, danh sách, khung nổi bật, ảnh), tối đa 4 việc cần làm kèm “+N mục”, rồi hàng chip (nhắc,
  “Từ tin nhắn · …”, nhãn, “2 trang con”, “412 từ”). Ghi chú dài vẫn gọn trên bảng.
- **NB-43** **Tích việc ngay trên thẻ** không cần mở ghi chú (như Keep); rê chuột / tiêu điểm bàn
  phím hiện hàng thao tác: Nhắc, Màu, Ghim (P), Lưu trữ (E), ⋯ (xem N1 trong
  `DE_XUAT_GHI_CHU_NHANH.md`).
- **NB-44** Thẻ đang mở trong cửa sổ soạn có viền màu nhấn để biết đang sửa thẻ nào.

### 1.2 Cửa sổ soạn (đã chốt: cửa sổ nổi như hiện tại)

- **NB-50** Bấm thẻ mở **cửa sổ nổi chi tiết** sẵn có (`controls::detail_pane`, 600px, giữa vùng
  nội dung, không làm tối nền, kéo và đổi cỡ được — đúng `cua-so-noi-chi-tiet.md`), nền theo màu
  ghi chú. Thứ thay đổi là **phần thân**: trình soạn khối thay cho một ô chữ + checklist riêng.
- **NB-51** Thanh tiêu đề: biểu tượng + tên ghi chú, **Toàn trang** (mới, mở mục 1.3–1.4), **Ghim
  thành cột phải** (cửa sổ ≥ 1100px; bảng co lại vẫn bấm được), Thu nhỏ (thành chip ở góc dưới
  phải), Phóng to, Đóng (Esc). Cửa sổ < 800px: thành tấm trượt từ dưới như hiện tại.
- **NB-52** Thân cửa sổ là trình soạn khối đầy đủ (mục 1.4–1.5): tiêu đề, hàng thuộc tính, khối,
  menu “/”, thanh định dạng, tay kéo khối. Sửa ở đây thì thẻ trên bảng cập nhật ngay.
- **NB-53** Thanh công cụ dưới giữ kiểu Keep: Nhắc, Nhãn, Việc cần làm, Màu, Ảnh, Tệp, Lưu trữ, ⋯,
  rồi **Đóng** bên phải; chân cửa sổ “Tạo … · Sửa lần cuối … · Tự lưu · Esc để đóng”.
- **NB-54** Nhớ trạng thái cửa sổ theo tài khoản như hiện nay (nổi hay ghim cột phải, vị trí, cỡ);
  ghi chú trước / sau bằng K / J khi tiêu điểm không nằm trong ô chữ.

### 1.3 Cây ghi chú (khi mở toàn trang)

Khi Mở toàn trang: thanh biểu tượng · **cây ghi chú 260px** · **trang soạn** (mockup “Ghi chú ·
Mở toàn trang”). Nút quay lại bảng ở đầu cột.

- **NB-01** Đầu cột: “Ghi chú”, nút thu gọn cột (Ctrl+\\), nút **+ Trang mới** (Ctrl+N).
- **NB-02** Ô “Tìm trong mọi trang” (Ctrl+P) tìm tiêu đề và nội dung mọi khối; kết quả nhảy tới
  đúng khối và tô sáng.
- **NB-03** Lối tắt: **Ghi nhanh** (ghi chú chưa xếp vào trang nào: tạo bằng Ctrl+Shift+N, “Thêm vào
  ghi chú” từ tin nhắn), **Gần đây**, **Có nhắc lịch** (kèm số).
- **NB-04** **Đã ghim** (thay chỗ nhóm “Đã ghim” trên bảng thẻ).
- **NB-05** **Trang của tôi**: cây trang con nhiều cấp, mũi tên mở/thu, kéo thả để đổi cha hoặc
  thứ tự; bàn phím: ↑/↓ di chuyển, →/← mở/thu, Alt+↑/↓ đổi thứ tự, Alt+Shift+→/← thụt vào / lùi ra.
- **NB-06** **Nhãn**: chip lọc như hiện tại; bấm một nhãn mở danh sách trang mang nhãn đó.
- **NB-07** Chân cột: **Về bảng thẻ** (màn chính, mục 1.1); **Lưu trữ**; **Thùng rác**.

### 1.4 Trang soạn

- **NB-10** Thanh đầu trang 48px: đường dẫn (Trang của tôi / cha / trang), “Đã lưu 14:32”, rồi
  Nhắc lịch · Gửi vào hội thoại · Ghim · Mở thành cửa sổ nổi · ⋯.
- **NB-11** Cột chữ rộng tối đa 760px, căn giữa, lề trái 72px chừa chỗ cho tay kéo khối.
- **NB-12** Biểu tượng trang là chữ cái đầu trên nền màu ghi chú (6 màu hiện có). “Đổi biểu tượng”
  chỉ đổi chữ/màu.
- **NB-13** Tiêu đề 34px không viền (`TextRole` mới cho tiêu đề trang).
- **NB-14** Hàng thuộc tính kiểu Notion (nhãn trái, giá trị phải): **Nhãn**, **Nhắc lịch**,
  **Tin gốc** (Mở), **Công việc** (“2 việc liên kết · 1 đã xong”); “+ Thêm thuộc tính” chỉ hiện các
  thuộc tính chưa đặt.
- **NB-15** **Mục lục** “Trên trang này” ở lề phải khi cửa sổ ≥ 1320px, lấy từ các khối tiêu đề;
  bấm để cuộn tới.
- **NB-16** Chân trang: “Tạo … · Sửa lần cuối … · N từ”.
- **NB-17** **Mở thành cửa sổ nổi** đưa ghi chú về cửa sổ soạn (mục 1.2). Hai nơi dùng chung
  một trình soạn khối nên chuyển qua lại giữ nguyên vị trí con trỏ và lịch sử hoàn tác. Thông báo
  nhắc và Ctrl+Shift+N từ màn khác luôn mở cửa sổ soạn.

### 1.5 Khối

| Khối | Gõ nhanh | Ghi chú |
| :-- | :-- | :-- |
| Văn bản | — | Enter tạo khối mới, Shift+Enter xuống dòng trong khối |
| Tiêu đề 1 / 2 / 3 | `#` `##` `###` | Vào mục lục |
| Danh sách dấu chấm | `-` `*` | Tab / Shift+Tab thụt vào, lùi ra |
| Danh sách số | `1.` | Tự đánh số lại |
| Việc cần làm | `[]` | Ctrl+Enter tích |
| Khối thu gọn | `>` | Có khối con |
| Trích dẫn | `"` | |
| Khung nổi bật | `!` | Nền nhạt, biểu tượng thông tin |
| Đường kẻ | `---` | |
| Trang con | `[[` | Tạo trang con hoặc liên kết trang có sẵn |
| Ảnh, Tệp đính kèm | — | Dùng lại `NoteAttachment` và bản sao trong thư mục tài khoản |
| Trích tin nhắn | — | Giữ `MessageSource`; “Mở tin gốc” |
| Công việc liên kết | — | Hiện trạng thái và hạn thật; tích ở đây cập nhật cả trang Công việc |
| Ngày / nhắc, Nhắc tên | `@` | Chip trong dòng; ngày có thể bật chuông |

- **NB-20** Menu **“/”**: gõ “/” ở bất kỳ đâu trong khối; menu 320px có nhóm *Khối cơ bản* và
  *Tệp và Zalo*, mỗi dòng có phím gõ nhanh bên phải; gõ tiếp để lọc (không dấu vẫn khớp: “/viec”
  → “Việc cần làm”); ↑/↓ chọn, Enter chèn, Esc đóng; thẻ xem trước bên cạnh mô tả khối đang trỏ.
- **NB-21** Rê chuột vào khối hiện **+** (thêm khối dưới) và **⋮⋮** (kéo để di chuyển, bấm mở menu
  khối). Bàn phím: Esc chọn khối, Ctrl+/ mở menu khối, Ctrl+Shift+↑/↓ di chuyển.
- **NB-22** Menu khối: Tìm thao tác, Chuyển thành ▸, Màu ▸, Nhân bản (Ctrl+D), Chuyển sang trang
  khác…, Tạo công việc từ khối, Gửi khối vào hội thoại…, Xóa khối (Del). Dùng được cho nhiều khối
  đã chọn.
- **NB-23** Thanh định dạng nổi khi bôi đen: Văn bản ▾ (đổi loại khối) · B I U S Mã · Liên kết ·
  Màu chữ/nền (6 màu ghi chú) · Tạo việc.
- **NB-24** Dán: chữ nhiều dòng tách thành nhiều khối; Markdown dán vào được nhận dạng; ảnh dán
  thành khối Ảnh. Kéo một tin nhắn từ hội thoại thả vào trang → khối Trích tin nhắn.

### 1.6 Dữ liệu và tương thích

- **NB-30** Thêm cột `blocks_json TEXT` (có số phiên bản định dạng) và `parent_id INTEGER NULL`
  (trang cha) vào `personal_notes`, bằng một bậc mới trong `store_migration` (ladder
  `user_version`). `sort_key` đã có dùng cho thứ tự anh em trong cây.
- **NB-31** Mô hình khối (trong `src/`, không phụ thuộc egui):
  `NoteBlock { id, kind, text, marks: Vec<Mark>, checked, collapsed, children }`, `Mark` là đoạn
  [start, end) với đậm / nghiêng / gạch / mã / liên kết / màu / chip (ngày, tên, trang).
- **NB-32** Mỗi lần lưu vẫn ghi `body` (chữ thuần, dạng gần Markdown) và `checklist_json` (các khối
  Việc cần làm ở cấp đầu) suy ra từ khối, để thẻ trên bảng, cửa sổ ghim lên màn hình, tìm kiếm và
  bản cũ hơn vẫn đọc được mà không phải sửa.
- **NB-33** Ghi chú cũ (`blocks_json` rỗng) mở ra thành: mỗi đoạn của `body` là một khối Văn bản,
  rồi checklist thành các khối Việc cần làm. Không chuyển đổi hàng loạt; chỉ ghi `blocks_json` khi
  người dùng sửa ghi chú đó.
- **NB-34** Thùng rác trang cha: trang con theo cùng vào thùng rác, khôi phục cùng nhau; xóa vĩnh
  viễn hỏi kèm số trang con.
- **NB-35** Lưu kèm `preview_json` (tiêu đề phụ, 3 khối chữ đầu, 4 việc cần làm đầu, số mục còn
  lại, số trang con) suy ra khi lưu, để bảng thẻ không phải nạp `blocks_json` của mọi ghi chú.

### 1.7 Ghi chú kỹ thuật (egui 0.29)

- Mỗi khối là một `TextEdit` riêng, định dạng trong dòng vẽ bằng `layouter` + `LayoutJob` từ
  `marks`. Gõ tiếng Việt (IME) đi qua `TextEdit` như hôm nay, không phải viết lại.
- Con trỏ giữa các khối: ↑ ở dòng đầu / ↓ ở dòng cuối chuyển tiêu điểm sang khối kề, giữ cột theo
  `cursor_rect` của galley. Enter tách khối tại con trỏ; Backspace ở đầu khối gộp với khối trên.
- Chọn chữ **trong một khối** dùng sẵn của `TextEdit`; chọn **nhiều khối** làm ở mức khối
  (Esc rồi Shift+↑/↓, hoặc kéo quét lề trái), không chọn nửa khối này nửa khối kia — chấp nhận
  khác Notion ở điểm này để không phải tự viết trình soạn chữ.
- Hoàn tác ở mức trang (gom thao tác gõ liên tiếp), thay cho hoàn tác riêng của từng `TextEdit`.
- Trang dài: chỉ dựng các khối trong vùng nhìn thấy (`ScrollArea::show_viewport`), như
  `chat_culling`.
- Tự lưu dùng lại hàng đợi `note_jobs` / `store_jobs` sẵn có; lưu theo lô sau khi ngừng gõ.

## 2. Công việc — bố cục mới

Ba cột: thanh biểu tượng · **cột danh sách 232px** · vùng chính (bảng + ngăn chi tiết bên phải).

### 2.1 Cột danh sách (cột trái)

- **CL-01** Đầu cột: “Công việc”, nút **+** thêm nhanh (Ctrl+J, như hiện tại); ô tìm.
- **CL-02** **Việc của tôi**: Tất cả, Hôm nay, 7 ngày tới, Quá hạn (số đỏ), Từ tin nhắn, Đã hoàn
  thành — thay hàng chip xem nhanh hiện tại.
- **CL-03** **Danh sách công việc** (mới, giống “Task list” của Lark): ô màu + tên + số việc; tạo,
  đổi tên, đổi màu, sắp xếp, lưu trữ danh sách. **Mỗi công việc thuộc tối đa một danh sách** (đã
  chốt; khác Lark); việc không thuộc danh sách nào chỉ hiện ở “Việc của tôi”. Việc con luôn ở cùng
  danh sách với việc cha.
- **CL-04** **Bộ lọc đã lưu**: lưu tổ hợp Lọc / Nhóm / Sắp xếp / Cột hiện tại thành một mục.
- **CL-05** Chân cột: Quản lý phân loại (hộp HC-03 sẵn có).

### 2.2 Vùng chính

- **CL-10** Đầu trang: biểu tượng + tên danh sách, “8 công việc · 3 mục · 1 quá hạn”; bên phải
  **Gửi tóm tắt vào nhóm** và nút tách đôi **Tạo công việc ▾** (Công việc, Lịch hẹn, Mục mới).
- **CL-11** Hàng tab kiểu xem: **Danh sách · Bảng · Lịch · Dòng thời gian**; bên phải: **Lọc · N**,
  **Nhóm: …**, **Sắp xếp: …**, **Cột**. Mỗi danh sách nhớ kiểu xem và bộ lọc riêng.
- **CL-12** Kiểu Danh sách là **bảng có cột**: Tên công việc · Liên quan · Hạn · Ưu tiên · Trạng
  thái; nút Cột bật thêm Bắt đầu, Nhãn, Nhắc, Địa điểm, Hội thoại, Ngày tạo; kéo đổi bề rộng cột.
- **CL-13** Nhóm mặc định theo **Mục** của danh sách (người dùng tự đặt: “Chuẩn bị hợp đồng”,
  “Thanh toán”…); vẫn chọn được nhóm theo Hạn, Trạng thái, Ưu tiên, Nhãn, Hội thoại như hiện tại.
  Mục thu gọn được, có ⋯ (đổi tên, di chuyển, xóa), “+ Thêm công việc” ở cuối, “+ Thêm mục” cuối
  bảng; kéo việc giữa các mục.
- **CL-14** Dòng công việc: mũi tên mở việc con · vòng tích · biểu tượng lịch (lịch hẹn) · tiêu đề ·
  “1/3” việc con · biểu tượng tin gốc · số tệp. Hạn quá thì chữ đỏ đậm kèm “Quá hạn 1 ngày”
  (không dùng riêng màu).
- **CL-15** Thêm nhanh trong mục dùng bộ hiểu “mai 9h #nhãn !cao” sẵn có; chip xem trước thêm
  “Mục: …”; Enter thêm và giữ ô, Shift+Enter mở chi tiết, Esc hủy (CV-09/CV-10 giữ nguyên).
- **CL-16** Kiểu **Bảng**: cột theo Trạng thái (hoặc Mục / Ưu tiên / Nhãn / Liên quan); thẻ có hạn,
  ưu tiên, việc con, tệp, người liên quan; kéo thẻ đổi cột, bàn phím Alt+←/→.
- **CL-17** Kiểu **Lịch**: giữ lịch ngày / tuần / tháng hiện có, lọc theo danh sách đang mở.
- **CL-18** Kiểu **Dòng thời gian** (mới): cột tên bên trái nhóm theo mục; thanh Bắt đầu → Hạn;
  kéo hai đầu đổi ngày, kéo cả thanh dời lịch; vạch Hôm nay; thang Ngày / Tuần / Tháng; mốc
  (việc chỉ có hạn, đánh dấu là mốc); việc chưa có ngày hiện chữ “kéo vào lưới để đặt lịch”.
- **CL-19** Phụ thuộc (đợt sau): “xong việc A mới bắt đầu việc B”, vẽ mũi tên đứt trên dòng thời
  gian; dời A thì hỏi có dời B theo không.

### 2.3 Ngăn chi tiết

- **CL-20** (đã chốt) Bấm một dòng mở **ngăn chi tiết bên phải** (~400px), bảng vẫn thấy và bấm được; ↑/↓
  trên bảng đổi việc đang xem. Nút **Mở rộng** chuyển sang cửa sổ nổi 760px hiện có; cửa sổ hẹp
  (< 1100px) mở thẳng cửa sổ nổi.
- **CL-21** Thanh đầu ngăn: nút **Hoàn thành** (đổi thành “Đã hoàn thành”), đường dẫn mục, Mở rộng,
  ⋯, Đóng (Esc).
- **CL-22** Thân: tiêu đề; hàng thuộc tính nhãn trái / giá trị phải (Liên quan, Thời gian, Nhắc và
  lặp, Ưu tiên, Trạng thái, Nhãn, Danh sách · Mục); “+ Thêm trường” cho thuộc tính chưa đặt — thay
  các ô thuộc tính dạng lưới hiện tại để đọc dọc nhanh hơn trong ngăn hẹp.
- **CL-23** **Mô tả** dùng cùng trình soạn khối với Ghi chú (gõ “/”).
- **CL-24** (đã chốt) **Việc con là công việc thật, một cấp**: có hạn, người liên quan, nhắc,
  trạng thái riêng, mở được ngăn chi tiết của chính nó; việc con không có việc con. Ngăn chi tiết
  việc cha có thanh tiến độ “1/3”, danh sách việc con (ô tích, hạn, người liên quan), “+ Thêm việc
  con”. Việc con có hạn vẫn hiện ở Hôm nay / 7 ngày tới / Quá hạn, kèm tên việc cha. Hoàn thành
  việc cha khi còn việc con chưa xong thì hỏi “Hoàn thành luôn N việc con?”; xóa việc cha hỏi kèm
  số việc con. Checklist hiện có hiện thành các khối Việc cần làm trong Mô tả (không mất dữ liệu,
  không tự đổi thành việc con).
- **CL-25** Tệp đính kèm, Tin gốc giữ như CV-32 / CV-33.
- **CL-26** Tab **Bình luận** (ghi chú riêng theo thời gian, chỉ lưu trên máy) và **Hoạt động**
  (tự ghi khi đổi hạn, trạng thái, ưu tiên, người liên quan, danh sách: “Bạn đổi hạn 23/12 → 24/12 ·
  10:02”). Ô “Viết bình luận — chỉ lưu trên máy” ở đáy ngăn.
- **CL-27** Lưu: thuộc tính đổi là lưu ngay (như Lark), có Hoàn tác trên thông báo; Mô tả tự lưu khi
  ngừng gõ. Bỏ cặp nút Hủy / Lưu ở chân ngăn; giữ hộp “Lần lưu trước chưa có kết quả” (CV-41).

### 2.4 Cộng tác trong giới hạn của Zalo

Công việc vẫn lưu trên máy theo tài khoản; “Liên quan” chỉ là tham chiếu, không phải giao việc
(đúng `personal_tasks.rs`: “never invitations”). Thay cho chia sẻ của Lark:

- **CL-30** **Gửi tóm tắt vào nhóm**: chọn hội thoại, soạn sẵn một tin dạng danh sách (tên việc,
  hạn, trạng thái) vào ô soạn tin; người dùng sửa và tự bấm gửi. Không gửi tự động.
- **CL-31** **Gửi một việc vào hội thoại** (menu ⋯): tin gồm tiêu đề, hạn, mô tả ngắn.

### 2.5 Dữ liệu

- **CL-40** Bảng mới `personal_task_lists(account_id, id, name, color_json, sort_key, archived)` và
  `personal_task_sections(account_id, id, list_id, name, sort_key)`; bậc mới trong
  `store_migration`.
- **CL-41** `TaskContent` thêm `list_id`, `section_id`, `parent_id` (việc con, một cấp), `sort_key`
  — đều là `Option`, mặc định `None` để `content_json` cũ vẫn đọc được (`serde(default)`; lưu ý
  `deny_unknown_fields` ở các struct con).
- **CL-42** Bảng `personal_task_events(account_id, id, task_id, at_ms, kind, payload_json)` cho
  Bình luận và Hoạt động; ghi trong cùng giao dịch với lần lưu công việc.
- **CL-43** Xóa danh sách: hỏi chuyển việc sang danh sách khác hay về “Việc của tôi”; không xóa việc.

## 3. Lộ trình đề xuất

| Đợt | Nội dung | Mã | Rủi ro chính |
| :-- | :-- | :-- | :-- |
| 1 | Cột trái + bảng có cột + ngăn chi tiết bên phải cho Công việc (chưa có danh sách / mục: cột trái chỉ có “Việc của tôi”) | CL-01, 02, 10–12, 14, 20–22, 27 | Đổi từ Hủy/Lưu sang lưu ngay: cần Hoàn tác chắc chắn |
| 2 | Danh sách công việc, Mục, việc con, Bình luận / Hoạt động | CL-03, 13, 15, 24, 26, 40–43 | Bậc migration; thứ tự kéo thả |
| 3 | Mô hình khối + trình soạn khối (khối cơ bản, “/”, gõ nhanh, menu khối) đặt vào cửa sổ nổi hiện có; thẻ xem trước khối, tích việc trên thẻ | NB-20–23, 30–33, 35, 40–44, 50–54 | Con trỏ giữa các khối, hoàn tác mức trang, IME |
| 4 | Trang con, Sổ tay, Mở toàn trang với cây ghi chú, mục lục, khối Zalo; dùng trình soạn khối cho Mô tả công việc | NB-01–17, 24, 34, CL-23 | Kéo thả trong cây; tìm kiếm trong khối |
| 5 | Dòng thời gian, Bộ lọc đã lưu, Gửi tóm tắt vào nhóm, phụ thuộc | CL-04, 18, 19, 30, 31 | Kéo thanh theo thời gian; múi giờ |

Công việc đi trước vì không cần trình soạn mới; Ghi chú cần mô hình khối nên tách thành hai đợt
(bảng thẻ + cửa sổ soạn có trình soạn khối trước, trang con và toàn trang sau) để mỗi đợt dùng
được ngay. Nút **Toàn trang** trên cửa sổ soạn (NB-51) chỉ hiện từ đợt 4. Sau đợt 3, người chỉ
cần ghi nhanh vẫn thấy Ghi chú gần như cũ.

## 4. Đã chốt (21/12/2026)

| # | Câu hỏi | Chốt | Ghi vào |
| :-- | :-- | :-- | :-- |
| 1 | Màn chính Ghi chú; bấm thẻ mở gì? | **Bảng thẻ Keep là màn chính**; bấm thẻ mở **cửa sổ nổi như hiện tại**, bên trong là trình soạn khối; Toàn trang khi cần | 1.1, 1.2, NB-17 |
| 2 | Việc con | **Công việc thật, một cấp** (hạn, liên quan, nhắc riêng) | CL-24, CL-41 |
| 3 | Chi tiết công việc | **Ngăn bên phải**; Mở rộng ra cửa sổ nổi 760px | CL-20 |
| 4 | Một công việc thuộc mấy danh sách | **Tối đa một** | CL-03 |

Mockup “Ghi chú · Phương án lai” trên canvas đã vẽ theo quyết định 1 (cửa sổ nổi, ghim thành cột
phải, thu nhỏ, phóng to, Toàn trang).

## 5. Trạng thái triển khai (21/12/2026)

Đã làm đủ năm đợt trên nhánh `claude/determined-wright-84lpoq`. Đã kiểm tra bằng
`cargo clippy -D warnings`, `scripts/check_invariants.py` và toàn bộ `cargo test`. **Chưa chạy thử
giao diện egui bằng mắt**: bố cục, khoảng cách, con trỏ giữa các khối và gõ tiếng Việt (IME)
cần người dùng kiểm tra trên máy.

| Đợt | Đã làm | Làm gọn hơn đề xuất | Chưa làm |
| :-- | :-- | :-- | :-- |
| 1 | Cột trái “Việc của tôi” (số việc, Quá hạn đỏ); bảng 5 cột bật/tắt, tự bỏ cột khi hẹp; ngăn chi tiết ghim phải mặc định, nút Mở rộng | — | CL-27 lưu ngay (vẫn giữ Lưu/Hủy); kéo đổi bề rộng cột và các cột thêm (Bắt đầu, Nhắc, Địa điểm…) |
| 2 | Danh sách (màu, đổi tên, lưu trữ, xóa giữ việc); Mục trong danh sách, nhóm theo Mục, thêm nhanh trong Mục; việc con thật một cấp (tiến độ, thêm nhanh, mở việc con); Bình luận / Hoạt động; hộp xóa kèm số việc con | CL-43: xóa danh sách chuyển việc về “Việc của tôi” | Kéo việc giữa các Mục; hỏi “Hoàn thành luôn N việc con?”; Bảng / Lịch chưa lọc theo danh sách đang mở |
| 3 | Mô hình khối (11 loại khối, đánh dấu chữ **đậm** / *nghiêng* / ~~gạch~~ / `mã`); menu “/”; gõ nhanh Markdown; Enter / Backspace tách, nối khối; menu ⋮⋮ (chuyển loại, lên / xuống, nhân bản, xóa); thẻ xem trước khối và tích việc ngay trên thẻ; `body` / `checklist_json` vẫn được ghi | Di chuyển khối bằng menu và Alt+Shift+↑/↓ thay cho kéo thả; định dạng chữ bằng phím tắt (Ctrl+B/I/E, Ctrl+Shift+X) thay cho thanh nổi; không lưu `preview_json`, xem trước tính từ khối | Màu khối; dán nhiều dòng thành nhiều khối; dán ảnh thành khối |
| 4 | Trang con (đường dẫn trang cha, mục Trang con, thẻ cha hiện số trang con); Toàn trang = cửa sổ phóng to cạnh cây trang 260px (Về bảng thẻ, Trang mới, Đã ghim, cây nhiều cấp thu / mở); “Trên trang này” khi màn ≥ 1320px; số từ; trang con theo trang cha vào / ra thùng rác; Mô tả công việc dùng trình soạn khối | Xóa vĩnh viễn trang cha thì trang con thành trang gốc (không xóa theo) | Tìm trong mọi trang (Ctrl+P); lối tắt Ghi nhanh / Gần đây / Có nhắc lịch; kéo thả trong cây; biểu tượng trang; khối Zalo (trích tin nhắn) |
| 5 | Dòng thời gian (Ngày / Tuần / Tháng, vạch Hôm nay, mốc, kéo thanh dời lịch, kéo hai đầu đổi bắt đầu / hạn, mũi tên phụ thuộc); Bộ lọc đã lưu; Gửi tóm tắt / một việc vào hội thoại (chỉ điền ô soạn, không tự gửi); phụ thuộc “Sau việc” | Việc chưa có ngày: bấm vào lưới để đặt hạn thay cho kéo vào lưới; chọn được mọi hội thoại, không chỉ nhóm | Dời việc A thì hỏi dời việc B theo |

### 5.1 Đợt bổ sung (21/12/2026)

Đã làm tiếp các mục “Chưa làm” ở bảng trên. Kiểm tra lại bằng clippy, `check_invariants.py` và
toàn bộ `cargo test`; vẫn **chưa chạy thử giao diện bằng mắt**.

| Mục | Cách làm |
| :-- | :-- |
| CL-27 lưu ngay | Việc đã lưu: ngăn chi tiết tự lưu sau 1 giây không sửa, không đóng ngăn; sửa trong lúc đang lưu vẫn được giữ và lưu ở lượt sau. Việc mới vẫn bấm “Tạo công việc”. Nút Lưu / Hủy giữ lại cho Ctrl+S và để đóng |
| Kéo việc giữa các Mục | Khi danh sách nhóm theo Mục: kéo dòng việc thả vào Mục khác hoặc “Chưa xếp mục” |
| Hoàn thành việc cha | Tích việc cha (dòng, thẻ Bảng thả vào Hoàn thành) còn việc con mở: hỏi “Chỉ việc này” / “Hoàn thành cả việc con” |
| Bảng / Lịch theo danh sách | Bảng và Lịch chỉ hiện việc của danh sách đang mở |
| Dời việc phụ thuộc | Kéo thanh việc A trên Dòng thời gian: nếu có việc chờ A thì hỏi “Chỉ dời việc này” / “Dời cả việc chờ” |
| Dán nhiều dòng | Dán văn bản nhiều dòng thành nhiều khối, nhận tiền tố Markdown (`#`, `-`, `[ ]`, khối mã…) |
| Tìm trong mọi trang | Ctrl+P trên màn Ghi chú: tìm tiêu đề và nội dung khối, ↑/↓ chọn, Enter mở ghi chú và đặt con trỏ vào khối khớp |
| Kéo thả trong cây trang | Kéo trang thả lên trang khác để thành trang con; thả lên “Trang của tôi” để thành trang gốc; chặn thả tạo vòng |
| Khối Zalo | Menu tin nhắn “Trích vào ghi chú đang mở”: thêm khối Tin nhắn Zalo (tên người gửi, “Mở tin gốc”) cuối ghi chú đang mở |

### 5.2 Đợt bổ sung thứ hai (22/12/2026)

| Mục | Cách làm |
| :-- | :-- |
| Dán / thả ảnh thành khối | Ảnh dán (Ctrl+V) hoặc kéo thả vào ghi chú vẫn được chép làm tệp đính kèm như trước, và thêm khối Ảnh ngay sau khối đang có con trỏ (thay dòng trống nếu có), có chú thích. Bấm ảnh để xem lớn. Ảnh vẫn hiện trong “Tệp đính kèm”; xóa khối không xóa tệp, gỡ tệp thì khối báo “Ảnh đã bị gỡ khỏi ghi chú”. Trên Linux/macOS, Ctrl+V không kèm chữ thì thử đọc ảnh (`wl-paste` / `xclip`) |
| Đóng ngăn khi đang lưu | Việc đã lưu: bấm Hủy / Esc / đóng thì lưu luôn rồi đóng; nếu đang tự lưu dở thì đóng khi lưu xong. Chỉ hỏi “Bỏ thay đổi?” khi lưu không được (vd giờ nhập sai) |
| Hoàn thành việc cha trong ngăn chi tiết | Lưu (tay hoặc tự động) mà đổi việc cha sang Hoàn thành còn việc con mở: hỏi “Chỉ việc này” / “Hoàn thành cả việc con”; chọn cả thì lưu việc cha rồi hoàn thành các việc con |
| Màu khối | Menu ⋮⋮ có “Màu nền” dùng 13 màu giấy của ghi chú |
| Biểu tượng trang | “Thêm biểu tượng” trên tiêu đề, chọn trong 40 emoji. Biểu tượng là emoji đứng đầu tiêu đề (không thêm cột DB, không nâng phiên bản DB); cây trang hiện emoji thay cho biểu tượng trang mặc định |
| Lối tắt cây trang | Ghi nhanh (ghi chú mới, con trỏ vào nội dung), Gần đây (5 trang sửa gần nhất), Có nhắc lịch (5 trang nhắc sớm nhất) |
| Cột thêm, kéo bề rộng | Cột Địa điểm, Bắt đầu, Nhắc (bật trong “Cột”, lưu cùng Bộ lọc đã lưu). Kéo mép trái tiêu đề cột để đổi bề rộng (56–360px), nhấp đúp để về mặc định; bề rộng được lưu riêng cho từng tài khoản trong `app_settings.json` và giữ qua các lần mở app |
