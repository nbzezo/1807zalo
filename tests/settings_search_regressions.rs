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
    assert_eq!(tab_title(SettingsTab::DataStorage), "Dung lượng");
    for (typed, label) in [("quản lý dữ liệu", "Tổng quan dung lượng"), ("dung luong tren drive", "Dung lượng trên Drive")] {
        let found = search(typed, SEARCH_LIMIT);
        assert_eq!((found[0].tab, found[0].label), (SettingsTab::DataStorage, label), "{typed}");
    }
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

/// A renamed row cannot leave a search entry behind that finds nothing.
#[test]
fn every_indexed_label_is_shown_by_the_settings() {
    let mut shown = std::fs::read_to_string("src/app_core/model/settings_page.rs").unwrap();
    for file in std::fs::read_dir("src/gpui_ui/views").unwrap().flatten() {
        if file.file_name().to_string_lossy().starts_with("settings") {
            shown += &std::fs::read_to_string(file.path()).unwrap();
        }
    }
    for entry in SETTINGS_INDEX {
        assert!(shown.contains(&format!("\"{}\"", entry.label)), "{} is not shown", entry.label);
    }
}
