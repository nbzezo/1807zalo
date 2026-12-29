//! The message box and the messages on their way out, without a frontend.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::app_core::attachments::{PreparedAttachment, MAX_PENDING_ATTACHMENTS};
use zalo_rust::app_core::model::composer::{
    self, group_candidates, peer_candidate, DraftWrite, Drafts, FailedEdit, Submit, Switched,
};
use zalo_rust::app_core::model::sending::{sent_sticker, Outgoing};
use zalo_rust::app_core::model::threads::ThreadDataState;
use zalo_rust::app_core::worker::{WorkerCmd, WORKER_TX};
use zalo_rust::audio::VoiceRecorder;
use zalo_rust::chat::{ChatMessage, SidebarMember, Thread};
use zalo_rust::message_edit::EditFailStage;
use zalo_rust::message_model::DeliveryState;
use zalo_rust::outbox::RecoveryBook;
use zalo_rust::outgoing::{echo_id, sent_message, FailureOutcome};
use zalo_rust::store::DraftEntry;
use zalo_rust::store_reads::StoreReadKind;
use zalo_rust::thread_draft::{DraftChangeLog, LoadedDrafts, PersistDraft};

type Composer = composer::Composer<()>;

const ME: &str = "100";

fn message(id: &str, text: &str) -> ChatMessage {
    ChatMessage { id: id.into(), text: text.into(), ts: 5_000, is_outgoing: true, ..Default::default() }
}

fn list() -> ThreadDataState {
    let group = Thread {
        id: "g".into(),
        is_group: true,
        messages: vec![message("m1", "tin cũ"), message("m2", "tin khác")],
        ..Default::default()
    };
    let peer = Thread { id: "p".into(), messages: vec![message("m9", "chào")], ..Default::default() };
    ThreadDataState { threads: vec![group, peer], ..Default::default() }
}

fn typed(text: &str) -> Composer {
    Composer { input_message: text.into(), ..Default::default() }
}

fn file(path: &str) -> PreparedAttachment {
    PreparedAttachment { path: PathBuf::from(path), preview: None }
}

fn row(thread: &str, text: &str, reply: &str) -> PersistDraft {
    PersistDraft { thread_id: thread.into(), text: text.into(), reply_ref: reply.into() }
}

fn stamp() -> AccountStamp {
    AccountStamp::new(ME, 1)
}

#[test]
fn a_text_is_sent_trimmed_with_its_reply_and_tags() {
    let data = list();
    let mut composer = typed("  Chào @an");
    assert_eq!(composer.mention_query(ME, "g", None).as_deref(), Some("an"));
    let cursor = composer.confirm_mention(None, "An Bình", "42");
    assert_eq!((composer.input_message.as_str(), cursor), ("  Chào @An Bình ", Some(16)));
    assert_eq!(composer.mention_query(ME, "g", cursor), None, "a tag that is set asks for nothing");
    composer.replying_to = Some(message("m1", "tin cũ"));
    let Submit::Text { text, quoted, mentions } = composer.submit(ME, &data, "g") else { panic!() };
    assert_eq!(text, "Chào @An Bình");
    assert_eq!(quoted.map(|quoted| quoted.id).as_deref(), Some("m1"));
    assert_eq!(mentions.len(), 1);
    assert!(composer.input_message.is_empty() && composer.replying_to.is_none());
    assert!(matches!(composer.submit(ME, &data, "g"), Submit::Nothing));
}

#[test]
fn files_go_with_the_text_and_leave_the_reply() {
    let mut composer = typed(" kèm ảnh ");
    composer.replying_to = Some(message("m1", "tin cũ"));
    composer.queue_files(vec![file("a"), file("b")], 0, |_, _| ());
    let Submit::Files { paths, caption, .. } = composer.submit(ME, &list(), "g") else { panic!() };
    assert_eq!((paths, caption.as_str()), (vec![PathBuf::from("a"), PathBuf::from("b")], "kèm ảnh"));
    assert!(composer.pending_attachments.is_empty() && composer.replying_to.is_some());
}

#[test]
fn an_edit_puts_the_draft_aside_and_gives_it_back() {
    let data = list();
    let mut composer = typed("đang gõ dở");
    composer.replying_to = Some(message("m2", "tin khác"));
    composer.queue_files(vec![file("a")], 0, |_, _| ());
    composer.begin_edit(ME, "g", true, &data.threads[0].messages[0]);
    assert_eq!(composer.input_message, "tin cũ");
    composer.begin_edit(ME, "g", true, &data.threads[0].messages[1]);
    assert_eq!(composer.input_message, "tin khác");

    composer.input_message = " tin mới ".into();
    let Submit::Edit { is_group, old_msg, text, .. } = composer.submit(ME, &data, "g") else { panic!() };
    assert_eq!((is_group, old_msg.id.as_str(), text.as_str()), (true, "m2", "tin mới"));
    assert_eq!(composer.input_message, " tin mới ", "kept as typed until the worker has it");
    assert!(composer.end_edit());
    assert_eq!(composer.input_message, "đang gõ dở");
    assert!(!composer.end_edit());
    assert!(composer.replying_to.is_some() && composer.pending_attachments.len() == 1, "an edit sends neither");
}

#[test]
fn an_unchanged_or_empty_edit_sends_nothing() {
    let data = list();
    for left in ["", "  tin cũ "] {
        let mut composer = typed("nháp");
        composer.begin_edit(ME, "g", true, &data.threads[0].messages[0]);
        composer.input_message = left.into();
        assert!(composer.can_send(), "an empty box ends the edit");
        assert!(matches!(composer.submit(ME, &data, "g"), Submit::EditEnded));
        assert_eq!(composer.input_message, "nháp");
    }
}

#[test]
fn an_edited_message_that_left_the_list_is_still_replaced() {
    let mut data = list();
    let mut composer = Composer::default();
    composer.begin_edit(ME, "g", true, &data.threads[0].messages[0]);
    data.threads[0].messages.clear();
    composer.input_message = "tin mới".into();
    let Submit::Edit { old_msg, .. } = composer.submit(ME, &data, "g") else { panic!() };
    assert_eq!((old_msg.id.as_str(), old_msg.text.as_str(), old_msg.ts), ("m1", "tin cũ", 5_000));
}

#[test]
fn an_edit_of_another_conversation_becomes_a_message_without_a_quote() {
    let data = list();
    let mut composer = Composer { replying_to: Some(message("m9", "chào")), ..Default::default() };
    composer.begin_edit(ME, "g", true, &data.threads[0].messages[0]);
    let Submit::Text { text, quoted, .. } = composer.submit(ME, &data, "p") else { panic!() };
    assert_eq!((text.as_str(), quoted.is_none()), ("tin cũ", true));
    assert!(composer.replying_to.is_some() && composer.editing_message.is_none());
}

#[test]
fn a_switch_keeps_each_draft_with_its_reply() {
    let (mut data, mut drafts) = (list(), Drafts::default());
    let mut composer = typed("cho nhóm");
    composer.replying_to = Some(message("m1", "tin cũ"));
    let left = composer.switch(&mut data, &mut drafts, "g", "p");
    assert_eq!(left, Some(Switched::Other(Some(row("g", "cho nhóm", "m1")))));
    assert_eq!((data.selected_thread_index, composer.input_message.as_str()), (1, ""));
    assert!(composer.replying_to.is_none() && drafts.draft_threads.contains("g"));

    assert_eq!(composer.switch(&mut data, &mut drafts, "p", "p"), Some(Switched::Same));
    assert_eq!(composer.switch(&mut data, &mut drafts, "p", "gone"), None);
    composer.switch(&mut data, &mut drafts, "p", "g");
    assert_eq!(composer.input_message, "cho nhóm");
    assert_eq!(composer.replying_to.as_ref().map(|reply| reply.id.as_str()), Some("m1"));
}

#[test]
fn leaving_an_edit_keeps_the_draft_before_it() {
    let (mut data, mut drafts) = (list(), Drafts::default());
    let mut composer = typed("nháp");
    composer.begin_edit(ME, "g", true, &data.threads[0].messages[0]);
    composer.input_message = "đang sửa".into();
    composer.switch(&mut data, &mut drafts, "g", "p");
    assert!(composer.editing_message.is_none() && composer.input_message.is_empty());
    assert_eq!(drafts.of("g").0, "nháp");
}

#[test]
fn a_reply_whose_message_is_gone_is_forgotten() {
    let (mut data, mut drafts) = (list(), Drafts::default());
    drafts.keep("p", "nháp", "missing");
    let mut composer = Composer::default();
    composer.switch(&mut data, &mut drafts, "g", "p");
    assert!(composer.replying_to.is_none() && drafts.of("p").1.is_some(), "it may be stored");
    let read = StoreReadKind::ReplyMessage { thread_id: "p".into(), msg_id: "missing".into() };
    assert_eq!((composer.reply_to_read(), composer.reply_to_read()), (Some(read), None), "read once");
    assert!(!composer.reply_read(&mut drafts, "p", "missing", None));
    assert!(composer.replying_to.is_none() && drafts.of("p").1.is_none());
}

#[test]
fn a_reply_whose_message_is_not_loaded_comes_back_once_it_is_read() {
    let (mut data, mut drafts) = (list(), Drafts::default());
    drafts.keep("p", "nháp", "old");
    let mut composer = Composer::default();
    composer.switch(&mut data, &mut drafts, "g", "p");
    let left = composer.switch(&mut data, &mut drafts, "p", "g");
    assert_eq!(left, Some(Switched::Other(Some(row("p", "nháp", "old")))), "left before it was read, nothing is lost");
    assert!(!composer.reply_read(&mut drafts, "p", "old", Some(message("old", "xưa"))), "the conversation was left");
    assert!(composer.replying_to.is_none() && composer.reply_to_read().is_none());

    composer.switch(&mut data, &mut drafts, "g", "p");
    assert!(composer.reply_to_read().is_some());
    assert!(!composer.is_free_for(&data, &drafts, "p"));
    assert!(composer.reply_read(&mut drafts, "p", "old", Some(message("old", "xưa"))));
    let Submit::Text { quoted, .. } = composer.submit(ME, &data, "p") else { panic!() };
    assert_eq!(quoted.map(|quoted| quoted.id).as_deref(), Some("old"));
}

#[test]
fn a_new_reply_is_not_replaced_by_the_one_of_the_draft() {
    let (mut data, mut drafts) = (list(), Drafts::default());
    drafts.keep("p", "nháp", "old");
    let mut composer = Composer::default();
    composer.switch(&mut data, &mut drafts, "g", "p");
    assert!(composer.reply_to_read().is_some());
    composer.reply_to(false, message("m9", "chào"), None);
    assert!(!composer.reply_read(&mut drafts, "p", "old", Some(message("old", "xưa"))));
    assert_eq!(composer.replying_to.as_ref().map(|reply| reply.id.as_str()), Some("m9"));
}

fn failed(stage: EditFailStage) -> FailedEdit<'static> {
    FailedEdit { thread_id: "g", old_id: "m1", text: "tin mới", mentions: &[], stage }
}

#[test]
fn a_failed_edit_comes_back_wherever_the_user_is() {
    let (mut data, mut drafts) = (list(), Drafts::default());

    let mut composer = typed("gõ sau đó");
    assert_eq!(composer.return_edit(ME, &data, &mut drafts, failed(EditFailStage::RecallFailed)), None);
    assert_eq!(composer.input_message, "tin mới");
    assert_eq!(composer.editing_message.as_ref().map(|edit| edit.draft.as_str()), Some("gõ sau đó"));

    composer.return_edit(ME, &data, &mut drafts, failed(EditFailStage::ResendFailed));
    let edit = composer.editing_message.as_ref();
    assert_eq!(edit.map(|edit| edit.draft.as_str()), Some("gõ sau đó\n\ntin mới"), "another edit is not disturbed");

    let mut composer = typed("gõ sau đó");
    composer.return_edit(ME, &data, &mut drafts, failed(EditFailStage::ResendFailed));
    assert_eq!(composer.input_message, "gõ sau đó\n\ntin mới");

    data.selected_thread_index = 1;
    drafts.keep("g", "nháp", "m2");
    let mut composer = typed("cho người khác");
    let stored = composer.return_edit(ME, &data, &mut drafts, failed(EditFailStage::ResendFailed));
    assert_eq!(stored, Some(row("g", "nháp\n\ntin mới", "m2")));
    assert_eq!(composer.input_message, "cho người khác");
}

#[test]
fn an_unsent_text_returns_only_to_a_free_place() {
    let (data, mut drafts) = (list(), Drafts::default());
    let mut composer = Composer::default();
    assert!(composer.is_free_for(&data, &drafts, "g") && composer.is_free_for(&data, &drafts, "p"));
    composer.replying_to = Some(message("m1", "tin cũ"));
    drafts.keep("p", "", "m9");
    assert!(!composer.is_free_for(&data, &drafts, "g") && !composer.is_free_for(&data, &drafts, "p"));

    composer.input_message = "gõ thêm".into();
    assert_eq!(composer.show_recovered(&data, &mut drafts, "g", "chưa gửi"), row("g", "gõ thêm\nchưa gửi", "m1"));
    assert_eq!(composer.show_recovered(&data, &mut drafts, "p", "chưa gửi"), row("p", "chưa gửi", "m9"));
    assert_eq!(drafts.of("p").0, "chưa gửi");
}

#[test]
fn a_draft_being_restored_survives_a_switch_and_a_send() {
    let mut recovery = RecoveryBook::default();
    assert_eq!(DraftWrite::leaving(row("g", "a", ""), &recovery), DraftWrite::Save(row("g", "a", "")));
    assert_eq!(DraftWrite::sent("g", "a", &recovery), DraftWrite::Delete("g".into()));
    recovery.try_start("c1", "g");
    assert_eq!(DraftWrite::leaving(row("g", "a", ""), &recovery), DraftWrite::Merge(row("g", "a", "")));
    assert_eq!(DraftWrite::sent("g", "a", &recovery), DraftWrite::DeleteSent("g".into(), "a".into()));
    assert_eq!(DraftWrite::sent("p", "a", &recovery), DraftWrite::Delete("p".into()));
}

#[test]
fn a_draft_is_the_sent_text_only_when_it_is_the_same() {
    let mut drafts = Drafts::default();
    drafts.keep("g", " xin chào ", "");
    assert!(drafts.is_sent("g", "xin chào") && !drafts.is_sent("g", "khác") && !drafts.is_sent("p", ""));
    drafts.forget("g");
    assert!(drafts.draft_map.is_empty() && drafts.draft_threads.is_empty());
}

#[test]
fn the_peer_hears_of_typing_every_few_seconds() {
    let mut composer = Composer::default();
    let start = Instant::now();
    let after = |ms| start + Duration::from_millis(ms);
    assert!(composer.typing_due("g", start));
    assert!(!composer.typing_due("g", after(3_199)));
    assert!(composer.typing_due("p", after(3_199)), "another conversation is told at once");
    assert!(composer.typing_due("p", after(6_399)));
}

#[test]
fn files_are_queued_once_and_up_to_the_limit() {
    let mut composer = Composer::default();
    let mut queue = |names: std::ops::Range<usize>, dropped| {
        let items = names.map(|name| file(&name.to_string())).collect();
        composer.queue_files(items, dropped, |_, _| ())
    };
    assert_eq!(queue(0..2, 0), (2, "Đã thêm 2 tệp (2 đang chờ) — nhấn Enter để gửi".into()));
    assert_eq!(queue(0..2, 0), (0, "Không có tập tin mới để đính kèm".into()));
    let all = MAX_PENDING_ATTACHMENTS;
    let told = format!("Đã thêm {} tệp, bỏ qua 4 tệp vì vượt giới hạn {all} tệp", all - 2);
    assert_eq!(queue(0..all + 3, 1), (all - 2, told));
}

/// Paths of the files the box shows.
fn shown(composer: &Composer) -> Vec<String> {
    composer.pending_attachments.iter().map(|file| file.path.display().to_string()).collect()
}

#[test]
fn waiting_files_and_a_recording_stay_with_their_conversation() {
    let (mut data, mut drafts, mut composer) = (list(), Drafts::default(), Composer::default());
    composer.queue_files(vec![file("a")], 0, |_, _| ());
    composer.voice_recorder = Some(VoiceRecorder::from_samples(vec![0.1; 16_000]));
    composer.switch(&mut data, &mut drafts, "g", "p");
    assert!(shown(&composer).is_empty() && composer.voice_recorder.is_none() && composer.waits_in("g"));
    assert!(matches!(composer.submit(ME, &data, "p"), Submit::Nothing), "p is not sent the file of g");
    composer.queue_files(vec![file("b")], 0, |_, _| ());
    composer.switch(&mut data, &mut drafts, "p", "g");
    assert_eq!(shown(&composer), ["a"]);
    let recorder = composer.voice_recorder.as_ref().unwrap();
    assert!(recorder.is_held() && recorder.samples() == 16_000, "the microphone is off, nothing is lost");
    let length = recorder.elapsed();
    std::thread::sleep(Duration::from_millis(5));
    assert_eq!(recorder.elapsed(), length);
    composer.switch(&mut data, &mut drafts, "g", "g");
    assert_eq!((shown(&composer).len(), composer.waits_in("g"), composer.waits_in("p")), (1, false, true));
}

#[test]
fn files_that_come_late_go_where_they_were_chosen() {
    let (mut data, mut drafts, mut composer) = (list(), Drafts::default(), Composer::default());
    composer.queue_files(vec![file("a")], 0, |_, _| ());
    composer.switch(&mut data, &mut drafts, "g", "p");
    let (added, told) = composer.queue_files_for(&data, "g", vec![file("a"), file("c")], 0, |_, _| ());
    assert!(!added && told.contains("Đã giữ 1 tệp"), "{told}");
    assert!(shown(&composer).is_empty());
    assert!(composer.queue_files_for(&data, "p", vec![file("b")], 0, |_, _| ()).0);
    let (added, told) = composer.queue_files_for(&data, "gone", vec![file("d")], 0, |_, _| ());
    assert!(!added && told.contains("không còn trong danh sách"));
    composer.switch(&mut data, &mut drafts, "p", "g");
    assert_eq!(shown(&composer), ["a", "c"]);
}

#[test]
fn a_picture_keeps_its_size_and_preview() {
    let mut composer = composer::Composer::<u32>::default();
    let preview = Some((640, 480, image::RgbaImage::new(64, 48)));
    composer.queue_files(vec![PreparedAttachment { path: "a.png".into(), preview }], 0, |_, picture| picture.width());
    let queued = &composer.pending_attachments[0];
    assert_eq!((queued.dims, queued.thumb), (Some((640, 480)), Some(64)));
}

#[test]
fn closed_suggestions_stay_closed_for_the_same_name() {
    let mut composer = typed("@bì, nhớ nhé");
    assert_eq!(composer.mention_query(ME, "g", Some(3)).as_deref(), Some("bì"));
    composer.dismissed_mention_suggest_for = Some("bì".into());
    assert_eq!(composer.mention_query(ME, "g", Some(3)), None);
    assert_eq!(composer.mention_query(ME, "g", Some(2)).as_deref(), Some("b"));
    assert_eq!(composer.confirm_mention(Some(3), "Bình", "7"), Some(6));
    assert_eq!(composer.input_message, "@Bình , nhớ nhé");
    assert_eq!(composer.dismissed_mention_suggest_for, None);
}

#[test]
fn members_are_found_without_accents() {
    let member =
        |id: &str, name: &str| SidebarMember { id: id.into(), name: name.into(), avatar: None, role: String::new() };
    let members = [member("1", "Đặng Bình"), member("2", "Lan"), member("3", " ")];
    let names = |query: &str| -> Vec<String> {
        group_candidates(query, Some(&members), |_| None).into_iter().map(|person| person.name).collect()
    };
    assert_eq!(names(""), ["All", "Đặng Bình", "Lan"]);
    assert_eq!(names("binh"), ["Đặng Bình"]);
    assert_eq!(names("tất cả"), ["All"]);
    assert_eq!(group_candidates("", None, |_| None).len(), 1, "members not loaded yet");
    assert!(peer_candidate("lan", "Lan", None).is_some_and(|peer| peer.uid.is_empty()));
    assert!(peer_candidate("x", "Lan", None).is_none() && peer_candidate("", "", None).is_none());
}

#[test]
fn members_are_found_and_shown_by_the_name_the_user_gave() {
    let member = |id: &str, name: &str| SidebarMember { id: id.into(), name: name.into(), ..Default::default() };
    let members = [member("1", "Thanh Bình"), member("2", "Lan")];
    let saved = |id: &str| (id == "1").then_some("Chị Kho");
    let names = |query: &str| -> Vec<String> {
        group_candidates(query, Some(&members), saved).into_iter().map(|person| person.name).collect()
    };
    assert_eq!(names("chi kho"), ["Chị Kho"]);
    assert_eq!(names("thanh"), ["Chị Kho"], "the name from Zalo finds them too");
    assert_eq!(names(""), ["All", "Chị Kho", "Lan"]);
}

#[test]
fn a_group_gets_tags_with_the_names_from_zalo() {
    let mut composer = typed("Chị Kho ơi @");
    for (name, uid) in [("Lan", "2"), ("Chị Kho", "1"), ("Chị Kho", "3")] {
        let end = composer.input_message.chars().count();
        composer.mention_query(ME, "g", Some(end));
        composer.confirm_mention(Some(end), name, uid);
        composer.input_message.push('@');
    }
    composer.input_message.pop();
    composer.input_message.push_str("xem nhé");
    composer.tag_by_zalo_names(ME, "g", |uid| (uid == "1").then_some(("Chị Kho", "Nguyễn Thanh Bình")));
    let Submit::Text { text, mentions, .. } = composer.submit(ME, &list(), "g") else { panic!("nothing sent") };
    assert_eq!(text, "Chị Kho ơi @Lan @Nguyễn Thanh Bình @Chị Kho xem nhé", "only the tag of that member changes");
    let wire = zalo_rust::outgoing_mentions::wire_mentions(&text, &mentions);
    let tags: Vec<_> = wire.iter().map(|tag| (tag["pos"].as_u64(), tag["len"].as_u64(), tag["uid"].as_str())).collect();
    assert_eq!(tags, [
        (Some(11), Some(4), Some("2")),
        (Some(16), Some(18), Some("1")),
        (Some(35), Some(8), Some("3")),
    ]);
}

#[test]
fn a_message_shows_at_once_and_fails_without_a_worker() {
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    assert!(WORKER_TX.set(sender).is_ok());
    let mut data = list();
    let quoted = Some(message("m1", "tin cũ"));
    let outgoing = Outgoing::new("g", true, "trả lời".into(), quoted, Vec::new());
    let (echo, id) = (outgoing.echo(), outgoing.client_id);
    data.send_text(outgoing, echo, stamp());
    let last = data.threads[0].messages.last().expect("echo");
    assert_eq!((last.delivery, last.reply_to_id.as_deref()), (DeliveryState::Pending, Some("m1")));
    let sent = receiver.try_recv();
    assert!(matches!(sent, Ok(WorkerCmd::SendQuote { client_id, ref to_id, .. }) if client_id == id && to_id == "g"));

    drop(receiver);
    let outgoing = Outgoing::new("g", true, "nữa".into(), None, Vec::new());
    let echo = outgoing.echo();
    data.send_text(outgoing, echo, stamp());
    assert_eq!(data.threads[0].messages.last().map(|last| last.delivery), Some(DeliveryState::Failed));
}

fn with_failed(reply: Option<&str>) -> ThreadDataState {
    let mut data = list();
    let mut unsent = message(&echo_id("77"), "chưa gửi");
    unsent.client_message_id = "77".into();
    unsent.delivery = DeliveryState::Failed;
    unsent.reply_to_id = reply.map(Into::into);
    data.threads[0].messages.push(unsent);
    data
}

#[test]
fn a_failed_message_is_sent_again_with_its_quote() {
    let mut data = with_failed(Some("m1"));
    let Ok(Some((again, failed))) = data.take_for_resend("g", &echo_id("77")) else { panic!() };
    assert_eq!((again.text.as_str(), failed.as_str()), ("chưa gửi", "77"));
    assert_eq!(again.quoted.map(|quoted| quoted.id).as_deref(), Some("m1"));
    assert_eq!(data.threads[0].messages.len(), 2, "the failed one is gone");
    assert!(matches!(data.take_for_resend("g", &echo_id("77")), Ok(None)));

    let mut data = with_failed(Some("not loaded"));
    assert!(data.take_for_resend("g", &echo_id("77")).is_err());
    assert_eq!(data.threads[0].messages.len(), 3, "nothing is lost");
}

#[test]
fn the_answer_to_a_send_lands_where_the_message_is() {
    let mut data = with_failed(None);
    let sent = sent_message("77", "900", "chưa gửi".into(), None);
    assert_eq!(data.confirm_sent([], "renamed", sent.clone()).as_deref(), Some("g"), "found by its echo");
    assert!(data.threads[0].messages.iter().any(|shown| shown.id == "900"));
    assert_eq!(data.threads[0].preview, "chưa gửi");

    let mut deleting = with_failed(None).threads.swap_remove(0);
    data.threads.remove(0);
    assert_eq!(data.confirm_sent([&mut deleting], "g", sent), None, "a conversation being deleted is not stored");
    assert!(deleting.messages.iter().any(|shown| shown.id == "900"));
}

#[test]
fn a_failure_is_told_when_its_mark_is_out_of_sight() {
    let fail = |data: &mut ThreadDataState, client: &str| {
        let failure = data.send_failed([], "g".into(), client, DeliveryState::Failed);
        (failure.outcome, failure.elsewhere)
    };
    let mut data = with_failed(None);
    assert_eq!(fail(&mut data, "77"), (FailureOutcome::Marked, false));
    data.selected_thread_index = 1;
    assert_eq!(fail(&mut data, "77"), (FailureOutcome::Marked, true));
    assert_eq!(fail(&mut data, "88"), (FailureOutcome::NotShown, false));

    let mut deleting = with_failed(None).threads.swap_remove(0);
    data.threads.remove(0);
    let failure = data.send_failed([&mut deleting], "g".into(), "77", DeliveryState::Failed);
    assert!(failure.outcome == FailureOutcome::Marked && !failure.elsewhere, "nothing is said of one being deleted");
}

#[test]
fn a_sent_sticker_without_a_server_id_keeps_its_own() {
    let sticker = sent_sticker("5".into(), String::new(), (1, 2, 3));
    assert_eq!((sticker.id.as_str(), sticker.text.as_str()), ("out_5", "[Nhãn dán]"));
    assert_eq!((sticker.sticker_id, sticker.sticker_cate_id, sticker.sticker_type), (Some(1), Some(2), Some(3)));
    assert_eq!(sent_sticker("5".into(), "9".into(), (1, 2, 3)).id, "9");
}

fn stored(thread: &str, text: &str) -> LoadedDrafts {
    let entry = DraftEntry { thread_id: thread.into(), text: text.into(), reply_ref: String::new(), updated_at: 0 };
    LoadedDrafts { draft_threads: vec![thread.to_owned()], drafts: vec![entry] }
}

#[test]
fn stored_drafts_that_come_before_the_conversations_are_shown_and_kept() {
    let (mut box_, mut drafts, log) = (Composer::default(), Drafts::default(), DraftChangeLog::default());
    let data = list();
    let open = data.selected().unwrap().id.clone();
    let empty = ThreadDataState::default();
    box_.take_drafts(&empty, &mut drafts, stored(&open, "Đang viết"), &log, 0);
    assert_eq!(box_.put_aside(&empty, &mut drafts), None);
    assert_eq!(box_.put_aside(&data, &mut drafts), Some(row(&open, "Đang viết", "")), "never emptied unseen");
    assert_eq!(box_.input_message, "Đang viết");
}

#[test]
fn stored_drafts_do_not_replace_what_was_typed_meanwhile() {
    let (mut box_, mut drafts, log) = (typed("Mới"), Drafts::default(), DraftChangeLog::default());
    let data = list();
    let open = data.selected().unwrap().id.clone();
    box_.take_drafts(&data, &mut drafts, stored(&open, "Cũ"), &log, 0);
    assert_eq!(box_.input_message, "Mới");
    assert_eq!(box_.put_aside(&data, &mut drafts), Some(row(&open, "Mới", "")));
}
