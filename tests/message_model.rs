//! What incoming batches and message events change in the shared model: unread counts, notices,
//! read points, reactions, recalls, edits and deletes.

use std::collections::{HashMap, HashSet};
use std::sync::Once;
use std::time::Instant;

use zalo_rust::app_core::model::delivery::{Delivery, Merged, ParkedAlerts, Reader};
use zalo_rust::app_core::model::messages::{apply_mute_events, apply_mute_snapshot, EditedMessage};
use zalo_rust::app_core::model::thread_actions::{hide_thread, mute_thread, open_after_hiding, pin_thread};
use zalo_rust::app_core::model::threads::ThreadDataState;
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::chat::{ChatMessage, LinkMetadata, MuteControlEvent, SeenEvent, Thread, TypingEvent};
use zalo_rust::message_model::{DeliveryState, MessageKind};
use zalo_rust::reactions::ReactionEvent;
use zalo_rust::unread::{live_read_points, ReadPoint};

const UIN: &str = "1000000000001";
const LIVE: Delivery =
    Delivery { live: true, history: false, user_initiated: false, window_edge: None };
const HISTORY: Delivery =
    Delivery { live: false, history: true, user_initiated: false, window_edge: None };
const REFRESH: Delivery =
    Delivery { live: false, history: false, user_initiated: false, window_edge: None };

/// The watched words of groups are looked up next to the running program: keep that out of the
/// repository.
fn leave_repository() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_current_dir(dir.path()).unwrap();
    });
}

fn message(id: &str, text: &str, ts: i64) -> ChatMessage {
    ChatMessage { id: id.into(), sender: "An".into(), text: text.into(), ts, ..Default::default() }
}

fn thread(id: &str, name: &str, messages: Vec<ChatMessage>) -> Thread {
    Thread { id: id.into(), name: name.into(), messages, ..Default::default() }
}

/// "An" is open and "Bình" is not; both were read up to message 100.
struct Fixture {
    data: ThreadDataState,
    settings: AppSettings,
    unlocked: HashSet<String>,
    focused: bool,
    parked: bool,
    masked: bool,
    shown: (String, usize),
    /// Messages counted for the Windows tray: conversation and read point.
    tray: Vec<(String, String)>,
}

impl Fixture {
    fn new() -> Self {
        let read = |id: &str, name: &str| {
            let mut t = thread(id, name, vec![message("100", "cũ", 1_000_000)]);
            t.unread.last_seen_id = Some("100".into());
            t
        };
        Self {
            data: ThreadDataState { threads: vec![read("1", "An"), read("2", "Bình")], ..Default::default() },
            settings: AppSettings::default(),
            unlocked: HashSet::new(),
            focused: true,
            parked: false,
            masked: false,
            shown: ("1".into(), 150),
            tray: Vec::new(),
        }
    }

    fn set(&mut self, settings: serde_json::Value) {
        self.settings = serde_json::from_value(settings).unwrap();
    }

    fn merge(&mut self, how: Delivery, updates: Vec<Thread>) -> Merged {
        let reader = Reader {
            uin: UIN,
            settings: &self.settings,
            unlocked_hidden: &self.unlocked,
            reading: self.focused,
            parked: self.parked,
            masked: self.masked,
        };
        let tray = &mut self.tray;
        self.data.merge_batch(updates, how, &reader, &mut self.shown, &mut |t, seen| {
            tray.push((t.id.clone(), seen.to_owned()));
            true
        })
    }

    fn receive(&mut self, thread_id: &str, id: &str, text: &str) -> Merged {
        self.merge(LIVE, vec![thread(thread_id, "", vec![message(id, text, 2_000_000)])])
    }

    fn unread(&self, id: &str) -> usize {
        self.data.unread_counts.get(id).copied().unwrap_or(0)
    }

    fn texts(&self, index: usize) -> Vec<&str> {
        self.data.threads[index].messages.iter().map(|m| m.text.as_str()).collect()
    }
}

#[test]
fn a_message_elsewhere_counts_and_notifies_once() {
    let mut f = Fixture::new();
    let merged = f.receive("2", "101", "xin chào");
    assert!(merged.alert && merged.unread_changed);
    assert_eq!(merged.banners, [("Bình".to_string(), "xin chào".to_string())]);
    assert_eq!(merged.touched, HashSet::from(["2".to_string()]));
    assert_eq!(f.unread("2"), 1);
    let popup = f.data.incoming_popup.as_ref().unwrap();
    assert_eq!((popup.thread_id.as_str(), popup.title.as_str(), popup.text.as_str()), ("2", "Bình", "xin chào"));

    let merged = f.receive("2", "101", "xin chào");
    assert!(!merged.alert && !merged.unread_changed && merged.banners.is_empty(), "a repeated copy is not news");
    assert_eq!(f.unread("2"), 1);
}

#[test]
fn the_open_conversation_is_read_only_while_the_window_has_the_focus() {
    let mut f = Fixture::new();
    let merged = f.receive("1", "101", "một");
    assert!(!merged.alert);
    assert_eq!(f.unread("1"), 0);
    assert_eq!(merged.read_point, Some(("1".to_string(), "101".to_string())));

    f.focused = false;
    let merged = f.receive("1", "102", "hai");
    assert!(merged.alert);
    assert_eq!(f.unread("1"), 1);
    assert_eq!(f.data.threads[0].unread.last_seen_id.as_deref(), Some("101"));
}

#[test]
fn a_muted_conversation_counts_without_a_notice() {
    let mut f = Fixture::new();
    f.set(serde_json::json!({ "muted_threads": { "2": -1 } }));
    let merged = f.receive("2", "101", "xin chào");
    assert!(!merged.alert && merged.unread_changed && merged.banners.is_empty());
    assert_eq!(f.unread("2"), 1);
    assert!(f.data.threads[1].presentation.muted && f.data.threads[1].unread.muted);
}

#[test]
fn an_older_page_neither_notifies_nor_runs_scripts() {
    let mut f = Fixture::new();
    let page = thread("2", "", vec![message("50", "rất cũ", 500_000), message("101", "mới", 2_000_000)]);
    let merged = f.merge(HISTORY, vec![page]);
    assert!(!merged.alert && merged.banners.is_empty() && merged.script_messages.is_empty());
    assert_eq!(f.unread("2"), 1, "only the message after the read point");
    assert_eq!(f.texts(1), ["rất cũ", "cũ", "mới"]);
}

#[test]
fn a_turned_off_timer_does_not_come_back_with_an_older_page() {
    let mut f = Fixture::new();
    f.data.set_vanish("2", 0, 0);
    let timed = || {
        let mut t = thread("2", "", vec![message("50", "cũ", 500_000)]);
        t.vanish = Some(zalo_rust::chat::VanishSetting { duration_sec: 60, started_at_sec: 1 });
        vec![t]
    };
    f.merge(HISTORY, timed());
    assert!(f.data.threads[1].vanish.is_none());
    f.data.set_vanish("2", 60, 1);
    assert_eq!(f.data.threads[1].vanish.as_ref().map(|v| v.duration_sec), Some(60));
}

#[test]
fn the_first_messages_of_a_new_conversation_are_not_news() {
    let mut f = Fixture::new();
    let merged = f.merge(LIVE, vec![thread("3", "Chi", vec![message("7", "chào", 2_000_000)])]);
    assert!(!merged.alert);
    assert_eq!((f.unread("3"), f.data.threads.len()), (0, 3));
    assert!(f.receive("3", "8", "tiếp").alert);
    assert_eq!(f.unread("3"), 1);

    let mut known = thread("4", "Dũng", vec![message("10", "đã đọc", 1), message("11", "chưa đọc", 2)]);
    known.unread.last_seen_id = Some("10".into());
    let merged = f.merge(REFRESH, vec![known]);
    assert_eq!(merged.banners, [("Dũng".to_string(), "chưa đọc".to_string())]);
    assert_eq!(f.unread("4"), 1);
}

#[test]
fn own_and_system_messages_never_count() {
    let mut f = Fixture::new();
    let own = ChatMessage { is_outgoing: true, ..message("101", "của tôi", 2_000_000) };
    let system = ChatMessage { kind: MessageKind::System, ..message("102", "An đã vào nhóm", 2_000_001) };
    let merged = f.merge(LIVE, vec![thread("2", "", vec![own, system])]);
    assert!(!merged.alert && merged.script_messages.is_empty());
    assert_eq!(f.unread("2"), 0);
}

#[test]
fn notices_follow_the_settings_and_hide_private_text() {
    let mut f = Fixture::new();
    f.set(serde_json::json!({ "tray_bubble_mode": "simple" }));
    let merged = f.receive("2", "101", "bí mật");
    assert_eq!(merged.banners, [("1807zalo".to_string(), "Có 1 tin nhắn mới".to_string())]);

    f.set(serde_json::json!({ "tray_bubble_mode": "off" }));
    let merged = f.receive("2", "102", "bí mật");
    assert!(merged.alert && merged.banners.is_empty() && f.data.incoming_popup.is_none());

    f.set(serde_json::json!({}));
    f.masked = true;
    f.data.threads[1].avatar = Some("https://example.com/a.jpg".into());
    let merged = f.receive("2", "103", "bí mật");
    let popup = f.data.incoming_popup.as_ref().unwrap();
    let shown = format!("{:?} {} {}", merged.banners, popup.title, popup.text);
    assert!(!shown.contains("bí mật") && !shown.contains("Bình"), "{shown}");
    assert!(popup.private && popup.avatar_url.is_none() && merged.avatars.is_empty());
}

#[test]
fn a_locked_hidden_conversation_is_announced_without_its_name() {
    let (salt, hash) = zalo_rust::app_lock::create_hidden_pin_digest("2580").unwrap();
    let mut f = Fixture::new();
    f.set(serde_json::json!({
        "hidden_threads": ["2"],
        "hidden_chat_pin_enabled": true,
        "hidden_chat_pin_salt": salt,
        "hidden_chat_pin_hash": hash,
    }));
    let merged = f.receive("2", "101", "bí mật");
    assert!(!format!("{:?}", merged.banners).contains("Bình"));
    f.unlocked.insert("2".into());
    assert_eq!(f.receive("2", "102", "mở").banners[0].0, "Bình");
}

#[test]
fn a_group_notice_names_the_sender_and_shortens_long_text() {
    leave_repository();
    let mut f = Fixture::new();
    f.data.threads[1].is_group = true;
    let mut update = thread("2", "", vec![message("101", &"a".repeat(200), 2_000_000)]);
    update.is_group = true;
    let merged = f.merge(LIVE, vec![update]);
    assert_eq!(merged.banners[0].0, "An · Bình");
    assert_eq!(merged.banners[0].1.chars().count(), 97);
    assert_eq!(f.data.incoming_popup.as_ref().unwrap().sender, "An");
    assert_eq!(merged.script_messages.len(), 1);
}

#[test]
fn a_window_in_the_tray_reads_nothing_and_counts_for_the_tray() {
    let mut f = Fixture::new();
    (f.parked, f.focused) = (true, false);
    let merged = f.receive("1", "101", "một");
    assert!(merged.alert && merged.unread_changed);
    assert!(merged.banners.is_empty() && f.data.incoming_popup.is_none(), "the tray icon tells about it");
    assert_eq!(f.unread("1"), 1);
    assert_eq!(f.tray, [("1".to_string(), "100".to_string())]);

    let merged = f.receive("3", "1", "người mới");
    assert!(merged.alert && f.unread("3") == 1, "a new conversation counts while away");
    f.set(serde_json::json!({ "muted_threads": { "2": -1 } }));
    let merged = f.receive("2", "102", "tắt tiếng");
    assert!(!merged.alert && merged.unread_changed);
    assert_eq!(f.tray.len(), 2, "a muted conversation is not counted for the tray");
}

#[test]
fn a_group_under_the_other_form_of_its_id_joins_the_listed_one() {
    let mut f = Fixture::new();
    (f.data.threads[1].id, f.data.threads[1].is_group) = ("g555".into(), true);
    let mut copy = thread("555", "Nhóm", vec![message("101", "mới", 2_000_000)]);
    copy.is_group = true;
    let merged = f.merge(REFRESH, vec![copy]);
    assert_eq!((f.data.threads.len(), f.texts(1)), (2, vec!["cũ", "mới"]));
    assert!(merged.touched.contains(&f.data.threads[1].id) && merged.banners.is_empty());
}

#[test]
fn a_page_outside_the_window_is_cut_and_reaction_counts_survive_a_merge() {
    let mut f = Fixture::new();
    let page = vec![message("40", "ngoài", 100), message("50", "trong", 900_000)];
    f.merge(Delivery { window_edge: Some(900_000), ..HISTORY }, vec![thread("2", "", page)]);
    assert_eq!(f.texts(1), ["trong", "cũ"]);

    f.data.take_reactions(&[reaction("300", "9", "1")], UIN, &f.settings, true);
    let merged = f.merge(HISTORY, vec![thread("1", "", vec![message("300", "có tim", 3_000)])]);
    assert!(merged.touched.contains("1"));
    let m = f.data.threads[0].messages.iter().find(|m| m.id == "300").unwrap();
    assert_eq!(m.reaction_summaries.iter().map(|r| r.count).sum::<u64>(), 1, "it came before its message");
}

#[test]
fn the_open_conversation_stays_open_when_the_list_changes() {
    let mut f = Fixture::new();
    f.data.selected_thread_index = 1;
    f.merge(REFRESH, vec![thread("3", "Bình", vec![message("9", "x", 9)]), thread("4", "Chi", vec![])]);
    assert_eq!(f.data.selected().unwrap().id, "2", "another contact with the same name is not taken for it");
}

#[test]
fn an_older_page_the_user_asked_for_is_drawn_too() {
    let mut f = Fixture::new();
    let page = || vec![thread("1", "", (1..=10).map(|n| message(&n.to_string(), "cũ", n)).collect())];
    f.merge(Delivery { user_initiated: true, ..HISTORY }, page());
    assert_eq!(f.shown, ("1".to_string(), 160));
}

fn reaction(message_id: &str, sender: &str, event_id: &str) -> ReactionEvent {
    ReactionEvent {
        message_id: message_id.into(),
        sender_id: sender.into(),
        event_id: event_id.into(),
        r_type: 5,
        emoji: "❤️".into(),
        ts: 3_000_000,
        ..Default::default()
    }
}

#[test]
fn a_reaction_to_an_own_message_counts_once_and_notifies() {
    let mut f = Fixture::new();
    f.data.threads[1].messages.push(ChatMessage { is_outgoing: true, ..message("101", "của tôi", 2_000_000) });
    let events = [reaction("101", "9", "7001"), reaction("100", "9", "7002"), reaction("999", "9", "7003")];
    let got = f.data.take_reactions(&events, UIN, &f.settings, true);
    assert_eq!(got.changed, HashSet::from(["1".to_string(), "2".to_string()]), "both messages 100 and 101");
    assert_eq!(got.notices.len(), 1, "only the own message");
    assert_eq!((got.notices[0].thread_id.as_str(), got.notices[0].title.as_str()), ("2", "Bình"));
    assert!(got.notices[0].body.contains("của tôi"));
    assert_eq!(f.data.reaction_unread_counts, HashMap::from([("2".to_string(), 1)]));
    assert_eq!(got.fresh, [("100".to_string(), "❤️".to_string())], "only the open conversation shows it live");
    let mark = got.mark.unwrap();
    assert_eq!(
        (mark.mark, mark.pending.into_iter().collect::<Vec<_>>()),
        (7003, vec![7003]),
        "7003 has no message yet"
    );

    let again = f.data.take_reactions(&events, UIN, &f.settings, true);
    assert!(again.changed.is_empty() && again.notices.is_empty() && again.fresh.is_empty() && again.mark.is_none());
    assert_eq!(f.data.reaction_unread_counts["2"], 1);
}

#[test]
fn reactions_of_the_user_and_in_the_read_or_muted_conversation_do_not_count() {
    let mut f = Fixture::new();
    f.data.threads[0].messages.push(ChatMessage { is_outgoing: true, ..message("101", "một", 2_000_000) });
    f.data.threads[1].messages.push(ChatMessage { is_outgoing: true, ..message("102", "hai", 2_000_000) });
    f.set(serde_json::json!({ "muted_threads": { "2": -1 } }));
    let own = f.data.take_reactions(&[reaction("102", UIN, "1")], UIN, &f.settings, true);
    let muted = f.data.take_reactions(&[reaction("102", "9", "2")], UIN, &f.settings, true);
    assert!(own.notices.is_empty() && muted.notices.is_empty());
    let open = f.data.take_reactions(&[reaction("101", "9", "3")], UIN, &f.settings, true);
    assert_eq!(open.notices.len(), 1, "a notice still shows");
    assert!(f.data.reaction_unread_counts.is_empty());
    f.data.take_reactions(&[reaction("101", "9", "4")], UIN, &f.settings, false);
    assert_eq!(f.data.reaction_unread_counts, HashMap::from([("1".to_string(), 1)]));
}

#[test]
fn taking_back_a_reaction_leaves_those_of_others() {
    let mut f = Fixture::new();
    f.data.take_reactions(&[reaction("100", "9", "1"), reaction("100", UIN, "2")], UIN, &f.settings, true);
    let count = |f: &Fixture| f.data.threads[0].messages[0].reaction_summaries.iter().map(|r| r.count).sum::<u64>();
    assert_eq!(count(&f), 2);
    assert!(f.data.clear_reaction(UIN, "1", "100", 0));
    assert_eq!(count(&f), 1);
    assert!(!f.data.clear_reaction(UIN, "không có", "100", 0));
}

#[test]
fn recalls_edits_and_deletes_change_the_message_and_the_preview() {
    let mut f = Fixture::new();
    f.receive("2", "101", "mới");
    assert_eq!(f.data.recall_message("2", "101", 0), Some(false));
    assert_eq!(f.data.threads[1].preview, "[Đã thu hồi] mới", "the text stays readable");
    assert_eq!(f.data.recall_message("không có", "101", 0), None);

    let keys = f.data.deleted_keys("2", "101");
    assert!(keys.len() == 2 && f.data.deleted_keys("2", "").is_empty());
    assert!(f.data.delete_message("2", "101", 0));
    assert_eq!((f.texts(1), f.data.threads[1].preview.as_str()), (vec!["cũ"], "cũ"));

    let edited = EditedMessage { id: "105".into(), ts: 4_000_000, text: "đã sửa".into(), mentions: &[] };
    assert!(f.data.edit_message("2", "100", edited));
    let m = &f.data.threads[1].messages[0];
    assert_eq!((m.id.as_str(), m.ts, m.text.as_str(), m.edited), ("105", 4_000_000, "đã sửa", true));
    assert_eq!(f.data.threads[1].preview, "đã sửa");
}

#[test]
fn an_expired_message_is_emptied_once() {
    let mut f = Fixture::new();
    assert!(f.data.expire_messages("1", &["100".into()]));
    assert_ne!(f.texts(0), ["cũ"]);
    assert!(!f.data.expire_messages("1", &["100".into()]));
    assert!(!f.data.expire_messages("1", &["khác".into()]));
}

#[test]
fn a_receipt_marks_sent_messages_up_to_its_time() {
    let mut f = Fixture::new();
    let sent = |id: &str, ts| ChatMessage { is_outgoing: true, ..message(id, "x", ts) };
    f.data.threads[0].messages.extend([sent("101", 2_000_000), sent("102", 9_000_000)]);
    f.data.take_seen(&[SeenEvent { thread_id: "1".into(), uid: "1".into(), seen_ts: 2_000 }]);
    let read: Vec<bool> = f.data.threads[0].messages.iter().map(|m| m.delivery == DeliveryState::Read).collect();
    assert_eq!(read, [false, true, false]);
}

fn point(thread_id: &str, is_group: bool, message_id: &str) -> ReadPoint {
    ReadPoint { thread_id: thread_id.into(), is_group, message_id: message_id.into() }
}

#[test]
fn a_conversation_read_on_another_device_is_read_here() {
    let mut f = Fixture::new();
    let came = vec![message("101", "một", 2_000_000), message("102", "hai", 3_000_000)];
    f.merge(LIVE, vec![thread("2", "Bình", came)]);
    assert_eq!(f.data.unread_counts.get("2"), Some(&2));

    let moved = f.data.read_elsewhere(&[point("2", false, "101")]);
    assert_eq!(moved, [("2".to_owned(), "101".to_owned(), false)]);
    assert_eq!(f.data.unread_counts.get("2"), Some(&1), "what came later is still unread");
    let moved = f.data.read_elsewhere(&[point("2", false, "102")]);
    assert_eq!(moved, [("2".to_owned(), "102".to_owned(), true)]);
    assert_eq!(f.data.unread_counts.get("2"), None);

    let old = [point("2", false, "101"), point("2", false, "102"), point("9", false, "200")];
    assert!(f.data.read_elsewhere(&old).is_empty(), "read points never move back");
    f.merge(LIVE, vec![thread("2", "Bình", vec![message("103", "ba", 4_000_000)])]);
    assert_eq!(f.data.unread_counts.get("2"), Some(&1), "the next message counts again");
}

#[test]
fn read_points_come_in_batches_and_group_receipts() {
    let batch = serde_json::json!({ "data": {
        "msgs": [],
        "clearUnreads": [
            { "idTo": "2", "lastMsgId": "102", "isGroup": 0 },
            { "idTo": 77, "lastMsgId": 205, "isGroup": 1 },
            { "idTo": "3", "lastMsgId": "0" },
            { "idTo": "4", "lastMsgId": "9", "type": 2, "sct": 1 },
        ],
    } });
    assert_eq!(live_read_points(&batch, UIN), [point("2", false, "102"), point("g77", true, "205")]);
    let receipts = serde_json::json!({ "groupSeens": [
        { "groupId": "77", "msgId": "206", "seenUids": ["5", UIN] },
        { "groupId": "78", "msgId": "300", "seenUids": ["5"] },
    ] });
    assert_eq!(live_read_points(&receipts, UIN), [point("g77", true, "206")], "others reading it say nothing");
    assert!(live_read_points(&receipts, "").is_empty());
    assert!(live_read_points(&serde_json::json!({ "seens": [{ "idTo": "2", "msgId": "102" }] }), UIN).is_empty());
}

#[test]
fn a_message_ends_the_typing_notice() {
    let mut f = Fixture::new();
    let now = Instant::now();
    f.data.take_typing(vec![TypingEvent { thread_id: "2".into(), uid: "2".into(), is_typing: true }], UIN, now);
    assert!(f.data.typing.peer("2", now).is_some());
    let from_peer = message("101", "gửi rồi", 2_000_000);
    f.data.end_typing(&[thread("2", "", vec![from_peer])]);
    assert!(f.data.typing.peer("2", now).is_none());
}

#[test]
fn stored_messages_are_asked_for_once_and_stale_answers_dropped() {
    let mut f = Fixture::new();
    let request = f.data.local_history_wanted(UIN, 3).unwrap();
    f.data.local_history_asked(request.clone());
    assert!(f.data.local_history_wanted(UIN, 3).is_none());
    let page = || Some(thread("1", "", vec![message("90", "đã lưu", 900_000)]));
    assert!(!f.data.take_local_history(&request, page(), UIN, 4), "another turn of the account");
    f.data.selected_thread_index = 1;
    assert!(!f.data.take_local_history(&request, page(), UIN, 3), "another conversation is open");
    f.data.selected_thread_index = 0;
    assert!(f.data.take_local_history(&request, page(), UIN, 3));
    assert_eq!(f.texts(0), ["đã lưu", "cũ"]);
    assert!(f.data.take_local_history(&request, None, UIN, 3) && f.data.local_history_failed);
    f.data.local_history_request = None;
    let next = f.data.local_history_wanted(UIN, 3).unwrap();
    f.data.local_history_asked(next);
    assert!(!f.data.local_history_failed && !f.data.take_local_history(&request, page(), UIN, 3));
}

#[test]
fn older_stored_messages_are_asked_for_beyond_what_was_read() {
    let mut f = Fixture::new();
    let ask = |f: &mut Fixture, step| {
        let request = f.data.older_local_history(UIN, 3, step).unwrap();
        f.data.local_history_asked(request.clone());
        request
    };
    let first = ask(&mut f, 150);
    assert_eq!(first.limit(), 151);
    assert_eq!(ask(&mut f, 150).limit(), 301, "messages that were merged do not make it stop");
    assert!(!f.data.take_local_history(&first, None, UIN, 3), "a later request replaced it");
    f.data.selected_thread_index = 1;
    let other = ask(&mut f, 150);
    assert_eq!(other.limit(), 150 + f.data.threads[1].messages.len());
}

#[test]
fn mutes_of_the_server_and_of_other_devices_replace_the_local_ones() {
    let mut f = Fixture::new();
    f.set(serde_json::json!({ "muted_threads": { "1": -1 } }));
    apply_mute_snapshot(&mut f.settings, &mut f.data.threads, HashMap::from([("2".to_string(), -1)]));
    let muted = |f: &Fixture| f.data.threads.iter().map(|t| t.unread.muted && t.presentation.muted).collect::<Vec<_>>();
    assert_eq!(muted(&f), [false, true]);
    let event = MuteControlEvent {
        thread_id: "2".into(),
        is_group: false,
        muted: false,
        muted_until: None,
        settings_until: None,
    };
    assert!(apply_mute_events(&mut f.settings, &mut f.data.threads, vec![event]));
    assert_eq!(muted(&f), [false, false]);
    assert_eq!(serde_json::to_value(&f.settings).unwrap()["muted_threads"], serde_json::json!({}));
    assert!(!apply_mute_events(&mut f.settings, &mut f.data.threads, Vec::new()));
}

#[test]
fn a_reaction_in_a_locked_hidden_conversation_is_marked_as_private() {
    let (salt, hash) = zalo_rust::app_lock::create_hidden_pin_digest("2580").unwrap();
    let mut f = Fixture::new();
    for index in [0, 1] {
        let id = format!("10{}", index + 1);
        f.data.threads[index].messages.push(ChatMessage { is_outgoing: true, ..message(&id, "của tôi", 2_000_000) });
    }
    f.set(serde_json::json!({
        "hidden_threads": ["2"], "hidden_chat_pin_enabled": true,
        "hidden_chat_pin_salt": salt, "hidden_chat_pin_hash": hash,
    }));
    let events = [reaction("101", "9", "1"), reaction("102", "9", "2")];
    let notices = f.data.take_reactions(&events, UIN, &f.settings, false).notices;
    assert_eq!(
        notices.iter().map(|n| (n.thread_id.as_str(), n.hidden)).collect::<Vec<_>>(),
        [("1", false), ("2", true)]
    );
}

#[test]
fn a_message_is_announced_once_while_the_window_is_in_the_tray() {
    const NOW: i64 = 1_800_000_000;
    let mut parked = ParkedAlerts::since(NOW);
    let (old, new) = (message("100", "cũ", NOW * 1000 - 1), message("101", "mới", NOW * 1000));
    assert!(!parked.record(UIN, "1", std::slice::from_ref(&old), ""));
    assert!(parked.record(UIN, "1", &[old.clone(), new.clone()], "100"));
    assert!(!parked.record(UIN, "1", &[old, new.clone()], "100"), "a replay");
    assert!(!ParkedAlerts::since(NOW).record(UIN, "1", &[new], "101"), "already read");
}

#[test]
fn the_page_of_a_link_fills_only_what_its_cards_lack() {
    const URL: &str = "https://example.com/bai";
    let mut data = ThreadDataState::default();
    let known = ChatMessage {
        link_url: Some(URL.into()),
        link_title: Some("Đã có".into()),
        link_thumb: Some("https://a.zpcloud.zdn.vn/cu.jpg".into()),
        ..message("2", "xem này", 2_000_000)
    };
    data.threads = vec![
        thread("1", "An", vec![message("1", URL, 1_000_000), known]),
        thread("2", "Bình", vec![message("3", "không có gì", 1_000_000)]),
    ];
    let page = LinkMetadata {
        url: URL.into(),
        title: "Bài mới".into(),
        thumb: "https://example.com/moi.jpg".into(),
        ..Default::default()
    };
    assert!(data.take_link_preview(&page, |_| true).contains("1"));
    let [first, second] = &data.threads[0].messages[..] else { panic!() };
    assert_eq!((first.link_url.as_deref(), first.link_title.as_deref()), (Some(URL), Some("Bài mới")));
    assert_eq!(second.link_title.as_deref(), Some("Đã có"));
    assert_eq!(second.link_thumb.as_deref(), Some("https://a.zpcloud.zdn.vn/cu.jpg"), "it still loads");
    assert_eq!(data.take_link_preview(&page, |_| false), HashSet::from(["1".to_owned()]));
    assert_eq!(data.threads[0].messages[1].link_thumb.as_deref(), Some("https://example.com/moi.jpg"));
    assert!(data.take_link_preview(&page, |_| false).is_empty(), "nothing left to fill");
}

#[test]
fn the_menu_pins_mutes_and_hides_a_conversation() {
    let mut f = Fixture::new();
    let (settings, threads) = (&mut f.settings, &mut f.data.threads);
    pin_thread(settings, threads, "1", true);
    pin_thread(settings, threads, "1", true);
    assert_eq!(settings.pinned_threads, ["1"]);
    assert!(threads[0].presentation.pinned);
    pin_thread(settings, threads, "1", false);
    assert!(settings.pinned_threads.is_empty() && !threads[0].presentation.pinned);

    let of = ("1", threads[0].is_group);
    assert_eq!(mute_thread(settings, threads, of, Some(3600), 1000), 3600);
    assert_eq!((threads[0].unread.muted, threads[0].unread.muted_until), (true, Some(4600)));
    assert_eq!(mute_thread(settings, threads, of, Some(-1), 1000), -1);
    assert_eq!((threads[0].unread.muted, threads[0].unread.muted_until), (true, None));
    mute_thread(settings, threads, of, None, 1000);
    assert!(!threads[0].unread.muted && !threads[0].presentation.muted);

    let mut unlocked = HashSet::from(["1".to_owned()]);
    hide_thread(settings, threads, &mut unlocked, "1", true);
    assert!(settings.hidden_threads.contains("1") && threads[0].presentation.hidden && unlocked.is_empty());
    assert_eq!(open_after_hiding(settings, threads, "1"), Some(1));
    hide_thread(settings, threads, &mut unlocked, "1", false);
    assert!(settings.hidden_threads.is_empty() && !threads[0].presentation.hidden);
}

#[test]
fn a_group_notice_names_the_sender_as_the_user_knows_them() {
    leave_repository();
    let mut f = Fixture::new();
    f.data.threads[1].is_group = true;
    let mut friend = thread("777", "Chị An kho", Vec::new());
    friend.presentation.contact_name = true;
    f.data.threads.push(friend);
    let said = ChatMessage { stored_sender_id: Some("777".into()), ..message("101", "xin chào", 2_000_000) };
    let mut update = thread("2", "", vec![said]);
    update.is_group = true;
    let merged = f.merge(LIVE, vec![update]);
    assert_eq!(merged.banners[0].0, "Chị An kho · Bình");
    assert_eq!(f.data.incoming_popup.as_ref().unwrap().sender, "Chị An kho");
}

#[test]
fn deleting_the_only_message_leaves_no_trace_in_the_list() {
    let mut f = Fixture::new();
    f.data.threads[1].refresh_sidebar_presentation();
    assert!(f.data.delete_message("2", "không có", 0));
    assert_eq!(f.data.threads[1].presentation.last_message_ts, 1_000_000, "nothing was deleted");
    assert!(f.data.delete_message("2", "100", 0));
    let left = &f.data.threads[1];
    assert!(left.messages.is_empty() && left.preview.is_empty() && left.time.is_empty());
    assert_eq!(left.presentation.last_message_ts, 0);
}

#[test]
fn a_recall_of_a_message_that_is_not_loaded_moves_nothing() {
    let mut f = Fixture::new();
    f.data.threads[1].refresh_sidebar_presentation();
    let recall = |id: &str| vec![thread("2", "", vec![message(id, "[Tin nhắn đã thu hồi]", 9_000_000)])];
    f.data.threads[1].preview = "cũ".into();
    let merged = f.merge(LIVE, recall("50"));
    assert_eq!((f.texts(1), f.data.threads[1].preview.as_str()), (vec!["cũ"], "cũ"));
    assert!(!merged.alert && f.unread("2") == 0 && merged.touched.is_empty());
    let late: Vec<_> = merged.late_recalls.iter().map(|it| (it.thread_id.as_str(), it.recall.id.as_str())).collect();
    assert_eq!(late, [("2", "50")]);

    let merged = f.merge(LIVE, recall("100"));
    assert!(merged.late_recalls.is_empty());
    assert_eq!((f.texts(1), f.data.threads[1].messages[0].ts), (vec!["[Đã thu hồi] cũ"], 1_000_000));

    // The list was read without messages, and the newest one is recalled.
    f.data.threads[1].messages.clear();
    f.data.threads[1].preview = "cũ".into();
    let merged = f.merge(LIVE, recall("100"));
    assert!(f.data.threads[1].messages.is_empty() && merged.touched.contains("2"));
    assert_eq!(f.data.threads[1].preview, "[Đã thu hồi] cũ");
}
