#[path = "support/real_temp.rs"]
mod real_temp;

use anyhow::{Context, Result};
use zalo_rust::{
    labels::{LabelTarget, Labels},
    note_files::NoteFiles,
    personal_notes::{MessageSource, NoteAttachment, NoteView, PersonalNote, PersonalNotes},
    personal_tasks::{
        PersonalTask, PersonalTasks, RelatedKind, RelatedParty, TaskFilter, TaskKind,
    },
    store::MessageStore,
};

#[test]
fn message_files_and_shared_labels_survive_owner_switch_then_cleanup_only_after_last_commit(
) -> Result<()> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("fixture randomness"))?;
    let id: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let root = real_temp::real_temp_dir().join(format!("notes-tasks-integration-{id}"));
    std::fs::create_dir(&root)?;
    let result = (|| -> Result<()> {
        let accounts = root.join("accounts");
        std::fs::create_dir(&accounts)?;
        let source_path = root.join("Tệp gốc.txt");
        std::fs::write(&source_path, "Nội dung gốc")?;
        let files = NoteFiles::new(&accounts, "1001")?;
        let file = files.copy_from(&source_path, false)?;
        let NoteAttachment::LocalCopy { relative_path, .. } = &file else {
            anyhow::bail!("copy");
        };
        let copied = files.resolve(relative_path)?;
        let store = MessageStore::open(":memory:")?;
        let labels = Labels::new(&store.conn, "1001")?;
        let label = labels.create("Dự án", [20, 80, 120])?;
        labels.set_link(LabelTarget::Thread, "group", label, true)?;
        let source = MessageSource {
            thread_id: "group".into(),
            message_id: "message".into(),
            file_id: None,
            display_name: "Tệp hội thoại".into(),
        };
        let mut note = PersonalNote::new("1001")?;
        note.title = "Ghi chú từ tin".into();
        note.source = Some(source.clone());
        note.attachments = vec![
            file.clone(),
            NoteAttachment::Conversation {
                source: source.clone(),
            },
        ];
        note.label_ids.push(label);
        let notes = PersonalNotes::new(&store.conn, "1001")?;
        let mut note = notes.save(&note, 1)?;
        let mut task = PersonalTask::new("1001", TaskKind::Work)?;
        task.content.title = "Công việc từ cùng tin".into();
        task.content.source = Some(source);
        task.attachments = note.attachments.clone();
        task.label_ids.push(label);
        for kind in [RelatedKind::Person, RelatedKind::Group] {
            task.related.push(RelatedParty {
                kind,
                id: "same-id".into(),
                display_name: "Trùng tên".into(),
            });
        }
        let tasks = PersonalTasks::new(&store.conn, "1001")?;
        let mut task = tasks.save_once(&task, 2, "0123456789abcdef0123456789abcdef")?;
        labels.edit(label, "Dự án đã đổi tên", [30, 90, 130])?;
        let filter = TaskFilter {
            labels: vec![label],
            ..Default::default()
        };
        assert!(filter.matches(&task));
        assert_eq!(
            labels.links(LabelTarget::Thread)?.get("group"),
            Some(&vec![label])
        );
        assert!(PersonalTasks::new(&store.conn, "1002")?.list()?.is_empty());
        assert!(PersonalNotes::new(&store.conn, "1002")?
            .list(NoteView::All, "", &[])?
            .is_empty());
        let reopened_note = PersonalNotes::new(&store.conn, "1001")?
            .load(note.id.context("note")?)?
            .context("note")?;
        let reopened_task = PersonalTasks::new(&store.conn, "1001")?
            .load(task.id.context("task")?)?
            .context("task")?;
        assert_eq!(reopened_note, note);
        assert_eq!(reopened_task, task);
        assert_eq!(reopened_task.related.len(), 2);
        note.label_ids.clear();
        note.attachments.clear();
        notes.save(&note, 3)?;
        assert_eq!(
            tasks
                .load(task.id.context("task")?)?
                .context("task")?
                .label_ids,
            vec![label]
        );
        assert!(files
            .cleanup_candidates(&notes, std::slice::from_ref(&file))?
            .is_empty());
        assert!(copied.exists());
        task.attachments.clear();
        store.conn.execute_batch("CREATE TRIGGER fail_remove BEFORE UPDATE ON personal_tasks BEGIN SELECT RAISE(ABORT,'fixture'); END;")?;
        assert!(tasks.save(&task, 4).is_err());
        assert!(files
            .cleanup_candidates(&notes, std::slice::from_ref(&file))?
            .is_empty());
        assert!(copied.exists());
        store.conn.execute_batch("DROP TRIGGER fail_remove")?;
        tasks.save(&task, 5)?;
        assert!(files.cleanup_candidates(&notes, &[file])?.is_empty());
        assert!(!copied.exists());
        assert_eq!(std::fs::read_to_string(source_path)?, "Nội dung gốc");
        Ok(())
    })();
    std::fs::remove_dir_all(root)?;
    result
}
