//! Strips around the messages: the state of the connection, whether the other person is a friend,
//! and who is typing.

use std::time::Duration;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, Context, Div, Hsla, InteractiveElement, IntoElement, ParentElement, Stateful, StatefulInteractiveElement,
    Styled, Window,
};

use super::chat::{send, STRIP_GAP};
use super::workspace::{Workspace, WorkspaceEvent};
use crate::account_manager::account_epoch;
use crate::app_core::model::friendship::asking;
use crate::app_core::worker::{live_link_generation, WorkerCmd};
use crate::chat::FriendshipStatus;
use crate::chat_motion::{
    dot_lift, dot_offset, dots_width, typing_words, BADGE_DOTS, DOTS, DOT_FPS, TYPING_BADGE, TYPING_BADGE_OUT,
    TYPING_BADGE_RING,
};
use crate::connection_state::{board, BannerView, Tone, TEXT_RETRY};
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::button::Button;
use crate::gpui_ui::components::live::announce;
use crate::gpui_ui::components::notice::{Notice, Tone as NoticeTone};
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::text::{icon, written, TextRoleExt};
use crate::gpui_ui::theme::{bubble_shadow, palette, pt, soft_tint, white};
use crate::text_norm::truncate_chars;
use crate::ui_core::bubble::cluster_corners;
use crate::ui_core::chat_header::Peer;
use crate::ui_core::lucide;
use crate::ui_core::type_scale::{self, TextRole};
use crate::ui_core::workspace_layout::SHEET_RADIUS;

/// Narrower than this the buttons of the friend strip go below its text.
const ONE_LINE: f32 = 420.0;
/// Height of the notice about one download, and the most all of them take.
const DOWNLOAD_ROW: f32 = 44.0;
const DOWNLOADS_HEIGHT: f32 = 132.0;
/// The time left of vanishing messages is told in minutes.
const VANISH_TICK: Duration = Duration::from_secs(30);

/// Colors of a button in the friend strip.
#[derive(Clone, Copy)]
struct Ink {
    fill: Hsla,
    text: Hsla,
}

impl Workspace {
    /// Draw again at the time something in the chat changes by itself.
    pub(super) fn wake_chat(&mut self, link: &BannerView, cx: &mut Context<Self>) {
        let vanishes = self.data.selected().is_some_and(|thread| thread.vanish.is_some());
        let times = [link.repaint_after, vanishes.then_some(VANISH_TICK)];
        self.chat_wakes = times.into_iter().flatten().min().map(|wait| {
            cx.spawn(async move |view, cx| {
                cx.background_executor().timer(wait).await;
                let _ = view.update(cx, |_, cx| cx.notify());
            })
        });
    }

    /// Three hopping dots, which go from the first color to the second one while they rise. They are
    /// drawn again as long as one of them is in view.
    pub(super) fn typing_dots(
        &self,
        (dot, gap): (f32, f32),
        (low, high): (Hsla, Hsla),
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let motion = self.motion(cx);
        if motion.enabled() && !self.hopping.replace(true) {
            cx.spawn(async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs_f32(1.0 / DOT_FPS)).await;
                let _ = view.update(cx, |view, cx| {
                    view.hopping.set(false);
                    cx.notify();
                });
            })
            .detach();
        }
        let time = self.chat.time(cx.background_executor().now());
        let round = move |color| div().size(pt(dot)).rounded(pt(dot * 0.5)).bg(color);
        let dots = (0..3).map(|index| {
            let lift = dot_lift(index, time, motion);
            let place = div().absolute().left(pt(index as f32 * (dot + gap))).top(pt(dot_offset(lift, motion)));
            place.child(round(low).child(round(high.opacity(lift))))
        });
        div().relative().flex_none().w(pt(dots_width((dot, gap)))).h(pt(dot)).children(dots)
    }

    /// Badge with hopping dots at the bottom right of an avatar whose owner is typing.
    pub(super) fn typing_badge(&self, radius: f32, around: Hsla, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let ((width, height), (right, bottom)) = (TYPING_BADGE, TYPING_BADGE_OUT);
        let badge = div().flex().items_center().justify_center().size_full().rounded(pt(height * 0.5));
        let badge = badge.bg(pal.bubble_in_bg);
        div()
            .absolute()
            .left(pt(2.0 * radius + right - width - TYPING_BADGE_RING))
            .top(pt(2.0 * radius + bottom - height - TYPING_BADGE_RING))
            .w(pt(width + 2.0 * TYPING_BADGE_RING))
            .h(pt(height + 2.0 * TYPING_BADGE_RING))
            .p(pt(TYPING_BADGE_RING))
            .rounded(pt(height * 0.5 + TYPING_BADGE_RING))
            .bg(around)
            .child(badge.child(self.typing_dots(BADGE_DOTS, (pal.primary_text, pal.primary_text), cx)))
    }

    /// What there is to say about the connection.
    pub(super) fn link_state(&self) -> BannerView {
        board().view(&self.account.uin, account_epoch(), live_link_generation())
    }

    /// The files on their way to this machine.
    pub(super) fn download_strip(&self, cx: &Context<Self>) -> Option<impl IntoElement> {
        let coming = self.files.read(cx).progress(&self.stamp());
        let rows = coming.into_iter().map(|(id, text)| {
            let files = self.files.clone();
            let stop = Button::secondary(("download-stop", id), "Hủy")
                .on_click(move |_, _, cx| files.update(cx, |files, _| files.stop(id)));
            let notice = Notice::new(("download", id), NoticeTone::Info, text).action(stop);
            div().flex_none().h(pt(DOWNLOAD_ROW)).px(pt(12.0)).py(pt(4.0)).overflow_hidden().child(notice)
        });
        let rows: Vec<_> = rows.collect();
        let strip = div().id("downloads").flex().flex_col().flex_none().max_h(pt(DOWNLOADS_HEIGHT));
        (!rows.is_empty()).then(|| strip.overflow_y_scroll().children(rows))
    }

    pub(super) fn link_strip(
        &self,
        link: &BannerView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let banner = link.banner.as_ref()?;
        let pal = palette(cx);
        let danger = banner.tone == Tone::Danger;
        let (fill, edge, ink, glyph) = if danger {
            (soft_tint(&pal, pal.danger), pal.danger.opacity(90.0 / 255.0), pal.danger_text, lucide::BAN)
        } else {
            (pal.warning_bg, pal.warning_border, pal.warning_fg, lucide::INFO)
        };
        let retry = link.retry.clone().filter(|_| banner.retry).map(|ticket| {
            let again = Self::on_click(cx, move |_, _, _| send(WorkerCmd::ReconnectNow { ticket: ticket.clone() }));
            let button = Press::new("link-retry", TEXT_RETRY).radius(6.0).on_click(Some(again)).render(window, cx);
            button
                .flex_none()
                .justify_center()
                .h(pt(22.0))
                .px(pt(9.0))
                .bg(pal.bg_elevated)
                .hover(|style| style.bg(pal.bg_hover))
                .border(pt(1.0))
                .border_color(pal.border)
                .child(TEXT_RETRY)
        });
        let strip = div()
            .id("link-strip")
            .role(if danger { Role::Alert } else { Role::Status })
            .aria_label(banner.text)
            .relative()
            .children(danger.then(|| announce("link-told", banner.text, true)))
            .flex()
            .items_center()
            .gap(pt(8.0))
            .w_full()
            .h(pt(30.0))
            .px(pt(9.0))
            .bg(fill)
            .border(pt(1.0))
            .border_color(edge)
            .rounded(pt(if pal.is_deep { SHEET_RADIUS } else { 8.0 }))
            .role_text(TextRole::Label)
            .text_color(ink)
            .child(icon(glyph, 14.0))
            .child(div().flex_1().min_w_0().truncate().child(banner.text))
            .children(retry);
        Some(div().flex_none().w_full().px(pt(12.0)).py(pt(6.0)).mb(pt(STRIP_GAP)).child(strip))
    }

    /// Ask the server once whether the other person is a friend, or who is in the group.
    pub(super) fn ask_about_peer(&mut self) {
        let friendship = self.data.selected().and_then(|open| self.data.friend_status_map.get(&open.id)).copied();
        let Some(open) = self.data.selected().filter(|open| !self.stored_only && !open.id.is_empty()) else { return };
        let (peer, id) = (Peer::of(open, &self.account.uin, friendship), open.id.clone());
        let is_new = match peer {
            Peer::Person(_) => friendship.is_none() && self.data.checking_friend_status.insert(id.clone()),
            Peer::Group => {
                !self.data.group_members_map.contains_key(&id) && self.data.fetching_group_members.insert(id.clone())
            }
            _ => false,
        };
        if is_new {
            send(if peer == Peer::Group {
                WorkerCmd::FetchGroupMembers { group_id: id }
            } else {
                WorkerCmd::CheckFriendStatus { origin: self.stamp(), user_id: id }
            });
        }
    }

    /// Tells that the other person is not a friend yet, and what can be done about it.
    pub(super) fn friend_strip(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        use FriendshipStatus::{IncomingPending, OutgoingPending, Stranger};
        if self.stored_only {
            return None;
        }
        let open = self.data.selected()?;
        let friendship = self.data.friend_status_map.get(&open.id).copied();
        let Peer::Person(friendship) = Peer::of(open, &self.account.uin, friendship) else { return None };
        let pal = palette(cx);
        let name = |most| truncate_chars(&open.name, most).into_owned();
        let quiet = Ink { fill: pal.bg_input, text: pal.text_secondary };
        let (text, color, buttons) = match friendship {
            IncomingPending => {
                let yes = Ink { fill: pal.accent_online, text: white() };
                let accept = self.friend_button("Đồng ý kết bạn", Some(lucide::CHECK), 124.0, yes, window, cx);
                let reject = self.friend_button("Từ chối", None, 68.0, quiet, window, cx);
                let text = format!("{} đã gửi lời mời kết bạn cho bạn", name(26));
                (text, pal.primary_hover, vec![accept, reject])
            }
            OutgoingPending => {
                let text = format!("Đã gửi lời mời kết bạn tới {} · Đang chờ đồng ý", name(24));
                (text, pal.warning, vec![self.friend_button("Hủy lời mời", None, 86.0, quiet, window, cx)])
            }
            Stranger => {
                let main = Ink { fill: pal.primary, text: pal.primary_fg };
                let add = self.friend_button("Kết bạn", Some(lucide::USER_PLUS), 92.0, main, window, cx);
                (format!("Bạn và {} chưa là bạn bè trên Zalo", name(26)), pal.text_secondary, vec![add])
            }
            _ => return None,
        };
        let size = type_scale::size(TextRole::Label);
        let glyph = (friendship == IncomingPending).then(|| icon(lucide::USER_PLUS, size));
        let text = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(pt(size * 0.55))
            .children(glyph)
            .child(div().min_w_0().child(written(text)));
        let one_line = width - 28.0 >= ONE_LINE;
        let buttons =
            div().flex().flex_none().gap(pt(8.0)).when(one_line, |el| el.flex_row_reverse()).children(buttons);
        let strip = div()
            .flex()
            .flex_none()
            .w_full()
            .mt(pt(STRIP_GAP))
            .px(pt(13.0))
            .py(pt(6.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .role_text(TextRole::Label)
            .text_color(color)
            .map(|el| if one_line { el.items_center().gap(pt(8.0)) } else { el.flex_col().gap(pt(6.0)) });
        Some(strip.child(text).child(buttons))
    }

    fn friend_button(
        &self,
        text: &'static str,
        glyph: Option<&'static str>,
        least: f32,
        ink: Ink,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let pal = palette(cx);
        let size = type_scale::size(TextRole::Label);
        let button = Press::new(text, text).radius(6.0).on_click(Some(Self::friend_action(text, cx)));
        button
            .render(window, cx)
            .justify_center()
            .gap(pt(size * 0.28))
            .min_w(pt(least))
            .h(pt(26.0))
            .px(pt(9.0))
            .whitespace_nowrap()
            .bg(ink.fill)
            .border(pt(1.0))
            .border_color(pal.border)
            .hover(|style| style.border_color(pal.primary))
            .role_text(TextRole::Label)
            .text_color(ink.text)
            .children(glyph.map(|glyph| icon(glyph, size)))
            .child(text)
    }

    fn friend_action(text: &'static str, cx: &Context<Self>) -> ClickHandler {
        Self::on_click(cx, move |view, _, cx| {
            let origin = view.stamp();
            let Some((user_id, user_name)) = view.data.selected().map(|open| (open.id.clone(), open.name.clone()))
            else {
                return;
            };
            send(match text {
                "Đồng ý kết bạn" => WorkerCmd::AcceptFriend { origin, user_id, user_name },
                "Từ chối" => WorkerCmd::RejectFriend { origin, user_id, user_name },
                "Hủy lời mời" => WorkerCmd::UndoFriend { origin, user_id, user_name },
                _ => {
                    cx.emit(WorkspaceEvent::Told(asking(&user_name)));
                    WorkerCmd::AddFriend { origin, user_id, user_name }
                }
            });
        })
    }

    /// Name of who the typing bubble shows.
    pub fn typing(&self) -> Option<String> {
        let (peer, _) = self.chat.typing.shown()?;
        let open = self.data.selected()?;
        let name = if open.is_group {
            {
                let members = &self.chat.members;
                members.saved(&peer.uid).or(peer.name.as_deref()).or_else(|| members.name(&peer.uid))
            }
        } else {
            Some(open.name.as_str())
        };
        Some(name.filter(|name| !name.trim().is_empty()).unwrap_or("Có người").to_owned())
    }

    /// Words and three hopping dots in a bubble, next to the picture of whoever is typing.
    pub(super) fn typing_bubble(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        const AVATAR: f32 = 30.0;
        const PAD: f32 = 13.0;
        const HEIGHT: f32 = 36.0;
        let who = self.typing()?;
        let (peer, opacity) = self.chat.typing.shown()?;
        let open = self.data.selected()?;
        let picture = if open.is_group { self.chat.members.avatar(&peer.uid) } else { open.avatar.as_deref() };
        let pal = palette(cx);
        let dots = self.typing_dots(DOTS, (pal.bubble_in_meta, pal.primary_text), cx);
        let [top_left, top_right, bottom_right, bottom_left] =
            cluster_corners(false, false).map(|radius| pt(f32::from(radius)));
        let outlined = pal.bubble_in_border != pal.bubble_in_bg;
        let bubble = div()
            .relative()
            .flex()
            .min_w_0()
            .items_center()
            .gap(pt(9.0))
            .px(pt(PAD))
            .h(pt(HEIGHT))
            .rounded_tl(top_left)
            .rounded_tr(top_right)
            .rounded_br(bottom_right)
            .rounded_bl(bottom_left)
            .shadow(bubble_shadow(&pal, false, window))
            .bg(pal.bubble_in_bg)
            .role_text(TextRole::Body)
            .text_color(pal.text_secondary)
            .child(div().min_w_0().truncate().child(written(typing_words(&who, open.is_group))))
            .child(dots)
            .when(outlined, |el| {
                let edge = div().absolute().inset_0().border(pt(1.0)).border_color(pal.bubble_in_border);
                let edge = edge.rounded_tl(top_left).rounded_tr(top_right);
                el.child(edge.rounded_br(bottom_right).rounded_bl(bottom_left))
            });
        let line = div()
            .id("typing")
            .role(Role::Status)
            .aria_label(format!("{who} đang soạn tin"))
            .flex()
            .w_full()
            .opacity(opacity)
            .child(div().flex_none().mr(pt(8.0)).child(photo(&who, false, picture, AVATAR, cx)))
            .child(bubble);
        Some(line)
    }
}
