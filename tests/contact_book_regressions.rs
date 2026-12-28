//! The stored address book: lookup queue limits, answers, groups, names and search.

use std::collections::BTreeMap;

use rusqlite::Connection;
use serde_json::json;
use zalo_rust::contact_book::{self as book, BookEntry, BookGroup, LookupState, Outcome, QueueState, Turn};
use zalo_rust::store::MessageStore;
use zalo_rust::vn_search::NameQuery;

const NOW: i64 = 1_800_000_000;
const DAY: i64 = 700_000;

fn names(list: &[(&str, &str)]) -> BTreeMap<String, String> {
    list.iter().map(|(p, n)| ((*p).into(), (*n).into())).collect()
}

fn found(id: &str) -> Outcome {
    Outcome::Found { user_id: id.into(), zalo_name: "Hoa Lê".into(), avatar: String::new() }
}

fn look_up(conn: &mut Connection, phone: &str, outcome: &Outcome, now: i64) {
    book::begin_lookup(conn, now, DAY).unwrap();
    book::finish_lookup(conn, phone, outcome, now).unwrap();
}

#[test]
fn the_queue_waits_between_lookups_and_stops_at_the_daily_cap() {
    let fresh = QueueState::default();
    assert_eq!(book::next_turn(&fresh, NOW, DAY, 0), Turn::Go);
    let once = book::counted(&fresh, NOW, DAY);
    assert_eq!(book::next_turn(&once, NOW + 5, DAY, 7), Turn::WaitUntil(NOW + book::LOOKUP_GAP_SECS + 7));
    assert_eq!(book::next_turn(&once, NOW + book::LOOKUP_GAP_SECS + 7, DAY, 7), Turn::Go);
    let full = QueueState { used: book::DAILY_LOOKUPS, ..once };
    assert_eq!(book::next_turn(&full, NOW + 9999, DAY, 0), Turn::DayDone);
    assert_eq!(book::next_turn(&full, NOW + 9999, DAY + 1, 0), Turn::Go);
    assert_eq!(book::counted(&full, NOW + 9999, DAY + 1).used, 1);
    assert_eq!(book::next_turn(&QueueState { paused: true, ..fresh }, NOW, DAY, 0), Turn::Paused);
    let back = book::next_turn(&once, NOW - 86_400, DAY, 0);
    assert_eq!(back, Turn::WaitUntil(NOW - 86_400 + book::LOOKUP_GAP_SECS), "a clock set back costs one gap");
    for at in [0, NOW, NOW + 1, i64::MAX] {
        assert!((0..=book::LOOKUP_JITTER_SECS).contains(&book::jitter_after(at)));
    }
}

#[test]
fn refusals_pause_longer_each_time_and_an_answer_resets_them() {
    let mut queue = QueueState::default();
    let mut pauses = Vec::new();
    for _ in 0..5 {
        queue = book::after_lookup(&queue, &Outcome::Refused, NOW);
        pauses.push((queue.wait_until - NOW) / 3600);
    }
    assert_eq!(pauses, [6, 12, 24, 48, 48]);
    assert_eq!(book::next_turn(&queue, NOW + 60, DAY, 0), Turn::WaitUntil(queue.wait_until));
    assert_eq!(book::after_lookup(&queue, &Outcome::NotFound, NOW).refusals, 0);
    assert_eq!(book::after_lookup(&QueueState::default(), &Outcome::Network, NOW).wait_until, NOW + book::NETWORK_PAUSE_SECS);
}

#[test]
fn answers_are_kept_and_a_number_is_never_asked_twice() {
    let mut store = MessageStore::open(":memory:").unwrap();
    let conn = &mut store.conn;
    assert_eq!(book::import(conn, &names(&[("84900000001", "A"), ("84900000002", "B")]), NOW).unwrap(), 2);
    assert_eq!(book::next_waiting(conn).unwrap().as_deref(), Some("84900000001"));
    look_up(conn, "84900000001", &found("u1"), NOW);
    look_up(conn, "84900000002", &Outcome::NotFound, NOW);
    assert_eq!(book::next_waiting(conn).unwrap(), None);

    let again = names(&[("84900000001", "A mới"), ("84900000002", ""), ("84900000003", "C")]);
    assert_eq!(book::import(conn, &again, NOW + 1).unwrap(), 1);
    assert_eq!(book::next_waiting(conn).unwrap().as_deref(), Some("84900000003"));
    let entries = book::load(conn).unwrap();
    assert_eq!((entries[0].name.as_str(), entries[0].state, entries[0].user_id.as_str()), ("A mới", LookupState::Found, "u1"));
    assert_eq!((entries[1].name.as_str(), entries[1].state), ("B", LookupState::NotFound));
    let queue = book::load_queue(conn).unwrap();
    assert_eq!((queue.used, queue.day, queue.last_at), (2, DAY, NOW));
}

#[test]
fn a_refused_number_goes_last_and_is_given_up_but_a_network_failure_is_free() {
    let mut store = MessageStore::open(":memory:").unwrap();
    let conn = &mut store.conn;
    book::import(conn, &names(&[("84900000001", "A"), ("84900000002", "B")]), NOW).unwrap();
    look_up(conn, "84900000001", &Outcome::Network, NOW);
    assert_eq!(book::next_waiting(conn).unwrap().as_deref(), Some("84900000001"));
    look_up(conn, "84900000001", &Outcome::Refused, NOW);
    assert_eq!(book::next_waiting(conn).unwrap().as_deref(), Some("84900000002"));
    look_up(conn, "84900000002", &Outcome::NotFound, NOW);
    for _ in 1..book::MAX_ATTEMPTS {
        assert_eq!(book::next_waiting(conn).unwrap().as_deref(), Some("84900000001"));
        look_up(conn, "84900000001", &Outcome::Refused, NOW);
    }
    assert_eq!(book::next_waiting(conn).unwrap(), None);
    assert_eq!(book::load(conn).unwrap()[0].state, LookupState::GaveUp);
}

#[test]
fn deleting_keeps_the_daily_count_and_drops_a_late_answer() {
    let mut store = MessageStore::open(":memory:").unwrap();
    let conn = &mut store.conn;
    book::import(conn, &names(&[("84900000001", "A")]), NOW).unwrap();
    book::set_paused(conn, true).unwrap();
    book::begin_lookup(conn, NOW, DAY).unwrap();
    book::clear(conn).unwrap();
    book::finish_lookup(conn, "84900000001", &found("u1"), NOW).unwrap();
    let left: i64 = conn.query_row("SELECT COUNT(*) FROM contact_lookups", [], |r| r.get(0)).unwrap();
    assert_eq!(left, 0);
    assert!(book::load(conn).unwrap().is_empty());
    let queue = book::load_queue(conn).unwrap();
    assert!(queue.paused);
    assert_eq!(queue.used, 1);
}

fn entry(state: LookupState, user_id: &str) -> BookEntry {
    BookEntry {
        phone: "84912345678".into(),
        name: "Hoa hàng xóm".into(),
        state,
        user_id: user_id.into(),
        zalo_name: "Lê Thị Hoa".into(),
        avatar: String::new(),
    }
}

#[test]
fn entries_fall_into_the_groups_of_the_page() {
    let is_friend = |id: &str| id == "friend";
    for (state, id, group) in [
        (LookupState::Found, "friend", BookGroup::Friend),
        (LookupState::Found, "other", BookGroup::OnZalo),
        (LookupState::NotFound, "", BookGroup::NotOnZalo),
        (LookupState::Waiting, "", BookGroup::Waiting),
        (LookupState::GaveUp, "", BookGroup::Waiting),
    ] {
        assert_eq!(book::group_of(&entry(state, id), is_friend), group);
    }
}

#[test]
fn own_alias_first_then_zalo_then_address_book() {
    let shown = |name: &str, contact: bool, prefer: bool| {
        let (main, second) = book::display_names(name, contact, "Lê Hoa", "Hoa hàng xóm", prefer);
        (main, second.unwrap_or_default())
    };
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    assert_eq!(shown("Lê Hoa", true, false), pair("Lê Hoa", "Danh bạ: Hoa hàng xóm"));
    assert_eq!(shown("Lê Hoa", true, true), pair("Hoa hàng xóm", "Zalo: Lê Hoa"));
    assert_eq!(shown("Vợ", true, false), pair("Vợ", "Danh bạ: Hoa hàng xóm"));
    assert_eq!(shown("Vợ", true, true), pair("Vợ", "Danh bạ: Hoa hàng xóm"), "the setting never hides an alias");
    assert_eq!(shown("", false, false), pair("Lê Hoa", "Danh bạ: Hoa hàng xóm"));
    assert_eq!(book::display_names("Lê Hoa", true, "Lê Hoa", "le hoa", false), ("Lê Hoa".into(), None));
    assert_eq!(book::display_names("Lê Hoa", true, "Lê Hoa", "", true), ("Lê Hoa".into(), None));
}

#[test]
fn search_finds_either_name_and_the_number() {
    let entry = entry(LookupState::Found, "u");
    let hit = |raw: &str| book::matches(&entry, &NameQuery::new(raw), raw);
    for raw in ["hang xom", "Lê Thị", "0912345678", "0912 345", "+84 912", "345678", ""] {
        assert!(hit(raw), "{raw}");
    }
    for raw in ["Minh", "0999", "12a", "09"] {
        assert!(!hit(raw), "{raw}");
    }
}

#[test]
fn a_lookup_answer_tells_missing_from_refused() {
    use zalo_rust::chat::{read_phone_lookup, read_phone_lookup_error};
    use zalo_rust::session::SessionError;
    let answer = json!({"error_code": 0, "data": {"uid": "123", "zalo_name": "Lê Hoa", "avatar": "https://a/x.jpg"}});
    assert_eq!(
        read_phone_lookup(&answer),
        Outcome::Found { user_id: "123".into(), zalo_name: "Lê Hoa".into(), avatar: "https://a/x.jpg".into() }
    );
    assert_eq!(read_phone_lookup(&json!({"error_code": 216})), Outcome::NotFound);
    assert_eq!(read_phone_lookup(&json!({"error_code": 0, "data": {}})), Outcome::NotFound);
    assert_eq!(read_phone_lookup(&json!({"error_code": 221})), Outcome::Refused);
    let error = |code: i64| read_phone_lookup_error(&anyhow::Error::new(SessionError::new(code, "x")));
    assert_eq!((error(216), error(221), error(600)), (Outcome::NotFound, Outcome::Refused, Outcome::Network));
    assert_eq!(read_phone_lookup_error(&anyhow::anyhow!("HTTP 429")), Outcome::Refused);
}

#[test]
fn the_page_model_groups_sorts_and_names_its_rows() {
    let mut friend = entry(LookupState::Found, "friend");
    friend.name = "Bình".into();
    let mut waiting = entry(LookupState::Waiting, "");
    waiting.name = String::new();
    let gave_up = entry(LookupState::GaveUp, "");
    let model = book::AddressBook::new(vec![waiting, entry(LookupState::Found, "x"), friend, gave_up], QueueState::default());
    let groups: Vec<BookGroup> = model.rows("", |id| id == "friend").into_iter().map(|(g, _)| g).collect();
    assert_eq!(groups, [BookGroup::Friend, BookGroup::OnZalo, BookGroup::Waiting, BookGroup::Waiting]);
    assert_eq!(model.rows("binh", |_| true), vec![(BookGroup::Friend, 2)]);

    let text = |i: usize, thread| model.row_text(&model.entries()[i], thread, false);
    assert_eq!((text(0, None).name.as_str(), text(0, None).detail.as_str()), ("0912 345 678", "0912 345 678"));
    let stranger = text(1, None);
    assert_eq!((stranger.name.as_str(), stranger.detail.as_str()), ("Lê Thị Hoa", "0912 345 678 · Danh bạ: Hoa hàng xóm"));
    assert_eq!(text(2, Some(("Sếp", true))).name, "Sếp");
    assert!(text(3, None).detail.contains("Không dò được"));

    assert_eq!(model.names(("x", "Người dùng x"), false, false).0, "Lê Thị Hoa", "a placeholder gives way to the Zalo name");
    assert_eq!(model.names(("other", "Minh"), false, true), ("Minh".into(), None));
    assert!(model.search_rank("x", &NameQuery::new("hang xom"), "hang xom").is_some());
    assert!(model.search_rank("other", &NameQuery::new("hang xom"), "hang xom").is_none());
}

#[test]
fn the_progress_line_tells_why_nothing_moves() {
    let line = |queue: QueueState, state| book::AddressBook::new(vec![entry(state, "")], queue).progress_text(NOW, DAY);
    let base = QueueState { day: DAY, used: 3, ..Default::default() };
    assert_eq!(line(base, LookupState::Waiting), "Đã dò 0/1 số · hôm nay 3/100 lượt · đang dò");
    assert!(line(base, LookupState::NotFound).ends_with("đã dò xong"));
    assert!(line(QueueState { paused: true, ..base }, LookupState::Waiting).ends_with("đang tạm dừng"));
    assert!(line(QueueState { used: book::DAILY_LOOKUPS, ..base }, LookupState::Waiting).contains("ngày mai"));
    assert!(line(QueueState { wait_until: NOW + 7200, ..base }, LookupState::Waiting).contains("dò tiếp lúc"));
    assert!(line(QueueState { last_at: NOW, ..base }, LookupState::Waiting).ends_with("đang dò"));
}
