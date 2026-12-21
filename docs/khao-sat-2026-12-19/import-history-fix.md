# Sửa "Nhập lịch sử": tệp nguồn chỉ đọc

Nhánh `fix/import-history-readonly-source`, tách từ `main` e0b5e29 (đã có P1, P3 của Đợt 3).
Nguồn lỗi: phản biện P3, điểm 5 (`dot3/P3-tomtat.md`).

## 1. Kiểm kê: mọi chỗ mã cũ ghi vào nguồn

`import_history_from_path` (src/store.rs) với mỗi tệp có đầu `SQLite format 3` gọi `MessageStore::open(nguồn)`:

| # | Chỗ | Ghi gì vào nguồn | Phiên bản nguồn bị ảnh hưởng |
|---|-----|------------------|------------------------------|
| 1 | `open_no_migrate` → `Connection::open` (đọc-ghi) | mở khoá ghi trên tệp người dùng | mọi bản |
| 2 | `configure_connection`: `PRAGMA journal_mode = WAL` | đổi byte 18–19 phần đầu tệp (lưu bền), tạo `-wal`/`-shm` cạnh nguồn | mọi bản, kể cả v10 |
| 3 | `migrate` → `run_ladder` → `ensure_backup` | tạo `<nguồn>.vN.bak` (và tệp `.part-*` tạm) cạnh nguồn | v ≤ 8 (có bước viết lại dữ liệu) |
| 4 | `run_ladder`: `create_current_schema`, `apply_step`, `user_version = 10` | thêm bảng/cột, viết lại hàng (bỏ bubble, sửa id nhóm, khử trùng…), nâng phiên bản ⇒ app cũ không mở được | v ≤ 9 |
| 5 | `ensure_fts_schema`, `ensure_tombstone_schema_logged` | tạo bảng FTS và trigger nếu thiếu | mọi bản |
| 6 | Đóng kết nối cuối | checkpoint WAL vào tệp chính rồi xoá `-wal`/`-shm` (một `-wal` sót lại sau sự cố bị "tiêu thụ") | nguồn có `-wal` |

Không ghi vào nguồn (giữ nguyên): nhánh JSON (chỉ `fs::read`), nhánh DB Zalo PC mã hoá và `scan_and_import_zalo_data_dir` (chỉ đọc nguồn; bản giải mã ghi vào thư mục tạm hệ thống với tên đoán được `idx_<pid>.db`, `msg_<pid>_<stem>.db`).

Nguồn là thư mục (modals.rs truyền `dir_path` cho cả `MigrateDir` và `MigrateFile`): hàm liệt kê mọi `.db/.sqlite/.sqlite3/.json` trong thư mục rồi xử lý từng tệp như trên, nên mọi tệp SQLite trong thư mục đều bị ghi như bảng; thêm `-wal`/`-shm`/`.bak` vào chính thư mục đó.

## 2. Thiết kế

- **Chép byte thô, không trỏ SQLite vào nguồn.** Mỗi nguồn SQLite được chép bằng `File::open` + đọc từng khối vào tệp mới (không dùng `fs::copy`: trên Windows `CopyFileExW` không chia sẻ quyền ghi nên lỗi khi DB đang mở, và nó chép cả thuộc tính chỉ đọc làm SQLite mở bản tạm ở chế độ chỉ đọc). Trang khoá của SQLite (0x40000000, chỉ DB > 1 GiB) nếu không đọc được do khoá Windows thì điền 0 — trang này không bao giờ chứa dữ liệu. Chép gồm tệp chính, `-wal` và `-journal` (nếu có) vào `source.db` trong thư mục tạm riêng. Mở bản tạm thì SQLite tự phục hồi: áp các khung đã commit trong `-wal`, hoặc cuộn lại `-journal` nóng. Không chép `-shm` (SQLite dựng lại).
- **Vì sao không dùng backup API / `VACUUM INTO` từ kết nối chỉ đọc (hướng gợi ý):** đã thử với SQLite 3.53: mở `mode=ro` một DB có `-wal` sót lại (không có `-shm`) thì SQLite **tạo `-shm` cạnh nguồn**; kết nối chỉ đọc cũng có thể dựng lại chỉ mục WAL trong `-shm` (đổi byte). Trái yêu cầu "không đổi byte, không tệp mới". `immutable=1` thì bỏ qua WAL, mất dữ liệu.
- **Nhất quán khi nguồn đang bị ghi:** chụp (kích thước, mtime, 32 byte đầu — bộ đếm thay đổi của tệp chính, salt/checksum của phần đầu WAL) của tệp chính, `-wal`, `-journal` trước và sau khi chép; khác nhau thì chép lại, tối đa 3 lần, rồi báo "Tệp … đang được một chương trình khác ghi; hãy đóng chương trình đó rồi thử lại". Đây là phát hiện thay đổi theo mtime/kích thước, không phải khoá; xem mục "Chưa kiểm được".
- **Thư mục tạm riêng:** chỉ tạo khi cần (nguồn SQLite hoặc Zalo PC; nhập JSON không phụ thuộc thư mục tạm). `ImportScratch` tạo `ctdozlite-import-<pid>-<seq>-<nanos>` dưới `std::env::temp_dir()` bằng `DirBuilder::create` (không dùng lại đường đã tồn tại; Unix quyền 0700), xoá cả cây khi `Drop` (thành công, lỗi, unwind). Đầu mỗi lần nhập dọn các thư mục `ctdozlite-import-*` cũ hơn 1 ngày (do app bị tắt cưỡng bức để lại; chứa bản rõ lịch sử). Mỗi nguồn SQLite có thư mục tạm con, xoá ngay sau tệp đó (đỡ tốn đĩa khi nhập thư mục nhiều DB). Kết nối vào bản tạm được khai báo sau thư mục nên đóng trước khi xoá (Windows).
- **Nâng cấp bản tạm qua thang:** `open_no_migrate(bản tạm)`, đặt `db_path = None` (bản tạm bỏ đi, không cần `.vN.bak`), `migrate()`. Trước đó đọc `user_version` của bản tạm: lớn hơn `SCHEMA_VERSION` ⇒ từ chối.
- Bản giải mã Zalo PC (`pc_<i>.db`, `index.db`, `msg_<n>.db`) cũng chuyển vào thư mục tạm riêng, tên đánh số (không lấy tên tệp lạ).
- Thêm `import_history_from_path_with_scratch(src, dst, scratch_root)` (công khai, để test chỉ định gốc tạm); `import_history_from_path` gọi nó với thư mục tạm hệ thống. Chữ ký cũ giữ nguyên, modals.rs không đổi.
- Không đổi schema, không đổi thang `STEPS`/`SCHEMA_VERSION`, không đụng luồng mã hoá/ký. Thay đổi trong `src/store.rs` chỉ nằm ở `import_history_from_path` và các hàm trợ giúp mới đặt ngay sau nó, cộng `scan_and_import_zalo_data_dir` (thêm tham số thư mục tạm; chỉ dùng cho nhập lịch sử).

Thông báo lỗi tiếng Việt mới:
- nguồn mới hơn: "Tệp {tên} được tạo bởi phiên bản ứng dụng mới hơn (dữ liệu vN, ứng dụng này đọc tới v10); hãy cập nhật ứng dụng rồi nhập lại" (trước: "Phiên bản dữ liệu mới hơn ứng dụng", không nêu tệp);
- SQLite hỏng: "Không đọc được cơ sở dữ liệu {tên}: tệp hỏng hoặc không phải SQLite hợp lệ" (trước: chuỗi tiếng Anh của SQLite "file is not a database");
- nâng cấp bản tạm lỗi: "Không nâng cấp được bản sao tạm của {tên} để nhập";
- một tệp không nhận dạng được (không SQLite, không JSON hợp lệ, không giải mã được): "Không nhận dạng được tệp {tên}: …" (trước: báo thành công "Đã nhập 0 tin nhắn"); JSON hợp lệ nhưng rỗng vẫn thành công với 0;
- lỗi khi ghi vào DB đích: "Không nhập được lịch sử từ {tên}"; lỗi đọc/chép nguồn: "Không đọc được tệp {tên} để nhập" / "Không chép được tệp {tên} ra thư mục tạm"; nguồn thay đổi suốt 3 lần chép: "Tệp {tên} đang được một chương trình khác ghi…"; tệp chọn trùng DB đang dùng: "Tệp {tên} chính là cơ sở dữ liệu lịch sử đang dùng, không cần nhập". Nhập thư mục vẫn như cũ (không có gì ⇒ báo 0).

## 3. Luồng chạy

`apply_settings_pick` được gọi khi xử lý `GuiEvent::SettingsPathPicked` trong vòng cập nhật giao diện (src/gui.rs), nên **việc nhập chạy trên luồng giao diện, trước và sau bản sửa**. Bản sửa thêm một lần chép tệp (trước đây v ≤ 8 cũng chép `.bak`; v9/v10 thì không). Chuyển nền cần biến thể `GuiEvent` mới, khớp epoch tài khoản, nạp lại hội thoại và `persist_threads_async` trong gui.rs (đang có phiên P2 sửa đường ghi) — không đơn giản, nên **không làm trong việc này**; đề xuất việc sau.

## 4. Kiểm thử

`tests/import_history_readonly_source.rs` — 19 ca, tempfile, không mạng, không `session.json`. Mỗi ca chụp toàn bộ thư mục nguồn (tên tệp, byte, mtime) trước và sau:

- nguồn v2, v8, v9, v10 (v10 ở journal DELETE): không đổi, không tệp mới; dữ liệu nhập đúng (1 hội thoại, 1 tin, nội dung "xin chào");
- nguồn là thư mục chứa v8 + v9: mọi tệp không đổi, đọc đủ 2 nguồn;
- WAL: nguồn đang mở bởi tiến trình ghi, 50 hàng chỉ có trong `-wal` ⇒ nhập đủ 51, `-wal`/`-shm` không đổi; `-wal` sót lại không có `-shm` (mô phỏng sự cố) ⇒ nhập đủ 51, không sinh `-shm`;
- `-journal` nóng (sự cố giữa giao dịch, journal DELETE) ⇒ bản tạm được cuộn lại (hàng dở dang không vào), nguồn và journal không đổi;
- nguồn v11 ⇒ từ chối, thông báo có "mới hơn" và tên tệp, nguồn không đổi, không sót tệp tạm;
- tệp đầu SQLite nhưng hỏng ⇒ lỗi "Không đọc được…", không panic; tệp văn bản thường ⇒ "Không nhận dạng được…";
- nguồn chỉ đọc (0444) nhập được, vẫn chỉ đọc; JSON `{"threads": []}` không lỗi; nhập JSON khi gốc tạm không tồn tại vẫn chạy và không tạo gì; chọn chính DB đang dùng ⇒ "…đang dùng…"; thư mục tạm cũ > 1 ngày bị dọn, mới và lạ giữ nguyên;
- nhập lỗi giữa chừng (trigger ở DB đích chặn tin thứ 20) ⇒ đích ROLLBACK (0 tin), không sót tệp tạm, nguồn không đổi; nhập thành công ⇒ thư mục tạm rỗng.

### Đầu ra đỏ (trước khi sửa, 10 ca đầu; 4 ca thư mục tạm/journal thêm sau vì cần API mới)

```
test result: FAILED. 0 passed; 10 failed
importing_a_v2/v8_source…        : xuất hiện old.db.v2.bak / old.db.v8.bak cạnh nguồn
importing_a_directory…           : xuất hiện zalo_history.db.v8.bak
importing_a_v9_source…           : v9.db changed bytes
importing_a_current_source…      : v10.db changed bytes (bị chuyển sang WAL, thêm bảng FTS…)
rows_still_in_the_write_ahead_log: xuất hiện live.db.v8.bak
a_left_over_write_ahead_log…     : trước ["crashed.db","crashed.db-wal"], sau ["crashed.db","crashed.db.v8.bak"] (-wal bị tiêu thụ)
a_source_newer_than_the_app…     : "Phiên bản dữ liệu mới hơn ứng dụng" (không nêu tệp)
a_corrupt_sqlite_source…         : "file is not a database" (tiếng Anh)
a_file_that_is_neither…          : Ok (báo nhập 0 tin, không lỗi)
```

Ca thêm sau phản biện, chạy trên bản sửa trước phản biện: 3 đỏ (`a_json_backup_with_no_threads…` báo "Không nhận dạng được"; `a_json_import_does_not_need_a_scratch_directory` lỗi tạo thư mục tạm; `stale_scratch…` thư mục cũ còn nguyên), 16 xanh. Ca chỉ đọc không đỏ được ở sandbox vì chạy bằng root (root bỏ qua quyền tệp).

### Kết quả sau khi sửa (lần cuối, sau phản biện)

- `python -B scripts/check_invariants.py`: lần đầu lỗi R6 (1241 > 1238 chú thích `//`) ⇒ chuyển ý vào doc comment; lại: **0 vi phạm**.
- `cargo test --locked --no-fail-fast`: **192 bộ, 1711 đạt, 0 lỗi, 10 bỏ qua** (bỏ qua có sẵn). Bộ mới 19/19.
- `cargo clippy --all-targets -- -D warnings`: lần đầu 1 lỗi `type_complexity` ⇒ thêm `type FileStamp`; lại: **0 cảnh báo**.

## 5. Phản biện độc lập

Subagent (chỉ đưa mã và yêu cầu, không đưa kết luận). 7 điểm, xử lý:

1. `fs::copy` trên Windows (`CopyFileExW`) không chia sẻ quyền ghi ⇒ nguồn đang mở bởi chương trình khác chép lỗi; DB > 1 GiB có trang khoá đọc lỗi. **Đã sửa** (`File::open` + chép theo khối, điền 0 vùng khoá). Chưa chạy được trên Windows (CI `windows-latest` sẽ chạy hai test giữ `writer` mở).
2. `fs::copy` chép thuộc tính chỉ đọc ⇒ bản tạm chỉ đọc ⇒ không nâng cấp được. **Đã sửa** (tệp đích tạo mới) + test 0444.
3. So (kích thước, mtime) bỏ sót WAL bị khởi động lại tại chỗ trên FS có đồng hồ thô. **Đã sửa** (so thêm 32 byte đầu). Chưa có test ép ghi giữa lúc chép (cần móc nối vào giữa hàm chép).
4. Nhập JSON phụ thuộc thư mục tạm. **Đã sửa** (tạo lười) + test.
5. Thư mục tạm sót khi app bị giết, chứa bản rõ. **Đã sửa** (dọn > 1 ngày) + test.
6. Vài lỗi còn tiếng Anh (BEGIN/COMMIT, lỗi hàng, lỗi stat). **Đã sửa** (bọc ngữ cảnh tiếng Việt).
7. Tệp hợp lệ nhưng không có gì để nhập bị báo "Không nhận dạng được". **Đã sửa** (cờ `recognised`) + test.

Không sửa: lỗi của `import_official_zalo_pc_db` vẫn bị nuốt (`let _`, có từ trước); không có test cho `import_history_from_path` với thư mục tạm hệ thống mặc định (các test song song dùng chung `TMPDIR`, nên kiểm qua biến thể `_with_scratch`).

## 6. Báo cáo

```
Việc: Sửa "Nhập lịch sử" – tệp nguồn chỉ đọc (phản biện P3, điểm 5)
Nhánh: fix/import-history-readonly-source (tách từ: main e0b5e29)
Tệp đã đổi:
  src/store.rs — import_history_from_path (+ import_history_from_path_with_scratch, ImportScratch,
    is_sqlite_file, FileStamp/file_stamp, open_shared_read, copy_shared, with_suffix,
    copy_sqlite_source, import_sqlite_source, đặt ngay sau hàm nhập) và scan_and_import_zalo_data_dir
    (thêm tham số thư mục tạm). Không đụng đường ghi/PersistBatch của P2, không đổi schema/thang.
  tests/import_history_readonly_source.rs (mới)
  docs/khao-sat-2026-12-19/import-history-fix.md (mới)
Kiểm thử đã thêm: tests/import_history_readonly_source.rs (19 ca)
Kết quả:
  check_invariants.py: đạt (0 vi phạm; lần đầu vượt R6 1241 > 1238, đã chuyển sang doc comment)
  cargo test --locked --no-fail-fast: 1711/1711 đạt (192 bộ, 10 bỏ qua có sẵn)
  cargo clippy --all-targets -- -D warnings: 0 cảnh báo (mốc ban đầu: 0)
Bảng kiểm kê: mục 1
Khác với kế hoạch:
  - Không dùng backup API/VACUUM INTO từ kết nối chỉ đọc: thử thực tế, kết nối mode=ro tạo -shm cạnh
    nguồn có -wal sót lại. Thay bằng chép byte thô (main + -wal + -journal), SQLite phục hồi trên bản tạm.
  - Bản giải mã Zalo PC cũng chuyển vào thư mục tạm riêng (trước: tên đoán được trong %TEMP%).
  - Vẫn chạy trên luồng giao diện (như trước); chuyển nền cần sửa gui.rs, không làm (mục 3).
Thay đổi hành vi người dùng thấy được:
  - Tệp/thư mục nguồn không còn bị nâng cấp, chuyển WAL, thêm .vN.bak; app cũ vẫn mở được tệp nguồn.
  - Thông báo lỗi tiếng Việt rõ hơn (mục 2); chọn một tệp không nhận dạng được nay báo lỗi thay vì
    "Đã nhập 0 tin nhắn"; nguồn đang bị ghi liên tục báo "đang được một chương trình khác ghi".
  - Cần chỗ trống ở thư mục tạm hệ thống bằng kích thước nguồn (+ WAL) trong lúc nhập.
Chưa kiểm được:
  - Windows (khoá chia sẻ, trang khoá > 1 GiB, xoá thư mục tạm): sandbox Linux; CI windows-latest sẽ chạy.
  - Ca nguồn chỉ đọc chưa thể đỏ ở sandbox (chạy root).
  - Ghi đồng thời đúng lúc giữa hai lần chép (vòng thử lại) chưa có test.
Chờ duyệt để commit: có
```
