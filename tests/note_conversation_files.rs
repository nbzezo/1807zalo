use anyhow::Result;
use zalo_rust::{
    chat::{ChatMessage, Thread},
    message_model::MessageKind,
    note_message::ConversationFiles,
    personal_notes::{NoteAttachment, PersonalNote, PersonalNotes},
    store::MessageStore,
};

fn thread() -> Thread {
    Thread {
        id: "thread-a".into(),
        name: "Nhóm tài liệu".into(),
        messages: vec![ChatMessage {
            id: "file-1".into(),
            kind: MessageKind::File,
            text: "payload must stay out of notes".into(),
            link_title: Some("Báo cáo THÁNG.pdf".into()),
            link_url: Some("https://example.invalid/temporary-secret".into()),
            ..Default::default()
        }],
        ..Default::default()
    }
}

#[test]
fn select_search_and_save_only_reference_preserves_existing_draft() -> Result<()> {
    let threads = vec![thread()];
    let files = ConversationFiles::new("1001", 7, &threads);
    assert_eq!(
        files.threads,
        vec![("thread-a".into(), "Nhóm tài liệu".into())]
    );
    assert_eq!(files.matches("thread-a", "  tháng  ").len(), 1);
    assert!(files.matches("other", "").is_empty());
    let source = files.matches("thread-a", "")[0];
    let mut note = PersonalNote::new("1001")?;
    note.title = "Bản đang sửa".into();
    note.body = "Nội dung giữ nguyên".into();
    note.archived = true;
    files.attach(&mut note, 7, &threads, source)?;
    files.attach(&mut note, 7, &threads, source)?;
    assert_eq!(note.attachments.len(), 1);
    assert!(note.source.is_none());
    assert_eq!(note.body, "Nội dung giữ nguyên");
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let saved = notes.save(&note, 1)?;
    let loaded = notes
        .load(saved.id.ok_or_else(|| anyhow::anyhow!("missing ID"))?)?
        .ok_or_else(|| anyhow::anyhow!("missing note"))?;
    assert_eq!(loaded.title, note.title);
    assert!(loaded.archived);
    assert_eq!(loaded.attachments, note.attachments);
    let metadata = serde_json::to_string(&loaded.attachments)?;
    assert!(!metadata.contains("temporary-secret"));
    assert!(!metadata.contains("payload"));
    assert!(metadata.contains("file-1"));
    Ok(())
}

#[test]
fn stale_owner_nonce_trash_and_forged_source_never_mutate() -> Result<()> {
    let threads = vec![thread()];
    let files = ConversationFiles::new("1001", 7, &threads);
    let source = files.matches("thread-a", "")[0];
    let mut note = PersonalNote::new("1002")?;
    let before = note.clone();
    assert!(files.attach(&mut note, 7, &threads, source).is_err());
    assert_eq!(note, before);
    note = PersonalNote::new("1001")?;
    let before = note.clone();
    assert!(files.attach(&mut note, 8, &threads, source).is_err());
    let mut forged = source.clone();
    forged.message_id = "unlisted".into();
    assert!(files.attach(&mut note, 7, &threads, &forged).is_err());
    assert_eq!(note, before);
    note.deleted_at_ms = Some(1);
    let before = note.clone();
    assert!(files.attach(&mut note, 7, &threads, source).is_err());
    assert_eq!(note, before);
    Ok(())
}

#[test]
fn live_recall_missing_duplicate_and_changed_type_are_revalidated() -> Result<()> {
    let mut threads = vec![thread()];
    let files = ConversationFiles::new("1001", 7, &threads);
    let source = files.matches("thread-a", "")[0];
    let mut note = PersonalNote::new("1001")?;
    let before = note.clone();
    threads[0].messages[0].kind = MessageKind::Recall;
    assert!(files.attach(&mut note, 7, &threads, source).is_err());
    threads[0].messages[0].kind = MessageKind::Text;
    assert!(files.attach(&mut note, 7, &threads, source).is_err());
    threads[0] = thread();
    let duplicate = threads[0].messages[0].clone();
    threads[0].messages.push(duplicate);
    assert!(files.attach(&mut note, 7, &threads, source).is_err());
    threads[0].messages.clear();
    assert!(files.attach(&mut note, 7, &threads, source).is_err());
    assert!(files.attach(&mut note, 7, &[], source).is_err());
    assert_eq!(note, before);
    Ok(())
}

#[test]
fn snapshot_excludes_recalled_text_and_keeps_photo_voice_client_references() -> Result<()> {
    let mut thread = thread();
    let base = thread.messages[0].clone();
    for (id, kind) in [
        ("photo", MessageKind::Photo),
        ("voice", MessageKind::Voice),
        ("text", MessageKind::Text),
        ("recall", MessageKind::Recall),
    ] {
        thread.messages.push(ChatMessage {
            id: id.into(),
            kind,
            ..base.clone()
        });
    }
    thread.messages.push(ChatMessage {
        id: "000".into(),
        client_message_id: "client-file".into(),
        ..base
    });
    let threads = vec![thread];
    let files = ConversationFiles::new("1001", 1, &threads);
    assert_eq!(files.sources.len(), 4);
    let client = files
        .sources
        .iter()
        .find(|s| s.message_id == "client-file")
        .ok_or_else(|| anyhow::anyhow!("missing client ref"))?;
    let mut note = PersonalNote::new("1001")?;
    files.attach(&mut note, 1, &threads, client)?;
    assert!(
        matches!(&note.attachments[0], NoteAttachment::Conversation { source } if source.message_id == "client-file")
    );
    Ok(())
}

#[test]
fn failed_save_keeps_selected_reference_for_retry_without_duplicate_note() -> Result<()> {
    let threads = vec![thread()];
    let files = ConversationFiles::new("1001", 1, &threads);
    let mut note = PersonalNote::new("1001")?;
    files.attach(&mut note, 1, &threads, &files.sources[0])?;
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    db.conn.execute_batch("CREATE TRIGGER reject_note_file BEFORE INSERT ON personal_note_attachments BEGIN SELECT RAISE(ABORT, 'fake write failure'); END;")?;
    let before = note.clone();
    assert!(notes.save(&note, 1).is_err());
    assert_eq!(note, before);
    assert!(notes
        .list(zalo_rust::personal_notes::NoteView::All, "", &[])?
        .is_empty());
    db.conn.execute_batch("DROP TRIGGER reject_note_file;")?;
    let saved = notes.save(&note, 2)?;
    assert_eq!(saved.attachments, before.attachments);
    assert_eq!(
        notes
            .list(zalo_rust::personal_notes::NoteView::All, "", &[])?
            .len(),
        1
    );
    Ok(())
}

#[test]
fn gui_chooser_owns_input_and_uses_existing_draft_autosave() {
    let ui = include_str!("../src/gui/personal_notes.rs");
    let editor = ui
        .split("fn render_note_editor(")
        .nth(1)
        .unwrap_or_default();
    assert!(editor
        .split("self.handle_note_file_input(ctx)")
        .next()
        .unwrap_or_default()
        .contains("self.notes_ui.data.chooser.is_some()"));
    let chooser = ui
        .split("fn render_note_file_chooser(")
        .nth(1)
        .unwrap_or_default()
        .split("fn render_note_editor(")
        .next()
        .unwrap_or_default();
    assert!(chooser.contains("if !self.file_chooser_current(&chooser) {"));
    assert!(ui.contains("!self.lock.locked && self.notes_ui.data.editor.is_current(&self.note_viewer(), &chooser.account, chooser.nonce)"));
    let receiver = ui
        .split("fn accept_note_history(")
        .nth(1)
        .unwrap_or_default()
        .split("fn note_history_catalog(")
        .next()
        .unwrap_or_default();
    assert!(receiver.contains("selection.validate_live("));
    assert!(receiver.contains("self.notes_ui.data.attach_history("));
    assert!(receiver.contains("if !self.notes_ui.data.accepts_history(&request, &self.user_uin) { return; }"));
    assert!(!receiver.contains("MessageStore::open"));
    let worker = include_str!("../src/app_core/worker.rs");
    let history = worker
        .split("WorkerCmd::NoteHistory { request, job } =>")
        .nth(1)
        .unwrap_or_default()
        .split("WorkerCmd::LoadNoteImage")
        .next()
        .unwrap_or_default();
    assert!(history.contains("request.permit.run("));
    assert!(history.contains("MessageStore::open_for_backup_account(&read_request.account)"));
    assert!(chooser.contains("page.next.is_some()"));
    assert!(chooser.contains("Tìm tiếp"));
    assert!(chooser.contains("history_work.cancel()"));
    assert!(chooser.contains("self.return_from_file_chooser(ctx)"));
    assert!(chooser.contains("matches[range]"));
    assert!(!chooser.contains("MessageStore::open"));
}
