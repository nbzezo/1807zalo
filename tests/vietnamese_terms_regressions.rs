//! U10: user-facing labels say things in Vietnamese instead of internal English terms.

fn src(path: &str) -> String {
    std::fs::read_to_string(format!("{}/{path}", env!("CARGO_MANIFEST_DIR"))).unwrap_or_default().replace("\r\n", "\n")
}

#[test]
fn labels_do_not_use_internal_english_terms() {
    let files = ["src/gui/workspace.rs", "src/ui_core/navigation.rs", "src/gui/modals.rs", "src/app_core/model/group_workspace.rs"];
    let banned = ["vào folder", "khỏi folder", "Chat Folders\"", "\"LLM đọc ảnh/file\"", "Info Drawer\"", "Cmd 50001)\""];
    for file in files {
        let text = src(file);
        assert!(!text.is_empty(), "{file} not read");
        for term in banned {
            assert!(!text.contains(term), "{file} still shows {term:?}");
        }
    }
}

#[test]
fn renamed_labels_are_present() {
    let ws = src("src/gui/workspace.rs");
    assert!(ws.contains("Thêm vào thư mục hội thoại"));
    assert!(src("src/app_core/model/group_workspace.rs").contains("Cho AI đọc ảnh và tệp"));
    assert!(src("src/ui_core/navigation.rs").contains("bảng thông tin"));
}
