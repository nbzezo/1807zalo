//! P7 round 3: conversation settings (pin, unread mark, hide, delete, leave group, mute,
//! archived chats, settings update) build requests and open responses through the shared call.
//! The failover variants keep the old `path?common&params=` text byte for byte. No network.

use zalo_rust::api_call::{encoded_get_path, encoded_post_path};

#[test]
fn failover_paths_match_the_hand_built_ones() {
    let (common, enc) = ("zpw_ver=1&zpw_type=30", "AbC%2B%3D");
    assert_eq!(
        encoded_get_path("/api/social/profile/getmute", common, enc, ""),
        format!("/api/social/profile/getmute?{common}&params={enc}")
    );
    assert_eq!(
        encoded_get_path("/api/archivedchat/list", common, enc, ""),
        format!("/api/archivedchat/list?{common}&params={enc}")
    );
    assert_eq!(encoded_post_path("/api/archivedchat/update", common), format!("/api/archivedchat/update?{common}"));
    assert_eq!(encoded_post_path("/api/social/profile/setmute", common), format!("/api/social/profile/setmute?{common}"));
}

#[test]
fn the_conversation_group_uses_the_shared_call() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/chat.rs"))
        .unwrap_or_default()
        .replace("\r\n", "\n");
    let groups: [(&str, &[&str]); 11] = [
        ("pub async fn update_pinned_conversation", &[".call_post_payload("]),
        ("pub async fn set_unread_mark", &[".call_post_payload("]),
        ("pub async fn set_hidden_conversation", &[".call_post_payload("]),
        ("pub async fn delete_conversation", &[".call_post_payload("]),
        ("pub async fn leave_group", &[".call_post_payload("]),
        ("pub async fn invite_to_group", &[".call_post_payload("]),
        ("pub async fn set_mute_conversation", &[".call_post_payload_at(\"profile\""]),
        ("pub async fn get_mute_conversations", &[".call_get_payload_at(\"profile\""]),
        ("pub async fn get_archived_chat_list", &[".call_get_payload_at(\"label\""]),
        ("pub async fn update_archived_chat_list", &[".call_post_payload_at(\"label\""]),
        ("pub async fn update_archived_chat_status", &[".call_get_payload_at(\"wpa_chat\""]),
    ];
    for (name, needles) in groups {
        let at = src.find(name).unwrap_or_else(|| panic!("{name}"));
        let rest = &src[at..];
        let body = &rest[..rest.find("\n}\n").unwrap_or(rest.len())];
        assert!(!body.contains("maybe_decrypt(") && !body.contains("encoded_params("), "{name}");
        for needle in needles {
            assert!(body.contains(needle), "{name} lacks {needle}");
        }
    }
    let delete = &src[src.find("pub async fn delete_conversation").unwrap_or(0)..];
    let delete = &delete[..delete.find("\n}\n").unwrap_or(delete.len())];
    assert_eq!(delete.matches(".call_post_payload(").count(), 2, "group and 1-1 branches");
}
