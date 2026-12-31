//! Words of a message bubble besides its own text: links, quotes and notes.

use super::location_card::MarkCard;
use super::message_kind::{
    classify_attachment, is_sticker_message, is_zalo_photo_message, photo_primary_url, strip_recall_prefix,
    AttachmentKind,
};
use super::oa_card::extract_oa_card_view;
use crate::bank_card::BankCard;
use crate::call_card::CallCardView;
use crate::chat::{ChatMessage, OaRichCard, VANISH_EXPIRED_TEXT};
use crate::location::LocationData;
use crate::message_model::MessageKind;
use crate::shared_reminder::SharedReminder;
use crate::text_norm::truncate_chars;

pub fn extract_message_link_view(msg: &ChatMessage) -> Option<(String, String, String)> {
    if let Some(url) = msg.link_url.as_deref().filter(|u| !u.is_empty()) {
        if crate::chat::is_zalo_photo_cdn_url(url) {
            return None;
        }
        let desc_trim = msg.link_desc.as_deref().unwrap_or("").trim();
        let title_trim = msg.link_title.as_deref().unwrap_or("").trim();
        let url_base = url.split('?').next().unwrap_or(url);

        let mut kept_lines = Vec::new();
        for raw_line in msg.text.lines() {
            let mut line = raw_line.trim().to_string();
            if let Some(pos) = line.find("http://").or_else(|| line.find("https://")) {
                let after = &line[pos..];
                let end = after.find(char::is_whitespace).unwrap_or(after.len());
                let found = &after[..end];
                if found == url || found.starts_with(url_base) {
                    line = format!("{}{}", &line[..pos], &after[end..]).trim().to_string();
                }
            }
            if line.is_empty()
                || line == url
                || line == title_trim
                || line == desc_trim
                || line == "[Chia sẻ]"
                || line == "[Liên kết]"
                || line.eq_ignore_ascii_case("[Link]")
                || (!desc_trim.is_empty() && desc_trim.contains(&line))
                || (!title_trim.is_empty() && title_trim.contains(&line))
            {
                continue;
            }
            kept_lines.push(line);
        }
        let user_comment = kept_lines.join("\n").trim().to_string();
        let domain = extract_clean_domain(url);
        return Some((user_comment, url.to_string(), domain));
    }
    let text = msg.text.trim();
    let pos = text.find("https://").or_else(|| text.find("http://"))?;
    let after = &text[pos..];
    let end = after.find(char::is_whitespace).unwrap_or(after.len());
    let url = after[..end].trim_end_matches([')', ']', ',', ';', '>']);
    if url.len() < 10 || crate::chat::is_zalo_photo_cdn_url(url) {
        return None;
    }
    let raw_caption = format!("{}{}", &text[..pos], &after[end..]);
    let caption = raw_caption
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && *l != "[Chia sẻ]" && *l != "[Liên kết]" && !l.eq_ignore_ascii_case("[Link]"))
        .collect::<Vec<_>>()
        .join("\n");
    let domain = extract_clean_domain(url);
    Some((caption, url.to_string(), domain))
}

/// Extract `(user_comment, url, domain)` from a message when `msg.link_url` is set or when
/// `msg.text` contains an embedded `http://` / `https://` URL.
///
/// Note: `user_comment` only contains extra text typed by the sender *outside* the link's own
/// `link_title` / `link_desc` (so `link_desc` is rendered inside the Link Preview Card rather than
/// duplicated as a large paragraph above the card).
pub fn extract_clean_domain(url: &str) -> String {
    url.split("://")
        .nth(1)
        .unwrap_or(url)
        .split('/')
        .next()
        .unwrap_or("Liên kết")
        .trim()
        .strip_prefix("www.")
        .unwrap_or_else(|| url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or("Liên kết").trim())
        .to_string()
}

/// Format a URL for clean UI display by stripping tracking query strings (`?_r=1&utm_...`)
/// and truncating to `max_chars`.
pub fn clean_display_url(url: &str, max_chars: usize) -> String {
    let trimmed = url.trim();
    let no_scheme = trimmed.strip_prefix("https://").or_else(|| trimmed.strip_prefix("http://")).unwrap_or(trimmed);
    let base = no_scheme.split('?').next().unwrap_or(no_scheme).trim_end_matches('/');
    truncate_chars(base, max_chars).into_owned()
}

/// Replace bracketed media markers and raw sticker tokens with readable labels.
///
/// Whitespace between tokens is kept verbatim so multi-line messages keep their line
/// breaks and blank lines; only the leading and trailing whitespace is trimmed.
pub fn sanitize_message_markers(text: &str) -> String {
    let replaced = crate::text_norm::nfc(text).replace("[Hình ảnh]", "Hình ảnh").replace("[Tập tin]", "Tập tin");
    let mut out = String::with_capacity(replaced.len());
    for piece in replaced.trim().split_inclusive(char::is_whitespace) {
        let token = piece.trim_end_matches(char::is_whitespace);
        if token.contains("#ami_") || (token.starts_with("[^") && token.ends_with("^]")) {
            out.push_str("Nhãn dán");
            out.push_str(&piece[token.len()..]);
        } else {
            out.push_str(piece);
        }
    }
    out
}

pub struct ResolvedQuoteView {
    pub text: String,
    pub thumb_url: Option<String>,
    pub thumb_fallback_url: Option<String>,
    pub sticker_key_url: Option<(String, String)>,
    pub is_video: bool,
    pub is_media_quote: bool,
}

/// Resolve display text and optional thumbnail URL for a quoted message block.
pub fn resolve_quote_view(msg: &ChatMessage, quoted_target: Option<&ChatMessage>) -> Option<ResolvedQuoteView> {
    let wire_q =
        msg.wire_ref.fields.get("quote").or_else(|| msg.history_source.as_ref().and_then(|v| v.pointer("/meta/quote")));
    let wire_parsed = wire_q.map(crate::chat::extract_quote_reply_fields);
    let wire_thumb = wire_q.and_then(crate::chat::extract_quote_thumb_url);

    let mut text = msg.reply_to_text.as_deref().map(str::trim).filter(|s| !s.is_empty()).and_then(|t| {
        if !crate::chat::is_missing_or_raw_quote_text(Some(t)) {
            Some(t.to_string())
        } else if let Some((_, _, Some(wt))) = &wire_parsed {
            Some(wt.clone())
        } else {
            crate::chat::normalize_quote_raw_msg(t)
        }
    });

    if text.is_none() {
        text = wire_parsed.and_then(|(_, _, wt)| wt);
    }
    if text.is_none() {
        if let Some(target) = quoted_target {
            let preview = crate::chat::quote_preview_text(target);
            if !preview.trim().is_empty() {
                text = Some(preview);
            }
        }
    }

    // The quote strip is a single-line preview, so line breaks collapse to spaces here.
    let final_text = sanitize_message_markers(text.as_deref()?).split_whitespace().collect::<Vec<_>>().join(" ");
    let is_recalled_quote =
        matches!(final_text.trim(), "[Tin nhắn đã thu hồi]" | "[Tin nhắn đã bị xóa]" | "[Tin nhắn đã tự xóa]");
    let is_video = !is_recalled_quote
        && (wire_thumb.as_ref().is_some_and(|(_, v)| *v)
            || quoted_target.is_some_and(|t| {
                classify_attachment(t) == Some(AttachmentKind::Video)
                    || t.kind == crate::message_model::MessageKind::Video
            }));
    let image_target = quoted_target.filter(|target| {
        target.backup_media_ref.is_none()
            || matches!(classify_attachment(target), None | Some(AttachmentKind::Image | AttachmentKind::Video))
    });
    let thumb_url = if is_recalled_quote {
        None
    } else {
        wire_thumb
            .map(|(u, _)| u)
            .or_else(|| msg.reply_to_thumb.as_deref().filter(|u| !u.is_empty()).map(str::to_string))
            .or_else(|| {
                image_target.and_then(|target| {
                    photo_primary_url(target)
                        .map(str::to_string)
                        .or_else(|| target.link_thumb.clone().filter(|u| !u.is_empty()))
                })
            })
    };
    let thumb_fallback_url = if is_recalled_quote {
        None
    } else {
        image_target
            .and_then(|t| t.link_url.as_deref())
            .filter(|u| {
                !u.is_empty()
                    && Some(*u) != thumb_url.as_deref()
                    && (crate::chat::is_zalo_photo_cdn_url(u) || crate::chat::is_safe_external_image_url(u))
            })
            .map(str::to_string)
    };
    let sticker_key_url = if !is_recalled_quote && thumb_url.is_none() {
        quoted_target.and_then(|t| {
            let (sid, cid) = is_sticker_message(t)?;
            let url = t.sticker_image_url()?;
            Some((format!("stk_{cid}_{sid}"), url))
        })
    } else {
        None
    };
    let is_media_quote = !is_recalled_quote
        && (thumb_url.is_some()
            || sticker_key_url.is_some()
            || is_video
            || final_text.starts_with("[Hình ảnh]")
            || final_text.starts_with("[Ảnh]")
            || final_text.starts_with("[Video]")
            || final_text.starts_with("[Nhãn dán]"));

    Some(ResolvedQuoteView {
        text: final_text,
        thumb_url,
        thumb_fallback_url,
        sticker_key_url,
        is_video,
        is_media_quote,
    })
}

/// Note on a message that will vanish. `None`: nothing to show.
pub fn vanish_badge_label(remain_ms: Option<i64>) -> Option<String> {
    let ms = remain_ms?;
    if ms <= 0 {
        return None;
    }
    Some(format!("⏳ {}", format_vanish_remaining(ms)))
}

/// Time left in short: `59p`, `23g`, `6ng`.
pub fn format_vanish_remaining(remain_ms: i64) -> String {
    if remain_ms <= 0 {
        return "hết hạn".to_string();
    }
    let secs = remain_ms / 1000;
    if secs < 3600 {
        let m = (secs / 60).max(1);
        format!("{m}p")
    } else if secs < 86_400 {
        format!("{}g", secs / 3600)
    } else {
        format!("{}ng", secs / 86_400)
    }
}

/// Who wrote the quoted message.
pub fn quoted_sender(msg: &ChatMessage) -> &str {
    let name = msg.reply_to_sender.as_deref();
    name.filter(|name| !name.is_empty() && !name.chars().all(|c| c.is_ascii_digit())).unwrap_or("Tin nhắn trích dẫn")
}

/// A message without the mark that its sender took it back.
pub fn without_recall_mark(text: &str) -> &str {
    text.strip_prefix("[Đã thu hồi] ").unwrap_or(text)
}

/// Text of a plain message as its bubble shows it.
pub fn shown_text(text: &str) -> String {
    let text = without_recall_mark(text);
    if matches!(text.trim(), "/" | "/-") {
        return "Biểu cảm".to_owned();
    }
    crate::chat::text_emoticons_to_emoji(&sanitize_message_markers(text)).into_owned()
}

/// Cache key and address of the picture of a sticker.
pub fn sticker_picture(msg: &ChatMessage) -> Option<(String, String)> {
    let (id, set) = is_sticker_message(msg)?;
    Some(sticker_address(set, id))
}

/// [`sticker_picture`] of the sticker `id` in the pack `set`.
pub fn sticker_address(set: u64, id: u64) -> (String, String) {
    let url = if set == 0 && (1..=30).contains(&id) {
        format!("https://stc-chat.zdn.vn/images/stickers/default/thumb/{id}.png")
    } else {
        crate::endpoints::sticker_picture(id)
    };
    (format!("stk_{set}_{id}"), url)
}

/// What the card of a link says, besides what the sender wrote with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkCard {
    pub caption: String,
    pub url: String,
    pub title: Option<String>,
    pub detail: Option<String>,
    /// The address, short, with its site when that is not how it starts.
    pub address: String,
}

impl LinkCard {
    pub fn of(msg: &ChatMessage) -> Option<Self> {
        let (caption, url, domain) = extract_message_link_view(msg)?;
        let short = clean_display_url(&url, 60);
        let address =
            if !domain.is_empty() && !short.starts_with(&domain) { format!("{short} · {domain}") } else { short };
        let bare = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).unwrap_or(&url);
        let is_url = |text: &str| text == url || text == bare;
        let title = msg.link_title.as_deref().map(str::trim).filter(|title| {
            !title.is_empty()
                && *title != domain
                && !is_url(title)
                && !title.eq_ignore_ascii_case("[Link]")
                && *title != "[Liên kết]"
        });
        let detail = msg.link_desc.as_deref().map(str::trim);
        let detail =
            detail.filter(|text| !text.is_empty() && Some(*text) != title && !is_url(text) && caption.is_empty());
        let title = title.map(|title| truncate_chars(title, 95).into_owned());
        let detail = detail.map(|text| truncate_chars(text, 110).into_owned());
        Some(Self { caption, title, detail, address, url })
    }
}

/// What a contact card says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactCard {
    pub name: String,
    /// Phone number, or another line about the person.
    pub detail: Option<String>,
    /// Account of the person, when the message tells it.
    pub uid: Option<String>,
    /// Address of their picture.
    pub picture: Option<String>,
}

impl ContactCard {
    /// Stands for a name that is not known.
    pub const NAMELESS: &str = "Người dùng Zalo";

    pub fn of(msg: &ChatMessage) -> Self {
        let given = |text: Option<&str>| text.map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned);
        let detail = given(msg.link_desc.as_deref());
        let named = || strip_recall_prefix(msg.text.trim()).strip_prefix(crate::contact_card::CONTACT_TEXT_PREFIX);
        let name = given(msg.link_title.as_deref())
            .or_else(|| detail.clone())
            .or_else(|| given(named()))
            .unwrap_or_else(|| Self::NAMELESS.to_owned());
        Self { name, detail, uid: given(msg.contact_uid.as_deref()), picture: given(msg.link_thumb.as_deref()) }
    }

    /// The line under the name.
    pub fn line(&self) -> Option<&str> {
        self.detail.as_deref().filter(|detail| *detail != self.name)
    }

    /// The number that can be copied.
    pub fn phone(&self) -> Option<&str> {
        self.detail.as_deref().filter(|detail| crate::contact_card::is_phone_number(detail))
    }

    /// The number the way people write it: `0912 345 678`. Others stay as they were sent.
    pub fn shown_phone(&self) -> Option<String> {
        const PERSONAL: usize = 11;
        let phone = self.phone()?;
        let canonical = crate::chat::normalize_phone_for_lookup(phone);
        let is_personal = canonical.starts_with("84") && canonical.len() == PERSONAL;
        Some(if is_personal { crate::contact_import::display_phone(&canonical) } else { phone.to_owned() })
    }
}

/// Reactions of a message with how often each was given, most used first, and their total.
pub fn reaction_counts(msg: &ChatMessage) -> (Vec<(String, u64)>, u64) {
    let mut items: Vec<(String, u64)> = Vec::new();
    let mut add = |emoji: &str, count: u64| match items.iter_mut().find(|(known, _)| known == emoji) {
        Some((_, sum)) => *sum = sum.saturating_add(count),
        None if count > 0 => items.push((emoji.to_owned(), count)),
        None => {}
    };
    if msg.reaction_summaries.is_empty() {
        msg.reactions.iter().for_each(|reaction| add(reaction, 1));
    } else {
        msg.reaction_summaries.iter().for_each(|reaction| add(reaction.display_emoji(), reaction.count));
    }
    items.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let total = items.iter().map(|(_, count)| *count).sum();
    (items, total)
}

/// Detect whether `msg` is a voice/video call log entry and parse its structured metadata.
pub fn call_card(msg: &ChatMessage) -> Option<CallCardView> {
    crate::call_card::parse_call_log(&crate::call_card::CallLogSource {
        id: &msg.id,
        text: strip_recall_prefix(&msg.text),
        is_outgoing: msg.is_outgoing,
        link_title: msg.link_title.as_deref(),
        link_desc: msg.link_desc.as_deref(),
    })
}

/// What fills a bubble.
#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    /// The message is gone; these words stand for it.
    Gone(&'static str),
    /// Key and address of a picture without a bubble around it.
    Sticker(String, String),
    Call(CallCardView),
    Contact(ContactCard),
    Location(LocationData),
    /// A small card, as wide as the text it stands for.
    Mark(MarkCard),
    Bank(BankCard),
    /// A reminder of the whole conversation.
    Reminder(SharedReminder),
    /// Card of an official account or mini app.
    Oa(Box<OaRichCard>),
    Link(LinkCard),
    /// A photo, or an album of them.
    Photo,
    File(AttachmentKind),
    Text,
}

impl Content {
    pub fn of(msg: &ChatMessage) -> Self {
        let text = msg.text.trim();
        if text == VANISH_EXPIRED_TEXT {
            return Self::Gone(VANISH_EXPIRED_TEXT);
        }
        if text == "[Tin nhắn đã thu hồi]" || (msg.is_outgoing && text.starts_with("[Đã thu hồi]")) {
            return Self::Gone("Tin nhắn đã được thu hồi");
        }
        if let Some((key, url)) = sticker_picture(msg) {
            return Self::Sticker(key, url);
        }
        if let Some(card) = call_card(msg) {
            return Self::Call(card);
        }
        if msg.kind == MessageKind::Contact {
            return Self::Contact(ContactCard::of(msg));
        }
        if is_zalo_photo_message(msg) {
            let known = photo_primary_url(msg).is_some() || msg.photo_original_url.is_some();
            return if known { Self::Photo } else { Self::Text };
        }
        if let Some(kind) = classify_attachment(msg) {
            return Self::File(kind);
        }
        let mut oa = extract_oa_card_view(msg);
        if let Some(card) = oa.as_mut() {
            if let Some(bank) = card.bank.take() {
                return Self::Bank(bank);
            }
            if let Some(reminder) = card.reminder.take() {
                return Self::Reminder(reminder);
            }
        }
        if let Some(place) = msg.resolved_location().filter(|_| oa.is_none()) {
            return Self::Location(place);
        }
        if let Some(card) = MarkCard::of(msg) {
            return Self::Mark(card);
        }
        if let Some(card) = oa {
            return Self::Oa(Box::new(card));
        }
        LinkCard::of(msg).map_or(Self::Text, Self::Link)
    }
}

/// Whether the message was kept although its sender took it back.
pub fn kept_after_recall(msg: &ChatMessage) -> bool {
    !msg.is_outgoing && msg.text.trim().starts_with("[Đã thu hồi]")
}

/// Whether only the people in the conversation could read the message on its way.
pub fn is_end_to_end(msg: &ChatMessage) -> bool {
    let marked = msg.history_source.as_ref().and_then(|source| source.get("isE2EE")).and_then(|mark| mark.as_i64());
    marked == Some(1) || msg.text.contains("[Mã hóa đầu cuối]")
}
