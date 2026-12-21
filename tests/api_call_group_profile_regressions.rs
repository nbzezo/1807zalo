//! P7f: group and profile reads (group list, group info, member mini profiles, cloud messages,
//! account settings) build requests and open responses through the shared call. Request text
//! stays byte for byte. A body that does not decrypt is an error, which every caller skips without
//! touching what it already has, instead of an empty answer read as "nothing there". No network.

use zalo_rust::api_call::{encoded_get_url, encoded_post_url, unencoded_get_path, unencoded_get_url};

#[test]
fn group_profile_paths_match_the_hand_built_ones() {
    let (common, params) = ("zpw_ver=1&zpw_type=30", "AbC%2B%3D");
    let group = "https://tt-group-wpa.chat.zalo.me/";
    let profile = "https://tt-profile-wpa.chat.zalo.me";
    assert_eq!(
        encoded_post_url(group, "/api/group/getmg-v2", common),
        format!("{}/api/group/getmg-v2?{}", group, common)
    );
    assert_eq!(
        encoded_post_url(profile, "/api/social/group/members", common),
        format!("{}/api/social/group/members?{}", profile, common)
    );
    let cloud = "https://tt-group-cm.api.zaloapp.com/";
    for ep in ["/api/cm/getoldv2", "/api/cm/getrecentv2"] {
        assert_eq!(
            encoded_get_url(cloud.trim_end_matches('/'), ep, common, params, "&nretry=0"),
            format!("{}{ep}?{}&params={params}&nretry=0", cloud.trim_end_matches('/'), common)
        );
    }
    assert_eq!(
        unencoded_get_url(group, "/api/group/getlg/v4", common),
        format!("{}/api/group/getlg/v4?{}", group, common)
    );
    assert_eq!(unencoded_get_path("/api/setting/me", common), format!("/api/setting/me?{}", common));
}

fn body_of<'a>(src: &'a str, name: &str) -> &'a str {
    let at = src.find(name).unwrap_or_else(|| panic!("{name}"));
    let rest = &src[at..];
    &rest[..rest.find("\n}\n").unwrap_or(rest.len())]
}

#[test]
fn the_group_profile_reads_use_the_shared_call() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/chat.rs"))
        .unwrap_or_default()
        .replace("\r\n", "\n");
    let groups: [(&str, &str); 5] = [
        ("pub async fn fetch_group_profiles(", ".call_post_payload(&s.domains.group, \"/api/group/getmg-v2\", &body)"),
        ("pub async fn get_groups(", ".call_get_no_params(&s.domains.group, \"/api/group/getlg/v4\")"),
        ("pub async fn get_mini_profiles(", ".call_post_payload(&s.domains.profile, \"/api/social/group/members\", &body)"),
        ("pub async fn get_cloud_messages(", ".call_get_payload(host.trim_end_matches('/'), ep, &body, \"&nretry=0\")"),
        ("pub async fn get_user_settings(", ".call_get_no_params_at(\"wpa_chat\", \"/api/setting/me\")"),
    ];
    for (name, call) in groups {
        let body = body_of(&src, name);
        assert!(!body.contains("maybe_decrypt(") && !body.contains("encoded_params("), "{name}");
        assert!(!body.contains("s.get(") && !body.contains(".post_form(") && !body.contains(".get_endpoint("), "{name}");
        assert_eq!(body.matches(call).count(), 1, "{name} must use {call}");
    }
}
