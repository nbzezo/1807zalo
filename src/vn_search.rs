//! Vietnamese-aware substring matching shared by the sidebar, the in-chat filter and (from
//! 4c.3) the background scan of stored messages, so every path finds the same messages.
//!
//! A query matches when the lower-cased text contains the lower-cased query, or when the
//! text without diacritics (`đ` → `d`) contains the query without diacritics. An empty query
//! matches everything.

/// Lower-case `s` and strip Vietnamese diacritics (`đ` → `d`), as the sidebar search does.
pub fn fold_vn_search(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    fold_into(s, &mut out);
    out
}

/// Append the folded form of `s` (see [`fold_vn_search`]) to `out`.
pub fn fold_into(s: &str, out: &mut String) {
    for raw in s.chars() {
        if raw.is_ascii() {
            out.push(raw.to_ascii_lowercase());
            continue;
        }
        for c in raw.to_lowercase() {
            out.push(fold_char(c));
        }
    }
}

fn fold_char(c: char) -> char {
    match c {
        'à' | 'á' | 'ạ' | 'ả' | 'ã' | 'â' | 'ầ' | 'ấ' | 'ậ' | 'ẩ' | 'ẫ' | 'ă' | 'ằ' | 'ắ' | 'ặ'
        | 'ẳ' | 'ẵ' => 'a',
        'è' | 'é' | 'ẹ' | 'ẻ' | 'ẽ' | 'ê' | 'ề' | 'ế' | 'ệ' | 'ể' | 'ễ' => 'e',
        'ì' | 'í' | 'ị' | 'ỉ' | 'ĩ' => 'i',
        'ò' | 'ó' | 'ọ' | 'ỏ' | 'õ' | 'ô' | 'ồ' | 'ố' | 'ộ' | 'ổ' | 'ỗ' | 'ơ' | 'ờ' | 'ớ' | 'ợ'
        | 'ở' | 'ỡ' => 'o',
        'ù' | 'ú' | 'ụ' | 'ủ' | 'ũ' | 'ư' | 'ừ' | 'ứ' | 'ự' | 'ử' | 'ữ' => 'u',
        'ỳ' | 'ý' | 'ỵ' | 'ỷ' | 'ỹ' => 'y',
        'đ' => 'd',
        other => other,
    }
}

/// Whether `haystack` matches `query_lower`, or `query_folded` without Vietnamese accents.
///
/// Allocates two strings per call; loops over many texts use [`VnQuery::matches`].
pub fn matches_vn_query(haystack: &str, query_lower: &str, query_folded: &str) -> bool {
    if query_lower.is_empty() {
        return true;
    }
    if haystack.to_lowercase().contains(query_lower) {
        return true;
    }
    !query_folded.is_empty() && fold_vn_search(haystack).contains(query_folded)
}

/// A search query prepared once, matched against many texts without allocating per text.
///
/// `VnQuery::new(raw).matches(text)` equals
/// `matches_vn_query(text, &raw.trim().to_lowercase(), &fold_vn_search(&raw.trim().to_lowercase()))`.
#[derive(Debug, Clone, Default)]
pub struct VnQuery {
    lower: String,
    folded: String,
    scratch: String,
}

impl VnQuery {
    /// Prepare `raw` as the search boxes do: trimmed and lower-cased.
    pub fn new(raw: &str) -> Self {
        let lower = raw.trim().to_lowercase();
        let folded = fold_vn_search(&lower);
        Self {
            lower,
            folded,
            scratch: String::new(),
        }
    }

    /// An empty query matches every text.
    pub fn is_empty(&self) -> bool {
        self.lower.is_empty()
    }

    /// The trimmed, lower-cased query.
    pub fn lower(&self) -> &str {
        &self.lower
    }

    /// The query without diacritics.
    pub fn folded(&self) -> &str {
        &self.folded
    }

    /// Whether `haystack` matches, with the same result as [`matches_vn_query`].
    ///
    /// Folding is a per-character map of the lower case, so a lower-case match is also a
    /// folded match and one folded comparison decides. ASCII texts are compared in place;
    /// other texts are folded into one reused buffer. A text with `Σ`, whose lower case
    /// depends on its position in a word, takes the allocating path so the result stays
    /// identical.
    pub fn matches(&mut self, haystack: &str) -> bool {
        if self.lower.is_empty() {
            return true;
        }
        if haystack.is_ascii() {
            return ascii_contains_lower(haystack, &self.folded);
        }
        if haystack.contains('Σ') {
            return matches_vn_query(haystack, &self.lower, &self.folded);
        }
        self.scratch.clear();
        fold_into(haystack, &mut self.scratch);
        self.scratch.contains(self.folded.as_str())
    }
}

/// A people/conversation name query: every word typed must appear in the name, in any order,
/// ignoring case, Vietnamese diacritics and punctuation. "MIC Linh" finds
/// "MIC - Lê Tuấn Linh - TP TT CSKH", which a plain substring match misses.
///
/// Message text keeps the phrase match of [`VnQuery`].
#[derive(Debug, Clone, Default)]
pub struct NameQuery {
    phrase: String,
    words: Vec<String>,
}

impl NameQuery {
    /// Prepare `raw` as typed in a search box, decomposed accents included. A query of only
    /// symbols or emoji is matched literally.
    pub fn new(raw: &str) -> Self {
        let phrase = fold_vn_search(&crate::text_norm::nfc(raw.trim()));
        let mut words: Vec<String> = name_words(&phrase).map(str::to_owned).collect();
        if words.is_empty() {
            words = phrase.split_whitespace().map(str::to_owned).collect();
        }
        Self { phrase, words }
    }

    /// An empty query matches every name.
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// Whether `name` contains every word of the query.
    pub fn matches(&self, name: &str) -> bool {
        self.rank(name).is_some()
    }

    /// How well `name` matches, lower is better, `None` when a word is missing:
    /// 0 the name starts with the query, 1 every query word starts a word of the name,
    /// 2 the query appears as typed, 3 the words only appear inside other words.
    pub fn rank(&self, name: &str) -> Option<u8> {
        if self.is_empty() {
            return Some(0);
        }
        let folded = fold_vn_search(&crate::text_norm::nfc(name));
        if !self.words.iter().all(|word| folded.contains(word.as_str())) {
            return None;
        }
        Some(if folded.trim_start().starts_with(&self.phrase) {
            0
        } else if self
            .words
            .iter()
            .all(|word| name_words(&folded).any(|part| part.starts_with(word.as_str())))
        {
            1
        } else if folded.contains(&self.phrase) {
            2
        } else {
            3
        })
    }
}

fn name_words(folded: &str) -> impl Iterator<Item = &str> {
    folded.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty())
}

/// Whether the ASCII `haystack`, lower-cased, contains the lower-case `needle`.
fn ascii_contains_lower(haystack: &str, needle: &str) -> bool {
    let (hay, needle) = (haystack.as_bytes(), needle.as_bytes());
    if needle.is_empty() {
        return true;
    }
    needle.len() <= hay.len()
        && hay
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle))
}
