//! The tree of note pages: subpages, shortcuts, where a dragged page may go and the outline of
//! an open page.

use std::cmp::Reverse;
use std::collections::HashSet;

use super::note_board::UNTITLED;
use crate::note_blocks::{plain, BlockKind};
use crate::personal_notes::{title_without_icon, PersonalNote};

/// Deepest level whose subpages are drawn.
pub const MAX_DEPTH: usize = 8;
/// Pages listed under "Gần đây" and "Có nhắc lịch".
const SHORTCUT_ROWS: usize = 5;
/// Longest chain of parents followed; a longer one is taken for a cycle.
const MAX_PARENTS: usize = 32;
/// Parents shown above an open page.
const MAX_CRUMBS: usize = 16;

fn find(notes: &[PersonalNote], id: i64) -> Option<&PersonalNote> {
    notes.iter().find(|note| note.id == Some(id))
}

/// The page's name in the tree: its title without the icon.
pub fn page_name(note: &PersonalNote) -> String {
    let title = title_without_icon(&note.title).trim();
    if title.is_empty() {
        UNTITLED.to_owned()
    } else {
        title.to_owned()
    }
}

/// Whether `id` is `target` or one of its ancestors: dropping it there would make a cycle.
pub fn is_ancestor(notes: &[PersonalNote], id: i64, target: i64) -> bool {
    let mut next = Some(target);
    for _ in 0..MAX_PARENTS {
        let Some(at) = next else {
            return false;
        };
        if at == id {
            return true;
        }
        next = find(notes, at).and_then(|note| note.parent_id);
    }
    true
}

/// Whether dropping page `dragged` on `parent` (`None`: the top level) moves it.
pub fn can_move(notes: &[PersonalNote], dragged: i64, parent: Option<i64>) -> bool {
    let current = find(notes, dragged).and_then(|note| note.parent_id);
    match parent {
        None => current.is_some(),
        Some(parent) => current != Some(parent) && !is_ancestor(notes, dragged, parent),
    }
}

pub fn children(notes: &[PersonalNote], id: i64) -> Vec<&PersonalNote> {
    notes.iter().filter(|note| note.parent_id == Some(id)).collect()
}

/// Pages without a parent among `notes`.
pub fn roots(notes: &[PersonalNote]) -> Vec<&PersonalNote> {
    let ids: HashSet<i64> = notes.iter().filter_map(|note| note.id).collect();
    notes.iter().filter(|note| note.parent_id.is_none_or(|parent| !ids.contains(&parent))).collect()
}

fn live(note: &&PersonalNote) -> bool {
    note.deleted_at_ms.is_none() && !note.archived
}

/// "Gần đây": the pages edited last.
pub fn recent(notes: &[PersonalNote]) -> Vec<&PersonalNote> {
    let mut pages: Vec<_> = notes.iter().filter(live).collect();
    pages.sort_by_key(|note| Reverse(note.updated_at_ms));
    pages.truncate(SHORTCUT_ROWS);
    pages
}

/// "Có nhắc lịch": the pages with a reminder, the earliest first.
pub fn reminded(notes: &[PersonalNote]) -> Vec<&PersonalNote> {
    let mut pages: Vec<_> = notes.iter().filter(live).filter(|note| note.reminder.is_some()).collect();
    pages.sort_by_key(|note| note.reminder.as_ref().map_or(i64::MAX, |reminder| reminder.due_at_ms));
    pages.truncate(SHORTCUT_ROWS);
    pages
}

/// The open page's place among the loaded ones.
pub struct Family {
    /// Its chain of parents, the nearest first.
    pub ancestors: Vec<PersonalNote>,
    pub children: Vec<PersonalNote>,
}

impl Family {
    pub fn of(notes: &[PersonalNote], id: Option<i64>, parent: Option<i64>) -> Self {
        let mut ancestors: Vec<PersonalNote> = Vec::new();
        let mut next = parent;
        while let Some(at) = next {
            if ancestors.len() >= MAX_CRUMBS || Some(at) == id {
                break;
            }
            let Some(found) = find(notes, at) else {
                break;
            };
            next = found.parent_id;
            ancestors.push(found.clone());
        }
        let children = id.map(|id| children(notes, id).into_iter().cloned().collect()).unwrap_or_default();
        Self { ancestors, children }
    }
}

/// One heading of "Trên trang này".
#[derive(Debug, PartialEq, Eq)]
pub struct Heading {
    pub block: usize,
    /// 1 to 3.
    pub level: u8,
    pub text: String,
}

pub fn outline(note: &PersonalNote) -> Vec<Heading> {
    let blocks = note.content_blocks();
    let heading = |(block, found): (usize, &crate::note_blocks::NoteBlock)| {
        let level = match found.kind {
            BlockKind::Heading1 => 1,
            BlockKind::Heading2 => 2,
            BlockKind::Heading3 => 3,
            _ => return None,
        };
        let text = found.text.trim();
        (!text.is_empty()).then(|| Heading { block, level, text: plain(text) })
    };
    blocks.iter().enumerate().filter_map(heading).collect()
}
