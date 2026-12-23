//! Confirmed mention ranges belong to one account and conversation draft.
#[derive(Default)]
pub(crate) struct MentionDraft {
    owner: (String, String),
    text: String,
    ranges: Vec<Tag>,
    /// Text and tags of the other conversations' drafts, so leaving one with an unsent tag and
    /// coming back does not turn the tag into plain text.
    parked: std::collections::HashMap<(String, String), (String, Vec<Tag>)>,
}

/// Character range of `@Name` and the user ID it stands for.
type Tag = (std::ops::Range<usize>, String);

impl MentionDraft {
    pub(crate) fn sync(&mut self, account: &str, thread: &str, text: &str) {
        if self.owner.0 != account || self.owner.1 != thread {
            let owner = (account.to_owned(), thread.to_owned());
            let (parked_text, parked_ranges) = self.parked.remove(&owner).unwrap_or_default();
            let left = std::mem::replace(&mut self.owner, owner);
            let left_text = std::mem::replace(&mut self.text, parked_text);
            let left_ranges = std::mem::replace(&mut self.ranges, parked_ranges);
            if !left_ranges.is_empty() {
                self.parked.insert(left, (left_text, left_ranges));
            }
        }
        if self.text == text {
            return;
        }
        let old: Vec<char> = self.text.chars().collect();
        let new: Vec<char> = text.chars().collect();
        let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let suffix = old[prefix..]
            .iter()
            .rev()
            .zip(new[prefix..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let old_end = old.len() - suffix;
        let new_end = new.len() - suffix;
        self.ranges.retain_mut(|(range, _)| {
            if range.end <= prefix {
                true
            } else if range.start >= old_end {
                range.start = range.start - old_end + new_end;
                range.end = range.end - old_end + new_end;
                true
            } else {
                false
            }
        });
        self.text = text.to_owned();
    }

    pub(crate) fn confirm(&mut self, text: &str, start: usize, end: usize, uid: &str) {
        let (account, thread) = self.owner.clone();
        self.sync(&account, &thread, text);
        self.ranges.push((start..end, uid.to_owned()));
    }

    /// Confirmed tags of the current draft: character range and user ID.
    pub(crate) fn tags(&self) -> impl Iterator<Item = (std::ops::Range<usize>, &str)> {
        self.ranges.iter().map(|(range, uid)| (range.clone(), uid.as_str()))
    }

    pub(crate) fn is_confirmed(&self, start: usize, cursor: usize) -> bool {
        self.ranges
            .iter()
            .any(|(r, _)| r.start == start && cursor >= r.end)
    }
}

/// Replaces only the active `@mention` token at or before `cursor_char` while preserving trailing text.
pub(crate) fn replace_active_mention_in_text(
    text: &str,
    cursor_char: Option<usize>,
    mention_name: &str,
) -> Option<(String, usize)> {
    let cursor_byte = match cursor_char {
        Some(ci) => text
            .char_indices()
            .nth(ci)
            .map(|(b, _)| b)
            .unwrap_or(text.len()),
        None => text.len(),
    };
    let head = &text[..cursor_byte];
    let (at_pos, _q) = extract_active_mention_query(head)?;
    let prefix = &text[..at_pos];
    let suffix = &text[cursor_byte..];
    let inserted = if suffix.starts_with(' ') {
        format!("@{mention_name}")
    } else {
        format!("@{mention_name} ")
    };
    let new_cursor_char =
        prefix.chars().count() + inserted.chars().count() + usize::from(suffix.starts_with(' '));
    let new_text = format!("{prefix}{inserted}{suffix}");
    Some((new_text, new_cursor_char))
}

pub(crate) fn extract_active_mention_query(text: &str) -> Option<(usize, &str)> {
    let at_idx = text.rfind('@')?;
    if at_idx > 0 {
        let prev_char = text[..at_idx].chars().next_back()?;
        if !prev_char.is_whitespace()
            && !matches!(prev_char, '(' | '[' | '{' | '"' | '\'' | '<' | '`')
        {
            return None;
        }
    }
    let after = &text[at_idx + 1..];
    if after.contains('\n') || after.contains('\r') || after.contains(';') {
        return None;
    }
    if after.split_whitespace().count() > 3 {
        return None;
    }
    Some((at_idx, after))
}

/// Moves the highlighted row of the mention list one step, wrapping at both ends. The composer
/// consumes the arrow keys before its multiline TextEdit runs, so ArrowUp cannot move the cursor
/// in front of '@' and close the list.
/// An out-of-range `selected` (the list shrank) restarts from the first row.
pub(crate) fn step_mention_selection(selected: usize, len: usize, up: bool, down: bool) -> usize {
    if len == 0 {
        return 0;
    }
    let selected = if selected >= len { 0 } else { selected };
    match (up, down) {
        (true, false) => (selected + len - 1) % len,
        (false, true) => (selected + 1) % len,
        _ => selected,
    }
}
