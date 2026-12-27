//! Header of the open conversation: who it is with, and its buttons.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, App, Context, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    Stateful, Styled, Window,
};
use gpui_component::Selectable;

use super::workspace::Workspace;
use crate::app_core::model::calls::dialing_label;
use crate::chat_motion::{DOTS, DOTS_AFTER_WORDS};
use crate::gpui_ui::components::avatar::{dot_at, photo};
use crate::gpui_ui::components::menu::MenuItem;
use crate::gpui_ui::components::popup::popover;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::components::segmented::Segmented;
use crate::gpui_ui::text::{icon, spoken, text_width, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, soft_stroke, soft_tint, through};
use crate::text_norm::nfc;
use crate::ui_core::chat_header::{
    header_actions_fit, header_title_fit, HeaderAction, Members, Peer, HEADER_TITLE_MIN_W,
};
use crate::ui_core::control_metrics::{SEGMENT_PAD_X, SEGMENT_TRACK_PAD};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::{self, TextRole};

const AVATAR: f32 = 40.0;
/// Room between the parts of the header.
const GAP: f32 = 8.0;
const TAG_PAD: f32 = 6.0;

/// Square button of the header.
struct Tool {
    id: &'static str,
    hint: &'static str,
    glyph: &'static str,
    glyph_size: f32,
    side: f32,
    /// What it stands for is on.
    on: bool,
    on_click: ClickHandler,
}

impl Tool {
    fn render(self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let pal = palette(cx);
        let button = Press::new(self.id, self.hint)
            .radius(8.0)
            .tooltip(Some(self.hint.into()))
            .on_click(Some(self.on_click))
            .render(window, cx)
            .size(pt(self.side))
            .justify_center()
            .child(icon(self.glyph, self.glyph_size));
        if self.on {
            button.bg(pal.primary.opacity(0.18)).text_color(pal.primary_hover)
        } else {
            button.text_color(pal.text_secondary).hover(|style| style.bg(pal.bg_hover).text_color(pal.text_primary))
        }
    }
}

/// "…" button with the buttons that have no room.
#[derive(IntoElement)]
struct More {
    side: f32,
    open: bool,
}

impl Selectable for More {
    fn selected(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for More {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        const GROUP: &str = "chat-more";
        let pal = palette(cx);
        let middle = self.side * 0.5;
        let dots = [-5.0, 0.0, 5.0].map(|x| {
            dot_at(middle + x, middle, 1.7, pal.text_secondary).group_hover(GROUP, |dot| dot.bg(pal.text_primary))
        });
        Press::new(GROUP, "Thêm")
            .radius(8.0)
            .tooltip(Some("Thêm".into()))
            .render(window, cx)
            .group(GROUP)
            .size(pt(self.side))
            .hover(|style| style.bg(pal.bg_hover))
            .children(dots)
    }
}

impl Workspace {
    pub(super) fn chat_header(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(thread) = self.data.selected() else { return div() };
        let (narrow, compact) = (width < 460.0, width < 560.0);
        let pal = palette(cx);
        let friendship = self.data.friend_status_map.get(&thread.id).copied();
        let peer = Peer::of(thread, &self.account.uin, friendship);
        let calls = !matches!(peer, Peer::Cloud | Peer::System | Peer::Own);
        let own_cloud = self.cloud_is_open();
        let online = self.data.user_online_map.get(&thread.id);

        let (side, gap) = if narrow { (30.0, 2.0) } else { (34.0, 4.0) };
        let pad = if narrow { 10.0 } else { 18.0 };
        let wide_video = thread.is_group && !narrow;
        let mut actions = vec![(HeaderAction::Drawer, side)];
        if calls {
            actions.push((HeaderAction::Video, if wide_video { 96.0 } else { side }));
            actions.push((HeaderAction::Audio, side));
        }
        actions.extend([(HeaderAction::Vanish, side), (HeaderAction::Search, side)]);
        let views = own_cloud.then(|| {
            if compact {
                ["Tin nhắn".to_owned(), "Kho".to_owned()]
            } else {
                [format!("{} Tin nhắn", lucide::MESSAGE_SQUARE), format!("{} Kho", lucide::FOLDER)]
            }
        });
        let label = type_scale::size(TextRole::Label);
        let views_width = views.as_ref().map_or(0.0, |views| {
            let texts: f32 = views.iter().map(|view| text_width(spoken(view).to_owned(), label, window)).sum();
            let icons = if compact { 0.0 } else { 2.0 * 1.3 * label };
            texts + icons + 2.0 * (2.0 * SEGMENT_PAD_X + SEGMENT_TRACK_PAD) + SEGMENT_TRACK_PAD + gap + 6.0
        });
        let (shown, second) = self.shown_names(thread, cx);
        let name = nfc(&shown).into_owned();
        let title_width = text_width(name.clone(), type_scale::size(TextRole::Title), window);
        let room = width - 2.0 * pad - AVATAR - GAP - 6.0;
        let fixed = 10.0 + views_width + if narrow { 0.0 } else { 8.0 + gap };
        let fit = header_actions_fit(room, title_width.min(HEADER_TITLE_MIN_W), &actions, gap, fixed, side);
        let (tag, tone) = peer.tag();
        let tag_width = text_width(tag.clone(), type_scale::size(TextRole::Caption), window) + 2.0 * TAG_PAD;
        let info_width = (room - fit.actions_w).max(24.0);
        let title = header_title_fit(info_width, title_width, if compact { f32::INFINITY } else { tag_width }, GAP);

        let picture = div()
            .relative()
            .flex_none()
            .size(pt(AVATAR))
            .child(photo(&shown, thread.is_group, thread.avatar.as_deref(), AVATAR, cx))
            .when(!thread.is_group && online.is_some_and(|(online, _)| *online), |el| {
                let at = AVATAR - 4.0;
                let around = if pal.is_deep { pal.bg_chat_canvas } else { pal.bg_sidebar };
                el.child(dot_at(at, at, 6.2, around)).child(dot_at(at, at, 4.2, pal.accent_online))
            });
        let (tag_fill, tag_line) = tone
            .tint(&pal)
            .map_or((pal.bg_elevated, pal.border), |color| (soft_tint(&pal, color), soft_stroke(&pal, color)));
        let tag = title.show_tag.then(|| {
            div()
                .flex_none()
                .px(pt(TAG_PAD - 1.0))
                .py(pt(1.0))
                .rounded(pt(6.0))
                .border(pt(1.0))
                .border_color(tag_line)
                .bg(tag_fill)
                .role_text(TextRole::Caption)
                .text_color(tone.ink(&pal))
                .whitespace_nowrap()
                .child(written(tag))
        });
        let members = self.data.group_members_map.get(&thread.id).map(Vec::len);
        let members = members.or(thread.presentation.member_count.map(|count| count as usize)).unwrap_or(0);
        let members = Members::new(members, self.data.fetching_group_members.contains(&thread.id));
        let peer = if thread.is_group { Peer::Group } else { peer };
        let (status, status_tone) = peer.status(members, online, title.show_tag);
        let types = self.settings.read(cx).show_typing_indicator;
        let types = types
            .then(|| self.data.typing.label(&thread.id, thread.is_group, cx.background_executor().now()))
            .flatten();
        let ink = if types.is_some() { pal.primary_text } else { status_tone.ink(&pal) };
        let dots = types.is_some().then(|| self.typing_dots(DOTS, (ink, ink), cx));
        let status = types.unwrap_or(status);
        let status = match second {
            Some(second) if status.is_empty() => second,
            Some(second) => format!("{status} · {second}"),
            None => status,
        };
        let status = if thread.is_group {
            Press::new("chat-status", "Xem thông tin và thành viên nhóm")
                .tooltip(Some("Xem thông tin và thành viên nhóm".into()))
                .on_click(Some(Self::on_click(cx, |view, _, cx| view.show_info(true, cx))))
                .render(window, cx)
                .max_w_full()
        } else {
            div().id("chat-status")
        }
        .role_text(TextRole::Label)
        .text_color(ink)
        .flex()
        .items_center()
        .max_w_full()
        .gap(pt(DOTS_AFTER_WORDS))
        .child(div().min_w_0().truncate().child(written(status)))
        .children(dots);
        let info = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .items_start()
            .h_full()
            .pt(pt(3.5))
            .gap(pt(3.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .max_w_full()
                    .gap(pt(GAP))
                    .child(
                        div()
                            .min_w_0()
                            .max_w(pt(title.title_max_w))
                            .truncate()
                            .role_text(TextRole::Title)
                            .text_color(pal.text_primary)
                            .child(written(name)),
                    )
                    .children(tag),
            )
            .child(status);

        let vanish = thread.vanish.as_ref().is_some_and(|vanish| vanish.enabled());
        let group = thread.is_group;
        let shows = |action| fit.visible.contains(&action);
        let tool = |id, hint, glyph, glyph_size, on, on_click| Tool { id, hint, glyph, glyph_size, side, on, on_click };
        let calls_with = |id, hint, glyph, is_video, cx: &Context<Self>| {
            let click = Self::calls(is_video, dialing_label, cx);
            tool(id, hint, glyph, 17.5, false, click)
        };
        let mut buttons = div().flex().flex_none().items_center().gap(pt(gap));
        if let Some(views) = views {
            let [messages, library] = views;
            let view = cx.entity();
            let shown = self.shows_library(cx);
            let switch =
                Segmented::new("cloud-view", shown, [(false, messages), (true, library)], move |shown, _, cx| {
                    view.update(cx, |view, cx| view.show_library(shown, cx));
                });
            buttons = buttons.child(div().mr(pt(6.0)).child(switch));
        }
        if !fit.overflowed.is_empty() {
            let more = Self::more_button(fit.overflowed.clone(), side, group, vanish, cx);
            let picker = (!shows(HeaderAction::Vanish)).then(|| self.vanish_picker(thread, side, window, cx)).flatten();
            buttons = buttons.child(div().relative().child(more).children(picker));
        }
        if shows(HeaderAction::Search) {
            let hint = "Tìm kiếm tin nhắn trong hội thoại này (Ctrl+F)";
            let toggle = Self::on_click(cx, |view, window, cx| view.toggle_chat_search(window, cx));
            let button = tool("chat-search", hint, lucide::SEARCH, 16.5, self.chat_search.is_open(), toggle);
            buttons = buttons.child(button.render(window, cx));
        }
        if shows(HeaderAction::Vanish) {
            let hint = if vanish {
                "Tin nhắn tự xoá đang BẬT — bấm để tắt/đổi thời gian"
            } else {
                "Bật tin nhắn tự xoá (chỉ ẩn phía bạn)"
            };
            let picks = vanish || self.picks_vanish();
            let toggle = Self::on_click(cx, |view, _, cx| view.toggle_vanish(cx));
            let button = tool("chat-vanish", hint, lucide::TIMER, 16.5, picks, toggle).render(window, cx);
            let button = button.when(vanish, |el| el.child(dot_at(side - 7.0, 7.0, 2.8, pal.primary)));
            let picker = self.vanish_picker(thread, side, window, cx);
            buttons = buttons.child(div().relative().child(button).children(picker));
        }
        if calls {
            let hint = if group { "Gọi thoại nhóm" } else { "Gọi thoại" };
            buttons = buttons.child(calls_with("chat-call", hint, lucide::PHONE, false, cx).render(window, cx));
        }
        if shows(HeaderAction::Video) {
            let hint = if group { "Video Call nhóm" } else { "Gọi Video" };
            let video = if group {
                Press::new("chat-video", hint)
                    .radius(8.0)
                    .tooltip(Some(hint.into()))
                    .on_click(Some(Self::calls(true, dialing_label, cx)))
                    .render(window, cx)
                    .map(|el| {
                        if wide_video {
                            let text = div().absolute().left(pt(30.0)).whitespace_nowrap().child("Video Call");
                            let glyph = div().absolute().left(pt(18.0 - 0.5 * 15.5 - 1.0));
                            el.w(pt(96.0))
                                .h(pt(32.0))
                                .border(pt(1.0))
                                .border_color(soft_stroke(&pal, pal.primary))
                                .role_text(TextRole::Label)
                                .child(glyph.child(icon(lucide::VIDEO, 15.5)))
                                .child(text)
                        } else {
                            el.size(pt(side)).justify_center().child(icon(lucide::VIDEO, 17.5))
                        }
                    })
                    .bg(soft_tint(&pal, pal.primary))
                    .text_color(pal.primary_hover)
                    .hover(|style| style.bg(pal.primary.opacity(0.22)))
            } else {
                calls_with("chat-video", hint, lucide::VIDEO, true, cx).render(window, cx)
            };
            buttons = buttons.child(video);
        }
        if !narrow {
            let line = div().w(pt(1.0)).h(pt(20.0)).bg(pal.border);
            buttons = buttons.child(div().flex().flex_none().w(pt(8.0)).justify_center().child(line));
        }
        let shown = self.shows_info();
        let toggle = Self::on_click(cx, move |view, _, cx| view.show_info(!shown, cx));
        let drawer = tool("chat-info", "Thông tin hội thoại", lucide::INFO, 17.0 * 1.15, shown, toggle);
        buttons = buttons.child(drawer.render(window, cx));

        div()
            .flex()
            .flex_none()
            .items_center()
            .h(pt(62.0))
            .px(pt(pad))
            .relative()
            .bg(through(&pal, pal.bg_sidebar))
            .border(pt(1.0))
            .border_color(through(&pal, pal.border))
            .when(pal.is_deep, |el| {
                el.child(div().absolute().bottom_0().left_0().right_0().h(pt(1.0)).bg(pal.border))
            })
            .child(picture)
            .child(div().flex_1().min_w_0().h(pt(40.0)).ml(pt(GAP + 6.0)).child(info))
            .child(buttons)
    }

    fn more_button(
        actions: Vec<HeaderAction>,
        side: f32,
        group: bool,
        vanish: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let view = cx.entity();
        popover("chat-more-menu", More { side, open: false }, 220.0, move |close, _, _| {
            let rows = actions.iter().filter_map(|action| {
                let (id, glyph, text) = match action {
                    HeaderAction::Search => ("more-search", lucide::SEARCH, "Tìm trong hội thoại"),
                    HeaderAction::Vanish if vanish => ("more-vanish", lucide::TIMER, "Tin nhắn tự xoá: Đang bật"),
                    HeaderAction::Vanish => ("more-vanish", lucide::TIMER, "Tin nhắn tự xoá"),
                    HeaderAction::Video if group => ("more-video", lucide::VIDEO, "Video Call nhóm"),
                    HeaderAction::Video => ("more-video", lucide::VIDEO, "Gọi video"),
                    HeaderAction::Audio | HeaderAction::Drawer => return None,
                };
                let (view, close, action) = (view.clone(), close.clone(), *action);
                let row = MenuItem::new(ElementId::from(SharedString::from(id)), text).icon(glyph);
                let row = row.on_click(move |_, window, cx| {
                    close(window, cx);
                    view.update(cx, |view, cx| match action {
                        HeaderAction::Search => view.toggle_chat_search(window, cx),
                        HeaderAction::Vanish => view.toggle_vanish(cx),
                        _ => view.call_open_chat(true, dialing_label, cx),
                    });
                });
                Some(row.into_any_element())
            });
            rows.collect()
        })
    }
}
