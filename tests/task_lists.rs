//! Task lists, sections, one-level subtasks and the comment / activity log (Lark-style tasks).

use anyhow::{Context, Result};
use zalo_rust::{
    personal_tasks::{PersonalTask, PersonalTasks, TaskKind, TaskPriority, TaskState},
    store::MessageStore,
    task_lists::{activity_lines, TaskEventKind, TaskLists, LIST_COLORS},
};

fn task(title: &str) -> Result<PersonalTask> {
    let mut task = PersonalTask::new("1001", TaskKind::Work)?;
    task.content.title = title.into();
    Ok(task)
}

#[test]
fn lists_and_sections_keep_order_names_and_archive() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let lists = TaskLists::new(&db.conn, "1001")?;
    let a = lists.create_list("  Dự án   Minh An ", LIST_COLORS[0], 10)?;
    let b = lists.create_list("Gia đình", LIST_COLORS[1], 11)?;
    assert_eq!(a.name, "Dự án Minh An");
    assert!(lists.create_list("   ", LIST_COLORS[0], 12).is_err());
    lists.move_list(b.id, Some(a.id))?;
    assert_eq!(lists.lists()?.iter().map(|list| list.id).collect::<Vec<_>>(), [b.id, a.id]);
    lists.rename_list(a.id, "Khách hàng")?;
    lists.set_list_color(a.id, LIST_COLORS[2])?;
    lists.set_list_archived(b.id, true)?;
    let stored = lists.lists()?;
    assert!(stored.iter().any(|list| list.id == a.id && list.name == "Khách hàng" && list.color == LIST_COLORS[2]));
    assert!(stored.iter().any(|list| list.id == b.id && list.archived));
    let first = lists.create_section(a.id, "Chuẩn bị hợp đồng")?;
    let second = lists.create_section(a.id, "Thanh toán")?;
    lists.move_section(second.id, Some(first.id))?;
    assert_eq!(lists.sections()?.iter().map(|section| section.name.as_str()).collect::<Vec<_>>(), ["Thanh toán", "Chuẩn bị hợp đồng"]);
    // Another account sees none of it.
    assert!(TaskLists::new(&db.conn, "2002")?.lists()?.is_empty());
    Ok(())
}

#[test]
fn a_task_belongs_to_at_most_one_list_and_its_section_must_match() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let lists = TaskLists::new(&db.conn, "1001")?;
    let tasks = PersonalTasks::new(&db.conn, "1001")?;
    let a = lists.create_list("A", LIST_COLORS[0], 1)?;
    let b = lists.create_list("B", LIST_COLORS[1], 1)?;
    let section_b = lists.create_section(b.id, "Mục B")?;
    let mut draft = task("Gửi hợp đồng")?;
    draft.content.list_id = Some(a.id);
    draft.content.section_id = Some(section_b.id);
    assert!(tasks.save(&draft, 10).is_err(), "section of another list");
    draft.content.section_id = None;
    let saved = tasks.save(&draft, 10)?;
    assert_eq!(saved.content.list_id, Some(a.id));
    let mut missing = task("Danh sách đã xóa")?;
    missing.content.list_id = Some(9999);
    assert!(tasks.save(&missing, 10).is_err());
    // Deleting a list moves its tasks; they are never deleted.
    assert_eq!(lists.delete_list(a.id, Some(b.id), 20)?, 1);
    let moved = tasks.load(saved.id.context("id")?)?.context("task kept")?;
    assert_eq!(moved.content.list_id, Some(b.id));
    assert_eq!(lists.delete_list(b.id, None, 30)?, 1);
    assert_eq!(tasks.load(saved.id.context("id")?)?.context("task kept")?.content.list_id, None);
    Ok(())
}

#[test]
fn subtasks_are_one_level_and_follow_their_parent() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let lists = TaskLists::new(&db.conn, "1001")?;
    let tasks = PersonalTasks::new(&db.conn, "1001")?;
    let list = lists.create_list("Dự án", LIST_COLORS[0], 1)?;
    let other = lists.create_list("Khác", LIST_COLORS[1], 1)?;
    let mut parent = task("Chốt hợp đồng")?;
    parent.content.list_id = Some(list.id);
    let parent = tasks.save(&parent, 10)?;
    let parent_id = parent.id.context("parent id")?;
    let mut child = task("Gửi bản nháp")?;
    child.content.parent_id = Some(parent_id);
    child.content.priority = TaskPriority::High;
    let child = tasks.save(&child, 11)?;
    assert_eq!(child.content.list_id, Some(list.id), "a subtask takes its parent's list");
    let mut grandchild = task("Cấp ba")?;
    grandchild.content.parent_id = child.id;
    assert!(tasks.save(&grandchild, 12).is_err(), "one level only");
    let mut became_child = parent.clone();
    became_child.content.parent_id = Some(9999);
    assert!(tasks.save(&became_child, 12).is_err());
    let mut own_child = tasks.load(parent_id)?.context("parent")?;
    let other_task = tasks.save(&task("Việc khác")?, 12)?;
    own_child.content.parent_id = other_task.id;
    assert!(tasks.save(&own_child, 13).is_err(), "a task with subtasks cannot become one");
    // Moving the parent moves the subtask.
    let mut moved = tasks.load(parent_id)?.context("parent")?;
    moved.content.list_id = Some(other.id);
    tasks.save(&moved, 14)?;
    let child_id = child.id.context("child id")?;
    assert_eq!(tasks.load(child_id)?.context("child")?.content.list_id, Some(other.id));
    assert_eq!(tasks.children(parent_id)?.len(), 1);
    // Deleting the parent deletes its subtasks with it.
    let current = tasks.load(parent_id)?.context("parent")?;
    tasks.delete(parent_id, current.revision)?;
    assert!(tasks.load(child_id)?.is_none());
    Ok(())
}

#[test]
fn saves_write_activity_and_comments_stay_local() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let lists = TaskLists::new(&db.conn, "1001")?;
    let tasks = PersonalTasks::new(&db.conn, "1001")?;
    let saved = tasks.save(&task("Gọi khách")?, 10)?;
    let id = saved.id.context("id")?;
    let mut changed = saved.clone();
    changed.content.state = TaskState::Doing;
    changed.content.priority = TaskPriority::Urgent;
    tasks.save(&changed, 20)?;
    let comment = lists.add_comment(id, "  Khách hẹn gọi lại chiều nay ", 30)?;
    assert!(lists.add_comment(id, "   ", 31).is_err());
    assert!(lists.add_comment(9999, "Không có việc", 31).is_err());
    let events = lists.events(id)?;
    assert_eq!(events.first().map(|event| event.body.as_str()), Some("Khách hẹn gọi lại chiều nay"));
    let activity: Vec<&str> = events.iter().filter(|event| event.kind == TaskEventKind::Activity).map(|event| event.body.as_str()).collect();
    assert!(activity.contains(&"Bạn tạo công việc"));
    assert!(activity.contains(&"Bạn đổi trạng thái Cần làm → Đang làm"));
    assert!(activity.contains(&"Bạn đổi ưu tiên Trung bình → Khẩn cấp"));
    lists.delete_comment(comment.id)?;
    assert!(lists.events(id)?.iter().all(|event| event.kind == TaskEventKind::Activity));
    let current = tasks.load(id)?.context("task")?;
    tasks.delete(id, current.revision)?;
    assert!(lists.events(id)?.is_empty(), "events go with the task");
    Ok(())
}

#[test]
fn activity_lines_name_each_change_once() -> Result<()> {
    let before = task("A")?.content;
    let mut after = before.clone();
    assert!(activity_lines(Some(&before), &after, &|_| String::new()).is_empty());
    after.list_id = Some(3);
    after.title = "B".into();
    let lines = activity_lines(Some(&before), &after, &|list| format!("“{list:?}”"));
    assert_eq!(lines, ["Bạn chuyển sang “Some(3)”", "Bạn đổi tên thành “B”"]);
    Ok(())
}
