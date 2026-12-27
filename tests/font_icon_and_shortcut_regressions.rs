//! Icon-font shadowing (system fonts with their own Private Use Area glyphs) and the
//! legacy `ctdozlite` shortcut migration plan. Bundled fonts and temp dirs only.

use std::collections::BTreeMap;
use zalo_rust::legacy_shortcuts::{
    empty_legacy_group_dir, encode_moves, plan_legacy_shortcut_moves, ShortcutMove, ShortcutRoots,
};
use zalo_rust::system_font::{emoji_font_by_name, rebuild_with_cmap, renamed, without_private_use_glyphs};

const BE_VIETNAM: &[u8] = include_bytes!("../src/assets/fonts/BeVietnamPro-Regular.ttf");
const REFRESH_ICON: u32 = 0xE145;

fn glyph(data: &[u8], cp: u32) -> Option<u16> {
    let face = ttf_parser::Face::parse(data, 0).ok()?;
    face.glyph_index(char::from_u32(cp)?).map(|g| g.0)
}

/// Be Vietnam Pro plus a fake PUA glyph at the Lucide refresh code point, like Inter ships.
fn font_with_private_use_glyph() -> (Vec<u8>, u16) {
    let face = ttf_parser::Face::parse(BE_VIETNAM, 0).expect("bundled font parses");
    let mut mapping = BTreeMap::new();
    for cp in (0x20u32..0x7F).chain([0x1EA0, 0x1EA1, 0x0110, 0x0111]) {
        if let Some(g) = char::from_u32(cp).and_then(|c| face.glyph_index(c)) {
            mapping.insert(cp, g.0);
        }
    }
    let seven = mapping[&u32::from('7')];
    mapping.insert(REFRESH_ICON, seven);
    let font = rebuild_with_cmap(BE_VIETNAM, 0, &mapping).expect("rebuild");
    (font, seven)
}

#[test]
fn private_use_glyphs_are_dropped_and_text_glyphs_kept() {
    let (font, seven) = font_with_private_use_glyph();
    assert_eq!(glyph(&font, REFRESH_ICON), Some(seven), "fixture must shadow the icon");

    let stripped = without_private_use_glyphs(&font, 0).expect("font with PUA is rebuilt");
    assert_eq!(glyph(&stripped, REFRESH_ICON), None, "icon code point must fall through");
    for cp in [u32::from('A'), u32::from('7'), 0x1EA1, 0x0111] {
        assert_eq!(glyph(&stripped, cp), glyph(&font, cp), "U+{cp:04X} must keep its glyph");
    }
    let before = ttf_parser::Face::parse(&font, 0).expect("parse");
    let after = ttf_parser::Face::parse(&stripped, 0).expect("parse");
    assert_eq!(before.number_of_glyphs(), after.number_of_glyphs());
    assert_eq!(before.ascender(), after.ascender());
    assert_eq!(before.height(), after.height());
}

#[test]
fn fonts_without_private_use_glyphs_are_left_alone() {
    assert!(without_private_use_glyphs(BE_VIETNAM, 0).is_none());
    assert!(without_private_use_glyphs(b"not a font", 0).is_none());
    assert!(without_private_use_glyphs(&[], 0).is_none());
}

#[test]
fn legacy_shortcuts_are_planned_by_location() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let programs = tmp.path().join("Programs");
    let desktop = tmp.path().join("Desktop");
    let pins = tmp.path().join("TaskBar");
    for dir in [programs.join("ctdozlite"), desktop.clone(), pins.clone()] {
        std::fs::create_dir_all(&dir).expect("mkdir");
    }
    for file in [
        programs.join("ctdozlite").join("ctdozlite.lnk"),
        desktop.join("ctdozlite.lnk"),
        pins.join("ctdozlite.lnk"),
        desktop.join("other.lnk"),
    ] {
        std::fs::write(&file, b"lnk").expect("write");
    }
    let roots = ShortcutRoots {
        start_menu_programs: Some(programs.clone()),
        desktops: vec![desktop.clone(), tmp.path().join("missing")],
        taskbar_pins: Some(pins.clone()),
    };
    let moves = plan_legacy_shortcut_moves(&roots);
    assert_eq!(
        moves,
        vec![
            ShortcutMove {
                from: programs.join("ctdozlite").join("ctdozlite.lnk"),
                to: programs.join("1807zalo.lnk"),
            },
            ShortcutMove { from: desktop.join("ctdozlite.lnk"), to: desktop.join("1807zalo.lnk") },
            // Taskbar pins are rewritten in place so the pin survives.
            ShortcutMove { from: pins.join("ctdozlite.lnk"), to: pins.join("ctdozlite.lnk") },
        ]
    );
    let encoded = encode_moves(&moves);
    assert_eq!(encoded.lines().count(), 3);
    assert!(encoded.lines().all(|l| l.split('\t').count() == 2));

    assert!(empty_legacy_group_dir(&programs).is_none(), "group still holds the old link");
    std::fs::remove_file(programs.join("ctdozlite").join("ctdozlite.lnk")).expect("rm");
    assert_eq!(empty_legacy_group_dir(&programs), Some(programs.join("ctdozlite")));
}

#[test]
fn nothing_to_migrate_on_a_clean_profile() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let roots = ShortcutRoots {
        start_menu_programs: Some(tmp.path().to_path_buf()),
        desktops: vec![tmp.path().to_path_buf()],
        taskbar_pins: None,
    };
    assert!(plan_legacy_shortcut_moves(&roots).is_empty());
    assert!(plan_legacy_shortcut_moves(&ShortcutRoots::default()).is_empty());
}

#[test]
fn code_block_copy_button_is_labelled_in_vietnamese() {
    use zalo_rust::ui_core::markdown::{
        code_copy_label, CODE_COPIED_FEEDBACK_SECS, CODE_COPIED_LABEL, CODE_COPY_LABEL,
        CODE_COPY_TOOLTIP,
    };
    assert_eq!(CODE_COPY_LABEL, "Sao chép");
    assert_eq!(CODE_COPIED_LABEL, "Đã chép");
    assert_eq!(CODE_COPY_TOOLTIP, "Sao chép đoạn code");
    assert!(!CODE_COPY_LABEL.contains("Copy"));
    assert_eq!(code_copy_label(None), CODE_COPY_LABEL);
    assert_eq!(code_copy_label(Some(0.0)), CODE_COPIED_LABEL);
    assert_eq!(code_copy_label(Some(1.4)), CODE_COPIED_LABEL);
    assert_eq!(code_copy_label(Some(CODE_COPIED_FEEDBACK_SECS)), CODE_COPY_LABEL);
    assert_eq!(code_copy_label(Some(-1.0)), CODE_COPY_LABEL);
    assert!((CODE_COPIED_FEEDBACK_SECS - 1.5).abs() < f64::EPSILON);
}

mod conversation_navigation {
    use zalo_rust::ui_core::navigation::{
        fold_vn_search, next_conversation, quick_switch_matches, Direction, CHEAT_SHEET,
        EXISTING_SHORTCUTS, NAVIGATION_SHORTCUTS,
    };

    #[test]
    fn steps_stop_at_both_ends_of_the_list() {
        let none_unread = |_: usize| false;
        assert_eq!(next_conversation(3, Some(0), Direction::Next, false, none_unread), Some(1));
        assert_eq!(next_conversation(3, Some(2), Direction::Next, false, none_unread), None);
        assert_eq!(next_conversation(3, Some(0), Direction::Prev, false, none_unread), None);
        assert_eq!(next_conversation(3, Some(2), Direction::Prev, false, none_unread), Some(1));
    }

    #[test]
    fn no_current_row_starts_from_the_matching_end() {
        let none_unread = |_: usize| false;
        assert_eq!(next_conversation(4, None, Direction::Next, false, none_unread), Some(0));
        assert_eq!(next_conversation(4, None, Direction::Prev, false, none_unread), Some(3));
        assert_eq!(next_conversation(4, Some(9), Direction::Next, false, none_unread), Some(0));
    }

    #[test]
    fn empty_list_goes_nowhere() {
        assert_eq!(next_conversation(0, None, Direction::Next, false, |_| true), None);
        assert_eq!(next_conversation(0, Some(0), Direction::Prev, true, |_| true), None);
    }

    #[test]
    fn unread_steps_skip_read_threads() {
        let unread = |p: usize| p == 1 || p == 4;
        assert_eq!(next_conversation(6, Some(0), Direction::Next, true, unread), Some(1));
        assert_eq!(next_conversation(6, Some(1), Direction::Next, true, unread), Some(4));
        assert_eq!(next_conversation(6, Some(4), Direction::Next, true, unread), None);
        assert_eq!(next_conversation(6, Some(5), Direction::Prev, true, unread), Some(4));
        assert_eq!(next_conversation(6, Some(3), Direction::Prev, true, unread), Some(1));
    }

    #[test]
    fn no_unread_threads_means_no_unread_step() {
        assert_eq!(next_conversation(5, Some(2), Direction::Next, true, |_| false), None);
        assert_eq!(next_conversation(5, None, Direction::Prev, true, |_| false), None);
    }

    #[test]
    fn quick_switch_ignores_diacritics_and_case() {
        let names = ["Nhóm Du lịch Hạ Long", "Đặng Văn Hà", "Hà Nội 2024", "Lan"];
        assert_eq!(quick_switch_matches("ha long", &names, 8), vec![0]);
        assert_eq!(quick_switch_matches("HẠ LONG", &names, 8), vec![0]);
        assert_eq!(quick_switch_matches("dang", &names, 8), vec![1]);
        assert_eq!(quick_switch_matches("ha", &names, 8), vec![2, 0, 1]);
        assert!(quick_switch_matches("   ", &names, 8).is_empty());
        assert!(quick_switch_matches("xyz", &names, 8).is_empty());
        assert_eq!(quick_switch_matches("ha", &names, 1).len(), 1);
        assert_eq!(fold_vn_search("Đường Hạ Long"), "duong ha long");
    }

    #[test]
    fn new_shortcuts_do_not_reuse_existing_keys() {
        for s in NAVIGATION_SHORTCUTS {
            if s.keys == "Esc" {
                continue;
            }
            for part in s.keys.split(" / ") {
                assert!(
                    !EXISTING_SHORTCUTS.contains(&part),
                    "{part} is already taken"
                );
            }
        }
        for s in NAVIGATION_SHORTCUTS {
            assert!(
                CHEAT_SHEET.iter().any(|c| c.keys == s.keys),
                "{} missing from the cheat sheet",
                s.keys
            );
        }
        for c in CHEAT_SHEET {
            assert!(!c.action.is_empty());
            assert!(!c.action.contains("Open") && !c.action.contains("Close"));
        }
    }
}

#[test]
fn a_color_emoji_font_gets_the_letter_it_is_asked_for_by_name_with() {
    assert!(emoji_font_by_name(BE_VIETNAM, 0).is_none(), "no color in it");
    assert!(emoji_font_by_name(b"no font", 0).is_none());
    let smile = u32::from('A');
    let shown = glyph(BE_VIETNAM, smile).unwrap();
    let mut emoji = rebuild_with_cmap(BE_VIETNAM, 0, &BTreeMap::from([(smile, shown)])).unwrap();
    assert_eq!(glyph(&emoji, u32::from('m')), None);
    // Name the first table like one with color pictures.
    emoji[12..16].copy_from_slice(b"CBDT");
    let named = emoji_font_by_name(&emoji, 0).expect("it has color");
    assert_eq!(glyph(&named, smile), Some(shown), "what it showed stays");
    assert!(glyph(&named, u32::from('m')).is_some());
}

#[test]
fn a_font_can_be_asked_for_by_another_name() {
    let copy = renamed(BE_VIETNAM, 0, "Tên khác").expect("a font");
    let (original, copy) = (ttf_parser::Face::parse(BE_VIETNAM, 0).unwrap(), ttf_parser::Face::parse(&copy, 0).unwrap());
    let names: Vec<_> = copy.names().into_iter().filter_map(|name| Some((name.name_id, name.to_string()?))).collect();
    let named = |id| (id, "Tên khác".to_owned());
    use ttf_parser::name_id::{FAMILY, FULL_NAME, POST_SCRIPT_NAME};
    assert_eq!(names, [named(FAMILY), named(FULL_NAME), named(POST_SCRIPT_NAME)]);
    assert_eq!(copy.glyph_index('ệ'), original.glyph_index('ệ'));
    assert!(renamed(b"no font", 0, "x").is_none());
}
