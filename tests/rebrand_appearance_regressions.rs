//! Regressions for the 1807zalo rename, the system font default, conversation density and
//! the responsive list/tab layout rules.

use std::path::{Path, PathBuf};
use zalo_rust::data_dir::{migrate_renamed_app_dir, APP_DIR_NAME, LEGACY_APP_DIR_NAME};
use zalo_rust::ui_core::appearance::migrate_font_choice;
use zalo_rust::ui_core::tab_bar::{tab_label_mode, TabLabelMode, TAB_ICON_W};
use zalo_rust::ui_core::workspace_layout::{
    reading_column_width, list_pane_for_width, ListPane, MIN_DETAIL_WIDTH, MIN_LIST_WIDTH,
};
use zalo_rust::ui_core::appearance::{ConversationDensity, DEFAULT_FONT_CHOICE};
use zalo_rust::system_font::{
    chosen_font, ChosenFont,
    known_windows_font_files, parse_fc_match_file, parse_gsettings_font_family,
    pick_registry_font_files, registry_value_face_index, resolve_registry_font_path,
};

#[test]
fn app_dir_names_follow_the_rename() {
    assert_eq!(APP_DIR_NAME, "1807zalo");
    assert_eq!(LEGACY_APP_DIR_NAME, "ctdozlite");
}

#[test]
fn rename_migration_moves_legacy_data_into_the_new_folder() {
    let root = tempfile::tempdir().unwrap();
    let legacy = root.path().join(LEGACY_APP_DIR_NAME);
    let target = root.path().join(APP_DIR_NAME);
    std::fs::create_dir_all(legacy.join("accounts/123")).unwrap();
    std::fs::write(legacy.join("zalo_history.db"), b"db").unwrap();
    std::fs::write(legacy.join("accounts/123/session.json"), b"{}").unwrap();

    assert!(migrate_renamed_app_dir(&target, &legacy).unwrap());
    assert_eq!(std::fs::read(target.join("zalo_history.db")).unwrap(), b"db");
    assert!(target.join("accounts/123/session.json").is_file());
    assert!(!legacy.exists());
}

#[test]
fn rename_migration_never_overwrites_a_used_target() {
    let root = tempfile::tempdir().unwrap();
    let legacy = root.path().join(LEGACY_APP_DIR_NAME);
    let target = root.path().join(APP_DIR_NAME);
    std::fs::create_dir_all(&legacy).unwrap();
    std::fs::write(legacy.join("zalo_history.db"), b"old").unwrap();
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("app_settings.json"), b"new").unwrap();

    assert!(!migrate_renamed_app_dir(&target, &legacy).unwrap());
    assert_eq!(std::fs::read(legacy.join("zalo_history.db")).unwrap(), b"old");
    assert!(!target.join("zalo_history.db").exists());
}

#[test]
fn rename_migration_moves_into_an_empty_target_and_ignores_empty_legacy() {
    let root = tempfile::tempdir().unwrap();
    let legacy = root.path().join(LEGACY_APP_DIR_NAME);
    let target = root.path().join(APP_DIR_NAME);
    std::fs::create_dir_all(&target).unwrap();
    assert!(!migrate_renamed_app_dir(&target, &legacy).unwrap());

    std::fs::create_dir_all(&legacy).unwrap();
    std::fs::write(legacy.join("theme.json"), b"{}").unwrap();
    assert!(
        !migrate_renamed_app_dir(&target, &legacy).unwrap(),
        "a folder without session/history/accounts is not app data"
    );

    std::fs::write(legacy.join("session.json"), b"{}").unwrap();
    assert!(migrate_renamed_app_dir(&target, &legacy).unwrap());
    assert!(target.join("session.json").is_file());
}

#[test]
fn font_default_is_system_and_old_default_migrates_once() {
    assert_eq!(DEFAULT_FONT_CHOICE, "system");
    assert_eq!(migrate_font_choice("default", false), ("system".into(), true));
    assert_eq!(migrate_font_choice("", false), ("system".into(), true));
    assert_eq!(migrate_font_choice("arial", false), ("arial".into(), true));
    assert_eq!(
        migrate_font_choice("default", true),
        ("default".into(), true),
        "a user who picks the bundled font after migrating keeps it"
    );
}

#[test]
fn windows_registry_names_resolve_faces_and_collections() {
    assert_eq!(registry_value_face_index("Segoe UI (TrueType)", "Segoe UI"), Some(0));
    assert_eq!(registry_value_face_index("Segoe UI Bold (TrueType)", "Segoe UI"), None);
    assert_eq!(
        registry_value_face_index("Microsoft YaHei & Microsoft YaHei UI (TrueType)", "microsoft yahei ui"),
        Some(1)
    );
    assert_eq!(registry_value_face_index("Segoe UI (TrueType)", ""), None);

    let fonts = Path::new("C:/Windows/Fonts");
    assert_eq!(resolve_registry_font_path("segoeui.ttf", fonts), fonts.join("segoeui.ttf"));
    let entries = vec![
        ("Segoe UI (TrueType)".to_string(), "segoeui.ttf".to_string()),
        ("Segoe UI Semibold (TrueType)".to_string(), "seguisb.ttf".to_string()),
        ("Segoe UI Bold (TrueType)".to_string(), "segoeuib.ttf".to_string()),
    ];
    let files = pick_registry_font_files("Segoe UI", &entries, fonts).unwrap();
    assert_eq!(files.regular, fonts.join("segoeui.ttf"));
    assert_eq!(files.semibold, Some(fonts.join("seguisb.ttf")));
    assert!(pick_registry_font_files("Comic Sans MS", &entries, fonts).is_none());

    assert_eq!(known_windows_font_files("SEGOE UI"), Some(("segoeui.ttf", Some("seguisb.ttf"))));
    assert_eq!(known_windows_font_files("Unknown Face"), None);
}

#[test]
fn linux_font_settings_parse() {
    assert_eq!(parse_gsettings_font_family("'Cantarell 11'\n"), Some("Cantarell".into()));
    assert_eq!(parse_gsettings_font_family("'Ubuntu Sans 10.5'"), Some("Ubuntu Sans".into()));
    assert_eq!(parse_gsettings_font_family("'Noto Sans'"), Some("Noto Sans".into()));
    assert_eq!(parse_gsettings_font_family("''"), None);
    assert_eq!(
        parse_fc_match_file("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"),
        Some(PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"))
    );
    assert_eq!(parse_fc_match_file("DejaVuSans.ttf"), None);
    assert_eq!(parse_fc_match_file(""), None);
}

#[test]
fn density_levels_are_ordered_and_standard_keeps_the_original_layout() {
    let [compact, standard, comfortable] = ConversationDensity::ALL;
    assert_eq!(ConversationDensity::default(), standard);
    assert_eq!(standard.sidebar_row_height(false), 58.0);
    assert_eq!(standard.sidebar_row_height(true), 50.0);
    assert_eq!(standard.sidebar_avatar_radius(false), 22.0);
    assert_eq!(standard.sidebar_text_offset(), 0.0);
    assert_eq!(standard.message_gap(true, false), 6.0);
    assert_eq!(standard.message_gap(true, true), 10.0);
    assert_eq!(standard.message_gap(false, false), 16.0);
    assert_eq!(standard.bubble_padding(), (12.0, 7.0));

    for rail in [false, true] {
        assert!(compact.sidebar_row_height(rail) < standard.sidebar_row_height(rail));
        assert!(standard.sidebar_row_height(rail) < comfortable.sidebar_row_height(rail));
        assert!(compact.sidebar_avatar_radius(rail) < comfortable.sidebar_avatar_radius(rail));
        for level in ConversationDensity::ALL {
            assert!(
                level.sidebar_avatar_radius(rail) * 2.0 < level.sidebar_row_height(rail),
                "avatar must fit inside its row"
            );
        }
    }
    for same in [false, true] {
        for card in [false, true] {
            assert!(compact.message_gap(same, card) < comfortable.message_gap(same, card));
        }
    }
    for level in ConversationDensity::ALL {
        assert!(!level.label().is_empty());
        assert!(!level.description().is_empty());
    }
}

#[test]
fn density_serializes_as_snake_case() {
    assert_eq!(serde_json::to_string(&ConversationDensity::Comfortable).unwrap(), "\"comfortable\"");
    assert_eq!(
        serde_json::from_str::<ConversationDensity>("\"compact\"").unwrap(),
        ConversationDensity::Compact
    );
}

#[test]
fn list_pane_docks_shrinks_then_collapses() {
    assert_eq!(list_pane_for_width(1200.0, 292.0), ListPane::Docked(292.0));
    let medium = MIN_LIST_WIDTH + MIN_DETAIL_WIDTH + 40.0;
    match list_pane_for_width(medium, 292.0) {
        ListPane::Docked(w) => {
            assert!((MIN_LIST_WIDTH..=292.0).contains(&w));
            assert!(medium - w >= MIN_DETAIL_WIDTH - 0.01);
        }
        ListPane::Collapsed => panic!("medium windows keep a docked list"),
    }
    assert_eq!(list_pane_for_width(480.0, 292.0), ListPane::Collapsed);
    assert_eq!(list_pane_for_width(0.0, 292.0), ListPane::Collapsed);
    assert_eq!(list_pane_for_width(f32::NAN, 292.0), ListPane::Collapsed);
}

#[test]
fn reading_column_never_exceeds_the_available_width() {
    for avail in [120.0_f32, 260.0, 400.0, 700.0, 1400.0] {
        let w = reading_column_width(avail, 24.0, 680.0);
        assert!(w <= avail, "column {w} wider than {avail}");
        assert!(w <= 680.0);
        assert!(w > 0.0);
    }
    assert_eq!(reading_column_width(1400.0, 24.0, 680.0), 680.0);
}

#[test]
fn tab_labels_fold_to_icons_before_overflowing() {
    let widths = [110.0, 150.0, 220.0];
    let full: f32 = widths.iter().sum::<f32>() + 16.0;
    assert_eq!(tab_label_mode(full, &widths, 0), TabLabelMode::Full);
    assert_eq!(tab_label_mode(full - 1.0, &widths, 0), TabLabelMode::ActiveOnly);
    assert_eq!(tab_label_mode(110.0 + TAB_ICON_W * 2.0 + 16.0, &widths, 0), TabLabelMode::ActiveOnly);
    assert_eq!(tab_label_mode(100.0, &widths, 2), TabLabelMode::IconsOnly);
    assert_eq!(tab_label_mode(10.0, &[], 0), TabLabelMode::Full);
}

#[test]
fn a_stored_font_choice_resolves_to_a_typeface() {
    assert_eq!(chosen_font("default"), ChosenFont::BeVietnam);
    assert_eq!(chosen_font("  "), ChosenFont::BeVietnam);
    assert_eq!(chosen_font("Open_Sans"), ChosenFont::OpenSans);
    assert_eq!(chosen_font("/no/such/font.ttf"), ChosenFont::BeVietnam);
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/src/assets/fonts/OpenSans-Regular.ttf");
    let ChosenFont::Files { regular, semibold } = chosen_font(&format!(" {file} ")) else {
        panic!("an existing font file must be used");
    };
    assert_eq!((regular.path.as_path(), regular.index, semibold), (Path::new(file), 0, None));
}
