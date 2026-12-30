//! Conversation list: search, filters and rows.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, fill, point, px, size, AnyElement, App, Bounds, ContentMask, Context, Div, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Pixels, RenderOnce, ScrollStrategy, SharedString, Size, Stateful,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::{MoveDown, MoveUp};
use gpui_component::{v_virtual_list, Selectable};

use super::label_filter::{label_filter, LabelPick};
use super::thread_row::{FillOver, RowShape, HIT_HEIGHT, ROW_LEFT, ROW_RADIUS, ROW_RIGHT};
use super::workspace::{Columns, Workspace, WorkspaceEvent};
use crate::app_core::model::group_invite::CREATE_TITLE;
use crate::app_core::model::inbox::{
    is_phone_query, matches_hidden_pin, stranger_box_place, ListQuery, MsgHits, ThreadFilter,
};
use crate::chat::StrangerBoxSummary;
use crate::chat_motion::{covered, ease_out_quart, ROW_FILL_SECS, TAB_SECS};
use crate::gpui_ui::components::avatar::{dot_at, pill};
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::menu::MenuItem;
use crate::gpui_ui::components::popup::popover;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::components::search_box::SearchBox;
use crate::gpui_ui::fonts;
use crate::gpui_ui::motion::{motion, over_mark, travel};
use crate::gpui_ui::scrolling::{self, BAR_ROOM};
use crate::gpui_ui::text::{icon, line_width, sign, text_width, TextRoleExt};
use crate::gpui_ui::theme::{mix, palette, pt, pt_px, soft_stroke, soft_tint, through, white};
use crate::message_search::SearchState;
use crate::store::{parse_search_query, SearchHas};
use crate::ui_core::count_pill::{badge_count_label, badge_pill_width, BADGE_PILL_HEIGHT};
use crate::ui_core::lucide;
use crate::ui_core::navigation::Direction;
use crate::ui_core::type_scale::{self, TextRole};
use crate::ui_core::workspace_layout::{filter_tab_metrics, filter_tabs_fit, filter_tabs_room, FILTER_TABS_MORE_W};

/// Room above the rows, and above a line that stands for them.
const LIST_TOP: f32 = 4.0;
const NOTE_TOP: f32 = 34.0;
/// Height of a filter tab, and the room beside its words.
const TAB_HEIGHT: f32 = 26.0;
const TAB_PAD: f32 = 7.0;
const SEARCH_HINT: &str = "Tìm hội thoại, SĐT hoặc tin nhắn (hỗ trợ bộ lọc: from: in: has:link|file|image|voice is:starred|pinned #tag \"cụm từ\")";

/// One entry of the scrolled list.
#[derive(Clone, Copy)]
enum Item {
    Top,
    Thread(usize),
    Strangers,
    HitsHeading,
    Hit(usize),
    /// Progress or failure of the message search.
    Status(&'static str),
    /// Stands for an empty list.
    Note(&'static str),
}

/// What the list shows, worked out when something it depends on changes.
#[derive(Default)]
pub(super) struct ListContent {
    /// Places of the listed conversations, in order.
    pub rows: Vec<usize>,
    pub hits: MsgHits,
    pub strangers: StrangerBoxSummary,
    /// The search text is the PIN of hidden conversations.
    pub pin_entered: bool,
    items: Vec<Item>,
    tabs: Vec<(ThreadFilter, &'static str, usize)>,
    pinned: usize,
    /// Folders with their unread messages.
    folders: Vec<(String, usize)>,
}

/// Button that lists the filter tabs without room.
#[derive(IntoElement)]
struct MoreTabs {
    unread: bool,
    open: bool,
}

impl Selectable for MoreTabs {
    fn selected(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for MoreTabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let name = if self.unread { "Bộ lọc khác, có tin chưa đọc" } else { "Bộ lọc khác" };
        let dots = [-5.0, 0.0, 5.0].map(|x| {
            dot_at(FILTER_TABS_MORE_W * 0.5 + x, 0.5 * TAB_HEIGHT, 1.7, pal.text_secondary)
                .group_hover("more-tabs", |dot| dot.bg(pal.text_primary))
        });
        Press::new("tabs-more", name)
            .tooltip(Some(name.into()))
            .render(window, cx)
            .group("more-tabs")
            .w(pt(FILTER_TABS_MORE_W))
            .h(pt(TAB_HEIGHT))
            .children(dots)
            .when(self.unread, |el| el.child(dot_at(FILTER_TABS_MORE_W * 0.5 + 9.0, 6.0, 3.0, pal.danger)))
    }
}

fn line_height(role: TextRole) -> f32 {
    type_scale::size(role) * fonts::line_ratio()
}

/// Square button beside the search box and above the rail.
fn tool(
    id: &'static str,
    hint: &'static str,
    (width, height): (f32, f32),
    on_click: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let pal = palette(cx);
    Press::new(id, hint)
        .tooltip(Some(hint.into()))
        .radius(8.0)
        .on_click(Some(on_click))
        .render(window, cx)
        .w(pt(width))
        .h(pt(height))
        .justify_center()
        .bg(pal.bg_input)
        .border(pt(1.0))
        .border_color(pal.border)
}

impl Workspace {
    /// Work out the list again.
    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        self.chat.changed();
        self.publish_tabs(cx);
        let query = ListQuery::new(&self.query(cx));
        let settings = self.settings.read(cx);
        let pin_entered = matches_hidden_pin(settings, &mut self.pin_checked, query.text());
        if !settings.split_priority_inbox && self.filter == ThreadFilter::Other {
            self.filter = ThreadFilter::All;
        }
        let inbox = self.inbox(settings);
        let rows = inbox.rows(&query, pin_entered);
        let looks_into_messages = self.search_settled && query.searches_messages();
        let hits = if looks_into_messages && !pin_entered {
            inbox.message_hits(&query, self.data.message_search.db_hits())
        } else {
            Vec::new()
        };
        let strangers = inbox.stranger_box();
        let folders = settings.chat_folders.iter().map(|f| (f.name.clone(), inbox.folder_unread(f))).collect();
        let (tabs, pinned) = (inbox.tabs(), inbox.pinned_count());

        let mut items = vec![Item::Top];
        items.extend(rows.iter().map(|index| Item::Thread(*index)));
        let offers_strangers =
            query.is_empty() && matches!(self.filter, ThreadFilter::All | ThreadFilter::Direct) && strangers.count > 0;
        if offers_strangers {
            let place = stranger_box_place(&self.data.threads, &rows, &settings.pinned_threads, strangers.latest_ts);
            items.insert(place + 1, Item::Strangers);
        }
        if !hits.is_empty() {
            items.push(Item::HitsHeading);
            items.extend((0..hits.len()).map(Item::Hit));
        }
        let search = if query.searches_messages() { self.data.message_search.state() } else { SearchState::Idle };
        match search {
            SearchState::Pending => items.push(Item::Status("Đang tìm trong lịch sử tin nhắn…")),
            SearchState::Failed => {
                items.push(Item::Status("⚠️ Không đọc được lịch sử tin nhắn, kết quả có thể thiếu."));
            }
            SearchState::Idle | SearchState::Ready if rows.is_empty() && hits.is_empty() && !query.is_empty() => {
                items.push(Item::Note("Không tìm thấy hội thoại hoặc tin nhắn phù hợp."));
            }
            _ => {}
        }
        if query.is_empty() && rows.is_empty() && settings.split_priority_inbox && self.filter == ThreadFilter::Other {
            items.push(Item::Note("Chưa có hội thoại nào trong mục Khác."));
        }
        self.list = ListContent { rows, hits, strangers, pin_entered, items, tabs, pinned, folders };
        self.list_contacts(cx);
        self.list_feed(cx);
        cx.notify();
    }

    /// Scroll to the open conversation.
    pub(super) fn reveal_selected(&self) {
        let selected = self.data.selected_thread_index;
        let place = self.list.items.iter().position(|item| matches!(item, Item::Thread(index) if *index == selected));
        if let Some(place) = place {
            self.list_scroll.scroll_to_item(place, ScrollStrategy::Nearest);
        }
    }

    pub(super) fn render_list(
        &mut self,
        columns: Columns,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pal = palette(cx);
        let rail = columns.breakpoints.sidebar_is_rail;
        let query = self.query(cx);
        let head = if rail {
            self.rail_head(columns.breakpoints.is_narrow_w, window, cx)
        } else {
            self.list_head(&query, columns.list_width - 24.0, window, cx)
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .h_full()
            .w(pt(columns.list_width))
            .bg(through(&pal, pal.bg_sidebar))
            .border(pt(1.0))
            .border_color(through(&pal, pal.border))
            .child(head)
            .child(div().flex_none().h(pt(1.0)).bg(through(&pal, pal.border)))
            .when(!rail && self.filter == ThreadFilter::Strangers, |el| el.child(self.strangers_chip(window, cx)))
            .when(is_phone_query(&query), |el| el.child(self.phone_card(&query, cx)))
            .when(!rail, |el| el.child(div().flex_none().pl(pt(11.0)).mt(pt(6.0)).child(self.label_filter(cx))))
            .child(self.rows(rail, window, cx))
    }

    fn rail_head(&self, narrow: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let hint = if narrow {
            "Mở rộng cửa sổ & thoát chế độ thu gọn"
        } else {
            "Mở rộng danh sách hội thoại"
        };
        let expand = Self::on_click(cx, move |view, window, cx| view.expand_list(narrow, window, cx));
        let look_up = Self::on_click(cx, |_, _, cx| cx.emit(WorkspaceEvent::LookUp { ask: false }));
        let expand = tool("list-expand", hint, (42.0, 30.0), expand, window, cx)
            .text_color(pal.primary_hover)
            .hover(|style| style.bg(pal.bg_hover))
            .child(sign("»", 15.0));
        let look_up = tool("list-lookup", "Tìm kiếm hội thoại & Tra cứu SĐT", (42.0, 32.0), look_up, window, cx)
            .text_color(pal.primary_hover)
            .child(icon(lucide::SEARCH, 16.0));
        let head = div().flex().flex_col().flex_none().items_center().pt(pt(11.0)).pb(pt(26.0));
        head.child(expand).child(look_up.mt(pt(12.0)))
    }

    fn list_head(&self, query: &str, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let look_up = Self::on_click(cx, |_, _, cx| cx.emit(WorkspaceEvent::LookUp { ask: false }));
        let look_up = tool("list-lookup", "Tìm kiếm số điện thoại Zalo & Kết bạn", (32.0, 32.0), look_up, window, cx)
            .map(|el| {
                if self.looking_up {
                    return el.bg(pal.primary.opacity(0.22)).border_color(pal.primary).text_color(pal.primary_hover);
                }
                el.text_color(pal.text_secondary)
                    .hover(|style| style.bg(pal.bg_hover).border_color(pal.primary).text_color(pal.primary_hover))
            })
            .child(icon(lucide::USER_PLUS, 16.5));
        let group = Self::on_click(cx, |view, _, cx| view.new_group(None, cx));
        let group = tool("list-new-group", CREATE_TITLE, (32.0, 32.0), group, window, cx)
            .text_color(pal.text_secondary)
            .hover(|style| style.bg(pal.bg_hover).border_color(pal.primary).text_color(pal.primary_hover))
            .child(icon(lucide::USERS, 15.0).mr(pt(4.0)))
            .child(icon(lucide::PLUS, 9.0).absolute().right(pt(3.5)).top(pt(5.0)));
        let collapse = Self::on_click(cx, |view, _, cx| view.collapse_list(true, cx));
        let collapse =
            tool("list-collapse", "Thu gọn danh sách thành thanh biểu tượng", (28.0, 32.0), collapse, window, cx)
                .text_color(pal.text_secondary)
                .hover(|style| style.bg(pal.bg_hover).text_color(pal.primary_hover))
                .child(sign("«", 14.0));
        let search = SearchBox::new(&self.search, "Tìm kiếm", SEARCH_HINT);
        let search = div()
            .flex_1()
            .min_w_0()
            .capture_action(cx.listener(|view, _: &MoveUp, _, cx| view.step_from_search(Direction::Prev, cx)))
            .capture_action(cx.listener(|view, _: &MoveDown, _, cx| view.step_from_search(Direction::Next, cx)))
            .child(search);
        let search = div().flex().gap(pt(6.0)).child(search);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .pl(pt(11.0))
            .pr(pt(12.0))
            .pt(pt(11.0))
            .pb(pt(14.0))
            .child(search.child(look_up).child(group).child(collapse))
            .children(operator_chips(query, cx))
            .child(self.tabs(width, window, cx))
            .when(!self.list.folders.is_empty(), |el| el.child(self.folder_chips(window, cx)))
    }

    /// Filter tabs; those without room are in a menu.
    fn tabs(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let (font, room) = filter_tab_metrics(width, self.settings.read(cx).split_priority_inbox);
        // The fill of the open tab reaches into the room between the words.
        let gap = (room - 2.0 * (TAB_PAD - 2.0)).max(0.0);
        let caption = type_scale::size(TextRole::Caption);
        let tab_width = |(filter, label, unread): &(ThreadFilter, &'static str, usize), window: &Window| {
            // The words of the open tab are bold.
            let weight = if *filter == self.filter { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
            let badge = badge_pill_width(text_width(badge_count_label(*unread, 99), caption, window)) + 4.0;
            line_width(label, font, weight, window) + 2.0 * TAB_PAD + if *unread > 0 { badge } else { 0.0 }
        };
        let widths: Vec<f32> = self.list.tabs.iter().map(|tab| tab_width(tab, window)).collect();
        let active = self.list.tabs.iter().position(|(filter, ..)| *filter == self.filter).unwrap_or(0);
        let fit = filter_tabs_fit(filter_tabs_room(width, self.list.pinned > 0), &widths, gap, active);
        let place = fit.visible.iter().position(|index| *index == active).unwrap_or(0);
        let (place, moving) = travel("tabs-mark", place as f32, TAB_SECS, ease_out_quart, window, cx);
        let mut used = 0.0;
        let mut tabs = Vec::new();
        let mut row = div().flex().flex_none().items_start().h(pt(TAB_HEIGHT)).mt(pt(14.0)).gap(pt(gap));
        for (position, index) in fit.visible.into_iter().enumerate() {
            let (Some((filter, label, unread)), Some(width)) = (self.list.tabs.get(index).copied(), widths.get(index))
            else {
                continue;
            };
            let selected = filter == self.filter;
            used += width + gap;
            let pick = Self::on_click(cx, move |view, _, cx| view.set_filter(filter, cx));
            let name = if unread > 0 { format!("{label}, {unread} tin chưa đọc") } else { label.to_owned() };
            let half = 0.5 * font * fonts::line_ratio();
            let text = div().absolute().left(pt(TAB_PAD)).top(pt(0.5 * TAB_HEIGHT - half)).whitespace_nowrap().sized_text(font);
            let text = text.when(selected, |el| el.strong());
            let tab = Press::new(("tab", index), name)
                .role(Role::Tab)
                .radius(0.5 * TAB_HEIGHT)
                .on_click(Some(pick))
                .render(window, cx)
                .aria_selected(selected)
                .w(pt(*width))
                .h(pt(TAB_HEIGHT))
                .map(|el| {
                    if moving {
                        el.text_color(mix(pal.text_secondary, pal.primary_text, covered(position, place)))
                    } else if selected {
                        el.bg(pal.bg_selected).text_color(pal.primary_text)
                    } else {
                        el.text_color(pal.text_secondary).hover(|style| style.text_color(pal.text_primary))
                    }
                })
                .child(text.child(label))
                .when(unread > 0, |el| {
                    let badge = pill(badge_count_label(unread, 99), pal.danger, white());
                    el.child(div().absolute().right(pt(TAB_PAD - 2.0)).top(pt(0.5 * (TAB_HEIGHT - BADGE_PILL_HEIGHT))).child(badge))
                });
            tabs.push(tab);
        }
        row = if moving {
            let radius = pt_px(0.5 * TAB_HEIGHT, window);
            over_mark(row, tabs, place, move |tab, _, window| {
                window.paint_quad(fill(tab, pal.bg_selected).corner_radii(radius));
            })
        } else {
            row.children(tabs)
        };
        if !fit.overflowed.is_empty() {
            let hidden: Vec<_> =
                fit.overflowed.iter().filter_map(|index| self.list.tabs.get(*index).copied()).collect();
            let trigger = MoreTabs { unread: hidden.iter().any(|(.., unread)| *unread > 0), open: false };
            let view = cx.entity();
            used += FILTER_TABS_MORE_W + gap;
            row = row.child(popover("tabs-menu", trigger, 180.0, move |close, _, _| {
                let rows = hidden.iter().map(|&(filter, label, unread)| {
                    let (view, close) = (view.clone(), close.clone());
                    let item = MenuItem::new(("tab-item", filter as usize), label).on_click(move |_, window, cx| {
                        view.update(cx, |view, cx| view.set_filter(filter, cx));
                        close(window, cx);
                    });
                    if unread > 0 { item.shortcut(badge_count_label(unread, 99)) } else { item }.into_any_element()
                });
                rows.collect()
            }));
        }
        let labels = [format!("Đã ghim ({})", self.list.pinned), format!("Ghim ({})", self.list.pinned)];
        let fits = |label: &String| text_width(label.clone(), caption, window) + 4.0 <= width - used;
        let pinned = labels.into_iter().find(fits).filter(|_| self.list.pinned > 0);
        row.children(pinned.map(|label| {
            let text = div().ml_auto().h_full().flex().items_center().role_text(TextRole::Caption);
            text.whitespace_nowrap().text_color(pal.text_muted).child(label)
        }))
    }

    fn folder_chips(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let active = self.settings.read(cx).active_chat_folder.clone();
        let all = std::iter::once((String::new(), 0)).chain(self.list.folders.iter().cloned());
        let mut row = div().id("folders").flex().items_center().mt(pt(8.0)).gap(pt(6.0)).overflow_x_scroll();
        for (index, (name, unread)) in all.enumerate() {
            let selected = name == active;
            let shown = if name.is_empty() { "Tất cả" } else { &name };
            let label = if unread > 0 { format!("{shown} ({unread})") } else { shown.to_owned() };
            let pick = Self::on_click(cx, move |view, _, cx| {
                let name = name.clone();
                view.settings.update(cx, |settings, cx| {
                    if settings.active_chat_folder != name {
                        settings.active_chat_folder = name;
                        settings.save();
                        cx.notify();
                    }
                });
            });
            let chip = Press::new(("folder", index), label.clone())
                .toggle(Role::Button, selected)
                .radius(12.0)
                .on_click(Some(pick))
                .render(window, cx)
                .h(pt(24.0))
                .px(pt(9.0))
                .border(pt(1.0))
                .whitespace_nowrap()
                .role_text(TextRole::Label)
                .map(|el| {
                    if selected {
                        let accent = pal.primary;
                        el.bg(soft_tint(&pal, accent))
                            .border_color(soft_stroke(&pal, accent))
                            .text_color(pal.primary_hover)
                    } else {
                        el.bg(pal.bg_input)
                            .border_color(pal.bg_input)
                            .text_color(pal.text_secondary)
                            .hover(|style| style.bg(pal.bg_hover).border_color(pal.bg_hover))
                    }
                })
                .child(label);
            row = row.child(chip);
        }
        let hint = "Quản lý thư mục hội thoại";
        let manage = Press::new("folders-manage", hint)
            .tooltip(Some(hint.into()))
            .radius(8.0)
            .on_click(Some(Self::on_click(cx, |_, _, cx| cx.emit(WorkspaceEvent::ManageFolders))))
            .render(window, cx)
            .px(pt(9.0))
            .h(pt(line_height(TextRole::Body) + 2.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .text_color(pal.text_primary)
            .hover(|style| style.bg(pal.bg_hover).border_color(pal.primary))
            .child(icon(lucide::SETTINGS, type_scale::size(TextRole::Body)));
        row.child(manage)
    }

    /// Says that only strangers are listed, and ends that.
    fn strangers_chip(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let hint = "Quay lại tất cả cuộc trò chuyện";
        let back = Self::on_click(cx, |view, _, cx| view.set_filter(ThreadFilter::All, cx));
        let chip = Press::new("strangers-close", hint)
            .tooltip(Some(hint.into()))
            .radius(12.0)
            .on_click(Some(back))
            .render(window, cx)
            .h(pt(24.0))
            .pl(pt(10.0))
            .pr(pt(6.25))
            .gap(pt(2.25))
            .role_text(TextRole::Label)
            .bg(pal.primary.opacity(0.14))
            .hover(|style| style.bg(pal.primary.opacity(0.22)))
            .text_color(pal.primary_hover)
            .child(format!("Người lạ ({})", self.list.strangers.count))
            .child(icon(lucide::X, 11.5));
        div().flex().flex_none().pl(pt(9.0)).pt(pt(10.0)).pb(pt(2.0)).child(chip)
    }

    fn phone_card(&self, number: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let view = cx.entity();
        let look_up = FormButton::primary("phone-lookup", "Tìm SĐT", true)
            .role(TextRole::Label)
            .radius(6.0)
            .on_click(move |_, _, cx| view.update(cx, |_, cx| cx.emit(WorkspaceEvent::LookUp { ask: true })));
        let title = div().truncate().role_text(TextRole::Label).text_color(pal.text_primary);
        let hint = div().truncate().mt(pt(4.0)).role_text(TextRole::Caption).text_color(pal.text_secondary);
        let text = div()
            .flex_1()
            .min_w_0()
            .child(title.child(format!("Tìm Zalo qua SĐT: {number}")))
            .child(hint.child("Nhấn nút Tìm hoặc phím Enter để tra cứu"));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(pt(8.0))
            .mx(pt(8.0))
            .mt(pt(10.0))
            .mb(pt(4.0))
            .px(pt(10.0))
            .py(pt(7.0))
            .rounded(pt(9.0))
            .bg(pal.primary.opacity(0.14))
            .border(pt(1.0))
            .border_color(pal.primary)
            .child(div().w(pt(20.0)).pl(pt(2.0)).text_color(pal.primary_hover).child(icon(lucide::USER_PLUS, 16.0)))
            .child(text)
            .child(look_up)
    }

    /// Narrows the list to some labels.
    fn label_filter(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (view, picks) = (cx.entity(), cx.entity());
        let shown = move |cx: &App| {
            let view = view.read(cx);
            (view.labels.as_ref().map_or(Vec::new(), |labels| labels.catalog.clone()), view.picked_labels.clone())
        };
        label_filter("label-filter", self.picked_labels.len(), shown, move |pick, _, cx| {
            picks.update(cx, |view, cx| match pick {
                LabelPick::Manage => cx.emit(WorkspaceEvent::ManageLabels { create: false }),
                LabelPick::Clear | LabelPick::Flip(_) => {
                    pick.apply(&mut view.picked_labels);
                    view.refresh(cx);
                }
            });
        })
    }

    fn item_height(&self, item: Item, rail: bool, cx: &App) -> f32 {
        match item {
            Item::Top => LIST_TOP,
            Item::Thread(_) | Item::Strangers => {
                self.settings.read(cx).conversation_density.sidebar_row_height(rail) + 6.0
            }
            Item::HitsHeading => 12.0 + line_height(TextRole::Label) + 12.0,
            Item::Hit(_) => HIT_HEIGHT + 6.0,
            Item::Status(_) => line_height(TextRole::Caption) + 6.0,
            Item::Note(_) => NOTE_TOP + line_height(TextRole::Label),
        }
    }

    fn rows(&mut self, rail: bool, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let heights: Vec<f32> = self.list.items.iter().map(|item| self.item_height(*item, rail, cx)).collect();
        let total = pt_px(heights.iter().sum(), window);
        let viewport = self.list_scroll.bounds().size.height;
        let overflows = viewport > px(0.0) && total > viewport;
        let sizes: Vec<Size<Pixels>> = heights.iter().map(|height| size(px(0.0), pt_px(*height, window))).collect();
        let bar_room = if overflows { BAR_ROOM } else { 0.0 };
        let moved = self.follow_fill(&sizes, viewport, window, cx);
        let shape = RowShape { rail, bar: bar_room, fill: moved.map(|(_, under)| under) };
        let mark = moved.map(|(top, _)| self.moving_fill(top, rail, bar_room, window, cx));
        let list = v_virtual_list(cx.entity(), "threads", Rc::new(sizes), move |view, range, window, cx| {
            let shown: Vec<Item> = view.list.items.get(range).unwrap_or_default().to_vec();
            shown.into_iter().map(|item| view.item(item, shape, window, cx)).collect::<Vec<AnyElement>>()
        });
        let bar = overflows.then(|| scrolling::bar(&self.list_scroll, window, cx));
        let area = div().relative().flex_1().min_h_0().mt(pt(6.0));
        area.children(mark).child(list.track_scroll(&self.list_scroll)).children(bar)
    }

    /// Where the fill of the open conversation is among rows of `sizes` while it moves to another
    /// row, and what it is over.
    fn follow_fill(
        &mut self,
        sizes: &[Size<Pixels>],
        viewport: Pixels,
        window: &Window,
        cx: &App,
    ) -> Option<(f32, FillOver)> {
        let from = -self.list_scroll.offset().y;
        let top = |id: &str| {
            let index = self.data.threads.iter().position(|thread| thread.id == id)?;
            let place = self.list.items.iter().position(|item| matches!(item, Item::Thread(at) if *at == index))?;
            let top = sizes.iter().take(place).fold(px(0.0), |sum, size| sum + size.height);
            let height = sizes.get(place)?.height;
            (top + height > from && top < from + viewport).then_some(f32::from(top))
        };
        let open = self.data.selected().map(|open| open.id.as_str());
        let (now, secs) = (cx.background_executor().now(), motion(cx).secs(ROW_FILL_SECS));
        let place = self.row_fill.follow(open, top, now, secs);
        place.map(|place| {
            window.request_animation_frame();
            let mut bottom = 0.0;
            let mut items = self.list.items.iter().zip(sizes);
            let under = items.find(|(_, size)| {
                bottom += f32::from(size.height);
                bottom > place + 0.5 * f32::from(size.height)
            });
            let under = under.and_then(|(item, _)| if let Item::Thread(index) = item { Some(*index) } else { None });
            (place, FillOver(under))
        })
    }

    /// The fill of the open conversation `top` pixels down the list, under the rows.
    fn moving_fill(&self, top: f32, rail: bool, bar: f32, window: &Window, cx: &App) -> impl IntoElement {
        let density = self.settings.read(cx).conversation_density;
        let height = pt_px(density.sidebar_row_height(rail), window);
        let (left, right) = (pt_px(ROW_LEFT, window), pt_px(ROW_RIGHT + bar, window));
        let (radius, color) = (pt_px(ROW_RADIUS, window), palette(cx).on_selected_row().bg_selected);
        let scroll = self.list_scroll.clone();
        let draw = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let origin = bounds.origin + point(left, px(top) + scroll.offset().y);
            let row = Bounds::new(origin, size(bounds.size.width - left - right, height));
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                window.paint_quad(fill(row, color).corner_radii(radius));
            });
        };
        div().absolute().inset_0().child(canvas(|_, _, _| (), draw).size_full())
    }

    fn item(&self, item: Item, shape: RowShape, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let row = match item {
            Item::Top => None,
            Item::Thread(index) => {
                let row = self.thread_row(index, shape, window, cx);
                row.zip(self.data.threads.get(index)).map(|(row, thread)| self.with_menu(&thread.id, row, cx))
            }
            Item::Strangers => Some(self.stranger_row(shape, window, cx)),
            Item::Hit(index) => self.hit_row(index, shape, window, cx),
            Item::HitsHeading => {
                let text = div().pt(pt(12.0)).pl(pt(11.0)).role_text(TextRole::Label).text_color(pal.primary_hover);
                let count = format!("TIN NHẮN TÌM THẤY ({})", self.list.hits.len());
                Some(text.whitespace_nowrap().child(count).into_any_element())
            }
            Item::Status(text) => {
                let status = div().pl(pt(11.0)).role_text(TextRole::Caption).text_color(pal.text_muted);
                Some(status.whitespace_nowrap().child(text).into_any_element())
            }
            Item::Note(text) => {
                let note = div().w_full().pt(pt(NOTE_TOP)).flex().justify_center().role_text(TextRole::Label);
                Some(note.text_color(pal.text_muted).child(text).into_any_element())
            }
        };
        row.unwrap_or_else(|| div().into_any_element())
    }
}

/// The search operators in use, under the search box.
fn operator_chips(query: &str, cx: &App) -> Option<Div> {
    let parsed = parse_search_query(query);
    let mut chips: Vec<String> = Vec::new();
    chips.extend(parsed.from.map(|from| format!("from:{from}")));
    chips.extend(parsed.in_thread.map(|name| format!("in:{name}")));
    chips.extend(parsed.has.iter().map(|has| {
        let kind = match has {
            SearchHas::Link => "link",
            SearchHas::File => "file",
            SearchHas::Image => "image",
            SearchHas::Voice => "voice",
        };
        format!("has:{kind}")
    }));
    chips.extend(parsed.is_starred.then(|| "is:starred".to_owned()));
    chips.extend(parsed.is_pinned.then(|| "is:pinned".to_owned()));
    if chips.is_empty() {
        return None;
    }
    let pal = palette(cx);
    let chips = chips.into_iter().map(|chip| {
        div()
            .px(pt(6.0))
            .py(pt(2.0))
            .rounded(pt(6.0))
            .bg(soft_tint(&pal, pal.primary))
            .border(pt(0.8))
            .border_color(soft_stroke(&pal, pal.primary))
            .role_text(TextRole::Caption)
            .text_color(pal.primary_hover)
            .child(SharedString::from(chip))
    });
    Some(div().flex().flex_wrap().mt(pt(10.0)).gap_x(pt(4.0)).gap_y(pt(3.0)).children(chips))
}
