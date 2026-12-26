//! Page of the friends and groups of the account.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, px, size, AnyElement, AppContext, Context, Div, Entity, Focusable, InteractiveElement, IntoElement,
    ParentElement, Pixels, SharedString, Size, Styled, Subscription, Window,
};
use gpui_component::input::{Input, InputState};
use gpui_component::{v_virtual_list, VirtualListScrollHandle};

use super::workspace::{Columns, Workspace, WorkspaceEvent};
use crate::app_core::model::contacts::{initial, Contacts, ContactsTab};
use crate::app_core::model::inbox::ThreadFilter;
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::fonts;
use crate::gpui_ui::scrolling;
use crate::gpui_ui::text::{icon, sign, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px, view_size};
use crate::ui_core::lucide;
use crate::ui_core::navigation::Page;
use crate::ui_core::type_scale::{self, TextRole};
use crate::ui_core::workspace_layout::{list_pane_for_width, ListPane};

const SIDE_WIDTH: f32 = 300.0;
const HEADER: f32 = 56.0;
const ROW: f32 = 60.0;
const PAGE_TOP: f32 = 23.0;
const CARD_PAD: (f32, f32) = (20.0, 16.0);
const FILTER_HEIGHT: f32 = 34.0;
const PILL_WIDTH: f32 = 126.0;
const PHONE_HINT: &str = "Thêm bạn qua số điện thoại";
const OPEN_HINT: &str = "Bấm để mở cuộc trò chuyện";

/// One piece of the scrolled list, which together draw the card around the contacts.
#[derive(Clone, Copy, PartialEq)]
enum Piece {
    Heading,
    Filter,
    Letter(char),
    Row(usize),
    End,
}

pub(super) struct ContactsPage {
    tab: ContactsTab,
    /// The list of tabs is open in a window without room for both.
    side_open: bool,
    /// The same text in the box beside the tabs and in the one above the contacts.
    fields: [Entity<InputState>; 2],
    typed: String,
    count: usize,
    pieces: Vec<Piece>,
    scrolls: [VirtualListScrollHandle; 2],
    _subscriptions: [Subscription; 2],
}

impl ContactsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let hints = ["Tìm kiếm", ContactsTab::Friends.filter_hint()];
        let fields = hints.map(|hint| cx.new(|cx| InputState::new(window, cx).placeholder(hint)));
        // Text set by the program raises no change event, so the text itself is compared.
        let subscriptions = [0, 1].map(|place| {
            cx.observe_in(&fields[place], window, move |view, field, window, cx| {
                let typed = field.read(cx).value().to_string();
                if view.contacts.typed != typed {
                    view.contacts.fields[1 - place].update(cx, |other, cx| other.set_value(typed.clone(), window, cx));
                    view.contacts.typed = typed;
                    view.list_contacts(cx);
                }
            })
        });
        Self {
            tab: ContactsTab::Friends,
            side_open: false,
            fields,
            typed: String::new(),
            count: 0,
            pieces: Vec::new(),
            scrolls: [VirtualListScrollHandle::new(), VirtualListScrollHandle::new()],
            _subscriptions: subscriptions,
        }
    }

    fn scroll(&self) -> &VirtualListScrollHandle {
        &self.scrolls[usize::from(self.tab == ContactsTab::Groups)]
    }
}

fn line() -> f32 {
    type_scale::size(TextRole::Body) * fonts::line_ratio()
}

impl Piece {
    fn height(self) -> f32 {
        match self {
            Self::Heading => PAGE_TOP + line() + 17.0,
            Self::Filter => CARD_PAD.1 + FILTER_HEIGHT + 14.0,
            Self::Letter(_) => 10.0 + line() + 11.0,
            Self::Row(_) => ROW + 6.0,
            Self::End => CARD_PAD.1 - 7.0 + 18.0,
        }
    }
}

impl Workspace {
    /// What the page lists its contacts from.
    pub(super) fn contacts_of<'a>(&'a self, cx: &'a gpui::App) -> Contacts<'a> {
        Contacts {
            threads: &self.data.threads,
            settings: self.settings.read(cx),
            unlocked: &self.unlocked,
            friend_ids: &self.friend_ids,
            send2me_id: &self.account.send2me_id,
            own_uin: &self.account.uin,
        }
    }

    /// Work out the contacts again, if they are shown.
    pub(super) fn list_contacts(&mut self, cx: &mut Context<Self>) {
        if self.page() != Page::Contacts {
            return;
        }
        let tab = self.contacts.tab;
        let rows = self.contacts_of(cx).rows(tab, &self.contacts.typed);
        let mut pieces = vec![Piece::Heading, Piece::Filter];
        let mut letter = None;
        for index in &rows {
            let first = self.data.threads.get(*index).map(|thread| initial(&thread.name));
            if tab == ContactsTab::Friends && letter != first {
                letter = first;
                pieces.extend(first.map(Piece::Letter));
            }
            pieces.push(Piece::Row(*index));
        }
        pieces.push(Piece::End);
        self.contacts.count = rows.len();
        self.contacts.pieces = pieces;
        cx.notify();
    }

    fn show_contacts_tab(&mut self, tab: ContactsTab, window: &mut Window, cx: &mut Context<Self>) {
        self.contacts.tab = tab;
        self.contacts.fields[1].update(cx, |field, cx| field.set_placeholder(tab.filter_hint(), window, cx));
        self.list_contacts(cx);
    }

    fn open_contact(&mut self, id: &str, cx: &mut Context<Self>) {
        self.filter = ThreadFilter::All;
        self.open_by_id(id, cx);
        self.refresh(cx);
    }

    /// The names of the contacts, as listed.
    pub fn listed_contacts(&self) -> Vec<&str> {
        let rows = self.contacts.pieces.iter().filter_map(|piece| match piece {
            Piece::Row(index) => self.data.threads.get(*index),
            _ => None,
        });
        rows.map(|thread| thread.name.as_str()).collect()
    }

    pub(super) fn render_contacts(
        &mut self,
        columns: Columns,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let width = view_size(window).0 - columns.nav_width;
        let pane = list_pane_for_width(width, SIDE_WIDTH);
        let collapsed = pane == ListPane::Collapsed;
        self.contacts.side_open &= collapsed;
        let side = match pane {
            ListPane::Docked(width) => Some(width),
            ListPane::Collapsed => self.contacts.side_open.then_some(width),
        };
        let area = div().flex().flex_1().min_w_0().h_full();
        let area = area.children(side.map(|width| self.contacts_side(width, window, cx)));
        if self.contacts.side_open {
            return area.into_any_element();
        }
        let margin = if collapsed { 12.0 } else { 24.0 };
        let main_width = width - side.unwrap_or_default();
        let body = match self.contacts.tab {
            ContactsTab::Friends | ContactsTab::Groups => {
                self.contacts_list(margin, main_width - 2.0 * margin, window, cx).into_any_element()
            }
            ContactsTab::FriendRequests | ContactsTab::GroupInvites => Self::no_invites(cx).into_any_element(),
        };
        let main = div().flex().flex_col().flex_1().min_w_0().h_full().bg(palette(cx).bg_chat_canvas);
        area.child(main.child(self.contacts_header(collapsed, window, cx)).child(body)).into_any_element()
    }

    fn contacts_header(&self, collapsed: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let tab = self.contacts.tab;
        let menu = collapsed.then(|| {
            let hint = "Danh mục danh bạ & tìm kiếm";
            let open = Self::on_click(cx, |view, _, cx| {
                view.contacts.side_open = true;
                cx.notify();
            });
            Press::new("contacts-menu", hint)
                .tooltip(Some(hint.into()))
                .radius(8.0)
                .on_click(Some(open))
                .render(window, cx)
                .absolute()
                .left(pt(10.0))
                .top(pt(11.0))
                .w(pt(40.0))
                .h(pt(34.0))
                .justify_center()
                .bg(pal.bg_elevated)
                .border(pt(1.0))
                .border_color(pal.border)
                .hover(|style| style.bg(pal.bg_hover))
                .child(icon(lucide::CHEVRON_LEFT, 16.0))
        });
        let start = if collapsed { 44.0 } else { 0.0 };
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(pt(HEADER))
            .pl(pt(start + 30.0 - 9.25))
            .pr(pt(12.0))
            .bg(pal.bg_sidebar)
            .border_b(pt(1.0))
            .border_color(pal.border)
            .text_color(pal.text_primary)
            .children(menu)
            .child(icon(tab.icon(), 18.5))
            .child(div().flex_1().min_w_0().ml(pt(14.75)).truncate().role_text(TextRole::Title).child(tab.title()))
    }

    /// Text field that filters the contacts.
    fn contacts_field(&self, place: usize, height: f32, cx: &Context<Self>) -> Div {
        let pal = palette(cx);
        let filled = place == 0 && !self.contacts.typed.is_empty();
        let input = Input::new(&self.contacts.fields[place]).appearance(false).aria_label("Tìm trong danh bạ");
        let input = Styled::h(input, pt(line())).p(pt(0.0)).role_text(TextRole::Body);
        div()
            .flex()
            .items_center()
            .h(pt(height))
            .pl(pt(15.0 - 6.75 - 1.0))
            .pr(pt(8.0))
            .gap(pt(if place == 0 { 10.0 } else { 12.0 }))
            .bg(pal.bg_input)
            .border(pt(1.0))
            .border_color(if filled { pal.primary.opacity(0.65) } else { pal.border })
            .rounded(pt(8.0))
            .text_color(pal.text_primary)
            .child(icon(lucide::SEARCH, 13.5).text_color(if filled { pal.primary_hover } else { pal.text_muted }))
            .child(div().flex_1().min_w_0().child(input))
    }

    fn contacts_side(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let look_up = Self::on_click(cx, |_, _, cx| cx.emit(WorkspaceEvent::LookUp { ask: false }));
        let groups = Self::on_click(cx, |view, window, cx| view.show_contacts_tab(ContactsTab::Groups, window, cx));
        let tools = [
            ("contacts-phone", PHONE_HINT, lucide::USER_PLUS, look_up),
            ("contacts-groups", ContactsTab::Groups.title(), lucide::USERS, groups),
        ];
        let tools = tools.map(|(id, hint, glyph, click)| {
            Press::new(id, hint)
                .tooltip(Some(hint.into()))
                .radius(7.0)
                .on_click(Some(click))
                .render(window, cx)
                .w(pt(31.0))
                .h(pt(32.0))
                .justify_center()
                .text_color(pal.text_secondary)
                .hover(|style| style.bg(pal.bg_hover).text_color(pal.primary_hover))
                .child(icon(glyph, 16.5))
        });
        let search = self.contacts_field(0, 32.0, cx).flex_1().min_w(pt(120.0));
        let head = div().flex().items_center().gap(pt(6.0)).mb(pt(18.0)).child(search).children(tools);
        let tabs = ContactsTab::ALL.map(|tab| {
            let active = self.contacts.tab == tab;
            let show = Self::on_click(cx, move |view, window, cx| {
                view.contacts.side_open = false;
                view.show_contacts_tab(tab, window, cx);
            });
            let row = Press::new(("contacts-tab", tab as usize), tab.title())
                .toggle(Role::Button, active)
                .radius(8.0)
                .on_click(Some(show))
                .render(window, cx)
                .w_full()
                .h(pt(44.0))
                .mb(pt(10.0))
                .pl(pt(20.0 - 8.5));
            let ink = if active { pal.primary_text } else { pal.text_primary };
            let glyph = icon(tab.icon(), 17.0).text_color(if active { ink } else { pal.text_secondary });
            let title = div().flex_1().min_w_0().ml(pt(15.5)).truncate().role_text(TextRole::Body);
            row.map(|el| if active { el.bg(pal.bg_selected) } else { el.hover(|style| style.bg(pal.bg_hover)) })
                .child(glyph)
                .child(title.text_color(ink).child(tab.title()))
        });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .h_full()
            .w(pt(width))
            .px(pt(12.0 - 1.0))
            .py(pt(14.0 - 2.0))
            .bg(pal.bg_sidebar)
            .border(pt(1.0))
            .border_color(pal.border)
            .child(head)
            .children(tabs)
    }

    fn contacts_list(&mut self, margin: f32, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let heights = self.contacts.pieces.iter().map(|piece| piece.height());
        let sizes: Vec<Size<Pixels>> = heights.map(|height| size(px(0.0), pt_px(height, window))).collect();
        let total = sizes.iter().fold(px(0.0), |sum, size| sum + size.height);
        let scroll = self.contacts.scroll().clone();
        let viewport = scroll.bounds().size.height;
        let bar = (viewport > px(0.0) && total > viewport).then(|| scrolling::bar(&scroll, window, cx));
        let id = if self.contacts.tab == ContactsTab::Groups { "contact-groups" } else { "contact-friends" };
        let list = v_virtual_list(cx.entity(), id, Rc::new(sizes), move |view, range, window, cx| {
            let shown: Vec<Piece> = view.contacts.pieces.get(range).unwrap_or_default().to_vec();
            let draw = |piece| view.contact_piece(piece, margin, width, window, cx);
            shown.into_iter().map(draw).collect::<Vec<AnyElement>>()
        });

        let above = pt_px(Piece::Heading.height() + Piece::Filter.height(), window);
        let typing = self.contacts.fields[1].focus_handle(cx).is_focused(window);
        let hidden = (typing && scroll.offset().y + above <= px(0.0)).then(|| {
            let field = self.contacts_field(1, FILTER_HEIGHT, cx).w(pt(width));
            div().absolute().top(pt(-1000.0)).child(field)
        });
        div().relative().flex_1().min_h_0().child(list.track_scroll(&scroll)).children(bar).children(hidden)
    }

    fn contact_piece(
        &self,
        piece: Piece,
        margin: f32,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pal = palette(cx);
        let inner = width - 2.0 * CARD_PAD.0;
        let card = div().w_full().h_full().px(pt(CARD_PAD.0 - 1.0)).bg(pal.bg_sidebar).border_color(pal.border);
        let card = card.border_l(pt(1.0)).border_r(pt(1.0));
        let drawn = match piece {
            Piece::Heading => {
                let text = self.contacts.tab.heading(self.contacts.count).unwrap_or_default();
                let heading = div().pt(pt(PAGE_TOP)).role_text(TextRole::Body);
                heading.text_color(pal.text_primary).child(text)
            }
            Piece::Filter => {
                let pills = 2.0 * (PILL_WIDTH + 10.0);
                let has_pills = inner >= 160.0 + pills;
                let field_width = if has_pills { (inner - pills).min(270.0) } else { inner.max(120.0) };
                let field = self.contacts_field(1, FILTER_HEIGHT, cx).w(pt(field_width));
                let row = div().flex().gap(pt(10.0)).child(field);
                let row = row.when(has_pills, |el| el.children(contact_pills(cx)));
                card.border_t(pt(1.0)).rounded_t(pt(10.0)).pt(pt(CARD_PAD.1 - 2.0)).child(row)
            }
            Piece::Letter(letter) => {
                let text = div().pt(pt(10.0)).role_text(TextRole::Body).text_color(pal.text_secondary);
                card.child(text.child(letter.to_string()))
            }
            Piece::Row(index) => card.children(self.contact_row(index, window, cx)),
            Piece::End => {
                // Only the foot of the card shows: corners get no rounder than half its height.
                let foot = card.absolute().bottom_0().h(pt(40.0)).border_b(pt(1.0)).rounded_b(pt(10.0));
                div().relative().h(pt(CARD_PAD.1 - 7.0)).overflow_hidden().child(foot)
            }
        };
        div().h(pt(piece.height())).px(pt(margin)).child(drawn).into_any_element()
    }

    fn contact_row(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let pal = palette(cx);
        let contact = self.data.threads.get(index)?;
        let id = contact.id.clone();
        let open = Self::on_click(cx, move |view, _, cx| view.open_contact(&id, cx));
        let face = photo(&contact.name, contact.is_group, contact.avatar.as_deref(), 42.0, cx);
        let name = div().flex_1().min_w_0().truncate().role_text(TextRole::Body).child(contact.name.clone());
        let under = div().absolute().left(pt(60.0)).right(pt(8.0)).bottom(pt(-0.5)).h(pt(1.0));
        let row = Press::new(SharedString::from(format!("contact-{}", contact.id)), contact.name.clone())
            .tooltip(Some(OPEN_HINT.into()))
            .radius(8.0)
            .on_click(Some(open))
            .render(window, cx)
            .w_full()
            .h(pt(ROW))
            .pl(pt(5.0))
            .pr(pt(16.0))
            .gap(pt(13.0))
            .text_color(pal.text_primary)
            .hover(|style| style.bg(pal.bg_hover))
            .child(face)
            .child(name)
            .child(sign("•••", 13.0).flex_none().text_color(pal.text_muted))
            .child(under.bg(pal.border.opacity(0.45)));
        Some(row)
    }

    fn no_invites(cx: &mut Context<Self>) -> Div {
        let view = cx.entity();
        let look_up = FormButton::plain("contacts-lookup", "Tìm bạn qua số điện thoại")
            .letter(lucide::SEARCH)
            .role(TextRole::Label)
            .on_click(move |_, _, cx| view.update(cx, |_, cx| cx.emit(WorkspaceEvent::LookUp { ask: false })));
        let text = div().role_text(TextRole::Body).text_color(palette(cx).text_muted);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .items_center()
            .pt(pt(PAGE_TOP + 60.0))
            .gap(pt(16.0))
            .child(text.child("Chưa có lời mời mới nào đang chờ xử lý."))
            .child(look_up)
    }
}

/// How the contacts are sorted and which are shown, which cannot be changed yet.
fn contact_pills(cx: &gpui::App) -> [Div; 2] {
    let pal = palette(cx);
    let texts = [
        format!("Tên (A-Z)  {}", lucide::CHEVRON_DOWN),
        format!("{}  Tất cả  {}", lucide::SLIDERS, lucide::CHEVRON_DOWN),
    ];
    texts.map(|text| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(pt(PILL_WIDTH))
            .h(pt(FILTER_HEIGHT))
            .bg(pal.bg_input)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(8.0))
            .role_text(TextRole::Label)
            .text_color(pal.text_primary)
            .child(written(text))
    })
}
