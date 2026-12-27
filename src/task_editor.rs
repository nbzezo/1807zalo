//! Editable task form and stable retry payload, retained by the GUI under its owner.
use crate::personal_notes::NoteAttachment;
use crate::personal_tasks::PersonalTask;
use anyhow::{bail, Context, Result};
use chrono::TimeZone;

pub struct TaskEditor {
    pub task: PersonalTask,
    original: PersonalTask,
    imported: bool,
    pub start: String,
    pub due: String,
    initial_start: String,
    initial_due: String,
    pub error: String,
    pub operation: Option<(String, PersonalTask)>,
    pub file_candidates: Vec<NoteAttachment>,
    /// What the form held when `operation` was prepared, to tell later edits apart.
    sent_form: Option<EditorForm>,
}

/// The editable state of a [`TaskEditor`]: the task, both time fields and the files.
type EditorForm = (PersonalTask, String, String, Vec<NoteAttachment>);

pub fn message_quote(text: &str) -> String {
    text.chars().take(240).collect()
}

pub fn format_time(time: Option<i64>) -> String {
    time.and_then(chrono::DateTime::from_timestamp_millis)
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .format("%d/%m/%Y %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

pub fn parse_time<T: TimeZone>(input: &str, zone: &T) -> Result<Option<i64>> {
    if input.trim().is_empty() {
        return Ok(None);
    }
    let local = chrono::NaiveDateTime::parse_from_str(input.trim(), "%d/%m/%Y %H:%M")
        .context("Nhập ngày giờ theo DD/MM/YYYY HH:MM")?;
    let time = zone
        .from_local_datetime(&local)
        .single()
        .context("Giờ địa phương không tồn tại hoặc bị trùng. Hãy chọn giờ khác")?
        .timestamp_millis();
    if time < 0 {
        bail!("Ngày giờ không hợp lệ");
    }
    Ok(Some(time))
}

impl TaskEditor {
    pub fn new(task: PersonalTask) -> Self {
        let start = format_time(task.content.start_at_ms);
        let due = format_time(task.content.due_at_ms);
        Self {
            file_candidates: task.attachments.clone(),
            original: task.clone(),
            imported: false,
            task,
            initial_start: start.clone(),
            initial_due: due.clone(),
            start,
            due,
            error: String::new(),
            operation: None,
            sent_form: None,
        }
    }

    fn form(&self) -> EditorForm {
        (self.task.clone(), self.start.clone(), self.due.clone(), self.file_candidates.clone())
    }

    /// Take in a save that left the editor open (the detail panel saves as you go): the stored
    /// task becomes the baseline, and edits made while the save was in flight stay on top.
    pub fn accept_saved(&mut self, saved: PersonalTask) {
        let untouched = self.operation.is_some() && self.sent_form.as_ref() == Some(&self.form());
        self.operation = None;
        self.sent_form = None;
        self.imported = false;
        self.initial_start = format_time(saved.content.start_at_ms);
        self.initial_due = format_time(saved.content.due_at_ms);
        if untouched {
            self.start = self.initial_start.clone();
            self.due = self.initial_due.clone();
            self.file_candidates = saved.attachments.clone();
            self.task = saved.clone();
        } else {
            self.task.id = saved.id;
            self.task.revision = saved.revision;
            self.task.updated_at_ms = saved.updated_at_ms;
            let (form, stored) = (&mut self.task.content, &saved.content);
            form.start_at_ms = stored.start_at_ms;
            form.due_at_ms = stored.due_at_ms;
            form.periods.clone_from(&stored.periods);
        }
        self.original = saved;
    }

    /// Whether the form changed since the save in flight was prepared.
    pub fn edited_since_sent(&self) -> bool {
        self.sent_form.as_ref().is_some_and(|sent| *sent != self.form())
    }

    /// Drop a prepared save that was never sent (the user cancelled a question about it).
    pub fn cancel_save(&mut self) {
        self.operation = None;
        self.sent_form = None;
    }

    /// Whether saving now marks a task completed that was not completed before.
    pub fn completes(&self) -> bool {
        self.task.content.state == crate::personal_tasks::TaskState::Completed && self.original.content.state != crate::personal_tasks::TaskState::Completed
    }

    /// Whether the editor is waiting for, or unsure of, a save it sent.
    pub fn saving(&self) -> bool {
        self.operation.is_some()
    }
    pub fn new_import(task: PersonalTask) -> Self {
        let mut editor = Self::new(task);
        editor.imported = true;
        editor
    }
    pub fn dirty(&self) -> bool {
        self.imported
            || self.file_candidates != self.original.attachments
            || self.task != self.original
            || self.start != self.initial_start
            || self.due != self.initial_due
            || self.operation.is_some()
    }
    pub fn add_attachment(&mut self, attachment: NoteAttachment) -> Result<()> {
        if self.operation.is_some() {
            bail!("Hãy kiểm tra kết quả lưu trước khi thêm tệp");
        }
        crate::personal_notes::validate_attachment(&attachment)?;
        if !self.task.attachments.contains(&attachment) {
            self.file_candidates.push(attachment.clone());
            self.task.attachments.push(attachment);
        }
        Ok(())
    }

    pub fn live_files(&self) -> Vec<NoteAttachment> {
        let mut files = self.task.attachments.clone();
        if let Some((_, task)) = &self.operation {
            files.extend(task.attachments.clone());
        }
        files
    }
    pub fn prepare_save(&mut self) -> Result<(String, PersonalTask)> {
        if let Some(operation) = &self.operation {
            return Ok(operation.clone());
        }
        let mut task = self.task.clone();
        if self.start != self.initial_start {
            task.content.start_at_ms = parse_time(&self.start, &chrono::Local)
                .map_err(|error| anyhow::anyhow!("Giờ bắt đầu: {error}"))?;
        }
        if self.due != self.initial_due {
            task.content.due_at_ms = parse_time(&self.due, &chrono::Local)
                .map_err(|error| anyhow::anyhow!("Hạn hoặc giờ kết thúc: {error}"))?;
        }
        if task.content.start_at_ms != self.original.content.start_at_ms
            || task.content.due_at_ms != self.original.content.due_at_ms
            || task.content.repeat != self.original.content.repeat
            || task.content.kind != self.original.content.kind
        {
            task.content.periods.clear();
        }
        task.validate()?;
        if task.content.repeat != crate::personal_tasks::TaskRepeat::Once
            && task.content.state.terminal()
            && task.content.state != self.original.content.state
        {
            bail!("Chưa hỗ trợ hoàn thành hoặc hủy riêng từng kỳ lặp");
        }
        let mut random = [0_u8; 16];
        getrandom::fill(&mut random).context("Không tạo được mã thao tác lưu")?;
        let token: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let operation = (token, task);
        self.operation = Some(operation.clone());
        self.sent_form = Some(self.form());
        Ok(operation)
    }
}

#[derive(Default)]
pub struct TaskRecovery {
    pending: crate::ui_core::put_aside::PutAside<TaskEditor>,
}
impl TaskRecovery {
    pub fn live_files(&self, account: &str) -> Vec<NoteAttachment> {
        self.pending
            .iter()
            .filter(|editor| editor.task.account_id == account)
            .flat_map(TaskEditor::live_files)
            .collect()
    }
    pub fn retain(&mut self, editor: TaskEditor) {
        if editor.dirty() {
            let same = |other: &TaskEditor| {
                editor.task.id.is_some()
                    && (&other.task.account_id, other.task.id) == (&editor.task.account_id, editor.task.id)
            };
            self.pending.drop_if(same);
            self.pending.push(editor);
        }
    }
    pub fn take(&mut self, account: &str) -> Option<TaskEditor> {
        self.take_shown(account, true, |_| false)
    }
    /// The first one of `account` that is not `hidden`. One that was waits for its page to be `on_page`.
    pub fn take_shown(&mut self, account: &str, on_page: bool, hidden: impl Fn(&TaskEditor) -> bool) -> Option<TaskEditor> {
        self.pending.take(on_page, |editor| editor.task.account_id == account, hidden)
    }
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }
}
