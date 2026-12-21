//! Task lists ("Danh sách công việc"), their sections ("Mục"), one-level subtasks and the
//! comment / activity log of a task, all kept per account on this machine.

use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::personal_tasks::{PersonalTask, PersonalTasks, TaskContent, TaskKind};

/// Longest list or section name.
pub const NAME_MAX_CHARS: usize = 80;
/// Longest comment.
pub const COMMENT_MAX_CHARS: usize = 2000;
/// Most tasks one task may wait for.
pub const MAX_DEPENDENCIES: usize = 10;
/// Largest stored payload of a saved view, in bytes.
pub const VIEW_PAYLOAD_MAX: usize = 16 * 1024;

/// A saved combination of filter, grouping, sort and columns ("Bộ lọc đã lưu"). The payload
/// belongs to the interface that wrote it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskView {
    pub id: i64,
    pub name: String,
    pub payload: String,
}

/// Colors offered for a new list, in order.
pub const LIST_COLORS: [[u8; 3]; 6] = [[232, 120, 12], [37, 99, 235], [22, 163, 74], [147, 51, 234], [220, 38, 38], [13, 148, 136]];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskList {
    pub id: i64,
    pub name: String,
    pub color: [u8; 3],
    pub sort_key: i64,
    pub archived: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSection {
    pub id: i64,
    pub list_id: i64,
    pub name: String,
    pub sort_key: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskEventKind {
    /// Written by the user ("Bình luận"), kept on this machine only.
    Comment,
    /// Recorded on save ("Hoạt động"): a change of state, deadline, priority or list.
    Activity,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskEvent {
    pub id: i64,
    pub task_id: i64,
    pub at_ms: i64,
    pub kind: TaskEventKind,
    pub body: String,
}

fn clean_name(name: &str) -> Result<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        bail!("Hãy nhập tên");
    }
    if name.chars().count() > NAME_MAX_CHARS {
        bail!("Tên dài quá {NAME_MAX_CHARS} ký tự");
    }
    Ok(name)
}

/// Lists, sections and the event log of one account.
pub struct TaskLists<'a> {
    conn: &'a Connection,
    account: &'a str,
}

impl<'a> TaskLists<'a> {
    pub fn new(conn: &'a Connection, account: &'a str) -> Result<Self> {
        if !crate::account_manager::is_safe_uin(account) {
            bail!("Thiếu mã tài khoản hiện tại");
        }
        Ok(Self { conn, account })
    }

    /// Every list, archived ones included, in their order.
    pub fn lists(&self) -> Result<Vec<TaskList>> {
        let mut stmt = self.conn.prepare("SELECT id,name,color_json,sort_key,archived FROM personal_task_lists WHERE account_id=?1 ORDER BY sort_key,id")?;
        let rows = stmt.query_map([self.account], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?))
        })?;
        rows.map(|row| -> Result<TaskList> {
            let (id, name, color, sort_key, archived) = row?;
            Ok(TaskList { id, name, color: serde_json::from_str(&color)?, sort_key, archived: archived != 0 })
        })
        .collect()
    }

    /// Every section of every list, in their order.
    pub fn sections(&self) -> Result<Vec<TaskSection>> {
        let mut stmt = self.conn.prepare("SELECT id,list_id,name,sort_key FROM personal_task_sections WHERE account_id=?1 ORDER BY list_id,sort_key,id")?;
        let rows = stmt.query_map([self.account], |r| {
            Ok(TaskSection { id: r.get(0)?, list_id: r.get(1)?, name: r.get(2)?, sort_key: r.get(3)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn create_list(&self, name: &str, color: [u8; 3], now_ms: i64) -> Result<TaskList> {
        let name = clean_name(name)?;
        let sort_key: i64 = self.conn.query_row("SELECT COALESCE(MAX(sort_key),0)+1 FROM personal_task_lists WHERE account_id=?1", [self.account], |r| r.get(0))?;
        self.conn.execute(
            "INSERT INTO personal_task_lists(account_id,name,color_json,sort_key,archived,created_at_ms) VALUES(?1,?2,?3,?4,0,?5)",
            params![self.account, name, serde_json::to_string(&color)?, sort_key, now_ms.max(0)],
        )?;
        Ok(TaskList { id: self.conn.last_insert_rowid(), name, color, sort_key, archived: false })
    }

    pub fn rename_list(&self, id: i64, name: &str) -> Result<()> {
        let name = clean_name(name)?;
        self.changed_one(self.conn.execute("UPDATE personal_task_lists SET name=?3 WHERE account_id=?1 AND id=?2", params![self.account, id, name])?, "Danh sách công việc")
    }

    pub fn set_list_color(&self, id: i64, color: [u8; 3]) -> Result<()> {
        self.changed_one(
            self.conn.execute("UPDATE personal_task_lists SET color_json=?3 WHERE account_id=?1 AND id=?2", params![self.account, id, serde_json::to_string(&color)?])?,
            "Danh sách công việc",
        )
    }

    pub fn set_list_archived(&self, id: i64, archived: bool) -> Result<()> {
        self.changed_one(
            self.conn.execute("UPDATE personal_task_lists SET archived=?3 WHERE account_id=?1 AND id=?2", params![self.account, id, i64::from(archived)])?,
            "Danh sách công việc",
        )
    }

    /// Move list `id` before `before` (or to the end).
    pub fn move_list(&self, id: i64, before: Option<i64>) -> Result<()> {
        let mut order: Vec<i64> = self.lists()?.into_iter().map(|list| list.id).filter(|other| *other != id).collect();
        let at = before.and_then(|before| order.iter().position(|other| *other == before)).unwrap_or(order.len());
        order.insert(at, id);
        let tx = self.conn.unchecked_transaction()?;
        for (position, list) in order.iter().enumerate() {
            tx.execute("UPDATE personal_task_lists SET sort_key=?3 WHERE account_id=?1 AND id=?2", params![self.account, list, i64::try_from(position)? + 1])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Delete list `id`; its tasks move to `move_to` (another list) or out of every list. Tasks
    /// are never deleted.
    pub fn delete_list(&self, id: i64, move_to: Option<i64>, now_ms: i64) -> Result<usize> {
        if move_to == Some(id) {
            bail!("Hãy chọn một danh sách khác để chuyển công việc sang");
        }
        if let Some(target) = move_to {
            self.list_exists(target)?.then_some(()).context("Danh sách nhận công việc không còn tồn tại")?;
        }
        let tasks = PersonalTasks::new(self.conn, self.account)?;
        let mut moved = 0;
        for mut task in tasks.list()?.into_iter().filter(|task| task.content.list_id == Some(id) && task.content.parent_id.is_none()) {
            task.content.list_id = move_to;
            task.content.section_id = None;
            tasks.save(&task, now_ms)?;
            moved += 1;
        }
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM personal_task_sections WHERE account_id=?1 AND list_id=?2", params![self.account, id])?;
        let changed = tx.execute("DELETE FROM personal_task_lists WHERE account_id=?1 AND id=?2", params![self.account, id])?;
        self.changed_one(changed, "Danh sách công việc")?;
        tx.commit()?;
        Ok(moved)
    }

    pub fn create_section(&self, list_id: i64, name: &str) -> Result<TaskSection> {
        let name = clean_name(name)?;
        self.list_exists(list_id)?.then_some(()).context("Danh sách công việc không còn tồn tại")?;
        let sort_key: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(sort_key),0)+1 FROM personal_task_sections WHERE account_id=?1 AND list_id=?2",
            params![self.account, list_id],
            |r| r.get(0),
        )?;
        self.conn.execute(
            "INSERT INTO personal_task_sections(account_id,list_id,name,sort_key) VALUES(?1,?2,?3,?4)",
            params![self.account, list_id, name, sort_key],
        )?;
        Ok(TaskSection { id: self.conn.last_insert_rowid(), list_id, name, sort_key })
    }

    pub fn rename_section(&self, id: i64, name: &str) -> Result<()> {
        let name = clean_name(name)?;
        self.changed_one(self.conn.execute("UPDATE personal_task_sections SET name=?3 WHERE account_id=?1 AND id=?2", params![self.account, id, name])?, "Mục")
    }

    /// Move section `id` before `before` in its list (or to the end).
    pub fn move_section(&self, id: i64, before: Option<i64>) -> Result<()> {
        let sections = self.sections()?;
        let list = sections.iter().find(|section| section.id == id).map(|section| section.list_id).context("Mục không còn tồn tại")?;
        let mut order: Vec<i64> = sections.iter().filter(|section| section.list_id == list && section.id != id).map(|section| section.id).collect();
        let at = before.and_then(|before| order.iter().position(|other| *other == before)).unwrap_or(order.len());
        order.insert(at, id);
        let tx = self.conn.unchecked_transaction()?;
        for (position, section) in order.iter().enumerate() {
            tx.execute("UPDATE personal_task_sections SET sort_key=?3 WHERE account_id=?1 AND id=?2", params![self.account, section, i64::try_from(position)? + 1])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Delete section `id`; its tasks stay in the list without a section.
    pub fn delete_section(&self, id: i64, now_ms: i64) -> Result<usize> {
        let tasks = PersonalTasks::new(self.conn, self.account)?;
        let mut moved = 0;
        for mut task in tasks.list()?.into_iter().filter(|task| task.content.section_id == Some(id) && task.content.parent_id.is_none()) {
            task.content.section_id = None;
            tasks.save(&task, now_ms)?;
            moved += 1;
        }
        self.changed_one(self.conn.execute("DELETE FROM personal_task_sections WHERE account_id=?1 AND id=?2", params![self.account, id])?, "Mục")?;
        Ok(moved)
    }

    /// Comments and activity of task `task_id`, newest first.
    pub fn events(&self, task_id: i64) -> Result<Vec<TaskEvent>> {
        let mut stmt = self.conn.prepare("SELECT id,at_ms,kind,body FROM personal_task_events WHERE account_id=?1 AND task_id=?2 ORDER BY at_ms DESC,id DESC")?;
        let rows = stmt.query_map(params![self.account, task_id], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))
        })?;
        rows.map(|row| -> Result<TaskEvent> {
            let (id, at_ms, kind, body) = row?;
            let kind = match kind.as_str() {
                "comment" => TaskEventKind::Comment,
                "activity" => TaskEventKind::Activity,
                _ => bail!("Loại hoạt động không hợp lệ"),
            };
            Ok(TaskEvent { id, task_id, at_ms, kind, body })
        })
        .collect()
    }

    /// Add a comment to task `task_id`, kept on this machine only.
    pub fn add_comment(&self, task_id: i64, text: &str, now_ms: i64) -> Result<TaskEvent> {
        let body = text.trim();
        if body.is_empty() {
            bail!("Hãy nhập bình luận");
        }
        if body.chars().count() > COMMENT_MAX_CHARS {
            bail!("Bình luận dài quá {COMMENT_MAX_CHARS} ký tự");
        }
        let exists: bool = self.conn.query_row("SELECT EXISTS(SELECT 1 FROM personal_tasks WHERE account_id=?1 AND id=?2)", params![self.account, task_id], |r| r.get(0))?;
        if !exists {
            bail!("Công việc không còn khả dụng");
        }
        insert_event(self.conn, self.account, task_id, now_ms, TaskEventKind::Comment, body)?;
        Ok(TaskEvent { id: self.conn.last_insert_rowid(), task_id, at_ms: now_ms.max(0), kind: TaskEventKind::Comment, body: body.to_owned() })
    }

    /// Remove one of the user's comments (activity entries stay).
    pub fn delete_comment(&self, event_id: i64) -> Result<()> {
        self.changed_one(
            self.conn.execute("DELETE FROM personal_task_events WHERE account_id=?1 AND id=?2 AND kind='comment'", params![self.account, event_id])?,
            "Bình luận",
        )
    }

    /// Saved views, in the order they were saved.
    pub fn views(&self) -> Result<Vec<TaskView>> {
        let mut stmt = self.conn.prepare("SELECT id,name,payload_json FROM personal_task_views WHERE account_id=?1 ORDER BY sort_key,id")?;
        let rows = stmt.query_map([self.account], |r| Ok(TaskView { id: r.get(0)?, name: r.get(1)?, payload: r.get(2)? }))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Save a view under `name`; a view of the same name is replaced.
    pub fn save_view(&self, name: &str, payload: &str) -> Result<TaskView> {
        let name = clean_name(name)?;
        if payload.len() > VIEW_PAYLOAD_MAX {
            bail!("Bộ lọc quá lớn để lưu");
        }
        let existing: Option<i64> = self
            .conn
            .query_row("SELECT id FROM personal_task_views WHERE account_id=?1 AND name=?2", params![self.account, name], |r| r.get(0))
            .optional()?;
        let id = if let Some(id) = existing {
            self.conn.execute("UPDATE personal_task_views SET payload_json=?3 WHERE account_id=?1 AND id=?2", params![self.account, id, payload])?;
            id
        } else {
            let next: i64 = self.conn.query_row("SELECT COALESCE(MAX(sort_key),0)+1 FROM personal_task_views WHERE account_id=?1", [self.account], |r| r.get(0))?;
            self.conn.execute("INSERT INTO personal_task_views(account_id,name,payload_json,sort_key) VALUES(?1,?2,?3,?4)", params![self.account, name, payload, next])?;
            self.conn.last_insert_rowid()
        };
        Ok(TaskView { id, name, payload: payload.to_owned() })
    }

    pub fn rename_view(&self, id: i64, name: &str) -> Result<()> {
        let name = clean_name(name)?;
        self.changed_one(self.conn.execute("UPDATE personal_task_views SET name=?3 WHERE account_id=?1 AND id=?2", params![self.account, id, name])?, "Bộ lọc")
    }

    pub fn delete_view(&self, id: i64) -> Result<()> {
        self.changed_one(self.conn.execute("DELETE FROM personal_task_views WHERE account_id=?1 AND id=?2", params![self.account, id])?, "Bộ lọc")
    }

    fn list_exists(&self, id: i64) -> Result<bool> {
        Ok(self.conn.query_row("SELECT EXISTS(SELECT 1 FROM personal_task_lists WHERE account_id=?1 AND id=?2)", params![self.account, id], |r| r.get(0))?)
    }

    fn changed_one(&self, changed: usize, what: &str) -> Result<()> {
        if changed != 1 {
            bail!("{what} không còn tồn tại. Hãy tải lại");
        }
        Ok(())
    }
}

fn insert_event(conn: &Connection, account: &str, task_id: i64, at_ms: i64, kind: TaskEventKind, body: &str) -> Result<()> {
    let kind = match kind {
        TaskEventKind::Comment => "comment",
        TaskEventKind::Activity => "activity",
    };
    conn.execute(
        "INSERT INTO personal_task_events(account_id,task_id,at_ms,kind,body) VALUES(?1,?2,?3,?4,?5)",
        params![account, task_id, at_ms.max(0), kind, body],
    )?;
    Ok(())
}

fn stored_content(conn: &Connection, account: &str, id: i64) -> Result<Option<TaskContent>> {
    conn.query_row("SELECT content_json FROM personal_tasks WHERE account_id=?1 AND id=?2", params![account, id], |r| r.get::<_, String>(0))
        .optional()?
        .map(|json| serde_json::from_str(&json).map_err(anyhow::Error::from))
        .transpose()
}

/// Ids of the subtasks of `parent`.
fn child_ids(conn: &Connection, account: &str, parent: i64) -> Result<Vec<i64>> {
    let mut stmt = conn.prepare("SELECT id,content_json FROM personal_tasks WHERE account_id=?1")?;
    let rows = stmt.query_map([account], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
    let mut ids = Vec::new();
    for row in rows {
        let (id, json) = row?;
        let content: TaskContent = serde_json::from_str(&json)?;
        if content.parent_id == Some(parent) {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// Check the list, section and parent of `task` before it is stored (inside the save
/// transaction). A subtask takes its parent's list and section.
pub(crate) fn check_relations(conn: &Connection, account: &str, task: &mut PersonalTask) -> Result<()> {
    if let Some(parent) = task.content.parent_id {
        let parent_content = stored_content(conn, account, parent)?.context("Việc cha không còn tồn tại")?;
        if parent_content.parent_id.is_some() {
            bail!("Việc con chỉ có một cấp: không thêm việc con vào một việc con");
        }
        if let Some(id) = task.id {
            if !child_ids(conn, account, id)?.is_empty() {
                bail!("Công việc đang có việc con nên không thể thành việc con");
            }
        }
        task.content.list_id = parent_content.list_id;
        task.content.section_id = parent_content.section_id;
    }
    task.content.after.sort_unstable();
    task.content.after.dedup();
    if task.content.after.len() > MAX_DEPENDENCIES {
        bail!("Một công việc chờ tối đa {MAX_DEPENDENCIES} việc khác");
    }
    for before in task.content.after.clone() {
        if Some(before) == task.id {
            bail!("Công việc không thể chờ chính nó");
        }
        let Some(content) = stored_content(conn, account, before)? else {
            task.content.after.retain(|id| *id != before);
            continue;
        };
        if task.id.is_some_and(|id| content.after.contains(&id)) {
            bail!("Hai công việc không thể chờ lẫn nhau");
        }
    }
    if let Some(list) = task.content.list_id {
        let exists: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM personal_task_lists WHERE account_id=?1 AND id=?2)", params![account, list], |r| r.get(0))?;
        if !exists {
            bail!("Danh sách công việc không còn tồn tại");
        }
    }
    if let Some(section) = task.content.section_id {
        let list: Option<i64> = conn
            .query_row("SELECT list_id FROM personal_task_sections WHERE account_id=?1 AND id=?2", params![account, section], |r| r.get(0))
            .optional()?;
        if list != task.content.list_id {
            bail!("Mục không thuộc danh sách công việc đã chọn");
        }
    }
    Ok(())
}

/// Keep subtasks in their parent's list and section after the parent `id` moved.
pub(crate) fn follow_parent_list(conn: &Connection, account: &str, id: i64, content: &TaskContent, now_ms: i64) -> Result<()> {
    if content.parent_id.is_some() {
        return Ok(());
    }
    for child in child_ids(conn, account, id)? {
        let mut child_content = stored_content(conn, account, child)?.context("Việc con không còn tồn tại")?;
        if child_content.list_id == content.list_id && child_content.section_id == content.section_id {
            continue;
        }
        child_content.list_id = content.list_id;
        child_content.section_id = content.section_id;
        conn.execute(
            "UPDATE personal_tasks SET revision=revision+1,updated_at_ms=MAX(updated_at_ms,?3),content_json=?4 WHERE account_id=?1 AND id=?2",
            params![account, child, now_ms, serde_json::to_string(&child_content)?],
        )?;
    }
    Ok(())
}

fn short_time(at_ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(at_ms)
        .map(|t| t.with_timezone(&chrono::Local).format("%d/%m %H:%M").to_string())
        .unwrap_or_default()
}

fn list_name(conn: &Connection, account: &str, id: Option<i64>) -> Result<String> {
    Ok(match id {
        Some(id) => conn
            .query_row("SELECT name FROM personal_task_lists WHERE account_id=?1 AND id=?2", params![account, id], |r| r.get::<_, String>(0))
            .optional()?
            .map_or_else(|| "danh sách đã xóa".to_owned(), |name| format!("“{name}”")),
        None => "Việc của tôi".to_owned(),
    })
}

/// Lines the "Hoạt động" tab shows for a save that turned `before` into `after`.
pub fn activity_lines(before: Option<&TaskContent>, after: &TaskContent, list_name: &dyn Fn(Option<i64>) -> String) -> Vec<String> {
    let Some(before) = before else {
        return vec![match after.kind {
            TaskKind::Work => "Bạn tạo công việc".to_owned(),
            TaskKind::Appointment => "Bạn tạo lịch hẹn".to_owned(),
        }];
    };
    let mut lines = Vec::new();
    if before.state != after.state {
        lines.push(format!("Bạn đổi trạng thái {} → {}", before.state.name(), after.state.name()));
    }
    if before.due_at_ms != after.due_at_ms {
        lines.push(match (before.due_at_ms, after.due_at_ms) {
            (Some(old), Some(new)) => format!("Bạn đổi hạn {} → {}", short_time(old), short_time(new)),
            (None, Some(new)) => format!("Bạn đặt hạn {}", short_time(new)),
            (Some(_), None) => "Bạn bỏ hạn".to_owned(),
            (None, None) => String::new(),
        });
    }
    if before.priority != after.priority {
        lines.push(format!("Bạn đổi ưu tiên {} → {}", before.priority.name(), after.priority.name()));
    }
    if before.list_id != after.list_id && after.parent_id.is_none() {
        lines.push(format!("Bạn chuyển sang {}", list_name(after.list_id)));
    }
    if before.title.trim() != after.title.trim() {
        lines.push(format!("Bạn đổi tên thành “{}”", after.title.trim()));
    }
    lines.retain(|line| !line.is_empty());
    lines
}

/// Write the activity of one save of task `id` (inside the save transaction).
pub(crate) fn record_activity(conn: &Connection, account: &str, id: i64, before: Option<&TaskContent>, after: &TaskContent, at_ms: i64) -> Result<()> {
    let names = |list: Option<i64>| list_name(conn, account, list).unwrap_or_default();
    for line in activity_lines(before, after, &names) {
        insert_event(conn, account, id, at_ms, TaskEventKind::Activity, &line)?;
    }
    Ok(())
}
