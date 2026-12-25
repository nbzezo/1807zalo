//! Finding people and conversations by the words of their name.

use zalo_rust::ui_core::navigation::quick_switch_matches;
use zalo_rust::vn_search::{matches_vn_query, NameQuery};

const LINH: &str = "MIC - Lê Tuấn Linh - TP TT CSKH";

#[test]
fn separated_words_find_the_contact() {
    for query in [
        "MIC", "mic linh", "MIC Linh", "linh mic", "MIC-Linh", "mic  lê  linh", "le tuan linh", "Linh CSKH",
        "mic - lê", " Tuấn ", "MIC Le\u{0302} Linh",
    ] {
        assert!(NameQuery::new(query).matches(LINH), "query {query:?}");
    }
    for query in ["MIC Hoa", "linhh", "mic xyz"] {
        assert!(!NameQuery::new(query).matches(LINH), "query {query:?}");
    }
}

#[test]
fn every_name_the_phrase_match_found_is_still_found() {
    let names = [LINH, "Nhóm Du lịch Hạ Long", "😀 An", "C++ (VN)", "Lan"];
    for query in ["", "  ", "mic - l", "du l", "ha long", "😀", "😀 a", "++", "(vn", "an", "- tp"] {
        let lower = query.trim().to_lowercase();
        let folded = zalo_rust::vn_search::fold_vn_search(&lower);
        for name in names {
            if matches_vn_query(name, &lower, &folded) {
                assert!(NameQuery::new(query).matches(name), "query {query:?} name {name:?}");
            }
        }
    }
}

#[test]
fn closer_names_rank_first() {
    let names = ["Dynamic Linhh", "Tuấn Linh MIC", LINH, "MIC Linh Đà Nẵng", "MIC Hoa"];
    assert_eq!(quick_switch_matches("mic linh", &names, 8), vec![3, 1, 2, 0]);
    assert_eq!(NameQuery::new("").rank(LINH), Some(0));
}
