//! Notes pinned to the desktop ("Dán lên màn hình"), each in a window of its own. What is typed there
//! and when it is written is decided in [`crate::app_core::model::note_stickies`].

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::accesskit::Role;
use gpui::{
    div, point, px, size, AnyElement, AnyWindowHandle, App, AppContext, Bounds, Context, Div, Entity,
    InteractiveElement, IntoElement, ParentElement, Pixels, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, TitlebarOptions, WeakEntity, Window, WindowBounds,
    WindowDecorations, WindowOptions,
};
use gpui_component::input::{InputEvent, Textarea, TextareaState};
use gpui_component::{Root, Sizable};

use super::notes_card::card_tool;
use super::notes_page::{now_ms, Then, OTHERS_UNSAVED};
use super::notes_text::note_paper;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::account_manager::is_safe_uin;
use crate::account_reset::BEING_WIPED;
use crate::app_core::app_icon::APP_ICON_PNG;
use crate::app_core::model::note_stickies::{self, read_stickies, Settled, Stickies, Sticky, StickyInput};
use crate::app_core::model::notes::store_anew;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::main_window;
use crate::gpui_ui::scrolling;
use crate::gpui_ui::shell::watch_pointer;
use crate::gpui_ui::shortcuts::Quit;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px, zoom};
use crate::personal_notes::{ChecklistItem, PersonalNote, PersonalNotes, StickyPlacement};
use crate::store::{db_path_for_account, MessageStore};
use crate::ui_core::lucide;
use crate::ui_core::navigation::Page;
use crate::ui_core::note_board::{preview, title_or_untitled};
use crate::ui_core::type_scale::TextRole;

const APP_ID: &str = "1807zalo";
/// How often the windows look whether something is to be written or read.
const LOOK: Duration = Duration::from_millis(500);
/// The window system may still move a window this long after it opened.
const SETTLES: Duration = Duration::from_millis(500);
/// Lines the text has room for at least.
const LINES: usize = 4;
/// Space kept between the text cursor and the edge.
const CARET_ROOM: f32 = 6.0;
/// How far the text stays off the edge while there is a scroll bar.
const BAR_OVER: f32 = 2.0;

/// Window of a pinned note; empty until it is open.
struct Seat {
    note_id: i64,
    window: Option<(AnyWindowHandle, Entity<StickyView>)>,
}

/// The windows of the pinned notes, and the writes under way.
#[derive(Default)]
pub(super) struct StickyWindows {
    seats: Vec<Seat>,
    /// A copy of the stickies is with the store.
    lent: bool,
    /// What waits until all that was typed is written.
    waiting: Vec<Then>,
    look: Option<Task<()>>,
    /// The screen of the account is going: what is still on its way opens nothing.
    left: bool,
}

/// What a window shows.
#[derive(Clone, PartialEq)]
struct Look {
    note: PersonalNote,
    body: String,
    checklist: Vec<ChecklistItem>,
    on_top: bool,
    error: String,
    read_only: bool,
}

impl Look {
    fn title(&self) -> String {
        preview(&title_or_untitled(&self.note), 60)
    }
}

/// Where a note was when its window opened, and what the window system made of it.
struct Opened {
    place: StickyPlacement,
    seen: Bounds<Pixels>,
    at: Instant,
}

pub struct StickyView {
    page: WeakEntity<Workspace>,
    note_id: i64,
    look: Look,
    body: Entity<TextareaState>,
    /// Text that the field and the model agreed on last, as in the fields of the notes page.
    shown: String,
    title: String,
    on_top: bool,
    scroll: ScrollHandle,
    caret: usize,
    opened: Opened,
    _subscriptions: [Subscription; 3],
}

/// Write what was typed in the windows of `stickies`, other than in the note `open` in the app.
pub fn store_stickies(mut stickies: Stickies, open: Option<i64>, now: f64) {
    let Some(uin) = stickies.unsaved_account().map(str::to_owned) else { return };
    crate::store_jobs::shared().submit(db_path_for_account(&uin), "gpui::write_stickies", move |store| {
        stickies.save_all(&PersonalNotes::new(&store.conn, &uin)?, now, now_ms(), open);
        Ok(())
    });
}

/// Store as new notes of `account` what was typed while its login ended and its notes were deleted.
pub fn store_typed(typed: Vec<PersonalNote>, account: &str) {
    if typed.is_empty() {
        return;
    }
    let uin = account.to_owned();
    crate::store_jobs::shared().submit(db_path_for_account(account), "gpui::store_typed_anew", move |store| {
        store_anew(&PersonalNotes::new(&store.conn, &uin)?, &typed, now_ms())
    });
}

impl Workspace {
    /// The open windows of the pinned notes, for tests.
    pub fn sticky_windows(&self) -> Vec<(AnyWindowHandle, Entity<StickyView>)> {
        self.notes.windows.seats.iter().filter_map(|seat| seat.window.clone()).collect()
    }

    /// The note that is open in the app, which its sticky does not edit.
    fn note_in_editor(&self) -> Option<i64> {
        self.open_draft().and_then(|draft| draft.note.id)
    }

    /// "Dán lên màn hình": show the note as a window of its own next to the app.
    pub(super) fn pin_note_to_desktop(&mut self, note_id: i64, cx: &mut Context<Self>) {
        let main = self.corner.read(cx).main();
        cx.spawn(async move |view, cx| {
            let corner = main.update(cx, |_, window, cx| {
                let (bounds, zoom) = (window.bounds(), zoom(cx));
                (bounds.right().as_f32() / zoom, bounds.top().as_f32() / zoom)
            });
            let _ = view.update(cx, |view, cx| view.pin_note(note_id, corner.ok(), cx));
        })
        .detach();
    }

    fn pin_note(&mut self, note_id: i64, corner: Option<(f32, f32)>, cx: &mut Context<Self>) {
        let stickies = &self.notes.data.stickies;
        if stickies.is_pinned(note_id) {
            let seat = self.notes.windows.seats.iter().find(|seat| seat.note_id == note_id);
            if let Some((window, _)) = seat.and_then(|seat| seat.window.clone()) {
                cx.defer(move |cx| _ = window.update(cx, |_, window, _| window.activate_window()));
            }
            return cx.emit(WorkspaceEvent::Told(note_stickies::ALREADY_THERE.to_owned()));
        }
        let placement = match stickies.place_for(note_id, corner) {
            Ok(placement) => placement,
            Err(full) => return cx.emit(WorkspaceEvent::Told(full)),
        };
        let uin = self.account.uin.clone();
        let pin =
            move |store: &mut MessageStore| note_stickies::pin(&PersonalNotes::new(&store.conn, &uin)?, placement);
        self.on_store("gpui::pin_note", pin, cx, move |view, note, cx| match note {
            Ok(note) => {
                let now = view.notes.time(cx);
                let stickies = &mut view.notes.data.stickies;
                if !stickies.is_pinned(note_id) {
                    stickies.pinned(placement, note, now);
                }
                cx.emit(WorkspaceEvent::Told(note_stickies::PINNED.to_owned()));
                view.follow_stickies(cx);
            }
            Err(error) => cx.emit(WorkspaceEvent::Failed(format!("Chưa dán được ghi chú: {error}"))),
        });
    }

    /// Open and close windows so that every pinned note has one, but none while the app is locked
    /// or changes the account.
    pub(super) fn follow_stickies(&mut self, cx: &mut Context<Self>) {
        if self.notes.windows.left {
            return;
        }
        let uin = self.account.uin.clone();
        if !self.switching && is_safe_uin(&uin) && self.notes.data.stickies.wants_read(&uin) {
            let read = move |store: &mut MessageStore| read_stickies(&PersonalNotes::new(&store.conn, &uin)?);
            self.on_store("gpui::read_stickies", read, cx, |view, read, cx| {
                let now = view.notes.time(cx);
                let pinned_meanwhile = std::mem::take(&mut view.notes.data.stickies.list);
                view.notes.data.stickies.came(read.map_err(anyhow::Error::msg), now);
                let known = &mut view.notes.data.stickies;
                let new = pinned_meanwhile.into_iter().filter(|sticky| !known.is_pinned(sticky.placement.note_id));
                let new: Vec<_> = new.collect();
                known.list.extend(new);
                view.follow_stickies(cx);
            });
        }
        let shown: Vec<_> = match self.notes.seat.locked || self.switching || !self.loaded {
            true => Vec::new(),
            false => {
                let notes = &self.notes.data;
                notes.stickies.shown(notes.hidden_threads()).map(|sticky| sticky.placement).collect()
            }
        };
        let seats = &mut self.notes.windows.seats;
        for seat in seats.extract_if(.., |seat| !shown.iter().any(|place| place.note_id == seat.note_id)) {
            close_window(seat, cx);
        }
        for placement in shown {
            if !seats.iter().any(|seat| seat.note_id == placement.note_id) {
                seats.push(Seat { note_id: placement.note_id, window: None });
                let page = cx.weak_entity();
                cx.defer(move |cx| open_window(page, placement, cx));
            }
        }
        if self.notes.windows.look.is_none() && !self.notes.data.stickies.list.is_empty() {
            self.notes.windows.look = Some(cx.spawn(async move |view, cx| loop {
                cx.background_executor().timer(LOOK).await;
                if !view.update(cx, |view, cx| view.look_at_stickies(cx)).unwrap_or(false) {
                    return;
                }
            }));
        }
    }

    /// Returns whether to look again later.
    fn look_at_stickies(&mut self, cx: &mut Context<Self>) -> bool {
        let goes_on = !self.notes.data.stickies.list.is_empty();
        if goes_on {
            self.settle_stickies(cx);
        } else {
            self.notes.windows.look = None;
        }
        goes_on
    }

    /// Write and read what is due.
    fn settle_stickies(&mut self, cx: &mut Context<Self>) {
        let (now, open) = (self.notes.time(cx), self.note_in_editor());
        if !self.wiping && !self.notes.windows.lent && self.notes.data.stickies.is_due(now, open, false) {
            self.write_stickies(false, cx);
        }
    }

    /// `all`: also what was typed a moment ago.
    fn write_stickies(&mut self, all: bool, cx: &mut Context<Self>) {
        if self.wiping {
            if !std::mem::take(&mut self.notes.windows.waiting).is_empty() {
                cx.emit(WorkspaceEvent::Told(BEING_WIPED.to_owned()));
            }
            return;
        }
        if self.notes.windows.lent {
            return;
        }
        let waited = if all { std::mem::take(&mut self.notes.windows.waiting) } else { Vec::new() };
        let (now, open, uin) = (self.notes.time(cx), self.note_in_editor(), self.account.uin.clone());
        let mut copy = self.notes.data.stickies.lend();
        self.notes.windows.lent = true;
        let write = move |store: &mut MessageStore| {
            let notes = PersonalNotes::new(&store.conn, &uin)?;
            let was_unsaved = all && copy.unsaved_account().is_some();
            if was_unsaved {
                copy.save_all(&notes, now, now_ms(), open);
            }
            let mut settled = copy.settle(&notes, now, now_ms(), open, false);
            settled.notes_changed |= was_unsaved;
            Ok((copy, settled))
        };
        self.on_store("gpui::write_stickies", write, cx, move |view, written, cx| {
            view.notes.windows.lent = false;
            if !view.notes.windows.left {
                view.stickies_written(written, waited, cx);
            }
        });
    }

    fn stickies_written(
        &mut self,
        written: Result<(note_stickies::Stickies, Settled), String>,
        waited: Vec<Then>,
        cx: &mut Context<Self>,
    ) {
        let mut opens = None;
        match written {
            Ok((copy, settled)) => {
                self.notes.data.stickies.adopt(copy);
                if settled.notes_changed {
                    self.reload_notes(cx);
                }
                opens = settled.open;
            }
            Err(error) => {
                let now = self.notes.time(cx);
                self.notes.data.stickies.postpone(anyhow::Error::msg(error), now);
            }
        }
        cx.notify();
        self.follow_stickies(cx);
        if let Some(note) = opens {
            self.open_sticky_in_app(note, cx);
        }
        for then in waited {
            then(self, cx);
        }
        if self.notes.windows.waiting.is_empty() {
            self.settle_stickies(cx);
        } else {
            self.write_stickies(true, cx);
        }
    }

    /// Write what was typed in the windows, then do `then`, also when that failed.
    fn once_stickies_are_stored(&mut self, then: Then, cx: &mut Context<Self>) {
        self.notes.windows.waiting.push(then);
        self.write_stickies(true, cx);
    }

    /// Do `then` with `note` as it is with what was typed in its window a moment ago.
    pub(super) fn with_sticky_text(
        &mut self,
        note: PersonalNote,
        then: impl FnOnce(&mut Self, PersonalNote, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.take_sticky_words(cx);
        let stickies = &self.notes.data.stickies;
        if !stickies.is_unsaved(note.id) || self.note_in_editor() == note.id {
            let note = stickies.newest(note);
            return then(self, note, cx);
        }
        let with_text = move |view: &mut Self, cx: &mut Context<Self>| {
            if view.sticky_goes_on(note.id) {
                return view.with_sticky_text(note, then, cx);
            }
            let note = view.notes.data.stickies.newest(note);
            then(view, note, cx);
        };
        self.once_stickies_are_stored(Box::new(with_text), cx);
    }

    /// Whether the user typed in the window of this note since it was written.
    pub(super) fn sticky_goes_on(&self, note_id: Option<i64>) -> bool {
        self.notes.data.stickies.typed_since(note_id) && self.note_in_editor() != note_id
    }

    /// `note` as it was read or written last, for its window or its card.
    pub(super) fn newest_note(&self, note: PersonalNote) -> PersonalNote {
        let note = self.notes.data.stickies.newest(note);
        let newer = |card: &&PersonalNote| card.id == note.id && card.revision > note.revision;
        self.notes.data.board.notes.iter().find(newer).cloned().unwrap_or(note)
    }

    /// Take the words that input methods are still putting together in the windows.
    pub(super) fn take_sticky_words(&mut self, cx: &mut Context<Self>) {
        for (_, view) in self.sticky_windows() {
            let (note_id, text) = view.update(cx, |view, cx| (view.note_id, view.take_text(cx)));
            if let Some(text) = text {
                let input = StickyInput { edited: true, ..StickyInput::default() };
                self.sticky_input(note_id, |sticky| sticky.body = text, input, cx);
            }
        }
    }

    /// Whether something typed in the windows is not written yet. A note that is open in the app is
    /// stored from there.
    pub(super) fn stickies_wait(&self) -> bool {
        self.notes.data.stickies.waits(self.note_in_editor())
    }

    /// Do `then` before the app ends, unless something typed in the windows cannot be written.
    pub(super) fn quit_after_stickies(&mut self, then: Then, cx: &mut Context<Self>) {
        if !self.stickies_wait() {
            return then(self, cx);
        }
        let end = |view: &mut Self, cx: &mut Context<Self>| {
            if view.stickies_wait() {
                cx.emit(WorkspaceEvent::Failed(OTHERS_UNSAVED.to_owned()));
            } else {
                then(view, cx);
            }
        };
        self.once_stickies_are_stored(Box::new(end), cx);
    }

    /// Another account is coming, or none: write what was typed and close the windows. During a
    /// wipe it stays, for what comes after that.
    pub(super) fn leave_stickies(&mut self, cx: &mut Context<Self>) {
        if !self.wiping {
            store_stickies(std::mem::take(&mut self.notes.data.stickies), self.note_in_editor(), self.notes.time(cx));
        }
        let gone = StickyWindows { left: true, ..StickyWindows::default() };
        for seat in std::mem::replace(&mut self.notes.windows, gone).seats {
            close_window(seat, cx);
        }
    }

    /// Store what was typed in the windows while the notes behind them were deleted.
    pub fn store_typed_anew(&mut self, typed: Vec<PersonalNote>, cx: &mut Context<Self>) {
        if typed.is_empty() {
            return;
        }
        let uin = self.account.uin.clone();
        let store =
            move |store: &mut MessageStore| store_anew(&PersonalNotes::new(&store.conn, &uin)?, &typed, now_ms());
        self.on_store("gpui::store_typed_anew", store, cx, |view, stored, cx| {
            if let Err(error) = stored {
                cx.emit(WorkspaceEvent::Failed(format!("Chưa lưu được ghi chú: {error}")));
            }
            view.reload_notes(cx);
        });
    }

    fn open_sticky_in_app(&mut self, note: PersonalNote, cx: &mut Context<Self>) {
        self.show_notes_page(cx);
        if self.page() == Page::Notes {
            self.edit_note(note, None, cx);
            main_window::come_forward(cx);
        }
    }

    /// What the user did in the window of `note_id`.
    fn sticky_input(
        &mut self,
        note_id: i64,
        change: impl FnOnce(&mut Sticky),
        input: StickyInput,
        cx: &mut Context<Self>,
    ) {
        let now = self.notes.time(cx);
        let stickies = &mut self.notes.data.stickies;
        let Some(index) = stickies.list.iter().position(|sticky| sticky.placement.note_id == note_id) else { return };
        change(&mut stickies.list[index]);
        stickies.input(index, input, now);
        cx.notify();
        if input.close || input.open_in_app || input.toggle_on_top {
            self.settle_stickies(cx);
        }
    }

    fn sticky_look(&self, note_id: i64) -> Option<Look> {
        let sticky = self.notes.data.stickies.list.iter().find(|sticky| sticky.placement.note_id == note_id)?;
        Some(Look {
            note: sticky.note.clone(),
            body: sticky.body.clone(),
            checklist: sticky.checklist.clone(),
            on_top: sticky.placement.on_top,
            error: sticky.error.clone(),
            read_only: self.note_in_editor() == sticky.note.id,
        })
    }

    fn sticky_opened(&mut self, note_id: i64, window: AnyWindowHandle, view: Entity<StickyView>, cx: &mut App) {
        let seat = Seat { note_id, window: Some((window, view)) };
        match self.notes.windows.seats.iter_mut().find(|seat| seat.note_id == note_id && seat.window.is_none()) {
            Some(waiting) => *waiting = seat,
            None => close_window(seat, cx),
        }
    }
}

fn close_window(seat: Seat, cx: &mut App) {
    if let Some((window, _)) = seat.window {
        cx.defer(move |cx| _ = window.update(cx, |_, window, _| window.remove_window()));
    }
}

/// On Linux the window manager chooses the place of a new window, so it is moved to its own then.
fn open_window(page: WeakEntity<Workspace>, place: StickyPlacement, cx: &mut App) {
    let note_id = place.note_id;
    let Some(look) = page.upgrade().and_then(|page| page.read(cx).sticky_look(note_id)) else { return };
    let zoom = zoom(cx);
    let scaled = |width: f32, height: f32| size(px(width * zoom), px(height * zoom));
    let bounds = Bounds::new(point(px(place.x * zoom), px(place.y * zoom)), scaled(place.width, place.height));
    let screen = cx.displays().into_iter().find(|screen| screen.bounds().contains(&bounds.center()));
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions { title: Some(window_title(&look).into()), ..TitlebarOptions::default() }),
        window_decorations: Some(WindowDecorations::Server),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id: screen.map(|screen| screen.id()),
        window_min_size: Some(scaled(StickyPlacement::MIN_WIDTH, StickyPlacement::MIN_HEIGHT)),
        app_id: Some(APP_ID.into()),
        icon: image::load_from_memory(APP_ICON_PNG).ok().map(|icon| Arc::new(icon.into_rgba8())),
        focus: false,
        ..WindowOptions::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        let view = cx.new(|cx| StickyView::new(page.clone(), place, look, window, cx));
        let (handle, shown) = (window.window_handle(), view.clone());
        cx.defer(move |cx| {
            if page.update(cx, |page, cx| page.sticky_opened(note_id, handle, shown, cx)).is_err() {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            } else if cfg!(target_os = "linux") {
                let _ = handle.update(cx, |_, window, cx| {
                    main_window::place(bounds, window.scale_factor(), window, cx);
                });
            }
        });
        cx.new(|cx| Root::new(view, window, cx))
    });
    cx.spawn(async move |_| {
        if let Err(error) = opened.await {
            crate::logger::log_error("gpui::note_stickies", &format!("{error:#}"));
        }
    })
    .detach();
}

fn window_title(look: &Look) -> String {
    format!("{} — Ghi chú", look.title())
}

impl StickyView {
    fn new(
        page: WeakEntity<Workspace>,
        place: StickyPlacement,
        look: Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let body = cx.new(|cx| {
            let mut body = TextareaState::new(window, cx).context_menu(false).placeholder("Ghi nội dung…");
            body.set_value(look.body.clone(), window, cx);
            body.set_auto_grow(LINES, usize::MAX, cx);
            body
        });
        let typed = cx.subscribe(&body, |view: &mut Self, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                view.type_text(cx);
            }
        });
        let moved = cx.observe_window_bounds(window, |view, window, cx| view.moved(window, cx));
        let changed = match page.upgrade() {
            Some(page) => cx.observe(&page, |view, page, cx| view.follow(page.read(cx).sticky_look(view.note_id), cx)),
            None => Subscription::new(|| {}),
        };
        let closing = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            let ask = |view: &mut Self, cx: &mut Context<Self>| {
                view.ask(StickyInput { close: true, ..StickyInput::default() }, cx);
            };
            let is_kept = closing.update(cx, |view, cx| {
                ask(view, cx);
                view.page.upgrade().is_some()
            });
            !is_kept.unwrap_or(false)
        });
        main_window::set_on_top(look.on_top, window, cx);
        Self {
            page,
            note_id: place.note_id,
            shown: look.body.clone(),
            title: window_title(&look),
            on_top: look.on_top,
            look,
            body,
            scroll: ScrollHandle::new(),
            caret: 0,
            opened: Opened { place, seen: window.bounds(), at: cx.background_executor().now() },
            _subscriptions: [typed, moved, changed],
        }
    }

    /// The text field, for tests.
    pub fn body(&self) -> &Entity<TextareaState> {
        &self.body
    }

    /// Whether the note is edited in the app instead.
    pub fn is_read_only(&self) -> bool {
        self.look.read_only
    }

    fn follow(&mut self, look: Option<Look>, cx: &mut Context<Self>) {
        if let Some(look) = look.filter(|look| *look != self.look) {
            self.look = look;
            cx.notify();
        }
    }

    /// What the field says, unless that was passed on already.
    fn take_text(&mut self, cx: &App) -> Option<String> {
        let text = self.body.read(cx).value().to_string();
        (text != self.shown).then(|| {
            self.shown.clone_from(&text);
            text
        })
    }

    fn type_text(&mut self, cx: &mut App) {
        if let Some(text) = self.take_text(cx) {
            self.edit(|sticky| sticky.body = text, cx);
        }
    }

    /// Tell the model what the user did here.
    fn ask(&mut self, input: StickyInput, cx: &mut App) {
        if input.close || input.open_in_app {
            self.type_text(cx);
        }
        let _ = self.page.update(cx, |page, cx| page.sticky_input(self.note_id, |_| {}, input, cx));
    }

    fn edit(&self, change: impl FnOnce(&mut Sticky), cx: &mut App) {
        let input = StickyInput { edited: true, ..StickyInput::default() };
        let _ = self.page.update(cx, |page, cx| page.sticky_input(self.note_id, change, input, cx));
    }

    /// The window was moved or resized. The place is kept as a change of the one it was opened at:
    /// window systems count their frame differently.
    fn moved(&mut self, window: &Window, cx: &mut Context<Self>) {
        let now = window.bounds();
        if cx.background_executor().now().saturating_duration_since(self.opened.at) < SETTLES {
            self.opened.seen = now;
            return;
        }
        if window.is_maximized() || main_window::is_minimized(window) {
            return;
        }
        let (zoom, StickyPlacement { x, y, width, height, .. }) = (zoom(cx), self.opened.place);
        let since = |now: Pixels, then: Pixels| (now - then).as_f32() / zoom;
        let seen = self.opened.seen;
        let place = [
            x + since(now.origin.x, seen.origin.x),
            y + since(now.origin.y, seen.origin.y),
            width + since(now.size.width, seen.size.width),
            height + since(now.size.height, seen.size.height),
        ];
        self.ask(StickyInput { place: Some(place), ..StickyInput::default() }, cx);
    }

    /// Bring the field and the window to what the model says.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.look.body != self.shown && *self.body.read(cx).value() == *self.shown {
            self.shown.clone_from(&self.look.body);
            let text = self.shown.clone();
            self.body.update(cx, |body, cx| body.set_value(text, window, cx));
        }
        let title = window_title(&self.look);
        if self.title != title {
            window.set_window_title(&title);
            self.title = title;
        }
        if std::mem::replace(&mut self.on_top, self.look.on_top) != self.look.on_top {
            main_window::set_on_top(self.look.on_top, window, cx);
        }
        if self.body.read(cx).cursor() != self.caret {
            cx.on_next_frame(window, Self::follow_caret);
        }
    }

    /// Scroll the text cursor into view after it moved.
    fn follow_caret(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let body = self.body.read(cx);
        let (cursor, view) = (body.cursor(), self.scroll.bounds());
        let Some(caret) = body.prepaint_caret_geometry().filter(|_| view.size.height > px(0.0)) else { return };
        self.caret = cursor;
        let (caret, room) = (caret.cursor_bounds(), pt_px(CARET_ROOM, window));
        let above = (view.top() + room - caret.top()).max(px(0.0));
        let below = (caret.bottom() + room - view.bottom()).max(px(0.0));
        if above > px(0.0) || below > px(0.0) {
            let offset = self.scroll.offset();
            self.scroll.set_offset(point(offset.x, offset.y + if above > px(0.0) { above } else { -below }));
            cx.notify();
        }
    }

    fn header(&self, ink: gpui::Hsla, soft: gpui::Hsla, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let act = |input: StickyInput| -> ClickHandler {
            std::rc::Rc::new(cx.listener(move |view, _, _, cx| view.ask(input, cx)))
        };
        let nothing = StickyInput::default();
        let (pin, pin_hint) = match self.look.on_top {
            true => (lucide::PIN_OFF, "Bỏ luôn ở trên cùng"),
            false => (lucide::PIN, "Luôn ở trên cùng"),
        };
        let tools = [
            ("sticky-top", pin, pin_hint, act(StickyInput { toggle_on_top: true, ..nothing })),
            ("sticky-open", lucide::PENCIL, "Mở trong ứng dụng", act(StickyInput { open_in_app: true, ..nothing })),
            ("sticky-close", lucide::X, "Gỡ khỏi màn hình", act(StickyInput { close: true, ..nothing })),
        ];
        let tools = tools.map(|(id, glyph, hint, act)| card_tool(id, glyph, hint, soft, act, window, cx));
        let title = div().flex_1().min_w_0().truncate().role_text(TextRole::Title).text_color(ink);
        let title = title.font_weight(gpui::FontWeight::SEMIBOLD).child(self.look.title());
        div().flex().flex_none().items_center().gap(pt(6.0)).child(title).children(tools)
    }

    fn check(
        &self,
        index: usize,
        (ink, soft): (gpui::Hsla, gpui::Hsla),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let item = &self.look.checklist[index];
        let (text, was) = (SharedString::from(preview(&item.text, 120)), item.checked);
        let tick = cx.listener(move |view, _, _, cx| {
            let set = move |sticky: &mut Sticky| {
                if let Some(item) = sticky.checklist.get_mut(index) {
                    item.checked = !was;
                }
            };
            view.edit(set, cx);
        });
        let pal = palette(cx);
        let mark = div().flex().flex_none().items_center().justify_center().size(pt(14.0)).rounded(pt(4.0));
        let mark = mark.border(pt(1.0)).border_color(pal.border).bg(pal.bg_input).text_color(pal.text_primary);
        let mark = mark.children(was.then(|| icon(lucide::CHECK, 11.0)));
        let words = div().flex_1().min_w_0().text_color(if was { soft } else { ink }).child(text.clone());
        Press::new(("sticky-check", index), text)
            .toggle(Role::CheckBox, was)
            .enabled(!self.look.read_only)
            .on_click(Some(std::rc::Rc::new(tick)))
            .render(window, cx)
            .gap(pt(4.0))
            .role_text(TextRole::Label)
            .child(mark)
            .child(if was { words.line_through() } else { words })
            .into_any_element()
    }
}

/// The app is quit from its main window, which asks about unsaved work.
fn quit_elsewhere(_: &Quit, _: &mut Window, _: &mut App) {}

impl Render for StickyView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.settle(window, cx);
        let pal = palette(cx);
        let (paper, ink) = note_paper(&pal, self.look.note.color).unwrap_or((pal.bg_elevated, pal.text_primary));
        let soft = ink.opacity(200.0 / 255.0);
        let caption =
            |text: &str, ink| div().flex_none().role_text(TextRole::Caption).text_color(ink).child(text.to_owned());
        let read_only = self.look.read_only;
        let body =
            Textarea::new(&self.body).xsmall().appearance(false).aria_label("Nội dung ghi chú").disabled(read_only);
        let body =
            div().w_full().flex_none().pt(pt(2.0)).pb(pt(5.0)).child(body.role_text(TextRole::Body).text_color(ink));
        let checks: Vec<_> =
            (0..self.look.checklist.len()).map(|index| self.check(index, (ink, soft), window, cx)).collect();
        let overflows = self.scroll.max_offset().y > px(0.0);
        let content = div()
            .id("sticky-content")
            .flex()
            .flex_col()
            .size_full()
            .gap(pt(6.0))
            .pr(pt(if overflows { BAR_OVER } else { 0.0 }))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(body)
            .children(checks);
        let bar = overflows.then(|| scrolling::bar(&self.scroll, window, cx));
        let content = div().relative().flex_1().min_h_0().child(content).children(bar);
        let lock = self.page.upgrade().map(|page| page.read(cx).corner.read(cx).lock().clone());
        let keys = lock.clone();
        div()
            .on_action(quit_elsewhere)
            .capture_key_down(move |_, _, cx| {
                if let Some(lock) = &keys {
                    lock.update(cx, |lock, cx| lock.note_activity(cx));
                }
            })
            .flex()
            .flex_col()
            .size_full()
            .p(pt(10.0))
            .gap(pt(6.0))
            .bg(paper)
            .child(self.header(ink, soft, window, cx))
            .children(read_only.then(|| caption(note_stickies::READ_ONLY, soft)))
            .children((!self.look.error.is_empty()).then(|| caption(&self.look.error, ink)))
            .child(if read_only { content.opacity(0.5) } else { content })
            .children(lock.map(watch_pointer))
    }
}
