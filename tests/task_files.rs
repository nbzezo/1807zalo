use anyhow::{Context, Result};
use std::{fs, path::PathBuf};
use zalo_rust::{
    note_files::NoteFiles,
    personal_notes::{NoteAttachment, PersonalNote, PersonalNotes},
    personal_tasks::{PersonalTask, PersonalTasks, TaskKind},
    store::MessageStore,
    task_editor::{TaskEditor, TaskRecovery},
};

struct Workspace(PathBuf);
impl Workspace {
    fn new() -> Result<Self> {
        let mut bytes = [0_u8; 16];
        getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("fixture randomness"))?;
        let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let root = std::env::temp_dir().join(format!("task-files-{id}"));
        fs::create_dir(&root)?;
        fs::create_dir(root.join("accounts"))?;
        Ok(Self(root))
    }
    fn files(&self) -> Result<NoteFiles> {
        NoteFiles::new(&self.0.join("accounts"), "1001")
    }
    fn copy(&self) -> Result<(NoteAttachment, PathBuf, PathBuf)> {
        let source = self.0.join("Tài liệu.txt");
        fs::write(&source, "Dữ liệu gốc")?;
        let files = self.files()?;
        let file = files.copy_from(&source, false)?;
        let NoteAttachment::LocalCopy { relative_path, .. } = &file else {
            anyhow::bail!("local copy");
        };
        Ok((file.clone(), files.resolve(relative_path)?, source))
    }
}
impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn task() -> Result<PersonalTask> {
    let mut task = PersonalTask::new("1001", TaskKind::Work)?;
    task.content.title = "Kiểm tra tệp".into();
    Ok(task)
}

#[test]
fn history_readback_attaches_to_task_without_payload_and_vetoes_changed_source() -> Result<()> {
    use zalo_rust::note_history::LocalFileSearch;
    let db = MessageStore::open(":memory:")?;
    db.conn.execute("INSERT INTO messages(msg_id,thread_id,sender_id,sender_name,text,msg_type,ts,is_outgoing,raw_json) VALUES('file','thread','sender','Tên','payload','share.file',9,0,?1)",
        [r#"{"link_title":"Báo cáo.pdf","link_url":"https://example.invalid/private"}"#])?;
    let page = LocalFileSearch::new("1001", 7, "thread", "báo")?.page(&db, None)?;
    assert_eq!(page.files.len(), 1);
    let selection = page.read_selection(&db, "1001", 7, 0)?;
    assert!(page.read_selection(&db, "1001", 8, 0).is_err());
    let import = selection.validate_live("1001", 7, &[])?;
    let mut editor = TaskEditor::new(task()?);
    let file = NoteAttachment::Conversation {
        source: import.source,
    };
    editor.add_attachment(file.clone())?;
    editor.add_attachment(file)?;
    assert_eq!(editor.task.attachments.len(), 1);
    let (token, payload) = editor.prepare_save()?;
    let saved = PersonalTasks::new(&db.conn, "1001")?.save_once(&payload, 100, &token)?;
    let encoded = serde_json::to_string(&saved.attachments)?;
    assert!(!encoded.contains("private"));
    assert!(!encoded.contains("payload"));
    assert_eq!(saved.content.title, "Kiểm tra tệp");
    db.conn.execute("DELETE FROM messages", [])?;
    assert!(page.read_selection(&db, "1001", 7, 0).is_err());
    assert_eq!(editor.task.attachments.len(), 1);
    Ok(())
}

#[test]
fn task_file_viewer_history_and_resolver_are_scoped_and_off_ui() {
    let files = include_str!("../src/gui/personal_task_files.rs");
    let editor = include_str!("../src/gui/personal_task_editor.rs");
    let worker = include_str!("../src/app_core/worker.rs");
    let gui = include_str!("../src/gui.rs");
    let notes = include_str!("../src/gui/personal_notes.rs");
    assert!(files.contains("MAX_PREVIEWS.saturating_sub"));
    assert!(files.contains("self.cancel_note_media()"));
    assert!(files.contains("self.notes_ui.data.editor.image_work.permit()"));
    assert!(!files.contains("pub work:"));
    assert!(files.contains("self.task_image_current(&account, nonce)"));
    assert!(files.contains("full_url: String::new()"));
    assert!(editor.contains("self.request_task_previews(&editor.task)"));
    assert!(editor.contains("WorkerCmd::ResolveNoteFile"));
    assert!(!editor.contains("files.resolve("));
    assert!(worker.contains("WorkerCmd::ResolveNoteFile"));
    assert!(gui.contains("if permit.is_cancelled() { return EventFlow::Next; }"));
    assert!(notes.contains("if chooser.task"));
    assert!(notes.contains("selection.validate_live(&self.user_uin, chooser.nonce"));
}

#[test]
fn added_then_removed_copy_survives_failed_save_and_cleans_after_commit() -> Result<()> {
    let workspace = Workspace::new()?;
    let (file, copied, source) = workspace.copy()?;
    let db = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let tasks = PersonalTasks::new(&db.conn, "1001")?;
    let mut editor = TaskEditor::new(task()?);
    editor.add_attachment(file.clone())?;
    editor.add_attachment(file)?;
    assert_eq!(editor.task.attachments.len(), 1);
    editor.task.attachments.clear();
    assert!(editor.dirty());
    let (token, payload) = editor.prepare_save()?;
    db.conn.execute_batch("CREATE TRIGGER fail_receipt BEFORE INSERT ON personal_task_save_operations BEGIN SELECT RAISE(ABORT,'fixture'); END;")?;
    assert!(tasks.save_once(&payload, 100, &token).is_err());
    assert!(copied.exists());
    assert!(tasks.list()?.is_empty());
    db.conn.execute_batch("DROP TRIGGER fail_receipt")?;
    tasks.save_once(&payload, 200, &token)?;
    assert!(workspace
        .files()?
        .cleanup_candidates_except(&notes, &editor.file_candidates, &[])?
        .is_empty());
    assert!(!copied.exists());
    assert_eq!(fs::read_to_string(source)?, "Dữ liệu gốc");
    Ok(())
}

#[test]
fn lost_save_result_and_newer_readback_cleanup_use_current_common_refs() -> Result<()> {
    let workspace = Workspace::new()?;
    let (file, copied, source) = workspace.copy()?;
    let db = MessageStore::open(":memory:")?;
    let tasks = PersonalTasks::new(&db.conn, "1001")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let mut editor = TaskEditor::new(task()?);
    editor.add_attachment(file.clone())?;
    let (token, payload) = editor.prepare_save()?;
    let mut saved = tasks.save_once(&payload, 100, &token)?;
    assert!(editor.add_attachment(file.clone()).is_err());
    assert_eq!(editor.prepare_save()?, (token.clone(), payload.clone()));
    assert!(workspace
        .files()?
        .cleanup_candidates(&notes, &editor.file_candidates)?
        .is_empty());
    assert!(copied.exists());
    let mut note = PersonalNote::new("1001")?;
    note.attachments.push(file.clone());
    let mut note = notes.save(&note, 200)?;
    saved.attachments.clear();
    let latest = tasks.save(&saved, 300)?;
    assert_eq!(tasks.save_once(&payload, 400, &token)?, latest);
    assert!(workspace
        .files()?
        .cleanup_candidates(&notes, &editor.file_candidates)?
        .is_empty());
    assert!(copied.exists());
    note.attachments.clear();
    notes.save(&note, 500)?;
    let mut live = TaskEditor::new(task()?);
    live.add_attachment(file)?;
    let mut recovery = TaskRecovery::default();
    recovery.retain(live);
    assert!(recovery.live_files("2002").is_empty());
    assert!(workspace
        .files()?
        .cleanup_candidates_except(
            &notes,
            &editor.file_candidates,
            &recovery.live_files("1001")
        )?
        .is_empty());
    assert!(copied.exists());
    let recovered = recovery.take("1001").context("recovery")?;
    assert_eq!(recovered.file_candidates, editor.file_candidates);
    assert!(workspace
        .files()?
        .cleanup_candidates(&notes, &recovered.file_candidates)?
        .is_empty());
    assert!(!copied.exists());
    assert_eq!(fs::read_to_string(source)?, "Dữ liệu gốc");
    Ok(())
}

#[test]
fn corrupt_task_metadata_blocks_cleanup_and_preserves_copy() -> Result<()> {
    let workspace = Workspace::new()?;
    let (file, copied, _) = workspace.copy()?;
    let db = MessageStore::open(":memory:")?;
    let mut draft = task()?;
    draft.attachments.push(file.clone());
    PersonalTasks::new(&db.conn, "1001")?.save(&draft, 1)?;
    db.conn.execute(
        "UPDATE personal_task_attachments SET payload_json='broken'",
        [],
    )?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    assert!(workspace
        .files()?
        .cleanup_candidates_except(&notes, &[file], &[])
        .is_err());
    assert!(copied.exists());
    Ok(())
}

#[test]
fn task_file_ui_reuses_worker_and_freezes_pending_payload() {
    let files = include_str!("../src/gui/personal_task_files.rs");
    let editor = include_str!("../src/gui/personal_task_editor.rs");
    let worker = include_str!("../src/app_core/worker.rs");
    assert!(files.contains("WorkerCmd::PickNoteAttachments"));
    assert!(files.contains(".remove(&(account.clone(), nonce))"));
    assert!(files.contains("editor.operation.is_none()"));
    assert!(files.contains("!self.lock.locked"));
    assert!(files.contains("self.note_live_files(&self.user_uin)"));
    assert!(files.contains("self.tasks_ui.recovery.live_files(&self.user_uin)"));
    assert!(!files.contains("MessageStore::"));
    assert!(!files.contains("std::fs::"));
    assert!(editor.contains("(save || auto) && !self.tasks_ui.loading && !self.task_files_busy()"));
    assert!(editor.contains("queue_task_file_cleanup"));
    assert!(editor.contains("Gỡ liên kết tin gốc"));
    assert!(editor.contains("if response.remove { remove = Some(index); }"));
    assert!(worker.contains("WorkerCmd::PickNoteAttachments { task, account, nonce"));
    assert!(worker.contains("GuiEvent::NoteAttachmentsPicked { task, account, nonce"));
}

#[tokio::test]
async fn cleanup_waits_for_cancelled_save_closure_and_keeps_committed_file() -> Result<()> {
    use std::{future::Future, task::Poll};
    let workspace = Workspace::new()?;
    let (file, copied, _) = workspace.copy()?;
    let mut work = zalo_rust::task_work::TaskWork::default();
    let request = work.begin("1001", 1);
    let mut draft = task()?;
    draft.attachments.push(file.clone());
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let (store_tx, store_rx) = std::sync::mpsc::channel();
    let save = tokio::spawn(async move {
        request
            .permit
            .run(move |_| -> Result<()> {
                let store = MessageStore::open(":memory:")?;
                PersonalTasks::new(&store.conn, "1001")?.save_once(
                    &draft,
                    1,
                    "1234567890abcdef1234567890abcdef",
                )?;
                let _ = started_tx.send(());
                release_rx.recv_timeout(std::time::Duration::from_secs(5))?;
                store_tx
                    .send(store)
                    .map_err(|_| anyhow::anyhow!("fixture channel"))?;
                Ok(())
            })
            .await
    });
    started_rx.await?;
    work.cancel();
    let cleanup = work.begin("1001", 2);
    let root = workspace.0.join("accounts");
    let mut cleanup = Box::pin(cleanup.permit.run(move |_| -> Result<Vec<String>> {
        let store = store_rx.recv_timeout(std::time::Duration::from_secs(5))?;
        NoteFiles::new(&root, "1001")?.cleanup_candidates_except(
            &PersonalNotes::new(&store.conn, "1001")?,
            &[file],
            &[],
        )
    }));
    std::future::poll_fn(|cx| {
        assert!(matches!(cleanup.as_mut().poll(cx), Poll::Pending));
        Poll::Ready(())
    })
    .await;
    release_tx.send(())?;
    assert!(save.await?.is_none());
    assert!(cleanup.await.context("cleanup admitted")??.is_empty());
    assert!(copied.exists());
    Ok(())
}
