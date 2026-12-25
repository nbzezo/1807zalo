//! Choosing stickers, without a frontend. No worker runs here, so nothing is asked for.

use zalo_rust::app_core::model::stickers::{is_featured, preset_tab, Pack, StickerTab, Stickers};
use zalo_rust::app_core::sticker_packs::FEATURED_PACK_TABS;
use zalo_rust::chat::{StickerItem, StickerPackInfo};
use zalo_rust::ui_core::sticker_panel::{emoji_grid, store_grid, StickerPanel};

fn item(sticker_id: u64) -> StickerItem {
    StickerItem { sticker_id, cate_id: 7_000, sticker_type: 7, label: "Mẫu".into() }
}

fn listed(id: u64, name: &str) -> StickerPackInfo {
    StickerPackInfo { id, name: name.into(), total_image: 8, icon_url: String::new() }
}

fn ids(items: &[StickerItem]) -> Vec<u64> {
    items.iter().map(|item| item.sticker_id).collect()
}

#[test]
fn packs_of_the_app_are_ready_at_once() {
    let stickers = Stickers::default();
    for (id, name) in FEATURED_PACK_TABS {
        assert!(is_featured(*id));
        assert_eq!(stickers.pack_name(*id), *name);
        assert!(matches!(stickers.pack(*id), Pack::Ready(items) if !items.is_empty()), "{name}");
        assert!(stickers.pack_picture(*id).is_some());
    }
    assert!(preset_tab(StickerTab::Popular).is_some_and(|(name, items)| name == "Phổ biến" && !items.is_empty()));
    assert!(preset_tab(StickerTab::Emoji).is_none());
}

#[test]
fn a_pack_of_the_store_is_loaded_added_to_the_bar_and_removed() {
    let mut stickers = Stickers::default();
    stickers.store_came(vec![listed(7_000, "Tết vui"), listed(7_001, "Mèo")]);
    stickers.store_filter = " tết ".into();
    assert_eq!(stickers.shown_store().iter().map(|pack| pack.id).collect::<Vec<_>>(), [7_000]);
    stickers.open_pack(7_000, "Tết vui".into());
    assert!(matches!(stickers.pack(7_000), Pack::Loading));
    assert_eq!((stickers.tab, stickers.pinned[0].0), (StickerTab::Pack(7_000), 7_000));
    stickers.pack_came(7_000, "Tết vui".into(), Vec::new());
    assert!(matches!(stickers.pack(7_000), Pack::Failed));
    stickers.retry_pack(7_000);
    assert!(matches!(stickers.pack(7_000), Pack::Loading));
    stickers.pack_came(7_000, "Tết vui".into(), vec![item(1)]);
    assert!(matches!(stickers.pack(7_000), Pack::Ready([one]) if one.sticker_id == 1));
    stickers.remove_pack(7_000);
    assert!(!stickers.is_pinned(7_000));
    assert_eq!(stickers.tab, StickerTab::Popular);
}

#[test]
fn opening_a_pack_ends_the_search_but_the_emoji_do_not() {
    let mut stickers = Stickers::default();
    stickers.query_typed("mèo".into());
    stickers.open_tab(StickerTab::Emoji);
    stickers.back_to_stickers();
    assert_eq!((stickers.tab, stickers.unsearched()), (StickerTab::Search, Some("mèo")));
    stickers.search();
    stickers.open_pack(7_000, "Tết vui".into());
    assert_eq!((stickers.tab, stickers.query.as_str()), (StickerTab::Pack(7_000), ""));
    stickers.query_typed("mèo".into());
    stickers.open_tab(StickerTab::Popular);
    assert_eq!((stickers.tab, stickers.query.as_str()), (StickerTab::Popular, ""));
}

#[test]
fn the_open_pack_is_kept() {
    let mut stickers = Stickers::default();
    (0..60).for_each(|id| stickers.pack_came(7_000 + id, "Bộ".into(), vec![item(id)]));
    stickers.open_pack(7_030, "Bộ".into());
    stickers.compact();
    assert!(matches!(stickers.pack(7_030), Pack::Ready(_)));
}

#[test]
fn many_packs_do_not_push_out_those_of_the_app() {
    let mut stickers = Stickers::default();
    (0..60).for_each(|id| stickers.pack_came(7_000 + id, "Bộ".into(), vec![item(id)]));
    stickers.compact();
    assert!(FEATURED_PACK_TABS.iter().all(|(id, _)| matches!(stickers.pack(*id), Pack::Ready(_))));
    let kept = (0..60).filter(|id| matches!(stickers.pack(7_000 + id), Pack::Ready(_))).count();
    assert_eq!(kept, 16);
}

#[test]
fn an_answer_to_an_older_search_is_not_shown() {
    let mut stickers = Stickers::default();
    stickers.query_typed("chào".into());
    assert_eq!((stickers.tab, stickers.unsearched()), (StickerTab::Search, Some("chào")));
    stickers.search();
    stickers.query_typed("cảm ơn".into());
    stickers.search();
    assert_eq!(stickers.unsearched(), None);
    assert!(!stickers.found("chào", vec![item(1)]));
    assert!(stickers.searching);
    assert!(stickers.found("cảm ơn", vec![item(2)]));
    assert_eq!((ids(&stickers.results), stickers.searching), (vec![2], false));
    stickers.query_typed(" ".into());
    assert_eq!((stickers.tab, stickers.results.len()), (StickerTab::Popular, 0));
    assert!(!stickers.found("cảm ơn", vec![item(2)]), "the search was closed");
}

#[test]
fn stickers_are_suggested_once_typing_paused() {
    let mut stickers = Stickers::default();
    assert!(stickers.suggest("nhớ quá", false).waits);
    assert!(!stickers.is_suggesting());
    assert!(!stickers.suggest("nhớ quá", true).waits);
    assert!(stickers.is_suggesting());
    stickers.suggestions_came("nhớ quá".into(), vec![item(1), item(1), item(2)]);
    let suggested = stickers.suggest("  Nhớ quá ", false);
    assert_eq!(ids(&suggested.items)[..2], [1, 2], "an answer that is known is shown while typing");
    assert!(!stickers.suggest(":)", false).items.is_empty(), "a smiley needs no pause");
    for text in ["", "@An", "#tag", "/lệnh", "một\nhai", "một hai ba bốn năm sáu", "https://a.vn"] {
        let suggested = stickers.suggest(text, true);
        assert!(suggested.items.is_empty() && !suggested.waits, "{text}");
    }
}

#[test]
fn closed_suggestions_stay_closed_for_the_same_text() {
    let mut stickers = Stickers::default();
    assert!(!stickers.suggest(":)", true).items.is_empty());
    stickers.dismiss(" :) ");
    assert!(stickers.suggest(":)", true).items.is_empty());
    assert!(!stickers.suggest(":(", true).items.is_empty());
    stickers.suggest("", true);
    assert!(!stickers.suggest(":)", true).items.is_empty(), "an emptied box starts anew");
}

#[test]
fn the_panel_fits_the_window() {
    let small = StickerPanel::fit((1020.0, 700.0), (362.0, 616.0), false);
    assert_eq!((small.left, small.top, small.width, small.height), (362.0, 202.0, 384.0, 408.0));
    assert_eq!((small.cols, small.cell), (4, 81.0));
    let wide = StickerPanel::fit((1020.0, 700.0), (362.0, 616.0), true);
    assert_eq!((wide.cols, wide.width, wide.height), (6, 540.0, 468.0));
    let narrow = StickerPanel::fit((480.0, 360.0), (68.0, 286.0), false);
    assert!(narrow.left >= 8.0 && narrow.left + narrow.width <= 472.0);
    assert!(narrow.top >= 44.0 && narrow.cols >= 3 && narrow.cell >= 52.0);
    assert_eq!((emoji_grid(384.0, 360.0, 4.0).0, emoji_grid(540.0, 516.0, 4.0).0), (8, 10));
    assert_eq!((store_grid(384.0, 360.0, 8.0).0, store_grid(540.0, 516.0, 8.0).0), (1, 2));
}
