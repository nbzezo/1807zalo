//! Cards of a bank account and of a reminder for a whole conversation, and what their buttons do.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, img, AnyElement, App, ClipboardItem, Context, Div, Entity, EventEmitter, FocusHandle, IntoElement,
    InteractiveElement, ParentElement, Render, Stateful, Styled, Window,
};

use super::chat_tools::{ToolAsk, ToolQuestion};
use super::form_parts::{about, buttons};
use super::message_windows::WindowClosed;
use super::rich_text::{tell_copied, GAP};
use super::selected_text::MessageTexts;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::model::chat_tools::{calendar_tile, made_by, moment_line, repeat_line, ReminderForm};
use crate::app_core::model::task_detail::task_from_reminder;
use crate::bank_card::BankCard;
use crate::chat::ChatMessage;
use crate::gpui_ui::components::button::Button;
use crate::gpui_ui::components::floating_window::FloatingWindow;
use crate::gpui_ui::components::notice::{Notice, Tone};
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::pictures;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, soft_stroke, soft_tint, view_size, white, Palette};
use crate::login::unix_now;
use crate::personal_tasks::TaskKind;
use crate::shared_reminder::SharedReminder;
use crate::task_editor::TaskEditor;
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

const WIDTH: f32 = 330.0;
/// Side of the code on a card.
const CODE: f32 = 86.0;
/// White edge around it: a phone needs it to find the code.
const CODE_EDGE: f32 = 4.0;
const LARGE_CODE: f32 = 280.0;
const BUTTON: f32 = 30.0;
const GLYPH: f32 = 14.0;
const TILE: f32 = 44.0;
/// Said with an account number that somebody else sent.
const COMPARE: &str =
    "Trước khi chuyển tiền, hãy so tên chủ tài khoản trong ứng dụng ngân hàng. Nếu nghi ngờ, gọi hỏi lại người gửi.";

pub(super) fn shared_width(widest: f32) -> f32 {
    widest.min(WIDTH)
}

/// Look of a button on these cards. The main one stands out.
fn card_button(el: Stateful<Div>, glyph: Option<&'static str>, text: &'static str, main: bool, pal: &Palette) -> Stateful<Div> {
    let el = el.flex_none().h(pt(BUTTON)).px(pt(11.0)).gap(pt(6.0)).whitespace_nowrap().role_text(TextRole::Label);
    let el = el.border(pt(1.0)).children(glyph.map(|glyph| icon(glyph, GLYPH))).child(text);
    if main {
        let over = pal.primary.opacity(if pal.is_dark { 0.34 } else { 0.20 });
        let el = el.strong().bg(soft_tint(pal, pal.primary)).border_color(soft_stroke(pal, pal.primary));
        el.text_color(pal.primary_text).hover(|style| style.bg(over))
    } else {
        el.border_color(pal.border).text_color(pal.text_primary).hover(|style| style.bg(pal.bg_hover))
    }
}

/// The code of a transfer to `card`, `side` points large.
fn code_of(card: &BankCard, side: f32, cx: &mut App) -> Option<Div> {
    let code = pictures::code(&card.transfer_code()?, cx)?;
    let frame = div().flex_none().size(pt(side)).p(pt(CODE_EDGE)).rounded(pt(8.0)).bg(white());
    Some(frame.child(img(code).size_full()))
}

/// Row of buttons with the time at its right end, which goes below them where there is no room.
fn foot(buttons: Vec<AnyElement>, time: Option<AnyElement>) -> Div {
    let time = time.map(|time| div().flex_auto().self_end().flex().justify_end().child(time));
    let row = div().w_full().flex().flex_wrap().items_center().gap(pt(8.0)).pt(pt(GAP + 7.0)).pb(pt(2.0));
    row.children(buttons).children(time)
}

impl Workspace {
    /// Bank, number and owner of an account, and its code.
    pub(super) fn bank_card(
        &self,
        card: &BankCard,
        out: bool,
        time: Option<AnyElement>,
        words: &MessageTexts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let pal = &palette(cx);
        let small = |text: String| div().role_text(TextRole::Caption).text_color(pal.text_secondary).child(words.written(text));
        let bank = div().role_text(TextRole::Body).strong().text_color(pal.text_primary).child(words.written(card.bank()));
        let number = div().role_text(TextRole::Title).strong().text_color(pal.text_primary);
        let number = number.child(words.written(card.shown_number()));
        let holder = (!card.holder.is_empty()).then(|| {
            div().role_text(TextRole::Label).text_color(pal.text_secondary).child(words.written(card.holder.clone()))
        });
        let lines = div().flex_1().min_w_0().flex().flex_col().gap(pt(1.0));
        let lines = lines.child(small("SỐ TÀI KHOẢN".to_owned())).child(bank).child(number).children(holder);
        let code = code_of(card, CODE, cx);
        let has_code = code.is_some();
        let head = div().w_full().flex().items_start().gap(pt(10.0)).child(lines).children(code);

        let copied = window.use_keyed_state("account-copied", cx, |_, _| false);
        let is_copied = *copied.read(cx);
        let number = card.number.clone();
        let copy = Press::new("account-copy", "Chép số tài khoản").radius(8.0);
        let copy = copy.on_click(Some(Rc::new(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(number.clone()));
            tell_copied(&copied, cx);
        })));
        let (glyph, text) = if is_copied { (lucide::CHECK, "Đã chép") } else { (lucide::COPY, "Chép số") };
        let copy = card_button(copy.render(window, cx), Some(glyph), text, true, pal).into_any_element();
        let large = has_code.then(|| {
            let card = card.clone();
            let open = Self::on_click(cx, move |view, _, cx| view.ask_with_tool(ToolAsk::Code(card.clone()), cx));
            let large = Press::new("account-code", "Phóng to mã QR").radius(8.0).on_click(Some(open));
            card_button(large.render(window, cx), Some(lucide::QR_CODE), "Phóng to mã", false, pal).into_any_element()
        });
        let compare = (!out).then(|| {
            let line = div().w_full().flex().gap(pt(5.0)).pt(pt(GAP + 5.0));
            let line = line.role_text(TextRole::Caption).text_color(pal.text_secondary);
            line.child(icon(lucide::INFO, 12.0).flex_none()).child(div().flex_1().min_w_0().child(words.written(COMPARE)))
        });
        let foot = foot(std::iter::once(copy).chain(large).collect(), time);
        div().w_full().flex().flex_col().pt(pt(2.0)).child(head).children(compare).child(foot)
    }

    /// Day, title and time of a reminder that everybody in the conversation gets.
    pub(super) fn reminder_card(
        &self,
        reminder: &SharedReminder,
        msg: &ChatMessage,
        time: Option<AnyElement>,
        words: &MessageTexts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let pal = &palette(cx);
        let at = crate::clock::local_datetime(reminder.start_ms).map(|at| at.naive_local());
        let tile = at.map(|at| {
            let (weekday, day) = calendar_tile(at);
            let top = div().w_full().flex().justify_center().py(pt(1.0)).bg(pal.primary).text_color(pal.primary_fg);
            let top = top.role_text(TextRole::Caption).strong().child(weekday);
            let day = div().flex_1().flex().items_center().role_text(TextRole::Title).strong().child(day);
            div()
                .flex()
                .flex_col()
                .items_center()
                .flex_none()
                .size(pt(TILE))
                .rounded(pt(8.0))
                .overflow_hidden()
                .bg(pal.bg_elevated)
                .border(pt(1.0))
                .border_color(pal.border)
                .text_color(pal.text_primary)
                .child(top)
                .child(day)
        });
        let line = |glyph: &'static str, text: String| {
            let line = div().flex().items_center().gap(pt(5.0)).role_text(TextRole::Label).text_color(pal.text_secondary);
            line.child(icon(glyph, 12.5).flex_none()).child(words.written(text).min_w_0())
        };
        let small = div().role_text(TextRole::Caption).text_color(pal.text_secondary);
        let title = div().role_text(TextRole::Body).strong().text_color(pal.text_primary);
        let title = title.child(words.written(if reminder.title.is_empty() {
            "Nhắc hẹn".to_owned()
        } else {
            reminder.title.clone()
        }));
        let creator = made_by(&reminder.creator, &self.account.uin, |id| self.person_name(id));
        let lines = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(pt(1.5))
            .child(small.child(words.written("NHẮC HẸN CHUNG")))
            .child(title)
            .children(at.map(|at| line(lucide::CLOCK, moment_line(at))))
            .children(repeat_line(reminder.repeat).map(|text| line(lucide::REPEAT, text)))
            .children(creator.map(|text| line(lucide::USER, text)));
        let head = div().w_full().flex().items_start().gap(pt(10.0)).children(tile).child(lines);

        let is_dropped = self.desk.dropped.contains(&reminder.id);
        let is_own = reminder.creator == self.account.uin;
        let mut all: Vec<AnyElement> = Vec::new();
        if is_dropped {
            let told = div().role_text(TextRole::Label).text_color(pal.text_muted).child(words.written("Đã hủy nhắc hẹn"));
            all.push(told.into_any_element());
        } else if is_own {
            let (change, drop) = (reminder.clone(), reminder.clone());
            let change = Self::on_click(cx, move |view, _, cx| {
                let form = ReminderForm::of(&change, unix_now() * 1000);
                view.ask_with_tool(ToolAsk::Reminder(form), cx);
            });
            let drop = Self::on_click(cx, move |view, _, cx| {
                if let Some(place) = view.open_place() {
                    view.ask_to_drop_shared(place, &drop, cx);
                }
            });
            let mut button = |id, glyph, text, on: ClickHandler| {
                let press = Press::new(id, text).radius(8.0).on_click(Some(on)).render(window, cx);
                card_button(press, glyph, text, false, pal)
            };
            all.push(button("reminder-change", Some(lucide::PENCIL), "Sửa", change).into_any_element());
            all.push(button("reminder-drop", None, "Hủy nhắc hẹn", drop).text_color(pal.danger_text).into_any_element());
        } else {
            let (own, msg) = (reminder.clone(), msg.clone());
            let add = Self::on_click(cx, move |view, _, cx| view.keep_reminder(&own, &msg, cx));
            let press = Press::new("reminder-keep", "Thêm vào lịch hẹn của tôi").radius(8.0).on_click(Some(add));
            let press = press.render(window, cx);
            all.push(card_button(press, Some(lucide::CALENDAR_PLUS), "Thêm vào lịch hẹn của tôi", true, pal).into_any_element());
        }
        div().w_full().flex().flex_col().pt(pt(2.0)).child(head).child(foot(all, time))
    }

    /// Make an appointment of a shared reminder, to be saved in the pane of tasks.
    fn keep_reminder(&mut self, reminder: &SharedReminder, msg: &ChatMessage, cx: &mut Context<Self>) {
        let Some(thread) = self.data.selected().map(|thread| thread.id.clone()) else { return };
        if !self.tasks_ready() {
            return cx.emit(WorkspaceEvent::Told(super::workspace::LOGIN_ENDED.to_owned()));
        }
        if !self.may_leave_task(false, cx) {
            return;
        }
        let now = unix_now() * 1000;
        match task_from_reminder(&self.account.uin, &thread, msg, reminder, now, &self.data.threads) {
            Ok(task) => {
                debug_assert!(task.content.kind == TaskKind::Appointment);
                self.show_task_editor(TaskEditor::new_import(task), cx);
            }
            Err(error) => cx.emit(WorkspaceEvent::Told(error.to_string())),
        }
    }
}

/// The code of a bank account, large.
pub struct CodeWindow {
    card: BankCard,
    focus: FocusHandle,
}

impl EventEmitter<WindowClosed> for CodeWindow {}

impl CodeWindow {
    /// Takes the focus.
    pub fn new(card: BankCard, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self { card, focus }
    }
}

impl Render for CodeWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let side = (view_size(window).1 - 260.0).clamp(160.0, LARGE_CODE.max(160.0));
        let line = |role, text: String| div().role_text(role).text_color(pal.text_primary).child(text);
        let holder = div().role_text(TextRole::Label).text_color(pal.text_secondary).child(self.card.holder.clone());
        let content = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(pt(6.0))
            .children(code_of(&self.card, side, cx))
            .child(line(TextRole::Body, self.card.bank()).strong())
            .child(line(TextRole::Title, self.card.shown_number()).strong())
            .child(holder)
            .child(about("Mở ứng dụng ngân hàng và quét mã này để chuyển tiền", cx).text_center());
        let close = cx.listener(|_, _, _, cx| cx.emit(WindowClosed));
        FloatingWindow::new("account-code-window", "Mã chuyển tiền", content, close)
            .for_form(LARGE_CODE.max(side) + 20.0)
            .track_focus(&self.focus)
    }
}

/// Asks before something is done that others see at once.
pub struct ToolQuestionWindow {
    workspace: Entity<Workspace>,
    question: ToolQuestion,
    focus: FocusHandle,
}

impl EventEmitter<WindowClosed> for ToolQuestionWindow {}

impl ToolQuestionWindow {
    /// Takes the focus.
    pub fn new(question: ToolQuestion, workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self { workspace, question, focus }
    }

    /// The question and what it means, as shown.
    pub fn texts(&self) -> [&str; 2] {
        [self.question.title, &self.question.about]
    }

    fn agreed(&mut self, cx: &mut Context<Self>) {
        let (job, told) = (self.question.job.clone(), self.question.told);
        self.workspace.update(cx, |page, cx| drop(page.ask_tool(job, Some(told), cx)));
        cx.emit(WindowClosed);
    }
}

impl Render for ToolQuestionWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let words = div().role_text(TextRole::Body).text_color(palette(cx).text_secondary).child(self.question.about.clone());
        let keep = Button::secondary("tool-keep", if self.question.button.starts_with("Hủy") { "Không" } else { "Hủy" });
        let keep = keep.on_click(cx.listener(|_, _, _, cx| cx.emit(WindowClosed)));
        let agree = Button::primary("tool-agree", self.question.button);
        let agree = agree.on_click(cx.listener(|view, _, _, cx| view.agreed(cx)));
        let content = div().child(words).child(buttons([keep, agree]).pt(pt(18.0)));
        let width = (view_size(window).0 - 32.0).clamp(260.0, 380.0);
        FloatingWindow::asking("tool-question", self.question.title, content, width).track_focus(&self.focus)
    }
}

/// What a window says of a job that did not work.
pub(super) fn trouble_notice(trouble: &crate::zalo_tools::Trouble) -> Notice {
    let tone = if trouble.is_refused { Tone::Danger } else { Tone::Warning };
    Notice::new("tool-trouble", tone, trouble.text.clone())
}

/// A small mistake in a form.
pub(super) fn fault_line(fault: &'static str, cx: &App) -> Div {
    let line = div().flex().items_center().gap(pt(5.0)).role_text(TextRole::Label).text_color(palette(cx).danger_text);
    line.child(icon(lucide::ALERT_TRIANGLE, 13.0)).child(fault).when(fault.is_empty(), |el| el.invisible())
}
