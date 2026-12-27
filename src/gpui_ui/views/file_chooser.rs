//! "Chọn tệp hội thoại": finds a file in the history on this machine, to attach it to a task or a
//! note.

use std::collections::HashSet;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, AppContext, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, InteractiveElement,
    IntoElement, ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::FocusTrapElement;

use super::workspace::Workspace;
use crate::app_core::events::GuiEvent;
use crate::app_core::model::note_files::{file_detail, FileChooser};
use crate::app_core::worker::{send_command, WorkerCmd};
use crate::gpui_ui::components::avatar::person;
use crate::gpui_ui::components::button::{Button, IconButton, TextButton};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::notice::{empty_state, Notice, Tone};
use crate::gpui_ui::components::pager::Pager;
use crate::gpui_ui::components::paint::{spinner, SPINNER};
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::scrolling::{self, BAR_ROOM};
use crate::gpui_ui::text::{written, TextRoleExt};
use crate::gpui_ui::theme::{palette, popup_shadow, pt, view_size};
use crate::note_history::{HistoryJob, HistoryReply, HistoryRequest, HistorySelection, HistoryWork};
use crate::ui_core::file_kind::file_kind;
use crate::ui_core::lucide;
use crate::ui_core::note_board::{page_range, PAGE_SIZE};
use crate::ui_core::type_scale::TextRole;

const SIZE: (f32, f32) = (720.0, 488.0);
const PAD: f32 = 16.0;

pub enum ChooserEvent {
    Closed,
    /// Attach this file. The view stays until its owner drops it.
    Chosen(Box<HistorySelection>),
}

pub struct FileChooserView {
    model: FileChooser,
    work: HistoryWork,
    /// Ids and names of the conversations in memory.
    loaded: Vec<(String, String)>,
    locked: HashSet<String>,
    threads: Entity<InputState>,
    files: Entity<InputState>,
    thread_scroll: ScrollHandle,
    file_scroll: ScrollHandle,
    focus: FocusHandle,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<ChooserEvent> for FileChooserView {}

impl FileChooserView {
    /// `nonce`: the opening of the editor the file is for. Takes the focus and starts reading.
    pub fn new(
        account: String,
        nonce: u64,
        (loaded, locked): (Vec<(String, String)>, HashSet<String>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let threads = cx.new(|cx| InputState::new(window, cx).placeholder("Tìm hội thoại"));
        let files = cx.new(|cx| InputState::new(window, cx).placeholder("Tìm tên tệp"));
        let named = cx.subscribe(&threads, |view: &mut Self, field, event, cx| {
            if matches!(event, InputEvent::Change) {
                view.model.thread_query = field.read(cx).value().to_string();
                view.model.page = 0;
                cx.notify();
            }
        });
        let typed = cx.subscribe(&files, |view: &mut Self, field, event, cx| match event {
            InputEvent::Change => {
                view.model.file_query = field.read(cx).value().to_string();
                view.work.cancel();
                let job = view.model.file_query_changed();
                view.start(job, cx);
            }
            InputEvent::PressEnter { .. } => {
                let job = view.model.search_files();
                view.start(job, cx);
            }
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
        });
        let mut view = Self {
            model: FileChooser::new(&account, nonce),
            work: HistoryWork::default(),
            loaded,
            locked,
            threads,
            files,
            thread_scroll: ScrollHandle::new(),
            file_scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            _subscriptions: [named, typed],
        };
        view.threads.update(cx, |field, cx| field.focus(window, cx));
        let catalog = view.catalog();
        view.start(Some(catalog), cx);
        view
    }

    pub fn model(&self) -> &FileChooser {
        &self.model
    }

    fn catalog(&self) -> HistoryJob {
        HistoryJob::Catalog { loaded: self.loaded.clone(), locked: self.locked.clone() }
    }

    fn start(&mut self, job: Option<HistoryJob>, cx: &mut Context<Self>) {
        if let Some(job) = job {
            let request = self.work.begin(&self.model.account, self.model.nonce);
            let sent = send_command(WorkerCmd::NoteHistory { request, job: job.clone() });
            self.model.started(job, sent);
        }
        cx.notify();
    }

    /// Whether `request` is what this chooser waits for.
    pub fn awaits(&self, request: &HistoryRequest) -> bool {
        self.model.account == request.account && self.work.accepts(request, &self.model.account, self.model.nonce)
    }

    /// The worker answered.
    pub fn came(&mut self, result: Result<HistoryReply, String>, cx: &mut Context<Self>) {
        self.work.cancel();
        if let Some(selection) = self.model.came(result) {
            cx.emit(ChooserEvent::Chosen(Box::new(selection)));
        }
        cx.notify();
    }

    /// The chosen file could not be attached.
    pub fn refuse(&mut self, why: String, cx: &mut Context<Self>) {
        self.model.error = why;
        cx.notify();
    }

    /// Stop a read that is running, and say why.
    pub fn interrupt(&mut self, reason: &str, cx: &mut Context<Self>) {
        self.work.cancel();
        self.model.interrupt(reason);
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.work.cancel();
        cx.emit(ChooserEvent::Closed);
    }

    fn choose_thread(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.thread.as_deref() == Some(id) {
            return;
        }
        self.work.cancel();
        let job = self.model.choose_thread(id);
        self.files.update(cx, |field, cx| {
            field.set_value("", window, cx);
            field.focus(window, cx);
        });
        self.file_scroll = ScrollHandle::new();
        self.start(job, cx);
    }

    fn muted(text: &'static str, cx: &Context<Self>) -> Div {
        div().role_text(TextRole::Label).text_color(palette(cx).text_muted).child(text)
    }

    fn list(
        &self,
        id: &'static str,
        handle: &ScrollHandle,
        rows: Vec<AnyElement>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let area = div().id(id).flex().flex_col().size_full().gap(pt(8.0)).overflow_y_scroll();
        let overflows = handle.max_offset().y > gpui::px(0.0);
        let area = area.when(overflows, |area| area.pr(pt(BAR_ROOM))).track_scroll(handle).children(rows);
        div().relative().flex_1().min_h_0().child(area).child(scrolling::bar(handle, window, cx))
    }

    /// The conversations at the left.
    fn thread_list(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let count = self.model.matching_threads().len();
        let range = page_range(&mut self.model.page, count);
        let loading = self.model.loading;
        let none = (count == 0 && !loading)
            .then(|| Self::muted("Chưa có hội thoại phù hợp. Hãy đồng bộ hoặc đổi từ tìm kiếm.", cx));
        let pager = (count > PAGE_SIZE).then(|| {
            let step = cx.listener(|view: &mut Self, by: &isize, _, cx| {
                view.model.page = view.model.page.saturating_add_signed(*by);
                cx.notify();
            });
            Pager::new("chooser-pager", range.clone(), count, move |by, window, cx| step(&by, window, cx))
        });
        let shown: Vec<(String, String)> =
            self.model.matching_threads()[range].iter().map(|row| (*row).clone()).collect();
        let rows = shown.into_iter().enumerate().map(|(at, (id, name))| {
            let active = self.model.thread.as_deref() == Some(id.as_str());
            let pick = cx.listener(move |view, _: &ClickEvent, window, cx| view.choose_thread(&id, window, cx));
            Press::new(("chooser-thread", at), name.clone())
                .toggle(Role::Button, active)
                .enabled(!loading)
                .radius(8.0)
                .on_click(Some(std::rc::Rc::new(pick)))
                .render(window, cx)
                .w_full()
                .h(pt(36.0))
                .px(pt(8.0))
                .gap(pt(8.0))
                .map(|el| if active { el.bg(pal.bg_selected) } else { el.hover(|el| el.bg(pal.bg_hover)) })
                .child(person(&name, 24.0, if active { pal.bg_selected } else { pal.bg_elevated }))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .role_text(TextRole::Body)
                        .text_color(pal.text_primary)
                        .child(written(name)),
                )
                .into_any_element()
        });
        let rows: Vec<_> = rows.collect();
        let handle = self.thread_scroll.clone();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(pt(width))
            .h_full()
            .gap(pt(8.0))
            .child(TextField::new(&self.threads, "Tìm hội thoại chứa tệp").search())
            .children(none)
            .children(pager)
            .child(self.list("chooser-threads", &handle, rows, window, cx))
    }

    /// The files of the chosen conversation.
    fn file_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let column = div().flex().flex_col().flex_1().min_w_0().h_full().gap(pt(8.0));
        if self.model.thread.is_none() {
            let hint = "Tệp trong hội thoại đó sẽ hiện ở đây.";
            return column.child(empty_state(lucide::FOLDER_OPEN, "Chọn một hội thoại", hint, cx));
        }
        let loading = self.model.loading;
        let busy = loading.then(|| {
            let turning = spinner("chooser-busy", SPINNER, pal.text_secondary);
            let told = div().role_text(TextRole::Label).text_color(pal.text_secondary).child("Đang đọc lịch sử tệp…");
            div().flex().items_center().gap(pt(8.0)).child(turning).child(told)
        });
        let column = column.child(TextField::new(&self.files, "Tìm tên tệp hội thoại").search()).children(busy);
        let Some(page) = &self.model.history else { return column };
        let mut rows = Vec::new();
        if page.files.is_empty() {
            let told = if page.next.is_some() {
                "Chưa gặp tệp phù hợp ở phần lịch sử này."
            } else {
                "Không còn tệp phù hợp. Hãy đổi tên tìm kiếm hoặc đồng bộ lịch sử."
            };
            rows.push(Self::muted(told, cx).into_any_element());
        }
        for (at, file) in page.files.iter().enumerate() {
            let name = file.source.display_name.clone();
            let active = self.model.selected == Some(at);
            let pick = cx.listener(move |view, event: &ClickEvent, _, cx| {
                view.model.selected = Some(at);
                let job = (event.click_count() == 2).then(|| view.model.attach(at)).flatten();
                view.start(job, cx);
            });
            let badge = div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(pt(32.0))
                .rounded(pt(6.0))
                .bg(pal.bg_input_track)
                .role_text(TextRole::Caption)
                .strong()
                .text_color(pal.text_secondary)
                .child(file_kind(&name, false));
            let detail = div().truncate().role_text(TextRole::Caption).text_color(pal.text_muted);
            let title = div().truncate().role_text(TextRole::Body).text_color(pal.text_primary);
            let text = div().flex_1().min_w_0().child(title.child(written(name.clone())));
            let row = Press::new(("chooser-file", at), name)
                .toggle(Role::Button, active)
                .enabled(!loading)
                .radius(8.0)
                .on_click(Some(std::rc::Rc::new(pick)))
                .render(window, cx)
                .w_full()
                .h(pt(46.0))
                .px(pt(8.0))
                .gap(pt(10.0))
                .map(|el| if active { el.bg(pal.bg_selected) } else { el.hover(|el| el.bg(pal.bg_hover)) })
                .child(badge)
                .child(text.child(detail.child(written(file_detail(file)))));
            rows.push(row.into_any_element());
        }
        if page.next.is_some() {
            let older = TextButton::new("chooser-older", None, "Tìm tiếp phần cũ hơn").enabled(!loading);
            let older = older.on_click(cx.listener(|view, _, _, cx| {
                let job = view.model.older_files();
                view.start(job, cx);
            }));
            rows.push(div().flex().child(older).into_any_element());
        }
        let handle = self.file_scroll.clone();
        column.child(self.list("chooser-files", &handle, rows, window, cx))
    }
}

impl Render for FileChooserView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let screen = view_size(window);
        let width = SIZE.0.min((screen.0 - 32.0).max(320.0));
        let height = SIZE.1.min((screen.1 - 64.0).max(240.0));
        let loading = self.model.loading;
        let reload = IconButton::new("chooser-reload", lucide::REFRESH, "Tải lại danh sách").enabled(!loading);
        let reload = reload.on_click(cx.listener(|view, _, _, cx| {
            let catalog = view.catalog();
            let job = view.model.reload(catalog);
            view.start(job, cx);
        }));
        let cross = IconButton::new("chooser-close", lucide::X, "Đóng (Esc)");
        let cross = cross.on_click(cx.listener(|view, _, _, cx| view.close(cx)));
        let title = div().flex_1().role_text(TextRole::Title).strong().text_color(pal.text_primary);
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(pt(8.0))
            .child(title.child("Chọn tệp hội thoại"))
            .child(reload)
            .child(cross);
        let error = (!self.model.error.is_empty()).then(|| {
            let notice = Notice::new("chooser-error", Tone::Danger, self.model.error.clone());
            match self.model.retry().cloned() {
                Some(job) => {
                    let again = Button::secondary("chooser-again", "Thử lại");
                    notice.action(again.on_click(cx.listener(move |view, _, _, cx| view.start(Some(job.clone()), cx))))
                }
                None => notice,
            }
        });
        let left = ((width - 2.0 * PAD) * 0.36).max(180.0);
        let threads = self.thread_list(left, window, cx);
        let files = self.file_list(window, cx);
        let line = || div().flex_none().bg(pal.border);
        let body =
            div().flex().flex_1().min_h_0().gap(pt(8.0)).child(threads).child(line().w(pt(1.0)).h_full()).child(files);
        let picked = self.model.selected.filter(|_| self.model.history.is_some());
        let told = if picked.is_some() {
            "Đã chọn 1 tệp"
        } else {
            "Tìm trong lịch sử lưu trên máy, không tải từ máy chủ. Thiếu tệp thì đồng bộ rồi tải lại."
        };
        let told =
            div().flex_1().min_w_0().truncate().role_text(TextRole::Caption).text_color(pal.text_muted).child(told);
        let cancel = Button::secondary("chooser-cancel", "Hủy").on_click(cx.listener(|view, _, _, cx| view.close(cx)));
        let attach = Button::primary("chooser-attach", "Đính kèm").enabled(picked.is_some() && !loading);
        let attach = attach.on_click(cx.listener(|view, _, _, cx| {
            let job = view.model.selected.and_then(|at| view.model.attach(at));
            view.start(job, cx);
        }));
        let foot = div().flex().flex_none().items_center().gap(pt(8.0)).child(told).child(cancel).child(attach);
        let card = div()
            .id("file-chooser")
            .role(Role::Dialog)
            .aria_label("Chọn tệp hội thoại")
            .flex()
            .flex_col()
            .w(pt(width))
            .h(pt(height))
            .p(pt(PAD - 1.0))
            .gap(pt(8.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(12.0))
            .shadow(popup_shadow(&pal, window))
            .occlude()
            .child(head)
            .children(error)
            .child(body)
            .child(line().h(pt(1.0)))
            .child(foot);
        div()
            .id("file-chooser-scrim")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(pal.scrim)
            .occlude()
            .track_focus(&self.focus)
            .on_click(cx.listener(|view, _, _, cx| view.close(cx)))
            .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    view.close(cx);
                }
            }))
            .child(card.on_click(|_, _, cx| cx.stop_propagation()))
            .focus_trap("file-chooser-trap", &self.focus)
    }
}

impl Workspace {
    /// The chooser for the opening `nonce` of an editor of the account on screen.
    pub(super) fn new_file_chooser(
        &self,
        nonce: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<FileChooserView> {
        let loaded = self.data.threads.iter().map(|thread| (thread.id.clone(), thread.name.clone())).collect();
        let (account, locked) = (self.account.uin.clone(), self.locked_threads(cx));
        cx.new(|cx| FileChooserView::new(account, nonce, (loaded, locked), window, cx))
    }

    fn file_choosers(&self) -> impl Iterator<Item = Entity<FileChooserView>> {
        let of_task = self.tasks.chooser.as_ref().map(|(chooser, _)| chooser.clone());
        let of_note = self.notes.chooser.as_ref().map(|chooser| chooser.view.clone());
        of_task.into_iter().chain(of_note)
    }

    /// The worker looked into the history of files. Gives back what is another event.
    pub(super) fn history_came(&mut self, event: GuiEvent, cx: &mut Context<Self>) -> Option<GuiEvent> {
        let GuiEvent::NoteHistory { request, result } = event else { return Some(event) };
        if let Some(chooser) = self.file_choosers().find(|chooser| chooser.read(cx).awaits(&request)) {
            chooser.update(cx, |chooser, cx| chooser.came(result, cx));
        }
        None
    }

    /// Stop looking into the history, and say why where the files are chosen.
    pub(super) fn interrupt_history(&mut self, reason: &str, cx: &mut Context<Self>) {
        for chooser in self.file_choosers() {
            chooser.update(cx, |chooser, cx| chooser.interrupt(reason, cx));
        }
    }
}
