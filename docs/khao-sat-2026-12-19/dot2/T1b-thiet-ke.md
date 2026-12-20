# T1-b — Ảnh của tài khoản cũ ghi vào thư mục của tài khoản mới (thiết kế)

**Lỗi.** Thư mục ghi media được tính từ `account_manager::active_uin()` *tại lúc ghi* (`ensure_media_cache_dir()`, `ensure_media_category_dir(&active_uin(), …)`), không theo tài khoản đã tạo yêu cầu. Yêu cầu của A mà xong sau khi chuyển sang B thì ghi vào `cache/<B>` hoặc `media/<B>/Photos`:
- `chat::send_attachment_in_layout` (tải ảnh lên rồi gửi, có thể lâu) chép ảnh A vừa gửi vào cache của B.
- Worker `FetchStickerImage` (ảnh xem trước `thumb_`, ảnh HD `hd_` → `media/<uin>/Photos`, ảnh đại diện `avt_`, nhãn dán), `FetchVideoThumbnail`: lệnh từ giao diện A có thể được xử lý sau khi chuyển.
- `SendSticker` (Ami), các hàm cửa hàng nhãn dán trong chat.rs (nhận `&Session`), `preload_disk_sticker_thumbnails`.

**Cách sửa (gắn đường dẫn với tài khoản gốc, không hủy yêu cầu).**
1. `account_manager::ensure_media_cache_dir_for(uin)`; giữ `ensure_media_cache_dir()` chỉ cho mã chạy trên luồng giao diện (`src/gui.rs`, `src/gui/{theme,messages,modals,workspace}.rs`: tài khoản đang hiển thị).
2. Hàm nhận `&Session`: thư mục lấy từ `s.login.uin` (phiên đã chụp của tài khoản gốc). `SendSticker`: `origin.uin`.
3. `FetchStickerImage`/`FetchVideoThumbnail` mang thêm `scope: Arc<BackupMediaScope>` — phạm vi media của giao diện đã có cho ảnh sao lưu (đặt khi giao diện áp dụng đăng nhập/chuyển tài khoản, nên khớp tài khoản giao diện đang hiển thị, kể cả trong khoảng worker đã đổi `active_uin` mà giao diện chưa áp dụng). Worker ghi vào thư mục của `scope.account_id`; `account_id` rỗng hoặc không an toàn → không ghi đĩa. Nếu `!scope.is_current()` khi xong: vẫn ghi đúng thư mục gốc nhưng không gửi ảnh lên giao diện mới (giao diện đã xoá tập đang tải khi chuyển).
4. `preload_disk_sticker_thumbnails` nhận `uin` từ phiên đã chụp.

**Không làm.** Không hủy yêu cầu đang bay; không đổi nội dung gửi lên máy chủ; ảnh đọc từ cache (đọc) cũng dùng cùng thư mục gốc để nhất quán.

**Kiểm thử** (`tests/media_owner_regressions.rs`, đỏ trước): `ensure_media_cache_dir_for` cho uin an toàn/không an toàn (thư mục gốc tạm qua `storage_manager` root tùy chỉnh); dò mã: worker.rs và chat.rs không còn `ensure_media_cache_dir()` hay `active_uin()` trong đường ghi media; `send_attachment_in_layout` dùng uin của phiên; `FetchStickerImage`/`FetchVideoThumbnail` có `scope`, worker dùng `scope.account_id`; mọi nơi tạo lệnh trong GUI truyền phạm vi.

**Bổ sung sau khi làm.**
- Ảnh vẫn luôn được giao về giao diện, kể cả khi đã chuyển tài khoản. Lý do: tập `loading_stickers` của giao diện không bị xóa khi chuyển, nên nếu không giao thì khóa sẽ kẹt và ảnh đó không bao giờ được tải lại.
- Chỉ **thư mục ghi** được gắn với chủ yêu cầu:
  - `scope.account_id` cho ảnh và thumbnail video.
  - `origin.uin` cho ảnh GIF nhãn dán gửi đi.
  - `media_owner_uin(session)` cho tệp đính kèm và nhãn dán trong `chat.rs`.

## Bản 2 sau phản biện

- **UIN rỗng hoặc không an toàn thì không ghi đĩa** (lỗi chặn #1). Thêm hàm thuần `account_manager::owner_media_cache_dir(uin) -> Option`, `storage_manager::owner_media_category_dir(uin, loại) -> Option`, `account_manager::owner_image_cache_path(uin, key) -> Option` (`hd_*` vào `media/<uin>/photos`, còn lại vào `cache/<uin>`) và bản tạo thư mục `ensure_owner_image_cache_path`. `ensure_media_cache_dir_for(uin)` nay trả `Option`. Với UIN rỗng hoặc không an toàn, các hàm này trả `None` và **không lùi về thư mục `shared`**: worker vẫn giải mã ảnh và giao về giao diện nhưng bỏ qua mọi đọc/ghi/xóa trên đĩa; các hàm nhãn dán trong `chat.rs` bỏ bộ nhớ đệm; `preload_disk_sticker_thumbnails` không nạp trước gì (lưới tải dần như thường); gửi nhãn dán Ami bỏ qua (giống trường hợp yêu cầu đã cũ).
- **Dán ảnh từ bộ nhớ tạm và ảnh chụp màn hình** (#3): `finalize_clipboard_rgba_image(owner_uin, …)` và `read_clipboard_image_to_png(owner_uin)` nhận tài khoản chủ, lấy lúc người dùng thao tác: `self.user_uin` khi dán trong khung chat, `account` của lệnh `PickNoteAttachments`, `origin.uin` của ảnh chụp màn hình. Bỏ giả định cũ rằng hàm này chỉ chạy trên luồng giao diện.
- **Avatar cũ trong `theme.rs`** (#4): lấy `backup_media_scope()` một lần, dò `ava_`/`avt_` trong `owner_media_cache_dir(&scope.account_id)` và gửi đúng scope đó cho worker; không còn dùng `media_cache_dir()` của tài khoản đang hoạt động.
- **Chú thích** (#6): `account_manager::media_cache_dir_for` trỏ tới `ensure_media_cache_dir_for`; `chat::fetch_sticker_store_packs` ghi rõ bộ nhớ đệm thuộc tài khoản của phiên đã chụp.
- **Kiểm thử** (`tests/media_owner_regressions.rs`): hàm thuần ánh xạ chủ → thư mục với UIN rỗng/không an toàn (không tạo `cache/shared` hay `media/shared`), hai tài khoản khác thư mục, chuyển tài khoản giữa lúc chụp và lúc ghi (ghi vào A, thư mục B không bị tạo, A→B→A vẫn cùng đường dẫn); dò mã cho bộ nhớ tạm, ảnh chụp màn hình, avatar cũ.
- **Chưa làm (H #2):** tìm nhãn dán vẫn lấy phiên dùng chung bên trong tác vụ; để cho việc gắn tài khoản riêng.
