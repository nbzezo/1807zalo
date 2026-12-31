//! Page of the friends and groups of the account.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, px, size, AnyElement, App, AppContext, Context, Div, Entity, Focusable, InteractiveElement, IntoElement,
    ParentElement, Pixels, SharedString, Size, Styled, Subscription, Window,
};
use gpui_component::input::{Input, InputState};
use gpui_component::{v_virtual_list, VirtualListScrollHandle};

use super::phone_book::second_name;
use super::thread_menu::WIDTH as MENU_WIDTH;
use super::workspace::{Columns, Workspace, WorkspaceEvent};
use crate::app_core::model::acquaintances::{PeopleGroup, PeopleNote};
use crate::app_core::model::contacts::{
    choice, initial, more_hint, Contacts, ContactsOrder, ContactsTab, ContactsView, EVERYONE, LABEL_MENU, ORDER_MENU,
};
use crate::app_core::model::inbox::ThreadFilter;
use crate::contact_book::BookGroup;
use crate::gpui_ui::components::avatar::{photo, pill as count_pill};
use crate::gpui_ui::components::context_menu::{menu_button, Close, MenuRow};
use crate::gpui_ui::components::menu::MenuItem;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::fonts;
use crate::gpui_ui::scrolling;
use crate::gpui_ui::text::{icon, sign, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px, sheet, solid, through, view_size, white};
use crate::ui_core::count_pill::badge_count_label;
use crate::ui_core::lucide;
use crate::ui_core::navigation::Page;
use crate::ui_core::type_scale::{self, TextRole};
use crate::ui_core::workspace_layout::{list_pane_for_width, ListPane};

const SIDE_WIDTH: f32 = 300.0;
const HEADER: f32 = 56.0;
const ROW: f32 = 60.0;
/// Height of what is said in the place of people.
const NOTE: f32 = 190.0;
const PAGE_TOP: f32 = 23.0;
const CARD_PAD: (f32, f32) = (20.0, 16.0);
const FILTER_HEIGHT: f32 = 34.0;
const PILL_WIDTH: f32 = 126.0;
/// Room for both buttons beside the text field.
const PILLS: f32 = 2.0 * (PILL_WIDTH + 10.0);
const PHONE_HINT: &str = "Thêm bạn qua số điện thoại";
const OPEN_HINT: &str = "Bấm để mở cuộc trò chuyện";

/// One piece of the scrolled list, which together draw the card around the contacts.
#[derive(Clone, Copy, PartialEq)]
enum Piece {
    Heading,
    Filter,
    Letter(char),
    Row(usize),
    /// Heading of a group of the address book, with how many rows it has.
    Group(BookGroup, usize),
    Entry(BookGroup, usize),
    /// Stands for the rows of the address book while there are none.
    Note(&'static str),
    PeopleHead(PeopleGroup, usize),
    /// Somebody who could become a friend, by their place in [`ContactsPage::people`].
    Person(PeopleGroup, usize),
    /// How many suggestions are hidden.
    Hidden(usize),
    PeopleNote(PeopleNote),
    End,
}

pub(super) struct ContactsPage {
    tab: ContactsTab,
    /// The list of tabs is open in a window without room for both.
    side_open: bool,
    shown: ContactsView,
    /// The same text in the box beside the tabs and in the one above the contacts.
    fields: [Entity<InputState>; 2],
    typed: String,
    count: usize,
    pieces: Vec<Piece>,
    /// Ids of the listed people who are no friends yet.
    people: Vec<String>,
    scrolls: [VirtualListScrollHandle; ContactsTab::ALL.len()],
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
            shown: ContactsView::default(),
            fields,
            typed: String::new(),
            count: 0,
            pieces: Vec::new(),
            people: Vec::new(),
            scrolls: std::array::from_fn(|_| VirtualListScrollHandle::new()),
            _subscriptions: subscriptions,
        }
    }

    fn scroll(&self) -> &VirtualListScrollHandle {
        &self.scrolls[self.tab as usize]
    }
}

fn has_room_for_pills(width: f32) -> bool {
    width - 2.0 * CARD_PAD.0 >= 160.0 + PILLS
}

fn line() -> f32 {
    type_scale::size(TextRole::Body) * fonts::line_ratio()
}

impl Piece {
    /// `wraps` when the buttons are below the text field.
    fn height(self, wraps: bool) -> f32 {
        match self {
            Self::Heading => PAGE_TOP + line() + 17.0,
            Self::Filter => CARD_PAD.1 + FILTER_HEIGHT + if wraps { FILTER_HEIGHT + 10.0 } else { 0.0 } + 14.0,
            Self::Letter(_) | Self::Group(..) | Self::PeopleHead(..) => 10.0 + line() + 11.0,
            Self::Row(_) | Self::Entry(..) | Self::Note(_) | Self::Person(..) | Self::Hidden(_) => ROW + 6.0,
            Self::PeopleNote(PeopleNote::Reading) => ROW + 6.0,
            Self::PeopleNote(_) => NOTE,
            Self::End => CARD_PAD.1 - 7.0 + 18.0,
        }
    }
}

impl Workspace {
    /// What the page lists its contacts from.
    pub(super) fn contacts_of<'a>(&'a self, cx: &'a App) -> Contacts<'a> {
        Contacts {
            threads: &self.data.threads,
            settings: self.settings.read(cx),
            unlocked: &self.unlocked,
            friend_ids: &self.friend_ids,
            labels: self.label_catalog(),
            labelled: self.labels.as_ref().map(|labels| &labels.threads),
            send2me_id: &self.account.send2me_id,
            own_uin: &self.account.uin,
            book: &self.phone_book.book,
        }
    }

    /// Work out the contacts again, if they are shown.
    pub(super) fn list_contacts(&mut self, cx: &mut Context<Self>) {
        if self.page() != Page::Contacts {
            return;
        }
        let tab = self.contacts.tab;
        // The number at the tab is wanted on every one of them.
        self.know_people();
        match tab {
            ContactsTab::PhoneBook => return self.list_phone_book(cx),
            ContactsTab::People => return self.list_people(cx),
            ContactsTab::Friends | ContactsTab::Groups => {}
        }
        let contacts = self.contacts_of(cx);
        let rows = contacts.rows(tab, &self.contacts.typed, self.contacts.shown);
        let mut pieces = vec![Piece::Heading, Piece::Filter];
        let mut letter = None;
        for index in &rows {
            let first = self.data.threads.get(*index).map(|thread| initial(&contacts.name_of(thread)));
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

    fn list_phone_book(&mut self, cx: &mut Context<Self>) {
        let rows = self.phone_book_rows(&self.contacts.typed, cx);
        let mut pieces = vec![Piece::Heading, Piece::Filter];
        pieces.extend(self.phone_book.note(rows.len()).map(Piece::Note));
        for group in BookGroup::ALL {
            let own = || rows.iter().filter(move |(of, _)| *of == group);
            let count = own().count();
            if count > 0 {
                pieces.push(Piece::Group(group, count));
                pieces.extend(own().map(|(_, index)| Piece::Entry(group, *index)));
            }
        }
        pieces.push(Piece::End);
        self.contacts.count = rows.len();
        self.contacts.pieces = pieces;
        cx.notify();
    }

    fn list_people(&mut self, cx: &mut Context<Self>) {
        let query = self.contacts.typed.clone();
        let is_friend = |id: &str| self.is_friend_now(id);
        let desk = &self.desk.people;
        let mut pieces = vec![Piece::Heading, Piece::Filter];
        let mut people = Vec::new();
        for group in PeopleGroup::ALL {
            let listed = desk.listed(group, &query, is_friend);
            if !listed.is_empty() {
                pieces.push(Piece::PeopleHead(group, listed.len()));
                for person in listed {
                    pieces.push(Piece::Person(group, people.len()));
                    people.push(person.id.clone());
                }
            }
        }
        let hidden = desk.hidden();
        if hidden > 0 {
            pieces.push(Piece::Hidden(hidden));
        }
        let note = desk.note(people.len() + hidden, &query);
        pieces.splice(2..2, note.map(Piece::PeopleNote));
        pieces.push(Piece::End);
        self.contacts.count = people.len();
        self.contacts.people = people;
        self.contacts.pieces = pieces;
        cx.notify();
    }

    /// Whether the tab has buttons beside its text field.
    fn has_pills(&self) -> bool {
        matches!(self.contacts.tab, ContactsTab::Friends | ContactsTab::Groups)
    }

    /// Whether the buttons are below the text field.
    fn wraps_pills(&self, width: f32) -> bool {
        self.has_pills() && !has_room_for_pills(width)
    }

    /// The people the page offers as friends, as listed.
    pub fn listed_people(&self) -> &[String] {
        &self.contacts.people
    }

    pub(super) fn contacts_tab(&self) -> ContactsTab {
        self.contacts.tab
    }

    pub(super) fn contacts_query(&self) -> &str {
        &self.contacts.typed
    }

    pub fn show_contacts_tab(&mut self, tab: ContactsTab, window: &mut Window, cx: &mut Context<Self>) {
        self.contacts.tab = tab;
        self.contacts.fields[1].update(cx, |field, cx| field.set_placeholder(tab.filter_hint(), window, cx));
        if tab == ContactsTab::People {
            self.read_people(cx);
        }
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
        let width = view_size(window).0 - columns.nav_width - columns.gap;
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
        let body = self.contacts_list(margin, main_width - 2.0 * margin, window, cx);
        let head = self.phone_book_head(margin, cx);
        let pal = palette(cx);
        let main = div().flex().flex_col().flex_1().min_w_0().h_full().bg(through(&pal, pal.bg_chat_canvas));
        let main = main.child(self.contacts_header(collapsed, window, cx)).children(head).child(body);
        area.child(sheet(main, columns.gap, &pal)).into_any_element()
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
            .bg(through(&pal, pal.bg_sidebar))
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
        let invites = self.desk.people.invites(|id| self.is_friend_now(id));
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
                .children((tab == ContactsTab::People && invites > 0).then(|| {
                    count_pill(badge_count_label(invites, 99), pal.danger, white()).mr(pt(10.0))
                }))
        });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .h_full()
            .w(pt(width))
            .px(pt(12.0 - 1.0))
            .py(pt(14.0 - 2.0))
            .bg(through(&pal, pal.bg_sidebar))
            .border(pt(1.0))
            .border_color(through(&pal, pal.border))
            .child(head)
            .children(tabs)
    }

    fn contacts_list(&mut self, margin: f32, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let wraps = self.wraps_pills(width);
        let heights = self.contacts.pieces.iter().map(|piece| piece.height(wraps));
        let sizes: Vec<Size<Pixels>> = heights.map(|height| size(px(0.0), pt_px(height, window))).collect();
        let total = sizes.iter().fold(px(0.0), |sum, size| sum + size.height);
        let scroll = self.contacts.scroll().clone();
        let viewport = scroll.bounds().size.height;
        let bar = (viewport > px(0.0) && total > viewport).then(|| scrolling::bar(&scroll, window, cx));
        let id = match self.contacts.tab {
            ContactsTab::Friends => "contact-friends",
            ContactsTab::Groups => "contact-groups",
            ContactsTab::People => "contact-people",
            ContactsTab::PhoneBook => "contact-book",
        };
        let list = v_virtual_list(cx.entity(), id, Rc::new(sizes), move |view, range, window, cx| {
            let shown: Vec<Piece> = view.contacts.pieces.get(range).unwrap_or_default().to_vec();
            let draw = |piece| view.contact_piece(piece, margin, width, window, cx);
            shown.into_iter().map(draw).collect::<Vec<AnyElement>>()
        });

        let above = pt_px(Piece::Heading.height(wraps) + Piece::Filter.height(wraps), window);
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
        let (inner, wraps) = (width - 2.0 * CARD_PAD.0, self.wraps_pills(width));
        let fill = if pal.is_deep { pal.bg_elevated } else { pal.bg_sidebar };
        let card = div().w_full().h_full().px(pt(CARD_PAD.0 - 1.0)).bg(fill).border_color(pal.border);
        let card = card.border_l(pt(1.0)).border_r(pt(1.0));
        let drawn = match piece {
            Piece::Heading => {
                let text = self.contacts.tab.heading(self.contacts.count);
                let heading = div().pt(pt(PAGE_TOP)).role_text(TextRole::Body);
                heading.text_color(pal.text_primary).child(text)
            }
            Piece::Filter => {
                let has_pills = self.has_pills();
                let pills = if has_pills { PILLS } else { 0.0 };
                let room = if wraps { inner } else { (inner - pills).min(270.0) };
                let field_width = room.max(120.0);
                let field = self.contacts_field(1, FILTER_HEIGHT, cx).w(pt(field_width));
                let pills = has_pills.then(|| self.contact_pills(cx));
                let pills = div().flex().gap(pt(10.0)).children(pills.into_iter().flatten());
                let row = div().flex().gap(pt(10.0)).when(wraps, |el| el.flex_col()).child(field).child(pills);
                card.border_t(pt(1.0)).rounded_t(pt(10.0)).pt(pt(CARD_PAD.1 - 2.0)).child(row)
            }
            Piece::Letter(letter) => {
                let text = div().pt(pt(10.0)).role_text(TextRole::Body).text_color(pal.text_secondary);
                card.child(text.child(letter.to_string()))
            }
            Piece::Row(index) => card.children(self.contact_row(index, window, cx)),
            Piece::Group(group, count) => {
                let text = div().pt(pt(10.0)).role_text(TextRole::Body).text_color(pal.text_secondary);
                card.child(text.child(format!("{} ({count})", group.title())))
            }
            Piece::Entry(group, index) => card.children(self.phone_book_row(group, index, ROW, cx)),
            Piece::Note(note) => card.child(self.phone_book_note(note, cx)),
            Piece::PeopleHead(group, count) => {
                let text = div().pt(pt(10.0)).role_text(TextRole::Body).text_color(pal.text_secondary);
                card.child(text.child(format!("{} ({count})", group.title())))
            }
            Piece::Person(group, place) => {
                let id = self.contacts.people.get(place);
                card.children(id.and_then(|id| self.acquaintance_row(group, id, ROW, window, cx)))
            }
            Piece::Hidden(count) => card.child(self.hidden_people(count, cx)),
            Piece::PeopleNote(note) => card.child(self.people_note(note, cx)),
            Piece::End => {
                // Only the foot of the card shows: corners get no rounder than half its height.
                let foot = card.absolute().bottom_0().h(pt(40.0)).border_b(pt(1.0)).rounded_b(pt(10.0));
                div().relative().h(pt(CARD_PAD.1 - 7.0)).overflow_hidden().child(foot)
            }
        };
        div().h(pt(piece.height(wraps))).px(pt(margin)).child(drawn).into_any_element()
    }

    fn contact_row(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let pal = palette(cx);
        let contact = self.data.threads.get(index)?;
        let id = contact.id.clone();
        let (shown, second) = self.shown_names(contact, cx);
        let more = self.contact_more(&id, &shown, cx);
        let open = Self::on_click(cx, move |view, _, cx| view.open_contact(&id, cx));
        let face = photo(&shown, contact.is_group, contact.avatar.as_deref(), 42.0, cx);
        let name = div().max_w_full().truncate().role_text(TextRole::Body).child(shown.clone());
        let second = second.map(|second| second_name(second, pal.text_muted));
        let name = div().flex().flex_1().min_w_0().items_center().gap(pt(8.0)).child(name).children(second);
        let under = div().absolute().left(pt(60.0)).right(pt(8.0)).bottom(pt(-0.5)).h(pt(1.0));
        let row = Press::new(SharedString::from(format!("contact-{}", contact.id)), shown)
            .tooltip(Some(OPEN_HINT.into()))
            .radius(8.0)
            .on_click(Some(open))
            .render(window, cx)
            .w_full()
            .h(pt(ROW))
            .pl(pt(5.0))
            .pr(pt(48.0))
            .gap(pt(13.0))
            .text_color(pal.text_primary)
            .hover(|style| style.bg(pal.bg_hover))
            .child(face)
            .child(name)
            .child(under.bg(pal.border.opacity(0.45)));
        let row = self.with_menu(&contact.id, row.into_any_element(), cx);
        Some(div().relative().child(row).child(more))
    }

    /// Button "•••" of a contact, with the menu of the conversation.
    fn contact_more(&self, id: &str, name: &str, cx: &Context<Self>) -> Div {
        let pal = palette(cx);
        let hint = SharedString::from(more_hint(name));
        let button_id = SharedString::from(format!("contact-more-button-{id}"));
        let button = menu_button(
            SharedString::from(format!("contact-more-{id}")),
            MENU_WIDTH,
            move |click, open, window, cx| {
                Press::new(button_id, hint.clone())
                    .tooltip((!open).then_some(hint))
                    .expanded(open)
                    .radius(7.0)
                    .on_click(Some(click))
                    .render(window, cx)
                    .w(pt(32.0))
                    .h(pt(28.0))
                    .justify_center()
                    .text_color(if open { pal.text_primary } else { pal.text_muted })
                    .hover(|style| style.bg(pal.bg_hover).text_color(pal.text_primary))
                    .child(sign("•••", 13.0))
                    .into_any_element()
            },
            Self::menu_of(id, cx),
        );
        div().absolute().right(pt(8.0)).top(pt((ROW - 28.0) / 2.0)).child(button)
    }

    /// Buttons that sort the contacts and pick whose are listed.
    fn contact_pills(&self, cx: &Context<Self>) -> [AnyElement; 2] {
        let shown = self.contacts.shown;
        let picked = shown.label_of(self.label_catalog()).map(|label| label.id);
        let order = format!("{}  {}", shown.order.title(), lucide::CHEVRON_DOWN);
        let whose = shown.shown(self.label_catalog());
        let filter = format!("{}  {whose}  {}", lucide::SLIDERS, lucide::CHEVRON_DOWN);
        let view = cx.entity();
        let orders = menu_button(
            "contacts-order",
            ORDER_MENU,
            pill("contacts-order-button", shown.order.title().to_owned(), order, false),
            move |close, _, _| {
                let rows = ContactsOrder::ALL.map(|order| {
                    let row = MenuItem::context(order.title(), choice(order.title(), order == shown.order));
                    Self::shows(&view, close, row, ContactsView { order, ..shown })
                });
                rows.into()
            },
        );
        let (view, catalog) = (cx.entity(), self.label_catalog().to_vec());
        let labels = menu_button(
            "contacts-label",
            LABEL_MENU,
            pill("contacts-label-button", whose, filter, picked.is_some()),
            move |close, _, _| {
                let everyone = MenuItem::context("everyone", choice(EVERYONE, picked.is_none()));
                let mut rows = vec![Self::shows(&view, close, everyone, ContactsView { label: None, ..shown })];
                rows.extend(catalog.iter().map(|label| {
                    let (id, color) = (("contacts-label", label.id as u64), solid(label.color));
                    let row = MenuItem::context_dot(id, label.name.clone(), color, picked == Some(label.id));
                    Self::shows(&view, close, row, ContactsView { label: Some(label.id), ..shown })
                }));
                rows
            },
        );
        [orders.into_any_element(), labels.into_any_element()]
    }

    /// `row` of a menu that lists the contacts as `shown`.
    fn shows(view: &Entity<Self>, close: &Close, row: MenuItem, shown: ContactsView) -> MenuRow {
        let (view, close) = (view.clone(), close.clone());
        let row = row.on_click(move |_, window, cx| {
            close(window, cx);
            view.update(cx, |view, cx| {
                view.contacts.shown = shown;
                view.list_contacts(cx);
            });
        });
        row.into()
    }
}

/// Button that shows `text` and opens a menu, tinted while it leaves some contacts out.
fn pill(
    id: &'static str,
    name: String,
    text: String,
    is_set: bool,
) -> impl FnOnce(ClickHandler, bool, &mut Window, &mut App) -> AnyElement {
    move |click, open, window, cx| {
        let pal = palette(cx);
        Press::new(id, name)
            .expanded(open)
            .radius(8.0)
            .on_click(Some(click))
            .render(window, cx)
            .justify_center()
            .min_w(pt(PILL_WIDTH))
            .h(pt(FILTER_HEIGHT))
            .px(pt(8.0))
            .bg(if is_set { pal.bg_selected } else { pal.bg_input })
            .border(pt(1.0))
            .border_color(pal.border)
            .whitespace_nowrap()
            .role_text(TextRole::Label)
            .text_color(if is_set { pal.primary_text } else { pal.text_primary })
            .child(written(text))
            .into_any_element()
    }
}
