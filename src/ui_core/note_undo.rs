//! Undo for a note made of blocks: typing, marks, and blocks that move or go away.

use crate::note_blocks::{plain, NoteBlock};

/// Most steps kept.
const STEPS: usize = 300;

/// A block and the place of the text cursor in it, counted in letters.
pub type Caret = Option<(usize, usize)>;

/// The blocks from `at` on changed.
#[derive(Clone, Debug)]
struct Step {
    at: usize,
    old: Vec<NoteBlock>,
    new: Vec<NoteBlock>,
    before: Caret,
    after: Caret,
    /// Letters were typed (`true`) or deleted (`false`) one after the other.
    typing: Option<bool>,
}

#[derive(Default)]
pub struct History {
    done: Vec<Step>,
    undone: Vec<Step>,
}

impl History {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    fn push(&mut self, step: Step) {
        self.undone.clear();
        if self.done.len() == STEPS {
            self.done.remove(0);
        }
        self.done.push(step);
    }

    /// The blocks were `old` and are `new` now.
    pub fn changed(&mut self, old: &[NoteBlock], new: &[NoteBlock], before: Caret, after: Caret) {
        let at = old.iter().zip(new).take_while(|(old, new)| old == new).count();
        let most = old.len().min(new.len()) - at;
        let tail = old.iter().rev().zip(new.iter().rev()).take(most).take_while(|(old, new)| old == new).count();
        let (old, new) = (&old[at..old.len() - tail], &new[at..new.len() - tail]);
        if !(old.is_empty() && new.is_empty()) {
            self.push(Step { at, old: old.to_vec(), new: new.to_vec(), before, after, typing: None });
        }
    }

    /// The block at `at` became another one.
    pub fn block(&mut self, at: usize, old: NoteBlock, new: NoteBlock, before: Caret, after: Caret) {
        if old != new {
            self.push(Step { at, old: vec![old], new: vec![new], before, after, typing: None });
        }
    }

    /// The block at `at` was typed into. The letters of a word are one step, with those an input
    /// method takes back to write them again.
    pub fn typed(&mut self, at: usize, old: NoteBlock, new: &NoteBlock, before: Caret, after: Caret) {
        let size = |block: &NoteBlock| plain(&block.text).chars().count();
        let (was, is) = (size(&old), size(new));
        let typing = (was.abs_diff(is) <= 1).then_some(is >= was);
        let begins_word = || {
            let place = after.map_or(0, |(_, place)| place);
            let last: Vec<_> = plain(&new.text).chars().skip(place.saturating_sub(2)).take(2).collect();
            is > was && matches!(last[..], [a, b] if a.is_whitespace() && !b.is_whitespace())
        };
        let last = self.done.last_mut().filter(|last| {
            let same = last.at == at && last.new.len() == 1 && last.new[0] == old && last.after == before;
            let goes_on = match last.typing {
                Some(true) => typing.is_some() && is >= size(&last.old[0]) && !begins_word(),
                Some(false) => typing == Some(false),
                None => false,
            };
            same && goes_on
        });
        match last {
            Some(last) => {
                last.new[0] = new.clone();
                last.after = after;
                self.undone.clear();
            }
            None => self.push(Step { at, old: vec![old], new: vec![new.clone()], before, after, typing }),
        }
    }

    /// Take the last step back. Returns where the cursor was, or `None` when there was nothing.
    pub fn undo(&mut self, blocks: &mut Vec<NoteBlock>) -> Option<Caret> {
        let step = self.done.pop()?;
        if !swap(blocks, step.at, &step.new, &step.old) {
            self.clear();
            return None;
        }
        let caret = step.before;
        self.undone.push(step);
        Some(caret)
    }

    pub fn redo(&mut self, blocks: &mut Vec<NoteBlock>) -> Option<Caret> {
        let step = self.undone.pop()?;
        if !swap(blocks, step.at, &step.old, &step.new) {
            self.clear();
            return None;
        }
        let caret = step.after;
        self.done.push(step);
        Some(caret)
    }
}

/// Put `to` where `from` is. Something else may be there after the program changed the note.
fn swap(blocks: &mut Vec<NoteBlock>, at: usize, from: &[NoteBlock], to: &[NoteBlock]) -> bool {
    let there = at..at + from.len();
    let fits = blocks.get(there.clone()) == Some(from);
    if fits {
        blocks.splice(there, to.iter().cloned());
    }
    fits
}
