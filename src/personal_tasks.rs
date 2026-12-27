//! Account-scoped tasks; related people/groups are references, never invitations.

use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::{
    labels::{LabelTarget, Labels},
    personal_notes::{ChecklistItem, MessageSource, NoteAttachment},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskKind {
    Work,
    Appointment,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskState {
    Todo,
    Doing,
    Waiting,
    Completed,
    Cancelled,
}

impl TaskState {
    pub fn terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled)
    }

    /// Vietnamese name, as the Tasks page shows it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Todo => "Cần làm",
            Self::Doing => "Đang làm",
            Self::Waiting => "Đang chờ",
            Self::Completed => "Đã hoàn thành",
            Self::Cancelled => "Đã hủy",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskPriority {
    Urgent,
    High,
    Medium,
    Low,
}

impl TaskPriority {
    /// Vietnamese name, as the Tasks page shows it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Urgent => "Khẩn cấp",
            Self::High => "Cao",
            Self::Medium => "Trung bình",
            Self::Low => "Thấp",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskRepeat {
    Once,
    Daily,
    Weekly,
    Monthly,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskPeriod {
    pub at_ms: i64,
    pub state: TaskState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RelatedKind {
    Person,
    Group,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelatedParty {
    pub kind: RelatedKind,
    pub id: String,
    pub display_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskContent {
    pub title: String,
    pub description: String,
    pub kind: TaskKind,
    pub state: TaskState,
    pub priority: TaskPriority,
    pub start_at_ms: Option<i64>,
    pub due_at_ms: Option<i64>,
    pub location: String,
    pub repeat: TaskRepeat,
    pub remind_before_ms: Option<i64>,
    pub checklist: Vec<ChecklistItem>,
    pub source: Option<MessageSource>,
    #[serde(default)]
    pub source_quote: Option<String>,
    #[serde(default)]
    pub periods: Vec<TaskPeriod>,
    /// Task list ("Danh sách công việc") the task belongs to; at most one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list_id: Option<i64>,
    /// Section ("Mục") of that list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_id: Option<i64>,
    /// Parent task of a subtask ("Việc con"), one level deep; it shares the parent's list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<i64>,
    /// Tasks that must be done before this one starts ("Sau việc").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersonalTask {
    pub account_id: String,
    pub id: Option<i64>,
    pub revision: i64,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub content: TaskContent,
    pub related: Vec<RelatedParty>,
    pub attachments: Vec<NoteAttachment>,
    pub label_ids: Vec<i64>,
}

impl PersonalTask {
    /// Conversations this task took a message or a file from. One that took nothing counts for the
    /// people and groups it is about.
    pub fn conversations(&self) -> Vec<&str> {
        let files = self.attachments.iter().filter_map(NoteAttachment::source);
        let sources: Vec<&str> =
            self.content.source.iter().chain(files).map(|source| source.thread_id.as_str()).collect();
        if sources.is_empty() {
            self.related.iter().map(|party| party.id.as_str()).collect()
        } else {
            sources
        }
    }

    pub fn new(account: &str, kind: TaskKind) -> Result<Self> {
        if !crate::account_manager::is_safe_uin(account) {
            bail!("Thiếu mã tài khoản hiện tại");
        }
        Ok(Self {
            account_id: account.into(),
            id: None,
            revision: 0,
            created_at_ms: 0,
            updated_at_ms: 0,
            content: TaskContent {
                title: String::new(),
                description: String::new(),
                kind,
                state: TaskState::Todo,
                priority: TaskPriority::Medium,
                start_at_ms: None,
                due_at_ms: None,
                location: String::new(),
                repeat: TaskRepeat::Once,
                remind_before_ms: None,
                checklist: Vec::new(),
                source: None,
                source_quote: None,
                periods: Vec::new(),
                list_id: None,
                section_id: None,
                parent_id: None,
                after: Vec::new(),
            },
            related: Vec::new(),
            attachments: Vec::new(),
            label_ids: Vec::new(),
        })
    }

    pub fn anchor_ms(&self) -> Option<i64> {
        match self.content.kind {
            TaskKind::Work => self.content.due_at_ms.or(self.content.start_at_ms),
            TaskKind::Appointment => self.content.start_at_ms,
        }
    }

    pub fn progress(&self) -> Option<(usize, usize)> {
        (!self.content.checklist.is_empty()).then(|| {
            (
                self.content
                    .checklist
                    .iter()
                    .filter(|item| item.checked)
                    .count(),
                self.content.checklist.len(),
            )
        })
    }

    pub fn overdue(&self, now_ms: i64) -> bool {
        !self.content.state.terminal() && self.content.due_at_ms.is_some_and(|due| due < now_ms)
    }

    pub fn validate(&self) -> Result<()> {
        let c = &self.content;
        if !crate::account_manager::is_safe_uin(&self.account_id) {
            bail!("Thiếu mã tài khoản hiện tại");
        }
        if c.title.trim().is_empty() {
            bail!("Hãy nhập tiêu đề");
        }
        if c.start_at_ms.is_some_and(|t| t < 0) || c.due_at_ms.is_some_and(|t| t < 0) {
            bail!("Ngày giờ không hợp lệ");
        }
        match (c.kind, c.start_at_ms, c.due_at_ms) {
            (TaskKind::Appointment, Some(start), Some(end)) if end > start => {}
            (TaskKind::Appointment, _, _) => bail!("Lịch hẹn cần giờ kết thúc sau giờ bắt đầu"),
            (TaskKind::Work, Some(start), Some(end)) if end < start => {
                bail!("Hạn hoàn thành không được trước lúc bắt đầu")
            }
            _ => {}
        }
        if self.anchor_ms().is_none()
            && (c.repeat != TaskRepeat::Once || c.remind_before_ms.is_some())
        {
            bail!("Hãy đặt mốc thời gian trước khi bật nhắc hoặc lặp");
        }
        if let Some(offset) = c.remind_before_ms {
            if offset < 0
                || self
                    .anchor_ms()
                    .and_then(|t| t.checked_sub(offset))
                    .is_none_or(|t| t < 0)
            {
                bail!("Thời gian nhắc trước không hợp lệ");
            }
        }
        if c.section_id.is_some() && c.list_id.is_none() {
            bail!("Mục phải thuộc một danh sách công việc");
        }
        if c.parent_id.is_some() && c.parent_id == self.id {
            bail!("Công việc không thể là việc con của chính nó");
        }
        if c.source_quote
            .as_ref()
            .is_some_and(|quote| c.source.is_none() || quote.chars().count() > 240)
        {
            bail!("Trích dẫn tin gốc không hợp lệ");
        }
        if let Some(source) = &c.source {
            crate::personal_notes::validate_source(source)?;
        }
        let mut periods = std::collections::HashSet::new();
        for period in &c.periods {
            if period.at_ms < 0 || !period.state.terminal() || !periods.insert(period.at_ms) {
                bail!("Trạng thái kỳ lặp không hợp lệ");
            }
        }
        for file in &self.attachments {
            crate::personal_notes::validate_attachment(file)?;
        }
        let mut seen = std::collections::HashSet::new();
        for party in &self.related {
            if party.id.trim().is_empty() || !seen.insert((party.kind, &party.id)) {
                bail!("Cá nhân hoặc nhóm liên quan bị trùng hoặc thiếu mã");
            }
        }
        Ok(())
    }
}

pub fn ensure_schema(conn: &Connection) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    apply_schema(&tx)?;
    tx.commit()?;
    Ok(())
}

/// [`ensure_schema`] for a caller that already holds a write transaction (the `user_version`
/// ladder, [`crate::store_migration`]). A schema change here needs a ladder step too.
///
/// # Errors
/// Returns the SQLite error.
pub fn apply_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS personal_tasks (
            id INTEGER PRIMARY KEY AUTOINCREMENT, account_id TEXT NOT NULL,
            revision INTEGER NOT NULL CHECK(revision > 0),
            created_at_ms INTEGER NOT NULL CHECK(created_at_ms >= 0),
            updated_at_ms INTEGER NOT NULL CHECK(updated_at_ms >= created_at_ms),
            content_json TEXT NOT NULL, UNIQUE(account_id,id));
        CREATE INDEX IF NOT EXISTS personal_tasks_owner ON personal_tasks(account_id,updated_at_ms);
        CREATE TABLE IF NOT EXISTS personal_task_related (
            account_id TEXT NOT NULL, task_id INTEGER NOT NULL, position INTEGER NOT NULL,
            related_kind TEXT NOT NULL CHECK(related_kind IN ('person','group')),
            related_id TEXT NOT NULL CHECK(length(trim(related_id)) > 0), display_name TEXT NOT NULL,
            PRIMARY KEY(account_id,task_id,related_kind,related_id),
            UNIQUE(account_id,task_id,position),
            FOREIGN KEY(account_id,task_id) REFERENCES personal_tasks(account_id,id) ON DELETE CASCADE);
        CREATE TABLE IF NOT EXISTS personal_task_attachments (
            account_id TEXT NOT NULL, task_id INTEGER NOT NULL, position INTEGER NOT NULL,
            payload_json TEXT NOT NULL, PRIMARY KEY(account_id,task_id,position),
            FOREIGN KEY(account_id,task_id) REFERENCES personal_tasks(account_id,id) ON DELETE CASCADE);
        CREATE TABLE IF NOT EXISTS personal_task_save_operations (
            account_id TEXT NOT NULL, token TEXT NOT NULL, fingerprint BLOB NOT NULL,
            task_id INTEGER NOT NULL, PRIMARY KEY(account_id,token),
            FOREIGN KEY(account_id,task_id) REFERENCES personal_tasks(account_id,id));
        CREATE TABLE IF NOT EXISTS personal_task_reminder_deliveries (
            id INTEGER PRIMARY KEY AUTOINCREMENT, account_id TEXT NOT NULL, task_id INTEGER NOT NULL,
            schedule_json TEXT NOT NULL, occurrence_at_ms INTEGER NOT NULL CHECK(occurrence_at_ms >= 0),
            claimed_at_ms INTEGER NOT NULL CHECK(claimed_at_ms >= 0),
            acknowledged_at_ms INTEGER CHECK(acknowledged_at_ms >= claimed_at_ms),
            UNIQUE(account_id,task_id), FOREIGN KEY(account_id,task_id) REFERENCES personal_tasks(account_id,id));
        CREATE TABLE IF NOT EXISTS personal_task_lists (
            id INTEGER PRIMARY KEY AUTOINCREMENT, account_id TEXT NOT NULL,
            name TEXT NOT NULL CHECK(length(trim(name)) > 0), color_json TEXT NOT NULL,
            sort_key INTEGER NOT NULL, archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1)),
            created_at_ms INTEGER NOT NULL CHECK(created_at_ms >= 0), UNIQUE(account_id,id));
        CREATE TABLE IF NOT EXISTS personal_task_sections (
            id INTEGER PRIMARY KEY AUTOINCREMENT, account_id TEXT NOT NULL, list_id INTEGER NOT NULL,
            name TEXT NOT NULL CHECK(length(trim(name)) > 0), sort_key INTEGER NOT NULL,
            UNIQUE(account_id,id),
            FOREIGN KEY(account_id,list_id) REFERENCES personal_task_lists(account_id,id) ON DELETE CASCADE);
        CREATE TABLE IF NOT EXISTS personal_task_events (
            id INTEGER PRIMARY KEY AUTOINCREMENT, account_id TEXT NOT NULL, task_id INTEGER NOT NULL,
            at_ms INTEGER NOT NULL CHECK(at_ms >= 0),
            kind TEXT NOT NULL CHECK(kind IN ('comment','activity')), body TEXT NOT NULL,
            FOREIGN KEY(account_id,task_id) REFERENCES personal_tasks(account_id,id) ON DELETE CASCADE);
        CREATE INDEX IF NOT EXISTS personal_task_events_task ON personal_task_events(account_id,task_id,at_ms);
        CREATE TABLE IF NOT EXISTS personal_task_views (
            id INTEGER PRIMARY KEY AUTOINCREMENT, account_id TEXT NOT NULL,
            name TEXT NOT NULL CHECK(length(trim(name)) > 0), payload_json TEXT NOT NULL,
            sort_key INTEGER NOT NULL, UNIQUE(account_id,id));"
    )?;
    Ok(())
}

/// Shared owned copies must survive note cleanup while any task still references them.
pub fn local_copy_paths(
    conn: &Connection,
    account: &str,
) -> Result<std::collections::HashSet<String>> {
    let exists: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='personal_task_attachments')",[],|r| r.get(0))?;
    let mut paths = std::collections::HashSet::new();
    if !exists {
        return Ok(paths);
    }
    let mut stmt =
        conn.prepare("SELECT payload_json FROM personal_task_attachments WHERE account_id=?1")?;
    for row in stmt.query_map([account], |r| r.get::<_, String>(0))? {
        let file: NoteAttachment = serde_json::from_str(&row?)?;
        crate::personal_notes::validate_attachment(&file)?;
        if let NoteAttachment::LocalCopy { relative_path, .. } = file {
            paths.insert(relative_path);
        }
    }
    Ok(paths)
}

pub struct PersonalTasks<'a> {
    pub(crate) conn: &'a Connection,
    pub(crate) account: &'a str,
}

impl<'a> PersonalTasks<'a> {
    pub fn new(conn: &'a Connection, account: &'a str) -> Result<Self> {
        if !crate::account_manager::is_safe_uin(account) {
            bail!("Thiếu mã tài khoản hiện tại");
        }
        Ok(Self { conn, account })
    }

    pub fn save(&self, draft: &PersonalTask, now_ms: i64) -> Result<PersonalTask> {
        self.save_operation(draft, now_ms, None)
    }

    /// A committed operation is read back on retry, including after a discarded worker result.
    pub fn save_once(
        &self,
        draft: &PersonalTask,
        now_ms: i64,
        token: &str,
    ) -> Result<PersonalTask> {
        if token.len() != 32 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            bail!("Mã thao tác lưu không hợp lệ");
        }
        self.save_operation(draft, now_ms, Some(token))
    }

    pub fn operation_committed(&self, token: &str) -> Result<bool> {
        if !self.conn.is_autocommit() {
            bail!("Hãy hoàn tất giao dịch trước khi kiểm tra lần lưu");
        }
        Ok(self.conn.query_row("SELECT EXISTS(SELECT 1 FROM personal_task_save_operations WHERE account_id=?1 AND token=?2)",
            params![self.account, token], |r| r.get(0))?)
    }

    fn save_operation(
        &self,
        draft: &PersonalTask,
        now_ms: i64,
        token: Option<&str>,
    ) -> Result<PersonalTask> {
        if draft.account_id != self.account || !self.conn.is_autocommit() || now_ms < 0 {
            bail!("Không thể lưu công việc của tài khoản hoặc giao dịch này");
        }
        draft.validate()?;
        use sha2::{Digest, Sha256};
        let fingerprint = Sha256::digest(serde_json::to_vec(draft)?);
        let tx = self.conn.unchecked_transaction()?;
        if let Some(token) = token {
            let previous: Option<(Vec<u8>, i64)> = tx.query_row(
                "SELECT fingerprint,task_id FROM personal_task_save_operations WHERE account_id=?1 AND token=?2",
                params![self.account, token], |r| Ok((r.get(0)?, r.get(1)?)),
            ).optional()?;
            if let Some((expected, id)) = previous {
                if expected.as_slice() != fingerprint.as_slice() {
                    bail!("Nội dung của thao tác lưu đã thay đổi. Hãy mở lại công việc");
                }
                let current = PersonalTasks::new(&tx, self.account)?
                    .load_snapshot(id)?
                    .context("Công việc đã lưu không còn khả dụng")?;
                tx.commit()?;
                return Ok(current);
            }
        }
        let mut task = draft.clone();
        task.revision = task
            .revision
            .checked_add(1)
            .filter(|r| *r > 0)
            .context("Phiên bản công việc không hợp lệ")?;
        if task.id.is_none() && draft.revision != 0 {
            bail!("Phiên bản công việc không hợp lệ");
        }
        crate::task_lists::check_relations(&tx, self.account, &mut task)?;
        let before: Option<TaskContent> = match task.id {
            Some(id) => tx
                .query_row("SELECT content_json FROM personal_tasks WHERE account_id=?1 AND id=?2", params![self.account, id], |r| r.get::<_, String>(0))
                .optional()?
                .map(|json| serde_json::from_str(&json))
                .transpose()?,
            None => None,
        };
        if let Some(id) = task.id {
            let previous: Option<(i64, i64)> = tx.query_row(
                "SELECT created_at_ms,updated_at_ms FROM personal_tasks WHERE account_id=?1 AND id=?2 AND revision=?3",
                params![self.account,id,draft.revision], |r| Ok((r.get(0)?,r.get(1)?)),
            ).optional()?;
            let (created, updated) = previous.context(
                "Công việc đã thay đổi hoặc không còn tồn tại. Hãy tải lại trước khi lưu",
            )?;
            task.created_at_ms = created;
            task.updated_at_ms = now_ms.max(updated);
            tx.execute("UPDATE personal_tasks SET revision=?3,updated_at_ms=?4,content_json=?5 WHERE account_id=?1 AND id=?2",
                params![self.account,id,task.revision,task.updated_at_ms,serde_json::to_string(&task.content)?])?;
        } else {
            task.created_at_ms = now_ms;
            task.updated_at_ms = now_ms;
            tx.execute("INSERT INTO personal_tasks(account_id,revision,created_at_ms,updated_at_ms,content_json) VALUES(?1,?2,?3,?3,?4)",
                params![self.account,task.revision,now_ms,serde_json::to_string(&task.content)?])?;
            task.id = Some(tx.last_insert_rowid());
        }
        let id = task.id.context("Thiếu mã công việc")?;
        crate::task_lists::record_activity(&tx, self.account, id, before.as_ref(), &task.content, task.updated_at_ms)?;
        crate::task_lists::follow_parent_list(&tx, self.account, id, &task.content, task.updated_at_ms)?;
        let schedule = crate::task_reminders::schedule(&task)?;
        tx.execute("DELETE FROM personal_task_reminder_deliveries WHERE account_id=?1 AND task_id=?2 AND schedule_json<>?3", params![self.account, id, schedule])?;
        tx.execute(
            "DELETE FROM personal_task_related WHERE account_id=?1 AND task_id=?2",
            params![self.account, id],
        )?;
        for (position, party) in task.related.iter().enumerate() {
            let kind = match party.kind {
                RelatedKind::Person => "person",
                RelatedKind::Group => "group",
            };
            tx.execute("INSERT INTO personal_task_related(account_id,task_id,position,related_kind,related_id,display_name) VALUES(?1,?2,?3,?4,?5,?6)",
                params![self.account,id,i64::try_from(position)?,kind,party.id,party.display_name])?;
        }
        tx.execute(
            "DELETE FROM personal_task_attachments WHERE account_id=?1 AND task_id=?2",
            params![self.account, id],
        )?;
        for (position, file) in task.attachments.iter().enumerate() {
            tx.execute("INSERT INTO personal_task_attachments(account_id,task_id,position,payload_json) VALUES(?1,?2,?3,?4)",
                params![self.account,id,i64::try_from(position)?,serde_json::to_string(file)?])?;
        }
        let labels = Labels::new(&tx, self.account)?;
        labels.clear_links(LabelTarget::Task, &id.to_string())?;
        task.label_ids.sort_unstable();
        task.label_ids.dedup();
        for label in &task.label_ids {
            labels.set_link(LabelTarget::Task, &id.to_string(), *label, true)?;
        }
        if let Some(token) = token {
            tx.execute("INSERT INTO personal_task_save_operations(account_id,token,fingerprint,task_id) VALUES(?1,?2,?3,?4)",
                params![self.account, token, fingerprint.as_slice(), id])?;
        }
        tx.commit()?;
        Ok(task)
    }

    /// Remove a task with its related people, files, label links, reminder record and save
    /// tokens (Hoàn tác right after a quick add). `revision` refuses a task changed since it
    /// was shown. Returns its attachments so owned copies can be cleaned up.
    pub fn delete(&self, id: i64, revision: i64) -> Result<Vec<NoteAttachment>> {
        let task = self.load(id)?.context("Công việc không còn khả dụng.")?;
        if task.revision != revision {
            bail!("Công việc đã thay đổi nên không hoàn tác được.");
        }
        let children = self.children(id)?;
        let mut files = task.attachments;
        let tx = self.conn.unchecked_transaction()?;
        for child in &children {
            if let Some(child_id) = child.id {
                PersonalTasks::new(&tx, self.account)?.remove_rows(child_id)?;
                files.extend(child.attachments.iter().cloned());
            }
        }
        let changed = {
            let reader = PersonalTasks::new(&tx, self.account)?;
            reader.remove_links(id)?;
            tx.execute(
                "DELETE FROM personal_tasks WHERE account_id=?1 AND id=?2 AND revision=?3",
                params![self.account, id, revision],
            )?
        };
        if changed != 1 {
            bail!("Công việc đã thay đổi nên không hoàn tác được.");
        }
        tx.commit()?;
        Ok(files)
    }

    /// Subtasks of `parent` (one level), oldest first.
    pub fn children(&self, parent: i64) -> Result<Vec<PersonalTask>> {
        Ok(self.list()?.into_iter().filter(|task| task.content.parent_id == Some(parent)).rev().collect())
    }

    /// Delete one task's row and everything linked to it, inside the caller's transaction.
    fn remove_rows(&self, id: i64) -> Result<()> {
        self.remove_links(id)?;
        self.conn.execute("DELETE FROM personal_tasks WHERE account_id=?1 AND id=?2", params![self.account, id])?;
        Ok(())
    }

    /// Rows that point at task `id`: reminders, save tokens, related people, files, events and
    /// label links.
    fn remove_links(&self, id: i64) -> Result<()> {
        for table in [
            "personal_task_reminder_deliveries",
            "personal_task_save_operations",
            "personal_task_related",
            "personal_task_attachments",
            "personal_task_events",
        ] {
            self.conn.execute(
                &format!("DELETE FROM {table} WHERE account_id=?1 AND task_id=?2"),
                params![self.account, id],
            )?;
        }
        Labels::new(self.conn, self.account)?.clear_links(LabelTarget::Task, &id.to_string())?;
        Ok(())
    }

    pub fn load(&self, id: i64) -> Result<Option<PersonalTask>> {
        if !self.conn.is_autocommit() {
            bail!("Hãy hoàn tất giao dịch trước khi đọc công việc");
        }
        let tx = self.conn.unchecked_transaction()?;
        let task = PersonalTasks::new(&tx, self.account)?.load_snapshot(id)?;
        tx.commit()?;
        Ok(task)
    }

    pub(crate) fn load_snapshot(&self, id: i64) -> Result<Option<PersonalTask>> {
        let row: Option<(i64,i64,i64,String)> = self.conn.query_row(
            "SELECT revision,created_at_ms,updated_at_ms,content_json FROM personal_tasks WHERE account_id=?1 AND id=?2",
            params![self.account,id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)),
        ).optional()?;
        let Some((revision, created_at_ms, updated_at_ms, json)) = row else {
            return Ok(None);
        };
        let mut stmt = self.conn.prepare("SELECT related_kind,related_id,display_name FROM personal_task_related WHERE account_id=?1 AND task_id=?2 ORDER BY position")?;
        let related = stmt
            .query_map(params![self.account, id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
            .map(|row| -> Result<RelatedParty> {
                let (kind, id, display_name) = row?;
                let kind = match kind.as_str() {
                    "person" => RelatedKind::Person,
                    "group" => RelatedKind::Group,
                    _ => bail!("Loại liên kết không hợp lệ"),
                };
                Ok(RelatedParty {
                    kind,
                    id,
                    display_name,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let mut stmt = self.conn.prepare("SELECT payload_json FROM personal_task_attachments WHERE account_id=?1 AND task_id=?2 ORDER BY position")?;
        let attachments = stmt
            .query_map(params![self.account, id], |r| r.get::<_, String>(0))?
            .map(|row| -> Result<NoteAttachment> { Ok(serde_json::from_str(&row?)?) })
            .collect::<Result<Vec<_>>>()?;
        let mut stmt = self.conn.prepare("SELECT label_id FROM shared_label_links WHERE account_id=?1 AND target_kind='task' AND target_id=?2 ORDER BY label_id")?;
        let label_ids = stmt
            .query_map(params![self.account, id.to_string()], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let task = PersonalTask {
            account_id: self.account.into(),
            id: Some(id),
            revision,
            created_at_ms,
            updated_at_ms,
            content: serde_json::from_str(&json)?,
            related,
            attachments,
            label_ids,
        };
        task.validate()?;
        Ok(Some(task))
    }

    /// Snapshot loading is O(N); callers cache it, never invoke it once per render frame.
    pub fn list(&self) -> Result<Vec<PersonalTask>> {
        if !self.conn.is_autocommit() {
            bail!("Hãy hoàn tất giao dịch trước khi đọc công việc");
        }
        let tx = self.conn.unchecked_transaction()?;
        let mut tasks = Vec::new();
        {
            let mut stmt = tx.prepare("SELECT id FROM personal_tasks WHERE account_id=?1 ORDER BY updated_at_ms DESC,id DESC")?;
            let ids = stmt.query_map([self.account], |r| r.get::<_, i64>(0))?;
            let reader = PersonalTasks::new(&tx, self.account)?;
            for id in ids {
                if let Some(task) = reader.load_snapshot(id?)? {
                    tasks.push(task);
                }
            }
        }
        tx.commit()?;
        Ok(tasks)
    }
}

#[derive(Clone, Default)]
pub struct TaskFilter {
    pub query: String,
    pub states: Vec<TaskState>,
    pub priorities: Vec<TaskPriority>,
    pub labels: Vec<i64>,
    pub thread_id: Option<String>,
}

impl TaskFilter {
    pub fn matches(&self, task: &PersonalTask) -> bool {
        let c = &task.content;
        let query = self.query.trim().to_lowercase();
        (query.is_empty() || c.title.to_lowercase().contains(&query) || c.description.to_lowercase().contains(&query)
            || c.checklist.iter().any(|item| item.text.to_lowercase().contains(&query)))
            && (self.states.is_empty() || self.states.contains(&c.state))
            && (self.priorities.is_empty() || self.priorities.contains(&c.priority))
            && crate::labels::matches_any(&task.label_ids,&self.labels)
            && self.thread_id.as_ref().is_none_or(|thread| {
                c.source.as_ref().is_some_and(|s| &s.thread_id == thread)
                    || task.attachments.iter().any(|a| matches!(a,NoteAttachment::Conversation { source } if &source.thread_id == thread))
            })
    }
}

pub struct TaskDraft {
    pub task: PersonalTask,
    original: PersonalTask,
    pub error: Option<String>,
}

impl TaskDraft {
    pub fn new(task: PersonalTask) -> Self {
        Self {
            original: task.clone(),
            task,
            error: None,
        }
    }
    pub fn dirty(&self) -> bool {
        self.task != self.original
    }
    pub fn can_close(&self) -> bool {
        !self.dirty()
    }
    pub fn save(&mut self, tasks: &PersonalTasks<'_>, now_ms: i64) -> Result<()> {
        match tasks.save(&self.task, now_ms) {
            Ok(saved) => {
                self.original = saved.clone();
                self.task = saved;
                self.error = None;
                Ok(())
            }
            Err(error) => {
                self.error = Some(error.to_string());
                Err(error)
            }
        }
    }
}
