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
