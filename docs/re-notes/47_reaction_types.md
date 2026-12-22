# 47 — Bảng cảm xúc (`rType` / `rIcon`)

Nguồn: `app.asar` của Zalo PC 26.12.10, `pc-dist/compact-app-pc.17190189df5f0b237307.js`, đọc tĩnh ngày 2026-12-22.

- Bộ chọn nhanh `reactionMsgInfo` có 6 loại: `0 :>`, `20 :-h`, `2 :-((`, `3 /-strong`, `32 :o`, `5 /-heart`. Khớp với `chat::reaction_code_and_type`.
- Module `reaction-db` khai báo 82 cặp `rType` → `rIcon`. Bảng đầy đủ nằm ở `reactions::REACTION_KINDS`.
- Mã `rIcon` là mã emoticon của Zalo; ba loại 84, 86, 95 dùng thẳng emoji Unicode.
- Emoji hiển thị cho 76 loại ngoài bộ nhanh là ký tự Unicode gần nghĩa nhất do ta chọn theo hình của Zalo, không phải dữ liệu giao thức.
