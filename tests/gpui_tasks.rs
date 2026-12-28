//! "Công việc" of the GPUI window, on GPUI's test platform: no display, no network. The test is the
//! worker: it runs the jobs on a database in memory and sends the answers back.
#![cfg(feature = "gpui-tests")]

use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use chrono::{Duration, Local, NaiveTime};
use gpui::{
    point, px, AppContext, ClipboardEntry, ClipboardItem, ClipboardString, Entity, Image, ImageFormat, KeyUpEvent,
    Keystroke, Modifiers, MouseButton, TestAppContext, VisualTestContext,
};
use gpui_component::Root;
use tokio::sync::mpsc::UnboundedReceiver;
use zalo_rust::account_manager::{account_epoch, set_active_uin};
use zalo_rust::app_core::events::{GuiEvent, GuiTx, UpdateCheckResult};
use zalo_rust::app_core::model::lock::LockModel;
use zalo_rust::app_core::model::stored_list::{Account, StoredList};
use zalo_rust::app_core::model::task_view::PageView;
use zalo_rust::app_core::model::tasks::Tasks;
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::worker::{WorkerCmd, WORKER_TX};
use zalo_rust::app_lock::{create_hidden_pin_digest, AppLockConfig};
use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::gpui_ui::bridge::event_channel;
use zalo_rust::gpui_ui::shell::{Shell, Start};
use zalo_rust::gpui_ui::shortcuts::{
    DUPLICATE_TASK_KEYS, NEW_KEYS, PAGE_KEYS, QUIT_KEYS, SAVE_KEYS, TASK_CAPTURE_KEYS,
};
use zalo_rust::gpui_ui::theme::Palette;
use zalo_rust::gpui_ui::views::tasks_fields::TaskField;
use zalo_rust::gpui_ui::views::workspace::Workspace;
use zalo_rust::login::unix_now;
use zalo_rust::note_message::MessageImport;
use zalo_rust::personal_tasks::{PersonalTask, TaskKind, TaskRepeat, TaskState};
use zalo_rust::store::MessageStore;
use zalo_rust::task_work::{ListOp, TaskJob, TaskReply, TaskWork};
use zalo_rust::ui_core::navigation::Page;
use zalo_rust::ui_core::overlay::Overlay;

/// Moves the text cursor to the end of the whole text.
const TEXT_END: &str = if cfg!(target_os = "macos") { "cmd-down" } else { "ctrl-end" };
const UIN: &str = "1000000000001";
/// Where the titles of the list are.
const TITLES: f32 = 640.0;

/// The commands sent to the worker. One test uses them at a time.
fn worker() -> MutexGuard<'static, UnboundedReceiver<WorkerCmd>> {
    static COMMANDS: OnceLock<Mutex<UnboundedReceiver<WorkerCmd>>> = OnceLock::new();
    let commands = COMMANDS.get_or_init(|| {
        let dir = Box::leak(Box::new(tempfile::tempdir().unwrap()));
        std::env::set_current_dir(dir.path()).unwrap();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        assert!(WORKER_TX.set(tx).is_ok());
        Mutex::new(rx)
    });
    let mut commands = commands.lock().unwrap_or_else(PoisonError::into_inner);
    while commands.try_recv().is_ok() {}
    commands
}

fn at(day: i64, hour: u32) -> i64 {
    let time = NaiveTime::from_hms_opt(hour, 0, 0).unwrap();
    let day = Local::now().date_naive() + Duration::days(day);
    day.and_time(time).and_local_timezone(Local).unwrap().timestamp_millis()
}

/// The database, with what a test needs stored in it.
struct Stored {
    store: MessageStore,
    saved: u32,
}

impl Stored {
    fn new() -> Self {
        Self { store: MessageStore::open(":memory:").unwrap(), saved: 0 }
    }

    fn run(&self, job: &TaskJob) -> TaskReply {
        // Dropping it cancels the request.
        let mut work = TaskWork::default();
        let request = work.begin(UIN, 0);
        job.execute(&self.store, &request, chrono::Utc::now().timestamp_millis()).unwrap()
    }

    fn task(&mut self, title: &str, change: impl FnOnce(&mut PersonalTask)) -> i64 {
        let mut task = PersonalTask::new(UIN, TaskKind::Work).unwrap();
        task.content.title = title.into();
        change(&mut task);
        self.saved += 1;
        let token = format!("{:032x}", self.saved);
        match self.run(&TaskJob::Save { task: Box::new(task), token }) {
            TaskReply::Saved(task) => task.id.unwrap(),
            _ => panic!("not saved"),
        }
    }

    fn list(&self, name: &str) -> i64 {
        match self.run(&TaskJob::ListOp(ListOp::CreateList { name: name.into(), color: [1, 2, 3] })) {
            TaskReply::Catalog { created, .. } => created.unwrap(),
            _ => panic!("not made"),
        }
    }

    fn all(&self) -> Vec<PersonalTask> {
        match self.run(&TaskJob::List) {
            TaskReply::Listed(tasks) => tasks,
            _ => panic!("not read"),
        }
    }

    fn titles(&self) -> Vec<String> {
        let mut titles: Vec<_> = self.all().into_iter().map(|task| task.content.title).collect();
        titles.sort();
        titles
    }

    fn get(&self, id: i64) -> PersonalTask {
        self.all().into_iter().find(|task| task.id == Some(id)).expect("stored")
    }
}

struct App<'a> {
    shell: Entity<Shell>,
    events: GuiTx,
    commands: MutexGuard<'static, UnboundedReceiver<WorkerCmd>>,
    stored: Stored,
    cx: &'a mut VisualTestContext,
}

impl App<'_> {
    fn workspace(&self) -> Entity<Workspace> {
        self.cx.read(|cx| self.shell.read(cx).workspace().cloned()).expect("signed in")
    }

    fn read<R>(&self, read: impl FnOnce(&Workspace) -> R) -> R {
        let workspace = self.workspace();
        self.cx.read(|cx| read(workspace.read(cx)))
    }

    fn tasks<R>(&self, read: impl FnOnce(&Tasks) -> R) -> R {
        self.read(|workspace| read(workspace.tasks()))
    }

    fn open_task(&self) -> Option<i64> {
        self.tasks(|tasks| tasks.detail.open_id())
    }

    fn has_pane(&self) -> bool {
        self.tasks(|tasks| tasks.detail.editor.is_some())
    }

    fn types_in(&mut self, field: TaskField) -> bool {
        let workspace = self.workspace();
        self.cx.update(|window, cx| workspace.read(cx).is_task_field_focused(field, window, cx))
    }

    fn toasts(&self) -> Vec<String> {
        self.cx.read(|cx| self.shell.read(cx).toasts().read(cx).texts().map(str::to_owned).collect())
    }

    fn top(&self) -> Option<Overlay> {
        self.cx.read(|cx| self.shell.read(cx).top_overlay())
    }

    /// Be the worker for the next job of the tasks. Returns whether there was one.
    fn do_job(&mut self) -> bool {
        while let Ok(command) = self.commands.try_recv() {
            let WorkerCmd::PersonalTask { request, job } = command else { continue };
            let now = chrono::Utc::now().timestamp_millis();
            let result = job.execute(&self.stored.store, &request, now).map_err(|error| error.to_string());
            assert!(self.events.send(GuiEvent::PersonalTask { request, result }).is_ok());
            return true;
        }
        false
    }

    /// Be the worker until it has nothing to do.
    fn work(&mut self) {
        self.cx.run_until_parked();
        for _ in 0..20 {
            let mut worked = false;
            while self.do_job() {
                worked = true;
            }
            // A slow computer takes the next event after a pause.
            for _ in 0..3 {
                self.cx.executor().advance_clock(std::time::Duration::from_millis(1));
                self.cx.run_until_parked();
            }
            // What came after a pause may have asked for more.
            if !worked && self.commands.is_empty() {
                return;
            }
        }
        panic!("the page keeps asking for work");
    }

    /// Let `seconds` pass.
    fn wait(&mut self, seconds: u64) {
        for _ in 0..seconds {
            self.cx.executor().advance_clock(std::time::Duration::from_secs(1));
            self.cx.run_until_parked();
        }
        self.work();
    }

    fn keys(&mut self, keys: &str) {
        let os = self.cx.read(|cx| cx.platform_info().os);
        for key in keys.split(' ') {
            self.cx.simulate_keystrokes(key);
            let keystroke = Keystroke::parse_with_os(key, os).unwrap();
            self.cx.simulate_event(KeyUpEvent { keystroke });
        }
        self.work();
    }

    fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.work();
    }

    fn click(&mut self, x: f32, y: f32) {
        self.cx.simulate_click(point(px(x), px(y)), Modifiers::none());
        self.work();
    }

    fn right_click(&mut self, x: f32, y: f32) {
        self.cx.simulate_mouse_down(point(px(x), px(y)), MouseButton::Right, Modifiers::none());
        self.cx.simulate_mouse_up(point(px(x), px(y)), MouseButton::Right, Modifiers::none());
        self.work();
    }

    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        let (from, to) = (point(px(from.0), px(from.1)), point(px(to.0), px(to.1)));
        self.cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        for part in 1..=4 {
            let place = from + (to - from) * (part as f32 / 4.0);
            self.cx.simulate_mouse_move(place, Some(MouseButton::Left), Modifiers::none());
            self.cx.run_until_parked();
        }
        self.cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        self.work();
    }

    /// Click down the column `x` until `is_it` holds.
    fn click_until(&mut self, x: f32, (from, to): (f32, f32), is_it: impl Fn(&Self) -> bool) {
        let mut y = from;
        while y < to {
            self.click(x, y);
            if is_it(self) {
                return;
            }
            y += 6.0;
        }
        panic!("nothing at {x} from {from} to {to}");
    }

    /// Open the task `id` from the list with the keyboard.
    fn open_from_list(&mut self, id: i64) {
        self.walk_to(id);
        self.keys("enter");
    }

    fn walk_to(&mut self, id: i64) {
        for _ in 0..30 {
            self.keys("down");
            if self.tasks(|tasks| tasks.view.cursor.is_some_and(|row| row.id == id)) {
                return;
            }
        }
        panic!("{id} is not in the list");
    }
}

fn an() -> Thread {
    let messages =
        vec![ChatMessage {
            id: "1001".into(), sender: "An".into(), text: "Gửi báo cáo".into(), ..Default::default()
        }];
    let mut thread = Thread { id: "101".into(), name: "An".into(), messages, ..Thread::default() };
    thread.presentation.is_friend = Some(true);
    thread
}

/// The window with `stored` in the database, showing "Công việc".
fn open(stored: Stored, cx: &mut TestAppContext) -> App<'_> {
    let mut app = open_messages(stored, cx);
    app.keys(PAGE_KEYS[5]);
    assert_eq!(app.read(Workspace::page), Page::Tasks);
    app
}

fn open_messages(stored: Stored, cx: &mut TestAppContext) -> App<'_> {
    open_with(stored, AppSettings::default(), cx)
}

fn open_with(stored: Stored, settings: AppSettings, cx: &mut TestAppContext) -> App<'_> {
    let commands = worker();
    set_active_uin(UIN);
    cx.update(|cx| zalo_rust::gpui_ui::init(Palette::built_in(true), "", cx).unwrap());
    let (events, source) = event_channel();
    let account = Account { uin: UIN.into(), name: "Người dùng thử".into(), ..Account::default() };
    let start = Start {
        settings,
        account: Some(account.clone()),
        expired: None,
        lock: LockModel::new(AppLockConfig::default(), false, false, unix_now()),
        has_accounts: true,
    };
    let mut shell = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Shell::new(start, source, window, cx));
        shell = Some(view.clone());
        Root::new(view, window, cx)
    });
    cx.update(|window, _| window.activate_window());
    cx.simulate_resize(gpui::size(px(1340.0), px(860.0)));
    cx.run_until_parked();
    let list = StoredList {
        account,
        epoch: account_epoch(),
        threads: vec![an()],
        labels: Some(Default::default()),
        ..Default::default()
    };
    assert!(events.send(GuiEvent::StoredListLoaded(Box::new(list))).is_ok());
    let mut app = App { shell: shell.unwrap(), events, commands, stored, cx };
    app.work();
    app
}

#[gpui::test]
fn the_page_reads_tasks_and_lists_and_counts_the_overdue_ones(cx: &mut TestAppContext) {
    let mut stored = Stored::new();
    stored.task("Quá hạn", |task| task.content.due_at_ms = Some(at(-2, 9)));
    stored.task("Sau này", |task| task.content.due_at_ms = Some(at(3, 9)));
    stored.list("Dự án");
    let app = open(stored, cx);
    app.tasks(|tasks| {
        assert!(tasks.loaded && tasks.catalog_loaded && !tasks.loading);
        assert_eq!((tasks.tasks.len(), tasks.lists.len()), (2, 1));
        assert_eq!(tasks.view.visible_keys.len(), 2);
        assert_eq!(tasks.overdue_badge(chrono::Utc::now().timestamp_millis()), "1");
    });
}

#[gpui::test]
fn a_new_task_is_typed_saved_and_kept_open(cx: &mut TestAppContext) {
    let mut app = open(Stored::new(), cx);
    app.keys(NEW_KEYS);
    assert!(app.has_pane());
    app.type_text("Gọi khách");
    app.keys(SAVE_KEYS);
    assert_eq!(app.stored.titles(), ["Gọi khách"]);
    app.keys("escape");
    assert!(!app.has_pane(), "nothing unsaved keeps it open");
}

#[gpui::test]
fn an_open_task_saves_itself_after_a_pause(cx: &mut TestAppContext) {
    let mut stored = Stored::new();
    let id = stored.task("Báo cáo", |_| {});
    let mut app = open(stored, cx);
    app.open_from_list(id);
    assert_eq!(app.open_task(), Some(id));
    app.keys("end");
    app.type_text(" quý");
    assert_eq!(app.stored.get(id).content.title, "Báo cáo", "not while the user types");
    app.wait(5);
    assert_eq!(app.stored.get(id).content.title, "Báo cáo quý");
    assert_eq!(app.open_task(), Some(id));
}

#[gpui::test]
fn unsaved_changes_are_asked_about_and_can_be_dropped(cx: &mut TestAppContext) {
    let mut app = open(Stored::new(), cx);
    app.keys(NEW_KEYS);
    app.type_text("Nháp");
    app.keys("escape");
    assert!(app.tasks(|tasks| tasks.detail.confirm_discard));
    app.keys("escape");
    assert!(app.has_pane() && !app.tasks(|tasks| tasks.detail.confirm_discard), "Escape goes on editing");
    app.keys("escape");
    assert!(app.tasks(|tasks| tasks.detail.confirm_discard));
    // The buttons are "Bỏ thay đổi", "Tiếp tục sửa" and "Lưu".
    app.keys("tab enter");
    assert!(!app.has_pane());
    assert!(app.stored.all().is_empty());
    app.keys(PAGE_KEYS[2]);
    assert_eq!(app.read(Workspace::page), Page::Contacts);
}

#[gpui::test]
fn an_open_task_goes_along_to_the_other_pages(cx: &mut TestAppContext) {
    let mut app = open(Stored::new(), cx);
    app.keys(NEW_KEYS);
    app.type_text("Gửi báo giá");
    app.keys(PAGE_KEYS[0]);
    assert_eq!(app.read(Workspace::page), Page::Messages);
    assert!(app.has_pane() && !app.tasks(|tasks| tasks.detail.confirm_discard), "nothing is lost, nothing is asked");
    assert!(app.cx.debug_bounds("Tạo công việc").is_some(), "its window is over the conversation");
    app.type_text(" cho An");
    app.keys(SAVE_KEYS);
    assert_eq!(app.stored.titles(), ["Gửi báo giá cho An"]);
}

#[gpui::test]
fn an_open_task_saves_itself_over_a_conversation(cx: &mut TestAppContext) {
    let mut stored = Stored::new();
    let id = stored.task("Báo giá", |_| {});
    let mut app = open(stored, cx);
    app.open_from_list(id);
    app.keys("end");
    app.type_text(" gấp");
    app.keys(PAGE_KEYS[0]);
    app.click(700.0, 785.0);
    app.keys("escape");
    assert!(app.has_pane(), "the key was for the conversation");
    app.wait(5);
    assert_eq!(app.stored.titles(), ["Báo giá gấp"]);
    app.keys(PAGE_KEYS[2]);
    assert!(app.has_pane());
}

#[gpui::test]
fn a_new_task_over_a_conversation_is_asked_about_there(cx: &mut TestAppContext) {
    let mut app = open(Stored::new(), cx);
    app.keys(NEW_KEYS);
    app.type_text("Nháp");
    app.keys(PAGE_KEYS[0]);
    app.keys("escape");
    assert_eq!(app.read(Workspace::page), Page::Messages);
    assert!(app.tasks(|tasks| tasks.detail.confirm_discard));
    app.keys("tab enter");
    assert!(!app.has_pane() && app.stored.all().is_empty());
}

#[gpui::test]
fn an_unsaved_task_keeps_the_app_open(cx: &mut TestAppContext) {
    let mut app = open(Stored::new(), cx);
    app.keys(NEW_KEYS);
    app.type_text("Nháp");
    app.keys(QUIT_KEYS);
    assert!(app.has_pane());
    assert!(app.tasks(|tasks| tasks.detail.confirm_discard), "the user is asked");
}

/// The commands that download a release, sent since the last call.
fn updates_asked(app: &mut App) -> usize {
    let commands = std::iter::from_fn(|| app.commands.try_recv().ok());
    commands.filter(|command| matches!(command, WorkerCmd::DownloadAndApplyUpdate { .. })).count()
}

#[gpui::test]
fn an_unsaved_task_keeps_an_update_from_being_installed(cx: &mut TestAppContext) {
    let mut app = open(Stored::new(), cx);
    app.keys(NEW_KEYS);
    app.type_text("Nháp");
    let release = UpdateCheckResult {
        current_version: "1.0.0".into(),
        latest_version: "99.0.0".into(),
        has_update: true,
        release_title: String::new(),
        release_notes: String::new(),
        html_url: String::new(),
        download_url: Some("https://example.com/tep".into()),
        asset_name: Some("tep".into()),
        asset_size: 1,
        expected_sha256: Some("0".repeat(64)),
        published_at: String::new(),
    };
    let install = |app: &mut App| {
        let button = app.cx.debug_bounds("Cập nhật ngay").expect("the window is open").center();
        app.cx.simulate_click(button, Modifiers::none());
        app.cx.run_until_parked();
    };
    let found = GuiEvent::UpdateCheckFinished { result: Ok(release), silent: false };
    assert!(app.events.send(found).is_ok());
    app.wait(1);
    install(&mut app);
    assert_eq!(updates_asked(&mut app), 0, "the app would start again without the draft");
    assert!(app.has_pane() && app.tasks(|tasks| tasks.detail.confirm_discard), "the user is asked");

    // The draft came while the file was on its way: what is in place already waits for the answer.
    let installed = GuiEvent::UpdateAppliedAndRestarting { version: "99.0.0".into(), program: "moi".into() };
    assert!(app.events.send(installed).is_ok());
    app.wait(1);
    assert!(app.has_pane());
    assert!(app.tasks(|tasks| tasks.detail.confirm_discard));
    assert!(app.cx.debug_bounds("Cập nhật ngay").is_none(), "the question is not covered");
    app.keys("tab enter");
    assert!(!app.has_pane());
    let button = app.cx.debug_bounds("Đã cài v99.0.0, chờ mở lại").expect("in the title bar").center();
    app.cx.simulate_click(button, Modifiers::none());
    app.work();
    assert_eq!(updates_asked(&mut app), 0, "it is in place already");
}

#[gpui::test]
fn the_box_of_ctrl_j_adds_a_task_from_any_page_and_undoes_it(cx: &mut TestAppContext) {
    let mut app = open_messages(Stored::new(), cx);
    app.keys(TASK_CAPTURE_KEYS);
    assert_eq!(app.top(), Some(Overlay::TaskCapture));
    app.type_text("Họp nhóm mai 9h");
    app.keys("enter");
    assert_eq!(app.top(), None, "it closes once the task is stored");
    let tasks = app.stored.all();
    assert_eq!(tasks.len(), 1);
    assert_eq!((tasks[0].content.title.as_str(), tasks[0].content.due_at_ms), ("Họp nhóm", Some(at(1, 9))));
    assert_eq!(app.read(Workspace::page), Page::Messages);
    assert_eq!(app.toasts().len(), 1);
    let (id, revision) = (tasks[0].id.unwrap(), tasks[0].revision);
    app.workspace().update(app.cx, |view, cx| view.undo_task_create(UIN, id, revision, cx));
    app.work();
    assert!(app.stored.all().is_empty());
}

#[gpui::test]
fn shift_enter_keeps_the_box_open_and_escape_closes_it(cx: &mut TestAppContext) {
    let mut app = open(Stored::new(), cx);
    app.keys(TASK_CAPTURE_KEYS);
    app.type_text("Một");
    app.keys("shift-enter");
    assert_eq!(app.stored.titles(), ["Một"]);
    assert_eq!(app.top(), Some(Overlay::TaskCapture));
    app.type_text("Hai");
    app.keys("enter");
    assert_eq!(app.stored.titles(), ["Hai", "Một"], "the field was emptied for the second one");
    app.keys(TASK_CAPTURE_KEYS);
    app.keys("escape");
    assert_eq!(app.top(), None);
    assert!(app.tasks(|tasks| tasks.quick.capture.is_none()));
}

#[gpui::test]
fn a_row_box_adds_a_task_to_its_group(cx: &mut TestAppContext) {
    let mut app = open(Stored::new(), cx);
    app.click_until(500.0, (150.0, 260.0), |app| app.tasks(|tasks| tasks.quick.slot.is_some()));
    app.type_text("Đi chợ");
    app.keys("enter");
    let tasks = app.stored.all();
    assert_eq!(tasks[0].content.title, "Đi chợ");
    let due = chrono::DateTime::from_timestamp_millis(tasks[0].content.due_at_ms.unwrap()).unwrap();
    assert_eq!(due.with_timezone(&Local).date_naive(), Local::now().date_naive(), "the box of today");
    app.keys("escape");
    assert!(app.tasks(|tasks| tasks.quick.slot.is_none()), "Escape closes the box");
}

#[gpui::test]
fn keys_walk_the_list_open_and_complete(cx: &mut TestAppContext) {
    let mut stored = Stored::new();
    let first = stored.task("Một", |task| task.content.due_at_ms = Some(at(1, 9)));
    let second = stored.task("Hai", |task| task.content.due_at_ms = Some(at(2, 9)));
    let mut app = open(stored, cx);
    app.keys("down");
    assert_eq!(app.tasks(|tasks| tasks.view.cursor.map(|row| row.id)), Some(first));
    app.keys("down");
    app.keys("secondary-enter");
    assert_eq!(app.stored.get(second).content.state, TaskState::Completed);
    assert_eq!(app.stored.get(first).content.state, TaskState::Todo);
    app.keys("/");
    app.type_text("Một");
    assert_eq!(app.tasks(|tasks| tasks.view.filter.query.clone()), "Một");
}

#[gpui::test]
fn a_task_with_open_subtasks_asks_what_to_do_with_them(cx: &mut TestAppContext) {
    let mut stored = Stored::new();
    let parent = stored.task("Cha", |_| {});
    let kid = stored.task("Con", |task| task.content.parent_id = Some(parent));
    let mut app = open(stored, cx);
    app.keys("down");
    app.keys("secondary-enter");
    assert!(app.tasks(|tasks| tasks.follow_ask.is_some()));
    app.keys("escape");
    assert!(app.tasks(|tasks| tasks.follow_ask.is_none()));
    assert_eq!(app.stored.get(parent).content.state, TaskState::Todo);
    app.keys("secondary-enter");
    app.keys("tab enter");
    assert_eq!(app.stored.get(parent).content.state, TaskState::Completed);
    assert_eq!(app.stored.get(kid).content.state, TaskState::Todo, "only the task itself");
}

#[gpui::test]
fn deleting_asks_first(cx: &mut TestAppContext) {
    let mut stored = Stored::new();
    stored.task("Xóa tôi", |_| {});
    let mut app = open(stored, cx);
    let ask = |app: &mut App<'_>| {
        let mut y = 150.0;
        while !app.tasks(|tasks| tasks.confirm_delete.is_some()) {
            assert!(y < 300.0, "no row with a menu");
            app.right_click(TITLES, y);
            // The last entry of the menu, whose first one is at the pointer.
            app.click(TITLES + 60.0, y + 350.0);
            y += 10.0;
        }
    };
    ask(&mut app);
    app.keys("escape");
    assert_eq!(app.stored.all().len(), 1);
    ask(&mut app);
    app.keys("tab tab enter");
    assert!(app.stored.all().is_empty());
}

#[gpui::test]
fn the_edge_of_a_column_is_dragged(cx: &mut TestAppContext) {
    let mut app = open(Stored::new(), cx);
    let width = |app: &App<'_>| app.tasks(|tasks| tasks.view.columns.shown().last().unwrap().2);
    let before = width(&app);
    // The last column ends 18 points before the page does, and its edge is in the gap before it.
    let edge = 1340.0 - 20.0 - 18.0 - before - 5.0;
    let mut y = 125.0;
    while width(&app) == before {
        assert!(y < 200.0, "no edge");
        app.drag((edge, y), (edge - 30.0, y));
        y += 8.0;
    }
    // The first step of the pointer only takes hold of the edge.
    let wider = width(&app) - before;
    assert!((20.0..=30.0).contains(&wider), "{wider}");
}

#[gpui::test]
fn a_card_dragged_to_another_column_changes_its_state(cx: &mut TestAppContext) {
    let mut stored = Stored::new();
    let id = stored.task("Thẻ", |_| {});
    let mut app = open(stored, cx);
    app.workspace().update(app.cx, |view, cx| view.show_task_layout(PageView::Board, cx));
    app.work();
    // The second column starts one column and its gap to the right.
    app.drag((560.0, 195.0), (790.0, 400.0));
    assert_eq!(app.stored.get(id).content.state, TaskState::Doing);
    assert!(!app.has_pane(), "a drag does not open the card");
    app.click(790.0, 195.0);
    assert_eq!(app.open_task(), Some(id));
}

#[gpui::test]
fn a_bar_of_the_timeline_moves_the_dates(cx: &mut TestAppContext) {
    let mut stored = Stored::new();
    let id = stored.task("Thanh", |task| {
        task.content.start_at_ms = Some(at(0, 9));
        task.content.due_at_ms = Some(at(2, 17));
    });
    let mut app = open(stored, cx);
    app.workspace().update(app.cx, |view, cx| view.show_task_layout(PageView::Timeline, cx));
    app.work();
    // Days are 36 points wide; the bar starts in the fourth one, after 212 points of names.
    let bar = 456.0 + 212.0 + 36.0 * 4.5;
    app.drag((bar, 219.0), (bar + 36.0, 219.0));
    let content = app.stored.get(id).content;
    assert_eq!((content.start_at_ms, content.due_at_ms), (Some(at(1, 9)), Some(at(3, 17))));
}

#[gpui::test]
fn subtasks_are_added_in_the_pane(cx: &mut TestAppContext) {
    let mut stored = Stored::new();
    let id = stored.task("Cha", |_| {});
    let mut app = open(stored, cx);
    app.open_from_list(id);
    let mut y = 790.0;
    while !app.types_in(TaskField::Subtask) {
        assert!(y > 300.0, "no box for subtasks");
        app.click(1100.0, y);
        y -= 8.0;
    }
    app.type_text("Con mai 9h");
    app.keys("enter");
    let kid = app.stored.all().into_iter().find(|task| task.content.parent_id == Some(id)).expect("added");
    assert_eq!((kid.content.title.as_str(), kid.content.due_at_ms), ("Con", Some(at(1, 9))));
    assert_eq!(app.open_task(), Some(id), "the pane stays");
}

#[gpui::test]
fn a_copy_is_opened_unsaved(cx: &mut TestAppContext) {
    let mut stored = Stored::new();
    let id = stored.task("Gốc", |_| {});
    let mut app = open(stored, cx);
    app.open_from_list(id);
    app.keys(DUPLICATE_TASK_KEYS);
    assert!(app.has_pane());
    assert_eq!(app.open_task(), None, "not stored yet");
    assert_eq!(app.stored.all().len(), 1);
    app.keys(SAVE_KEYS);
    assert_eq!(app.stored.all().len(), 2);
}

#[gpui::test]
fn one_turn_of_a_repeated_task_is_completed_alone(cx: &mut TestAppContext) {
    let mut stored = Stored::new();
    let id = stored.task("Tập", |task| {
        task.content.due_at_ms = Some(at(1, 6));
        task.content.repeat = TaskRepeat::Daily;
    });
    let mut app = open(stored, cx);
    app.keys("down");
    app.keys("secondary-enter");
    let content = app.stored.get(id).content;
    assert_eq!(content.state, TaskState::Todo);
    assert_eq!(content.periods.len(), 1);
    assert_eq!(content.periods[0].state, TaskState::Completed);
}

#[gpui::test]
fn a_message_becomes_a_task(cx: &mut TestAppContext) {
    let mut app = open_messages(Stored::new(), cx);
    let message = an().messages.remove(0);
    app.workspace().update(app.cx, |view, cx| view.make_task_of(&message, TaskKind::Work, cx));
    app.work();
    assert_eq!(app.read(Workspace::page), Page::Messages, "the task floats over the conversation");
    assert!(app.has_pane());
    app.keys(SAVE_KEYS);
    let task = app.stored.all().remove(0);
    assert_eq!(task.content.title, "Gửi báo cáo");
    assert_eq!(task.content.source.unwrap().message_id, "1001");
}

#[gpui::test]
fn a_failed_job_is_told_and_can_be_tried_again(cx: &mut TestAppContext) {
    let mut app = open(Stored::new(), cx);
    app.keys(NEW_KEYS);
    app.keys(SAVE_KEYS);
    assert!(app.has_pane(), "a task needs a title");
    assert!(app.stored.all().is_empty());
    assert!(app.tasks(|tasks| tasks.detail.editor.as_ref().is_some_and(|editor| !editor.error.is_empty())));
}

#[gpui::test]
fn a_property_is_typed_whole_in_the_popover_that_added_it(cx: &mut TestAppContext) {
    let mut stored = Stored::new();
    let id = stored.task("Hẹn", |_| {});
    let mut app = open(stored, cx);
    app.open_from_list(id);
    // The chips are in a few lines; the place of one depends on the width of the texts.
    let mut x = 900.0;
    'found: while x < 1330.0 {
        let mut y = 230.0;
        while y < 420.0 {
            app.click(x, y);
            if app.types_in(TaskField::Location) {
                break 'found;
            }
            if app.read(Workspace::has_task_card) {
                app.keys("escape");
            }
            y += 12.0;
        }
        x += 20.0;
    }
    app.type_text("P");
    app.type_text("hòng 2");
    let place = app.tasks(|tasks| tasks.detail.editor.as_ref().unwrap().task.content.location.clone());
    assert_eq!(place, "Phòng 2");
    app.keys("enter");
    assert!(!app.read(Workspace::has_task_card));
    app.wait(5);
    assert_eq!(app.stored.get(id).content.location, "Phòng 2", "it saves itself once the popover is closed");
}

#[gpui::test]
fn a_popover_does_not_outlive_its_pane(cx: &mut TestAppContext) {
    let mut stored = Stored::new();
    let id = stored.task("Việc", |task| task.content.due_at_ms = Some(at(1, 9)));
    let mut app = open(stored, cx);
    app.open_from_list(id);
    app.click_until(920.0, (190.0, 260.0), |app| app.read(Workspace::has_task_card));
    app.keys(SAVE_KEYS);
    assert!(!app.has_pane());
    assert!(!app.read(Workspace::has_task_card));
    app.keys(NEW_KEYS);
    assert!(app.has_pane(), "the page has its keys back");
}

#[gpui::test]
fn page_keys_wait_for_an_answer(cx: &mut TestAppContext) {
    let mut app = open(Stored::new(), cx);
    app.keys(NEW_KEYS);
    app.type_text("Nháp");
    app.keys("escape");
    app.keys(PAGE_KEYS[0]);
    app.keys(TASK_CAPTURE_KEYS);
    assert_eq!((app.read(Workspace::page), app.top()), (Page::Tasks, None));
    app.keys("escape");
    assert!(!app.tasks(|tasks| tasks.detail.confirm_discard), "the question still has the keys");
}

#[gpui::test]
fn a_save_during_a_read_is_not_lost(cx: &mut TestAppContext) {
    let mut stored = Stored::new();
    let id = stored.task("Một", |_| {});
    let mut app = open(stored, cx);
    app.walk_to(id);
    app.cx.simulate_keystrokes("enter");
    assert!(app.do_job(), "the task is read");
    app.cx.run_until_parked();
    // Its comments are still being read.
    assert!(app.has_pane() && app.tasks(|tasks| tasks.loading));
    app.cx.simulate_input(" hai");
    app.cx.simulate_keystrokes(SAVE_KEYS);
    assert_eq!(app.stored.get(id).content.title, "Một");
    app.work();
    assert_eq!(app.stored.get(id).content.title, "Một hai");
    assert!(!app.has_pane());
}

#[gpui::test]
fn what_is_typed_during_a_save_is_kept(cx: &mut TestAppContext) {
    let mut app = open(Stored::new(), cx);
    app.keys(NEW_KEYS);
    app.type_text("Một");
    // The worker answers only after more was typed.
    app.cx.simulate_keystrokes(SAVE_KEYS);
    app.cx.simulate_input(" hai");
    app.work();
    assert_eq!(app.stored.titles(), ["Một"]);
    assert!(app.has_pane());
    app.wait(5);
    assert_eq!(app.stored.titles(), ["Một hai"]);
}

#[gpui::test]
fn a_minimized_column_keeps_its_keys(cx: &mut TestAppContext) {
    let mut stored = Stored::new();
    let id = stored.task("Việc", |_| {});
    let mut app = open(stored, cx);
    app.open_from_list(id);
    // "Thu nhỏ" does nothing to the column until it floats.
    app.click(1252.0, 52.0);
    app.keys("escape");
    assert!(!app.has_pane());
}

#[gpui::test]
fn the_description_is_typed_in_blocks_and_saved(cx: &mut TestAppContext) {
    let mut stored = Stored::new();
    let id = stored.task("Việc", |task| task.content.description = "Một\nHai".into());
    let mut app = open(stored, cx);
    app.open_from_list(id);
    let workspace = app.workspace();
    let blocks = app.cx.read(|cx| workspace.read(cx).description_blocks().cloned()).expect("drawn");
    let field = app.cx.read(|cx| blocks.read(cx).field(0).cloned()).expect("a line");
    app.cx.update(|window, cx| field.update(cx, |field, cx| field.focus(window, cx)));
    app.keys(TEXT_END);
    app.type_text(" ba");
    app.wait(5);
    assert_eq!(app.stored.get(id).content.description, "Một\nHai ba");
    app.keys(SAVE_KEYS);
    assert!(!app.has_pane(), "Ctrl+S reaches the page from the text");
}

#[gpui::test]
fn text_copied_with_a_picture_of_it_is_pasted_as_text(cx: &mut TestAppContext) {
    let mut stored = Stored::new();
    let id = stored.task("Việc", |task| task.content.description = "Bảng:".into());
    let mut app = open(stored, cx);
    app.open_from_list(id);
    let workspace = app.workspace();
    let blocks = app.cx.read(|cx| workspace.read(cx).description_blocks().cloned()).expect("drawn");
    let field = app.cx.read(|cx| blocks.read(cx).field(0).cloned()).expect("a line");
    app.cx.update(|window, cx| field.update(cx, |field, cx| field.focus(window, cx)));
    app.keys(TEXT_END);
    let picture = Image::from_bytes(ImageFormat::Png, vec![1, 2, 3]);
    let entries = vec![ClipboardEntry::String(ClipboardString::new(" 1 2".into())), ClipboardEntry::Image(picture)];
    app.cx.write_to_clipboard(ClipboardItem { entries });
    app.keys("secondary-v");
    app.wait(5);
    assert_eq!(app.stored.get(id).content.description, "Bảng: 1 2");
}

#[gpui::test]
fn a_hidden_conversation_is_not_offered_for_a_task(cx: &mut TestAppContext) {
    let (salt, hash) = zalo_rust::app_lock::create_hidden_pin_digest("1357").unwrap();
    let mut hidden = AppSettings::default();
    hidden.hidden_threads.insert("101".into());
    (hidden.hidden_chat_pin_enabled, hidden.hidden_chat_pin_salt, hidden.hidden_chat_pin_hash) = (true, salt, hash);
    for (settings, offered) in [(AppSettings::default(), true), (hidden, false)] {
        let mut stored = Stored::new();
        stored.task("Báo cáo", |_| {});
        let mut app = open_with(stored, settings, cx);
        app.keys(PAGE_KEYS[5]);
        let send = (120..400).step_by(12).find_map(|y| {
            app.right_click(TITLES, y as f32);
            app.cx.debug_bounds("Gửi vào hội thoại…")
        });
        let send = send.expect("in the menu of the task").center();
        app.click(send.x.as_f32(), send.y.as_f32());
        assert!(app.tasks(|tasks| tasks.view.send.is_some()));
        assert_eq!(app.cx.debug_bounds("An").is_some(), offered);
    }
}

#[gpui::test]
fn tasks_of_a_hidden_conversation_come_with_its_pin_and_go_with_the_lock(cx: &mut TestAppContext) {
    let mut stored = Stored::new();
    let message = ChatMessage { id: "7".into(), text: "Bí mật".into(), ..ChatMessage::default() };
    let source = MessageImport::new(UIN, "101", &message, false).unwrap().source;
    let secret = stored.task("Kín", |task| {
        task.content.source = Some(source);
        task.content.due_at_ms = Some(at(-2, 9));
    });
    stored.task("Thường", |_| {});
    let (salt, hash) = create_hidden_pin_digest("1357").unwrap();
    let settings = serde_json::from_value(serde_json::json!({
        "hidden_threads": ["101"], "hidden_chat_pin_enabled": true,
        "hidden_chat_pin_salt": salt, "hidden_chat_pin_hash": hash,
    }));
    let mut app = open_with(stored, settings.unwrap(), cx);
    app.keys(PAGE_KEYS[5]);
    let shown =
        |app: &App| app.tasks(|tasks| tasks.tasks.iter().map(|task| task.content.title.clone()).collect::<Vec<_>>());
    let badge = |app: &App| app.tasks(|tasks| tasks.overdue_badge(chrono::Utc::now().timestamp_millis()));
    assert_eq!((shown(&app), badge(&app)), (vec!["Thường".to_owned()], String::new()));

    let view = app.workspace();
    app.cx.update(|_, cx| view.update(cx, |view, cx| view.unlock_thread("101".into(), cx)));
    app.work();
    app.keys(PAGE_KEYS[5]);
    assert_eq!((shown(&app).len(), badge(&app)), (2, "1".to_owned()));
    app.open_from_list(secret);
    app.type_text("!");
    assert_eq!(app.open_task(), Some(secret));

    app.cx.update(|_, cx| view.update(cx, |view, cx| view.lock_hidden(cx)));
    app.wait(3);
    assert!(!app.has_pane());
    assert_eq!((shown(&app), badge(&app)), (vec!["Thường".to_owned()], String::new()));

    app.cx.update(|_, cx| view.update(cx, |view, cx| view.unlock_thread("101".into(), cx)));
    app.work();
    assert_ne!(app.read(Workspace::page), Page::Tasks, "the user stays in the conversation");
    app.keys(PAGE_KEYS[5]);
    assert_eq!(app.open_task(), Some(secret), "what was typed is back");
    app.wait(3);
    assert!(app.stored.get(secret).content.title.contains('!'));
}

#[gpui::test]
fn a_hidden_task_does_not_stay_over_another_page(cx: &mut TestAppContext) {
    let locks: [fn(&mut Workspace, &mut gpui::Context<Workspace>); 2] = [Workspace::lock_hidden, Workspace::lock];
    for lock in locks {
        let mut stored = Stored::new();
        let message = ChatMessage { id: "7".into(), text: "Bí mật".into(), ..ChatMessage::default() };
        let source = MessageImport::new(UIN, "101", &message, false).unwrap().source;
        let secret = stored.task("Kín", |task| task.content.source = Some(source));
        let (salt, hash) = create_hidden_pin_digest("1357").unwrap();
        let settings = serde_json::from_value(serde_json::json!({
            "hidden_threads": ["101"], "hidden_chat_pin_enabled": true,
            "hidden_chat_pin_salt": salt, "hidden_chat_pin_hash": hash,
        }));
        let mut app = open_with(stored, settings.unwrap(), cx);
        let view = app.workspace();
        app.cx.update(|_, cx| view.update(cx, |view, cx| view.unlock_thread("101".into(), cx)));
        app.work();
        app.keys(PAGE_KEYS[5]);
        app.open_from_list(secret);
        app.type_text("!");
        app.keys(PAGE_KEYS[2]);
        assert!(app.has_pane() && app.cx.debug_bounds("Đóng (Esc)").is_some(), "it floats over the contacts");

        app.cx.update(|_, cx| view.update(cx, lock));
        app.wait(3);
        for page in [PAGE_KEYS[0], PAGE_KEYS[2], PAGE_KEYS[5]] {
            app.keys(page);
            assert!(!app.has_pane() && app.cx.debug_bounds("Đóng (Esc)").is_none(), "{page}");
        }
    }
}

/// The session of the account on screen ends, and `uin` signs in.
fn sign_in_as(app: &mut App, uin: &str) {
    assert!(app.events.send(GuiEvent::LoggedOut).is_ok());
    app.work();
    set_active_uin(uin);
    let account = Account { uin: uin.into(), name: "Người khác".into(), ..Account::default() };
    let login = GuiEvent::LoginSuccess { name: account.name.clone(), uin: uin.into(), avatar: None };
    assert!(app.events.send(login).is_ok());
    let labels = Some(Default::default());
    let list = StoredList { account, epoch: account_epoch(), threads: vec![an()], labels, ..Default::default() };
    assert!(app.events.send(GuiEvent::StoredListLoaded(Box::new(list))).is_ok());
    app.work();
    assert_eq!(app.read(|view| view.account().uin.clone()), uin);
}

#[gpui::test]
fn an_unsaved_task_over_a_conversation_waits_for_its_account(cx: &mut TestAppContext) {
    const NEXT: &str = "1000000000002";
    let mut stored = Stored::new();
    let id = stored.task("Báo giá", |_| {});
    // A task that was never stored, and a stored one that was changed.
    for (is_new, title) in [(true, "Nháp"), (false, "Báo giá gấp")] {
        let mut app = open(stored, cx);
        if is_new {
            app.keys(NEW_KEYS);
            app.type_text(title);
        } else {
            app.open_from_list(id);
            app.keys("end");
            app.type_text(" gấp");
        }
        app.keys(PAGE_KEYS[0]);
        assert!(app.has_pane());

        sign_in_as(&mut app, NEXT);
        for page in [PAGE_KEYS[0], PAGE_KEYS[2], PAGE_KEYS[5]] {
            app.keys(page);
            app.wait(3);
            assert!(!app.has_pane() && app.cx.debug_bounds("Đóng (Esc)").is_none(), "{page} of another account");
        }
        assert!(app.tasks(|tasks| tasks.tasks.is_empty()));
        assert_eq!(app.stored.titles(), ["Báo giá"], "nothing was stored for either");

        sign_in_as(&mut app, UIN);
        let kept = app.tasks(|tasks| tasks.detail.editor.as_ref().map(|editor| editor.task.content.title.clone()));
        assert_eq!(kept.as_deref(), Some(title), "what was typed is back");
        app.keys(SAVE_KEYS);
        assert!(app.stored.titles().contains(&title.to_owned()));
        stored = Stored::new();
        assert_eq!(stored.task("Báo giá", |_| {}), id);
    }
}

#[gpui::test]
fn leaving_the_account_asks_about_an_unsaved_task_over_a_conversation(cx: &mut TestAppContext) {
    let mut app = open(Stored::new(), cx);
    app.keys(NEW_KEYS);
    app.type_text("Nháp");
    app.keys(PAGE_KEYS[0]);
    // What the shell asks before it signs out or opens another account.
    let view = app.workspace();
    let may_leave = app.cx.update(|_, cx| view.update(cx, |view, cx| view.may_leave_task(false, cx)));
    app.work();
    assert!(!may_leave && app.has_pane());
    assert_eq!(app.read(Workspace::page), Page::Tasks);
    assert!(app.cx.debug_bounds("Bỏ thay đổi").is_some(), "the user is asked");
    app.keys("escape");
    assert!(app.has_pane() && !app.tasks(|tasks| tasks.detail.confirm_discard));
}
