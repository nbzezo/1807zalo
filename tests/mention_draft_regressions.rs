#[path = "../src/ui_core/mention_draft.rs"]
mod mention_draft;
use mention_draft::MentionDraft;

#[test]
fn confirmed_vietnamese_name_does_not_reopen_after_more_text() {
    for name in ["Nguyễn Văn An", "All"] {
        let mut draft = MentionDraft::default();
        draft.sync("a", "g", "@Ng");
        let text = format!("@{name} ");
        let end = text.chars().count() - 1;
        draft.confirm(&text, 0, end, "1001");
        assert!(draft.is_confirmed(0, end + 1));
        for tail in ["An", "câu trả lời dài hơn ba từ"] {
            let next = format!("{text}{tail}");
            draft.sync("a", "g", &next);
            assert!(draft.is_confirmed(0, next.chars().count()));
        }
        assert!(!draft.is_confirmed(0, end - 1));
    }
}

#[test]
fn edits_shift_or_invalidate_mentions_and_new_at_is_independent() {
    let mut draft = MentionDraft::default();
    draft.sync("a", "g", "@A ");
    draft.confirm("@All ", 0, 4, "1001");
    draft.sync("a", "g", "@All @B");
    assert!(!draft.is_confirmed(5, 7));
    draft.confirm("@All @Bình ", 5, 10, "1001");
    assert!(draft.is_confirmed(5, 11));
    draft.sync("a", "g", "x @All @Bình ");
    assert!(draft.is_confirmed(2, 7));
    assert!(draft.is_confirmed(7, 13));
    draft.sync("a", "g", "x @All @Bính ");
    assert!(!draft.is_confirmed(7, 13));
    assert!(draft.is_confirmed(2, 7));
}

#[test]
fn clearing_sending_and_switching_owner_forget_confirmations() {
    for (account, thread, next) in [("a", "g", ""), ("b", "g", "@All "), ("a", "h", "@All ")] {
        let mut draft = MentionDraft::default();
        draft.sync("a", "g", "@");
        draft.confirm("@All ", 0, 4, "1001");
        draft.sync(account, thread, next);
        assert!(!draft.is_confirmed(0, 5));
    }
}

#[test]
fn legacy_query_reproduces_reopening_but_confirmed_range_suppresses_it() {
    use mention_draft::{extract_active_mention_query, replace_active_mention_in_text};
    for name in ["Nguyễn Văn An", "All", "Trần Thị Bình"] {
        for method in ["mouse", "Tab", "Enter"] {
            let mut draft = MentionDraft::default();
            draft.sync("account", "group", "@N");
            let (text, cursor) = replace_active_mention_in_text("@N", Some(2), name).expect(method);
            let (start, _) = extract_active_mention_query(&text).expect("legacy query reopens");
            draft.confirm(&text, start, 1 + name.chars().count(), "1001");
            assert!(draft.is_confirmed(start, cursor), "{method}: {name}");
            assert_eq!(cursor, text.chars().count());
        }
    }
}

#[test]
fn replacement_preserves_quote_body_suffix_and_places_cursor_after_space() {
    use mention_draft::replace_active_mention_in_text;
    let (text, cursor) =
        replace_active_mention_in_text("Xin @An phần sau", Some(7), "Nguyễn Văn An")
            .expect("replace");
    assert_eq!(text, "Xin @Nguyễn Văn An phần sau");
    assert_eq!(cursor, "Xin @Nguyễn Văn An ".chars().count());
    assert_eq!(
        replace_active_mention_in_text("không có thẻ", None, "All"),
        None
    );
}

#[test]
fn both_notification_variants_are_created_without_activation() {
    let source = include_str!("../src/gui/modals.rs");
    let mut count = 0;
    for builder in source
        .split("let builder = egui::ViewportBuilder::default()")
        .skip(1)
    {
        let builder = builder.split(".with_inner_size").next().expect("builder");
        if builder.contains(".with_position(corner_pos)") {
            assert!(builder.contains(".with_active(false)"));
            count += 1;
        }
    }
    assert_eq!(count, 2);
}

#[test]
fn a_bare_at_sign_is_not_mistaken_for_a_dismissed_query() {
    assert_eq!(
        mention_draft::extract_active_mention_query("Chào @"),
        Some(("Chào ".len(), ""))
    );
    // An empty string cannot mean "nothing dismissed": it is also the query right after `@`.
    // P8: the field lives in the composer group, whose derived Default starts it at `None`.
    // Checkouts may use CRLF (Windows) or LF.
    let state = include_str!("../src/gui/account_state.rs").replace("\r\n", "\n");
    assert!(state.contains("dismissed_mention_suggest_for: Option<String>"));
    assert!(state.contains("#[derive(Default)]\npub(crate) struct ComposerState {"));
}

#[test]
fn arrow_keys_step_mention_selection_with_wrap() {
    use mention_draft::step_mention_selection as step;
    assert_eq!(step(0, 5, false, true), 1);
    assert_eq!(step(4, 5, false, true), 0);
    assert_eq!(step(0, 5, true, false), 4);
    assert_eq!(step(3, 5, true, false), 2);
    assert_eq!(step(2, 5, false, false), 2);
    assert_eq!(step(2, 5, true, true), 2);
    // The list shrank under the old selection: restart from the first row.
    assert_eq!(step(9, 3, false, false), 0);
    assert_eq!(step(9, 3, false, true), 1);
    assert_eq!(step(0, 0, true, false), 0);
    assert_eq!(step(0, 1, false, true), 0);
}

#[test]
fn tags_keep_their_user_and_survive_a_visit_to_another_conversation() {
    let tags = |d: &MentionDraft| d.tags().map(|(r, u)| (r, u.to_string())).collect::<Vec<_>>();
    let mut draft = MentionDraft::default();
    draft.sync("a", "g", "@A");
    draft.confirm("@An ", 0, 3, "1001");
    draft.sync("a", "g", "ơi @An ");
    draft.sync("a", "g", "ơi @An nhé");
    assert_eq!(tags(&draft), [(3..6, "1001".to_string())]);
    draft.sync("a", "h", "");
    assert!(tags(&draft).is_empty(), "another conversation has no tag");
    draft.sync("a", "g", "ơi @An nhé");
    assert_eq!(tags(&draft), [(3..6, "1001".to_string())]);
    // The message was sent (or its draft replaced) while another conversation was open.
    draft.sync("a", "h", "");
    draft.sync("a", "g", "");
    assert!(tags(&draft).is_empty());
}

#[test]
fn deleting_one_of_two_equal_names_keeps_the_other_member() {
    let start = || {
        let mut d = MentionDraft::default();
        d.restore("@An @An ", vec![(0..3, "100".into()), (4..7, "200".into())]);
        d
    };
    let left = |d: &MentionDraft| d.snapshot().into_iter().map(|(_, uid)| uid).collect::<Vec<_>>();
    let mut draft = start();
    draft.sync_at("", "", "@An ", Some(0));
    assert_eq!(draft.snapshot(), [(0..3, "200".to_string())]);
    let mut draft = start();
    draft.sync_at("", "", "@An ", Some(4));
    assert_eq!(draft.snapshot(), [(0..3, "100".to_string())]);
    let mut draft = start();
    draft.sync("", "", "@An ");
    assert!(left(&draft).is_empty(), "an unclear edit tags nobody rather than the wrong member");
    // The same member twice: either way one tag is left.
    let mut draft = MentionDraft::default();
    draft.restore("@An @An ", vec![(0..3, "100".into()), (4..7, "100".into())]);
    draft.sync("", "", "@An ");
    assert_eq!(left(&draft), ["100"]);
}

#[test]
fn tagging_from_the_profile_card_uses_the_right_text() {
    let run = |text: &str, tags| {
        let (mut draft, mut text) = (MentionDraft::default(), text.to_string());
        draft.restore(&text, tags);
        draft.tag_member(&mut text, "An", "200");
        (text, draft.snapshot())
    };
    let an = |range| (range, "200".to_string());
    assert_eq!(run("", vec![]), ("@An ".into(), vec![an(0..3)]));
    assert_eq!(run("ơi @An nhé", vec![]), ("ơi @An nhé".into(), vec![an(3..6)]));
    assert_eq!(run("@Anna", vec![]), ("@Anna @An ".into(), vec![an(6..9)]));
    assert_eq!(run("@An ", vec![an(0..3)]), ("@An ".into(), vec![an(0..3)]));
    let other = (0..3, "100".to_string());
    assert_eq!(run("@An ", vec![other.clone()]), ("@An @An ".into(), vec![other, an(4..7)]));
}
