//! The page of notes of the GPUI frontend: the board, the open note and how it is stored, files,
//! messages put into notes and reminders. The account is made up and its data is in a temporary
//! folder; the worker is only the receiving end of a channel.
#![cfg(feature = "gpui-tests")]

use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use gpui::{
    point, px, AppContext, Entity, KeyUpEvent, Keystroke, Modifiers, MouseButton, TestAppContext, VisualTestContext,
};
use gpui_component::Root;
use tokio::sync::mpsc::UnboundedReceiver;
use zalo_rust::account_manager::{account_epoch, AccountStamp};
use zalo_rust::account_reset::BEING_WIPED;
use zalo_rust::app_core::events::{GuiEvent, GuiTx};
use zalo_rust::app_core::model::lock::LockModel;
use zalo_rust::app_core::model::note_board::CardAction;
use zalo_rust::app_core::model::note_files::FileChooser;
use zalo_rust::app_core::model::notes::Notes;
use zalo_rust::app_core::model::stored_list::{Account, StoredList};
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::worker::{WorkerCmd, WORKER_TX};
use zalo_rust::app_lock::{create_hidden_pin_digest, AppLockConfig};
use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::gpui_ui::bridge::event_channel;
use zalo_rust::gpui_ui::shell::{Shell, Start};
use zalo_rust::gpui_ui::shortcuts::QUIT_KEYS;
use zalo_rust::gpui_ui::theme::Palette;
use zalo_rust::gpui_ui::views::note_stickies::StickyView;
use zalo_rust::gpui_ui::views::workspace::Workspace;
use zalo_rust::login::unix_now;
use zalo_rust::note_blocks::{BlockKind, NoteBlock};
use zalo_rust::note_history::{HistoryJob, HistoryRequest};
use zalo_rust::note_message::MessageImport;
use zalo_rust::note_reminder_work::{ReminderJob, ReminderPreview, ReminderReply, ReminderRequest, ReminderWork};
use zalo_rust::note_reminders::{NoteReminderClaim, ReminderTarget};
use zalo_rust::personal_notes::{NoteAttachment, NoteColor, NoteView, PersonalNote, PersonalNotes, StickyPlacement};
use zalo_rust::personal_tasks::{PersonalTask, TaskKind};
use zalo_rust::store::{db_path_for_account, MessageStore};
use zalo_rust::store_jobs;
use zalo_rust::ui_core::appearance::ThemeStyle;
use zalo_rust::ui_core::navigation::Page;

const NOW: i64 = 1_700_000_000_000;

/// The commands of one test at a time, as the program has a single worker.
fn worker() -> MutexGuard<'static, UnboundedReceiver<WorkerCmd>> {
    static COMMANDS: OnceLock<Mutex<UnboundedReceiver<WorkerCmd>>> = OnceLock::new();
    let commands = COMMANDS.get_or_init(|| {
        let dir = Box::leak(Box::new(tempfile::tempdir().unwrap()));
        std::env::set_current_dir(dir.path()).unwrap();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        assert!(WORKER_TX.set(tx).is_ok());
        Mutex::new(rx)
    });
    let mut commands = commands.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    while commands.try_recv().is_ok() {}
    commands
}

/// What is stored for `uin`, of one view of the board.
fn stored(uin: &str, view: NoteView) -> Vec<PersonalNote> {
    let store = MessageStore::open(&db_path_for_account(uin)).unwrap();
    PersonalNotes::new(&store.conn, uin).unwrap().list(view, "", &[]).unwrap()
}

fn titles(notes: &[PersonalNote]) -> Vec<String> {
    let mut titles: Vec<_> = notes.iter().map(|note| note.title.clone()).collect();
    titles.sort();
    titles
}

/// Store a note with this title and text. Returns its id.
fn put(uin: &str, title: &str, text: &str, change: impl FnOnce(&mut PersonalNote)) -> i64 {
    let store = MessageStore::open(&db_path_for_account(uin)).unwrap();
    let mut note = PersonalNote::new(uin).unwrap();
    note.title = title.into();
    note.set_blocks(vec![NoteBlock::new(BlockKind::Text, text)]);
    change(&mut note);
    PersonalNotes::new(&store.conn, uin).unwrap().save(&note, NOW).unwrap().id.unwrap()
}

struct Screen<'a> {
    uin: &'static str,
    shell: Entity<Shell>,
    events: GuiTx,
    cx: &'a mut VisualTestContext,
}

/// The app on its page of notes, signed in as `uin`.
fn open<'a>(uin: &'static str, cx: &'a mut TestAppContext) -> Screen<'a> {
    open_with(uin, AppSettings::default(), cx)
}

fn open_with<'a>(uin: &'static str, settings: AppSettings, cx: &'a mut TestAppContext) -> Screen<'a> {
    cx.update(|cx| zalo_rust::gpui_ui::init(Palette::built_in(true), "", cx).unwrap());
    let (events, source) = event_channel();
    let account = Account { uin: uin.into(), name: "Người dùng thử".into(), ..Account::default() };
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
    cx.simulate_resize(gpui::size(px(1020.0), px(700.0)));
    cx.run_until_parked();
    let message = ChatMessage {
        id: "1001".into(),
        client_message_id: "51001".into(),
        sender: "An".into(),
        text: "Mai họp lúc 9 giờ".into(),
        ts: unix_now() * 1000,
        ..ChatMessage::default()
    };
    let mut thread = Thread { id: "101".into(), name: "An".into(), messages: vec![message], ..Thread::default() };
    thread.presentation.is_friend = Some(true);
    let list = StoredList {
        account,
        epoch: account_epoch(),
        threads: vec![thread],
        labels: Some(Default::default()),
        ..Default::default()
    };
    assert!(events.send(GuiEvent::StoredListLoaded(Box::new(list))).is_ok());
    let mut screen = Screen { uin, shell: shell.unwrap(), events, cx };
    screen.settle();
    screen.keys("secondary-5");
    assert!(screen.notes(|notes| notes.board.loaded));
    screen
}

impl Screen<'_> {
    /// Let the store finish and the window take its answers.
    fn settle(&mut self) {
        for _ in 0..4 {
            self.cx.run_until_parked();
            assert!(store_jobs::shared().flush(Duration::from_secs(20)));
            self.cx.executor().advance_clock(Duration::from_millis(1));
            self.cx.run_until_parked();
        }
    }

    /// Let `time` pass, as the note is stored a while after it changed.
    fn wait(&mut self, time: Duration) {
        self.cx.executor().advance_clock(time);
        self.settle();
    }

    fn keys(&mut self, keys: &'static str) {
        let os = self.cx.read(|cx| cx.platform_info().os);
        for key in keys.split(' ') {
            self.cx.simulate_keystrokes(key);
            let keystroke = Keystroke::parse_with_os(key, os).unwrap();
            self.cx.simulate_event(KeyUpEvent { keystroke });
        }
        self.settle();
    }

    fn typed(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    fn click(&mut self, x: f32, y: f32) {
        self.cx.simulate_click(point(px(x), px(y)), Modifiers::none());
        self.settle();
    }

    fn event(&mut self, event: GuiEvent) {
        assert!(self.events.send(event).is_ok());
        self.settle();
    }

    fn workspace(&self) -> Entity<Workspace> {
        self.cx.read(|cx| self.shell.read(cx).workspace().cloned()).expect("signed in")
    }

    fn page(&self) -> Page {
        self.cx.read(|cx| self.shell.read(cx).workspace().unwrap().read(cx).page())
    }

    fn notes<R>(&self, read: impl FnOnce(&Notes) -> R) -> R {
        let view = self.workspace();
        self.cx.read(|cx| read(view.read(cx).notes()))
    }

    /// The open note as it is in the editor.
    fn note(&self) -> Option<PersonalNote> {
        self.notes(|notes| {
            let draft = notes.editor.draft(self.uin).filter(|_| notes.editor.open);
            draft.map(|draft| draft.note.clone())
        })
    }

    fn cards(&self) -> Vec<String> {
        self.notes(|notes| notes.board.cards().iter().map(|note| note.title.clone()).collect())
    }

    /// Open the only card of the board.
    fn open_card(&mut self) {
        self.click(300.0, 200.0);
        assert!(self.note().is_some(), "the card opens");
    }

    /// Click in the column `x` from `from` down until `done`.
    fn click_down(&mut self, x: f32, (from, to): (f32, f32), done: impl Fn(&Self) -> bool) {
        let mut y = from;
        while y < to {
            self.click(x, y);
            if done(self) {
                return;
            }
            y += 8.0;
        }
        panic!("nothing in the column at {x}");
    }
}

/// Buttons under an open note.
const BUTTONS: f32 = 614.0;
const REMINDER: f32 = 347.0;
const TODO: f32 = 411.0;
const COLOR: f32 = 443.0;
const IMAGE: f32 = 475.0;
const ARCHIVE: f32 = 539.0;
const MORE: f32 = 571.0;

#[gpui::test]
fn the_board_shows_what_is_stored_and_narrows_it(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000101";
    put(uin, "Đi chợ", "Rau cải", |_| {});
    put(uin, "Kế hoạch", "Báo cáo", |_| {});
    put(uin, "Cũ", "Xong", |note| note.archived = true);
    put(uin, "Bỏ", "Thôi", |note| note.deleted_at_ms = Some(NOW));
    let mut screen = open(uin, cx);
    let mut cards = screen.cards();
    cards.sort();
    assert_eq!(cards, ["Kế hoạch", "Đi chợ"]);

    screen.click(580.0, 101.0);
    screen.typed("rau");
    screen.settle();
    assert_eq!(screen.cards(), ["Đi chợ"], "the text counts too");
    screen.keys("secondary-a backspace");
    assert_eq!(screen.cards().len(), 2);

    screen.click(321.0, 101.0);
    assert_eq!(screen.cards(), ["Cũ"]);
    screen.click(388.0, 101.0);
    assert_eq!(screen.cards(), ["Bỏ"]);
}

#[gpui::test]
fn a_new_note_is_stored_a_while_after_it_changed_and_when_it_closes(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000102";
    let mut screen = open(uin, cx);
    screen.keys("secondary-n");
    assert!(screen.note().is_some_and(|note| note.id.is_none()));
    screen.click(450.0, 209.0);
    screen.typed("việc");
    assert_eq!(screen.note().unwrap().title, "việc");
    assert!(stored(uin, NoteView::All).is_empty(), "not at every key");
    screen.wait(Duration::from_secs(3));
    assert_eq!(titles(&stored(uin, NoteView::All)), ["việc"]);
    let id = screen.note().unwrap().id;
    assert!(id.is_some(), "the open note knows that it is stored");

    screen.typed(" nhà");
    screen.keys("escape");
    assert!(screen.note().is_none());
    let notes = stored(uin, NoteView::All);
    assert_eq!(titles(&notes), ["việc nhà"]);
    assert_eq!(notes[0].id, id, "the same note, not one more");
    assert_eq!(screen.cards(), ["việc nhà"]);
}

#[gpui::test]
fn an_empty_new_note_leaves_nothing_behind(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000103";
    let mut screen = open(uin, cx);
    screen.keys("secondary-n escape");
    assert!(screen.note().is_none());
    assert!(stored(uin, NoteView::All).is_empty());
}

#[gpui::test]
fn typing_goes_on_while_the_note_is_being_stored(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000104";
    put(uin, "Một", "Chữ", |_| {});
    let mut screen = open(uin, cx);
    screen.open_card();
    screen.click(450.0, 209.0);
    screen.typed(" hai");
    // Both within one turn: the store has not answered when the next letters come.
    screen.cx.simulate_keystrokes("secondary-s");
    screen.cx.simulate_input(" ba");
    screen.settle();
    assert_eq!(screen.note().unwrap().title, "Một hai ba");
    screen.wait(Duration::from_secs(3));
    assert_eq!(titles(&stored(uin, NoteView::All)), ["Một hai ba"]);
    assert_eq!(screen.note().unwrap().title, "Một hai ba");
}

#[gpui::test]
fn another_page_opens_once_the_note_is_stored(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000105";
    let mut screen = open(uin, cx);
    screen.keys("secondary-n");
    screen.click(450.0, 209.0);
    screen.typed("chưa lưu");
    screen.keys("secondary-1");
    assert_eq!(screen.page(), Page::Messages);
    assert_eq!(titles(&stored(uin, NoteView::All)), ["chưa lưu"]);
}

#[gpui::test]
fn signing_out_stores_what_was_typed(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000106";
    let mut screen = open(uin, cx);
    screen.keys("secondary-n");
    screen.click(450.0, 209.0);
    screen.typed("vừa gõ");
    screen.event(GuiEvent::LoggedOut);
    assert!(screen.cx.read(|cx| screen.shell.read(cx).workspace().is_none()));
    assert_eq!(titles(&stored(uin, NoteView::All)), ["vừa gõ"]);
}

#[gpui::test]
fn the_buttons_under_a_note_change_it(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000107";
    put(uin, "Kế hoạch", "Báo cáo", |_| {});
    let mut screen = open(uin, cx);
    screen.open_card();
    screen.click(TODO, BUTTONS);
    assert_eq!(screen.note().unwrap().checklist.len(), 1);
    screen.click(COLOR, BUTTONS);
    screen.click(COLOR + 33.0, 651.0);
    assert_ne!(screen.note().unwrap().color, NoteColor::Default);
    screen.keys("escape");
    assert!(screen.note().is_some(), "Escape closes the menu first");
    screen.click(ARCHIVE, BUTTONS);
    assert!(screen.note().unwrap().archived);
    screen.keys("escape");
    assert!(screen.note().is_none());
    let kept = stored(uin, NoteView::Archive);
    assert_eq!(titles(&kept), ["Kế hoạch"]);
    assert_ne!(kept[0].color, NoteColor::Default);
    assert!(screen.cards().is_empty(), "an archived note leaves the board");
}

#[gpui::test]
fn the_trash_takes_a_note_and_gives_it_back(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000108";
    put(uin, "Bỏ đi", "Không cần", |_| {});
    let mut screen = open(uin, cx);
    screen.open_card();
    screen.click(MORE, BUTTONS);
    screen.click(MORE + 100.0, 672.0);
    assert!(screen.note().unwrap().deleted_at_ms.is_some(), "it can still be read");
    screen.keys("escape");
    assert!(screen.cards().is_empty());
    assert_eq!(titles(&stored(uin, NoteView::Trash)), ["Bỏ đi"]);

    // The card in the trash has its two buttons on it.
    screen.click(388.0, 101.0);
    assert_eq!(screen.cards(), ["Bỏ đi"]);
    screen.click(348.0, 240.0);
    assert!(screen.cards().is_empty(), "given back");
    assert_eq!(titles(&stored(uin, NoteView::All)), ["Bỏ đi"]);
}

#[gpui::test]
fn deleting_for_good_asks_first(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000109";
    put(uin, "Bỏ đi", "Không cần", |note| note.deleted_at_ms = Some(NOW));
    let mut screen = open(uin, cx);
    screen.click(388.0, 101.0);
    screen.click(290.0, 278.0);
    assert!(screen.note().is_none(), "only the button was clicked");
    assert!(screen.notes(|notes| notes.board.delete_ask.is_some()));
    screen.keys("escape");
    assert!(screen.notes(|notes| notes.board.delete_ask.is_none()));
    assert_eq!(stored(uin, NoteView::Trash).len(), 1, "Escape keeps the note");
}

#[gpui::test]
fn a_reminder_is_set_from_its_menu(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000110";
    put(uin, "Gọi điện", "Cho An", |_| {});
    let mut screen = open(uin, cx);
    screen.open_card();
    assert_eq!(
        screen.notes(|notes| notes.editor.reminder_text().map(str::to_owned)).as_deref(),
        Some("+15m"),
        "the form is filled in"
    );
    screen.click(REMINDER, BUTTONS);
    screen.click_down(REMINDER + 180.0, (650.0, 696.0), |screen| screen.note().unwrap().reminder.is_some());
    screen.keys("escape");
    assert!(screen.note().is_none());
    assert!(stored(uin, NoteView::All)[0].reminder.is_some());
}

#[gpui::test]
fn picked_files_go_into_the_note_that_asked(cx: &mut TestAppContext) {
    let mut commands = worker();
    let uin = "1000000000111";
    put(uin, "Có tệp", "Ảnh", |_| {});
    let mut screen = open(uin, cx);
    screen.open_card();
    screen.click(IMAGE, BUTTONS);
    let asked = std::iter::from_fn(|| commands.try_recv().ok()).find_map(|command| match command {
        WorkerCmd::PickNoteAttachments { task: false, account, nonce, .. } => Some((account, nonce)),
        _ => None,
    });
    let (account, nonce) = asked.expect("the file dialog was asked for");
    assert_eq!(account, uin);
    assert!(screen.notes(|notes| notes.editor.picking.is_some()));
    let file = |name: &str| NoteAttachment::LocalCopy {
        relative_path: format!("notes/{name}"),
        display_name: name.into(),
        is_image: false,
    };
    let picked = |nonce, name| GuiEvent::NoteAttachmentsPicked {
        task: false,
        account: uin.into(),
        nonce,
        items: vec![(file(name), None)],
        errors: Vec::new(),
    };
    screen.event(picked(nonce.wrapping_add(7), "khac.txt"));
    assert!(screen.note().unwrap().attachments.is_empty(), "asked for by another note");
    screen.event(picked(nonce, "bao-cao.txt"));
    assert_eq!(screen.note().unwrap().attachments, [file("bao-cao.txt")]);
    assert!(screen.notes(|notes| notes.editor.picking.is_none()));
}

#[gpui::test]
fn every_page_can_be_searched_with_the_keyboard(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000112";
    put(uin, "Đi chợ", "Rau cải", |_| {});
    put(uin, "Kế hoạch", "Báo cáo quý", |_| {});
    let mut screen = open(uin, cx);
    screen.keys("secondary-p");
    assert!(screen.notes(|notes| notes.board.search.is_some()));
    screen.keys("escape");
    assert!(screen.notes(|notes| notes.board.search.is_none()));
    screen.keys("secondary-p");
    screen.typed("quý");
    screen.keys("enter");
    assert!(screen.notes(|notes| notes.board.search.is_none()));
    assert_eq!(screen.note().unwrap().title, "Kế hoạch");
}

#[gpui::test]
fn a_message_goes_into_a_note_that_is_there(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000113";
    put(uin, "Lịch họp", "Tuần này", |_| {});
    let mut screen = open(uin, cx);
    screen.keys("secondary-1");
    let mut y = 100.0;
    while y < 600.0 && screen.page() == Page::Messages {
        let at = point(px(690.0), px(y));
        screen.cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        screen.cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        // From the end: delete, choose several, send later, appointment, task, note.
        screen.keys("up up up up up up enter");
        y += 12.0;
    }
    assert_eq!(screen.page(), Page::Notes);
    let text = screen.notes(|notes| notes.import.as_ref().map(|import| import.import.text.clone()));
    assert_eq!(text.as_deref(), Some("Mai họp lúc 9 giờ"));
    assert!(screen.note().is_none(), "nothing is made before a note was chosen");
    screen.click_down(600.0, (440.0, 560.0), |screen| screen.note().is_some());
    let note = screen.note().unwrap();
    assert_eq!(note.title, "Lịch họp");
    assert_eq!(note.source.map(|source| source.message_id).as_deref(), Some("1001"));
    screen.keys("escape");
    assert_eq!(stored(uin, NoteView::All).len(), 1);
}

#[gpui::test]
fn leaving_the_message_brings_the_conversation_back(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000114";
    let mut screen = open(uin, cx);
    screen.keys("secondary-shift-n");
    assert!(screen.note().is_some());
    screen.keys("escape secondary-1 secondary-shift-n");
    assert_eq!(screen.page(), Page::Messages, "the note lies over the conversation");
    assert!(screen.note().is_some());
    screen.keys("escape");
    assert!(screen.note().is_none());
    assert_eq!(screen.page(), Page::Messages);
}

#[gpui::test]
fn a_due_reminder_has_a_window_of_its_own_until_the_app_is_locked(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000115";
    let id = put(uin, "Uống thuốc", "Sau bữa trưa", |_| {});
    let mut screen = open(uin, cx);
    let claim = NoteReminderClaim {
        target: ReminderTarget::Note,
        account_id: uin.into(),
        item_id: id,
        delivery_id: 1,
        claimed_at_ms: NOW,
    };
    let work = ReminderWork::default();
    let request = |account| work.request(account, account_epoch());
    let preview = ReminderPreview {
        claim,
        title: "Uống thuốc".into(),
        body: "Sau bữa trưa".into(),
        due_at_ms: Some(NOW),
        conversations: Vec::new(),
    };
    let due = |request: ReminderRequest| GuiEvent::NoteReminder {
        request,
        job: ReminderJob::Poll,
        result: Ok(ReminderReply::Pending(vec![preview.clone()])),
    };
    let windows = |screen: &Screen| {
        let view = screen.workspace();
        screen.cx.read(|cx| view.read(cx).reminder_window().is_some())
    };
    screen.event(due(request("999")));
    assert!(!windows(&screen), "that was for another account");
    screen.event(due(request(uin)));
    assert!(windows(&screen));
    let view = screen.workspace();
    screen.cx.update(|_, cx| view.update(cx, |view, cx| view.lock(cx)));
    screen.settle();
    assert!(!windows(&screen), "nothing of a note is readable on a locked screen");
}

#[gpui::test]
fn the_window_closes_after_the_note_was_stored(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000116";
    let mut screen = open(uin, cx);
    screen.keys("secondary-n");
    screen.click(450.0, 209.0);
    screen.typed("phút chót");
    let held = screen.cx.read(|cx| screen.shell.read(cx).workspace().unwrap().read(cx).notes_hold_app());
    assert!(held);
    let view = screen.workspace();
    let left = std::rc::Rc::new(std::cell::Cell::new(false));
    let then = left.clone();
    screen
        .cx
        .update(|_, cx| view.update(cx, |view, cx| view.before_quitting(Box::new(move |_, _| then.set(true)), cx)));
    assert!(!left.get(), "not before the store answered");
    screen.settle();
    assert!(left.get());
    assert_eq!(titles(&stored(uin, NoteView::All)), ["phút chót"]);
}

#[gpui::test]
fn a_note_in_the_trash_only_reads_and_comes_back(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000117";
    put(uin, "bỏ đi", "Không cần", |note| note.deleted_at_ms = Some(NOW));
    let mut screen = open(uin, cx);
    screen.click(388.0, 101.0);
    screen.click(300.0, 205.0);
    assert!(screen.note().is_some());
    screen.typed("x");
    screen.click(450.0, 260.0);
    screen.typed("y");
    screen.keys("escape");
    // The card has the keys again now; those of the board do nothing here.
    screen.keys("tab p e delete");
    let kept = stored(uin, NoteView::Trash);
    assert_eq!(titles(&kept), ["bỏ đi"]);
    assert_eq!((kept[0].deleted_at_ms, kept[0].pinned, kept[0].archived), (Some(NOW), false, false));
}

#[gpui::test]
fn a_message_goes_into_the_open_note_with_what_was_just_typed(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000118";
    put(uin, "họp", "Tuần này", |_| {});
    let mut screen = open(uin, cx);
    screen.open_card();
    screen.click(450.0, 209.0);
    screen.typed(" gấp");
    screen.keys("secondary-1");
    let mut y = 100.0;
    while y < 600.0 && screen.notes(|notes| notes.import.is_none()) {
        let at = point(px(690.0), px(y));
        screen.cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        screen.cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        // One row more than without an open note: "Trích vào ghi chú đang mở".
        screen.keys("up up up up up up up enter");
        y += 12.0;
    }
    assert!(screen.notes(|notes| notes.import.is_some()));
    screen.click_down(600.0, (440.0, 560.0), |screen| screen.notes(|notes| notes.import.is_none()));
    screen.keys("escape");
    let notes = stored(uin, NoteView::All);
    assert_eq!(titles(&notes), ["họp gấp"]);
    assert_eq!(notes[0].source.as_ref().map(|source| source.message_id.as_str()), Some("1001"));
}

#[gpui::test]
fn a_save_that_outlives_its_screen_does_not_hold_the_next(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000119";
    let mut screen = open(uin, cx);
    screen.keys("secondary-n");
    screen.click(450.0, 209.0);
    screen.typed("một");
    // The next screen opens before the store had time to answer the one before.
    let again = GuiEvent::LoginSuccess { name: "Người dùng thử".into(), uin: uin.into(), avatar: None };
    assert!(screen.events.send(GuiEvent::LoggedOut).is_ok());
    assert!(screen.events.send(again).is_ok());
    screen.settle();
    screen.keys("secondary-5");
    assert_eq!(screen.note().unwrap().title, "một", "the note is open where it was left");
    screen.click(450.0, 209.0);
    screen.typed(" hai");
    screen.keys("escape");
    assert!(screen.note().is_none(), "closing does not wait forever");
    assert_eq!(titles(&stored(uin, NoteView::All)), ["một hai"]);
}

#[gpui::test]
fn files_that_come_after_the_session_ended_do_not_block_the_next(cx: &mut TestAppContext) {
    let mut commands = worker();
    let uin = "1000000000120";
    put(uin, "Có tệp", "Ảnh", |_| {});
    let mut screen = open(uin, cx);
    screen.open_card();
    screen.click(IMAGE, BUTTONS);
    let nonce = std::iter::from_fn(|| commands.try_recv().ok()).find_map(|command| match command {
        WorkerCmd::PickNoteAttachments { nonce, .. } => Some(nonce),
        _ => None,
    });
    screen.event(GuiEvent::LoggedOut);
    let nonce = nonce.expect("the file dialog was asked for");
    screen.event(GuiEvent::NoteAttachmentsPicked {
        task: false,
        account: uin.into(),
        nonce,
        items: Vec::new(),
        errors: Vec::new(),
    });
    screen.event(GuiEvent::LoginSuccess { name: "Người dùng thử".into(), uin: uin.into(), avatar: None });
    assert!(screen.notes(|notes| notes.editor.picking.is_none()));
    assert!(!screen.cx.read(|cx| screen.shell.read(cx).workspace().unwrap().read(cx).notes_hold_app()));
}

#[gpui::test]
fn the_text_of_a_note_is_typed_in_the_block_editor_and_stored(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000131";
    put(uin, "Ghi", "Đầu", |_| {});
    let mut screen = open(uin, cx);
    screen.open_card();
    let content = screen.workspace().read_with(screen.cx, |view, _| view.note_blocks().cloned()).expect("drawn");
    let field = content.read_with(screen.cx, |content, _| content.field(0).cloned()).expect("a line");
    screen.cx.update(|window, cx| field.update(cx, |field, cx| field.focus(window, cx)));
    screen.keys("end");
    screen.typed(" và cuối");
    assert_eq!(screen.note().unwrap().content_blocks()[0].text, "Đầu và cuối");
    screen.keys("escape");
    assert!(screen.note().is_none(), "closed");
    assert_eq!(stored(uin, NoteView::All)[0].content_blocks()[0].text, "Đầu và cuối");
}

#[gpui::test]
fn a_note_becomes_a_task(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000132";
    put(uin, "Mua quà", "Sinh nhật mẹ", |_| {});
    let mut screen = open(uin, cx);
    screen.open_card();
    let view = screen.workspace();
    screen.cx.update(|_, cx| view.update(cx, |view, cx| view.note_to_task(cx)));
    screen.settle();
    assert_eq!(screen.page(), Page::Tasks);
    assert!(screen.note().is_none(), "the note is closed");
    let task = screen.cx.read(|cx| {
        view.read(cx).tasks().detail.editor.as_ref().map(|editor| editor.task.content.clone()).expect("a new task")
    });
    assert_eq!((task.title.as_str(), task.description.as_str()), ("Mua quà", "Sinh nhật mẹ"));
    assert_eq!(titles(&stored(uin, NoteView::All)), ["Mua quà"], "the note stays");
}

#[gpui::test]
fn a_reminder_opens_its_task(cx: &mut TestAppContext) {
    let mut commands = worker();
    let uin = "1000000000133";
    let mut screen = open(uin, cx);
    let claim = NoteReminderClaim {
        target: ReminderTarget::Task,
        account_id: uin.into(),
        item_id: 7,
        delivery_id: 1,
        claimed_at_ms: NOW,
    };
    let preview = ReminderPreview {
        claim,
        title: "Họp".into(),
        body: String::new(),
        due_at_ms: Some(NOW),
        conversations: Vec::new(),
    };
    let work = ReminderWork::default();
    let request = work.request(uin, account_epoch());
    let result = Ok(ReminderReply::Pending(vec![preview]));
    screen.event(GuiEvent::NoteReminder { request, job: ReminderJob::Poll, result });
    let view = screen.workspace();
    let card = screen.cx.read(|cx| view.read(cx).reminder_window()).expect("a window of its own");
    // It counts as shown once its first frame is on screen.
    screen.cx.update(|_, cx| card.update(cx, |_, window, cx| window.simulate_next_frame(cx)).unwrap());
    screen.settle();
    while commands.try_recv().is_ok() {}
    screen.cx.update(|_, cx| view.update(cx, |view, cx| view.open_reminded(cx)));
    screen.settle();
    let asked = std::iter::from_fn(|| commands.try_recv().ok()).find_map(|command| match command {
        WorkerCmd::NoteReminder { request, job: job @ ReminderJob::OpenTask(_) } => Some((request, job)),
        _ => None,
    });
    let (request, job) = asked.expect("the task is read");
    let mut task = PersonalTask::new(uin, TaskKind::Work).unwrap();
    task.id = Some(7);
    task.content.title = "Họp".into();
    screen.event(GuiEvent::NoteReminder { request, job, result: Ok(ReminderReply::OpenedTask(Some(task))) });
    assert_eq!(screen.page(), Page::Tasks);
    assert_eq!(screen.cx.read(|cx| view.read(cx).tasks().detail.open_id()), Some(7));
}

/// Open a new task the way a reminder opens one.
fn open_new_task(screen: &mut Screen<'_>) {
    let task = PersonalTask::new(screen.uin, TaskKind::Work).unwrap();
    let view = screen.workspace();
    screen.cx.update(|_, cx| view.update(cx, |view, cx| view.open_reminded_task(task, cx)));
    screen.settle();
    assert!(has_task(screen), "a new task is open");
}

fn has_task(screen: &Screen<'_>) -> bool {
    let view = screen.workspace();
    screen.cx.read(|cx| view.read(cx).tasks().detail.editor.is_some())
}

/// Let an input method put `text` together in the field with the cursor.
fn compose(screen: &mut Screen<'_>, field: &Entity<gpui_component::input::InputState>, text: &str) {
    use gpui::EntityInputHandler;
    screen.cx.update(|window, cx| {
        field.update(cx, |field, cx| field.replace_and_mark_text_in_range(None, text, None, window, cx));
    });
    screen.settle();
}

/// "Thêm vào ghi chú" of the message in the conversation.
fn import_message(screen: &mut Screen<'_>) {
    screen.keys("secondary-1");
    let mut y = 100.0;
    while y < 600.0 && screen.page() == Page::Messages {
        let at = point(px(690.0), px(y));
        screen.cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        screen.cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        screen.keys("up up up up up up enter");
        y += 12.0;
    }
    assert!(screen.notes(|notes| notes.import.is_some()));
}

#[gpui::test]
fn a_message_nobody_edited_does_not_wait_behind_another_page(cx: &mut TestAppContext) {
    let _commands = worker();
    let mut screen = open("1000000000134", cx);
    import_message(&mut screen);
    screen.keys("secondary-6");
    assert_eq!(screen.page(), Page::Tasks);
    assert!(screen.notes(|notes| notes.import.is_none()));
}

#[gpui::test]
fn escape_is_not_for_a_dialog_that_a_task_covers(cx: &mut TestAppContext) {
    let _commands = worker();
    let mut screen = open("1000000000138", cx);
    import_message(&mut screen);
    open_new_task(&mut screen);
    screen.keys("escape");
    assert_eq!(screen.page(), Page::Tasks);
    assert!(screen.notes(|notes| notes.import.is_some()), "it is there on the page of notes");
}

#[gpui::test]
fn a_note_that_cannot_be_stored_leaves_the_open_task_alone(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000135";
    let mut screen = open(uin, cx);
    open_new_task(&mut screen);
    screen.keys("secondary-shift-n");
    assert!(screen.note().is_some(), "a note floats over the task");
    refuse(uin);
    let title = screen.workspace().read_with(screen.cx, |view, _| view.title_field().clone());
    screen.cx.update(|window, cx| title.update(cx, |title, cx| title.focus(window, cx)));
    screen.typed("đĩa đầy");
    assert_eq!(screen.note().unwrap().title, "đĩa đầy");
    screen.wait(Duration::from_secs(3));
    assert!(stored(uin, NoteView::All).is_empty());
    assert_eq!(screen.page(), Page::Tasks);
    assert!(has_task(&screen));
    assert_eq!(screen.note().unwrap().title, "đĩa đầy");
}

#[gpui::test]
fn a_word_still_being_composed_is_stored_before_the_app_ends(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000136";
    put(uin, "Ghi", "Đầu", |_| {});
    let mut screen = open(uin, cx);
    screen.open_card();
    let title = screen.workspace().read_with(screen.cx, |view, _| view.title_field().clone());
    screen.cx.update(|window, cx| title.update(cx, |title, cx| title.focus(window, cx)));
    screen.keys("end");
    compose(&mut screen, &title, " việc");
    assert_eq!(screen.note().unwrap().title, "Ghi", "the input method still has it");
    screen.keys(QUIT_KEYS);
    assert_eq!(titles(&stored(uin, NoteView::All)), ["Ghi việc"]);
}

#[gpui::test]
fn a_task_takes_the_place_of_a_floating_note(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000137";
    let mut screen = open(uin, cx);
    let view = screen.workspace();
    screen.cx.update(|_, cx| view.update(cx, |view, cx| view.open_page(Page::Tasks, cx)));
    screen.keys("secondary-shift-n");
    let title = screen.workspace().read_with(screen.cx, |view, _| view.title_field().clone());
    screen.cx.update(|window, cx| title.update(cx, |title, cx| title.focus(window, cx)));
    screen.typed("ghi nhanh");
    open_new_task(&mut screen);
    assert!(screen.note().is_some() && note_is_small(&screen), "only its title is left");
    assert_eq!(titles(&stored(uin, NoteView::All)), ["ghi nhanh"]);
}

fn note_is_small(screen: &Screen<'_>) -> bool {
    let view = screen.workspace();
    screen.cx.read(|cx| view.read(cx).note_pane_state(cx).minimized)
}

/// The message box is below the note that floats over the conversation.
fn click_message_box(screen: &mut Screen<'_>) {
    screen.click(732.0, 625.0);
}

#[gpui::test]
fn an_open_note_goes_along_to_the_other_pages(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000150";
    let mut screen = open(uin, cx);
    screen.keys("secondary-n");
    screen.typed("gọi cho An");
    let menu = screen.cx.debug_bounds("Tin nhắn").expect("the navigation").center();
    screen.click(menu.x.into(), menu.y.into());
    assert_eq!(screen.page(), Page::Messages, "the navigation works while a note is open");
    assert_eq!(titles(&stored(uin, NoteView::All)), ["gọi cho An"]);
    assert!(screen.note().is_some() && !note_is_small(&screen));
    // The note still takes what is typed, then the conversation does.
    screen.typed(" lúc 3 giờ");
    assert_eq!(screen.note().unwrap().body, "gọi cho An lúc 3 giờ");
    click_message_box(&mut screen);
    screen.typed("chào An");
    assert_eq!(screen.note().unwrap().body, "gọi cho An lúc 3 giờ");
    for page in ["secondary-3", "secondary-6", "secondary-1"] {
        screen.keys(page);
        assert!(screen.cx.debug_bounds("Đóng (Esc)").is_some(), "its window is drawn after {page}");
    }
    screen.wait(Duration::from_secs(3));
    assert_eq!(titles(&stored(uin, NoteView::All)), ["gọi cho An lúc 3 giờ"], "it is stored on any page");
}

#[gpui::test]
fn escape_over_a_conversation_closes_the_note_only_from_inside(cx: &mut TestAppContext) {
    let _commands = worker();
    let mut screen = open("1000000000151", cx);
    screen.keys("secondary-1 secondary-shift-n");
    screen.typed("một ý");
    click_message_box(&mut screen);
    screen.keys("escape");
    assert!(screen.note().is_some(), "the key was for the conversation");
    let title = screen.workspace().read_with(screen.cx, |view, _| view.title_field().clone());
    screen.cx.update(|window, cx| title.update(cx, |title, cx| title.focus(window, cx)));
    screen.keys("escape");
    assert!(screen.note().is_none());
}

#[gpui::test]
fn in_a_narrow_window_the_note_makes_room_for_the_page(cx: &mut TestAppContext) {
    let _commands = worker();
    let mut screen = open("1000000000152", cx);
    screen.cx.simulate_resize(gpui::size(px(760.0), px(700.0)));
    screen.keys("secondary-n");
    screen.typed("hẹp");
    assert!(!note_is_small(&screen));
    screen.keys("secondary-1");
    assert!(screen.note().is_some() && note_is_small(&screen));
}

#[gpui::test]
fn a_new_note_has_a_color_and_the_title_of_its_text(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000153";
    let mut screen = open(uin, cx);
    let mut colors = Vec::new();
    for text in ["Mua sữa", "Gọi An", "Nộp báo cáo"] {
        screen.keys("secondary-n");
        screen.typed(text);
        assert_eq!(screen.note().unwrap().title, text);
        screen.keys("escape");
        let color = stored(uin, NoteView::All).into_iter().find(|note| note.title == text).unwrap().color;
        assert!(color != NoteColor::Default && !colors.contains(&color), "{color:?}");
        colors.push(color);
    }
    // A title of the user's own stays, whatever the text becomes.
    screen.keys("secondary-n");
    let title = screen.workspace().read_with(screen.cx, |view, _| view.title_field().clone());
    screen.cx.update(|window, cx| title.update(cx, |title, cx| title.focus(window, cx)));
    screen.typed("Của tôi");
    let blocks = screen.workspace().read_with(screen.cx, |view, _| view.note_blocks().unwrap().clone());
    let line = blocks.read_with(screen.cx, |blocks, _| blocks.field(0).cloned()).expect("a line");
    screen.cx.update(|window, cx| line.update(cx, |line, cx| line.focus(window, cx)));
    screen.typed("nội dung");
    let note = screen.note().unwrap();
    assert_eq!((note.title.as_str(), note.body.as_str()), ("Của tôi", "nội dung"));
}

/// Pin the note `id` as when the app was used before.
fn pin(uin: &str, id: i64) {
    let store = MessageStore::open(&db_path_for_account(uin)).unwrap();
    let place = StickyPlacement { note_id: id, x: 100.0, y: 80.0, width: 280.0, height: 300.0, on_top: true };
    PersonalNotes::new(&store.conn, uin).unwrap().save_sticky(place).unwrap();
}

fn pinned(uin: &str) -> Vec<StickyPlacement> {
    let store = MessageStore::open(&db_path_for_account(uin)).unwrap();
    PersonalNotes::new(&store.conn, uin).unwrap().stickies().unwrap()
}

impl Screen<'_> {
    /// The windows of the notes on the desktop.
    fn desktop(&mut self) -> Vec<(VisualTestContext, Entity<StickyView>)> {
        let view = self.workspace();
        let windows = self.cx.read(|cx| view.read(cx).sticky_windows());
        windows.into_iter().map(|(window, view)| (VisualTestContext::from_window(window, self.cx), view)).collect()
    }

    fn press_there(&mut self, name: &'static str) {
        let (mut window, _) = self.desktop().remove(0);
        let place = window.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not drawn")).center();
        window.simulate_click(place, Modifiers::none());
        self.settle();
    }

    fn type_there(&mut self, text: &str) {
        let (mut window, view) = self.desktop().remove(0);
        window.update(|window, cx| {
            window.activate_window();
            let body = view.read(cx).body().clone();
            body.update(cx, |body, cx| body.focus(window, cx));
        });
        window.run_until_parked();
        window.simulate_input(text);
        window.run_until_parked();
    }
}

#[gpui::test]
fn a_note_goes_on_the_desktop_and_is_written_there(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000191";
    let id = put(uin, "Đi chợ", "", |_| {});
    let mut screen = open(uin, cx);
    assert!(screen.desktop().is_empty());
    screen.open_card();
    screen.click(MORE, BUTTONS);
    let place = screen.cx.debug_bounds("Dán lên màn hình").unwrap().center();
    screen.cx.simulate_click(place, Modifiers::none());
    screen.settle();
    assert_eq!(screen.desktop().len(), 1);
    assert!(pinned(uin)[0].note_id == id && pinned(uin)[0].on_top);

    let (_, view) = screen.desktop().remove(0);
    assert!(screen.cx.read(|cx| view.read(cx).is_read_only()), "the note is open in the app");
}

#[gpui::test]
fn notes_on_the_desktop_come_back_and_hide_with_the_lock(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000192";
    pin(uin, put(uin, "Đi chợ", "Rau", |_| {}));
    let mut screen = open(uin, cx);
    assert_eq!(screen.desktop().len(), 1);
    screen.type_there("Cá ");
    screen.wait(Duration::from_secs(2));
    assert_eq!(stored(uin, NoteView::All)[0].body, "Cá Rau");
    screen.press_there("Bỏ luôn ở trên cùng");
    assert!(!pinned(uin)[0].on_top);

    let view = screen.workspace();
    screen.cx.update(|_, cx| view.update(cx, |view, cx| view.set_notes_locked(true, cx)));
    screen.settle();
    assert!(screen.desktop().is_empty());
    screen.cx.update(|_, cx| view.update(cx, |view, cx| view.set_notes_locked(false, cx)));
    screen.settle();
    assert_eq!(screen.desktop().len(), 1);

    screen.type_there("Trứng ");
    screen.press_there("Gỡ khỏi màn hình");
    assert!(screen.desktop().is_empty() && pinned(uin).is_empty());
    assert_eq!(stored(uin, NoteView::All)[0].body, "Trứng Cá Rau", "stored before the window goes");
}

#[gpui::test]
fn a_note_on_the_desktop_opens_in_the_app_with_what_was_just_typed(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000193";
    pin(uin, put(uin, "Đi chợ", "Rau", |_| {}));
    let mut screen = open(uin, cx);
    screen.keys("secondary-1");
    screen.type_there("Cá ");
    screen.press_there("Mở trong ứng dụng");
    assert_eq!(screen.page(), Page::Notes);
    assert_eq!(screen.note().unwrap().body, "Cá Rau");
    assert_eq!(screen.desktop().len(), 1);
}

#[gpui::test]
fn a_card_opens_with_what_was_just_typed_on_the_desktop(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000194";
    pin(uin, put(uin, "Đi chợ", "Rau", |_| {}));
    let mut screen = open(uin, cx);
    screen.type_there("Cá ");
    screen.open_card();
    assert_eq!(screen.note().unwrap().body, "Cá Rau");
}

#[gpui::test]
fn what_was_just_typed_on_the_desktop_is_stored_before_the_app_ends(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000195";
    pin(uin, put(uin, "Đi chợ", "Rau", |_| {}));
    let mut screen = open(uin, cx);
    screen.type_there("Cá ");
    let view = screen.workspace();
    assert!(screen.cx.read(|cx| view.read(cx).notes_hold_app()));
    let ended = std::rc::Rc::new(std::cell::Cell::new(false));
    let then = ended.clone();
    screen
        .cx
        .update(|_, cx| view.update(cx, |view, cx| view.before_quitting(Box::new(move |_, _| then.set(true)), cx)));
    screen.settle();
    assert!(ended.get());
    assert_eq!(stored(uin, NoteView::All)[0].body, "Cá Rau");
}

#[gpui::test]
fn an_item_is_ticked_on_the_desktop(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000196";
    let id = put(uin, "Đi chợ", "Rau", |note| {
        note.set_blocks(vec![NoteBlock::new(BlockKind::Todo, "Mua sữa")]);
    });
    pin(uin, id);
    let mut screen = open(uin, cx);
    screen.press_there("Mua sữa");
    screen.wait(Duration::from_secs(2));
    assert!(stored(uin, NoteView::All)[0].checklist[0].checked);
}

/// Give the desktop note a word that its input method is still putting together.
fn compose_there(screen: &mut Screen<'_>, text: &str) {
    use gpui::EntityInputHandler;
    let (mut window, view) = screen.desktop().remove(0);
    window.update(|window, cx| {
        window.activate_window();
        let body = view.read(cx).body().clone();
        body.update(cx, |body, cx| {
            body.focus(window, cx);
            body.replace_and_mark_text_in_range(None, text, None, window, cx);
        });
    });
    window.run_until_parked();
}

#[gpui::test]
fn a_word_still_being_composed_on_the_desktop_is_kept_when_its_window_goes(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000197";
    pin(uin, put(uin, "Đi chợ", "Rau", |_| {}));
    let mut screen = open(uin, cx);
    compose_there(&mut screen, "Cá ");
    let view = screen.workspace();
    screen.cx.update(|_, cx| view.update(cx, |view, cx| view.begin_switch(cx)));
    screen.wait(Duration::from_secs(2));
    assert!(screen.desktop().is_empty(), "hidden while the account changes");
    assert_eq!(stored(uin, NoteView::All)[0].body, "Cá Rau");
}

#[gpui::test]
fn typing_on_the_desktop_while_its_note_is_on_its_way_to_the_app_is_not_lost(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000198";
    pin(uin, put(uin, "Đi chợ", "Rau", |_| {}));
    let mut screen = open(uin, cx);
    screen.type_there("Cá ");
    let (mut window, view) = screen.desktop().remove(0);
    let pencil = window.debug_bounds("Mở trong ứng dụng").unwrap().center();
    window.update(|window, cx| {
        let press = |button| {
            let (position, modifiers) = (pencil, Modifiers::none());
            [
                gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                    button,
                    position,
                    modifiers,
                    click_count: 1,
                    first_mouse: false,
                }),
                gpui::PlatformInput::MouseUp(gpui::MouseUpEvent { button, position, modifiers, click_count: 1 }),
            ]
        };
        for event in press(gpui::MouseButton::Left) {
            window.dispatch_event(event, cx);
        }
        let body = view.read(cx).body().clone();
        body.update(cx, |body, cx| body.insert("Trứng ", window, cx));
    });
    screen.settle();
    screen.wait(Duration::from_secs(2));
    assert_eq!(screen.note().unwrap().body, "Cá Trứng Rau");
    assert_eq!(stored(uin, NoteView::All)[0].body, "Cá Trứng Rau");
}

#[gpui::test]
fn what_was_typed_while_the_stored_data_was_deleted_becomes_a_new_note(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000201";
    put(uin, "Đi chợ", "Rau", |_| {});
    let mut screen = open(uin, cx);
    screen.open_card();
    let view = screen.workspace();
    screen.cx.update(|_, cx| view.update(cx, |view, _| view.set_wiping(true)));
    screen.click(450.0, 209.0);
    screen.typed(" sớm");
    screen.keys(QUIT_KEYS);
    let toasts = |screen: &Screen<'_>| -> Vec<String> {
        screen.cx.read(|cx| screen.shell.read(cx).toasts().read(cx).texts().map(str::to_owned).collect())
    };
    assert_eq!(toasts(&screen), [BEING_WIPED], "the user learns why the app stays");
    let store = rusqlite::Connection::open(db_path_for_account(uin)).unwrap();
    store.execute("DELETE FROM personal_notes", []).unwrap();
    screen.event(GuiEvent::LocalDataWiped);
    screen.wait(Duration::from_secs(3));
    assert_eq!(titles(&stored(uin, NoteView::All)), ["Đi chợ sớm"]);
    assert_eq!(toasts(&screen), [BEING_WIPED], "and nothing failed");
}

#[gpui::test]
fn what_was_typed_on_the_desktop_while_the_stored_data_was_deleted_is_kept(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000206";
    pin(uin, put(uin, "Đi chợ", "Rau", |_| {}));
    let mut screen = open(uin, cx);
    let view = screen.workspace();
    screen.cx.update(|_, cx| view.update(cx, |view, _| view.set_wiping(true)));
    screen.type_there("Cá ");
    screen.keys(QUIT_KEYS);
    screen.wait(Duration::from_secs(3));
    assert_eq!(stored(uin, NoteView::All)[0].body, "Rau", "nothing goes into what is being deleted");
    let toasts =
        screen.cx.read(|cx| screen.shell.read(cx).toasts().read(cx).texts().map(str::to_owned).collect::<Vec<_>>());
    assert_eq!(toasts, [BEING_WIPED]);
    let store = rusqlite::Connection::open(db_path_for_account(uin)).unwrap();
    store.execute_batch("DELETE FROM personal_note_stickies; DELETE FROM personal_notes").unwrap();
    screen.event(GuiEvent::LocalDataWiped);
    let notes = stored(uin, NoteView::All);
    assert_eq!((notes.len(), notes[0].body.as_str()), (1, "Cá Rau"));
    assert!(screen.desktop().is_empty());
}

#[gpui::test]
fn a_note_opened_while_its_card_is_being_written_can_be_stored(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000202";
    put(uin, "Đi chợ", "Rau", |_| {});
    let mut screen = open(uin, cx);
    screen.keys("secondary-p");
    screen.typed("chợ");
    // Both within one turn: the store has not answered when the page is asked for.
    let view = screen.workspace();
    screen.cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let id = view.notes().board.notes[0].id;
            view.card_asked(id, CardAction::Pin, cx);
        })
    });
    screen.cx.simulate_keystrokes("enter");
    screen.settle();
    screen.click(450.0, 209.0);
    screen.typed(" sớm");
    screen.wait(Duration::from_secs(3));
    let notes = stored(uin, NoteView::All);
    assert_eq!((notes[0].title.as_str(), notes[0].pinned), ("Đi chợ sớm", true));
}

#[gpui::test]
fn a_note_opened_while_a_change_is_being_undone_can_be_stored(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000207";
    put(uin, "Đi chợ", "Rau", |_| {});
    let mut screen = open(uin, cx);
    let before = screen.notes(|notes| notes.board.notes[0].clone());
    let view = screen.workspace();
    screen.cx.update(|_, cx| view.update(cx, |view, cx| view.card_asked(before.id, CardAction::Pin, cx)));
    screen.settle();
    let after = screen.notes(|notes| notes.board.notes[0].revision);
    screen.keys("secondary-p");
    screen.typed("chợ");
    screen.cx.update(|_, cx| view.update(cx, |view, cx| view.undo_note(before, after, cx)));
    screen.cx.simulate_keystrokes("enter");
    screen.settle();
    screen.click(450.0, 209.0);
    screen.typed(" sớm");
    screen.wait(Duration::from_secs(3));
    let notes = stored(uin, NoteView::All);
    assert_eq!((notes[0].title.as_str(), notes[0].pinned), ("Đi chợ sớm", false));
}

/// Leave a note with `title` that was not stored behind, and sign in as `next`.
fn change_account(screen: &mut Screen<'_>, title: &str, next: &'static str) {
    screen.keys("secondary-n");
    screen.click(450.0, 209.0);
    screen.typed(title);
    let again = GuiEvent::LoginSuccess { name: "Người khác".into(), uin: next.into(), avatar: None };
    assert!(screen.events.send(GuiEvent::LoggedOut).is_ok());
    assert!(screen.events.send(again).is_ok());
    screen.settle();
    screen.uin = next;
}

/// Have `uin` refuse new notes.
fn refuse(uin: &str) -> rusqlite::Connection {
    let store = rusqlite::Connection::open(db_path_for_account(uin)).unwrap();
    let refuse = "CREATE TRIGGER refuse BEFORE INSERT ON personal_notes BEGIN SELECT RAISE(ABORT, 'full'); END";
    store.execute_batch(refuse).unwrap();
    store
}

#[gpui::test]
fn the_app_does_not_end_while_the_note_of_another_account_cannot_be_stored(cx: &mut TestAppContext) {
    let _commands = worker();
    let (uin, next) = ("1000000000203", "1000000000204");
    let mut screen = open(uin, cx);
    let store = refuse(uin);
    change_account(&mut screen, "của người trước", next);
    let view = screen.workspace();
    assert!(screen.cx.read(|cx| view.read(cx).notes_hold_app()));
    let ended = std::rc::Rc::new(std::cell::Cell::new(false));
    let quit = |screen: &mut Screen<'_>| {
        let (view, then) = (screen.workspace(), ended.clone());
        screen
            .cx
            .update(|_, cx| view.update(cx, |view, cx| view.before_quitting(Box::new(move |_, _| then.set(true)), cx)));
        screen.settle();
    };
    quit(&mut screen);
    assert!(!ended.get() && stored(uin, NoteView::All).is_empty());

    store.execute_batch("DROP TRIGGER refuse").unwrap();
    quit(&mut screen);
    assert!(ended.get());
    assert_eq!(titles(&stored(uin, NoteView::All)), ["của người trước"]);
    assert!(stored(next, NoteView::All).is_empty(), "each keeps its own");
}

#[gpui::test]
fn what_waits_for_a_note_happens_in_order_once_it_is_stored(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000205";
    let mut screen = open(uin, cx);
    let store = refuse(uin);
    screen.keys("secondary-n");
    screen.click(450.0, 209.0);
    screen.typed("chờ");
    let done = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let ask = |screen: &mut Screen<'_>, names: [&'static str; 2]| {
        let view = screen.workspace();
        for name in names {
            let done = done.clone();
            let then =
                Box::new(move |_: &mut Workspace, _: &mut gpui::Context<Workspace>| done.borrow_mut().push(name));
            screen.cx.update(|_, cx| view.update(cx, |view, cx| view.after_saving_note(then, cx)));
        }
        assert!(done.borrow().is_empty(), "not before the store answered");
        screen.settle();
    };
    ask(&mut screen, ["một", "hai"]);
    assert!(done.borrow().is_empty(), "nothing happens after a save that failed");
    assert_eq!(screen.note().unwrap().title, "chờ");
    store.execute_batch("DROP TRIGGER refuse").unwrap();
    ask(&mut screen, ["ba", "bốn"]);
    assert_eq!(*done.borrow(), ["ba", "bốn"], "what was given up does not come back");
    assert_eq!(titles(&stored(uin, NoteView::All)), ["chờ"]);
}

/// The conversation "101" waits for its PIN.
fn hiding() -> AppSettings {
    let (salt, hash) = create_hidden_pin_digest("1357").unwrap();
    serde_json::from_value(serde_json::json!({
        "hidden_threads": ["101"], "hidden_chat_pin_enabled": true,
        "hidden_chat_pin_salt": salt, "hidden_chat_pin_hash": hash,
    }))
    .unwrap()
}

/// Store a note made from a message of "101".
fn put_secret(uin: &str) -> i64 {
    let message = ChatMessage { id: "7".into(), text: "Bí mật".into(), ..ChatMessage::default() };
    let source = MessageImport::new(uin, "101", &message, false).unwrap().source;
    put(uin, "Kín", "Bí mật", |note| note.source = Some(source))
}

#[gpui::test]
fn notes_of_a_hidden_conversation_come_with_its_pin_and_go_with_the_lock(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000296";
    let id = put_secret(uin);
    pin(uin, id);
    put(uin, "Thường", "", |_| {});
    let mut screen = open_with(uin, hiding(), cx);
    assert_eq!(screen.cards(), ["Thường"]);
    assert!(screen.desktop().is_empty());

    let view = screen.workspace();
    screen.cx.update(|_, cx| view.update(cx, |view, cx| view.unlock_thread("101".into(), cx)));
    screen.settle();
    screen.keys("secondary-5");
    assert_eq!(screen.cards().len(), 2);
    assert_eq!(screen.desktop().len(), 1);
    screen.cx.update(|_, cx| view.update(cx, |view, cx| view.card_asked(Some(id), CardAction::Open, cx)));
    screen.settle();
    assert_eq!(screen.note().unwrap().id, Some(id));
    screen.typed(" lắm");

    screen.cx.update(|_, cx| view.update(cx, |view, cx| view.lock_hidden(cx)));
    screen.settle();
    assert!(screen.note().is_none() && screen.desktop().is_empty());
    assert_eq!(screen.cards(), ["Thường"]);
    assert!(titles(&stored(uin, NoteView::All)).contains(&"Kín lắm".to_owned()), "what was typed is stored");
    assert!(screen.notes(|notes| notes.editor.draft(uin).is_none()));
}

type Lock = fn(&mut Workspace, &mut gpui::Context<Workspace>);

#[gpui::test]
fn a_hidden_note_does_not_stay_over_another_page(cx: &mut TestAppContext) {
    let _commands = worker();
    // Hiding the conversations again, and locking the whole app.
    let locks: [(&str, Lock); 2] = [("1000000000154", Workspace::lock_hidden), ("1000000000155", Workspace::lock)];
    for (uin, lock) in locks {
        let id = put_secret(uin);
        let mut screen = open_with(uin, hiding(), cx);
        let view = screen.workspace();
        screen.cx.update(|_, cx| view.update(cx, |view, cx| view.unlock_thread("101".into(), cx)));
        screen.settle();
        screen.keys("secondary-5");
        screen.cx.update(|_, cx| view.update(cx, |view, cx| view.card_asked(Some(id), CardAction::Open, cx)));
        screen.settle();
        screen.keys("secondary-3");
        screen.typed(" lắm");
        assert!(screen.cx.debug_bounds("Đóng (Esc)").is_some(), "it floats over the contacts");

        screen.cx.update(|_, cx| view.update(cx, lock));
        screen.settle();
        assert!(screen.note().is_none() && screen.cx.debug_bounds("Đóng (Esc)").is_none());
        for page in ["secondary-1", "secondary-3", "secondary-5"] {
            screen.keys(page);
            assert!(screen.note().is_none() && screen.cx.debug_bounds("Đóng (Esc)").is_none(), "{page}");
        }
        assert_eq!(titles(&stored(uin, NoteView::All)), ["Kín lắm"], "what was typed is stored");
    }
}

#[gpui::test]
fn a_note_floating_over_a_conversation_stays_with_its_account(cx: &mut TestAppContext) {
    let _commands = worker();
    let (uin, next) = ("1000000000156", "1000000000157");
    let mut screen = open(uin, cx);
    screen.keys("secondary-1 secondary-shift-n");
    screen.typed("của người trước");
    let again = GuiEvent::LoginSuccess { name: "Người khác".into(), uin: next.into(), avatar: None };
    assert!(screen.events.send(GuiEvent::LoggedOut).is_ok());
    screen.event(again);
    screen.uin = next;
    assert!(screen.note().is_none() && screen.cx.debug_bounds("Đóng (Esc)").is_none());
    assert_eq!(titles(&stored(uin, NoteView::All)), ["của người trước"]);
    assert!(stored(next, NoteView::All).is_empty());
}

#[gpui::test]
fn looking_at_an_old_note_does_not_change_it(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000158";
    put(uin, "", "Rau và cá", |_| {});
    let before = stored(uin, NoteView::All);
    let mut screen = open(uin, cx);
    screen.open_card();
    for page in ["secondary-1", "secondary-6", "secondary-5"] {
        screen.keys(page);
    }
    screen.wait(Duration::from_secs(3));
    assert_eq!(screen.note().unwrap().title, "");
    screen.keys("escape");
    assert_eq!(stored(uin, NoteView::All), before);
    assert_eq!(before[0].color, NoteColor::Default);
}

#[gpui::test]
fn in_the_depth_style_the_note_floats_inside_the_sheet(cx: &mut TestAppContext) {
    let _commands = worker();
    let settings = serde_json::from_value(serde_json::json!({ "theme_style": "depth" })).unwrap();
    let mut screen = open_with("1000000000162", settings, cx);
    screen.cx.update(|_, cx| zalo_rust::gpui_ui::theme::apply(Palette::built_in_styled(true, ThemeStyle::Depth), cx));
    screen.keys("secondary-n");
    screen.typed("nổi");
    for page in ["secondary-1", "secondary-3", "secondary-6"] {
        screen.keys(page);
        for small in [false, true] {
            assert_eq!(note_is_small(&screen), small);
            let sheet = screen.cx.debug_bounds("sheet").expect("a sheet").bottom_right();
            let close = screen.cx.debug_bounds("Đóng").expect("drawn").bottom_right();
            assert!(close.x < sheet.x && close.y < sheet.y, "{page} small={small}: {close:?} in {sheet:?}");
            let button =
                screen.cx.debug_bounds(if small { "Mở lại cửa sổ" } else { "Thu nhỏ" }).expect("drawn").center();
            screen.click(button.x.into(), button.y.into());
        }
    }
}

#[gpui::test]
fn in_the_smallest_window_with_large_text_the_message_box_stays_free(cx: &mut TestAppContext) {
    let _commands = worker();
    let windows = [("1000000000159", 1.0, 480.0), ("1000000000160", 1.25, 480.0), ("1000000000161", 1.25, 1020.0)];
    for (uin, zoom, width) in windows {
        let mut screen = open(uin, cx);
        screen.cx.update(|_, cx| zalo_rust::gpui_ui::theme::set_zoom(zoom, cx));
        screen.cx.simulate_resize(gpui::size(px(width), px(700.0)));
        screen.keys("secondary-n");
        screen.typed("hẹp");
        screen.keys("secondary-1");
        let name = if note_is_small(&screen) { "Mở lại cửa sổ" } else { "Đóng" };
        let lowest = screen.cx.debug_bounds(name).expect("drawn").bottom();
        let tools =
            ["Gửi hình ảnh (chọn được nhiều ảnh)", "Đính kèm File / Thư mục", "Nhãn dán & Emoji", "Thêm công cụ"];
        let send = tools.into_iter().find_map(|tool| screen.cx.debug_bounds(tool));
        let send = send.unwrap_or_else(|| panic!("no tools of the message box at {width} x{zoom}")).top();
        assert!(lowest < send, "{width} x{zoom}: {lowest:?} against {send:?}");
    }
}

#[gpui::test]
fn a_reminder_of_a_hidden_conversation_asks_for_the_pin(cx: &mut TestAppContext) {
    let mut commands = worker();
    let uin = "1000000000297";
    zalo_rust::account_manager::set_active_uin(uin);
    let id = put_secret(uin);
    let mut screen = open_with(uin, hiding(), cx);
    let claim = NoteReminderClaim {
        target: ReminderTarget::Note,
        account_id: uin.into(),
        item_id: id,
        delivery_id: 1,
        claimed_at_ms: NOW,
    };
    let preview = ReminderPreview {
        claim,
        title: "Kín".into(),
        body: "Bí mật".into(),
        due_at_ms: Some(NOW),
        conversations: vec!["101".into()],
    };
    let work = ReminderWork::default();
    let request = work.request(uin, account_epoch());
    let result = Ok(ReminderReply::Pending(vec![preview]));
    screen.event(GuiEvent::NoteReminder { request, job: ReminderJob::Poll, result });
    let view = screen.workspace();
    let card = screen.cx.read(|cx| view.read(cx).reminder_window()).expect("a reminder is due");
    screen.cx.update(|_, cx| card.update(cx, |_, window, cx| window.simulate_next_frame(cx)).unwrap());
    screen.settle();
    screen.cx.update(|_, cx| view.update(cx, |view, cx| view.open_reminded(cx)));
    screen.settle();
    let request = loop {
        match commands.try_recv().expect("the note is asked for") {
            WorkerCmd::NoteReminder { request, job: ReminderJob::Open(asked) } if asked == id => break request,
            _ => {}
        }
    };
    let note = stored(uin, NoteView::All).remove(0);
    let open = |request| GuiEvent::NoteReminder {
        request,
        job: ReminderJob::Open(id),
        result: Ok(ReminderReply::Opened(Some(note.clone()))),
    };
    screen.event(open(request));
    assert!(screen.note().is_none());
    assert!(screen.notes(|notes| notes.reminders.error.contains("mã PIN") && notes.reminders.popup.is_some()));
}

/// The login ends while the stored data is being deleted and a note on the desktop has new text.
fn sign_out_while_wiping<'a>(uin: &'static str, cx: &'a mut TestAppContext) -> Screen<'a> {
    pin(uin, put(uin, "Đi chợ", "Rau", |_| {}));
    let mut screen = open(uin, cx);
    let view = screen.workspace();
    screen.cx.update(|_, cx| view.update(cx, |view, _| view.set_wiping(true)));
    screen.type_there("Cá ");
    let origin = AccountStamp::new(uin.to_owned(), account_epoch());
    screen.event(GuiEvent::SessionExpired { origin, reason: "Phiên đã hết hạn".into() });
    assert!(screen.cx.read(|cx| screen.shell.read(cx).workspace().is_none()));
    assert_eq!(stored(uin, NoteView::All)[0].body, "Rau", "nothing goes into what is being deleted");
    screen
}

#[gpui::test]
fn text_on_the_desktop_outlives_a_login_that_ends_during_the_deletion(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000231";
    let mut screen = sign_out_while_wiping(uin, cx);
    let store = rusqlite::Connection::open(db_path_for_account(uin)).unwrap();
    store.execute_batch("DELETE FROM personal_note_stickies; DELETE FROM personal_notes").unwrap();
    screen.event(GuiEvent::LocalDataWiped);
    let notes = stored(uin, NoteView::All);
    assert_eq!((notes.len(), notes[0].body.as_str()), (1, "Cá Rau"));
}

#[gpui::test]
fn text_on_the_desktop_is_stored_when_that_deletion_failed(cx: &mut TestAppContext) {
    let _commands = worker();
    let uin = "1000000000232";
    let mut screen = sign_out_while_wiping(uin, cx);
    screen.event(GuiEvent::LocalDataWipeFailed("bận".into()));
    let notes = stored(uin, NoteView::All);
    assert_eq!((notes.len(), notes[0].body.as_str()), (1, "Cá Rau"));
}

/// What the page asked the worker to look for in the history of files.
fn history_job(commands: &mut UnboundedReceiver<WorkerCmd>) -> (HistoryRequest, HistoryJob) {
    let asked = std::iter::from_fn(|| commands.try_recv().ok()).filter_map(|command| match command {
        WorkerCmd::NoteHistory { request, job } => Some((request, job)),
        _ => None,
    });
    asked.last().expect("the history was asked")
}

#[gpui::test]
fn a_file_of_a_conversation_is_attached_to_the_open_note(cx: &mut TestAppContext) {
    let mut commands = worker();
    let uin = "1000000000312";
    let store = MessageStore::open(&db_path_for_account(uin)).unwrap();
    let insert = "INSERT INTO messages(msg_id,thread_id,sender_id,sender_name,text,msg_type,ts,is_outgoing,raw_json)
        VALUES('file','101','s','An','x','share.file',9,0,?1)";
    store.conn.execute(insert, [r#"{"link_title":"Báo cáo.pdf"}"#]).unwrap();
    put(uin, "Có tệp", "Ghi", |_| {});
    let mut screen = open(uin, cx);
    screen.open_card();
    let chooser = |screen: &Screen<'_>| {
        let view = screen.workspace();
        screen.cx.read(|cx| view.read(cx).note_file_chooser().cloned())
    };
    let press = |screen: &mut Screen<'_>, name: &'static str| {
        let place = screen.cx.debug_bounds(name).unwrap_or_else(|| panic!("no {name}")).center();
        screen.cx.simulate_click(place, Modifiers::none());
        screen.settle();
    };
    let open_chooser = |screen: &mut Screen<'_>| {
        screen.click(MORE, BUTTONS);
        press(screen, "Tệp trong hội thoại…");
        assert!(chooser(screen).is_some());
    };
    let answer = |screen: &mut Screen<'_>, (request, job): (HistoryRequest, HistoryJob)| {
        let result = job.execute(&store, &request).map_err(|error| error.to_string());
        screen.event(GuiEvent::NoteHistory { request, result });
    };

    open_chooser(&mut screen);
    let catalog = history_job(&mut commands);
    screen.keys("escape");
    assert!(chooser(&screen).is_none() && catalog.0.permit.is_cancelled());
    assert!(screen.note().is_some(), "Escape closes only the chooser");
    answer(&mut screen, catalog);

    open_chooser(&mut screen);
    answer(&mut screen, history_job(&mut commands));
    let shown = chooser(&screen).unwrap();
    let model = |screen: &Screen<'_>, what: fn(&FileChooser) -> bool| screen.cx.read(|cx| what(shown.read(cx).model()));
    press(&mut screen, "An");
    assert!(model(&screen, |chooser| chooser.thread.is_some()));
    answer(&mut screen, history_job(&mut commands));
    press(&mut screen, "Báo cáo.pdf");
    assert!(model(&screen, |chooser| chooser.selected.is_some()));
    press(&mut screen, "Đính kèm");
    answer(&mut screen, history_job(&mut commands));
    assert!(chooser(&screen).is_none());
    let files = screen.note().unwrap().attachments;
    assert!(matches!(&files[..], [NoteAttachment::Conversation { source }] if source.display_name == "Báo cáo.pdf"));
}
