//! Settings search by label and the settings save debouncer (P9b, U9). Pure logic only.

use zalo_rust::ui_core::settings_search::{
    search, tab_title, SaveDebouncer, SettingsTab, NO_MATCH_TEXT, SEARCH_HINT, SEARCH_LIMIT,
    SETTINGS_INDEX,
};

fn labels(query: &str) -> Vec<&'static str> {
    search(query, SEARCH_LIMIT)
        .into_iter()
        .map(|e| e.label)
        .collect()
}

#[test]
fn search_ignores_case_and_diacritics() {
    assert!(labels("am thanh").contains(&"Âm thanh thông báo"));
    assert!(labels("ÂM THANH").contains(&"Âm thanh thông báo"));
    assert!(labels("proxy").contains(&"Máy chủ Proxy"));
}

#[test]
fn every_query_word_must_match() {
    let hits = labels("trạng thái truy cập");
    assert!(hits.contains(&"Hiển thị trạng thái truy cập"));
    assert!(labels("trạng thái xyzzy").is_empty());
}

#[test]
fn keywords_find_entries_whose_label_does_not_contain_the_word() {
    let hits = search("font", SEARCH_LIMIT);
    assert!(hits.iter().any(|e| e.tab == SettingsTab::Appearance));
}

#[test]
fn label_prefix_ranks_first_and_ties_keep_index_order() {
    let hits = labels("đồng bộ");
    assert!(!hits.is_empty());
    assert!(hits[0].to_lowercase().starts_with("đồng bộ"));
    let order: Vec<usize> = hits
        .iter()
        .filter(|l| l.to_lowercase().starts_with("đồng bộ"))
        .map(|l| {
            SETTINGS_INDEX
                .iter()
                .position(|e| e.label == *l)
                .unwrap_or(usize::MAX)
        })
        .collect();
    let mut sorted = order.clone();
    sorted.sort_unstable();
    assert_eq!(order, sorted);
}

#[test]
fn empty_query_and_zero_limit_find_nothing() {
    assert!(search("", SEARCH_LIMIT).is_empty());
    assert!(search("   ", SEARCH_LIMIT).is_empty());
    assert!(search("âm", 0).is_empty());
    assert_eq!(search("a", 3).len(), 3);
}

#[test]
fn ui_strings_are_vietnamese() {
    assert_eq!(SEARCH_HINT, "Tìm trong Cài đặt…");
    assert_eq!(NO_MATCH_TEXT, "Không tìm thấy cài đặt phù hợp.");
    assert_eq!(tab_title(SettingsTab::Messages), "Tin nhắn");
    assert_eq!(tab_title(SettingsTab::DataStorage), "Quản lý dữ liệu");
}

#[test]
fn every_tab_has_entries_and_labels_are_unique_per_tab() {
    for tab in [
        SettingsTab::General,
        SettingsTab::Account,
        SettingsTab::Privacy,
        SettingsTab::Sync,
        SettingsTab::Backup,
        SettingsTab::DataStorage,
        SettingsTab::Appearance,
        SettingsTab::Notifications,
        SettingsTab::Messages,
        SettingsTab::Utilities,
        SettingsTab::Update,
    ] {
        assert!(
            SETTINGS_INDEX.iter().any(|e| e.tab == tab),
            "{tab:?} has no entry"
        );
    }
    for (i, a) in SETTINGS_INDEX.iter().enumerate() {
        for b in &SETTINGS_INDEX[i + 1..] {
            assert!(
                !(a.tab == b.tab && a.label == b.label),
                "duplicate {}",
                a.label
            );
        }
    }
}

/// Source pin: each indexed label is drawn verbatim by the settings code, so a renamed row
/// cannot leave a stale search entry behind.
#[test]
fn every_indexed_label_exists_in_the_settings_source() {
    let modals = std::fs::read_to_string("src/gui/modals.rs")
        .expect("read modals.rs")
        .replace("\r\n", "\n");
    let lock = std::fs::read_to_string("src/gui/app_lock_ui.rs")
        .expect("read app_lock_ui.rs")
        .replace("\r\n", "\n");
    let backup = std::fs::read_to_string("src/gui/backup_page.rs")
        .expect("read backup_page.rs")
        .replace("\r\n", "\n");
    let files = std::fs::read_to_string("src/gui/drive_files.rs")
        .expect("read drive_files.rs")
        .replace("\r\n", "\n");
    let rows = std::fs::read_to_string("src/app_core/model/settings_page.rs")
        .expect("read settings_page.rs")
        .replace("\r\n", "\n");
    let src = format!("{modals}{lock}{backup}{files}{rows}");
    for e in SETTINGS_INDEX {
        assert!(
            src.contains(&format!("\"{}\"", e.label)),
            "label not in source: {}",
            e.label
        );
    }
}

/// Completeness pin: every literal section title in a `settings_tab_*` function is searchable.
#[test]
fn every_settings_section_title_is_indexed() {
    let src = std::fs::read_to_string("src/gui/modals.rs")
        .expect("read modals.rs")
        .replace("\r\n", "\n");
    let start = src
        .find("fn settings_tab_general(")
        .expect("settings_tab_general");
    let end = start
        + src[start..]
            .find("fn render_hidden_pin_modal(")
            .expect("end marker");
    let body = &src[start..end];
    let mut missing = Vec::new();
    for (pos, _) in body.match_indices("settings_section_header(") {
        let call: String = body[pos..].chars().take(160).collect();
        let Some(q) = call.find('"') else { continue };
        let rest = &call[q + 1..];
        let Some(e) = rest.find('"') else { continue };
        let title = &rest[..e];
        if !SETTINGS_INDEX.iter().any(|x| x.label == title) {
            missing.push(title.to_string());
        }
    }
    assert!(
        missing.is_empty(),
        "section titles missing from the index: {missing:?}"
    );
}

#[test]
fn debouncer_waits_for_a_quiet_gap() {
    let mut d = SaveDebouncer::default();
    assert!(!d.is_pending());
    assert!(!d.due(10.0));
    d.mark(10.0);
    assert!(d.is_pending());
    assert!(!d.due(10.29));
    assert!(d.due(10.3));
    assert!(d.take());
    assert!(!d.is_pending());
    assert!(!d.take());
    assert!(!d.due(100.0));
}

#[test]
fn debouncer_restarts_the_gap_but_caps_the_wait() {
    let mut d = SaveDebouncer::default();
    d.mark(0.0);
    for step in 1..=8 {
        let t = f64::from(step) * 0.1;
        d.mark(t);
        assert!(!d.due(t + 0.05), "saved while still changing at {t}");
    }
    assert!(d.due(1.0), "continuous changes must still save within 1 s");
}

#[test]
fn debouncer_reports_the_delay_until_due() {
    let mut d = SaveDebouncer::default();
    assert_eq!(d.delay_until_due(5.0), None);
    d.mark(5.0);
    let left = d.delay_until_due(5.1).unwrap_or(-1.0);
    assert!((left - 0.2).abs() < 1e-9, "{left}");
    assert_eq!(d.delay_until_due(9.0), Some(0.0));
}

#[test]
fn debouncer_flushes_when_the_clock_goes_backwards() {
    let mut d = SaveDebouncer::default();
    d.mark(50.0);
    assert!(d.due(49.0));
}

/// Picking a result scrolls to its row: every indexed label is drawn by an anchored helper
/// (`settings_section_header` / `_toggle_row` / `_radio_row` / `_slider_row`) or next to an
/// explicit `settings_scroll_anchor(ui, "<label>")`.
#[test]
fn every_indexed_label_has_a_scroll_anchor() {
    let modals = std::fs::read_to_string("src/gui/modals.rs")
        .expect("read modals.rs")
        .replace("\r\n", "\n");
    let lock = std::fs::read_to_string("src/gui/app_lock_ui.rs")
        .expect("read app_lock_ui.rs")
        .replace("\r\n", "\n");
    let backup = std::fs::read_to_string("src/gui/backup_page.rs")
        .expect("read backup_page.rs")
        .replace("\r\n", "\n");
    let files = std::fs::read_to_string("src/gui/drive_files.rs")
        .expect("read drive_files.rs")
        .replace("\r\n", "\n");
    let rows = std::fs::read_to_string("src/app_core/model/settings_page.rs")
        .expect("read settings_page.rs")
        .replace("\r\n", "\n");
    // Rows of `settings_page` are drawn by these helpers, which take the title from it.
    for drawn in ["settings_toggle_row(ui, card_w, switch.title()", "settings_slider_row(ui, card_w, slider.title()"] {
        assert!(modals.contains(drawn), "{drawn}");
    }
    assert!(modals.contains("settings_scroll_anchor(ui, switch.title())"));
    let src = format!("{modals}{lock}{backup}{files}");
    let helpers = [
        "settings_section_header(",
        "settings_toggle_row(",
        "settings_radio_row(",
        "settings_slider_row(",
        "button_row(",
    ];
    for e in SETTINGS_INDEX {
        let quoted = format!("\"{}\"", e.label);
        let explicit = src.contains(&format!("settings_scroll_anchor(ui, {quoted})"));
        let via_helper = src.match_indices(&quoted).any(|(pos, _)| {
            let before: String = {
                let chars: Vec<char> = src[..pos].chars().collect();
                chars[chars.len().saturating_sub(200)..].iter().collect()
            };
            helpers.iter().any(|h| {
                before
                    .rfind(h)
                    .is_some_and(|at| !before[at..].contains(';'))
            })
        });
        let shared = rows.contains(&quoted);
        assert!(explicit || via_helper || shared, "no scroll anchor for {}", e.label);
    }
}

/// Settings tabs no longer write the file on every change, and the coalesced write is flushed
/// every frame and before hiding to the tray.
#[test]
fn settings_tabs_use_the_debounced_save() {
    let src = std::fs::read_to_string("src/gui/modals.rs")
        .expect("read modals.rs")
        .replace("\r\n", "\n");
    let start = src.find("    fn settings_tab_general(").expect("first tab");
    let end = start
        + src[start..]
            .find("fn apply_settings_actions(")
            .expect("after last tab");
    let tabs = &src[start..end];
    assert!(!tabs.contains("self.settings.save()"));
    assert!(tabs.matches("self.save_settings_soon(ui.ctx());").count() >= 15);
    let gui = std::fs::read_to_string("src/gui.rs")
        .expect("read gui.rs")
        .replace("\r\n", "\n");
    assert!(gui.contains("        self.flush_settings_if_due(ctx);\n"));
    // P9c added the flush at the start of `on_exit` and in `queue_switch`.
    assert_eq!(gui.matches("self.flush_pending_settings();").count(), 6);
    let exit = &gui[gui.find("fn on_exit(").expect("on_exit")..];
    let flush = exit.find("self.flush_pending_settings();").expect("on_exit flushes settings");
    let body = exit.find("self.reset_backup_ui();").expect("on_exit body");
    assert!(flush < body, "on_exit flushes pending settings first (Windows does not save there)");
}

#[test]
fn a_label_starting_with_the_query_beats_an_earlier_label_containing_it() {
    let hits = labels("thông báo");
    let prefix = hits.iter().position(|l| *l == "Thông báo tin nhắn mới");
    let inner = hits
        .iter()
        .position(|l| *l == "Ẩn nội dung thông báo khi đang khoá");
    assert_eq!(prefix, Some(0), "{hits:?}");
    assert!(inner.is_some_and(|i| i > 0), "{hits:?}");
}
