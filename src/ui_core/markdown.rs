//! Markdown of chat messages: its blocks, and the runs of text in a line.

use std::borrow::Cow;

use crate::chat::ChatMessage;

/// How the settings want marks in a bubble to be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MdOptions {
    pub enabled: bool,
    pub zalo_bold: bool,
}

impl Default for MdOptions {
    fn default() -> Self {
        Self { enabled: true, zalo_bold: true }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum MdBlock {
    Code { lang: String, body: String },
    Table { headers: Vec<String>, rows: Vec<Vec<String>> },
    Lines(Vec<String>),
}

/// Split a text into code fences, tables and plain lines.
/// A table is a header `| a | b |`, a separator `| --- | --- |` and at least one line `|...|`.
/// A malformed one (wrong separator or number of columns) stays plain lines.
pub fn split_md_blocks(raw: &str) -> Vec<MdBlock> {
    let mut out: Vec<MdBlock> = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    let mut in_code = false;
    let mut code_lang = String::new();
    let mut code_body: Vec<String> = Vec::new();
    let flush = |pending: &mut Vec<String>, out: &mut Vec<MdBlock>| {
        if !pending.is_empty() {
            out.push(MdBlock::Lines(std::mem::take(pending)));
        }
    };
    let lines: Vec<&str> = raw.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim_end();
        if in_code {
            if t.trim_start().starts_with("```") {
                in_code = false;
                out.push(MdBlock::Code { lang: std::mem::take(&mut code_lang), body: code_body.join("\n") });
                code_body.clear();
            } else {
                code_body.push(line.to_string());
            }
            i += 1;
            continue;
        }
        if let Some(lang) = t.trim_start().strip_prefix("```") {
            flush(&mut pending, &mut out);
            in_code = true;
            code_lang = lang.trim().to_string();
            i += 1;
            continue;
        }
        if is_table_header(t) && i + 1 < lines.len() && is_table_separator(lines[i + 1].trim_end()) {
            let headers = split_table_row(t);
            let mut rows: Vec<Vec<String>> = Vec::new();
            let mut j = i + 2;
            let mut ok = false;
            while j < lines.len() {
                let rl = lines[j].trim_end();
                if !rl.trim_start().starts_with('|') || !rl.trim_end().ends_with('|') {
                    break;
                }
                let cells = split_table_row(rl);
                if cells.len() != headers.len() {
                    break;
                }
                rows.push(cells);
                ok = true;
                j += 1;
            }
            if ok {
                flush(&mut pending, &mut out);
                out.push(MdBlock::Table { headers, rows });
                i = j;
                continue;
            }
        }
        pending.push(line.to_string());
        i += 1;
    }
    if in_code {
        // An unclosed fence is still code, so that nothing is lost.
        let mut all = vec![format!("```{}", code_lang)];
        all.extend(code_body);
        pending.extend(all);
        flush(&mut pending, &mut out);
    } else {
        flush(&mut pending, &mut out);
    }
    out
}

fn is_table_header(line: &str) -> bool {
    let t = line.trim();
    t.starts_with('|') && t.ends_with('|') && t.contains('|') && split_table_row(line).len() >= 2
}

fn is_table_separator(line: &str) -> bool {
    let t = line.trim();
    if !t.starts_with('|') || !t.ends_with('|') {
        return false;
    }
    let cells: Vec<&str> = t.trim_matches('|').split('|').map(str::trim).collect();
    if cells.len() < 2 {
        return false;
    }
    cells.iter().all(|c| {
        let c = c.trim_matches(':');
        !c.is_empty() && c.len() >= 3 && c.chars().all(|ch| ch == '-')
    })
}

fn split_table_row(line: &str) -> Vec<String> {
    line.trim().trim_matches('|').split('|').map(|c| c.trim().to_string()).collect()
}

/// Numbered item such as `1. ` (up to three digits): its number, indent and text.
fn parse_ordered_item(line: &str) -> Option<(String, usize, String)> {
    let indent = line.bytes().take_while(|&b| b == b' ').count().min(12);
    let t = line.trim_start();
    let dot = t.find(". ")?;
    let (num, _) = t.split_at(dot);
    if !num.is_empty() && num.len() <= 3 && num.chars().all(|c| c.is_ascii_digit()) {
        Some((num.to_string(), indent, t[dot + 2..].to_string()))
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineMdRun {
    Plain(String),
    Bold(String),
    Underline(String),
    Strike(String),
    Italic(String),
    Code(String),
    Mention(String),
    Link { label: String, url: String },
}

pub fn parse_inline_md_runs_for_message(
    msg: &ChatMessage,
    text: &str,
    zalo_bold: bool,
) -> Vec<InlineMdRun> {
    parse_named_md_runs(text, zalo_bold, mention_names(msg, text).as_deref())
}

/// Lengths of the parts of `text` and whether each is a tagged name, which is bold. `text` is that of
/// `msg` without its marks; `None` when it tags nobody or holds other marks still.
pub fn tag_runs(msg: &ChatMessage, text: &str, zalo_bold: bool) -> Option<Vec<(usize, bool)>> {
    if !text.contains('@') || msg.text.contains('*') {
        return None;
    }
    let mut parts = Vec::new();
    for run in parse_inline_md_runs_for_message(msg, text, zalo_bold) {
        match run {
            InlineMdRun::Plain(label) | InlineMdRun::Link { label, .. } => {
                parts.push((label.len(), false))
            }
            InlineMdRun::Mention(label) => parts.push((label.len(), true)),
            _ => return None,
        }
    }
    (parts.iter().map(|(len, _)| len).sum::<usize>() == text.len()).then_some(parts)
}

pub fn parse_inline_md_runs(text: &str, zalo_bold: bool) -> Vec<InlineMdRun> {
    parse_named_md_runs(text, zalo_bold, None)
}

/// Runs of one line. `names`: who is tagged in the message, longest name first, so that a tag ends
/// with the name and not with the words after it. `None` when the message does not tell.
pub fn parse_named_md_runs(text: &str, zalo_bold: bool, names: Option<&[String]>) -> Vec<InlineMdRun> {
    let mut runs: Vec<InlineMdRun> = Vec::new();
    let mut rest = text;

    while !rest.is_empty() {
        let next_bold = rest.find("**");
        let next_under = rest.find("__");
        let next_strike = rest.find("~~");
        let next_code = rest.find('`');
        let next_star = find_next_single_star(rest);
        let next_underscore = find_next_italic_underscore(rest);
        let next_mention = find_next_mention(rest);
        let next_bare_url = find_next_bare_url(rest);
        let next_link = rest.find('[').and_then(|lb| {
            let after_lb = &rest[lb + 1..];
            let rb = after_lb.find("](")?;
            let after_rb = &after_lb[rb + 2..];
            let rp = after_rb.find(')')?;
            Some((lb, lb + 1 + rb, lb + 1 + rb + 2 + rp))
        });

        let min_pos = [
            next_bold,
            next_under,
            next_strike,
            next_code,
            next_star,
            next_underscore,
            next_mention,
            next_bare_url,
            next_link.map(|(lb, _, _)| lb),
        ]
        .into_iter()
        .flatten()
        .min();
        let Some(pos) = min_pos else {
            push_plain_run(&mut runs, rest);
            break;
        };

        if pos > 0 {
            push_plain_run(&mut runs, &rest[..pos]);
            rest = &rest[pos..];
            continue;
        }

        if let Some((0, rb_idx, rp_idx)) = next_link {
            let label = &rest[1..rb_idx];
            let url = &rest[rb_idx + 2..rp_idx];
            runs.push(InlineMdRun::Link {
                label: label.trim_matches('*').trim_matches('`').to_string(),
                url: url.to_string(),
            });
            rest = &rest[rp_idx + 1..];
            continue;
        }

        if next_bare_url == Some(0) {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let raw_token = &rest[..end];
            let clean_url = raw_token.trim_end_matches(|c: char| {
                matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | ')' | ']' | '}' | '>')
            });
            if clean_url.len() > 8 {
                runs.push(InlineMdRun::Link {
                    label: clean_url.to_string(),
                    url: clean_url.to_string(),
                });
                rest = &rest[clean_url.len()..];
                continue;
            }
        }

        // Render @All and @Name mentions as styled chips/links in Zalo Blue
        if rest.starts_with('@') && next_mention == Some(0) {
            let after = &rest[1..];
            let is_all = after.starts_with("All")
                || after.starts_with("all")
                || after.starts_with("ALL")
                || after.starts_with("Tất cả")
                || after.starts_with("tất cả")
                || after.starts_with("Tat ca")
                || after.starts_with("tat ca");
            if is_all {
                let all_len = if after.starts_with("Tất cả") || after.starts_with("tất cả") {
                    "Tất cả".len()
                } else if after.starts_with("Tat ca") || after.starts_with("tat ca") {
                    6
                } else {
                    3
                };
                let next_char = after[all_len..].chars().next();
                if next_char.is_none_or(|ch| {
                    ch.is_whitespace() || matches!(ch, '.' | ',' | '!' | '?' | ':' | ';')
                }) {
                    runs.push(InlineMdRun::Mention(rest[..1 + all_len].to_string()));
                    rest = &after[all_len..];
                    continue;
                }
            }

            if let Some(names) = names {
                if let Some(name) = names.iter().find(|n| {
                    after.starts_with(n.as_str())
                        && after[n.len()..]
                            .chars()
                            .next()
                            .is_none_or(|ch| !ch.is_alphanumeric() && ch != '_')
                }) {
                    let mention_len = 1 + name.len();
                    runs.push(InlineMdRun::Mention(rest[..mention_len].to_string()));
                    rest = &rest[mention_len..];
                    continue;
                }
            }
            let max_words = if names.is_some() { 0 } else { 5 };

            let mut end_idx = 0;
            let mut word_count = 0;
            let mut prev_is_space = false;
            for (idx, ch) in after.char_indices() {
                if ch == '\n'
                    || ch == '\r'
                    || matches!(
                        ch,
                        ',' | '.'
                            | '!'
                            | '?'
                            | ':'
                            | ';'
                            | '('
                            | ')'
                            | '['
                            | ']'
                            | '"'
                            | '\''
                            | '`'
                            | '<'
                            | '>'
                    )
                {
                    break;
                }
                if ch.is_whitespace() {
                    word_count += 1;
                    if word_count >= max_words || prev_is_space {
                        break;
                    }
                    prev_is_space = true;
                } else {
                    if prev_is_space && !ch.is_uppercase() {
                        break;
                    }
                    prev_is_space = false;
                }
                end_idx = idx + ch.len_utf8();
            }
            let candidate_name = after[..end_idx].trim_end();
            if max_words > 0
                && !candidate_name.is_empty()
                && candidate_name.chars().next().is_some_and(char::is_alphanumeric)
            {
                let mention_len = 1 + candidate_name.len();
                runs.push(InlineMdRun::Mention(rest[..mention_len].to_string()));
                rest = &rest[mention_len..];
                continue;
            }
        }

        if rest.starts_with("**") {
            let after = &rest[2..];
            if let Some(end_b) = after.find("**") {
                runs.push(InlineMdRun::Bold(after[..end_b].to_string()));
                rest = &after[end_b + 2..];
                continue;
            }
        }

        if rest.starts_with("__") {
            let after = &rest[2..];
            if let Some(end_u) = after.find("__") {
                runs.push(InlineMdRun::Underline(after[..end_u].to_string()));
                rest = &after[end_u + 2..];
                continue;
            }
        }

        if rest.starts_with("~~") {
            let after = &rest[2..];
            if let Some(end_s) = after.find("~~") {
                runs.push(InlineMdRun::Strike(after[..end_s].to_string()));
                rest = &after[end_s + 2..];
                continue;
            }
        }
        if rest.starts_with('*') && !rest.starts_with("**") {
            if zalo_bold {
                if let Some((consumed, inner)) = try_consume_zalo_bold_span(rest) {
                    runs.push(InlineMdRun::Bold(inner.to_string()));
                    rest = &rest[consumed..];
                    continue;
                }
            }
            let after = &rest[1..];
            if let Some(end_i) = after.find('*') {
                if end_i > 0 && !zalo_bold {
                    runs.push(InlineMdRun::Italic(after[..end_i].to_string()));
                    rest = &after[end_i + 1..];
                    continue;
                }
            }
        }
        if rest.starts_with('_') && !rest.starts_with("__") && next_underscore == Some(0) {
            let after = &rest[1..];
            if let Some(end_i) = after.find('_') {
                let inner = &after[..end_i];
                if end_i > 0
                    && !inner.starts_with(char::is_whitespace)
                    && !inner.ends_with(char::is_whitespace)
                    && after.get(end_i..end_i + 2) != Some("__")
                {
                    runs.push(InlineMdRun::Italic(inner.to_string()));
                    rest = &after[end_i + 1..];
                    continue;
                }
            }
        }

        if rest.starts_with('`') {
            let after = &rest[1..];
            if let Some(end_c) = after.find('`') {
                runs.push(InlineMdRun::Code(after[..end_c].to_string()));
                rest = &after[end_c + 1..];
                continue;
            }
        }

        let mut chars = rest.chars();
        if let Some(ch) = chars.next() {
            let mut buf = [0u8; 4];
            push_plain_run(&mut runs, ch.encode_utf8(&mut buf));
            rest = chars.as_str();
        } else {
            break;
        }
    }

    runs
}

fn try_consume_zalo_bold_span(rest: &str) -> Option<(usize, &str)> {
    if !rest.starts_with('*') || rest.starts_with("**") {
        return None;
    }
    let after = &rest[1..];
    let end = after.find('*')?;
    if end == 0 || end > 120 {
        return None;
    }
    let inner = &after[..end];
    if inner.starts_with(char::is_whitespace)
        || inner.ends_with(char::is_whitespace)
        || inner.contains('\n')
        || inner.contains("http")
        || inner.contains('@')
    {
        return None;
    }
    Some((1 + end + 1, inner))
}

fn push_plain_run(runs: &mut Vec<InlineMdRun>, s: &str) {
    if s.is_empty() {
        return;
    }
    if let Some(InlineMdRun::Plain(last)) = runs.last_mut() {
        last.push_str(s);
    } else {
        runs.push(InlineMdRun::Plain(s.to_string()));
    }
}

fn find_next_single_star(s: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(rel) = s[offset..].find('*') {
        let idx = offset + rel;
        if s.get(idx..idx + 2) != Some("**") {
            return Some(idx);
        }
        offset = idx + 2;
    }
    None
}

fn find_next_italic_underscore(s: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(rel) = s[offset..].find('_') {
        let idx = offset + rel;
        let is_double = s.get(idx..idx + 2) == Some("__");
        let prev_alnum = s[..idx].chars().next_back().is_some_and(char::is_alphanumeric);
        if !is_double && !prev_alnum {
            return Some(idx);
        }
        offset = idx + if is_double { 2 } else { 1 };
    }
    None
}

fn find_next_mention(s: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(rel) = s[offset..].find('@') {
        let idx = offset + rel;
        let prev_ident = s[..idx]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || c == '.' || c == '_');
        if !prev_ident {
            return Some(idx);
        }
        offset = idx + 1;
    }
    None
}

fn find_next_bare_url(s: &str) -> Option<usize> {
    let mut best: Option<usize> = None;
    for scheme in ["https://", "http://"] {
        let mut offset = 0;
        while let Some(rel) = s[offset..].find(scheme) {
            let idx = offset + rel;
            let prev_alnum = s[..idx].chars().next_back().is_some_and(char::is_alphanumeric);
            if !prev_alnum {
                best = Some(best.map_or(idx, |b| b.min(idx)));
                break;
            }
            offset = idx + scheme.len();
        }
    }
    best
}

/// Names tagged in `msg`, taken from `mentions` (live) or `meta/mentionsList` (history).
/// `pos`/`len` are UTF-16 offsets into the text, as produced by the Zalo web client.
/// `None` when the message carries no mention data.
pub fn mention_names(msg: &ChatMessage, text: &str) -> Option<Vec<String>> {
    let raw = msg.wire_ref.fields.get("mentions").or_else(|| {
        msg.history_source
            .as_ref()
            .and_then(|s| s.pointer("/meta/mentionsList"))
    });
    let Some(raw) = raw else {
        if let Some(rs) = msg
            .reply_to_sender
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "0" && !s.chars().all(|c| c.is_ascii_digit()))
        {
            if text.contains(&format!("@{rs}")) {
                return Some(vec![rs.to_string()]);
            }
        }
        return None;
    };
    let list: Vec<serde_json::Value> = match raw {
        serde_json::Value::Array(a) => a.clone(),
        serde_json::Value::String(s) => serde_json::from_str(s).ok()?,
        _ => return None,
    };
    let utf16: Vec<u16> = text.encode_utf16().collect();
    let num = |v: Option<&serde_json::Value>| {
        v.and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
            .map(|n| n as usize)
    };
    let mut names: Vec<String> = list
        .iter()
        .filter_map(|m| {
            let pos = num(m.get("pos"))?;
            let len = num(m.get("len"))?;
            let slice = utf16.get(pos..pos.checked_add(len)?)?;
            let name = String::from_utf16(slice).ok()?;
            let name = crate::text_norm::nfc(&name).into_owned();
            let name = name.trim().trim_start_matches('@').trim().to_string();
            (!name.is_empty()).then_some(name)
        })
        .collect();
    names.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    names.dedup();
    Some(names)
}

/// User ID of the `nth` drawn `@name` of `msg`, where `drawn` tags show that name. Members can share
/// a name, so the ID comes from the tag's place in `text`. `None` when what was drawn does not match
/// `text`, or code spans may hide a name, and the name alone does not settle it. Names that were only typed count as places too.
pub fn clicked_mention_uid(
    msg: &ChatMessage,
    text: &str,
    name: &str,
    nth: usize,
    drawn: usize,
) -> Option<String> {
    let raw = msg.wire_ref.fields.get("mentions").or_else(|| {
        msg.history_source.as_ref().and_then(|s| s.pointer("/meta/mentionsList"))
    })?;
    let list: Vec<serde_json::Value> = match raw {
        serde_json::Value::Array(a) => a.clone(),
        serde_json::Value::String(s) => serde_json::from_str(s).ok()?,
        _ => return None,
    };
    let num = |v: Option<&serde_json::Value>| {
        v.and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
            .and_then(|n| usize::try_from(n).ok())
    };
    let tags: Vec<(std::ops::Range<usize>, String)> = list
        .iter()
        .filter_map(|m| {
            let pos = num(m.get("pos"))?;
            let end = pos.checked_add(num(m.get("len"))?)?;
            let uid = m.get("uid").or_else(|| m.get("userId"))?;
            let uid = uid.as_str().map(str::to_string).or_else(|| uid.as_u64().map(|n| n.to_string()))?;
            (!uid.is_empty()).then_some((pos..end, uid))
        })
        .collect();
    let names = mention_names(msg, text)?;
    let mut places: Vec<Option<&str>> = Vec::new();
    let mut at = 0;
    while let Some(rel) = find_next_mention(&text[at..]) {
        let start = at + rel;
        let after = &text[start + 1..];
        let found = names.iter().find(|n| {
            after.strip_prefix(n.as_str()).is_some_and(|rest| {
                rest.chars().next().is_none_or(|ch| !ch.is_alphanumeric() && ch != '_')
            })
        });
        if found.is_some_and(|n| n == name) {
            let unit = text[..start].encode_utf16().count();
            places.push(tags.iter().find(|(r, _)| r.contains(&unit)).map(|(_, uid)| uid.as_str()));
        }
        at = start + 1 + found.map_or(0, String::len);
    }
    if places.len() == drawn && !text.contains('`') {
        return places.get(nth).copied().flatten().map(str::to_string);
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut uids = tags.iter().filter_map(|(range, uid)| {
        let label = String::from_utf16(units.get(range.clone())?).ok()?;
        (label.trim().trim_start_matches('@').trim() == name).then_some(uid)
    });
    let first = uids.next()?;
    uids.all(|uid| uid == first).then(|| first.clone())
}

pub fn is_all_mention(mention_with_at: &str) -> bool {
    matches!(
        mention_with_at,
        "@All" | "@all" | "@ALL" | "@Tất cả" | "@tất cả" | "@Tat ca" | "@tat ca"
    )
}

/// `s` without the marks that are not drawn, to measure it.
pub fn strip_markdown_syntax_for_width(s: &str) -> String {
    s.replace("```", "")
        .replace("**", "")
        .replace("__", "")
        .replace("~~", "")
        .replace('`', "")
}

/// Label of the copy button on a Markdown code block.
pub const CODE_COPY_LABEL: &str = "Sao chép";

/// Label shown briefly after the code block was copied.
pub const CODE_COPIED_LABEL: &str = "Đã chép";

/// Tooltip of the code block copy button.
pub const CODE_COPY_TOOLTIP: &str = "Sao chép đoạn code";

/// How long the copy button keeps showing [`CODE_COPIED_LABEL`], in seconds.
pub const CODE_COPIED_FEEDBACK_SECS: f64 = 1.5;

/// How a line of plain text is drawn.
#[derive(Debug, Clone, PartialEq)]
pub enum MdLine<'a> {
    Blank,
    /// Text at a size in points.
    Text(Cow<'a, str>, f32),
    /// Text beside an upright bar.
    Quote(&'a str),
    /// Numbered item: its number, how many spaces it is moved in by, and its text.
    Item(String, usize, String),
}

impl<'a> MdLine<'a> {
    pub fn of(line: &'a str) -> Self {
        let line = line.trim_end();
        let text = line.trim_start();
        if text.is_empty() {
            return Self::Blank;
        }
        for (mark, size) in [("### ", 15.0), ("## ", 16.0), ("# ", 17.0)] {
            if let Some(title) = text.strip_prefix(mark) {
                return Self::Text(title.into(), size);
            }
        }
        if let Some(quote) = text.strip_prefix("> ") {
            return Self::Quote(quote);
        }
        if let Some((number, indent, item)) = parse_ordered_item(line) {
            return Self::Item(number, indent, item);
        }
        match text.strip_prefix("- ").or_else(|| text.strip_prefix("* ")) {
            Some(item) => Self::Text(format!("• {item}").into(), LINE_SIZE),
            None => Self::Text(line.into(), LINE_SIZE),
        }
    }
}

/// Text size of a line that is not a title.
pub const LINE_SIZE: f32 = 14.0;
/// Text size of a quoted line.
pub const QUOTE_SIZE: f32 = 13.8;
/// Text size in a table.
pub const CELL_SIZE: f32 = 13.5;
