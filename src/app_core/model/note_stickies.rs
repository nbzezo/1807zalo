//! Notes pinned to the desktop ("Dán lên màn hình"), each in a window of its own: what is typed
//! there, where the windows are and when both are written.

use std::collections::HashSet;

use anyhow::{anyhow, Result};

use super::withheld::FromConversation;
use crate::personal_notes::{ChecklistItem, PersonalNote, PersonalNotes, StickyPlacement};

/// Seconds after the last keystroke or move before a sticky is written.
const SAVE_DELAY: f64 = 0.8;
/// Seconds between two reads of an idle sticky, so edits made in the app show up.
const REFRESH: f64 = 2.0;
/// Most notes on the desktop at once.
pub const MAX_STICKIES: usize = 8;
pub const ALREADY_THERE: &str = "Ghi chú này đã có trên màn hình.";
pub const PINNED: &str = "Đã dán ghi chú lên màn hình. Kéo để đặt chỗ, đóng cửa sổ để gỡ.";
pub const NOTHING_YET: &str = "Hãy nhập nội dung rồi dán ghi chú lên màn hình.";
/// What a sticky says while its note is open in the app, where it is edited instead.
pub const READ_ONLY: &str = "Đang mở trong cửa sổ soạn của ứng dụng; sửa ở đó.";
/// Space between two stickies pinned one after the other.
const CASCADE: f32 = 28.0;

/// What the user had typed, ticked and moved in a sticky when a copy of it was lent.
#[derive(Clone, PartialEq)]
struct Lent {
    text: String,
    checklist: Vec<ChecklistItem>,
    /// Counts what the user did, also what ends up as before.
    edits: u32,
    moves: u32,
}

#[derive(Clone)]
pub struct Sticky {
    pub placement: StickyPlacement,
    /// Where the window was created; a frontend keeps asking for this place, or the window would
    /// jump back while it is dragged.
    pub opened_at: StickyPlacement,
    saved_place: StickyPlacement,
    place_changed_at: Option<f64>,
    /// The note as stored.
    pub note: PersonalNote,
    /// The text and checklist on screen.
    pub body: String,
    pub checklist: Vec<ChecklistItem>,
    edited_at: Option<f64>,
    refreshed_at: f64,
    edits: u32,
    moves: u32,
    lent: Option<Lent>,
    pub error: String,
}

/// What the user did in one sticky window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StickyInput {
    pub close: bool,
    pub open_in_app: bool,
    pub toggle_on_top: bool,
    pub edited: bool,
    /// Left, top, width and height of the window now.
    pub place: Option<[f32; 4]>,
}

impl Sticky {
    fn new(placement: StickyPlacement, note: PersonalNote, now: f64) -> Self {
        Self {
            placement,
            opened_at: placement,
            saved_place: placement,
            place_changed_at: None,
            body: note.body.clone(),
            checklist: note.checklist.clone(),
            note,
            edited_at: None,
            refreshed_at: now,
            edits: 0,
            moves: 0,
            lent: None,
            error: String::new(),
        }
    }

    pub fn is_unsaved(&self) -> bool {
        self.edited_at.is_some()
    }

    fn show(&mut self, note: PersonalNote) {
        self.body.clone_from(&note.body);
        self.checklist.clone_from(&note.checklist);
        self.note = note;
    }

    /// The note changed elsewhere to `current`: put on top of it what was typed and ticked here.
    fn rebase(&mut self, current: PersonalNote) {
        let typed = (std::mem::take(&mut self.body), std::mem::take(&mut self.checklist));
        let before = (std::mem::take(&mut self.note.body), std::mem::take(&mut self.note.checklist));
        self.show(current);
        self.put_over((&typed.0, &typed.1), (&before.0, &before.1));
    }

    /// Put on top of the text and checklist here what differs in `typed` from `before`.
    fn put_over(&mut self, typed: (&str, &[ChecklistItem]), before: (&str, &[ChecklistItem])) {
        if typed.0 != before.0 {
            typed.0.clone_into(&mut self.body);
        }
        for (item, before) in typed.1.iter().zip(before.1) {
            if item.checked != before.checked {
                if let Some(found) = self.checklist.iter_mut().find(|other| other.text == item.text) {
                    found.checked = item.checked;
                }
            }
        }
    }

    /// Take over what a copy of this sticky came to, under what the user did since `lent`.
    fn adopt(&mut self, mut done: Self, lent: &Lent) {
        if self.edits != lent.edits {
            done.put_over((&self.body, &self.checklist), (&lent.text, &lent.checklist));
            (done.edits, done.edited_at) = (self.edits, self.edited_at);
        }
        if self.moves != lent.moves {
            (done.moves, done.placement) = (self.moves, self.placement);
            done.place_changed_at = self.place_changed_at;
        }
        done.lent = None;
        *self = done;
    }

    /// Write what was typed here. A failure keeps it for the next try, unless the note is gone.
    fn save(&mut self, notes: &PersonalNotes<'_>, now: f64, now_ms: i64) {
        for _ in 0..2 {
            let edited =
                PersonalNote { body: self.body.clone(), checklist: self.checklist.clone(), ..self.note.clone() };
            let error = match notes.save(&edited, now_ms) {
                Ok(saved) => {
                    self.show(saved);
                    self.edited_at = None;
                    self.error.clear();
                    return;
                }
                Err(error) => error,
            };
            match notes.load(self.placement.note_id) {
                Ok(Some(current)) if current.deleted_at_ms.is_none() => {
                    if current.revision == self.note.revision {
                        self.failed(&error, now);
                        return;
                    }
                    self.rebase(current);
                    self.error = "Ghi chú vừa đổi ở nơi khác; đã giữ chữ bạn gõ và lưu lại.".into();
                }
                Ok(_) => {
                    self.edited_at = None;
                    self.error = format!("Chưa lưu được: {error}");
                    return;
                }
                Err(_) => {
                    self.failed(&error, now);
                    return;
                }
            }
        }
        self.edited_at = Some(now);
    }

    fn failed(&mut self, error: &anyhow::Error, now: f64) {
        self.edited_at = Some(now);
        self.error = format!("Chưa lưu được: {error}");
    }

    fn save_due(&self, now: f64, open: Option<i64>) -> bool {
        open != self.note.id && self.edited_at.is_some_and(|at| now - at >= SAVE_DELAY)
    }

    fn place_due(&self, now: f64, dragging: bool) -> bool {
        !dragging && self.place_changed_at.is_some_and(|at| now - at >= SAVE_DELAY)
    }

    fn refresh_due(&self, now: f64) -> bool {
        self.edited_at.is_none() && now - self.refreshed_at >= REFRESH
    }
}

#[derive(Clone, Default)]
pub struct Stickies {
    account: String,
    loaded: bool,
    pub list: Vec<Sticky>,
    /// Stickies whose window was closed; their notes are taken off the desktop next.
    closing: Vec<i64>,
    /// The sticky whose note the user wants to see in the app.
    opening: Option<i64>,
}

/// What [`Stickies::settle`] changed for the rest of the app.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Settled {
    /// The board has to read its notes again.
    pub notes_changed: bool,
    /// The note to open in the app.
    pub open: Option<PersonalNote>,
}

/// The stickies of an account with their notes.
///
/// # Errors
/// Returns the SQLite error.
pub fn read_stickies(notes: &PersonalNotes<'_>) -> Result<Vec<(StickyPlacement, PersonalNote)>> {
    let mut list = Vec::new();
    for placement in notes.stickies()?.into_iter().take(MAX_STICKIES) {
        if let Some(note) = notes.load(placement.note_id)? {
            list.push((placement, note));
        }
    }
    Ok(list)
}

/// Pin the note of `placement` to the desktop.
///
/// # Errors
/// The note is gone or in the trash, or SQLite failed.
pub fn pin(notes: &PersonalNotes<'_>, placement: StickyPlacement) -> Result<PersonalNote> {
    let note = notes
        .load(placement.note_id)?
        .filter(|note| note.deleted_at_ms.is_none())
        .ok_or_else(|| anyhow!("Ghi chú không còn khả dụng"))?;
    notes.save_sticky(placement)?;
    Ok(note)
}

fn log_failure(what: &str, result: Result<()>) -> bool {
    if let Err(error) = &result {
        crate::logger::log_error("notes", &format!("desktop note {what}: {error}"));
    }
    result.is_ok()
}

impl Stickies {
    /// Whether the stickies of `account` still have to be read. Asking is enough: the ones of
    /// another account are dropped, and a failed read is not tried again.
    pub fn wants_read(&mut self, account: &str) -> bool {
        if self.loaded && self.account == account {
            return false;
        }
        *self = Self { account: account.to_owned(), loaded: true, ..Self::default() };
        true
    }

    /// [`read_stickies`] came back.
    pub fn came(&mut self, read: Result<Vec<(StickyPlacement, PersonalNote)>>, now: f64) {
        match read {
            Ok(list) => self.list = list.into_iter().map(|(place, note)| Sticky::new(place, note, now)).collect(),
            Err(error) => {
                log_failure("list not loaded", Err(error));
            }
        }
    }

    /// The stickies to show while the conversations `hidden` wait for their PIN.
    pub fn shown<'a>(&'a self, hidden: &'a HashSet<String>) -> impl Iterator<Item = &'a Sticky> {
        self.list.iter().filter(|sticky| !sticky.note.is_from(hidden))
    }

    pub fn is_pinned(&self, note_id: i64) -> bool {
        self.list.iter().any(|sticky| sticky.placement.note_id == note_id)
    }

    /// Where a new sticky goes: inside the top right corner of the app window, of which `corner`
    /// is the right and top edge.
    ///
    /// # Errors
    /// Why no more notes can be pinned.
    pub fn place_for(&self, note_id: i64, corner: Option<(f32, f32)>) -> Result<StickyPlacement, String> {
        if self.list.len() >= MAX_STICKIES {
            return Err(format!("Chỉ dán được tối đa {MAX_STICKIES} ghi chú lên màn hình. Hãy gỡ bớt một ghi chú."));
        }
        let (width, height) = (StickyPlacement::DEFAULT_WIDTH, StickyPlacement::DEFAULT_HEIGHT);
        let offset = CASCADE * self.list.len() as f32;
        let (x, y) = corner.map_or((120.0 + offset, 120.0 + offset), |(right, top)| {
            (right - width - 24.0 - offset, top + 72.0 + offset)
        });
        Ok(StickyPlacement { note_id, x, y, width, height, on_top: true }.sanitized())
    }

    /// [`pin`] put `note` on the desktop.
    pub fn pinned(&mut self, placement: StickyPlacement, note: PersonalNote, now: f64) {
        self.list.push(Sticky::new(placement, note, now));
    }

    /// Take in what the user did in the window at `index`.
    pub fn input(&mut self, index: usize, input: StickyInput, now: f64) {
        let Some(sticky) = self.list.get_mut(index) else {
            return;
        };
        if input.edited {
            sticky.edited_at = Some(now);
            sticky.edits += 1;
        }
        if input.close {
            self.closing.push(sticky.placement.note_id);
            return;
        }
        if input.open_in_app {
            self.opening = Some(sticky.placement.note_id);
        }
        if input.toggle_on_top {
            sticky.placement.on_top = !sticky.placement.on_top;
            sticky.place_changed_at = Some(now - SAVE_DELAY);
            sticky.moves += 1;
        }
        if let Some([x, y, width, height]) = input.place {
            let seen = StickyPlacement { x, y, width, height, ..sticky.placement };
            if seen != sticky.placement {
                sticky.placement = seen;
                sticky.place_changed_at = Some(now);
                sticky.moves += 1;
            }
        }
    }

    /// Whether [`Self::settle`] has something to read or write. `open` is the note open in the
    /// app, `dragging` tells that a mouse button is down.
    pub fn is_due(&self, now: f64, open: Option<i64>, dragging: bool) -> bool {
        !self.closing.is_empty()
            || self.opening.is_some()
            || self.list.iter().any(|s| s.save_due(now, open) || s.place_due(now, dragging) || s.refresh_due(now))
    }

    /// Write and read everything that is due, and close the windows the user closed. A window
    /// whose text cannot be saved stays, so the text is not lost.
    pub fn settle(
        &mut self,
        notes: &PersonalNotes<'_>,
        now: f64,
        now_ms: i64,
        open: Option<i64>,
        dragging: bool,
    ) -> Settled {
        let mut settled = Settled::default();
        let mut gone = std::mem::take(&mut self.closing);
        let opening = self.opening.take();
        for sticky in &mut self.list {
            let id = sticky.placement.note_id;
            let leaving = gone.contains(&id) || opening == Some(id);
            if sticky.save_due(now, open) || (leaving && sticky.is_unsaved() && open != sticky.note.id) {
                let revision = sticky.note.revision;
                sticky.save(notes, now, now_ms);
                settled.notes_changed |= sticky.note.revision != revision;
                if leaving && sticky.is_unsaved() {
                    gone.retain(|other| *other != id);
                    continue;
                }
            }
            if gone.contains(&id) {
                continue;
            }
            if opening == Some(id) {
                settled.open = Some(sticky.note.clone());
            }
            if sticky.place_due(now, dragging) {
                sticky.place_changed_at = None;
                if sticky.placement != sticky.saved_place
                    && log_failure("position not saved", notes.save_sticky(sticky.placement))
                {
                    sticky.saved_place = sticky.placement;
                }
            }
            if sticky.refresh_due(now) {
                sticky.refreshed_at = now;
                match notes.load(id) {
                    Ok(Some(note)) if note.deleted_at_ms.is_none() => {
                        if note.revision != sticky.note.revision {
                            sticky.show(note);
                        } else {
                            sticky.note.inherited = note.inherited;
                        }
                    }
                    Ok(_) => gone.push(id),
                    Err(error) => {
                        log_failure("not refreshed", Err(error));
                    }
                }
            }
        }
        for id in &gone {
            log_failure("not removed", notes.remove_sticky(*id));
        }
        self.list.retain(|sticky| !gone.contains(&sticky.placement.note_id));
        settled
    }

    /// A copy to write and read on another thread, which takes what the user asked for with it. Hand
    /// it back with [`Self::adopt`], or tell [`Self::postpone`], before the next one.
    #[must_use]
    pub fn lend(&mut self) -> Self {
        let copy = self.clone();
        self.closing.clear();
        self.opening = None;
        for sticky in &mut self.list {
            sticky.lent = Some(Lent {
                text: sticky.body.clone(),
                checklist: sticky.checklist.clone(),
                edits: sticky.edits,
                moves: sticky.moves,
            });
        }
        copy
    }

    /// The copy of [`Self::lend`] is back. What the user did meanwhile stays; a sticky that was typed
    /// in while it was being closed closes with the next copy.
    pub fn adopt(&mut self, mut copy: Self) {
        if copy.account != self.account {
            return;
        }
        let closing = &mut self.closing;
        self.list.retain_mut(|sticky| {
            let Some(lent) = sticky.lent.take() else { return true };
            let id = sticky.placement.note_id;
            if let Some(at) = copy.list.iter().position(|done| done.placement.note_id == id) {
                sticky.adopt(copy.list.swap_remove(at), &lent);
                return true;
            }
            let typed = sticky.edits != lent.edits;
            if typed {
                closing.push(id);
            }
            typed
        });
    }

    /// The database could not be opened for [`Self::settle`]: keep every window, and try again
    /// after the usual wait.
    pub fn postpone(&mut self, error: anyhow::Error, now: f64) {
        self.closing.clear();
        self.opening = None;
        for sticky in &mut self.list {
            sticky.lent = None;
            sticky.refreshed_at = now;
            sticky.place_changed_at = sticky.place_changed_at.map(|_| now);
            if sticky.is_unsaved() {
                sticky.failed(&error, now);
            }
        }
        log_failure("not updated", Err(error));
    }

    /// The stored notes of `account` were deleted: nothing is on its desktop any more. Gives back as
    /// new notes what was typed there and not saved, other than in the note `open` in the app.
    #[must_use]
    pub fn were_wiped(&mut self, account: &str, open: Option<i64>) -> Vec<PersonalNote> {
        if self.account != account {
            return Vec::new();
        }
        let wiped = std::mem::take(self);
        let unsaved = wiped.list.into_iter().filter(|sticky| sticky.is_unsaved() && sticky.note.id != open);
        let anew = |sticky: Sticky| {
            let mut note = PersonalNote { body: sticky.body, checklist: sticky.checklist, ..sticky.note };
            note.begin_anew();
            note
        };
        unsaved.map(anew).collect()
    }

    /// Whether the sticky of `note_id` has text that is not saved yet.
    pub fn is_unsaved(&self, note_id: Option<i64>) -> bool {
        self.list.iter().any(|sticky| sticky.note.id == note_id && sticky.is_unsaved())
    }

    /// Whether that text came after the last write, instead of being refused by it.
    pub fn typed_since(&self, note_id: Option<i64>) -> bool {
        self.list.iter().any(|sticky| sticky.note.id == note_id && sticky.is_unsaved() && sticky.error.is_empty())
    }

    /// `note` as its sticky read or wrote it last, when that is newer.
    #[must_use]
    pub fn newest(&self, note: PersonalNote) -> PersonalNote {
        let newer = |sticky: &&Sticky| sticky.note.id == note.id && sticky.note.revision > note.revision;
        self.list.iter().find(newer).map(|sticky| sticky.note.clone()).unwrap_or(note)
    }

    /// Whether text waits to be written, other than that of the note `open` in the app.
    pub fn waits(&self, open: Option<i64>) -> bool {
        self.list.iter().any(|sticky| sticky.is_unsaved() && sticky.note.id != open)
    }

    /// The account whose stickies have text that is not saved yet.
    pub fn unsaved_account(&self) -> Option<&str> {
        self.list.iter().any(Sticky::is_unsaved).then_some(&self.account)
    }

    /// Save all of that text now: the app closes or the account changes. `open` is the note open
    /// in the app, which is edited there. Returns whether nothing is left.
    pub fn save_all(&mut self, notes: &PersonalNotes<'_>, now: f64, now_ms: i64, open: Option<i64>) -> bool {
        let mut saved = true;
        for sticky in self.list.iter_mut().filter(|sticky| sticky.is_unsaved() && sticky.note.id != open) {
            sticky.save(notes, now, now_ms);
            saved &= !sticky.is_unsaved();
        }
        saved
    }

    /// Save that text now, before the note opens in the app. Gives back the note as stored.
    pub fn save_now(
        &mut self,
        notes: &PersonalNotes<'_>,
        note_id: Option<i64>,
        now: f64,
        now_ms: i64,
    ) -> Option<PersonalNote> {
        let sticky = self.list.iter_mut().find(|sticky| sticky.note.id == note_id && sticky.is_unsaved())?;
        sticky.save(notes, now, now_ms);
        (!sticky.is_unsaved()).then(|| sticky.note.clone())
    }
}
