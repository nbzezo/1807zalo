Task E7 (round 2 of a native Rust Zalo client): acknowledge work only after it is committed. Branch fix/ack-after-commit from fe8205d, uncommitted.
Change:
- Message reminders are claimed with a timestamp and reclaimed after 60 s. They are acknowledged only after the banner was really drawn (not on egui's invisible sizing pass, not while minimized or parked).
- Persist-queue tickets let account switch and app exit wait up to 5 s / 3 s for pending writes; every quit path, including non-Windows, goes through on_exit.
- Telegram bridge: per-update outcome. Each delivery is checkpointed immediately and the offset advances only past delivered or given-up updates. A failed attachment is not delivered. Dry run writes nothing and never moves the offset. A corrupt live offset stops the bridge instead of restarting at 0.
- The claimed_at migration tolerates concurrent opens (an existing concurrency test caught this, now fixed).
Process: design reviewed by Codex. Tests in tests/ (message_reminder_ack 10, tg_bridge_progress 13, persist_ticket 3), red first, behavioural with headless egui, fakes and :memory:. Codex code review: round 1 FAIL (in-scope items fixed; add-account barrier and GUI sync refresh deferred as pre-existing by owner decision); round 2 FAIL (sizing-frame ack, legacy DB dry run), both fixed; round 3 (gpt-6.1-sol) VERDICT PASS, no findings.
Checks in an isolated worktree: invariants 0; clippy -D warnings clean; cargo test 1327 passed, 1 failed. The failure is a timing-only location_map test (500 ms limit in a debug build) untouched by this branch; it fails on every branch while the machine is loaded and passed before.
Owner rule: commit locally after Codex PASS and jev approval; no push.
