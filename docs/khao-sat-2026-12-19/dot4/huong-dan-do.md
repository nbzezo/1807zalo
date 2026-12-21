# Hướng dẫn đo trên bản sao DB thật (Đợt 4, lát L1d)

## Mục đích

Đây là phép đo trước khi chốt bước thang 11. Bước này gồm hai phần:
- **F-A:** bảng `sender_names` và chỉ mục `(sender_name, ts)`, dùng cho `from:`;
- **A3:** chỉ mục chưa đọc.

Các số cũ đo trên DB giả trong RAM. Phép đo này lặp lại các số đó trên DB thật, ở dạng tệp WAL, mở giống hệt cách app mở.

## Bài đo làm gì

- Mở DB nguồn ở chế độ **chỉ đọc**, rồi chép sang **thư mục tạm** bằng API backup của SQLite. Tệp gốc không bị sửa, không bị nâng cấp, không sinh tệp `-wal` cạnh nó.
- Mọi phép đo chạy trên bản chép. Bản chép bị xoá khi xong.
- Kết quả **chỉ gồm thời gian, kích thước và số đếm**. Không in nội dung tin, tên, mã tin hay mã hội thoại.
- Mảnh tên cho phép đo `from:` được cắt tự động từ tên người gửi gặp nhiều nhất, và **không được in ra**.
- Không cần mạng, không cần đăng nhập, không đọc `session.json`.

## Các bước (PowerShell, trong thư mục kho mã)

1. **Đóng ứng dụng** để số đo ổn định. Bản chép vẫn nhất quán nếu app đang mở, nhưng app sẽ tranh ổ đĩa và CPU.

2. **In số liệu nhanh của DB**, gồm độ dài mã tin cho câu hỏi Q2 về chưa đọc:

   ```powershell
   cargo build --release --locked --bin db_stats
   cd "<thư mục dữ liệu của app, chứa accounts\>"
   & "<đường dẫn kho>\target\release\db_stats.exe"
   ```

   Hai dòng mới cần xem:
   - `numeric_msg_id_max_len`: độ dài của mã tin dạng số dài nhất;
   - `numeric_msg_ids_too_long`: số mã tin dài hơn 18 chữ số. Chỉ mục chưa đọc mới sẽ không đếm các tin này.

   Nếu `numeric_msg_ids_too_long` khác 0, ghi lại để quyết lại Q2.

3. **Chạy bài đo** với DB lớn nhất. Quay lại thư mục kho mã trước:

   ```powershell
   cd "<đường dẫn kho>"
   $env:CMAKE_POLICY_VERSION_MINIMUM = "3.5"
   $env:DOT4_BENCH_DB = "<thư mục dữ liệu>\accounts\<số tài khoản>_history.db"
   cargo test --release --locked --test dot4_design_bench dot4_real_db_measurements -- --ignored --nocapture --test-threads=1 2>&1 | Tee-Object dot4-real.txt
   Remove-Item Env:DOT4_BENCH_DB
   ```

   - Nếu thấy `skip: DOT4_BENCH_DB is not set` thì biến môi trường chưa được đặt.
   - Thời gian chạy xấp xỉ: thời gian chép DB, cộng khoảng 1–2 phút cho mỗi 200k tin.
   - Bài đo cần chỗ trống trong `%TEMP%` bằng **khoảng 1,5 lần cỡ DB**.

4. **Gửi tệp `dot4-real.txt`.** Có thể dán thẳng vào báo cáo, nhưng nên tự đọc lại trước.

## Đọc kết quả

| Dòng | Ý nghĩa | Ngưỡng chốt đề xuất |
|---|---|---|
| `unread_now_us` / `a3_core_us` | `list_unread_threads` hôm nay so với A3 | A3 nhanh hơn rõ rệt |
| `a3_rows_differing` | số dòng (trong 50 hội thoại đầu) mà A3 khác truy vấn hiện tại. Chỉ được khác ở các ca đã quyết: mã > 18 chữ số, số 0 đứng đầu | **0**, hoặc giải thích được bằng `numeric_msg_ids_too_long` |
| `search_now[from_top_sender_fragment]_us` / `fa[from_top_sender_fragment]_us` | `from:` hôm nay so với F-A | F-A nhỏ hơn rõ rệt |
| `fa[...]_same_as_like` | F-A trả đúng kết quả như hiện nay | phải là **true** |
| `size[idx_messages_unread_num]`, `size[idx_messages_sender_name_ts]` | dung lượng thêm | chủ dự án chấp nhận |
| `a3_index_build_us`, `fa_build_us` | thời gian bước thang 11 trên DB này. Bước chạy một lần, ở luồng nền khi kích hoạt tài khoản | dưới vài giây |
| `insert_10k[baseline / a3 / fa / a3_plus_fa]_us_median` | chi phí chèn 10.000 tin trên tệp WAL. Trung vị 5 lượt, chạy xen kẽ | `a3_plus_fa` không vượt `baseline` quá **+28 %**, mức đã duyệt |
| `search_now[mid_word_ung]_us`, `search_now[no_match]_us` | thời gian tìm mảnh giữa từ hôm nay (chưa làm trigram) | tham khảo, cho lần quyết sau |

Chạy thử trên cloud với một DB giả dạng tệp (50k tin, `user_version` 0, được nâng cấp trên bản chép):
- `insert_10k`: baseline 451 ms; a3 479 ms (+6 %); fa 486 ms (+8 %); a3_plus_fa 497 ms (+10 %);
- `a3_rows_differing=0`;
- `same_as_like=true`.
