# Tóm tắt lát L1b: MCP `zalo_list_unread` khi khoá theo hội thoại

**Nhánh:** `fix/dot4-l1b-unread-bound`, tách từ `origin/main` `a369a77`. Không phụ thuộc PR #26 (L1d).

## Lỗi

- **Tình huống:** client MCP bị khoá vào một hội thoại (`bound`), và có hơn 500 hội thoại khác chưa đọc mới hơn hội thoại đó.
- **Biểu hiện:** client nhận danh sách rỗng, `total_unread=0`. Tức là hội thoại của chính nó bị **mất khỏi kết quả**.
- **Nguyên nhân:**
  - `api_mcp.rs` gọi `list_unread_threads(500)` rồi mới lọc theo `thread_id`;
  - hội thoại cũ hơn 500 hội thoại khác thì không có trong danh sách để lọc.

## Sửa

- **`src/store.rs`:**
  - SQL của `list_unread_threads` được tách thành macro `unread_threads_sql!(lọc, limit)` và hàm `unread_summary_from_row`. Truy vấn của danh sách giữ nguyên từng chữ.
  - Thêm hàm `MessageStore::unread_thread(thread_id) -> Option<UnreadThreadSummary>`. Hàm này dùng đúng SQL đó, thêm `AND t.thread_id = ?1 AND m.thread_id = ?1`, nên đếm theo cùng một cách.
- **`src/api_mcp.rs`:**
  - khi bị khoá: gọi `unread_thread(tid)`;
  - khi không khoá: vẫn gọi `list_unread_threads(limit)` như trước.
- **Không thuộc lát này:** chưa đổi schema và chưa làm A3; cả hai để cho L2.

## Kiểm thử

Cả hai test dưới đây đều đỏ trước khi sửa (xem `L1b-red.txt`):

- **`tests/api_auth_and_scheduled_tools_regressions.rs::mcp_list_unread_bound_thread_survives_more_than_500_newer_unread_threads`**
  - Có 501 hội thoại chưa đọc; hội thoại bị khoá là hội thoại cũ nhất.
  - Kết quả mong đợi: trả đúng hội thoại đó với `unread_count=2`, `total_unread=2`.
  - Ở chế độ không khoá, `limit` vẫn trả 3 hội thoại mới nhất, đúng thứ tự.
  - Hội thoại không có tin thì trả danh sách rỗng.
  - Test dùng DB tệp trong thư mục tạm, theo cách các test MCP có sẵn đang làm (`with_history` mở theo đường dẫn), và không gọi mạng.
- **`tests/unread_thread_lookup.rs`** (`:memory:`)
  - Với mọi hội thoại, `unread_thread` trả đúng mục mà `list_unread_threads` trả cho hội thoại đó.
  - Bộ dữ liệu gồm các ca: tin đi; mã tin cũ hơn mốc; mốc rỗng; mốc không phải số; mã dài hơn mốc; mã không phải số; hội thoại không tồn tại.

## Kết quả

| Bước | Kết quả | Tệp |
|---|---|---|
| `check_invariants.py` | 0 vi phạm. Lần đầu vượt R6 vì một chú thích `//`; đã bỏ chú thích đó. | `L1b-invariants.txt` |
| `cargo test --locked --no-fail-fast` | 1867 đạt / 0 lỗi / 14 bỏ qua | `L1b-test.txt` |
| `cargo clippy --all-targets -D warnings` | đạt trên Linux và `x86_64-pc-windows-gnu` | `L1b-clippy.txt` |

Lần chạy test và clippy đầy đủ diễn ra trước khi bỏ chú thích `//`. Sau khi bỏ, đã chạy lại invariants, clippy Linux và test MCP, đều đạt.
