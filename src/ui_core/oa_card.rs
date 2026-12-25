//! What a card of an official account (OA) or mini app shows: banner, words, items and buttons.

use crate::chat::ChatMessage;
use crate::text_norm::truncate_chars;

/// Display state for an OA rich card banner or item thumbnail slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OaBannerState {
    Loaded,
    Loading,
    Retrying,
    Failed,
}

/// Classify an OA card image slot from texture cache availability and failure tracking.
pub fn classify_oa_banner_state(has_texture: bool, has_failure: bool, exhausted: bool) -> OaBannerState {
    if has_texture {
        OaBannerState::Loaded
    } else if !has_failure {
        OaBannerState::Loading
    } else if exhausted {
        OaBannerState::Failed
    } else {
        OaBannerState::Retrying
    }
}

/// Normalize OA card copy line endings (`\r\n` / `\r` to `\n`), collapse extra blank lines, and trim edges.
pub fn normalize_oa_card_copy(raw: &str) -> String {
    let lf = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(lf.len());
    let mut blank_run = 0usize;
    for line in lf.trim().lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            blank_run += 1;
            if blank_run == 1 && !out.is_empty() {
                out.push('\n');
            }
        } else {
            blank_run = 0;
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(trimmed);
        }
    }
    out
}

/// Returns true if `url` is a safe, externally openable HTTP(S) URL.
pub fn is_openable_oa_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed.len() >= 10 && (trimmed.starts_with("https://") || trimmed.starts_with("http://"))
}

/// Extract a renderable OA / MiniApp rich card from `msg`, skipping vanished or recalled messages.
pub fn extract_oa_card_view(msg: &ChatMessage) -> Option<crate::chat::OaRichCard> {
    let trimmed = msg.text.trim();
    if trimmed == crate::chat::VANISH_EXPIRED_TEXT || trimmed == "[Tin nhắn đã thu hồi]" {
        return None;
    }
    msg.effective_oa_card().filter(|c| !c.is_empty())
}

/// Returns true when the card carries a banner image either at top-level or on its leading header item.
pub fn oa_card_has_banner(card: &crate::chat::OaRichCard) -> bool {
    card.banner_thumb.as_deref().is_some_and(is_openable_oa_url)
        || card
            .items
            .first()
            .filter(|it| it.is_header)
            .and_then(|it| it.thumb.as_deref())
            .is_some_and(is_openable_oa_url)
}

/// Compute a safe, responsive OA rich card content width for any viewport width (including `< 320px`).
pub fn compute_oa_card_width(max_text_width: f32, has_banner: bool, has_items: bool) -> f32 {
    if !max_text_width.is_finite() || max_text_width <= 0.0 {
        return 0.0;
    }
    let preferred = if has_banner || has_items { 340.0_f32 } else { 300.0_f32 };
    preferred.min(max_text_width)
}

/// Compute clamped banner dimensions preserving safe aspect ratios across wide and tall cover images.
pub fn compute_oa_banner_size(tw: usize, th: usize, card_width: f32) -> (f32, f32) {
    if !card_width.is_finite() || card_width <= 0.0 {
        return (0.0, 0.0);
    }
    let aspect = if tw > 0 && th > 0 { (th as f32 / tw as f32).clamp(0.38_f32, 0.72_f32) } else { 0.52_f32 };
    let h = (card_width * aspect).min(210.0_f32).clamp(0.0_f32, 210.0_f32);
    (card_width, h)
}

/// Resolve the primary openable URL for an OA card (card URL, header item URL, or first openable CTA).
pub fn resolve_oa_card_primary_url(card: &crate::chat::OaRichCard) -> Option<&str> {
    card.url
        .as_deref()
        .map(str::trim)
        .filter(|u| is_openable_oa_url(u))
        .or_else(|| {
            card.items
                .first()
                .filter(|it| it.is_header)
                .and_then(|it| it.url.as_deref())
                .map(str::trim)
                .filter(|u| is_openable_oa_url(u))
        })
        .or_else(|| card.buttons.iter().filter_map(|b| b.url.as_deref()).map(str::trim).find(|u| is_openable_oa_url(u)))
}

/// Resolve the promoted header (`banner_thumb`, `title`, `description`, `skip_first_item`) so
/// `chat.list.action` header items render as a full-width cover without duplicating row 0.
pub fn resolve_oa_card_header(card: &crate::chat::OaRichCard) -> (Option<&str>, Option<&str>, Option<&str>, bool) {
    let top_banner = card.banner_thumb.as_deref().map(str::trim).filter(|u| is_openable_oa_url(u));
    let top_title = card.title.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let top_desc = card.description.as_deref().map(str::trim).filter(|s| !s.is_empty());

    if let Some(first) = card.items.first().filter(|it| it.is_header) {
        let h_thumb = first.thumb.as_deref().map(str::trim).filter(|u| is_openable_oa_url(u));
        let h_title = Some(first.title.trim()).filter(|s| !s.is_empty());
        let h_desc = Some(first.description.trim()).filter(|s| !s.is_empty());
        let promote_or_dedup =
            top_title.is_none() || (top_title == h_title && (top_banner.is_none() || top_banner == h_thumb));
        if promote_or_dedup {
            return (top_banner.or(h_thumb), top_title.or(h_title), top_desc.or(h_desc), true);
        }
    }

    (top_banner, top_title, top_desc, false)
}

/// Where the card comes from, in a few words.
pub fn oa_card_badge_label(card: &crate::chat::OaRichCard) -> Option<String> {
    if let Some(src) = card.source_label.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return Some(truncate_chars(src, 36).into_owned());
    }
    match card.card_type.trim() {
        "miniapp" => Some("Zalo Mini App".to_string()),
        "ecard" => Some("Thiệp Zalo".to_string()),
        _ => None,
    }
}

/// Address a button opens.
pub fn resolve_oa_button_url<'a>(btn: &'a crate::chat::OaCardButton, fallback_url: Option<&'a str>) -> Option<&'a str> {
    btn.url.as_deref().map(str::trim).filter(|u| is_openable_oa_url(u)).or_else(|| {
        if btn.action.as_deref().is_some_and(|a| a.eq_ignore_ascii_case("oa.open.url")) {
            fallback_url
        } else {
            None
        }
    })
}

/// Text size of a detail, and of one that stands alone.
pub const DETAIL_SIZE: f32 = 12.6;
pub const BODY_SIZE: f32 = 13.2;

/// Headline and text of an OA card.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OaWords {
    pub headline: Option<String>,
    pub body: Option<String>,
    /// The text stands alone, so it is written like a message.
    pub body_only: bool,
}

impl OaWords {
    /// `title` and `detail` are what the card says, cleaned by [`normalize_oa_card_copy`]. Without a
    /// title the text of the message, or a short detail, takes its place.
    pub fn of(msg: &ChatMessage, title: Option<String>, detail: Option<String>) -> Self {
        let title = title.or_else(|| {
            let text = normalize_oa_card_copy(msg.text.trim());
            (!text.is_empty() && !text.starts_with('[') && Some(&text) != detail.as_ref()).then_some(text)
        });
        match (title, detail) {
            (Some(title), detail) => {
                let body = detail.filter(|detail| *detail != title);
                Self { headline: Some(title), body, body_only: false }
            }
            (None, Some(detail)) if !detail.contains('\n') && detail.chars().count() <= 140 => {
                Self { headline: Some(detail), ..Self::default() }
            }
            (None, body) => Self { headline: None, body_only: body.is_some(), body },
        }
    }
}

/// Why a button of an OA card does nothing here.
pub fn oa_button_without_address(btn: &crate::chat::OaCardButton) -> String {
    match btn.action.as_deref().filter(|action| !action.trim().is_empty()) {
        Some(action) => format!("Thao tác Zalo OA ({action}) — không có liên kết web trực tiếp"),
        None => "Thao tác Zalo OA — không có liên kết web trực tiếp".to_owned(),
    }
}
