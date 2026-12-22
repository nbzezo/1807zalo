//! Adding friends to a group: request body, answer parsing and the picker list. No network.

use std::collections::HashSet;

use serde_json::json;
use zalo_rust::chat::{SidebarMember, Thread};
use zalo_rust::group_invite::{candidates, classify, invite_body, member_ids, rejected_members};

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| (*id).to_string()).collect()
}

fn thread(id: &str, name: &str, is_group: bool) -> Thread {
    serde_json::from_value(json!({
        "id": id, "name": name, "preview": "", "time": "", "avatar": null, "is_group": is_group, "messages": []
    }))
    .unwrap_or_else(|e| panic!("thread fixture: {e}"))
}

#[test]
fn body_matches_the_zalo_pc_request() {
    let body = invite_body("g123", &ids(&["7", " 8 ", "7", ""]), "imei-test");
    assert_eq!(
        body,
        Some(json!({"grid": "123", "members": ["7", "8"], "memberTypes": [-1, -1], "imei": "imei-test", "clientLang": "vi"}))
    );
    assert_eq!(invite_body("g123", &ids(&[" "]), "i"), None);
    assert_eq!(invite_body("g", &ids(&["7"]), "i"), None);
}

#[test]
fn refused_people_are_read_from_wrapped_and_bare_answers() {
    let data = json!({"errorMembers": ["7", 8, "9"], "error_data": {"188": ["7"], "269": ["8"]}});
    let expected = vec![
        ("7".to_string(), "188".to_string()),
        ("8".to_string(), "269".to_string()),
        ("9".to_string(), String::new()),
    ];
    assert_eq!(rejected_members(&data), expected);
    assert_eq!(rejected_members(&json!({"error_code": 0, "data": data})), expected);
    for odd in [json!(null), json!({"data": null}), json!({"errorMembers": "x", "error_data": []})] {
        assert!(rejected_members(&odd).is_empty(), "{odd}");
    }
}

#[test]
fn only_people_read_back_in_the_group_count_as_added() {
    let members = member_ids(&json!({"memVerList": ["1_0", "7_3", ""]}));
    let refused = vec![("8".to_string(), "188".to_string())];
    let outcome = classify(&ids(&["7", "8", "9"]), &refused, Some(&members));
    assert_eq!(outcome.added, ids(&["7"]));
    assert_eq!(outcome.rejected, refused);
    assert_eq!(outcome.unconfirmed, ids(&["9"]));
    let text = outcome.summary(|id| format!("N{id}"));
    assert_eq!(
        text,
        "Đã thêm vào nhóm: N7. Đã gửi yêu cầu, chưa thấy trong nhóm (có thể đang chờ duyệt): N9. Không thêm được: N8 (mã 188)."
    );
    assert!(classify(&ids(&["7"]), &[], None).added.is_empty(), "an unread list proves nothing");
}

#[test]
fn picker_offers_only_friends_outside_the_group() {
    let threads = vec![
        thread("1", "Tôi", false),
        thread("2", "Dũng", false),
        thread("3", "Ánh", false),
        thread("4", "Người lạ", false),
        thread("5", "Bình", false),
        thread("6", "Cloud của tôi", false),
        thread("g9", "Nhóm", true),
    ];
    let friends: HashSet<String> = ids(&["1", "2", "3", "5", "6", "g9"]).into_iter().collect();
    let members = vec![SidebarMember { id: "5".into(), name: "Bình".into(), ..Default::default() }];
    let names = |query: &str| -> Vec<String> {
        candidates(&threads, &friends, &members, "1", "6", query).into_iter().map(|c| c.name).collect()
    };
    assert_eq!(names(""), ids(&["Ánh", "Dũng"]));
    assert_eq!(names("dung"), ids(&["Dũng"]));
    assert!(names("người").is_empty());
}
