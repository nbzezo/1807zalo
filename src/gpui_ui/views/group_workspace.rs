//! "Workspace nhóm" of the conversation info panel: the user's own note about a group, how busy the
//! group is, and the words they watch its messages for.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    div, AnyElement, App, AppContext, ClickEvent, ClipboardItem, Context, Div, ElementId, Entity, Focusable, Hsla,
    IntoElement, ParentElement, SharedString, Styled, Subscription, Task, Window,
};
use gpui_component::input::{InputEvent, InputState, Textarea, TextareaState};
use gpui_component::Sizable;

use super::workspace::{Workspace, WorkspaceEvent};
use crate::account_reset::BEING_WIPED;
use crate::app_core::model::group_workspace::{self as model, GroupWorkspace, Match, Watch};
use crate::gpui_ui::components::check_box::check_box;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::text::{icon, sign, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt};
use crate::group_stats::GroupStats;
use crate::privacy_flag::{self, PrivacyFlagView, PrivacyFlags, SaveOutcome};
use crate::store::{db_path_for_account, MessageStore};
use crate::store_reads::{self, StoreRead, StoreReadKind};
use crate::store_writes::{self, StoreWriteKind};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

/// Lines of the note at first, and before it scrolls.
const NOTE_LINES: (usize, usize) = (3, 200);
/// Between two rows.
const GAP: f32 = 6.0;
/// Room for the bars of the last days, and between them.
const BARS: (f32, f32) = (28.0, 6.0);
/// Time after which saving is tried again while nothing may be written.
const WAIT: Duration = Duration::from_secs(1);

/// The fields of one group. Another group gets its own, so undo never brings back foreign text.
struct Fields {
    thread_id: String,
    note: Entity<TextareaState>,
    /// The note the field shows, once it was read.
    shown: Option<String>,
    word: Entity<InputState>,
    _subscriptions: [Subscription; 2],
}

#[derive(Default)]
pub(super) struct GroupWork {
    pub model: GroupWorkspace,
    pub flags: PrivacyFlags,
    /// Counts the frames of the main screen, to tell when the section is opened again.
    pub frame: u64,
    fields: Option<Fields>,
    /// Saves the notes when the user pauses.
    saver: Option<Task<()>>,
}

/// Text that is pressed like a button, without a frame.
pub(super) fn text_press(
    id: impl Into<ElementId>,
    text: &'static str,
    ink: Hsla,
    hint: Option<&'static str>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let press = Press::new(id, text).tooltip(hint.map(SharedString::from)).on_click(Some(Rc::new(on_click)));
    press.render(window, cx).role_text(TextRole::Caption).text_color(ink).whitespace_nowrap().child(written(text))
}

/// The same for one small icon.
pub(super) fn icon_press(
    id: impl Into<ElementId>,
    glyph: &'static str,
    ink: Hsla,
    hint: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let press = Press::new(id, hint).tooltip(Some(hint.into())).on_click(Some(Rc::new(on_click)));
    press.render(window, cx).text_color(ink).child(icon(glyph, 10.5))
}

/// Row with something at each end.
pub(super) fn ends(left: impl IntoElement, right: impl IntoElement) -> Div {
    let left = div().flex_1().min_w_0().child(left);
    div().flex().items_center().gap(pt(8.0)).child(left).child(div().flex_none().child(right))
}

impl Workspace {
    /// The notes, words and numbers of the groups.
    pub fn group_workspace(&self) -> &GroupWorkspace {
        &self.group_work.model
    }

    /// The field of the note of the group that was drawn last.
    pub fn group_note_field(&self) -> Option<&Entity<TextareaState>> {
        self.group_work.fields.as_ref().map(|fields| &fields.note)
    }

    /// The field of the word to watch for in that group.
    pub fn group_word_field(&self) -> Option<&Entity<InputState>> {
        self.group_work.fields.as_ref().map(|fields| &fields.word)
    }

    /// Read what is stored about a group, unless it is here.
    pub fn load_group_workspace(&mut self, thread_id: &str, cx: &mut Context<Self>) {
        if self.wiping || !self.group_work.model.read_due(thread_id) {
            return;
        }
        let (asked, id) = (StoreReadKind::GroupNote { thread_id: thread_id.to_owned() }, thread_id.to_owned());
        let read = move |store: &mut MessageStore| store_reads::run(asked, store, "");
        self.on_store("gpui::group_note", read, cx, move |view, read, cx| {
            let stored = match read {
                Ok(StoreRead::GroupNote { note, keywords, .. }) => Ok((note, keywords)),
                Ok(_) => return,
                Err(error) => Err(error),
            };
            view.group_work.model.came(&id, stored);
            cx.notify();
        });
    }

    fn write_note(&self, note: StoreWriteKind, cx: &Context<Self>) {
        let StoreWriteKind::GroupNote { thread_id, text, .. } = &note else { return };
        let (id, text) = (thread_id.clone(), text.clone());
        let write = move |store: &mut MessageStore| store_writes::run(&note, store).map(drop);
        self.on_store("gpui::group_note_save", write, cx, move |view, stored, cx| {
            if let Err(error) = &stored {
                crate::logger::log_error("gpui::group_note", error);
            }
            view.group_work.model.saved(&id, &text, stored.is_ok(), cx.background_executor().now());
            view.save_notes_later(cx);
            cx.notify();
        });
    }

    /// Save the notes that changed as soon as the user pauses.
    pub(super) fn save_notes_later(&mut self, cx: &mut Context<Self>) {
        self.group_work.saver = Some(cx.spawn(async move |view, cx| loop {
            let next = view.update(cx, |view, cx| {
                let now = cx.background_executor().now();
                let due =
                    if view.wiping { Vec::new() } else { view.group_work.model.saves_due(&view.data.threads, now) };
                due.into_iter().for_each(|note| view.write_note(note, cx));
                let next = view.group_work.model.next_save(&view.data.threads, now);
                next.map(|wait| if view.wiping { wait.max(WAIT) } else { wait })
            });
            let Ok(Some(wait)) = next else { return };
            cx.background_executor().timer(wait).await;
        }));
    }

    /// Take the word an input method is still putting together: the field does not report it before
    /// it is done.
    fn take_marked_note(&mut self, cx: &App) {
        let work = &mut self.group_work;
        let Some(fields) = &mut work.fields else { return };
        let field = fields.note.read(cx);
        if field.is_composing() && fields.shown.as_deref() == work.model.note(&fields.thread_id) {
            let text = field.value().to_string();
            work.model.type_note(&fields.thread_id, text, cx.background_executor().now());
            fields.shown = None;
        }
    }

    /// Every note that is not stored yet.
    fn unsaved_notes(&mut self, cx: &App) -> Vec<StoreWriteKind> {
        self.take_marked_note(cx);
        if self.wiping {
            return Vec::new();
        }
        self.group_work.model.flush(&self.data.threads)
    }

    /// Store the notes now: the app is locked, or another account is being opened.
    pub(super) fn flush_group_notes(&mut self, cx: &Context<Self>) {
        for note in self.unsaved_notes(cx) {
            self.write_note(note, cx);
        }
    }

    /// Store the notes now, as this screen goes away.
    pub(super) fn put_group_notes_aside(&mut self, cx: &App) {
        for note in self.unsaved_notes(cx) {
            let write = move |store: &mut MessageStore| store_writes::run(&note, store).map(drop);
            crate::store_jobs::shared().submit(db_path_for_account(&self.account.uin), "gpui::group_note_leave", write);
        }
    }

    /// The fields of `thread_id`, up to date with what the program changed.
    fn sync_group_fields(&mut self, thread_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.group_work.fields.as_ref().is_none_or(|fields| fields.thread_id != thread_id) {
            self.take_marked_note(cx);
            self.save_notes_later(cx);
            let note = cx.new(|cx| {
                let field = TextareaState::new(window, cx).auto_grow(NOTE_LINES.0, NOTE_LINES.1);
                field.placeholder(model::NOTE_HINT)
            });
            let word = cx.new(|cx| {
                let mut field = InputState::new(window, cx).placeholder(model::WATCH_HINT);
                field.set_value(self.group_work.model.word(thread_id).to_owned(), window, cx);
                field
            });
            let id = thread_id.to_owned();
            let typed = cx.subscribe(&note, move |view, field, event, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = field.read(cx).value().to_string();
                    if let Some(fields) = view.group_work.fields.as_mut().filter(|fields| fields.thread_id == id) {
                        fields.shown = Some(text.clone());
                    }
                    view.group_work.model.type_note(&id, text, cx.background_executor().now());
                    view.save_notes_later(cx);
                    cx.notify();
                }
            });
            let id = thread_id.to_owned();
            let entered = cx.subscribe_in(&word, window, move |view, field, event, window, cx| match event {
                InputEvent::Change => {
                    let word = field.read(cx).value().to_string();
                    view.group_work.model.type_word(&id, word);
                }
                InputEvent::PressEnter { .. } => view.watch_word(&id, window, cx),
                InputEvent::Focus | InputEvent::Blur => {}
            });
            let thread_id = thread_id.to_owned();
            let fields = Fields { thread_id, note, shown: None, word, _subscriptions: [typed, entered] };
            self.group_work.fields = Some(fields);
        }
        let work = &mut self.group_work;
        let Some(fields) = &mut work.fields else { return };
        let stored = work.model.note(thread_id);
        if stored.is_some() && stored != fields.shown.as_deref() && !fields.note.read(cx).is_composing() {
            fields.shown = stored.map(str::to_owned);
            let text = fields.shown.clone().unwrap_or_default();
            fields.note.update(cx, |field, cx| field.set_value(text, window, cx));
        }
    }

    fn watch_word(&mut self, thread_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.wiping {
            return cx.emit(WorkspaceEvent::Told(BEING_WIPED.to_owned()));
        }
        let Some(field) = self.group_word_field().cloned() else { return };
        let typed = field.read(cx).value().to_string();
        self.group_work.model.type_word(thread_id, typed);
        match self.group_work.model.watch(thread_id) {
            Watch::Nothing => {}
            Watch::Refused => cx.emit(WorkspaceEvent::Warned(model::WATCH_REFUSED.to_owned())),
            Watch::Add(word) => {
                field.update(cx, |field, cx| {
                    field.set_value("", window, cx);
                    field.focus(window, cx);
                });
                let (id, added) = (thread_id.to_owned(), word.clone());
                let add = move |store: &mut MessageStore| {
                    store.add_group_watch(&id, &added)?;
                    Ok(store.list_group_watch(&id))
                };
                self.watch_changed("gpui::add_group_watch", thread_id, Some(word), add, cx);
            }
        }
        cx.notify();
    }

    fn unwatch_word(&mut self, thread_id: &str, word: String, cx: &mut Context<Self>) {
        if self.wiping {
            return cx.emit(WorkspaceEvent::Told(BEING_WIPED.to_owned()));
        }
        self.group_work.model.unwatch(thread_id, &word);
        let id = thread_id.to_owned();
        let remove = move |store: &mut MessageStore| {
            store.remove_group_watch(&id, &word)?;
            Ok(store.list_group_watch(&id))
        };
        self.watch_changed("gpui::remove_group_watch", thread_id, None, remove, cx);
        cx.notify();
    }

    fn watch_changed(
        &self,
        label: &'static str,
        thread_id: &str,
        added: Option<String>,
        change: impl FnOnce(&mut MessageStore) -> anyhow::Result<Vec<String>> + Send + 'static,
        cx: &Context<Self>,
    ) {
        let id = thread_id.to_owned();
        self.on_store(label, change, cx, move |view, words, cx| {
            let words = words.map_err(|error| crate::logger::log_error("gpui::group_watch", &error));
            if let Some(told) = view.group_work.model.watched(&id, added.as_deref(), words) {
                cx.emit(WorkspaceEvent::Warned(told.to_owned()));
            }
            cx.notify();
        });
    }

    fn read_numbers(&mut self, thread_id: &str, cx: &mut Context<Self>) {
        if !self.group_work.model.count_due(thread_id, cx.background_executor().now()) {
            return;
        }
        let (uin, thread, id) = (self.account.uin.clone(), self.thread(thread_id).cloned(), thread_id.to_owned());
        let counted = cx.background_executor().spawn(async move { model::count_group(&uin, thread.as_ref()) });
        cx.spawn(async move |view, cx| {
            let stats = counted.await;
            let _ = view.update(cx, |view, cx| {
                view.group_work.model.counted(&id, stats, cx.background_executor().now());
                view.group_work.model.compact(Some(&id));
                cx.notify();
            });
        })
        .detach();
    }

    fn ask_summary(&mut self, thread_id: &str, cx: &mut Context<Self>) {
        if self.wiping {
            return cx.emit(WorkspaceEvent::Told(BEING_WIPED.to_owned()));
        }
        if !self.group_work.model.start_summary(thread_id) {
            return;
        }
        let (uin, threads, id) = (self.account.uin.clone(), self.data.threads.clone(), thread_id.to_owned());
        let asked = id.clone();
        let summary = cx.background_executor().spawn(async move { model::summarize_group(&uin, &threads, &asked) });
        cx.spawn(async move |view, cx| {
            let summary = summary.await;
            let _ = view.update(cx, |view, cx| {
                view.group_work.model.summarized(&id, summary);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The button that asks for a summary, and the last one.
    fn group_summary(&self, thread_id: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let busy = self.group_work.model.is_summarizing(thread_id);
        let id = thread_id.to_owned();
        let label = if busy { model::SUMMARIZING } else { model::SUMMARIZE };
        let ask = FormButton::accent("group-summary", label).role(TextRole::Label).ink(pal.primary_hover);
        let ask = ask.radius(6.0).height(28.0).full_width().enabled(!busy);
        let ask = ask.on_click(cx.listener(move |view, _, _, cx| view.ask_summary(&id, cx)));
        let about = div().role_text(TextRole::Caption).text_color(pal.text_muted).child(model::SUMMARY_ABOUT);
        let shown = match self.group_work.model.summary(thread_id).filter(|_| !busy) {
            None => None,
            Some(Err(why)) => {
                Some(div().role_text(TextRole::Caption).text_color(pal.danger_text).child(written(why.clone())))
            }
            Some(Ok(text)) => {
                let copied = text.clone();
                let copy = cx.listener(move |_, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                    cx.emit(WorkspaceEvent::Told(model::SUMMARY_COPIED.to_owned()));
                });
                let copy = text_press("group-summary-copy", model::COPY, pal.text_secondary, None, copy, window, cx);
                let words = div().role_text(TextRole::Label).text_color(pal.text_primary).child(written(text.clone()));
                let title = ends(self.group_heading(model::SUMMARY, cx), copy);
                Some(div().flex().flex_col().gap(pt(GAP)).child(title).child(words))
            }
        };
        div().flex().flex_col().gap(pt(GAP)).child(ask).child(about).children(shown)
    }

    /// Read whether an AI may read the photos and files of a group.
    fn read_flag(&self, thread_id: &str, seq: u64, cx: &Context<Self>) {
        if self.wiping {
            return;
        }
        let (origin, id, asked) = (self.stamp(), thread_id.to_owned(), thread_id.to_owned());
        let read = move |store: &mut MessageStore| crate::thread_script::privacy_allowed_checked(store, &asked);
        self.on_store("gpui::privacy_flag_read", read, cx, move |view, allowed, cx| {
            let allowed = allowed.map_err(|error| crate::logger::log_error("gpui::privacy_flag_read", &error));
            let active = view.stamp();
            view.group_work.flags.on_loaded(&origin, &active, &id, seq, allowed);
            cx.notify();
        });
    }

    fn save_flag(&mut self, thread_id: &str, allowed: bool, cx: &mut Context<Self>) {
        let Some(seq) = self.group_work.flags.start_save(thread_id, allowed).filter(|_| !self.wiping) else { return };
        let (origin, id, to) = (self.stamp(), thread_id.to_owned(), thread_id.to_owned());
        let write = move |store: &mut MessageStore| model::store_may_read_files(store, &to, allowed);
        self.on_store("gpui::privacy_flag_write", write, cx, move |view, stored, cx| {
            let active = view.stamp();
            let outcome = view.group_work.flags.on_saved(&origin, &active, &id, seq, stored.is_ok());
            if let SaveOutcome::Reload(seq) = outcome {
                if let Err(error) = stored {
                    cx.emit(WorkspaceEvent::Failed(format!("Lỗi lưu quyền riêng tư: {error}")));
                }
                view.read_flag(&id, seq, cx);
            }
            cx.notify();
        });
        cx.notify();
    }

    fn group_flag(&mut self, thread_id: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        if let Some(seq) = self.group_work.flags.observe_visible(thread_id, self.group_work.frame) {
            self.read_flag(thread_id, seq, cx);
        }
        let view = self.group_work.flags.view(thread_id).copied();
        let (on, clickable) = privacy_flag::display(view.as_ref());
        let clickable = clickable && !self.wiping;
        let id = thread_id.to_owned();
        let click = Self::on_click(cx, move |view, _, cx| view.save_flag(&id, !on, cx));
        let click = if clickable { click } else { Rc::new(|_: &ClickEvent, _: &mut Window, _: &mut App| {}) };
        let flag = check_box("group-files", model::MAY_READ_FILES, on, None, click, window, cx);
        let flag = flag.role_text(TextRole::Caption).opacity(if clickable { 1.0 } else { 0.5 });
        let id = thread_id.to_owned();
        let retry = (view == Some(PrivacyFlagView::Failed)).then(|| {
            let retry = FormButton::raised("group-files-retry", model::RETRY).role(TextRole::Caption).small();
            retry.tooltip(model::MAY_READ_UNKNOWN).on_click(cx.listener(move |view, _, _, cx| {
                if let Some(seq) = view.group_work.flags.retry(&id) {
                    view.read_flag(&id, seq, cx);
                }
                cx.notify();
            }))
        });
        div().flex().items_center().gap(pt(8.0)).child(flag).children(retry)
    }

    fn group_note(&self, thread_id: &str, window: &Window, cx: &Context<Self>) -> Div {
        let pal = palette(cx);
        if self.group_work.model.is_unreadable(thread_id) {
            let id = thread_id.to_owned();
            let retry = FormButton::accent("group-note-retry", model::RETRY).role(TextRole::Label).radius(6.0);
            let retry = retry.ink(pal.primary_hover).on_click(cx.listener(move |view, _, _, cx| {
                view.group_work.model.read_again(&id);
                view.load_group_workspace(&id, cx);
                cx.notify();
            }));
            let why = div().role_text(TextRole::Caption).text_color(pal.text_muted).child(model::NOTE_UNREADABLE);
            return div().flex().flex_col().items_start().gap(pt(GAP)).child(why).child(retry);
        }
        let known = self.group_work.model.note(thread_id).is_some();
        let Some(fields) = &self.group_work.fields else { return div() };
        let focused = fields.note.focus_handle(cx).is_focused(window);
        let note = Textarea::new(&fields.note).xsmall().appearance(false).aria_label("Ghi chú nhóm").disabled(!known);
        let note = note.role_text(TextRole::Body).text_color(pal.text_primary);
        div()
            .w_full()
            .px(pt(3.0))
            .py(pt(4.0))
            .bg(pal.bg_input)
            .border(pt(if focused { 1.4 } else { 1.0 }))
            .border_color(if focused { pal.primary } else { pal.border })
            .rounded(pt(8.0))
            .child(note)
    }

    fn group_numbers(&self, stats: &GroupStats, width: f32, cx: &App) -> Div {
        let pal = palette(cx);
        let line = |text: String| div().role_text(TextRole::Label).text_color(pal.text_secondary).child(text);
        let bars = model::bar_heights(stats).map(|heights| {
            let wide = ((width - 6.0 * BARS.1) / 7.0).max(1.0);
            let bar = |(day, height): (usize, f32)| {
                let fill = if day == 6 { pal.primary } else { pal.primary.opacity(0.45) };
                div().w(pt(wide)).h(pt(height)).rounded(pt(3.0)).bg(fill)
            };
            div().flex().items_end().h(pt(BARS.0)).gap(pt(BARS.1)).children(heights.into_iter().enumerate().map(bar))
        });
        let mut senders = model::top_senders(stats).peekable();
        let title = senders.peek().is_some().then(|| self.group_heading(model::TOP_SENDERS, cx).pt(pt(4.0)));
        let rows = senders.map(|(name, count)| {
            let count = div().role_text(TextRole::Label).text_color(pal.primary_hover).child(count.to_string());
            let name = div().role_text(TextRole::Label).text_color(pal.text_secondary).truncate().child(written(name));
            ends(name, count)
        });
        div()
            .flex()
            .flex_col()
            .gap(pt(GAP))
            .child(line(model::totals_line(stats)))
            .children(bars)
            .children(title)
            .children(rows)
            .child(line(model::kinds_line(stats)).pt(pt(4.0)))
            .child(line(model::peak_line(stats)))
    }

    fn group_heading(&self, text: &'static str, cx: &App) -> Div {
        div().role_text(TextRole::Label).text_color(palette(cx).text_primary).child(text)
    }

    fn watched_words(&self, thread_id: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let id = thread_id.to_owned();
        let add = cx.listener(move |view, _, window, cx| view.watch_word(&id, window, cx));
        let add = Press::new("group-watch", model::WATCH).on_click(Some(Rc::new(add))).render(window, cx);
        let add = add.px(pt(6.0)).text_color(pal.primary_hover).child(sign("+", 13.0));
        let field = self.group_word_field().map(|field| TextField::new(field, model::WATCH).tight());
        let row = div().flex().items_center().gap(pt(8.0)).child(div().flex_1().min_w_0().children(field)).child(add);
        let words = self.group_work.model.keywords(thread_id).to_vec();
        let rows = words.iter().enumerate().map(|(at, word)| {
            let (id, gone) = (thread_id.to_owned(), word.clone());
            let remove = cx.listener(move |view, _, _, cx| view.unwatch_word(&id, gone.clone(), cx));
            let remove =
                icon_press(("group-unwatch", at), lucide::X, pal.text_muted, model::UNWATCH_HINT, remove, window, cx);
            let name = div().min_w_0().truncate().child(written(word.clone()));
            let name = div().flex().items_center().gap(pt(4.0)).child(icon(lucide::SEARCH, 12.0)).child(name);
            ends(name.role_text(TextRole::Label).text_color(pal.text_secondary), remove)
        });
        let rows: Vec<_> = rows.collect();
        let title = self.group_heading(model::WATCH, cx);
        let list = div().flex().flex_col().gap(pt(GAP)).child(title).child(row).children(rows);
        if words.is_empty() {
            return list;
        }
        let found = self.thread(thread_id).map(|thread| model::matches(&thread.messages, &words)).unwrap_or_default();
        let none = found
            .is_empty()
            .then(|| div().role_text(TextRole::Caption).text_color(pal.text_muted).child(model::NO_MATCHES));
        let found: Vec<_> = found
            .into_iter()
            .enumerate()
            .map(|(at, Match { msg_id, text })| {
                let id = thread_id.to_owned();
                let jump = cx.listener(move |view, _, _, cx| {
                    if view.data.selected().is_some_and(|open| open.id == id) {
                        view.open_message(&msg_id, None, cx);
                    }
                });
                let press = Press::new(("group-match", at), text.clone()).tooltip(Some(model::MATCH_HINT.into()));
                press
                    .on_click(Some(Rc::new(jump)))
                    .render(window, cx)
                    .w_full()
                    .px(pt(9.0))
                    .py(pt(5.0))
                    .bg(pal.bg_elevated)
                    .border(pt(1.0))
                    .border_color(pal.border)
                    .role_text(TextRole::Label)
                    .text_color(pal.text_secondary)
                    .child(div().flex_1().min_w_0().child(written(text)))
            })
            .collect();
        list.child(self.group_heading(model::MATCHES, cx).pt(pt(4.0))).children(none).children(found)
    }

    /// "Workspace nhóm" in the info panel, without the header of the section. `width`: usable points.
    pub fn group_workspace_section(
        &mut self,
        thread_id: &str,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.load_group_workspace(thread_id, cx);
        self.read_numbers(thread_id, cx);
        self.sync_group_fields(thread_id, window, cx);
        let pal = palette(cx);
        let state = self.group_work.model.note_state(thread_id).to_owned();
        let state = div().role_text(TextRole::Caption).text_color(pal.text_muted).child(state);
        let flag = self.group_flag(thread_id, window, cx);
        let title = div().flex().items_center().gap(pt(8.0)).child(self.group_heading(model::TITLE, cx)).child(flag);
        let title = ends(title, state);
        let note = self.group_note(thread_id, window, cx);
        let id = thread_id.to_owned();
        let recount = cx.listener(move |view, _, _, cx| {
            view.group_work.model.recount(&id);
            cx.notify();
        });
        let hint = Some(model::RECOUNT_HINT);
        let recount = text_press("group-recount", model::RECOUNT, pal.text_secondary, hint, recount, window, cx);
        let stats_title = ends(self.group_heading(model::STATS, cx), recount);
        let stats = self.group_work.model.stats(thread_id).map(|stats| self.group_numbers(stats, width, cx));
        let words = self.watched_words(thread_id, window, cx);
        let summary = self.group_summary(thread_id, window, cx);
        div()
            .flex()
            .flex_col()
            .w(pt(width))
            .gap(pt(GAP))
            .child(title)
            .child(note)
            .child(stats_title)
            .children(stats)
            .child(words.pt(pt(10.0)))
            .child(div().pt(pt(10.0)).child(summary))
            .into_any_element()
    }
}
