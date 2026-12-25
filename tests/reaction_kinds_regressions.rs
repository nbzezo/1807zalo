//! Every reaction Zalo PC defines keeps its own emoji instead of becoming a heart or a circle.

use std::collections::HashSet;

use serde_json::json;
use zalo_rust::chat::{icon_to_emoji, reaction_code_and_type};
use zalo_rust::reactions::{
    emoji_for_type, parse_reaction_events, type_for_icon, ReactionSummary, REACTION_KINDS,
    UNKNOWN_REACTION,
};
use zalo_rust::ui_core::message_menu::{MORE_REACTIONS, REACTION_LIST};

#[test]
fn table_is_unique_and_round_trips() {
    let types: HashSet<i32> = REACTION_KINDS.iter().map(|k| k.0).collect();
    let codes: HashSet<&str> = REACTION_KINDS.iter().map(|k| k.1).collect();
    let emoji: HashSet<&str> = REACTION_KINDS.iter().map(|k| k.2).collect();
    assert_eq!(types.len(), REACTION_KINDS.len());
    assert_eq!(codes.len(), REACTION_KINDS.len());
    assert_eq!(emoji.len(), REACTION_KINDS.len(), "summaries merge by emoji");
    for (kind, code, emoji) in REACTION_KINDS {
        assert_eq!(emoji_for_type(kind), emoji);
        assert_eq!(type_for_icon(code), Some(kind), "{code}");
        assert_eq!(type_for_icon(emoji), Some(kind), "{emoji}");
        assert_eq!(icon_to_emoji(code), emoji);
    }
}

#[test]
fn sent_codes_match_the_table() {
    let quick = REACTION_LIST.iter().map(|r| r.0);
    for emoji in quick.chain(MORE_REACTIONS.iter().map(|r| r.0)) {
        let (code, kind) = reaction_code_and_type(emoji);
        assert_eq!(type_for_icon(code), Some(kind));
        assert_eq!(emoji_for_type(kind), emoji);
    }
    assert_eq!(reaction_code_and_type("👌"), ("/-ok", 68));
    assert_eq!(reaction_code_and_type("/-remove"), ("", -1));
}

#[test]
fn only_real_hearts_show_a_heart() {
    assert_eq!(icon_to_emoji("/-shit"), "💩");
    assert_eq!(icon_to_emoji("👍"), "👍");
    assert_eq!(icon_to_emoji("🦄"), "🦄");
    assert_eq!(icon_to_emoji("/-new-code"), UNKNOWN_REACTION);
    assert_eq!(icon_to_emoji(""), UNKNOWN_REACTION);
    assert_eq!(emoji_for_type(9999), UNKNOWN_REACTION);
}

#[test]
fn received_event_and_cached_summary_show_their_own_emoji() {
    let events = parse_reaction_events(&json!({
        "uidFrom": "7", "idTo": "8", "msgId": "1", "cliMsgId": "2", "ts": "1700000000000",
        "content": { "rType": 68, "rIcon": "/-ok", "rMsg": [{ "gMsgID": "10", "cMsgID": "11" }] }
    }));
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].emoji, "👌");

    let cached = ReactionSummary {
        emoji: UNKNOWN_REACTION.to_string(),
        r_type: Some(68),
        count: 1,
        ..Default::default()
    };
    assert_eq!(cached.display_emoji(), "👌");
}
