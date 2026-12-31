//! What a bubble shows of a message, by the rules both frontends draw by.

use zalo_rust::chat::ChatMessage;
use zalo_rust::message_model::MessageKind;
use zalo_rust::reactions::ReactionSummary;
use zalo_rust::ui_core::emoji::emoji_ranges;
use zalo_rust::ui_core::markdown::{parse_named_md_runs, InlineMdRun, MdLine};
use zalo_rust::ui_core::message_kind::AttachmentKind;
use zalo_rust::ui_core::message_text::{
    is_end_to_end, kept_after_recall, quoted_sender, reaction_counts, shown_text, sticker_picture, ContactCard,
    Content, LinkCard,
};
use zalo_rust::ui_core::reaction_pictures::{emoji_to_tex_key, PICTURES};

fn message(text: &str) -> ChatMessage {
    ChatMessage { id: "1".into(), text: text.into(), ..ChatMessage::default() }
}

fn link(url: &str, title: &str, detail: &str) -> ChatMessage {
    let given = |text: &str| Some(text.to_owned()).filter(|text| !text.is_empty());
    ChatMessage { link_url: given(url), link_title: given(title), link_desc: given(detail), ..message("") }
}

#[test]
fn a_line_is_drawn_by_the_mark_it_starts_with() {
    let text = |text: &'static str, size| MdLine::Text(text.into(), size);
    assert_eq!(MdLine::of("   "), MdLine::Blank);
    assert_eq!(MdLine::of("# Lớn"), text("Lớn", 17.0));
    assert_eq!(MdLine::of("## Vừa"), text("Vừa", 16.0));
    assert_eq!(MdLine::of("### Nhỏ"), text("Nhỏ", 15.0));
    assert_eq!(MdLine::of("#thẻ"), text("#thẻ", 14.0), "a tag is not a title");
    assert_eq!(MdLine::of("> câu"), MdLine::Quote("câu"));
    assert_eq!(MdLine::of("- một"), text("• một", 14.0));
    assert_eq!(MdLine::of("* hai"), text("• hai", 14.0));
    assert_eq!(MdLine::of("  12. mười hai"), MdLine::Item("12".into(), 2, "mười hai".into()));
    assert_eq!(MdLine::of("  thụt vào  "), text("  thụt vào", 14.0));
}

#[test]
fn a_tag_ends_with_the_name_the_message_gives() {
    let names = ["Mai Lan".to_owned()];
    let tag = |names| {
        let runs = parse_named_md_runs("@Mai Lan ơi", false, names);
        runs.into_iter().find_map(|run| if let InlineMdRun::Mention(name) = run { Some(name) } else { None })
    };
    assert_eq!(tag(Some(&names[..])).as_deref(), Some("@Mai Lan"));
    assert_eq!(tag(Some(&[])), None, "nobody was tagged");
}

#[test]
fn the_content_of_a_bubble_follows_its_message() {
    let sent = |text: &str| ChatMessage { is_outgoing: true, ..message(text) };
    let gone = Content::Gone("Tin nhắn đã được thu hồi");
    assert_eq!(Content::of(&message("Chào")), Content::Text);
    assert_eq!(Content::of(&message("[Tin nhắn đã thu hồi]")), gone);
    assert_eq!(Content::of(&sent("[Đã thu hồi] Chào")), gone);
    assert_eq!(Content::of(&message("[Đã thu hồi] Chào")), Content::Text, "one from others is kept");
    assert!(matches!(Content::of(&message("📞 Cuộc gọi đến")), Content::Call(_)));
    let contact = ChatMessage { kind: MessageKind::Contact, ..message("[Danh thiếp] An") };
    assert!(matches!(Content::of(&contact), Content::Contact(_)));
    assert!(matches!(Content::of(&link("https://example.com/a", "Tin", "")), Content::Link(_)));
    let photo = ChatMessage { kind: MessageKind::Photo, ..link("https://example.com/a.jpg", "", "") };
    assert_eq!(Content::of(&photo), Content::Photo);
    let lost = ChatMessage { kind: MessageKind::Photo, ..message("[Hình ảnh]") };
    assert_eq!(Content::of(&lost), Content::Text, "nothing to draw");
    let file = ChatMessage { kind: MessageKind::File, ..link("https://example.com/a", "Bảng.xlsx", "") };
    assert_eq!(Content::of(&file), Content::File(AttachmentKind::Excel));
}

#[test]
fn a_recalled_message_of_others_is_kept_without_its_mark() {
    assert!(kept_after_recall(&message("[Đã thu hồi] Chào")));
    assert!(!kept_after_recall(&ChatMessage { is_outgoing: true, ..message("[Đã thu hồi] Chào") }));
    assert_eq!(shown_text("[Đã thu hồi] Chào"), "Chào");
}

#[test]
fn codes_in_a_text_are_shown_as_what_they_mean() {
    assert_eq!(shown_text("Hay /-strong nhé"), "Hay 👍 nhé");
    assert_eq!(shown_text("/-"), "Biểu cảm");
    assert_eq!(shown_text("[Hình ảnh]\nhai"), "Hình ảnh\nhai");
}

#[test]
fn a_link_card_does_not_say_the_same_twice() {
    let url = "https://example.com/bai";
    let card = |title, detail| LinkCard::of(&link(url, title, detail)).expect("a link");
    let full = card("Bài viết", "Nói về bài viết");
    assert_eq!((full.title.as_deref(), full.detail.as_deref()), (Some("Bài viết"), Some("Nói về bài viết")));
    assert_eq!((full.url.as_str(), full.address.as_str()), (url, "example.com/bai"));
    assert_eq!(card("example.com", "").title, None);
    assert_eq!(card(url, "").title, None);
    assert_eq!(card("example.com/bai", "").title, None);
    assert_eq!(card("[Liên kết]", "").title, None);
    assert_eq!(card("Bài viết", "Bài viết").detail, None);
    assert_eq!(card("Bài viết", url).detail, None);
}

#[test]
fn a_contact_card_names_the_person_and_offers_the_number() {
    let card = |title, detail| ContactCard::of(&link("", title, detail));
    let known = card("An", "0901234567");
    assert_eq!((known.name.as_str(), known.line(), known.phone()), ("An", Some("0901234567"), Some("0901234567")));
    let unnamed = card("", "0901234567");
    assert_eq!((unnamed.name.as_str(), unnamed.line()), ("0901234567", None));
    assert_eq!(card("An", "Bạn học").phone(), None);
    assert_eq!(card("", "").name, "Người dùng Zalo");
    for (sent, shown) in [
        ("0901234567", Some("0901 234 567")),
        ("84901234567", Some("0901 234 567")),
        ("+84 901 234 567", Some("0901 234 567")),
        ("02838221234", Some("02838221234")),
        ("Bạn học", None),
    ] {
        assert_eq!(card("An", sent).shown_phone().as_deref(), shown, "{sent}");
    }
}

#[test]
fn reactions_are_counted_with_the_most_used_first() {
    let given = ["😆", "❤️", "❤️"].map(str::to_owned).to_vec();
    let (items, total) = reaction_counts(&ChatMessage { reactions: given.clone(), ..message("") });
    assert_eq!((items, total), (vec![("❤️".into(), 2), ("😆".into(), 1)], 3));
    let summary = |emoji: &str, count| ReactionSummary { emoji: emoji.into(), count, ..ReactionSummary::default() };
    let summed = vec![summary("👍", 0), summary("😮", 4)];
    let msg = ChatMessage { reactions: given, reaction_summaries: summed, ..message("") };
    assert_eq!(reaction_counts(&msg), (vec![("😮".into(), 4)], 4), "the server's counts win");
}

#[test]
fn every_reaction_picture_has_an_emoji() {
    for (emoji, name) in ["👍", "❤️", "😆", "😮", "😢", "😠"].into_iter().zip(PICTURES.map(|(name, _)| name))
    {
        assert_eq!(emoji_to_tex_key(emoji), name);
    }
}

#[test]
fn a_quote_names_its_sender_but_never_by_number() {
    let quote = |name: &str| ChatMessage { reply_to_sender: Some(name.into()), ..message("") };
    assert_eq!(quoted_sender(&quote("An")), "An");
    for unknown in ["", "123456"] {
        assert_eq!(quoted_sender(&quote(unknown)), "Tin nhắn trích dẫn");
    }
}

#[test]
fn end_to_end_messages_are_marked() {
    let marked =
        |mark: i64| ChatMessage { history_source: Some(serde_json::json!({ "isE2EE": mark })), ..message("Chào") };
    assert!(is_end_to_end(&marked(1)));
    assert!(!is_end_to_end(&marked(0)));
    assert!(!is_end_to_end(&message("Chào")));
}

#[test]
fn a_plain_message_is_no_sticker() {
    assert_eq!(sticker_picture(&message("Chào")), None);
}

#[test]
fn emoji_are_found_whole() {
    let found = |text: &'static str| emoji_ranges(text).into_iter().map(|range| &text[range]).collect::<Vec<_>>();
    assert_eq!(found("Chào 1 # © →"), Vec::<&str>::new());
    assert_eq!(found("a ❤ b ❤️ c"), ["❤", "❤️"]);
    assert_eq!(found("👍🏽 và 👨‍👩‍👧."), ["👍🏽", "👨‍👩‍👧"]);
    assert_eq!(found("🇻🇳😀"), ["🇻🇳😀"], "side by side they share a range");
    assert_eq!(found("1️⃣ 2"), ["1️⃣"]);
    assert_eq!(found("❤︎"), Vec::<&str>::new(), "asked to be text");
    assert_eq!(found("👩‍❤️‍👩"), ["👩‍❤️‍👩"]);
}
