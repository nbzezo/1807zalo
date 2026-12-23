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
pub(crate) type Tag = (std::ops::Range<usize>, String);

impl MentionDraft {
    /// [`Self::sync_at`] when the place of the edit is not known.
    pub(crate) fn sync(&mut self, account: &str, thread: &str, text: &str) {
        self.sync_at(account, thread, text, None);
    }

    /// Follow the draft to `text`; another account or conversation switches to its own tags.
    ///
    /// Repeated text can hide where the edit was: `@An @An ` becomes `@An ` whichever name is
    /// deleted. `cursor`, the character position after the edit, settles it; without it a tag
    /// is kept only when the first and the last place the edit can start agree on it.
    pub(crate) fn sync_at(&mut self, account: &str, thread: &str, text: &str, cursor: Option<usize>) {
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
        let shorter = old.len().min(new.len());
        let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let suffix = old.iter().rev().zip(new.iter().rev()).take_while(|(a, b)| a == b).count();
        let kept = shorter.min(prefix + suffix);
        let (removed, added) = (old.len() - kept, new.len() - kept);
        let first = kept - suffix.min(kept);
        let at_cursor = cursor
            .and_then(|at| at.checked_sub(added))
            .filter(|start| (first..=prefix).contains(start));
        let after = |start: usize| -> Vec<Tag> {
            self.ranges
                .iter()
                .filter_map(|(range, uid)| {
                    let moved = if range.end <= start {
                        range.clone()
                    } else if range.start >= start + removed {
                        range.start - removed + added..range.end - removed + added
                    } else {
                        return None;
                    };
                    Some((moved, uid.clone()))
                })
                .collect()
        };
        let mut ranges = after(at_cursor.unwrap_or(prefix));
        if at_cursor.is_none() && first < prefix {
            let earliest = after(first);
            ranges.retain(|tag| earliest.contains(tag));
        }
        self.ranges = ranges;
        self.text = text.to_owned();
    }

    /// Replace the draft with `text` and its known `tags`.
    pub(crate) fn restore(&mut self, text: &str, tags: Vec<Tag>) {
        self.text = text.to_owned();
        self.ranges = tags;
    }

    /// Tag member `uid` from outside the composer: keep their tag, else use an `@name` already
    /// typed, else append one.
    pub(crate) fn tag_member(&mut self, text: &mut String, name: &str, uid: &str) {
        let (account, thread) = self.owner.clone();
        self.sync(&account, &thread, text);
        if self.ranges.iter().any(|(_, tagged)| tagged == uid) {
            return;
        }
        let label: Vec<char> = format!("@{name}").chars().collect();
        let chars: Vec<char> = text.chars().collect();
        let typed = (0..chars.len()).find(|&start| {
            let end = start + label.len();
            let in_word = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric());
            chars[start..].starts_with(&label)
                && !in_word(chars.get(end))
                && !in_word(start.checked_sub(1).and_then(|before| chars.get(before)))
                && self.ranges.iter().all(|(r, _)| r.end <= start || end <= r.start)
        });
        let start = typed.unwrap_or_else(|| {
            if chars.last().is_some_and(|c| !c.is_whitespace()) {
                text.push(' ');
            }
            let start = text.chars().count();
            text.push_str(&format!("@{name} "));
            self.sync_at(&account, &thread, text, Some(text.chars().count()));
            start
        });
        self.confirm(text, start, start + label.len(), uid);
    }

    pub(crate) fn confirm(&mut self, text: &str, start: usize, end: usize, uid: &str) {
        let (account, thread) = self.owner.clone();
        self.sync(&account, &thread, text);
        self.ranges.retain(|(range, _)| range.start != start);
        self.ranges.push((start..end, uid.to_owned()));
    }

    /// Copy of the tags, for [`Self::restore`].
    pub(crate) fn snapshot(&self) -> Vec<Tag> {
        self.ranges.clone()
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
