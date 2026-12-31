//! "Danh bạ của bạn": the imported address book on the contacts page, and its names elsewhere.

use gpui::{div, AnyElement, App, Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString, Styled};

use super::chat::send;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::model::contacts::ContactsTab;
use crate::app_core::model::inbox::{is_hidden, is_hidden_locked};
use crate::app_core::model::phone_book::{self, Load, Told};
use crate::app_core::worker::WorkerCmd;
use crate::chat::{FriendshipStatus, PhoneLookupResult, Thread};
use crate::contact_book::{self, AddressBook, BookGroup, BookSource, PhoneBookEvent};
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::button::TextButton;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::paint;
use crate::gpui_ui::text::{written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt};
use crate::ui_core::type_scale::TextRole;

const BUTTON: f32 = 30.0;

impl Workspace {
    /// Main and secondary name of a conversation (see [`contact_book::display_names`]). The address
    /// book tells nothing about a hidden one until its PIN is entered.
    pub(super) fn shown_names(&self, thread: &Thread, cx: &App) -> (String, Option<String>) {
        let settings = self.settings.read(cx);
        let marked = thread.presentation.hidden;
        if !self.list.pin_entered && is_hidden_locked(settings, &self.unlocked, &thread.id, marked) {
            return (thread.name.clone(), None);
        }
        self.phone_book.names(thread, settings.prefer_phone_book_names)
    }

    pub(super) fn read_phone_book(&mut self, cx: &mut Context<Self>) {
        self.phone_book.load = Load::Loading;
        self.change_phone_book(|_| Ok(()), cx);
    }

    /// Run `change` on the writer of the store, then read the address book again.
    fn change_phone_book(
        &self,
        change: impl FnOnce(&mut rusqlite::Connection) -> anyhow::Result<()> + Send + 'static,
        cx: &Context<Self>,
    ) {
        if self.wiping {
            return;
        }
        let work = |store: &mut crate::store::MessageStore| {
            change(&mut store.conn)?;
            AddressBook::read(&store.conn)
        };
        self.on_store("gpui::phone_book", work, cx, |view, result, cx| {
            view.phone_book_came(PhoneBookEvent::Loaded(result), cx);
            phone_book::wake_queue();
        });
    }

    pub(super) fn phone_book_came(&mut self, event: PhoneBookEvent, cx: &mut Context<Self>) {
        match self.phone_book.take(event) {
            Some(Told::News(text)) => cx.emit(WorkspaceEvent::Told(text)),
            Some(Told::Error(text)) => cx.emit(WorkspaceEvent::Failed(text)),
            None => {}
        }
        self.refresh(cx);
    }

    fn import_phone_book(&mut self, source: BookSource, cx: &mut Context<Self>) {
        if self.wiping || self.stored_only {
            return;
        }
        if let Some(cancelled) = self.phone_book.start_import(source) {
            send(WorkerCmd::ImportPhoneBook { origin: self.stamp(), source, cancelled });
            cx.notify();
        }
    }

    fn pause_phone_book(&mut self, paused: bool, cx: &mut Context<Self>) {
        self.phone_book.book.queue.paused = paused;
        self.change_phone_book(move |conn| contact_book::set_paused(conn, paused), cx);
        cx.notify();
    }

    fn ask_to_clear_phone_book(&mut self, ask: bool, cx: &mut Context<Self>) {
        self.phone_book.confirm_clear = ask;
        cx.notify();
    }

    fn clear_phone_book(&mut self, cx: &mut Context<Self>) {
        self.phone_book.confirm_clear = false;
        self.change_phone_book(contact_book::clear, cx);
        cx.notify();
    }

    pub(super) fn friendship_with(&self, user_id: &str) -> FriendshipStatus {
        if self.friend_ids.contains(user_id) {
            return FriendshipStatus::Friend;
        }
        self.data.friend_status_map.get(user_id).copied().unwrap_or_default()
    }

    /// Whether the person belongs to a hidden conversation that was not opened with the PIN. Such a
    /// one is left out like on the other tabs of the page.
    pub(super) fn withholds_person(&self, user_id: &str, cx: &App) -> bool {
        let marked = self.thread(user_id).is_some_and(|thread| thread.presentation.hidden);
        !user_id.is_empty() && is_hidden(self.settings.read(cx), user_id, marked) && !self.unlocked.contains(user_id)
    }

    /// Rows of the page that match its search, by group and name.
    pub(super) fn phone_book_rows(&self, query: &str, cx: &App) -> Vec<(BookGroup, usize)> {
        let book = &self.phone_book.book;
        let mut rows = book.rows(query, |id| self.friendship_with(id) == FriendshipStatus::Friend);
        rows.retain(|(_, index)| {
            book.entries().get(*index).is_some_and(|entry| !self.withholds_person(&entry.user_id, cx))
        });
        rows
    }

    fn found_entry(&self, index: usize) -> Option<PhoneLookupResult> {
        let entry = self.phone_book.book.entries().get(index).filter(|entry| !entry.user_id.is_empty())?;
        Some(phone_book::profile_of(entry, self.friendship_with(&entry.user_id)))
    }

    /// Card above the address book: what an import does, its buttons and how far the queue is.
    pub(super) fn phone_book_head(&self, margin: f32, cx: &mut Context<Self>) -> Option<Div> {
        if self.contacts_tab() != ContactsTab::PhoneBook {
            return None;
        }
        let pal = palette(cx);
        let state = &self.phone_book;
        let is_empty = state.book.entries().is_empty();
        let text = |text: String| div().role_text(TextRole::Label).child(written(text));
        let about = is_empty.then(|| text(contact_book::ABOUT.to_owned()).w_full().text_color(pal.text_secondary));
        let mut row = div().flex().flex_wrap().items_center().gap(pt(10.0));
        if let Some(source) = state.importing() {
            row = row.child(paint::spinner("book-importing", paint::SPINNER, pal.primary));
            row = row.child(text(source.progress_text().to_owned()).text_color(pal.text_primary));
            if source == BookSource::Google {
                let stop = small(FormButton::filled("book-import-stop", "Hủy"));
                row = row.child(stop.on_click(cx.listener(|view, _, _, _| view.phone_book.cancel_import())));
            }
        } else {
            let can = !self.stored_only && !self.wiping;
            if crate::drive_backup::Credentials::built_in().is_some() {
                let google = small(FormButton::primary("book-google", "Nhập từ Google", true)).enabled(can);
                let start = cx.listener(|view, _, _, cx| view.import_phone_book(BookSource::Google, cx));
                row = row.child(google.on_click(start));
            }
            let file = small(FormButton::filled("book-file", "Nhập tệp .vcf / .csv")).enabled(can);
            row = row.child(file.on_click(cx.listener(|view, _, _, cx| view.import_phone_book(BookSource::File, cx))));
        }
        let (now, today) = contact_book::clock();
        let progress =
            (!is_empty).then(|| text(state.book.progress_text(now, today)).w_full().text_color(pal.text_primary));
        let tools = (!is_empty).then(|| self.phone_book_tools(cx));
        let card = div()
            .flex()
            .flex_col()
            .gap(pt(10.0))
            .px(pt(19.0))
            .py(pt(14.0))
            .bg(if pal.is_deep { pal.bg_elevated } else { pal.bg_sidebar })
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(10.0));
        let card = card.children(about).child(row).children(progress).children(tools);
        Some(div().flex_none().px(pt(margin)).pt(pt(16.0)).child(card))
    }

    fn phone_book_tools(&self, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let state = &self.phone_book;
        let row = div().flex().flex_wrap().items_center().gap(pt(14.0));
        if state.confirm_clear {
            let question = div().role_text(TextRole::Label).text_color(pal.text_primary);
            let clear = small(FormButton::danger("book-clear-yes", "Xóa"));
            let keep = small(FormButton::filled("book-clear-no", "Hủy"));
            return row
                .child(question.child(phone_book::ASK_CLEAR))
                .child(clear.on_click(cx.listener(|view, _, _, cx| view.clear_phone_book(cx))))
                .child(keep.on_click(cx.listener(|view, _, _, cx| view.ask_to_clear_phone_book(false, cx))));
        }
        let paused = state.book.queue.paused;
        let pause = (state.book.waiting() > 0).then(|| {
            let label = if paused { "Tiếp tục dò" } else { "Tạm dừng dò" };
            let turn = cx.listener(move |view, _, _, cx| view.pause_phone_book(!paused, cx));
            TextButton::new("book-pause", None, label).on_click(turn)
        });
        let clear = TextButton::new("book-clear", None, "Xóa danh bạ đã nhập");
        row.children(pause).child(clear.on_click(cx.listener(|view, _, _, cx| view.ask_to_clear_phone_book(true, cx))))
    }

    /// The line that stands for the rows while there are none.
    pub(super) fn phone_book_note(&self, note: &'static str, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let failed = self.phone_book.load == Load::Failed;
        let ink = if failed { pal.danger_text } else { pal.text_muted };
        let again = failed.then(|| {
            let again = small(FormButton::filled("book-again", "Thử lại"));
            again.on_click(cx.listener(|view, _, _, cx| {
                view.read_phone_book(cx);
                view.refresh(cx);
            }))
        });
        let text = div().role_text(TextRole::Body).text_color(ink).child(note);
        div().flex().items_center().gap(pt(12.0)).h_full().child(text).children(again)
    }

    pub(super) fn phone_book_row(
        &self,
        group: BookGroup,
        index: usize,
        height: f32,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let pal = palette(cx);
        let entry = self.phone_book.book.entries().get(index)?;
        let thread = self.data.threads.iter().find(|thread| thread.id == entry.user_id && !thread.id.is_empty());
        let thread = thread.map(|thread| (thread.name.as_str(), thread.presentation.contact_name));
        let prefer = self.settings.read(cx).prefer_phone_book_names;
        let contact_book::RowText { name, detail } = self.phone_book.book.row_text(entry, thread, prefer);
        let avatar = Some(entry.avatar.as_str()).filter(|avatar| !avatar.is_empty());
        let line = |role, ink, text: String| div().w_full().truncate().role_text(role).text_color(ink).child(text);
        let words = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(pt(3.0))
            .child(line(TextRole::Body, pal.text_primary, name.clone()))
            .child(line(TextRole::Caption, pal.text_secondary, detail));
        let write = group.can_message().then(|| {
            let write = small(FormButton::filled(("book-write", index), "Nhắn tin"));
            write.on_click(cx.listener(move |view, _, window, cx| {
                if let Some(found) = view.found_entry(index) {
                    view.write_to(found, window, cx);
                }
            }))
        });
        let befriend = group.can_add_friend().then(|| {
            let (label, enabled) = phone_book::befriend_label(self.friendship_with(&entry.user_id));
            let enabled = enabled && !self.stored_only;
            let ask = small(FormButton::primary(("book-befriend", index), label, true)).enabled(enabled);
            ask.on_click(cx.listener(move |view, _, _, cx| {
                if let Some(found) = view.found_entry(index) {
                    view.befriend(&found, cx);
                }
            }))
        });
        let under = div().absolute().left(pt(60.0)).right(pt(8.0)).bottom(pt(-0.5)).h(pt(1.0));
        let row = div()
            .id(SharedString::from(format!("book-row-{index}")))
            .relative()
            .flex()
            .items_center()
            .w_full()
            .h(pt(height))
            .pl(pt(5.0))
            .pr(pt(8.0))
            .gap(pt(13.0))
            .child(photo(&name, false, avatar, 42.0, cx))
            .child(words)
            .child(div().flex().flex_none().gap(pt(8.0)).children(write).children(befriend))
            .child(under.bg(pal.border.opacity(0.45)));
        Some(div().child(row))
    }

    /// Names and details of the listed rows of the address book, with their group.
    pub fn listed_phone_book(&self, cx: &App) -> Vec<(BookGroup, String, String)> {
        let prefer = self.settings.read(cx).prefer_phone_book_names;
        let rows = self.phone_book_rows(self.contacts_query(), cx);
        let entries = self.phone_book.book.entries();
        let rows = rows.into_iter().filter_map(|(group, index)| {
            let entry = entries.get(index)?;
            let thread = self.thread(&entry.user_id).map(|t| (t.name.as_str(), t.presentation.contact_name));
            let text = self.phone_book.book.row_text(entry, thread, prefer);
            Some((group, text.name, text.detail))
        });
        rows.collect()
    }
}

fn small(button: FormButton) -> FormButton {
    button.role(TextRole::Label).height(BUTTON)
}

/// The second name of a person after the first, on one line.
pub(super) fn second_name(text: String, ink: gpui::Hsla) -> AnyElement {
    let text = div().flex_1().min_w_0().truncate().role_text(TextRole::Caption).text_color(ink).child(written(text));
    text.into_any_element()
}
