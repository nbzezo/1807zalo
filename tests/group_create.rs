//! Creating a group and renaming one for all its members: request bodies and the answer. No network.

use serde_json::json;
use zalo_rust::group_create::{create_body, created_group, rename_body, CreatedGroup};

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| (*id).to_string()).collect()
}

#[test]
fn a_new_group_is_asked_for_with_its_name_and_people() {
    let body = create_body("  Đi chơi ", &ids(&["7", " 8 ", "7", ""]), "imei-test", 1_700);
    let expected = json!({
        "clientId": 1_700, "gname": "Đi chơi", "gdesc": null, "members": ["7", "8"], "membersTypes": [-1, -1],
        "nameChanged": 1, "createLink": 1, "clientLang": "vi", "imei": "imei-test", "zsource": 601
    });
    assert_eq!(body, Some(expected));
    assert_eq!(create_body(" ", &ids(&["7"]), "i", 1), None);
    assert_eq!(create_body("A", &ids(&[" "]), "i", 1), None);
}

#[test]
fn the_new_group_is_read_from_wrapped_and_bare_answers() {
    let data = json!({"groupId": "123", "groupType": 1, "sucessMembers": ["7"], "errorMembers": ["8"],
        "error_data": {"188": ["8"]}});
    let group = CreatedGroup { id: "123".into(), name: "A".into(), rejected: vec![("8".into(), "188".into())] };
    assert_eq!(created_group(&data, " A "), Some(group.clone()));
    assert_eq!(created_group(&json!({"error_code": 0, "data": data}), "A"), Some(group));
    assert_eq!(created_group(&json!({"groupId": 123}), "A").map(|group| group.id), Some("123".into()));
    for odd in [json!(null), json!({"data": "xyz"}), json!({"groupId": ""}), json!({"groupId": "0"})] {
        assert_eq!(created_group(&odd, "A"), None, "{odd}");
    }
}

#[test]
fn a_rename_names_the_group_as_the_server_knows_it() {
    let body = rename_body("g123", " Gia đình ", "imei-test");
    assert_eq!(body, Some(json!({"grid": "123", "gname": "Gia đình", "imei": "imei-test"})));
    assert_eq!(rename_body("g123", "  ", "i"), None);
    assert_eq!(rename_body("", "A", "i"), None);
}
