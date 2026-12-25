#[path = "../src/ui_core/thread_visibility.rs"]
mod thread_visibility;

use thread_visibility::show_in_middle_list;

#[test]
fn cloud_is_hidden_until_searching() {
    assert!(!show_in_middle_list(
        "cloud-account-a",
        "cloud-account-a",
        false
    ));
    assert!(show_in_middle_list(
        "cloud-account-a",
        "cloud-account-a",
        true
    ));
}

#[test]
fn unknown_cloud_id_never_hides_a_row() {
    for thread_id in ["", "Cloud của tôi", "contact"] {
        assert!(show_in_middle_list(thread_id, "", false));
    }
}

#[test]
fn account_change_uses_only_current_cloud_id() {
    assert!(show_in_middle_list(
        "cloud-account-a",
        "cloud-account-b",
        false
    ));
    assert!(!show_in_middle_list(
        "cloud-account-b",
        "cloud-account-b",
        false
    ));
    assert!(show_in_middle_list(
        "Cloud của tôi",
        "cloud-account-b",
        false
    ));
}

#[test]
fn cloud_only_pin_has_zero_visible_pins_without_mutating_saved_pins() {
    let saved_pins = ["cloud-account-a"];
    let visible = saved_pins
        .iter()
        .filter(|id| show_in_middle_list(id, "cloud-account-a", false))
        .count();
    assert_eq!(visible, 0);
    assert_eq!(saved_pins, ["cloud-account-a"]);
}
