//! "Gửi số tài khoản": one of the accounts saved at Zalo goes to the open conversation.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, AppContext, Context, Div, ElementId, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState};

use super::chat_tools::{ToolAnswer, Waiting};
use super::form_parts::{about, buttons, field_name, named_field, room_for};
use super::message_windows::WindowClosed;
use super::shared_cards::{fault_line, trouble_notice};
use super::workspace::Workspace;
use crate::app_core::model::chat_tools::{account_reach, banks_like};
use crate::app_core::model::fetched::Fetched;
use crate::bank_card::{bank_name, BankCard, BANKS};
use crate::gpui_ui::components::button::{Button, TextButton};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::floating_window::FloatingWindow;
use crate::gpui_ui::components::notice::{empty_state, Notice, Tone};
use crate::gpui_ui::components::paint::{spinner, SPINNER};
use crate::gpui_ui::components::popup::Close;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::components::select::{drop_down, option_row};
use crate::gpui_ui::components::toggle::round_mark;
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt, soft_stroke, soft_tint};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;
use crate::zalo_tools::{Place, ToolDone, ToolJob, Trouble};

const WIDTH: f32 = 420.0;
/// Room of the banks in their list.
const BANKS_HEIGHT: f32 = 236.0;
const NO_BANK: &str = "Chọn ngân hàng";

/// An account that is typed in.
struct NewAccount {
    /// Number of the bank among banks; empty while none is picked.
    bin: String,
    /// What the banks are searched for.
    query: Entity<InputState>,
    number: Entity<InputState>,
    holder: Entity<InputState>,
    fault: Option<&'static str>,
    _typed: [Subscription; 3],
}

enum Job {
    List(Waiting),
    /// The account is among the saved ones once Zalo took it.
    Save(Waiting, BankCard),
    Send(Waiting),
}

impl Job {
    fn is_for(&self, answer: &ToolAnswer) -> bool {
        match self {
            Self::List(waiting) | Self::Save(waiting, _) | Self::Send(waiting) => waiting.is_for(answer),
        }
    }
}

pub struct BankDialog {
    workspace: Entity<Workspace>,
    place: Place,
    saved: Fetched<Vec<BankCard>>,
    chosen: usize,
    adding: Option<NewAccount>,
    trouble: Option<Trouble>,
    job: Option<Job>,
    focus: FocusHandle,
    _answers: Subscription,
}

impl EventEmitter<WindowClosed> for BankDialog {}

impl BankDialog {
    /// Takes the focus. The account goes to `place`.
    pub fn new(place: Place, workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let answers = cx.subscribe(&workspace, |view, _, answer: &ToolAnswer, cx| view.answered(answer, cx));
        let mut dialog = Self {
            workspace,
            place,
            saved: Fetched::default(),
            chosen: 0,
            adding: None,
            trouble: None,
            job: None,
            focus,
            _answers: answers,
        };
        dialog.read(cx);
        dialog
    }

    pub fn saved(&self) -> &[BankCard] {
        self.saved.known().map(Vec::as_slice).unwrap_or_default()
    }

    pub fn trouble(&self) -> Option<&Trouble> {
        self.trouble.as_ref()
    }

    /// Whether an account is being typed in.
    pub fn is_adding(&self) -> bool {
        self.adding.is_some()
    }

    fn ask(&self, job: ToolJob, told: Option<&'static str>, cx: &mut Context<Self>) -> Option<Waiting> {
        self.workspace.update(cx, |page, cx| page.ask_tool(job, told, cx))
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        self.saved.start();
        self.job = self.ask(ToolJob::ListAccounts, None, cx).map(Job::List);
        if self.job.is_none() {
            self.saved.answered(Err("Chưa gửi được yêu cầu.".to_owned()));
        }
        cx.notify();
    }

    fn answered(&mut self, answer: &ToolAnswer, cx: &mut Context<Self>) {
        let Some(job) = self.job.take_if(|job| job.is_for(answer)) else { return };
        match (job, &answer.result) {
            (Job::List(_), Ok(ToolDone::Accounts(all))) => {
                self.saved.answered(Ok(all.clone()));
                self.chosen = 0;
            }
            (Job::List(_), Err(trouble)) => self.saved.answered(Err(trouble.text.clone())),
            (Job::Save(_, card), Ok(_)) => {
                let mut all = self.saved().to_vec();
                all.retain(|other| (&other.bin, &other.number) != (&card.bin, &card.number));
                all.push(card);
                self.chosen = all.len() - 1;
                self.saved.answered(Ok(all));
                self.adding = None;
            }
            (Job::Send(_), Ok(_)) => cx.emit(WindowClosed),
            (Job::Save(..) | Job::Send(_), Err(trouble)) => self.trouble = Some(trouble.clone()),
            (Job::List(_), Ok(_)) => self.saved.answered(Err("Không đọc được danh sách.".to_owned())),
        }
        cx.notify();
    }

    pub fn choose(&mut self, place: usize, cx: &mut Context<Self>) {
        self.chosen = place;
        self.trouble = None;
        cx.notify();
    }

    /// "Gửi số tài khoản".
    pub fn submit(&mut self, cx: &mut Context<Self>) {
        if self.job.is_some() {
            return;
        }
        let Some(card) = self.saved().get(self.chosen).cloned() else { return };
        self.trouble = None;
        let job = ToolJob::SendAccount { place: self.place.clone(), card };
        self.job = self.ask(job, Some("Đã gửi số tài khoản"), cx).map(Job::Send);
        cx.notify();
    }

    /// Type in another account.
    pub fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Tìm ngân hàng"));
        let number = cx.new(|cx| InputState::new(window, cx).placeholder("Ví dụ: 0071 0009 8765 4"));
        let holder = cx.new(|cx| InputState::new(window, cx).placeholder("NGUYEN VAN A"));
        let follow = |field: &Entity<InputState>, cx: &mut Context<Self>| {
            cx.subscribe(field, |view, _, event, cx| match event {
                InputEvent::Change => {
                    view.adding.iter_mut().for_each(|adding| adding.fault = None);
                    view.trouble = None;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => view.save(cx),
                _ => {}
            })
        };
        let searched = cx.subscribe(&query, |_, _, _: &InputEvent, cx| cx.notify());
        let typed = [follow(&number, cx), follow(&holder, cx), searched];
        self.trouble = None;
        self.adding = Some(NewAccount { bin: String::new(), query, number, holder, fault: None, _typed: typed });
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// The boxes of the number and of the owner, while an account is typed in.
    pub fn new_fields(&self) -> Option<[Entity<InputState>; 2]> {
        self.adding.as_ref().map(|adding| [adding.number.clone(), adding.holder.clone()])
    }

    pub fn pick_bank(&mut self, bin: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(adding) = &mut self.adding else { return };
        bin.clone_into(&mut adding.bin);
        adding.fault = None;
        adding.query.update(cx, |field, cx| field.set_value("", window, cx));
        adding.number.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    /// "Lưu": Zalo keeps the account for the user.
    pub fn save(&mut self, cx: &mut Context<Self>) {
        if self.job.is_some() {
            return;
        }
        let Some(adding) = &mut self.adding else { return };
        let text = |field: &Entity<InputState>| field.read(cx).value().to_string();
        match BankCard::typed(&adding.bin, &text(&adding.number), &text(&adding.holder)) {
            Err(fault) => adding.fault = Some(fault.text()),
            Ok(card) => {
                self.trouble = None;
                let job = ToolJob::SaveAccount(card.clone());
                self.job = self.ask(job, Some("Đã lưu tài khoản"), cx).map(|waiting| Job::Save(waiting, card));
            }
        }
        cx.notify();
    }

    fn row(&self, place: usize, card: &BankCard, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let on = place == self.chosen;
        let line = match card.holder.as_str() {
            "" => card.shown_number(),
            holder => format!("{} · {holder}", card.shown_number()),
        };
        let text = |role, ink, text: String| div().w_full().truncate().role_text(role).text_color(ink).child(text);
        let words = div()
            .flex_1()
            .min_w_0()
            .child(text(TextRole::Body, pal.text_primary, card.bank()).strong())
            .child(text(TextRole::Label, pal.text_secondary, line.clone()));
        let choose = cx.listener(move |view, _, _, cx| view.choose(place, cx));
        Press::new(ElementId::NamedInteger("account".into(), place as u64), format!("{}, {line}", card.bank()))
            .toggle(Role::RadioButton, on)
            .radius(10.0)
            .on_click(Some(Rc::new(choose)))
            .render(window, cx)
            .w_full()
            .px(pt(10.0))
            .py(pt(8.0))
            .gap(pt(10.0))
            .border(pt(1.0))
            .border_color(if on { soft_stroke(&pal, pal.primary) } else { pal.border })
            .map(|el| if on { el.bg(soft_tint(&pal, pal.primary)) } else { el.hover(|style| style.bg(pal.bg_hover)) })
            .child(round_mark(on, true, &pal))
            .child(words)
            .into_any_element()
    }

    fn accounts(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(error) = self.saved.error() {
            let again = Button::secondary("accounts-again", "Thử lại");
            let again = again.on_click(cx.listener(|view, _, _, cx| view.read(cx)));
            return Notice::new("accounts-error", Tone::Danger, error.to_owned()).action(again).into_any_element();
        }
        let Some(all) = self.saved.known().cloned() else {
            let pal = palette(cx);
            let wait = div().flex().items_center().gap(pt(8.0)).py(pt(12.0)).role_text(TextRole::Body);
            let wait = wait.text_color(pal.text_secondary).child(spinner("banks-reading", SPINNER, pal.primary));
            return wait.child("Đang tải tài khoản đã lưu…").into_any_element();
        };
        if all.is_empty() {
            let hint = "Thêm một lần, lần sau chỉ cần chọn.";
            return empty_state(lucide::CREDIT_CARD, "Chưa lưu tài khoản nào", hint, cx).into_any_element();
        }
        let rows: Vec<_> = all.iter().enumerate().map(|(place, card)| self.row(place, card, window, cx)).collect();
        let list = div().flex().flex_col().gap(pt(6.0)).children(rows);
        div().id("accounts").max_h(pt(260.0)).overflow_y_scroll().child(list).into_any_element()
    }

    fn choice(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let is_sending = matches!(self.job, Some(Job::Send(_)));
        let add = TextButton::new("account-add", Some(lucide::PLUS), "Thêm tài khoản").enabled(!is_sending);
        let add = add.on_click(cx.listener(|view, _, window, cx| view.add(window, cx)));
        let page = self.workspace.read(cx);
        let reach = page.thread(&self.place.id).map(|thread| {
            account_reach(&thread.name, self.place.is_group, thread.presentation.member_count)
        });
        let cancel =
            Button::secondary("account-close", "Hủy").on_click(cx.listener(|_, _, _, cx| cx.emit(WindowClosed)));
        let send = Button::primary("account-send", if is_sending { "Đang gửi…" } else { "Gửi số tài khoản" });
        let send = send.enabled(!is_sending && self.saved().get(self.chosen).is_some());
        let send = send.on_click(cx.listener(|view, _, _, cx| view.submit(cx)));
        div()
            .flex()
            .flex_col()
            .gap(pt(9.0))
            .child(field_name("Tài khoản đã lưu trên Zalo của bạn", cx))
            .child(self.accounts(window, cx))
            .child(div().flex().child(add))
            .children(reach.map(|text| about(text, cx)))
            .children(self.trouble.as_ref().map(trouble_notice))
            .child(buttons([cancel, send]))
    }

    fn form(&self, adding: &NewAccount, width: f32, cx: &mut Context<Self>) -> Div {
        let is_saving = matches!(self.job, Some(Job::Save(..)));
        let view = cx.entity();
        let (query, chosen) = (adding.query.clone(), adding.bin.clone());
        let rows = move |close: &Close, window: &mut Window, cx: &mut App| -> Vec<AnyElement> {
            let typed = query.read(cx).value().to_string();
            let banks = banks_like(&typed).into_iter().map(|place| {
                let bank = &BANKS[place];
                let (view, close, bin) = (view.clone(), close.clone(), bank.bin);
                let pick = move |window: &mut Window, cx: &mut App| {
                    close(window, cx);
                    view.update(cx, |view, cx| view.pick_bank(bin, window, cx));
                };
                let id = ElementId::Name(format!("bank-{bin}").into());
                option_row(id, bank.name, bank.bin == chosen, pick, window, cx).into_any_element()
            });
            let banks: Vec<_> = banks.collect();
            let nothing = banks.is_empty().then(|| about("Không có ngân hàng này", cx).px(pt(9.0)).py(pt(6.0)));
            let list = div().flex().flex_col().gap(pt(2.0)).children(banks).children(nothing);
            let list = div().id("banks").mt(pt(6.0)).max_h(pt(BANKS_HEIGHT)).overflow_y_scroll().child(list);
            vec![TextField::new(&query, "Tìm ngân hàng").search().into_any_element(), list.into_any_element()]
        };
        let shown = bank_name(&adding.bin).unwrap_or(NO_BANK);
        let bank = drop_down("account-bank", "Ngân hàng", shown, width, rows);
        let hint = "Viết hoa không dấu, giống trên ứng dụng ngân hàng.";
        let holder = TextField::new(&adding.holder, "Tên chủ tài khoản");
        let back = Button::secondary("account-back", "Hủy").enabled(!is_saving);
        let back = back.on_click(cx.listener(|view, _, _, cx| {
            view.adding = None;
            view.trouble = None;
            cx.notify();
        }));
        let save = Button::primary("account-save", if is_saving { "Đang lưu…" } else { "Lưu" }).enabled(!is_saving);
        let save = save.on_click(cx.listener(|view, _, _, cx| view.save(cx)));
        div()
            .flex()
            .flex_col()
            .gap(pt(12.0))
            .child(named_field("Ngân hàng", bank, cx))
            .child(named_field("Số tài khoản", TextField::new(&adding.number, "Số tài khoản"), cx))
            .child(named_field("Tên chủ tài khoản", holder, cx).child(about(hint, cx)))
            .children(adding.fault.map(|fault| fault_line(fault, cx)))
            .children(self.trouble.as_ref().map(trouble_notice))
            .child(buttons([back, save]))
    }
}

impl Render for BankDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = room_for(WIDTH, window);
        let (title, content) = match &self.adding {
            Some(adding) => ("Thêm tài khoản", self.form(adding, width, cx)),
            None => ("Gửi số tài khoản", self.choice(window, cx)),
        };
        let close = cx.listener(|_, _, _, cx| cx.emit(WindowClosed));
        FloatingWindow::new("account-window", title, content, close).for_form(width).track_focus(&self.focus)
    }
}
