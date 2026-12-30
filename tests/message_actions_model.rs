//! What the menu of a message does: sharing, pinning, starring and who reacted.

use std::collections::{BTreeMap, HashMap};

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::app_core::model::message_actions::{shared_with, Me, Share, ShareKind, ShareTab};
use zalo_rust::app_core::model::threads::ThreadDataState;
use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::chat::{ChatMessage, SidebarMember, Thread};
use zalo_rust::labels::Label;
use zalo_rust::message_model::MessageKind;
use zalo_rust::pin_pending::{PinState, PinTracker};
use zalo_rust::reactions::ReactionSummary;

const ME: Me = Me { uin: "7", name: "Tôi", avatar: None };

fn message(id: &str, text: &str, ts: i64) -> ChatMessage {
    ChatMessage { id: id.into(), text: text.into(), ts, ..Default::default() }
}

fn thread(id: &str, name: &str, is_group: bool, ts: i64) -> Thread {
    let messages = if ts > 0 { vec![message("m", "chào", ts)] } else { Vec::new() };
    Thread { id: id.into(), name: name.into(), is_group, messages, ..Default::default() }
}

fn stamp() -> AccountStamp {
    AccountStamp::new("7".to_owned(), 1)
}

fn listed(share: &Share, threads: &[Thread], labels: &HashMap<String, Vec<i64>>) -> Vec<String> {
    let catalog = [Label { id: 5, name: "Việc".into(), color: [1, 2, 3], position: 0 }];
    let targets = share.targets(threads, (&catalog, labels), |t| t.id == "locked");
    targets.into_iter().map(|target| target.id).collect()
}

#[test]
fn the_last_talked_to_come_first_and_locked_ones_not_at_all() {
    let threads = [
        thread("old", "Bình", false, 1_700_000_000_000),
        thread("new", "An", false, 1_700_000_900_000),
        thread("team", "Nhóm dự án", true, 1_700_000_500_000),
        thread("locked", "Bí mật", false, 1_700_000_990_000),
        thread("quiet", "Chưa nhắn", false, 0),
        thread("900", "Cloud của tôi", false, 0),
    ];
    let labels = HashMap::from([("old".to_owned(), vec![5])]);
    let mut share = Share::new(message("1", "xin chào", 1));
    assert_eq!(listed(&share, &threads, &labels), ["900", "new", "team", "old", "quiet"]);
    share.tab = ShareTab::Groups;
    assert_eq!(listed(&share, &threads, &labels), ["team"]);
    share.tab = ShareTab::Friends;
    assert_eq!(listed(&share, &threads, &labels), ["new", "old", "quiet"]);
    share.labels = vec![5];
    assert_eq!(listed(&share, &threads, &labels), ["old"]);
    share.labels.clear();
    share.filter = " binh ".to_owned();
    assert_eq!(listed(&share, &threads, &labels), ["old"], "without accents");
}

#[test]
fn a_shared_message_goes_to_each_and_the_note_after_it() {
    let threads = [thread("a", "An", false, 1), thread("g", "Nhóm", true, 1)];
    let mut share = Share::new(message("1", "xin chào", 1));
    assert!(share.send(&threads, &stamp()).is_none(), "nobody was picked");
    share.toggle("gone");
    assert!(share.send(&threads, &stamp()).is_none(), "the only one picked is gone");
    share.toggle("gone");
    share.toggle("a");
    let (commands, told) = share.send(&threads, &stamp()).unwrap();
    assert_eq!((commands.len(), told.as_str()), (1, "Đang chuyển tiếp tới An…"));
    share.toggle("g");
    share.note = "  xem nhé ".to_owned();
    assert_eq!(share.button(), "Chia sẻ (2)");
    let (commands, told) = share.send(&threads, &stamp()).unwrap();
    assert_eq!(told, "Đang chuyển tiếp tới 2 hội thoại…");
    let commands: Vec<_> = commands
        .iter()
        .map(|command| match command {
            WorkerCmd::Forward { target_id, target_is_group, .. } => format!("{target_id} {target_is_group}"),
            WorkerCmd::SendMessage { to_id, text, is_group, .. } => format!("{to_id} {is_group} {text}"),
            _ => "?".to_owned(),
        })
        .collect();
    assert_eq!(commands, ["a false", "a false xem nhé", "g true", "g true xem nhé"]);
    assert_eq!(shared_with("An", Some("mất mạng")), ("Chuyển tiếp tới An thất bại: mất mạng".to_owned(), false));
}

#[test]
fn the_preview_says_what_is_shared() {
    let preview = |msg: ChatMessage| {
        let preview = Share::new(msg).preview();
        (preview.kind, preview.title, preview.detail)
    };
    let photo = ChatMessage { kind: MessageKind::Photo, ..message("1", "[Hình ảnh] biển", 1) };
    assert_eq!(preview(photo), (ShareKind::Photo, "Chia sẻ hình ảnh".into(), Some("biển".into())));
    assert_eq!(
        preview(message("1", "[Tập tin] a.pdf", 1)),
        (ShareKind::File, "Chia sẻ tập tin".into(), Some("a.pdf".into()))
    );
    let sticker = ChatMessage { sticker_id: Some(3), ..message("1", "[Sticker]", 1) };
    assert_eq!(preview(sticker), (ShareKind::Sticker, "Chia sẻ nhãn dán".into(), None));
    assert_eq!(preview(message("1", " chào ", 1)), (ShareKind::Text, "chào".into(), None));
}

#[test]
fn a_pin_is_shown_at_once_and_only_one_call_runs() {
    let threads = vec![thread("g", "Nhóm", true, 5)];
    let mut data = ThreadDataState { threads, ..Default::default() };
    let mut pins = PinTracker::default();
    let first = data.toggle_pin(&mut pins, ("g", "m", 5), &stamp()).unwrap();
    assert!(first.pinned && data.threads[0].messages[0].is_pinned);
    let Some(WorkerCmd::PinMessage { pin: true, seq, .. }) = first.command else { panic!("nothing was sent") };
    let second = data.toggle_pin(&mut pins, ("g", "m", 5), &stamp()).unwrap();
    assert!(!second.pinned && second.command.is_none(), "it waits for the answer");
    // The answer brings the topic, which unpinning needs.
    let settle = pins.settle("g", "m", seq, Ok(PinState { pinned: true, topic_id: "T".into() }));
    let next = data.settle_pin(&mut pins, ("g", "m"), settle, &stamp());
    let Some(WorkerCmd::PinMessage { pin: false, topic_id, seq, .. }) = next.command else { panic!("no second call") };
    assert_eq!((topic_id.as_str(), next.changed), ("T", false));
    let settle = pins.settle("g", "m", seq, Err(()));
    assert!(data.settle_pin(&mut pins, ("g", "m"), settle, &stamp()).changed);
    let shown = &data.threads[0].messages[0];
    assert_eq!((shown.is_pinned, shown.board_topic_id.as_str()), (true, "T"), "refused: as the server has it");
}

#[test]
fn a_star_is_set_and_taken_back() {
    let mut data = ThreadDataState { threads: vec![thread("a", "An", false, 5)], ..Default::default() };
    assert_eq!(data.toggle_star("a", "m", 5), Some(true));
    assert_eq!(data.toggle_star("a", "m", 5), Some(false));
    assert_eq!(data.toggle_star("a", "gone", 5), None);
}

#[test]
fn only_known_people_are_named_and_the_rest_is_counted() {
    let summary = |kind: i32, count: u64, who: &[&str]| ReactionSummary {
        emoji: "👍".into(),
        count,
        reactor_ids: who.iter().map(|id| (*id).to_owned()).collect(),
        r_type: Some(kind),
        reactor_counts: BTreeMap::from([("8".to_owned(), 2)]),
        ..Default::default()
    };
    let mut group = thread("g", "Nhóm", true, 5);
    group.messages[0].reaction_summaries = vec![summary(3, 1, &["7"]), summary(5, 5, &["8", "9", "10"])];
    group.presentation.members = vec![SidebarMember { id: "8".into(), name: "Hoa".into(), ..Default::default() }];
    let threads = vec![group, thread("9", "Bình", false, 1)];
    let data = ThreadDataState { threads, ..Default::default() };
    let all = data.reactors("g", "m", None, ME).unwrap();
    assert_eq!((all.total, all.tabs.len(), all.tabs[0].count), (6, 2, 5));
    let rows: Vec<_> = all.rows.iter().map(|row| (row.name(), row.emoji[0].1)).collect();
    assert_eq!(rows, [("Hoa", 2), ("Bình", 1), ("Người dùng Zalo", 1), ("Tôi", 1), ("Chưa rõ người thả", 1)]);
    let one = data.reactors("g", "m", Some(3), ME).unwrap();
    assert_eq!((one.total, one.rows.len(), one.tab), (6, 1, Some(3)));
    assert_eq!(data.reactors("g", "m", Some(99), ME).unwrap().tab, None, "a kind nobody chose any more");
    assert!(data.reactors("g", "gone", None, ME).is_none());

    let group = &data.threads[0];
    let faces = |most| {
        let faces = data.reactor_faces(group, &group.messages[0], most, ME);
        (
            faces
                .people
                .into_iter()
                .map(|(name, _)| name)
                .collect::<Vec<_>>()
                .join(", "),
            faces.others,
        )
    };
    assert_eq!(
        faces(3),
        ("Hoa, Bình, Tôi".into(), 2),
        "strangers have no picture"
    );
    assert_eq!(faces(1), ("Hoa".into(), 4));
}
