use anyhow::Result;
use zalo_rust::{
    labels::{LabelTarget, Labels},
    personal_notes::{
        self, ChecklistItem, MessageSource, NoteAttachment, NoteColor, NoteReminder, NoteRepeat,
        NoteView, PersonalNote, PersonalNotes,
    },
    store::MessageStore,
};

fn id(note: &PersonalNote) -> Result<i64> {
    note.id
        .ok_or_else(|| anyhow::anyhow!("missing test note id"))
}

fn source() -> MessageSource {
    MessageSource {
        thread_id: "thread1".into(),
        message_id: "message1".into(),
        file_id: Some("file1".into()),
        display_name: "Tài liệu.pdf".into(),
    }
}

#[test]
fn round_trip_preserves_order_metadata_sources_and_shared_labels() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let labels = Labels::new(&db.conn, "1001")?;
    let a = labels.create("Dự án", [1, 2, 3])?;
    let b = labels.create("Gia đình", [4, 5, 6])?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let mut draft = PersonalNote::new("1001")?;
    draft.title = "Ghi chú tiếng Việt".into();
    draft.body = "Nội dung\nxuống dòng".into();
    draft.checklist = vec![
        ChecklistItem {
            text: "Việc hai".into(),
            checked: true,
        },
        ChecklistItem {
            text: "Việc một".into(),
            checked: false,
        },
    ];
    draft.color = NoteColor::Purple;
    draft.pinned = true;
    draft.archived = true;
    draft.reminder = Some(NoteReminder {
        due_at_ms: 5000,
        repeat: NoteRepeat::Weekly,
        last_delivered_at_ms: Some(50),
    });
    draft.source = Some(source());
    draft.attachments = vec![
        NoteAttachment::LocalCopy {
            relative_path: "images/a.png".into(),
            display_name: "Ảnh.png".into(),
            is_image: true,
        },
        NoteAttachment::Conversation { source: source() },
    ];
    draft.label_ids = vec![b, a, a];
    let saved = notes.save(&draft, 100)?;
    assert_eq!(draft.id, None);
    assert_eq!(saved.label_ids, vec![a, b]);
    // Recreate the facade on the same in-memory database, without a disk/session read.
    let reopened = PersonalNotes::new(&db.conn, "1001")?;
    assert_eq!(reopened.load(id(&saved)?)?, Some(saved.clone()));
    labels.edit(a, "Tên mới", [10, 20, 30])?;
    assert_eq!(
        reopened.load(id(&saved)?)?.map(|n| n.label_ids),
        Some(vec![a, b])
    );
    labels.delete(a)?;
    let mut expected = saved;
    expected.label_ids = vec![b];
    assert_eq!(reopened.load(id(&expected)?)?, Some(expected));
    Ok(())
}

#[test]
fn account_and_group_note_storage_are_separate() -> Result<()> {
    let mut db = MessageStore::open(":memory:")?;
    db.set_group_note("group1", "keep group content", 1)?;
    let first = PersonalNotes::new(&db.conn, "1001")?;
    let second = PersonalNotes::new(&db.conn, "2002")?;
    let saved = first.save(&PersonalNote::new("1001")?, 1)?;
    assert!(second.load(id(&saved)?)?.is_none());
    assert!(second.list(NoteView::All, "", &[])?.is_empty());
    assert!(second.save(&saved, 2).is_err());
    assert!(second
        .delete_permanently(id(&saved)?, saved.revision)
        .is_err());
    let foreign = Labels::new(&db.conn, "2002")?.create("Riêng", [1, 2, 3])?;
    let mut bad = saved.clone();
    bad.label_ids = vec![foreign];
    assert!(first.save(&bad, 2).is_err());
    assert_eq!(first.load(id(&saved)?)?, Some(saved));
    assert_eq!(db.get_group_note("group1"), "keep group content");
    assert!(PersonalNote::new("../invalid").is_err());
    assert!(PersonalNotes::new(&db.conn, "").is_err());
    Ok(())
}

#[test]
fn failure_after_content_write_rolls_back_note_attachments_and_labels_and_can_retry() -> Result<()>
{
    let db = MessageStore::open(":memory:")?;
    let labels = Labels::new(&db.conn, "1001")?;
    let a = labels.create("A", [1, 2, 3])?;
    let b = labels.create("B", [4, 5, 6])?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let mut draft = PersonalNote::new("1001")?;
    draft.title = "Old".into();
    draft.label_ids = vec![a];
    draft.attachments = vec![NoteAttachment::Conversation { source: source() }];
    let saved = notes.save(&draft, 1)?;
    let mut edit = saved.clone();
    edit.title = "Unsaved".into();
    edit.attachments.clear();
    edit.label_ids = vec![b];
    let before = edit.clone();
    db.conn.execute_batch(
        "CREATE TRIGGER fail_note_labels BEFORE INSERT ON shared_label_links
        WHEN NEW.target_kind='note' BEGIN SELECT RAISE(ABORT,'injected failure'); END;",
    )?;
    assert!(notes.save(&edit, 2).is_err());
    assert_eq!(edit, before);
    assert_eq!(notes.load(id(&saved)?)?, Some(saved));
    let mut new_draft = PersonalNote::new("1001")?;
    new_draft.label_ids = vec![b];
    assert!(notes.save(&new_draft, 3).is_err());
    assert_eq!(notes.list(NoteView::All, "", &[])?.len(), 1);
    db.conn.execute_batch("DROP TRIGGER fail_note_labels")?;
    let retried = notes.save(&edit, 4)?;
    assert_eq!(retried.title, "Unsaved");
    assert_eq!(retried.revision, 2);
    assert_eq!(notes.load(id(&retried)?)?, Some(retried));
    Ok(())
}

#[test]
fn attachment_failure_rolls_back_new_and_existing_notes() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let saved = notes.save(&PersonalNote::new("1001")?, 1)?;
    db.conn.execute_batch(
        "CREATE TRIGGER fail_note_file BEFORE INSERT ON personal_note_attachments
        BEGIN SELECT RAISE(ABORT,'injected attachment failure'); END;",
    )?;
    for mut draft in [saved.clone(), PersonalNote::new("1001")?] {
        draft.title = "Must roll back".into();
        draft
            .attachments
            .push(NoteAttachment::Conversation { source: source() });
        assert!(notes.save(&draft, 2).is_err());
    }
    assert_eq!(notes.load(id(&saved)?)?, Some(saved));
    assert_eq!(notes.list(NoteView::All, "", &[])?.len(), 1);
    Ok(())
}

#[test]
fn stale_snapshots_cannot_overwrite_new_content_or_delete_restored_notes() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let first = notes.save(&PersonalNote::new("1001")?, 10)?;
    let mut edit = first.clone();
    edit.body = "New body".into();
    edit.created_at_ms = 9999;
    let latest = notes.save(&edit, 5)?;
    assert_eq!(latest.created_at_ms, 10);
    assert_eq!(latest.updated_at_ms, 10);
    assert!(notes.save(&first, 20).is_err());
    assert!(notes
        .delete_permanently(id(&latest)?, latest.revision)
        .is_err());
    edit = latest;
    edit.deleted_at_ms = Some(20);
    let trashed = notes.save(&edit, 20)?;
    let mut restored = trashed.clone();
    restored.deleted_at_ms = None;
    let restored = notes.save(&restored, 30)?;
    assert!(notes
        .delete_permanently(id(&trashed)?, trashed.revision)
        .is_err());
    assert_eq!(notes.load(id(&restored)?)?, Some(restored));
    Ok(())
}

#[test]
fn board_search_labels_or_pinning_and_views() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let labels = Labels::new(&db.conn, "1001")?;
    let a = labels.create("A", [1, 2, 3])?;
    let b = labels.create("B", [4, 5, 6])?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let mut draft = PersonalNote::new("1001")?;
    draft.title = "TIẾNG VIỆT".into();
    draft.label_ids = vec![a];
    draft.pinned = true;
    let pinned = notes.save(&draft, 1)?;
    draft.pinned = false;
    draft.title = "Other".into();
    draft.body = "TÌM NỘI DUNG".into();
    draft.label_ids = vec![b];
    let recent = notes.save(&draft, 20)?;
    let all = notes.list(NoteView::All, "", &[])?;
    assert_eq!(
        all.iter().map(|n| n.id).collect::<Vec<_>>(),
        vec![pinned.id, recent.id]
    );
    assert_eq!(
        notes.list(NoteView::All, "tiếng việt", &[a, b])?,
        vec![pinned]
    );
    assert_eq!(
        notes.list(NoteView::All, "tìm nội dung", &[a, b])?,
        vec![recent]
    );
    assert!(notes.list(NoteView::All, "", &[9999])?.is_empty());
    draft.archived = true;
    let archived = notes.save(&draft, 30)?;
    draft.archived = false;
    draft.deleted_at_ms = Some(40);
    let trashed = notes.save(&draft, 40)?;
    assert_eq!(notes.list(NoteView::Archive, "", &[])?, vec![archived]);
    assert_eq!(notes.list(NoteView::Trash, "", &[])?, vec![trashed]);
    assert_eq!(notes.list(NoteView::All, "", &[])?.len(), 2);
    Ok(())
}

#[test]
fn archive_keeps_reminder_trash_cancels_restore_does_not_resurrect_it() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    for repeat in [NoteRepeat::Once, NoteRepeat::Daily, NoteRepeat::Weekly] {
        let mut draft = PersonalNote::new("1001")?;
        draft.reminder = Some(NoteReminder {
            due_at_ms: 100,
            repeat,
            last_delivered_at_ms: None,
        });
        draft.archived = true;
        let mut saved = notes.save(&draft, 1)?;
        assert_eq!(saved.reminder, draft.reminder);
        saved.deleted_at_ms = Some(2);
        saved = notes.save(&saved, 2)?;
        assert!(saved.reminder.is_none());
        saved.deleted_at_ms = None;
        saved = notes.save(&saved, 3)?;
        assert!(saved.reminder.is_none());
        assert!(saved.archived);
    }
    Ok(())
}

#[test]
fn permanent_delete_is_atomic_and_only_removes_its_own_links() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let labels = Labels::new(&db.conn, "1001")?;
    let label = labels.create("Keep", [1, 2, 3])?;
    let mut draft = PersonalNote::new("1001")?;
    draft.deleted_at_ms = Some(1);
    draft.label_ids = vec![label];
    draft.attachments = vec![NoteAttachment::Conversation { source: source() }];
    let saved = notes.save(&draft, 1)?;
    let other = notes.save(&draft, 2)?;
    labels.set_link(LabelTarget::Thread, "t1", label, true)?;
    db.conn.execute_batch(
        "CREATE TRIGGER fail_delete_note_link BEFORE DELETE ON shared_label_links
        WHEN OLD.target_kind='note' BEGIN SELECT RAISE(ABORT,'injected delete failure'); END;",
    )?;
    assert!(notes
        .delete_permanently(id(&saved)?, saved.revision)
        .is_err());
    assert_eq!(notes.load(id(&saved)?)?, Some(saved.clone()));
    db.conn
        .execute_batch("DROP TRIGGER fail_delete_note_link")?;
    notes.delete_permanently(id(&saved)?, saved.revision)?;
    assert!(notes.load(id(&saved)?)?.is_none());
    assert_eq!(notes.load(id(&other)?)?, Some(other));
    assert_eq!(labels.list()?.len(), 1);
    assert_eq!(labels.links(LabelTarget::Thread)?["t1"], vec![label]);
    assert!(!labels
        .links(LabelTarget::Note)?
        .contains_key(&id(&saved)?.to_string()));
    Ok(())
}

#[test]
fn attachment_validation_rejects_external_paths_and_untyped_payloads() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    for path in [
        "../original.png",
        "C:\\original.png",
        "/original.png",
        "a\\..\\b",
        "https://tmp/x",
        "a//b",
        "",
    ] {
        let mut draft = PersonalNote::new("1001")?;
        draft.attachments = vec![NoteAttachment::LocalCopy {
            relative_path: path.into(),
            display_name: "File".into(),
            is_image: false,
        }];
        assert!(notes.save(&draft, 1).is_err(), "accepted {path}");
    }
    assert!(serde_json::from_str::<MessageSource>(
        r#"{"thread_id":"t","message_id":"m",
        "file_id":null,"display_name":"F","url":"https://temporary"}"#
    )
    .is_err());
    let mut draft = PersonalNote::new("1001")?;
    let mut bad_source = source();
    bad_source.message_id.clear();
    draft.source = Some(bad_source);
    assert!(notes.save(&draft, 1).is_err());
    assert!(notes.list(NoteView::All, "", &[])?.is_empty());
    Ok(())
}

#[test]
fn schema_is_idempotent_and_initialized_before_current_version_fast_path() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let saved = notes.save(&PersonalNote::new("1001")?, 1)?;
    personal_notes::ensure_schema(&db.conn)?;
    personal_notes::ensure_schema(&db.conn)?;
    assert_eq!(notes.load(id(&saved)?)?, Some(saved));
    // P3: the notes schema is part of the `user_version` ladder. A database left at the previous
    // version without the notes tables gets them before the current-version fast path applies.
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("v9.db");
    let name = path.to_str().ok_or_else(|| anyhow::anyhow!("path"))?;
    drop(MessageStore::open(name)?);
    {
        let conn = rusqlite::Connection::open(&path)?;
        conn.execute_batch(
            "DROP TABLE personal_note_stickies; DROP TABLE personal_note_reminder_deliveries;
             DROP TABLE personal_note_attachments; DROP TABLE personal_notes;
             PRAGMA user_version = 9;",
        )?;
    }
    let upgraded = MessageStore::open(name)?;
    let notes = PersonalNotes::new(&upgraded.conn, "1001")?;
    let saved = notes.save(&PersonalNote::new("1001")?, 1)?;
    assert_eq!(notes.load(id(&saved)?)?, Some(saved));
    Ok(())
}
