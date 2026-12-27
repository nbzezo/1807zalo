//! What the window of saved messages shows and stores, with nothing of a frontend.

use std::collections::HashSet;

use zalo_rust::app_core::model::inbox::locked_threads;
use zalo_rust::app_core::model::saved::{card, due_told, shown, SavedBox};
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::chat::Thread;
use zalo_rust::scheduler::format_schedule_time;
use zalo_rust::store::SavedItem;

const NOW: i64 = 1_800_000_000;

fn item() -> SavedItem {
    SavedItem {
        msg_id: "m1".into(),
        thread_id: "101".into(),
        thread_name: "An".into(),
        text: "Báo giá".into(),
        sender_name: "Lê An".into(),
        note: "gọi lại".into(),
        due_at: NOW + 60,
        ..SavedItem::default()
    }
}

#[test]
fn a_card_shows_what_there_is() {
    let shown = card(&item(), NOW);
    assert_eq!((shown.title.as_str(), shown.body.as_str(), shown.can_jump), ("An", "Báo giá", true));
    assert_eq!((shown.sender.as_deref(), shown.note.as_deref()), (Some("— Lê An"), Some("gọi lại")));
    assert_eq!(shown.due, Some((format!("Hạn {}", format_schedule_time(NOW + 60)), false)));
    let late = card(&item(), NOW + 60).due.expect("a deadline");
    assert!(late.1 && late.0.starts_with("TỚI HẠN "));
    let bare = SavedItem { msg_id: "m".into(), thread_id: "102".into(), original_deleted: true, ..Default::default() };
    let shown = card(&bare, NOW);
    assert_eq!(shown.title, "102", "a conversation without a name");
    assert_eq!((shown.sender, shown.note, shown.due), (None, None, None));
    assert!(shown.body_muted && !shown.can_jump);
}

#[test]
fn an_empty_deadline_keeps_the_one_before() {
    let mut saved = SavedBox::default();
    saved.items.push(item());
    saved.type_note("m1", "xong".into());
    saved.type_due("m1", "  ".into());
    let note = saved.typed(&item(), NOW).expect("it can be stored");
    assert_eq!((note.note.as_str(), note.due_at), ("xong", NOW + 60));
    saved.noted(&note);
    assert_eq!((saved.items[0].note.as_str(), saved.note_text(&saved.items[0]).as_str()), ("xong", "xong"));
    assert_eq!(saved.due_text(&item()), "", "nothing is being typed any more");
}

#[test]
fn a_deadline_is_taken_off_without_touching_the_note() {
    let mut saved = SavedBox::default();
    saved.items.push(SavedItem { note: "gọi lại".into(), ..item() });
    saved.type_note("m1", "đang gõ".into());
    let stored = saved.without_due(&saved.items[0].clone());
    assert_eq!((stored.note.as_str(), stored.due_at, saved.items[0].due_at), ("gọi lại", 0, 0));
    assert!(card(&saved.items[0], NOW).due.is_none());
    assert_eq!(saved.note_text(&saved.items[0]), "đang gõ");
}

#[test]
fn a_deadline_that_cannot_be_read_stores_nothing_and_stays() {
    let mut saved = SavedBox::default();
    saved.items.push(item());
    saved.type_note("m1", "xong".into());
    saved.type_due("m1", "mai mốt".into());
    assert!(saved.typed(&item(), NOW).is_err());
    assert_eq!((saved.note_text(&item()).as_str(), saved.due_text(&item()).as_str()), ("xong", "mai mốt"));
    saved.type_due("m1", "+30m".into());
    assert_eq!(saved.typed(&item(), NOW).map(|note| note.due_at), Ok(NOW + 1800));
}

#[test]
fn a_passed_deadline_is_told_with_the_start_of_the_message() {
    let long = SavedItem { text: "a".repeat(100), ..item() };
    let told = due_told(&long);
    let gone = SavedItem { original_deleted: true, ..item() };
    assert!(!due_told(&gone).contains("Báo giá"), "the original was deleted");
    assert!(told.starts_with("⏰ Đã lưu tới hạn (") && told.ends_with(&format!("): {}", "a".repeat(60))), "{told}");
}

/// Hidden by the user on this computer, or by the server.
#[test]
fn a_message_behind_the_pin_is_left_out_until_it_is_entered() {
    let (salt, hash) = zalo_rust::app_lock::create_hidden_pin_digest("1357").unwrap();
    let settings = |pin: bool, hidden: &[&str]| -> AppSettings {
        serde_json::from_value(serde_json::json!({
            "hidden_threads": hidden, "hidden_chat_pin_enabled": pin,
            "hidden_chat_pin_salt": salt, "hidden_chat_pin_hash": hash,
        }))
        .unwrap()
    };
    let items = [item(), SavedItem { msg_id: "m2".into(), thread_id: "102".into(), ..item() }];
    let ids = |settings: &AppSettings, unlocked: &HashSet<String>, threads: &[Thread]| {
        shown(&items, settings, unlocked, threads).into_iter().map(|item| item.msg_id).collect::<Vec<_>>()
    };
    let locked = HashSet::new();
    assert_eq!(ids(&settings(true, &["101"]), &locked, &[]), ["m2"], "its conversation need not be loaded");
    assert_eq!(ids(&settings(true, &["101"]), &HashSet::from(["101".to_owned()]), &[]), ["m1", "m2"]);
    assert_eq!(ids(&settings(false, &["101"]), &locked, &[]), ["m1", "m2"], "no PIN is set");
    let mut marked = Thread { id: "102".into(), ..Thread::default() };
    marked.presentation.hidden = true;
    let threads = [marked];
    assert_eq!(ids(&settings(true, &[]), &locked, &threads), ["m1"]);

    let both = HashSet::from(["101".to_owned(), "102".to_owned()]);
    assert_eq!(locked_threads(&settings(true, &["101"]), &locked, &threads), both, "lists leave out the same ones");
    assert!(locked_threads(&settings(true, &["101"]), &both, &threads).is_empty());
    assert!(locked_threads(&settings(false, &["101"]), &locked, &threads).is_empty());
}
