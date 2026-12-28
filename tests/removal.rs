//! Deleting a conversation, leaving a group, clearing a history and inviting friends, without a
//! frontend.

use std::collections::HashSet;
use std::path::PathBuf;

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::app_core::attachments::PreparedAttachment;
use zalo_rust::app_core::model::composer::{self, Drafts};
use zalo_rust::app_core::model::group_invite::{create_answered, invite_answered, GroupInvite, Host, InviteTold};
use zalo_rust::app_core::model::removal::{
    self, group_left, ClearEnd, ClearQuestion, DeleteEnd, DeleteQuestion, LeaveQuestion, Restored, Screen,
};
use zalo_rust::app_core::model::threads::ThreadDataState;
use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::chat::{ChatMessage, SidebarMember, Thread};
use zalo_rust::group_create::CreatedGroup;
use zalo_rust::group_invite::InviteOutcome;
use zalo_rust::persist_queue::{ClearKind, DeleteJob};
use zalo_rust::scheduler::ScheduledMessage;
use zalo_rust::store_reads::StoreReadKind;

type Removals = removal::Removals<()>;

fn message(id: &str) -> ChatMessage {
    ChatMessage { id: id.into(), text: format!("tin {id}"), ts: 1_784_000_000_000, ..Default::default() }
}

fn thread(id: &str, messages: &[&str]) -> Thread {
    Thread {
        id: id.into(),
        name: format!("Tên {id}"),
        is_group: id.starts_with('g'),
        preview: "cũ".into(),
        messages: messages.iter().map(|id| message(id)).collect(),
        ..Default::default()
    }
}

/// The main screen, listing everything in order.
struct App {
    data: ThreadDataState,
    composer: composer::Composer<()>,
    drafts: Drafts,
    visible: Vec<String>,
    removals: Removals,
}

impl App {
    /// The first of `ids` is open.
    fn new(ids: &[&str]) -> Self {
        let threads: Vec<_> = ids.iter().map(|id| thread(id, &[&format!("{id}-1")])).collect();
        Self {
            visible: ids.iter().map(|id| id.to_string()).collect(),
            data: ThreadDataState { threads, ..Default::default() },
            composer: Default::default(),
            drafts: Default::default(),
            removals: Default::default(),
        }
    }

    fn change<R>(&mut self, change: impl FnOnce(&mut Removals, &mut Screen<()>) -> R) -> R {
        let (data, composer, drafts) = (&mut self.data, &mut self.composer, &mut self.drafts);
        change(&mut self.removals, &mut Screen { data, composer, drafts, visible: &self.visible })
    }

    fn delete(&mut self, id: &str) -> DeleteJob {
        let asked = DeleteQuestion::new(self.data.threads.iter().find(|thread| thread.id == id).unwrap());
        self.change(|removals, screen| removals.delete(&asked, screen, stamp())).unwrap()
    }

    fn fail(&mut self, job: &DeleteJob) -> Restored {
        let end = self.removals.delete_ended(job.op_id, stamp(), &Err("ổ đĩa đầy".into()));
        let Some(DeleteEnd::Failed { held, why }) = end else { panic!("it failed") };
        assert!(why.contains("ổ đĩa đầy"), "{why}");
        self.change(|_, screen| held.restore(screen))
    }

    fn open(&mut self, id: &str) {
        let from = self.opened().to_owned();
        self.composer.switch(&mut self.data, &mut self.drafts, &from, id);
    }

    fn opened(&self) -> &str {
        self.data.selected().map_or("", |open| open.id.as_str())
    }

    fn ids(&self) -> Vec<&str> {
        self.data.threads.iter().map(|thread| thread.id.as_str()).collect()
    }

    fn message_ids(&self, id: &str) -> Vec<&str> {
        let thread = self.data.threads.iter().find(|thread| thread.id == id).unwrap();
        thread.messages.iter().map(|message| message.id.as_str()).collect()
    }
}

fn stamp() -> AccountStamp {
    AccountStamp::new("100", 1)
}

#[test]
fn the_question_names_the_conversation_and_what_is_cancelled() {
    let mut asked = DeleteQuestion::new(&thread("a", &["a-1", "a-2"]));
    assert_eq!(asked.question(), "Xoá cuộc trò chuyện với \"Tên a\"?");
    let unknown = asked.about();
    asked.scheduled = Some(3);
    assert!(asked.about().contains('3') && asked.about() != unknown);
    let StoreReadKind::DeleteThreadConfirm { thread_id, last_msg_id, is_group, .. } = asked.count() else { panic!() };
    assert_eq!((thread_id.as_str(), last_msg_id.as_str(), is_group), ("a", "a-2", false));
    let mut clear = ClearQuestion::new(&thread("a", &[]));
    assert_eq!(clear.question(), "Xoá lịch sử trò chuyện với \"Tên a\"?");
    let alone = clear.about();
    clear.is_group = true;
    assert!(clear.about().len() > alone.len(), "what a group keeps is told");
    let leave = LeaveQuestion { group_id: "g".into(), name: "x".repeat(50) };
    assert!(leave.question().chars().count() < 50, "a long name is cut");
}

#[test]
fn deleting_the_open_conversation_opens_its_neighbour_and_empties_the_box() {
    let mut app = App::new(&["a", "b", "c"]);
    app.open("b");
    app.drafts.keep("c", "nháp của c", "");
    app.data.unread_counts.insert("b".into(), 2);
    app.composer.input_message = "chưa gửi".into();
    app.composer.replying_to = Some(message("b-1"));
    app.composer.queue_files(vec![PreparedAttachment { path: PathBuf::from("ảnh"), preview: None }], 0, |_, _| ());
    let job = app.delete("b");
    assert_eq!((job.thread_id.as_str(), job.held.keys.len()), ("b", 1));
    assert_eq!((app.ids(), app.opened()), (vec!["a", "c"], "c"));
    assert_eq!(app.composer.input_message, "nháp của c");
    assert!(app.composer.replying_to.is_none() && app.composer.pending_attachments.is_empty());
    assert_eq!(app.data.total_unread(), 0, "what is gone is not unread");
}

#[test]
fn a_failed_delete_puts_all_back_and_opens_it_again() {
    let mut app = App::new(&["a", "b", "c"]);
    app.open("b");
    app.data.unread_counts.insert("b".into(), 2);
    app.composer.input_message = "chưa gửi".into();
    app.composer.replying_to = Some(message("b-1"));
    app.composer.queue_files(vec![PreparedAttachment { path: PathBuf::from("ảnh"), preview: None }], 0, |_, _| ());
    let job = app.delete("b");
    let restored = app.fail(&job);
    assert!(restored.opened);
    assert_eq!((app.ids(), app.opened()), (vec!["a", "b", "c"], "b"));
    assert_eq!(app.composer.input_message, "chưa gửi");
    assert_eq!(app.composer.replying_to.as_ref().map(|reply| reply.id.as_str()), Some("b-1"));
    assert_eq!(app.composer.pending_attachments.len(), 1);
    assert_eq!(app.data.total_unread(), 2);
    assert!(app.removals.delete_ended(job.op_id, stamp(), &Ok(0)).is_none(), "answered once");
}

/// The box holds the text of a scheduled message, which is no draft.
#[test]
fn a_scheduled_message_being_changed_is_not_taken_for_the_draft() {
    let mut app = App::new(&["a", "b"]);
    app.composer.input_message = "chưa gửi".into();
    let scheduled = ScheduledMessage {
        id: 7,
        thread_id: "a".into(),
        thread_name: "Tên a".into(),
        is_group: false,
        text: "họp".into(),
        deliver_at: 0,
        created_at: 0,
        status: "pending".into(),
        error_msg: String::new(),
        mentions: Vec::new(),
    };
    app.composer.edit_scheduled(&scheduled);
    let job = app.delete("a");
    assert_eq!((app.composer.input_message.as_str(), app.composer.scheduled_id()), ("", None));
    app.fail(&job);
    assert_eq!(app.composer.input_message, "chưa gửi");
}

#[test]
fn what_the_user_writes_meanwhile_stays_open() {
    let mut app = App::new(&["a", "b"]);
    app.composer.input_message = "của a".into();
    app.composer.queue_files(vec![PreparedAttachment { path: PathBuf::from("ảnh"), preview: None }], 0, |_, _| ());
    let job = app.delete("a");
    app.composer.input_message = "của b".into();
    let restored = app.fail(&job);
    assert!(!restored.opened && app.composer.waits_in("a"));
    let stored: Vec<_> = restored.drafts.iter().map(|row| (row.thread_id.as_str(), row.text.as_str())).collect();
    assert_eq!(stored, [("a", "của a")], "it was only in the box");
    assert_eq!((app.ids(), app.opened()), (vec!["a", "b"], "b"));
    assert_eq!(app.composer.input_message, "của b");
    app.open("a");
    assert_eq!(app.composer.input_message, "của a");
    assert_eq!(app.composer.pending_attachments.len(), 1);
}

#[test]
fn files_that_come_back_join_those_added_meanwhile() {
    let queue = |app: &mut App, name: &str| {
        let file = PreparedAttachment { path: PathBuf::from(name), preview: None };
        app.composer.queue_files(vec![file], 0, |_, _| ());
    };
    let names = |app: &App| -> Vec<String> {
        app.composer.pending_attachments.iter().map(|file| file.path.display().to_string()).collect()
    };
    for is_open in [true, false] {
        let mut app = App::new(&["a", "b"]);
        queue(&mut app, "cũ");
        app.open("b");
        let job = app.delete("a");
        app.data.threads.push(thread("a", &["a-2"]));
        app.open("a");
        queue(&mut app, "mới");
        if !is_open {
            app.open("b");
        }
        app.fail(&job);
        app.open("a");
        assert_eq!(names(&app), ["cũ", "mới"], "open: {is_open}");
    }
}

#[test]
fn files_waiting_in_a_closed_conversation_go_and_come_back_with_it() {
    let mut app = App::new(&["a", "b"]);
    app.composer.queue_files(vec![PreparedAttachment { path: PathBuf::from("ảnh"), preview: None }], 0, |_, _| ());
    app.open("b");
    let job = app.delete("a");
    assert!(!app.composer.waits_in("a"));
    assert!(!app.fail(&job).opened && app.composer.waits_in("a"));
    assert!(app.composer.pending_attachments.is_empty(), "b shows no file of a");
    app.open("a");
    assert_eq!(app.composer.pending_attachments.len(), 1);
}

#[test]
fn deleting_another_conversation_keeps_the_open_one_and_its_draft() {
    let mut app = App::new(&["a", "b", "c"]);
    app.open("c");
    app.drafts.keep("a", "nháp của a", "a-1");
    app.composer.input_message = "đang gõ".into();
    let job = app.delete("a");
    assert_eq!((app.opened(), app.composer.input_message.as_str()), ("c", "đang gõ"));
    assert!(app.drafts.draft_map.is_empty() && !app.drafts.draft_threads.contains("a"));
    let restored = app.fail(&job);
    assert_eq!(restored, Restored::default());
    assert_eq!((app.ids(), app.opened(), app.composer.input_message.as_str()), (vec!["a", "b", "c"], "c", "đang gõ"));
    assert_eq!(app.drafts.of("a"), ("nháp của a".to_owned(), Some("a-1".to_owned())));
}

#[test]
fn conversations_deleted_together_come_back_in_their_order() {
    let mut app = App::new(&["a", "b", "c"]);
    let jobs = ["a", "b", "c"].map(|id| app.delete(id));
    assert!(app.data.threads.is_empty());
    for job in [&jobs[1], &jobs[2], &jobs[0]] {
        app.fail(job);
    }
    assert_eq!(app.ids(), ["a", "b", "c"]);
}

#[test]
fn a_batch_does_not_bring_it_back_but_a_failure_brings_its_messages() {
    let mut app = App::new(&["a", "b"]);
    let job = app.delete("a");
    let mut batch = vec![thread("a", &["a-2"]), thread("b", &["b-2"])];
    app.removals.hold(&mut batch);
    assert_eq!(batch.iter().map(|thread| thread.id.as_str()).collect::<Vec<_>>(), ["b"]);
    app.fail(&job);
    assert_eq!(app.message_ids("a"), ["a-1", "a-2"]);
}

#[test]
fn a_conversation_that_is_back_already_is_not_doubled() {
    let mut app = App::new(&["a", "b"]);
    let job = app.delete("a");
    app.data.threads.push(thread("a", &["a-2"]));
    app.fail(&job);
    assert_eq!(app.ids(), ["b", "a"]);
    assert_eq!(app.message_ids("a").len(), 2);
}

#[test]
fn a_draft_sent_meanwhile_does_not_come_back() {
    let mut app = App::new(&["a", "b"]);
    app.composer.input_message = "xin chào ".into();
    let job = app.delete("a");
    assert!(!app.removals.draft_sent("a", "khác"));
    assert!(!app.removals.draft_sent("b", "xin chào"));
    assert!(app.removals.draft_sent("a", "xin chào"));
    app.fail(&job);
    assert!(app.composer.input_message.is_empty());
}

#[test]
fn the_server_is_asked_once_the_data_here_is_gone() {
    let mut app = App::new(&["g", "b"]);
    let job = app.delete("g");
    let end = app.removals.delete_ended(job.op_id, stamp(), &Ok(2));
    let Some(DeleteEnd::Done { thread_id, command, told, contact }) = end else { panic!("it is gone") };
    assert_eq!(thread_id, "g");
    assert!(told.contains("Tên g") && told.contains('2'), "{told}");
    let WorkerCmd::DeleteThread { op_id, thread_id, is_group, last_cli_msg_id, .. } = *command else { panic!() };
    assert_eq!((op_id, thread_id.as_str(), is_group, last_cli_msg_id.as_str()), (job.op_id, "g", true, "g-1"));
    assert_eq!(app.removals.held().count(), 0);
    assert!(contact.is_none(), "a group leaves nothing");
}

#[test]
fn a_friend_stays_in_the_contacts_without_the_conversation() {
    let mut app = App::new(&["a", "b", "c"]);
    app.data.threads[0].presentation.is_friend = Some(true);
    app.data.threads[0].presentation.last_message_id = "a-1".into();
    app.data.threads[1].presentation.is_friend = Some(false);
    app.data.threads[1].presentation.contact_name = true;
    let mut contact_of = |id: &str| {
        let job = app.delete(id);
        match app.removals.delete_ended(job.op_id, stamp(), &Ok(0)) {
            Some(DeleteEnd::Done { contact, .. }) => contact,
            _ => panic!("it is gone"),
        }
    };
    let friend = contact_of("a");
    assert!(contact_of("b").is_none(), "no longer a friend");
    assert!(contact_of("c").is_none(), "never a friend");
    let kept = friend.as_deref().unwrap();
    assert!(kept.messages.is_empty() && kept.preview.is_empty() && kept.presentation.last_message_id.is_empty());
    assert_eq!((kept.name.as_str(), kept.presentation.is_friend), ("Tên a", Some(true)));
    assert!(app.data.keep_contact(friend.clone()));
    assert!(!app.data.keep_contact(friend), "a conversation that is back is left as it is");
    assert!(!app.data.keep_contact(None));
    assert_eq!(app.ids(), ["a"]);
}

#[test]
fn a_conversation_that_left_the_list_deletes_no_other() {
    let mut app = App::new(&["a", "b"]);
    let gone = DeleteQuestion::new(&thread("x", &[]));
    assert!(app.change(|removals, screen| removals.delete(&gone, screen, stamp())).is_none());
    let (job, opened) = app.change(|removals, screen| removals.leave("gx", screen, stamp()));
    assert_eq!((job.thread_id.as_str(), opened), ("gx", false));
    assert_eq!(app.ids(), ["a", "b"]);
}

#[test]
fn leaving_a_group_above_the_open_conversation_keeps_that_open() {
    let mut app = App::new(&["g", "b", "c"]);
    app.open("b");
    app.composer.input_message = "đang gõ".into();
    let (job, opened) = app.change(|removals, screen| removals.leave("g", screen, stamp()));
    assert_eq!((job.kind, job.is_group, job.held.keys.len(), opened), (ClearKind::LeftGroup, true, 1, false));
    assert_eq!((app.opened(), app.composer.input_message.as_str()), ("b", "đang gõ"));
    let mut batch = vec![thread("g", &["g-2"]), thread("c", &["c-2"])];
    app.removals.hold(&mut batch);
    assert_eq!(batch.len(), 1, "what still comes for the group is dropped");
    assert_eq!(app.removals.clear_ended(job.op_id, Ok(()), &mut app.data), Some(ClearEnd::GroupGone));
    assert_eq!(app.removals.clear_ended(job.op_id, Ok(()), &mut app.data), None);
}

#[test]
fn leaving_the_open_group_leaves_its_text_behind() {
    let mut app = App::new(&["g", "b"]);
    app.composer.input_message = "gửi nhóm".into();
    app.composer.queue_files(vec![PreparedAttachment { path: PathBuf::from("ảnh"), preview: None }], 0, |_, _| ());
    let (job, opened) = app.change(|removals, screen| removals.leave("g", screen, stamp()));
    assert!(opened);
    assert_eq!((app.opened(), app.composer.input_message.as_str()), ("b", ""));
    assert!(app.composer.pending_attachments.is_empty() && app.drafts.draft_map.is_empty());
    let failed = app.removals.clear_ended(job.op_id, Err("ổ đĩa đầy".into()), &mut app.data);
    let why = "Không xoá được dữ liệu nhóm trên máy: ổ đĩa đầy".to_owned();
    assert_eq!(failed, Some(ClearEnd::Failed { why, restored: false }));
    assert_eq!(app.ids(), ["b"]);
}

#[test]
fn a_group_is_asked_to_be_left_once_until_the_server_answers() {
    let mut app = App::new(&["g", "b"]);
    assert!(app.removals.start_leaving("g", &stamp()));
    assert!(!app.removals.start_leaving("g", &stamp()), "the answer is still awaited");
    assert!(app.removals.start_leaving("h", &stamp()));
    assert!(app.removals.start_leaving("g", &AccountStamp::new("100", 2)), "the old answer is not taken any more");
    app.removals.leaving_ended("g");
    assert!(app.removals.start_leaving("g", &AccountStamp::new("100", 2)));
    let mut batch = vec![thread("g", &["g-2"])];
    app.removals.hold(&mut batch);
    assert_eq!((batch.len(), app.ids()), (1, vec!["g", "b"]), "nothing is taken yet");
}

#[test]
fn the_answer_to_leaving_is_told() {
    assert_eq!(group_left(true, None), Some(Ok("Đã rời nhóm thành công")));
    assert_eq!(group_left(false, Some("mã 3".into())), Some(Err("Rời nhóm thất bại: mã 3".to_owned())));
    assert_eq!(group_left(false, None), None);
}

#[test]
fn a_history_that_could_not_be_cleared_comes_back() {
    let mut app = App::new(&["a"]);
    let job = app.removals.clear_history(&mut app.data, "a", stamp()).unwrap();
    assert_eq!((job.kind, job.held.keys.len()), (ClearKind::History, 1));
    assert!(app.message_ids("a").is_empty() && app.data.threads[0].preview == "Đã xoá lịch sử trò chuyện");
    app.data.threads[0].messages.push(message("a-2"));
    let end = app.removals.clear_ended(job.op_id, Err("ổ đĩa đầy".into()), &mut app.data);
    assert!(matches!(end, Some(ClearEnd::Failed { restored: true, .. })));
    assert_eq!(app.message_ids("a"), ["a-1", "a-2"]);
    let job = app.removals.clear_history(&mut app.data, "a", stamp()).unwrap();
    assert_eq!(
        app.removals.clear_ended(job.op_id, Ok(()), &mut app.data),
        Some(ClearEnd::HistoryGone { thread_id: "a".into() })
    );
    assert!(app.message_ids("a").is_empty());
}

fn friends() -> (ThreadDataState, HashSet<String>) {
    let threads = ["1", "2", "3", "g"].map(|id| thread(id, &[]));
    let ids = ["1", "2", "3"].map(str::to_owned).into();
    (ThreadDataState { threads: threads.into(), ..Default::default() }, ids)
}

fn offered(invite: &GroupInvite) -> Vec<&str> {
    invite.rows.iter().map(|row| row.id.as_str()).collect()
}

#[test]
fn friends_are_offered_who_are_no_members_and_not_hidden() {
    let (mut data, friend_ids) = friends();
    let host = Host { uin: "100", send2me_id: "", friend_ids: &friend_ids };
    let mut invite = GroupInvite::new("g", "Nhóm");
    invite.refresh(&data, host, |thread| thread.id == "2");
    assert_eq!(offered(&invite), ["1", "3"]);
    invite.refresh(&data, host, |_| false);
    assert_eq!(offered(&invite), ["1", "2", "3"], "the PIN was given meanwhile");
    invite.toggle("1", "Tên 1");
    invite.toggle("3", "Tên 3");
    let member = SidebarMember { id: "3".into(), ..Default::default() };
    data.set_members("g".into(), vec![member]);
    invite.refresh(&data, host, |_| false);
    assert_eq!((offered(&invite), invite.selected.len()), (vec!["1", "2"], 1), "3 is in the group now");
    invite.query = "ten 2".into();
    invite.refresh(&data, host, |_| false);
    assert_eq!(offered(&invite), ["2"]);
}

#[test]
fn a_new_group_needs_two_people_and_takes_their_names() {
    let (data, _) = friends();
    let mut group = GroupInvite::create(Some(("1".into(), "Tên 1".into())));
    assert_eq!((group.title(), group.button().as_str(), group.is_ready()), ("Tạo nhóm", "Tạo nhóm (1)", false));
    group.toggle("2", "Tên 2");
    let asked = |group: &GroupInvite| {
        let WorkerCmd::CreateGroup { uin, activation_gen, name, user_ids } = group.command("100", 4) else { panic!() };
        assert_eq!((uin.as_str(), activation_gen, user_ids), ("100", 4, vec!["1".to_owned(), "2".to_owned()]));
        name
    };
    assert!(group.is_ready());
    assert_eq!(asked(&group), "Tên 1, Tên 2");
    group.group_name = " Đi chơi ".into();
    assert_eq!(asked(&group), "Đi chơi");

    group.asked(true);
    let mut dialog = Some(group);
    assert_eq!(create_answered(&mut dialog, Err("mã 9".into()), &data.threads), InviteTold::Failed(None));
    assert!(dialog.as_ref().is_some_and(|dialog| dialog.error == "Không tạo được nhóm: mã 9" && dialog.is_ready()));
    dialog.as_mut().unwrap().asked(true);
    let mut created = CreatedGroup { id: "9".into(), name: "Đi chơi".into(), rejected: vec![("2".into(), "188".into())] };
    let told = create_answered(&mut dialog, Ok(&created), &data.threads);
    let text = "Đã tạo nhóm: Đi chơi. Không thêm được: Tên 2 (mã 188).";
    assert_eq!((told, dialog.is_none()), (InviteTold::Refused(text.into()), true));
    created.rejected.clear();
    let mut other = Some(GroupInvite::new("g", "Nhóm"));
    let told = create_answered(&mut other, Ok(&created), &data.threads);
    assert_eq!(told, InviteTold::Done("Đã tạo nhóm: Đi chơi".into()));
    assert!(other.is_some(), "a dialog for another group stays");
}

#[test]
fn an_invitation_shows_why_it_failed_and_closes_when_it_worked() {
    let (data, _) = friends();
    let mut invite = GroupInvite::new("g", "Nhóm");
    assert_eq!((invite.is_ready(), invite.button().as_str()), (false, "Thêm (0)"));
    invite.toggle("1", "Tên 1");
    assert_eq!((invite.is_ready(), invite.button().as_str()), (true, "Thêm (1)"));
    invite.asked(false);
    assert!(!invite.sending && !invite.error.is_empty());
    let WorkerCmd::InviteToGroup { uin, activation_gen, group_id, user_ids } = invite.command("100", 4) else {
        panic!()
    };
    assert_eq!((uin.as_str(), activation_gen, group_id.as_str(), user_ids), ("100", 4, "g", vec!["1".to_owned()]));
    invite.asked(true);
    assert!(!invite.is_ready() && invite.error.is_empty() && invite.button() == "Đang thêm…");

    let mut dialog = Some(invite);
    let failed = |dialog: &mut _, group: &str| invite_answered(dialog, group, Err("mã 9".into()), &data.threads);
    let why = "Không thêm được thành viên: mã 9";
    assert_eq!(failed(&mut dialog, "gx"), InviteTold::Failed(Some(why.into())), "of another group");
    assert!(dialog.as_ref().is_some_and(|dialog| dialog.sending));
    assert_eq!(failed(&mut dialog, "g"), InviteTold::Failed(None));
    assert!(dialog.as_ref().is_some_and(|dialog| dialog.error == why && dialog.is_ready()));
    dialog.as_mut().unwrap().asked(true);
    let outcome = InviteOutcome { added: vec!["1".into(), "9".into()], ..Default::default() };
    let told = invite_answered(&mut dialog, "g", Ok(outcome), &data.threads);
    assert_eq!(told, InviteTold::Done("Đã thêm vào nhóm: Tên 1, Người dùng Zalo.".into()));
    assert!(dialog.is_none());
    let outcome = InviteOutcome { rejected: vec![("1".into(), "3".into())], ..Default::default() };
    assert!(matches!(invite_answered(&mut dialog, "g", Ok(outcome), &data.threads), InviteTold::Refused(_)));
}
