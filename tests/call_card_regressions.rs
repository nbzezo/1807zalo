//! Call log cards must state the right outcome, direction and kind (voice or video).

use serde_json::{json, Value};
use std::time::Duration;
use zalo_rust::call::{answer_may_stand_in_for_request, incoming_call_is_video, TakenCalls};
use zalo_rust::call_card::{own_hangup_text, parse_call_log, CallCardView, CallLogSource, CallOutcome};

fn card(text: &str, is_outgoing: bool) -> CallCardView {
    parse_call_log(&CallLogSource {
        id: "call_1",
        text,
        is_outgoing,
        ..Default::default()
    })
    .expect("call card")
}

#[track_caller]
fn check(text: &str, outgoing: bool, outcome: CallOutcome, title: &str, subtitle: &str) {
    let c = card(text, outgoing);
    assert_eq!(c.outcome, outcome, "{text}");
    assert_eq!(c.title, title, "{text}");
    assert_eq!(c.subtitle("14:30"), subtitle, "{text}");
}

#[test]
fn incoming_outcomes() {
    use CallOutcome::{Ended, Missed, NotConnected};
    check("Bạn bị nhỡ", false, Missed, "Cuộc gọi nhỡ", "Thoại · 14:30");
    check("📹 Cuộc gọi video đến (0s) — Bạn bị nhỡ", false, Missed, "Cuộc gọi nhỡ", "Video · 14:30");
    check("📞 Cuộc gọi đến (204s)", false, Ended, "Cuộc gọi thoại đến", "3 phút 24 giây · 14:30");
    check("📞 Cuộc gọi thoại đến (0s) — Bạn đã từ chối", false, NotConnected, "Bạn đã từ chối", "Thoại đến · 14:30");
}

/// Only a call that took place is told as an event; the others offer to call again.
#[test]
fn an_ended_call_reads_as_an_event() {
    let text = |text: &str, outgoing| card(text, outgoing).event_text();
    let long = text("📹 Cuộc gọi video đến (5071s)", false);
    assert_eq!(long.as_deref(), Some("Cuộc gọi video đến đã kết thúc: 1 giờ 24 phút"));
    assert_eq!(text("📞 Cuộc gọi đi", true).as_deref(), Some("Cuộc gọi thoại đi đã kết thúc"));
    assert_eq!(text("📞 Cuộc gọi nhỡ", false), None);
    assert_eq!(text("📞 Cuộc gọi đi (0s) — Bạn đã hủy", true), None);
}

/// The call engine writes its notices as our own messages, so the text decides the direction.
#[test]
fn engine_notices_for_incoming_calls_are_not_shown_as_outgoing() {
    use CallOutcome::{Ended, Missed, NotConnected};
    check("📞 Cuộc gọi nhỡ", true, Missed, "Cuộc gọi nhỡ", "Thoại · 14:30");
    check("📹 Cuộc gọi video nhỡ", true, Missed, "Cuộc gọi nhỡ", "Video · 14:30");
    check("📞 Cuộc gọi đến (Đã từ chối)", true, NotConnected, "Bạn đã từ chối", "Thoại đến · 14:30");
    check("📞 Cuộc gọi đến (45s)", true, Ended, "Cuộc gọi thoại đến", "45 giây · 14:30");
}

#[test]
fn outgoing_outcomes() {
    use CallOutcome::{Ended, NotConnected};
    check("📞 Cuộc gọi thoại đi", true, Ended, "Cuộc gọi thoại đi", "Đã kết thúc · 14:30");
    check("📹 Cuộc gọi video đi (4325s)", true, Ended, "Cuộc gọi video đi", "1 giờ 12 phút · 14:30");
    check("📞 Cuộc gọi đi (0s)", true, NotConnected, "Không nghe máy", "Thoại đi · 14:30");
    check("📞 Cuộc gọi đi (0s) — Người nhận không trả lời cuộc gọi", true, NotConnected, "Không nghe máy", "Thoại đi · 14:30");
    check("📹 Cuộc gọi video đi (0s) — Người nhận từ chối", true, NotConnected, "Người nhận từ chối", "Video đi · 14:30");
    check("Bạn đã hủy", true, NotConnected, "Bạn đã hủy", "Thoại đi · 14:30");
}

#[test]
fn hanging_up_before_the_answer_is_a_cancellation() {
    use CallOutcome::{Ended, NotConnected};
    check(&own_hangup_text(true, false, false, 0), true, NotConnected, "Bạn đã hủy", "Thoại đi · 14:30");
    check(&own_hangup_text(true, true, false, 0), true, NotConnected, "Bạn đã hủy", "Video đi · 14:30");
    check(&own_hangup_text(true, false, true, 65), true, Ended, "Cuộc gọi thoại đi", "1 phút 5 giây · 14:30");
    check(&own_hangup_text(false, true, true, 9), true, Ended, "Cuộc gọi video đến", "9 giây · 14:30");
}

#[test]
fn unknown_failure_keeps_its_full_reason() {
    let c = card("📞 Cuộc gọi đi (0s) — Lỗi máy chủ video (Mã 114)", true);
    assert_eq!(c.title, "Cuộc gọi không thành");
    assert_eq!(c.detail.as_deref(), Some("Lỗi máy chủ video (Mã 114)"));
    assert!(!c.is_video, "a reason must not turn a voice call into a video call");
}

#[test]
fn legacy_voice_or_video_text_is_not_claimed_to_be_video() {
    assert!(!card("📞 Cuộc gọi thoại/video", true).is_video);
}

#[test]
fn ordinary_messages_are_not_call_cards() {
    let src = CallLogSource { id: "123", text: "Tối gọi video nhé", ..Default::default() };
    assert_eq!(parse_call_log(&src), None);
}

/// Every client lists its video codec in `extendData`, even for a voice call.
#[test]
fn voice_invite_with_video_codec_list_stays_a_voice_call() {
    let ext = json!({"callType": 0, "video": {"codec": [{"name": "h264", "payload": 97}]}});
    let media = json!({"zrtc_config": {"callType": 1, "video": {"enable": 1}}});
    assert!(!incoming_call_is_video("request", &Value::Null, &media, &ext));
    assert!(!incoming_call_is_video("request", &json!({"callType": 1}), &Value::Null, &ext));

    let codec_only = json!({"video": {"codec": []}});
    assert!(!incoming_call_is_video("request", &Value::Null, &Value::Null, &codec_only));
}

/// The invite we send ourselves must be read back as the kind it was built for.
#[test]
fn own_invites_round_trip() {
    for is_video in [false, true] {
        let ext = zalo_rust::call::build_callee_extend_data("1.2.3.4:5", "1.2.3.4:6", is_video, Some(5000), None);
        let ext: Value = serde_json::from_str(ext.trim()).expect("extendData");
        assert!(ext.get("video").is_some());
        assert_eq!(incoming_call_is_video("request", &Value::Null, &Value::Null, &ext), is_video);
    }
}

#[test]
fn video_invites_are_still_video() {
    let none = Value::Null;
    assert!(incoming_call_is_video("request", &json!({"callType": 3}), &none, &none));
    assert!(incoming_call_is_video("group_request", &json!({"callType": 6}), &none, &none));
    assert!(incoming_call_is_video("group_request", &json!({"callType": 1}), &none, &none));
    assert!(incoming_call_is_video("request", &none, &none, &json!({"callType": 1})));
    assert!(incoming_call_is_video("request", &json!({"video": {"enable": 1}}), &none, &none));
}

/// Capture 2026-12-23 (docs/re-notes/07_voip_log.md §7): the phone answers, this client gets
/// `answer status=3` twice. The first copy stops the ringing; the second one used to be turned
/// back into a `request`, so the call rang again here and was logged as missed when it ended.
#[test]
fn duplicate_answer_does_not_ring_again_for_a_closed_call() {
    // No call tracked yet and never seen: the answer may replace a lost request.
    assert!(answer_may_stand_in_for_request(597_592_736, false, true, 3, true));
    assert!(answer_may_stand_in_for_request(597_592_736, false, true, 5, false));
    // Same event after the call was dismissed or cancelled.
    assert!(!answer_may_stand_in_for_request(597_592_736, true, true, 3, true));
    assert!(!answer_may_stand_in_for_request(597_592_736, true, true, 5, false));
    // Unchanged guards.
    assert!(!answer_may_stand_in_for_request(0, false, true, 3, true));
    assert!(!answer_may_stand_in_for_request(597_592_736, false, false, 3, true));
    assert!(!answer_may_stand_in_for_request(597_592_736, false, true, 3, false));
}

#[test]
fn closed_calls_are_remembered_and_checked() {
    let call = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/call.rs"),
    )
    .expect("src/call.rs");
    assert_eq!(call.matches("dismissed_by_peer.insert(ev_call_id)").count(), 3, "dismiss + answer_ack + cancel/end");
    assert_eq!(call.matches("dismissed_by_peer.contains(&ev_call_id)").count(), 2, "answer + request");
}

/// Card of the line the server writes into the chat after a call.
fn server_card(from: &str, action: &str, about: &str, params: Value) -> CallCardView {
    let to = if from == "0" { "11" } else { "0" };
    let line = json!({
        "msgId": "9001", "cliMsgId": "5", "msgType": "chat.recommended", "ts": "1766900000000",
        "uidFrom": from, "idTo": to, "dName": "An",
        "content": {"title": "sendBubbleMessage", "description": about, "href": "", "thumb": "",
                    "action": action, "params": params},
    });
    let mut threads = Vec::new();
    zalo_rust::chat::merge_previews_for_account(&mut threads, &json!({"msgs": [line]}), Some("22"));
    let message = &threads[0].messages[0];
    parse_call_log(&CallLogSource { id: &message.id, text: &message.text, is_outgoing: message.is_outgoing, ..Default::default() })
        .expect("call card")
}

#[test]
fn a_call_answered_on_the_phone_is_not_shown_as_missed() {
    for params in [json!("{\"duration\":125,\"calltype\":0,\"isCaller\":0}"), json!({"duration": 125, "calltype": 0})] {
        for about in ["Cuộc gọi", "Cuộc gọi thoại", ""] {
            let card = server_card("11", "recommened.calltime", about, params.clone());
            assert_eq!((card.outcome, card.secs, card.is_incoming), (CallOutcome::Ended, Some(125), true), "{about}");
        }
    }
    let unknown = server_card("11", "recommened.calltime", "Cuộc gọi", json!(""));
    assert_eq!(unknown.outcome, CallOutcome::Ended, "a talk of unknown length");
    let video = server_card("11", "recommened.calltime", "Cuộc gọi", json!("{\"duration\":9,\"calltype\":1}"));
    assert!(video.is_video);
    let own = server_card("0", "recommened.calltime", "Cuộc gọi", json!("{\"duration\":125,\"isCaller\":1}"));
    assert_eq!((own.outcome, own.is_incoming), (CallOutcome::Ended, false));
}

#[test]
fn a_call_nobody_took_is_still_missed() {
    for about in ["Cuộc gọi", ""] {
        let card = server_card("11", "recommened.misscall", about, json!("{\"duration\":0,\"reason\":2}"));
        assert_eq!((card.outcome, card.is_incoming), (CallOutcome::Missed, true));
    }
}

/// `cancel` and `answer` come in either order when the phone takes the call.
#[tokio::test(start_paused = true)]
async fn a_cancel_waits_for_the_news_of_a_pick_up() {
    let grace = Duration::from_secs(3);
    let taken = TakenCalls::default();
    taken.note(1, Some(3));
    assert!(!taken.is_missed(1, grace).await, "answer first");
    let late = taken.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(170)).await;
        late.note(2, Some(3));
        late.note(3, None);
        late.note(4, Some(5));
    });
    let (answer, ack, benign) = tokio::join!(taken.is_missed(2, grace), taken.is_missed(3, grace), taken.is_missed(4, grace));
    assert_eq!((answer, ack), (false, false), "cancel first");
    assert!(benign, "status 5 comes with every call");
    assert!(taken.is_missed(5, grace).await);
}
