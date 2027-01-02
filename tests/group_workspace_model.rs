//! "Workspace nhóm": a note is never replaced by an older or an empty one, and nothing about a
//! deleted conversation is stored again.

use std::time::{Duration, Instant};

use zalo_rust::app_core::model::group_workspace::{
    bar_heights, matches, peak_line, store_may_read_files, summarize_with, totals_line, GroupWorkspace, Watch,
    NOTHING_TO_SUM_UP, WATCH_REFUSED,
};
use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::group_llm::{GroupContext, GroupRecentMessage, LlmProvider};
use zalo_rust::group_stats::GroupStats;
use zalo_rust::store::MessageStore;
use zalo_rust::store_reads::{run, StoreRead, StoreReadKind};
use zalo_rust::store_writes::StoreWriteKind;

const SEC: Duration = Duration::from_secs(1);

fn threads() -> Vec<Thread> {
    let group = |id: &str| Thread { id: id.into(), is_group: true, ..Thread::default() };
    vec![group("g1"), group("g2")]
}

fn texts(notes: Vec<StoreWriteKind>) -> Vec<(String, String)> {
    let text = |note| match note {
        StoreWriteKind::GroupNote { thread_id, text, .. } => (thread_id, text),
        other => panic!("{other:?}"),
    };
    notes.into_iter().map(text).collect()
}

fn read(note: &str) -> GroupWorkspace {
    let mut model = GroupWorkspace::default();
    assert!(model.read_due("g1"));
    model.came("g1", Ok((note.to_owned(), vec!["giá".to_owned()])));
    model
}

#[test]
fn a_note_cannot_be_typed_before_the_stored_one_is_here() {
    let (mut model, now) = (GroupWorkspace::default(), Instant::now());
    assert!(model.read_due("g1"));
    assert!(!model.read_due("g1"), "one read is enough");
    assert_eq!(model.note("g1"), None);
    model.type_note("g1", "mới".into(), now);
    assert!(model.flush(&threads()).is_empty(), "it would replace the stored note");
    model.came("g1", Ok(("đã lưu".into(), Vec::new())));
    assert_eq!(model.note("g1"), Some("đã lưu"));
}

#[test]
fn a_note_that_cannot_be_read_is_not_empty() {
    let mut model = GroupWorkspace::default();
    assert!(model.read_due("g1"));
    model.came("g1", Err("busy".into()));
    assert!(model.is_unreadable("g1") && model.note("g1").is_none());
    assert!(!model.read_due("g1"), "only when the user asks");
    model.read_again("g1");
    assert!(model.read_due("g1"));

    let store = MessageStore::open(":memory:").unwrap();
    store.conn.execute_batch("DROP TABLE group_notes").unwrap();
    assert!(run(StoreReadKind::GroupNote { thread_id: "g1".into() }, &store, "").is_err());
}

#[test]
fn the_note_and_the_words_are_read_together() {
    let mut store = MessageStore::open(":memory:").unwrap();
    store.set_group_note("g1", "họp", 5).unwrap();
    store.add_group_watch("g1", "Giá").unwrap();
    let read = |id: &str| match run(StoreReadKind::GroupNote { thread_id: id.into() }, &store, "").unwrap() {
        StoreRead::GroupNote { thread_id, note, keywords } => (thread_id, note, keywords),
        _ => panic!("wrong read"),
    };
    assert_eq!(read("g1"), ("g1".into(), "họp".into(), vec!["giá".into()]));
    assert_eq!(read("g2"), ("g2".into(), String::new(), Vec::new()));
}

#[test]
fn a_note_is_saved_after_a_pause_and_again_after_a_failure() {
    let (mut model, start) = (read("a"), Instant::now());
    model.type_note("g1", "ab".into(), start);
    assert_eq!(model.next_save(&threads(), start), Some(SEC));
    assert!(model.saves_due(&threads(), start + SEC / 2).is_empty());
    model.type_note("g1", "abc".into(), start + SEC / 2);
    assert!(model.saves_due(&threads(), start + SEC).is_empty(), "still typing");
    let now = start + SEC * 2;
    assert_eq!(texts(model.saves_due(&threads(), now)), [("g1".into(), "abc".into())]);
    assert!(model.saves_due(&threads(), now).is_empty(), "it is on its way");
    model.saved("g1", "abc", false, now);
    assert_eq!(model.note_state("g1"), "Lưu thất bại, sẽ thử lại");
    assert_eq!(model.next_save(&threads(), now), Some(SEC * 3));
    assert_eq!(texts(model.saves_due(&threads(), now + SEC * 3)).len(), 1);
    model.saved("g1", "abc", true, now + SEC * 3);
    assert!(model.note_state("g1").starts_with("Đã lưu "));
    assert_eq!(model.next_save(&threads(), now + SEC * 9), None);
}

#[test]
fn what_was_typed_during_a_save_is_saved_too() {
    let (mut model, start) = (read(""), Instant::now());
    model.type_note("g1", "a".into(), start);
    assert_eq!(model.saves_due(&threads(), start + SEC).len(), 1);
    model.type_note("g1", "ab".into(), start + SEC);
    model.saved("g1", "a", true, start + SEC);
    assert_eq!(model.note_state("g1"), "Đang nhập…");
    assert_eq!(texts(model.flush(&threads())), [("g1".into(), "ab".into())]);
}

#[test]
fn a_note_written_elsewhere_shows_unless_the_user_types() {
    let (mut model, now) = (read("a"), Instant::now());
    model.may_have_changed("g1");
    assert!(model.read_due("g1"));
    model.came("g1", Ok(("script".into(), Vec::new())));
    assert_eq!(model.note("g1"), Some("script"));
    model.may_have_changed("g1");
    assert!(model.read_due("g1"));
    model.type_note("g1", "tôi".into(), now);
    model.flush(&threads());
    model.saved("g1", "tôi", true, now);
    model.came("g1", Ok(("script".into(), Vec::new())));
    assert_eq!(model.note("g1"), Some("tôi"), "that read began before the user typed");
}

#[test]
fn nothing_of_a_deleted_conversation_is_stored_again() {
    let (mut model, now) = (read("a"), Instant::now());
    model.type_note("g1", "b".into(), now);
    let left: Vec<Thread> = threads().into_iter().skip(1).collect();
    assert!(model.saves_due(&left, now + SEC * 5).is_empty() && model.flush(&left).is_empty());
    assert_eq!(model.next_save(&left, now + SEC * 5), None, "and nothing waits for it");
    model.forget_thread("g1");
    model.saved("g1", "b", false, now);
    model.counted("g1", GroupStats::default(), now);
    model.came("g1", Ok(("a".into(), Vec::new())));
    assert!(model.note("g1").is_none() && model.stats("g1").is_none() && model.flush(&threads()).is_empty());
}

#[test]
fn a_word_is_watched_once() {
    let mut model = read("");
    assert_eq!(model.watch("g1"), Watch::Nothing);
    model.type_word("g1", " GIÁ ".into());
    assert_eq!(model.watch("g1"), Watch::Refused);
    model.type_word("g1", " Khẩn ".into());
    let Watch::Add(word) = model.watch("g1") else { panic!("new") };
    assert_eq!((word.to_lowercase().as_str(), model.word("g1")), ("khẩn", ""));
    assert_eq!(model.keywords("g1").len(), 2);
    assert_eq!(model.watched("g1", Some("khẩn"), Ok(vec!["giá".into(), "khẩn".into()])), None);
    assert_eq!(model.watched("g1", Some("khẩn"), Ok(vec!["giá".into()])), Some(WATCH_REFUSED));
    assert_eq!(model.watched("g1", Some("khẩn"), Err(())), Some(WATCH_REFUSED));
    model.unwatch("g1", "Giá");
    assert!(model.keywords("g1").is_empty());
    assert_eq!(model.watched("g1", None, Err(())), None);
}

#[test]
fn messages_are_counted_again_after_a_while() {
    let (mut model, now) = (GroupWorkspace::default(), Instant::now());
    assert!(model.count_due("g1", now) && !model.count_due("g1", now));
    model.counted("g1", GroupStats { total: 3, ..GroupStats::default() }, now);
    assert_eq!(model.stats("g1").map(|stats| stats.total), Some(3));
    assert!(!model.count_due("g1", now + SEC * 29));
    assert!(model.count_due("g1", now + SEC * 30));
    model.counted("g1", GroupStats::default(), now + SEC * 30);
    model.recount("g1");
    assert!(model.count_due("g1", now + SEC * 31));
}

#[test]
fn old_numbers_are_dropped_but_not_those_on_screen() {
    let (mut model, now) = (GroupWorkspace::default(), Instant::now());
    for at in 0..30 {
        let id = format!("g{at}");
        assert!(model.count_due(&id, now));
        model.counted(&id, GroupStats::default(), now + SEC * at);
    }
    model.compact(Some("g0"));
    let kept = (0..30).filter(|at| model.stats(&format!("g{at}")).is_some()).count();
    assert_eq!(kept, 24);
    assert!(model.stats("g0").is_some() && model.stats("g1").is_none() && model.stats("g29").is_some());
}

#[test]
fn matching_messages_come_newest_first() {
    let message = |id: usize, text: String| ChatMessage {
        id: id.to_string(),
        sender: "An".into(),
        time: "10:00".into(),
        text,
        ..ChatMessage::default()
    };
    let mut messages: Vec<_> = (0..12).map(|id| message(id, format!("báo GIÁ {id}"))).collect();
    messages.push(message(12, "ă".repeat(60)));
    let found = matches(&messages, &["giá".into(), String::new()]);
    assert_eq!((found.len(), found[0].msg_id.as_str()), (10, "11"));
    assert_eq!(found[0].text, "An · 10:00\nbáo GIÁ 11");
    let long = matches(&messages, &["ă".into()]);
    assert_eq!(long[0].text, format!("An · 10:00\n{}…", "ă".repeat(48)));
    assert!(matches(&messages, &[]).is_empty());
}

#[test]
fn numbers_read_as_before() {
    let stats = GroupStats { total: 9, last_7d: 4, daily: [0, 0, 0, 0, 0, 1, 2], ..GroupStats::default() };
    assert_eq!(totals_line(&stats), "Tổng 9 tin · 7 ngày 4 tin");
    assert_eq!(peak_line(&stats), "Giờ sôi động: —");
    assert_eq!(bar_heights(&stats), Some([2.0, 2.0, 2.0, 2.0, 2.0, 11.0, 22.0]));
    assert_eq!(bar_heights(&GroupStats::default()), None);
}

#[test]
fn letting_an_ai_read_files_is_logged() {
    let mut store = MessageStore::open(":memory:").unwrap();
    store_may_read_files(&mut store, "g1", true).unwrap();
    assert!(zalo_rust::thread_script::privacy_allowed(&store, "g1"));
    assert!(!zalo_rust::thread_script::privacy_allowed(&store, "g2"));
    assert_eq!(store.list_script_logs("g1", 9)[0].msg, "GUI set llm_read_attachments=true");
}

/// Answers with a fixed text, or fails without one.
struct Answer(Option<&'static str>);

impl LlmProvider for Answer {
    fn summarize(&self, _: &GroupContext) -> anyhow::Result<String> {
        self.0.map(str::to_owned).ok_or_else(|| anyhow::anyhow!("LLM HTTP 401"))
    }

    fn ask(&self, _: &GroupContext, _: &str) -> anyhow::Result<String> {
        unreachable!("only a summary is asked for")
    }
}

#[test]
fn a_summary_needs_messages_and_an_answer() {
    let said = GroupRecentMessage { sender: "An".into(), text: "Chốt giá nhé".into(), time: "09:00".into() };
    let group = GroupContext { recent_messages: vec![said], ..GroupContext::default() };
    assert_eq!(summarize_with(&Answer(Some(" Đã chốt giá \n")), &group), Ok("Đã chốt giá".to_owned()));
    assert!(summarize_with(&Answer(Some("  ")), &group).is_err());
    assert!(summarize_with(&Answer(None), &group).unwrap_err().contains("401"));
    let empty = GroupContext::default();
    assert_eq!(summarize_with(&Answer(Some("bịa")), &empty), Err(NOTHING_TO_SUM_UP.to_owned()));
}

#[test]
fn a_summary_is_asked_for_once_and_stays_with_its_group() {
    let mut model = GroupWorkspace::default();
    assert!(model.start_summary("g1"));
    assert!(!model.start_summary("g1"), "one is on its way");
    model.summarized("g1", Ok("Đã chốt giá".into()));
    assert!(!model.is_summarizing("g1"));
    assert_eq!(model.summary("g1"), Some(&Ok("Đã chốt giá".to_owned())));
    assert_eq!(model.summary("g2"), None);
    assert!(model.start_summary("g1"), "it can be asked for again");
    model.forget_thread("g1");
    model.summarized("g1", Ok("muộn".into()));
    assert_eq!(model.summary("g1"), None, "the conversation was deleted");
}
