use anyhow::Result;
use zalo_rust::{
    chat::ChatMessage,
    message_model::MessageKind,
    note_draft::NoteDraft,
    note_message::{unavailable, MessageImport},
    personal_notes::{NoteAttachment, PersonalNote, PersonalNotes},
    store::MessageStore,
};

fn message() -> ChatMessage {
    ChatMessage {
        id: "msg-1".into(),
        kind: MessageKind::Text,
        text: "Nội dung tiếng Việt".into(),
        ..Default::default()
    }
}

#[test]
fn forced_identity_recovery_keeps_edits_and_source_under_original_owner() -> Result<()> {
    let mut recovery = zalo_rust::note_message::ImportRecovery::default();
    let mut first = MessageImport::new("1001", "thread-a", &message(), false)?;
    let initial = first.text.clone();
    first.text = "Bản sửa còn chờ chọn ghi chú".into();
    recovery.retain(first, initial.clone());
    let mut second = MessageImport::new("1002", "thread-b", &message(), false)?;
    second.text = "Bản sửa tài khoản khác".into();
    recovery.retain(second, initial.clone());
    assert!(recovery.has_pending());
    assert!(recovery.take("1003").is_none());
    let (restored, original) = recovery.take("1001").ok_or_else(|| anyhow::anyhow!("missing recovery"))?;
    assert_eq!(original, initial);
    assert_eq!(restored.source.thread_id, "thread-a");
    assert_eq!(restored.text, "Bản sửa còn chờ chọn ghi chú");
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let mut note = PersonalNote::new("1001")?;
    restored.apply(&mut note)?;
    let saved = notes.save(&note, 1)?;
    assert_eq!(saved.body, restored.text);
    assert!(recovery.has_pending());
    assert!(recovery.take("1001").is_none());
    assert_eq!(recovery.take("1002").map(|(i, _)| i.text), Some("Bản sửa tài khoản khác".into()));
    assert!(!recovery.has_pending());
    Ok(())
}

#[test]
fn unchanged_or_reverted_import_does_not_block_exit_after_expiry() -> Result<()> {
    let mut recovery = zalo_rust::note_message::ImportRecovery::default();
    let mut import = MessageImport::new("1001", "thread-a", &message(), false)?;
    let initial = import.text.clone();
    import.text.push_str(" sửa");
    import.text = initial.clone();
    recovery.retain(import, initial);
    assert!(!recovery.has_pending());
    assert!(recovery.take("1001").is_none());
    Ok(())
}

#[test]
fn gui_import_guard_precedes_save_and_retains_forced_identity_edits() {
    let ui = include_str!("../src/gui/personal_notes.rs");
    for method in ["pub(super) fn flush_personal_note(&mut self) -> bool {", "pub(super) fn flush_all_personal_notes(&mut self) -> bool {"] {
        assert!(ui.split(method).nth(1).unwrap_or_default().trim_start().starts_with("if self.guard_pending_note_import()"));
    }
    assert!(ui.contains("self.notes_ui.data.import_recovery.retain(pending.import, pending.initial_text)"));
    assert!(ui.contains("self.notes_ui.data.recovered_import(&self.user_uin, self.page == Page::Notes)"));
    assert!(ui.contains("if self.notes_ui.data.import.is_some() || self.tasks_ui.data.detail.editor.is_some() { return; }"));
}

#[test]
fn edited_text_round_trip_and_multiple_sources_preserve_existing_content() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let mut note = PersonalNote::new("1001")?;
    note.body = "Đã có".into();
    note.archived = true;
    let mut import = MessageImport::new("1001", "thread-a", &message(), false)?;
    import.text = "Đã sửa trước khi lưu".into();
    import.apply(&mut note)?;
    assert_eq!(note.body, "Đã có\n\nĐã sửa trước khi lưu");
    let first = note.source.clone();
    let mut other = message();
    other.id = "msg-2".into();
    let second = MessageImport::new("1001", "thread-b", &other, false)?;
    second.apply(&mut note)?;
    assert_eq!(note.source, first);
    assert!(
        matches!(&note.attachments[..], [NoteAttachment::Conversation { source }] if source.thread_id == "thread-b")
    );
    let saved = notes.save(&note, 1)?;
    assert!(saved.archived);
    assert_eq!(
        notes.load(saved.id.ok_or_else(|| anyhow::anyhow!("missing id"))?)?,
        Some(saved)
    );
    assert!(PersonalNotes::new(&db.conn, "1002")?
        .list(zalo_rust::personal_notes::NoteView::All, "", &[])?
        .is_empty());
    Ok(())
}

#[test]
fn file_import_contains_only_reference_and_name_even_with_expired_url() -> Result<()> {
    let mut file = message();
    file.kind = MessageKind::File;
    file.link_title = Some("Báo cáo.pdf".into());
    file.link_url = Some("https://example.invalid/expired-token".into());
    file.text = "raw remote file payload".into();
    let import = MessageImport::new("1001", "thread-a", &file, true)?;
    assert!(import.text.is_empty());
    let mut note = PersonalNote::new("1001")?;
    import.apply(&mut note)?;
    import.apply(&mut note)?;
    assert_eq!(note.attachments.len(), 1);
    let encoded = serde_json::to_string(&note.attachments)?;
    assert!(encoded.contains("Báo cáo.pdf"));
    assert!(!encoded.contains("expired-token"));
    assert!(!encoded.contains("payload"));
    assert!(note.body.is_empty());
    assert!(note.source.is_none());
    Ok(())
}

#[test]
fn account_and_trash_rejection_leave_target_untouched() -> Result<()> {
    let import = MessageImport::new("1001", "thread-a", &message(), false)?;
    let mut other = PersonalNote::new("1002")?;
    let original = other.clone();
    assert!(import.apply(&mut other).is_err());
    assert_eq!(other, original);
    let mut trash = PersonalNote::new("1001")?;
    trash.deleted_at_ms = Some(1);
    let original = trash.clone();
    assert!(import.apply(&mut trash).is_err());
    assert_eq!(trash, original);
    Ok(())
}

#[test]
fn recalled_vanished_and_missing_ids_reject_but_client_id_is_usable() -> Result<()> {
    for text in [
        zalo_rust::chat::VANISH_EXPIRED_TEXT,
        "[Tin nhắn đã thu hồi]",
        "[Đã thu hồi] cũ",
    ] {
        let m = ChatMessage {
            text: text.into(),
            ..message()
        };
        assert!(unavailable(&m));
        assert!(MessageImport::new("1001", "thread-a", &m, false).is_err());
    }
    let mut m = message();
    m.kind = MessageKind::Recall;
    assert!(MessageImport::new("1001", "thread-a", &m, false).is_err());
    m.kind = MessageKind::Text;
    m.id = "000".into();
    assert!(MessageImport::new("1001", "thread-a", &m, false).is_err());
    m.client_message_id = "client-1".into();
    let import = MessageImport::new("1001", "thread-a", &m, false)?;
    assert_eq!(import.source.message_id, "client-1");
    assert_eq!(
        zalo_rust::message_navigation::unique_reference_index(&[m], &import.source.message_id),
        Some(0)
    );
    Ok(())
}

#[test]
fn failed_commit_retains_edited_import_then_retry_saves_once() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let mut draft = NoteDraft::new(PersonalNote::new("1001")?);
    let import = MessageImport::new("1001", "thread-a", &message(), false)?;
    import.apply(&mut draft.note)?;
    draft.changed(100);
    let original = draft.note.clone();
    db.conn.execute_batch("CREATE TRIGGER fail_import BEFORE INSERT ON personal_notes BEGIN SELECT RAISE(ABORT, 'fake write failure'); END;")?;
    assert!(draft.flush("1001", |note| notes.save(note, 1)).is_err());
    assert_eq!(draft.note, original);
    assert!(draft.dirty);
    assert!(!draft.due(10_000));
    db.conn.execute_batch("DROP TRIGGER fail_import;")?;
    draft.flush("1001", |note| notes.save(note, 2))?;
    assert!(!draft.dirty);
    let loaded = notes.list(zalo_rust::personal_notes::NoteView::All, "", &[])?;
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].body, original.body);
    assert_eq!(loaded[0].source, original.source);
    Ok(())
}
