//! Icon-font shadowing (system fonts with their own Private Use Area glyphs) and the
//! legacy `ctdozlite` shortcut migration plan. Bundled fonts and temp dirs only.

use std::collections::BTreeMap;
use zalo_rust::legacy_shortcuts::{
    empty_legacy_group_dir, encode_moves, plan_legacy_shortcut_moves, ShortcutMove, ShortcutRoots,
};
use zalo_rust::system_font::{rebuild_with_cmap, without_private_use_glyphs};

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
    use zalo_rust::gui::{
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
