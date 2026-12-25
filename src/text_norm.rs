//! Unicode normalization helpers for display.
//!
//! egui lays text out glyph by glyph without a shaping engine, so a combining
//! mark (U+0300..U+036F, e.g. Vietnamese tone marks typed in "Unicode tổ hợp"
//! / NFD form) gets its own advance width and renders detached from its base
//! letter ("kiể m"). Composing to NFC before layout maps almost every
//! Vietnamese syllable to a single precomposed code point.
//!
//! Stored message text is left untouched: Zalo `mentions` and rich-text
//! `styles` carry UTF-16 offsets into the original string, so normalization
//! is applied only at render time.

use std::borrow::Cow;

use unicode_normalization::{is_nfc_quick, IsNormalized, UnicodeNormalization};

/// Return `s` in Unicode NFC form, borrowing when it is already normalized.
pub fn nfc(s: &str) -> Cow<'_, str> {
    match is_nfc_quick(s.chars()) {
        IsNormalized::Yes => Cow::Borrowed(s),
        IsNormalized::No | IsNormalized::Maybe => {
            let composed: String = s.nfc().collect();
            if composed == s {
                Cow::Borrowed(s)
            } else {
                Cow::Owned(composed)
            }
        }
    }
}

/// Truncate `s` to at most `max_chars` characters, appending `…` when cut.
///
/// The text is composed to NFC first so decomposed (NFD) Vietnamese names render with
/// attached tone marks and are never cut between a base letter and its combining mark.
pub fn truncate_chars<'a>(s: &'a str, max_chars: usize) -> std::borrow::Cow<'a, str> {
    let s = nfc(s);
    if let Some((byte_idx, _)) = s.char_indices().nth(max_chars) {
        std::borrow::Cow::Owned(format!("{}…", &s[..byte_idx]))
    } else {
        s
    }
}
