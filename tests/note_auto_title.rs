//! The title a note takes from its text until the user gives it one, and the paper of a new note.

use zalo_rust::note_blocks::{BlockKind, NoteBlock};
use zalo_rust::note_draft::NoteDraft;
use zalo_rust::personal_notes::{NoteColor, PersonalNote, PersonalNotes};
use zalo_rust::store::MessageStore;

const ME: &str = "1001";

fn note(title: &str, text: &str) -> PersonalNote {
    let mut note = PersonalNote { title: title.into(), ..PersonalNote::new(ME).unwrap() };
    note.set_blocks(vec![NoteBlock::new(BlockKind::Text, text)]);
    note
}

/// Type `text` into the note of `draft`.
fn write(draft: &mut NoteDraft, text: &str) {
    draft.note.set_blocks(vec![NoteBlock::new(BlockKind::Text, text)]);
    draft.changed(0);
}

fn retitle(draft: &mut NoteDraft, title: &str) {
    draft.note.title = title.into();
    draft.changed(0);
}

#[test]
fn the_title_is_the_first_line_without_marks() {
    let title = |text: &str| note("", text).text_title();
    assert_eq!(title("\n  **Mua** sữa  \nvà bánh"), "Mua sữa");
    assert_eq!(title("🔥 📌 Gấp lắm"), "Gấp lắm", "an emoji in front would become the icon");
    assert_eq!(title("   "), "");
    let long = title(&"tiếng Việt ".repeat(20));
    assert!((long.ends_with(" tiếng…") || long.ends_with(" Việt…")) && long.chars().count() <= 61, "{long}");
    assert_eq!(title(&"ư".repeat(80)).chars().count(), 61, "one word is cut");

    let mut list = PersonalNote::new(ME).unwrap();
    let image = NoteBlock { image: Some("a.png".into()), ..NoteBlock::new(BlockKind::Image, "chú thích") };
    list.set_blocks(vec![NoteBlock::new(BlockKind::Divider, ""), image, NoteBlock::new(BlockKind::Todo, "Gọi An")]);
    assert_eq!(list.text_title(), "Gọi An");
}

#[test]
fn the_title_follows_the_text_until_the_user_types_one() {
    let mut draft = NoteDraft::new(PersonalNote::new(ME).unwrap());
    write(&mut draft, "Họp");
    assert_eq!(draft.note.title, "Họp");
    write(&mut draft, "Họp nhóm");
    assert_eq!(draft.note.title, "Họp nhóm");
    draft.note.title = "📌 Họp nhóm".into();
    write(&mut draft, "Họp nhóm A");
    assert_eq!(draft.note.title, "📌 Họp nhóm A", "the icon stays");

    retitle(&mut draft, "📌 Họp nhóm A ");
    assert_eq!(draft.note.title, "📌 Họp nhóm A ", "a space on the way to the next word is kept");
    retitle(&mut draft, "Kế hoạch");
    write(&mut draft, "Khác hẳn");
    assert_eq!(draft.note.title, "Kế hoạch");

    retitle(&mut draft, "");
    assert_eq!(draft.note.title, "", "it does not come back while another one is being typed");
    write(&mut draft, "Khác hẳn rồi");
    assert_eq!(draft.note.title, "Khác hẳn rồi");
}

#[test]
fn a_title_typed_first_is_never_taken_for_one_of_the_text() {
    let mut draft = NoteDraft::new(PersonalNote::new(ME).unwrap());
    retitle(&mut draft, "Họp");
    for text in ["H", "Họ", "Họp", "Họp khách lúc 3 giờ"] {
        write(&mut draft, text);
        assert_eq!(draft.note.title, "Họp");
    }
}

#[test]
fn a_stored_note_keeps_its_way_of_being_titled() {
    let store = MessageStore::open(":memory:").unwrap();
    let notes = PersonalNotes::new(&store.conn, ME).unwrap();
    let mut draft = NoteDraft::new(PersonalNote::new(ME).unwrap());
    write(&mut draft, "Mua sữa");
    let taken = notes.save(&draft.note, 1).unwrap();
    let own = notes.save(&note("Của tôi", "Mua sữa"), 1).unwrap();
    for (stored, expected) in [(taken, "Mua sữa tươi"), (own, "Của tôi")] {
        let mut draft = NoteDraft::new(notes.load(stored.id.unwrap()).unwrap().unwrap());
        write(&mut draft, "Mua sữa tươi");
        assert_eq!(draft.note.title, expected);
    }
}

#[test]
fn a_card_does_not_say_its_title_twice() {
    let texts = |note: PersonalNote| note.blocks_below_title().into_iter().map(|block| block.text).collect::<Vec<_>>();
    assert_eq!(texts(note("Mua sữa", "Mua sữa")), [""], "the block keeps its place");
    assert_eq!(texts(note("Mua sữa", "Mua sữa\nvà bánh")), ["và bánh"]);
    assert_eq!(texts(note("Chợ", "Mua sữa")), ["Mua sữa"]);
}

#[test]
fn new_notes_go_round_the_colors() {
    let mut used = Vec::new();
    for seed in 0..12 {
        let color = NoteColor::for_new_note(used.iter().copied(), seed * 7);
        assert!(color != NoteColor::Default && !used.contains(&color), "{color:?} again after {used:?}");
        used.push(color);
    }
    used.retain(|color| *color != NoteColor::Teal);
    used.push(NoteColor::Default);
    assert_eq!(NoteColor::for_new_note(used, 3), NoteColor::Teal, "the one used least");
}
