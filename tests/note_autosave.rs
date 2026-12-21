use anyhow::{bail, Result};
use rusqlite::Connection;
use zalo_rust::note_draft::{NoteDraft, AUTOSAVE_DELAY_MS};
use zalo_rust::personal_notes::{self, PersonalNote, PersonalNotes};

fn database() -> Result<Connection> {
    let conn = Connection::open_in_memory()?;
    zalo_rust::labels::ensure_schema(&conn)?;
    personal_notes::ensure_schema(&conn)?;
    Ok(conn)
}

#[test]
fn debounce_resets_on_edit_and_handles_clock_reversal() -> Result<()> {
    let mut draft = NoteDraft::new(PersonalNote::new("101")?);
    assert!(!draft.due(u64::MAX));
    draft.changed(1000);
    assert!(!draft.due(1000 + AUTOSAVE_DELAY_MS - 1));
    draft.changed(1400);
    assert!(!draft.due(100));
    assert!(!draft.due(1400 + AUTOSAVE_DELAY_MS - 1));
    assert!(draft.due(1400 + AUTOSAVE_DELAY_MS));
    Ok(())
}

#[test]
fn failed_autosave_keeps_content_and_stops_automatic_retry_until_edit() -> Result<()> {
    let mut draft = NoteDraft::new(PersonalNote::new("101")?);
    draft.note.title = "Bản nháp tiếng Việt".into();
    draft.changed(1);
    let before = draft.note.clone();
    assert!(draft.flush("101", |_| bail!("Lỗi ghi giả lập")).is_err());
    assert_eq!(draft.note, before);
    assert!(draft.dirty);
    assert!(draft.error.is_some());
    assert!(!draft.due(u64::MAX));
    draft.note.body = "Tiếp tục sửa".into();
    draft.changed(3000);
    assert!(draft.error.is_none());
    assert!(draft.due(3000 + AUTOSAVE_DELAY_MS));
    Ok(())
}

#[test]
fn failed_close_or_switch_can_retry_same_draft_without_duplicate_id() -> Result<()> {
    let conn = database()?;
    let notes = PersonalNotes::new(&conn, "101")?;
    let mut draft = NoteDraft::new(PersonalNote::new("101")?);
    draft.note.body = "Không được mất khi đóng".into();
    draft.changed(1);
    conn.execute_batch("CREATE TRIGGER fail_note BEFORE INSERT ON personal_notes BEGIN SELECT RAISE(ABORT,'fake disk error'); END;")?;
    assert!(draft.flush("101", |note| notes.save(note, 100)).is_err());
    assert!(draft.note.id.is_none());
    conn.execute_batch("DROP TRIGGER fail_note;")?;
    draft.flush("101", |note| notes.save(note, 101))?;
    assert!(!draft.dirty);
    assert!(draft.error.is_none());
    let id = draft.note.id.ok_or_else(|| anyhow::anyhow!("missing ID"))?;
    assert_eq!(notes.load(id)?, Some(draft.note.clone()));
    draft.flush("101", |_| panic!("clean draft must not save twice"))?;
    assert_eq!(draft.note.revision, 1);
    Ok(())
}

#[test]
fn account_guard_runs_even_for_clean_draft_and_never_calls_wrong_store() -> Result<()> {
    let mut draft = NoteDraft::new(PersonalNote::new("101")?);
    assert!(draft
        .flush("202", |_| panic!("cross-account save"))
        .is_err());
    draft.note.body = "Riêng tài khoản A".into();
    draft.changed(1);
    assert!(draft
        .flush("202", |_| panic!("cross-account save"))
        .is_err());
    assert!(draft.dirty);
    let conn = database()?;
    draft.flush("101", |note| {
        PersonalNotes::new(&conn, "101")?.save(note, 100)
    })?;
    assert!(PersonalNotes::new(&conn, "202")?
        .load(draft.note.id.unwrap_or_default())?
        .is_none());
    Ok(())
}

#[test]
fn deleted_label_requires_explicit_removal_without_losing_text() -> Result<()> {
    let conn = database()?;
    let labels = zalo_rust::labels::Labels::new(&conn, "101")?;
    let label = labels.create("Công việc riêng", [1, 2, 3])?;
    let notes = PersonalNotes::new(&conn, "101")?;
    let mut note = PersonalNote::new("101")?;
    note.title = "Giữ nguyên nội dung".into();
    note.label_ids.push(label);
    let mut draft = NoteDraft::new(notes.save(&note, 100)?);
    labels.delete(label)?;
    draft.note.body = "Đã sửa khi nhãn bị xóa".into();
    draft.changed(1);
    let before = draft.note.clone();
    assert!(draft.flush("101", |note| notes.save(note, 200)).is_err());
    assert_eq!(draft.note, before);
    draft.note.label_ids.clear();
    draft.changed(2);
    draft.flush("101", |note| notes.save(note, 201))?;
    assert_eq!(draft.note.title, "Giữ nguyên nội dung");
    assert_eq!(draft.note.body, "Đã sửa khi nhãn bị xóa");
    Ok(())
}

#[test]
fn stale_revision_keeps_draft_instead_of_overwriting_newer_content() -> Result<()> {
    let conn = database()?;
    let notes = PersonalNotes::new(&conn, "101")?;
    let saved = notes.save(&PersonalNote::new("101")?, 100)?;
    let mut draft = NoteDraft::new(saved.clone());
    let mut newer = saved;
    newer.title = "Mới hơn".into();
    let newer = notes.save(&newer, 200)?;
    draft.note.title = "Bản cũ chưa lưu".into();
    draft.changed(1);
    assert!(draft.flush("101", |note| notes.save(note, 300)).is_err());
    assert_eq!(draft.note.title, "Bản cũ chưa lưu");
    assert_eq!(notes.load(newer.id.unwrap_or_default())?, Some(newer));
    Ok(())
}

#[test]
fn account_exit_and_navigation_paths_use_flush_guard() {
    let gui = include_str!("../src/gui.rs").replace("\r\n", "\n");
    let modals = include_str!("../src/gui/modals.rs").replace("\r\n", "\n");
    let workspace = include_str!("../src/gui/workspace.rs").replace("\r\n", "\n");
    for signature in [
        "pub(crate) fn switch_to_saved_account",
        "pub(crate) fn begin_add_account",
    ] {
        let body = gui.split(signature).nth(1).unwrap_or_default();
        let guard = body.find("if !self.flush_personal_note() { return; }");
        let mutation = body
            .find("self.account_switch_in_flight = true;")
            .or_else(|| body.find("self.flush_group_note_pending();"));
        assert!(guard.is_some_and(|guard| mutation.is_some_and(|mutation| guard < mutation)));
    }
    let switch_body = gui
        .split("pub(crate) fn switch_to_saved_account")
        .nth(1)
        .unwrap_or_default()
        .split("pub(crate) fn begin_add_account")
        .next()
        .unwrap_or_default();
    assert!(!switch_body.contains("self.notes_ui.open = false;"));
    assert!(gui.contains(
        "fn exit_add_account(&mut self) {\n        if !self.flush_personal_note() { return; }"
    ));
    assert!(modals.contains("self.switch_to_saved_account(target);"));
    assert!(modals.contains("self.switch_to_saved_account(target_uin);"));
    assert!(modals.contains("if confirm {\n            if !self.flush_personal_note() { return; }"));
    assert!(gui.contains("if !self.flush_all_personal_notes()"));
    for name in [
        "nav_open_messages",
        "nav_toggle_contacts",
        "nav_open_cloud",
        "nav_open_feed",
    ] {
        let body = workspace
            .split(&format!("fn {name}(&mut self) {{"))
            .nth(1)
            .unwrap_or_default();
        // P9c: navigation goes through `enter_page`, which flushes the note before the page
        // changes (the same guard, now in one place).
        let body = &body[..body.find("\n    }\n").unwrap_or(body.len())];
        assert!(body.contains("self.enter_page("), "{name}");
    }
    let enter = gui.split("fn enter_page(&mut self, page: Page) -> bool {").nth(1).unwrap_or_default();
    let flush = enter.find("if !self.flush_personal_note() {");
    let set = enter.find("self.page = page;");
    assert!(flush.is_some_and(|f| set.is_some_and(|s| f < s)));
}
