#[path = "support/real_temp.rs"]
mod real_temp;

use anyhow::{Context, Result};
use std::{
    fs,
    path::{Path, PathBuf},
};
use zalo_rust::{
    note_files::NoteFiles,
    personal_notes::{NoteAttachment, PersonalNote, PersonalNotes},
    store::MessageStore,
};

struct Workspace(PathBuf);
impl Workspace {
    fn new() -> Result<Self> {
        let mut bytes = [0_u8; 16];
        getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("test randomness"))?;
        let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let root = real_temp::real_temp_dir().join(format!("zalo-note-files-{id}"));
        fs::create_dir(&root)?;
        fs::create_dir(root.join("accounts"))?;
        Ok(Self(root))
    }
    fn files(&self, account: &str) -> Result<NoteFiles> {
        NoteFiles::new(&self.0.join("accounts"), account)
    }
    fn source(&self) -> Result<PathBuf> {
        let path = self.0.join("Tài liệu.txt");
        fs::write(&path, "Nội dung tiếng Việt")?;
        Ok(path)
    }
}
impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn relative(attachment: &NoteAttachment) -> &str {
    match attachment {
        NoteAttachment::LocalCopy { relative_path, .. } => relative_path,
        _ => "",
    }
}

#[test]
fn task_reference_protects_owned_copy_until_task_removal_commits() -> Result<()> {
    use zalo_rust::personal_tasks::{PersonalTask, PersonalTasks, TaskKind};
    let workspace = Workspace::new()?;
    let files = workspace.files("1001")?;
    let source = workspace.source()?;
    let attachment = files.copy_from(&source, false)?;
    let copied = files.resolve(relative(&attachment))?;
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let tasks = PersonalTasks::new(&db.conn, "1001")?;
    let mut task = PersonalTask::new("1001", TaskKind::Work)?;
    task.content.title = "Giữ tệp".into();
    task.attachments.push(attachment.clone());
    let mut saved = tasks.save(&task, 1)?;
    let candidates = [attachment];
    assert!(files.cleanup_candidates(&notes, &candidates)?.is_empty());
    assert!(copied.exists());
    saved.attachments.clear();
    db.conn.execute_batch("CREATE TRIGGER fail_task_save BEFORE UPDATE ON personal_tasks BEGIN SELECT RAISE(ABORT,'fixture'); END;")?;
    assert!(tasks.save(&saved, 2).is_err());
    assert!(files.cleanup_candidates(&notes, &candidates)?.is_empty());
    assert!(copied.exists());
    db.conn.execute_batch("DROP TRIGGER fail_task_save")?;
    tasks.save(&saved, 3)?;
    assert!(files.cleanup_candidates(&notes, &candidates)?.is_empty());
    assert!(!copied.exists());
    assert_eq!(std::fs::read_to_string(&source)?, "Nội dung tiếng Việt");
    Ok(())
}

#[test]
fn text_only_draft_does_not_need_or_create_a_file_root() -> Result<()> {
    use zalo_rust::note_draft::NoteDraft;
    let workspace = Workspace::new()?;
    let missing = workspace.0.join("not-created");
    let store = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&store.conn, "1001")?;
    let mut draft = NoteDraft::new(PersonalNote::new("1001")?);
    draft.note.body = "Chỉ có văn bản".into();
    draft.changed(1);
    draft.flush_with_files("1001", &notes, &missing, 2)?;
    assert!(draft.note.id.is_some());
    assert!(draft.cleanup_warning.is_none());
    assert!(!missing.exists());
    Ok(())
}

#[test]
fn draft_removed_before_first_save_waits_for_commit_and_retries() -> Result<()> {
    use zalo_rust::note_draft::NoteDraft;
    let workspace = Workspace::new()?;
    let files = workspace.files("1001")?;
    let source = workspace.source()?;
    let copy = files.copy_from(&source, false)?;
    let path = files.resolve(relative(&copy))?;
    let store = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&store.conn, "1001")?;
    let mut draft = NoteDraft::new(PersonalNote::new("1001")?);
    draft.add_attachment(copy, 1);
    draft.note.attachments.clear();
    draft.note.label_ids.push(999999);
    assert!(draft
        .flush_with_files("1001", &notes, &workspace.0.join("accounts"), 10)
        .is_err());
    assert!(path.exists());
    assert!(draft.dirty);
    assert!(draft.note.id.is_none());
    draft.cleanup_files(&notes, &workspace.0.join("accounts"));
    assert!(path.exists());
    draft.note.label_ids.clear();
    draft.changed(2);
    draft.flush_with_files("1001", &notes, &workspace.0.join("accounts"), 11)?;
    assert!(!draft.dirty);
    assert!(!path.exists());
    assert!(source.exists());
    assert!(draft.cleanup_warning.is_none());
    Ok(())
}

#[test]
fn discard_draft_retains_persisted_and_other_live_draft_copies() -> Result<()> {
    use zalo_rust::note_draft::NoteDraft;
    let workspace = Workspace::new()?;
    let files = workspace.files("1001")?;
    let source = workspace.source()?;
    let persisted = files.copy_from(&source, false)?;
    let added = files.copy_from(&source, false)?;
    let other = files.copy_from(&source, false)?;
    let store = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&store.conn, "1001")?;
    let mut note = PersonalNote::new("1001")?;
    note.attachments.push(persisted.clone());
    let mut draft = NoteDraft::new(notes.save(&note, 1)?);
    draft.add_attachment(added.clone(), 2);
    draft.note.attachments.clear();
    draft.discard_files(&notes, &workspace.0.join("accounts"));
    assert!(files.resolve(relative(&persisted)).is_ok());
    assert!(files.resolve(relative(&added)).is_err());
    assert!(files.resolve(relative(&other)).is_ok());
    assert!(source.exists());
    Ok(())
}

#[test]
fn cleanup_warning_keeps_committed_revision_and_can_retry_without_save() -> Result<()> {
    use zalo_rust::note_draft::NoteDraft;
    let workspace = Workspace::new()?;
    let files = workspace.files("1001")?;
    let source = workspace.source()?;
    let copy = files.copy_from(&source, false)?;
    let path = files.resolve(relative(&copy))?;
    let store = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&store.conn, "1001")?;
    let mut draft = NoteDraft::new(PersonalNote::new("1001")?);
    draft.add_attachment(copy, 1);
    draft.flush_with_files("1001", &notes, &workspace.0.join("accounts"), 10)?;
    let revision = draft.note.revision;
    draft.note.attachments.clear();
    draft.changed(2);
    fs::remove_file(&path)?;
    fs::create_dir(&path)?;
    draft.flush_with_files("1001", &notes, &workspace.0.join("accounts"), 11)?;
    assert!(draft.note.revision > revision);
    assert!(!draft.dirty);
    assert!(draft.error.is_none());
    assert!(draft.cleanup_warning.is_some());
    let committed = draft.note.clone();
    fs::remove_dir(&path)?;
    draft.cleanup_files(&notes, &workspace.0.join("accounts"));
    assert!(draft.cleanup_warning.is_none());
    assert_eq!(draft.note, committed);
    assert_eq!(
        notes.load(committed.id.context("saved id")?)?,
        Some(committed)
    );
    Ok(())
}

#[test]
fn copies_survive_original_move_and_are_account_owned() -> Result<()> {
    let workspace = Workspace::new()?;
    let source = workspace.source()?;
    let files = workspace.files("1001")?;
    let attachment = files.copy_from(&source, false)?;
    let json = serde_json::to_string(&attachment)?;
    assert!(!json.contains(&source.to_string_lossy().to_string()));
    assert!(!Path::new(relative(&attachment)).is_absolute());
    fs::rename(&source, workspace.0.join("moved.txt"))?;
    assert_eq!(
        fs::read_to_string(files.resolve(relative(&attachment))?)?,
        "Nội dung tiếng Việt"
    );
    assert!(workspace
        .files("1002")?
        .resolve(relative(&attachment))
        .is_err());
    assert!(NoteFiles::new(&workspace.0, "../1001").is_err());
    Ok(())
}

#[test]
fn failed_save_retains_copies_and_retry_cleans_only_after_commit() -> Result<()> {
    let workspace = Workspace::new()?;
    let files = workspace.files("1001")?;
    let source = workspace.source()?;
    let old = files.copy_from(&source, false)?;
    let new = files.copy_from(&source, false)?;
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let mut draft = PersonalNote::new("1001")?;
    draft.attachments.push(old.clone());
    let saved = files.save(&notes, &draft, 1)?.committed;
    let mut edit = saved.clone();
    edit.attachments = vec![new.clone()];
    edit.label_ids = vec![i64::MAX];
    assert!(files.save(&notes, &edit, 2).is_err());
    assert!(files.resolve(relative(&old)).is_ok());
    assert!(files.resolve(relative(&new)).is_ok());
    assert_eq!(notes.load(saved.id.context("id")?)?.context("note")?, saved);
    edit.label_ids.clear();
    let result = files.save(&notes, &edit, 3)?;
    assert!(result.cleanup_errors.is_empty());
    assert!(files.resolve(relative(&old)).is_err());
    assert!(files.resolve(relative(&new)).is_ok());
    assert!(source.is_file());
    Ok(())
}

#[test]
fn archive_trash_and_shared_references_survive_until_last_commit() -> Result<()> {
    let workspace = Workspace::new()?;
    let files = workspace.files("1001")?;
    let attachment = files.copy_from(&workspace.source()?, false)?;
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let mut draft = PersonalNote::new("1001")?;
    draft.attachments.push(attachment.clone());
    let mut first = files.save(&notes, &draft, 1)?.committed;
    draft.archived = true;
    let mut second = files.save(&notes, &draft, 2)?.committed;
    first.attachments.clear();
    files.save(&notes, &first, 3)?;
    assert!(files.resolve(relative(&attachment)).is_ok());
    second.deleted_at_ms = Some(4);
    second = files.save(&notes, &second, 4)?.committed;
    assert!(files.resolve(relative(&attachment)).is_ok());
    let id = second.id.context("id")?;
    assert!(files
        .delete_permanently(&notes, id, second.revision - 1)
        .is_err());
    assert!(files.resolve(relative(&attachment)).is_ok());
    let result = files.delete_permanently(&notes, id, second.revision)?;
    assert!(result.cleanup_errors.is_empty());
    assert!(files.resolve(relative(&attachment)).is_err());
    Ok(())
}

#[test]
fn cleanup_refuses_transactions_other_accounts_and_malicious_names() -> Result<()> {
    let workspace = Workspace::new()?;
    let source = workspace.source()?;
    let files = workspace.files("1001")?;
    let attachment = files.copy_from(&source, false)?;
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let other = PersonalNotes::new(&db.conn, "1002")?;
    assert!(files
        .cleanup_candidates(&other, std::slice::from_ref(&attachment))
        .is_err());
    db.conn.execute_batch("BEGIN")?;
    assert!(files
        .cleanup_candidates(&notes, std::slice::from_ref(&attachment))
        .is_err());
    assert!(files.save(&notes, &PersonalNote::new("1001")?, 1).is_err());
    db.conn.execute_batch("ROLLBACK")?;
    assert!(files.resolve(relative(&attachment)).is_ok());
    for path in [
        "../Tài liệu.txt",
        "C:\\file.txt",
        "/file",
        "a/b",
        "a\\b",
        "",
        "file:stream",
        "................................",
        "00000000000000000000000000000000.",
    ] {
        assert!(files.resolve(path).is_err(), "{path}");
        let candidate = NoteAttachment::LocalCopy {
            relative_path: path.into(),
            display_name: "x".into(),
            is_image: false,
        };
        assert_eq!(files.cleanup_candidates(&notes, &[candidate])?.len(), 1);
    }
    assert!(source.is_file());
    assert!(files
        .cleanup_candidates(&notes, std::slice::from_ref(&attachment))?
        .is_empty());
    assert!(files.cleanup_candidates(&notes, &[attachment])?.is_empty());
    Ok(())
}

#[test]
fn malformed_database_reference_blocks_cleanup_without_deleting() -> Result<()> {
    let workspace = Workspace::new()?;
    let files = workspace.files("1001")?;
    let attachment = files.copy_from(&workspace.source()?, false)?;
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let mut draft = PersonalNote::new("1001")?;
    draft.attachments.push(attachment.clone());
    let saved = notes.save(&draft, 1)?;
    db.conn.execute(
        "UPDATE personal_note_attachments SET payload_json='invalid'",
        [],
    )?;
    assert!(files
        .cleanup_candidates(&notes, std::slice::from_ref(&attachment))
        .is_err());
    assert!(files.resolve(relative(&attachment)).is_ok());
    // Cleanup errors after commit preserve success and the committed revision.
    db.conn.execute(
        "UPDATE personal_note_attachments SET payload_json=?1",
        [serde_json::to_string(&NoteAttachment::LocalCopy {
            relative_path: "legacy/file.txt".into(),
            display_name: "legacy".into(),
            is_image: false,
        })?],
    )?;
    let mut edit = saved;
    edit.attachments.clear();
    let result = files.save(&notes, &edit, 2)?;
    assert_eq!(result.cleanup_errors.len(), 1);
    assert_eq!(result.committed.revision, edit.revision + 1);
    Ok(())
}

#[test]
fn failed_delete_and_unrelated_unsaved_copies_are_retained() -> Result<()> {
    let workspace = Workspace::new()?;
    let files = workspace.files("1001")?;
    let source = workspace.source()?;
    let attachment = files.copy_from(&source, false)?;
    let unsaved = files.copy_from(&source, false)?;
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let mut draft = PersonalNote::new("1001")?;
    draft.attachments.push(attachment.clone());
    draft.deleted_at_ms = Some(1);
    let saved = files.save(&notes, &draft, 1)?.committed;
    let id = saved.id.context("id")?;
    db.conn.execute_batch("CREATE TRIGGER fail_note_delete BEFORE DELETE ON personal_notes BEGIN SELECT RAISE(ABORT, 'injected delete failure'); END")?;
    assert!(files
        .delete_permanently(&notes, id, saved.revision)
        .is_err());
    assert!(files.resolve(relative(&attachment)).is_ok());
    assert_eq!(notes.load(id)?.context("note")?, saved);
    db.conn.execute_batch("DROP TRIGGER fail_note_delete")?;
    files.delete_permanently(&notes, id, saved.revision)?;
    assert!(files.resolve(relative(&attachment)).is_err());
    assert!(files.resolve(relative(&unsaved)).is_ok());
    assert!(source.is_file());
    assert!(files.copy_from(&workspace.0, false).is_err());
    Ok(())
}

#[cfg(windows)]
#[test]
fn junction_roots_and_source_parents_are_rejected() -> Result<()> {
    use std::process::Command;
    let workspace = Workspace::new()?;
    let target = workspace.0.join("target");
    fs::create_dir(&target)?;
    fs::write(target.join("source.txt"), "keep original")?;
    let link = workspace.0.join("junction");
    let result = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&link)
        .arg(&target)
        .output()?;
    anyhow::ensure!(
        result.status.success(),
        "test junction creation failed: {} {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    let checked = (|| -> Result<()> {
        assert!(NoteFiles::new(&link, "1001").is_err());
        let files = workspace.files("1001")?;
        assert!(files.copy_from(&link.join("source.txt"), false).is_err());
        let attachment = files.copy_from(&target.join("source.txt"), false)?;
        let owned = files.resolve(relative(&attachment))?;
        fs::remove_file(&owned)?;
        let leaf_link = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&owned)
            .arg(&target)
            .output()?;
        anyhow::ensure!(
            leaf_link.status.success(),
            "test owned junction creation failed"
        );
        let db = MessageStore::open(":memory:")?;
        assert!(files.resolve(relative(&attachment)).is_err());
        assert_eq!(
            files
                .cleanup_candidates(&PersonalNotes::new(&db.conn, "1001")?, &[attachment])?
                .len(),
            1
        );
        fs::remove_dir(&owned)?;
        assert_eq!(
            fs::read_to_string(target.join("source.txt"))?,
            "keep original"
        );
        Ok(())
    })();
    fs::remove_dir(&link)?;
    checked
}

#[cfg(unix)]
#[test]
fn symlink_roots_sources_and_owned_leaves_are_rejected() -> Result<()> {
    use std::os::unix::fs::symlink;
    let workspace = Workspace::new()?;
    let source = workspace.source()?;
    let link = workspace.0.join("link");
    symlink(workspace.0.join("accounts"), &link)?;
    assert!(NoteFiles::new(&link, "1001").is_err());
    let files = workspace.files("1001")?;
    let source_link = workspace.0.join("source-link");
    symlink(&source, &source_link)?;
    assert!(files.copy_from(&source_link, false).is_err());
    let attachment = files.copy_from(&source, false)?;
    let owned = files.resolve(relative(&attachment))?;
    fs::remove_file(&owned)?;
    symlink(&source, &owned)?;
    assert!(files.resolve(relative(&attachment)).is_err());
    let db = MessageStore::open(":memory:")?;
    assert_eq!(
        files
            .cleanup_candidates(&PersonalNotes::new(&db.conn, "1001")?, &[attachment])?
            .len(),
        1
    );
    assert!(source.is_file());
    Ok(())
}
