//! Chat files on Google Drive: what is known of them for the open conversation, and what the user
//! does with them.

use std::collections::HashSet;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, Context, Div, FocusHandle, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Stateful, Styled, Window,
};

use super::chat::STRIP_GAP;
use super::settings_rows::{button, main_button};
use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::drive_files::DriveFilesEvent;
use crate::app_core::model::backup_page::{with_drive, Job};
use crate::app_core::model::downloads::Told;
use crate::app_core::model::drive_files::{
    is_ready, setup_question, DriveFiles, FileLineAction, FileLines, FileMarks, News, Offer, OpenThread,
    Question, Reporter, Status, Tone, TotalsRow, FETCHING_HERE, LARGE_HINT, SETUP_TITLE, SKIP, UPLOADING_ALL,
};
use crate::app_core::model::drive_storage::{LargeThread, CHOICES};
use crate::app_core::model::inbox::is_hidden;
use crate::auto_backup::AutoBackupView;
use crate::chat::ChatMessage;
use crate::drive_local::Usage;
use crate::drive_store::{Choice, FileStore};
use crate::gpui_ui::components::dialog::{Dialog, DialogChoice};
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::components::select::Select;
use crate::gpui_ui::components::tooltip;
use crate::gpui_ui::pictures;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, soft_tint, Palette};
use crate::thread_version::fingerprint;
use crate::ui_core::lucide;
use crate::ui_core::type_scale::{self, TextRole};

/// Names a row of the chat for what shows while the pointer is on it.
const ROW: &str = "file-row";

/// Files of the account on Drive, and what of them the open conversation shows.
#[derive(Default)]
pub struct DriveWork {
    pub(super) files: DriveFiles,
    pub(super) lines: Option<FileLines>,
    /// Conversations in "Khác" that the uploader was told last, and how often that changed.
    other: HashSet<String>,
    other_rev: u64,
    /// Sum of the messages of the open conversation.
    version: u64,
    /// Height of the line below each row of the chat, by the key of the row.
    heights: Vec<(String, u8)>,
    /// Of the question whether the store is turned on.
    focus: Option<FocusHandle>,
}

pub(super) fn tone_color(tone: Tone, pal: &Palette) -> Hsla {
    match tone {
        Tone::Muted => pal.text_muted,
        Tone::Working => pal.link_text,
        Tone::Warning => pal.warning_fg,
    }
}

/// Icon and words of `status`.
pub(super) fn status_text(status: &Status, pal: &Palette) -> Div {
    status_words(status.glyph, status.line.clone(), status.tone, pal)
}

pub(super) fn status_words(glyph: &'static str, words: String, tone: Tone, pal: &Palette) -> Div {
    let mark = icon(glyph, type_scale::size(TextRole::Caption)).flex_none();
    let line = div().flex().items_center().min_w_0().gap(pt(4.0)).role_text(TextRole::Caption);
    line.text_color(tone_color(tone, pal)).child(mark).child(div().min_w_0().truncate().child(words))
}

/// How a button in the last rows of a document card stands out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ButtonLook {
    Main,
    Plain,
    /// Only its words.
    Quiet,
}

/// Button in the last rows of a document card, without its words. `pal`: the colors of the bubble.
pub(super) fn line_button(
    (id, name): (&'static str, &'static str),
    look: ButtonLook,
    (pal, outgoing): (&Palette, bool),
    act: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let button = Press::new(id, name).radius(8.0).on_click(Some(act)).render(window, cx);
    let button = button.flex_none().h(pt(28.0)).whitespace_nowrap().role_text(TextRole::Label);
    let (ink, fill) = match look {
        ButtonLook::Quiet => return button.text_color(pal.text_secondary),
        ButtonLook::Plain => (pal.text_primary, pal.bg_elevated),
        ButtonLook::Main => (pal.primary_hover, soft_tint(pal, pal.primary)),
    };
    let button = button.justify_center().px(pt(8.0)).gap(pt(type_scale::size(TextRole::Label) * 0.3));
    button.text_color(ink).bg(fill).when(outgoing, |el| el.border(pt(1.0)).border_color(pal.border))
}

/// A row below the buttons of a document card, apart from them by a line.
pub(super) fn line_frame(row: Div, pal: &Palette) -> Div {
    let line = div().h(pt(1.0)).bg(pal.border);
    div().w_full().flex().flex_col().pt(pt(11.0)).child(line).child(div().pt(pt(10.0)).child(row))
}

/// Last row of a document card: where the file is and what can be done about it.
/// `pal`: the colors of the bubble.
pub(super) fn card_line(
    status: &Status,
    (pal, outgoing): (&Palette, bool),
    act: impl Fn(FileLineAction) -> ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let hint = gpui::SharedString::from(status.hint().to_owned());
    let words = status_text(status, pal).flex_1().id("file-line");
    let words = tooltip::attach(words, "file-line".into(), hint, window, cx);
    let button = status.offer.map(|offer| {
        let look = if offer.stops() { ButtonLook::Plain } else { ButtonLook::Main };
        let size = type_scale::size(TextRole::Label);
        let glyph = matches!(offer, Offer::Upload | Offer::Large).then(|| icon(lucide::CLOUD_UPLOAD, size));
        let act = act(offer.action(status.ids.clone()));
        let button = line_button(("file-offer", offer.label()), look, (pal, outgoing), act, window, cx);
        button.children(glyph).child(offer.label())
    });
    let skip = (status.offer == Some(Offer::Large)).then(|| {
        let act = act(FileLineAction::Skip(status.ids.clone()));
        line_button(("file-skip", SKIP), ButtonLook::Quiet, (pal, outgoing), act, window, cx).child(SKIP)
    });
    let row = div().flex().items_center().gap(pt(6.0)).h(pt(28.0)).child(words).children(skip).children(button);
    line_frame(row, pal)
}

impl Workspace {
    pub(super) fn reporter(&self) -> Reporter {
        Reporter::new(&self.account.uin, self.events.clone())
    }

    /// Settings of the store while it is on and its Drive is connected.
    fn active_store(&mut self) -> Option<FileStore> {
        if self.stored_only {
            return None;
        }
        self.saved_backup().ok().filter(AutoBackupView::keeps_files).map(|view| view.files)
    }

    /// Hand the tabs "Ưu tiên" and "Khác" to the uploader when they changed.
    pub(super) fn publish_tabs(&mut self, cx: &Context<Self>) {
        if self.stored_only {
            return;
        }
        let work = &mut self.drive;
        if work.other != self.archived.archived_threads {
            work.other.clone_from(&self.archived.archived_threads);
            work.other_rev += 1;
        }
        let split = self.settings.read(cx).split_priority_inbox;
        work.files.publish_tabs(&self.account.uin, split, work.other_rev, &work.other);
    }

    /// Take over news about files on Drive.
    pub fn drive_event(&mut self, uin: &str, event: DriveFilesEvent, cx: &mut Context<Self>) {
        if uin != self.account.uin {
            return;
        }
        let (on, reporter) = (self.active_store().is_some(), self.reporter());
        for news in self.drive.files.came(event, on, &reporter) {
            match news {
                News::Told(told) => self.tell(told, cx),
                News::Picture { key, .. } => pictures::ask_again(&key, cx),
                News::Other(DriveFilesEvent::Google(event)) => {
                    if let Some(told) = self.google.copies.came(event) {
                        self.tell(told, cx);
                    }
                }
                News::Other(_) => {}
            }
        }
        cx.notify();
    }

    fn tell(&self, told: Told, cx: &mut Context<Self>) {
        cx.emit(match told {
            Told::Info(text) | Told::Saved { text, .. } => WorkspaceEvent::Told(text),
            Told::Failed(text) | Told::NotSaved { text, .. } => WorkspaceEvent::Failed(text),
        });
    }

    /// What can be done with the files of the open conversation.
    pub(super) fn file_marks(&self) -> &Arc<FileMarks> {
        self.drive.files.marks()
    }

    /// Follow where the files of the open conversation are. Comes before the rows follow the
    /// messages.
    pub(super) fn follow_files(&mut self, cx: &Context<Self>) {
        self.publish_tabs(cx);
        self.follow_google();
        let store = self.active_store();
        let Some(thread) = self.data.threads.get(self.data.selected_thread_index) else { return };
        if self.chat.is_stale() {
            self.drive.version = fingerprint(&thread.messages);
        }
        let open = OpenThread { id: &thread.id, is_group: thread.is_group, version: self.drive.version };
        let reporter = Reporter::new(&self.account.uin, self.events.clone());
        let usable = store.is_some() || (!self.stored_only && with_drive());
        self.drive.lines = usable.then(|| self.drive.files.lines(store, open, &reporter)).flatten();
    }

    /// Where the files of these messages are, the ones of a row, for the line below it.
    pub(super) fn files_below(&self, messages: &[usize]) -> Option<Status> {
        let lines = self.drive.lines.as_ref()?;
        let thread = self.data.selected()?;
        let ids: Vec<&str> =
            messages.iter().filter_map(|at| thread.messages.get(*at)).map(|msg| msg.id.as_str()).collect();
        lines.below(&ids)
    }

    /// Have the list measure the rows whose line came, went or changed its buttons. Comes after the
    /// rows followed the messages.
    pub(super) fn measure_file_lines(&mut self) {
        let height = |status: Option<Status>| match status {
            None => 0,
            Some(status) if status.offer == Some(Offer::Large) => 2,
            Some(_) => 1,
        };
        // The line about a copy at Google is in the card of its document, a row of its own.
        let messages = self.data.selected().map_or(&[][..], |thread| &thread.messages);
        let at_google = |row: &[usize]| match row {
            [at] => messages.get(*at).map_or(0, |msg| self.google.copies.height(&msg.id)),
            _ => 0,
        };
        let rows = self.chat.rows.iter();
        let heights: Vec<_> = rows
            .map(|row| (row.key.clone(), height(self.files_below(&row.messages)) + 4 * at_google(&row.messages)))
            .filter(|(_, height)| *height > 0)
            .collect();
        if heights == self.drive.heights {
            return;
        }
        let before = std::mem::replace(&mut self.drive.heights, heights);
        let before: std::collections::HashMap<_, _> = before.into_iter().collect();
        let now: std::collections::HashMap<_, _> = self.drive.heights.iter().map(|(key, height)| (key, height)).collect();
        let rows = self.chat.rows.iter().enumerate();
        let changed = rows.filter(|(_, row)| before.get(&row.key) != now.get(&row.key).copied());
        let changed: Vec<_> = changed.map(|(place, _)| place).collect();
        self.chat.measure_again(changed.into_iter());
    }

    /// The line below a row, in a row drawn with [`Self::with_file_line`].
    pub(super) fn file_line(
        &self,
        status: &Status,
        outgoing: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let pal = palette(cx);
        let place = div().w_full().flex().pr(pt(16.0));
        let place = if outgoing { place.justify_end().p(pt(2.0)) } else { place.pl(pt(44.0)).py(pt(2.0)) };
        let act = |action: FileLineAction, cx: &Context<Self>| {
            Self::on_click(cx, move |view, _, cx| view.act_on_files(action.clone(), cx))
        };
        if status.offer == Some(Offer::Large) {
            let hint = div().role_text(TextRole::Caption).text_color(pal.text_muted).child(LARGE_HINT);
            let upload = act(FileLineAction::Upload(status.ids.clone()), cx);
            let skip = act(FileLineAction::Skip(status.ids.clone()), cx);
            let upload = main_button("file-upload", Offer::Large.label())
                .on_click(move |event, window, cx| upload(event, window, cx));
            let skip = button("file-skip", SKIP).on_click(move |event, window, cx| skip(event, window, cx));
            let buttons = div().flex().gap(pt(8.0)).pt(pt(4.0)).child(upload).child(skip);
            let words = div().flex().flex_col().gap(pt(6.0)).child(status_text(status, &pal)).child(hint);
            return place.child(words.child(buttons));
        }
        let link = status.offer.map(|offer| {
            let link = Press::new("file-offer", offer.label());
            let link = link.on_click(Some(act(offer.action(status.ids.clone()), cx))).render(window, cx);
            let link = link.role_text(TextRole::Caption).text_color(pal.link_text).child(offer.label());
            // A chat can be full of pictures, so the upload shows only under the pointer.
            if offer == Offer::Upload {
                link.invisible().group_hover(ROW, |style| style.visible())
            } else {
                link
            }
        });
        place.child(div().flex().items_center().gap(pt(8.0)).child(status_text(status, &pal)).children(link))
    }

    /// `row` with `line` below its bubble.
    pub(super) fn with_file_line(row: Div, line: Option<Div>, window: &Window) -> Div {
        let Some(line) = line else { return row };
        // GPUI does not tell a row that the pointer left the window.
        let row = if window.is_window_hovered() { row.group(ROW) } else { row };
        row.child(line)
    }

    /// Do what a line about files asks for.
    pub fn act_on_files(&mut self, action: FileLineAction, cx: &mut Context<Self>) {
        let (on, reporter) = (self.active_store().is_some(), self.reporter());
        if let Some(told) = self.drive.files.act(action, on, &reporter) {
            cx.emit(WorkspaceEvent::Told(told.to_owned()));
        }
        cx.notify();
    }

    /// "Tải lên Drive ngay" in the menu of a message.
    pub(super) fn upload_file_of(&mut self, msg: &ChatMessage, cx: &mut Context<Self>) {
        self.act_on_files(FileLineAction::Upload(vec![msg.id.clone()]), cx);
    }

    pub(super) fn fetch_and_keep(&mut self, msg: &ChatMessage, cx: &mut Context<Self>) {
        let title = msg.link_title.as_deref().unwrap_or(&msg.text);
        cx.emit(WorkspaceEvent::Told(FETCHING_HERE.to_owned()));
        self.reporter().fetch_and_keep(&msg.id, title, msg.ts);
    }

    pub(super) fn keep_file(&mut self, msg: &ChatMessage, keep: bool, cx: &mut Context<Self>) {
        let told = self.reporter().keep(&msg.id, keep);
        cx.emit(WorkspaceEvent::Told(told.to_owned()));
    }

    /// Look for a picture that did not load: on Drive, else at Zalo again.
    pub(super) fn ask_picture_again(&self, key: String, url: String, cx: &mut Context<Self>) {
        if !self.reporter().ask_picture(key.clone(), url) {
            pictures::ask_again(&key, cx);
        }
    }

    /// Drive can be used again: go on with everything that waits.
    pub(super) fn retry_files(&mut self) {
        let reporter = self.reporter();
        self.drive.files.retry(&reporter);
    }

    /// Change the files with a way to answer.
    pub(super) fn on_drive_files<R>(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut DriveFiles, &Reporter) -> R,
    ) -> R {
        let reporter = self.reporter();
        let done = change(&mut self.drive.files, &reporter);
        cx.notify();
        done
    }

    /// Go on with what the question about the store began, once a backup is on Drive.
    pub(super) fn turn_store_on(&mut self, cx: &mut Context<Self>) {
        if self.stored_only || !self.may_back_up() {
            return;
        }
        let Ok(view) = self.saved_backup() else { return };
        if self.drive.files.may_turn_on(&view) {
            self.start_job(Job::keep_files(false), cx);
        }
    }

    /// Whether the user is asked to turn the store on, or about a document that goes to Google.
    pub fn asks_about_files(&self) -> bool {
        self.drive.files.asks_setup() || self.asks_about_google()
    }

    /// The question after "Lưu lên Drive" while the store is off.
    pub(super) fn store_question(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.drive.files.asks_setup() {
            self.drive.focus = None;
            return None;
        }
        let focus = self.drive.focus.get_or_insert_with(|| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            focus
        });
        let focus = focus.clone();
        let view = self.saved_backup().unwrap_or_default();
        let (body, confirm) = setup_question(&view, self.settings.read(cx).split_priority_inbox);
        let answer = cx.listener(|view, choice: &DialogChoice, _, cx| view.answer_store(*choice, cx));
        let dialog = Dialog::new(&focus, SETUP_TITLE, body, confirm, "Để sau", move |choice, window, cx| {
            answer(&choice, window, cx);
        });
        Some(dialog.into_any_element())
    }

    fn answer_store(&mut self, choice: DialogChoice, cx: &mut Context<Self>) {
        let reporter = self.reporter();
        if self.drive.files.setup_answered(choice == DialogChoice::Confirm, &reporter) {
            let ready = is_ready(&self.saved_backup().unwrap_or_default());
            self.backup.page.open_for_files(ready);
            self.turn_store_on(cx);
            cx.emit(WorkspaceEvent::BackupSettings);
        }
        cx.notify();
    }

    /// The question at the top of a conversation whose files wait for a decision.
    pub(super) fn files_strip(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let store = self.active_store();
        let thread = self.data.selected()?;
        let open = OpenThread { id: &thread.id, is_group: thread.is_group, version: 0 };
        let question = self.drive.files.question(store.as_ref(), open)?;
        let pal = palette(cx);
        let mark = icon(lucide::CLOUD, type_scale::size(TextRole::Title)).text_color(pal.link_text);
        let title = div().role_text(TextRole::Body).text_color(pal.text_primary).child(question.title);
        let about = div().role_text(TextRole::Caption).text_color(pal.text_secondary).child(Question::DETAIL);
        let answers = Question::ANSWERS.map(|(name, choice)| {
            let button = if choice == Choice::Always { main_button(name, name) } else { button(name, name) };
            button.on_click(cx.listener(move |view, _, _, cx| view.choose_for_open(Some(choice), cx)))
        });
        let strip = div().flex().flex_none().flex_col().w_full().px(pt(16.0)).py(pt(8.0)).gap(pt(6.0));
        Some(
            strip
                .mt(pt(STRIP_GAP))
                .bg(soft_tint(&pal, pal.primary))
                .child(div().flex().items_center().gap(pt(8.0)).child(mark).child(title))
                .child(about)
                .child(div().flex().gap(pt(8.0)).pt(pt(8.0)).children(answers)),
        )
    }

    /// Set what happens to the files of the open conversation.
    fn choose_for_open(&mut self, choice: Option<Choice>, cx: &mut Context<Self>) {
        if let Some(thread) = self.data.selected() {
            self.reporter().choose(&thread.id, choice);
            cx.notify();
        }
    }

    /// What the open conversation does with its files: the name of the choice, and the section of
    /// the info panel about it.
    pub(super) fn files_section(&mut self, cx: &mut Context<Self>) -> Option<(&'static str, Div)> {
        let store = self.active_store()?;
        let thread = self.data.selected()?;
        let open = OpenThread { id: &thread.id, is_group: thread.is_group, version: 0 };
        let section = self.drive.files.section(&store, open)?;
        let who = if thread.is_group { "Nhóm này" } else { "Hội thoại này" };
        let (pal, (place, chosen), view) = (palette(cx), section.chosen(), cx.weak_entity());
        let choice = Select::new(
            "info-drive-choice",
            "Lưu tệp của hội thoại này",
            CHOICES.map(|(_, name)| name),
            place,
            168.0,
            {
                move |place, _, cx| {
                    let _ = view.update(cx, |view, cx| view.choose_for_open(CHOICES[place].0, cx));
                }
            },
        );
        let who = div().flex_1().min_w_0().truncate().role_text(TextRole::Body).child(who);
        let row = div().flex().items_center().gap(pt(10.0)).child(who).child(choice);
        let summary = div().role_text(TextRole::Label).text_color(pal.text_secondary).child(section.summary.clone());
        let send = section.button().map(|text| {
            let send = main_button("files-send", text).on_click(cx.listener(|view, _, _, cx| view.send_open(cx)));
            div().flex().child(send)
        });
        let body = div().flex().flex_col().w_full().gap(pt(10.0)).text_color(pal.text_primary);
        Some((chosen, body.child(row).child(summary).children(send)))
    }

    /// Upload what waits in the open conversation now.
    fn send_open(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.active_store() else { return };
        let Some(thread) = self.data.selected() else { return };
        let open = OpenThread { id: &thread.id, is_group: thread.is_group, version: 0 };
        let Some(section) = self.drive.files.section(&store, open) else { return };
        let reporter = Reporter::new(&self.account.uin, self.events.clone());
        self.drive.files.upload_waiting(store, open.id, section.scope, &reporter);
        cx.emit(WorkspaceEvent::Told(UPLOADING_ALL.to_owned()));
        cx.notify();
    }

    /// State of one file in the list of the info panel, and the button that uploads it.
    pub(super) fn shared_file_state(
        &self,
        msg_id: &str,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(Div, Option<Stateful<Div>>)> {
        let status = self.drive.lines.as_ref()?.status(&[msg_id])?;
        let pal = palette(cx);
        let upload = status.upload().map(|action| {
            let hint = gpui::SharedString::from(format!("Lưu {name} lên Drive"));
            let act = Self::on_click(cx, move |view, _, cx| {
                cx.stop_propagation();
                view.act_on_files(action.clone(), cx);
            });
            let button = Press::new(gpui::SharedString::from(format!("info-upload-{msg_id}")), hint.clone())
                .tooltip(Some(hint))
                .radius(8.0);
            let button = button.on_click(Some(act)).render(window, cx).justify_center().size(pt(32.0));
            let button = button.bg(soft_tint(&pal, pal.primary)).text_color(pal.link_text);
            let button = button.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
            button.child(icon(lucide::CLOUD_UPLOAD, type_scale::size(TextRole::Body)))
        });
        Some((status_text(&status, &pal), upload))
    }
}

/// What the pages of the settings show.
impl Workspace {
    /// What is on Drive and what waits, counted again when something changed.
    pub(super) fn count_files(&mut self, view: &AutoBackupView) -> TotalsRow {
        let reporter = self.reporter();
        self.drive.files.totals(view, &reporter)
    }

    /// Measure what the store takes, once.
    pub(super) fn measure_files(&mut self) {
        let reporter = self.reporter();
        self.drive.files.storage.load(&reporter);
    }

    /// The conversations whose files take most, and a line about the others.
    pub(super) fn largest_threads(&self, usage: &Usage, cx: &App) -> (Vec<LargeThread>, Option<String>) {
        let settings = self.settings.read(cx);
        let hidden = |id: &str, marked| is_hidden(settings, id, marked);
        let tabs = (settings.split_priority_inbox, &self.archived.archived_threads);
        self.drive.files.storage.largest(usage, &self.data.threads, hidden, tabs)
    }
}
