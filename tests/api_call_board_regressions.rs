//! P7e: the board group (pinned board list, pin and unpin a message, poll detail and vote) builds
//! requests through the shared call. Request text stays byte for byte. Pinning creates a board
//! topic, so it keeps the old answer for a body that does not decrypt (the raw envelope): an error
//! there would invite a second pin. No network.

use zalo_rust::api_call::{encoded_get_path, encoded_get_url, encoded_post_url};
use zalo_rust::endpoints::{FRIEND_BOARD, GROUP_BOARD};

#[test]
fn board_paths_match_the_hand_built_ones() {
    let (common, params) = ("zpw_ver=1&zpw_type=30", "AbC%2B%3D");
    for (base, path) in [
        (GROUP_BOARD, "/api/board/pin/list"),
        (GROUP_BOARD, "/api/board/list"),
        (FRIEND_BOARD, "/api/friendboard/list"),
        (GROUP_BOARD, "/api/board/oneone/list"),
        (FRIEND_BOARD, "/api/friendboard/create"),
        (GROUP_BOARD, "/api/board/multi_unpin"),
        (FRIEND_BOARD, "/api/friendboard/multi_unpin"),
    ] {
        assert_eq!(
            encoded_get_url(base, path, common, params, ""),
            format!("{}{path}?{}&params={params}", base, common)
        );
    }
    assert_eq!(
        encoded_post_url(GROUP_BOARD, "/api/board/topic/createv2", common),
        format!("{}/api/board/topic/createv2?{}", GROUP_BOARD, common)
    );
    for path in ["/api/poll/detail", "/api/poll/vote"] {
        assert_eq!(encoded_get_path(path, common, params, ""), format!("{path}?{}&params={params}", common));
    }
}

fn body_of<'a>(src: &'a str, name: &str) -> &'a str {
    let at = src.find(name).unwrap_or_else(|| panic!("{name}"));
    let rest = &src[at..];
    &rest[..rest.find("\n}\n").unwrap_or(rest.len())]
}

#[test]
fn the_board_group_uses_the_shared_call() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/chat.rs"))
        .unwrap_or_default()
        .replace("\r\n", "\n");
    let groups: [(&str, &[(&str, usize)]); 6] = [
        ("pub async fn get_poll_detail(", &[(".call_get_payload_at(\"group_poll\", \"/api/poll/detail\"", 1)]),
        ("pub async fn vote_poll(", &[(".call_get_payload_at(\"group_poll\", \"/api/poll/vote\"", 1)]),
        (
            "pub async fn pin_message(",
            &[
                (".call_post_sent(crate::endpoints::GROUP_BOARD, \"/api/board/topic/createv2\", &body)", 1),
                (".call_get_sent(crate::endpoints::FRIEND_BOARD, \"/api/friendboard/create\", &body, \"\")", 1),
                (".call_get_payload", 0),
                (".call_post_payload", 0),
            ],
        ),
        (
            "pub async fn unpin_message(",
            &[
                ("(crate::endpoints::GROUP_BOARD, \"/api/board/multi_unpin\")", 1),
                ("(crate::endpoints::FRIEND_BOARD, \"/api/friendboard/multi_unpin\")", 1),
                (".call_get_payload(base, path, &body, \"\")", 1),
            ],
        ),
        ("async fn board_get_json(", &[(".call_get_payload(base, path, body, \"\")", 1)]),
        (
            "pub async fn list_board_topics(",
            &[
                ("board_get_json(", 4),
                ("board_get_json(s, crate::endpoints::GROUP_BOARD, \"/api/board/pin/list\", &body)", 1),
                ("board_get_json(s, crate::endpoints::GROUP_BOARD, \"/api/board/list\", &body)", 1),
                ("board_get_json(s, crate::endpoints::FRIEND_BOARD, \"/api/friendboard/list\", &body)", 1),
                ("board_get_json(s, crate::endpoints::GROUP_BOARD, \"/api/board/oneone/list\", &body)", 1),
            ],
        ),
    ];
    for (name, needles) in groups {
        let body = body_of(&src, name);
        assert!(!body.contains("maybe_decrypt(") && !body.contains("encoded_params("), "{name}");
        assert!(!body.contains("s.get(") && !body.contains(".post_form(") && !body.contains(".get_endpoint("), "{name}");
        for (needle, count) in needles.iter() {
            assert_eq!(body.matches(needle).count(), *count, "{name}: {needle}");
        }
    }
    assert!(!src.contains("async fn board_post_json("), "unused helper with #[allow(dead_code)] is gone");
}
