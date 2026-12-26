//! What the window of [`super::corner_popup`] shows: the card of a message with its answer box, or
//! one line that counts messages.

use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use gpui::accesskit::Role;
use gpui::{
    canvas, div, font, img, point, size, AnyElement, App, AppContext, Bounds, Context, Div, Entity, FocusHandle,
    Focusable, FontWeight, HitboxBehavior, InteractiveElement, IntoElement, ObjectFit, ParentElement, Pixels, Render,
    RenderImage, SharedString, StatefulInteractiveElement, Styled, StyledImage, StyledText, Subscription, Task,
    TextRun, Window, WindowTextSystem,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::Theme;

use super::corner_popup::CornerPopup;
use super::selected_text::{SelectsText, Texts};
use crate::app_core::app_icon::APP_ICON_PNG;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::shortcuts::{CopySelection, Quit};
use crate::gpui_ui::text::{color_emoji, icon, written, TextRoleExt};
use crate::gpui_ui::theme::{hovered_fill, palette, pt, pt_px, soft_tint, solid, white, Palette};
use crate::gpui_ui::{fonts, main_window, pictures};
use crate::text_norm::nfc;
use crate::ui_core::avatar;
use crate::ui_core::corner_popup::{
    avatar_letter, button_label, corner, reply_hint, toggle_label, CardAction, CardPlaces, AVATAR, BUTTON_W,
    CARD_RADIUS, CARD_W, CLOSE_HINT, CLOSE_SIDE, CLOSE_X, CLOSE_Y, COUNTDOWN_FROM_BOTTOM, COUNTDOWN_H, FOOTER_H,
    INNER_W, PAD_TOP, PAD_X, PREVIEW_ROWS, REPLY_NAME, SEND_HINT, SIMPLE_PAD, SIMPLE_RADIUS, SIMPLE_SIZE, STRIP_H,
    TEXT_TOP, TEXT_W, TEXT_X, TITLE_H, TOGGLE_H, WINDOW_TITLE,
};
use crate::ui_core::lucide;
use crate::ui_core::popup_state::{age_label, badge_label, collapsed_preview, IncomingPopupState};
use crate::ui_core::type_scale::{self, TextRole};

/// How often the window looks whether its time is over, and draws the time that is left.
const CLOCK: Duration = Duration::from_millis(40);
/// Side of the picture on the badge with the logo.
const LOGO_SIDE: f32 = 14.0;

static LOGO: LazyLock<Option<Arc<RenderImage>>> = LazyLock::new(|| {
    let picture = image::load_from_memory(APP_ICON_PNG).ok()?;
    Some(pictures::drawable(picture.to_rgba8()))
});

/// Text of the message and where the parts of the card go.
struct CardText {
    text: SharedString,
    runs: Vec<TextRun>,
    waiting: Option<(String, &'static str)>,
    places: CardPlaces,
}

/// Lay out the card. `unit`: pixels in a point.
fn lay_out(
    popup: &IncomingPopupState,
    interactive: bool,
    unit: Pixels,
    shaper: &WindowTextSystem,
    cx: &App,
) -> CardText {
    let pal = palette(cx);
    let expanded = popup.expanded && interactive;
    let (body, cut) = if expanded { (popup.text.clone(), false) } else { collapsed_preview(&popup.text) };
    let sender = if popup.sender.is_empty() { String::new() } else { format!("{}: ", nfc(&popup.sender)) };
    let run = |len: usize, weight, color| {
        let mut face = font(Theme::global(cx).font_family.clone());
        face.weight = weight;
        TextRun { len, font: face, color, background_color: None, underline: None, strikethrough: None }
    };
    let runs = vec![
        run(sender.len(), FontWeight::SEMIBOLD, pal.text_primary),
        run(body.len(), FontWeight::NORMAL, pal.text_secondary),
    ];
    let text = format!("{sender}{body}");
    let runs = color_emoji(&text, runs.into_iter().filter(|run| run.len > 0).collect());
    let text = SharedString::from(text);
    let letters = type_scale::size(TextRole::Label);
    let lines = shaper.shape_text(text.clone(), unit * letters, &runs, Some(unit * TEXT_W), None).unwrap_or_default();
    let rows: usize = lines.iter().map(|line| line.wrap_boundaries().len() + 1).sum();
    let expandable = interactive && !popup.private && (expanded || cut || rows > PREVIEW_ROWS);
    let drawn = if expanded { rows } else { rows.min(PREVIEW_ROWS) };
    let waiting = popup.waiting_line().filter(|_| interactive);
    let line = (unit * letters * fonts::line_ratio()).round() / unit;
    let height = drawn as f32 * line;
    CardText { text, runs, places: CardPlaces::new(height, expandable, waiting.is_some(), interactive), waiting }
}

/// Place and size of the window for what `view` shows now, in the corner of `screen`.
pub(super) fn popup_bounds(view: &CornerPopup, screen: Bounds<Pixels>, cx: &App) -> Option<Bounds<Pixels>> {
    let unit = Theme::global(cx).font_size * pt(1.0).0;
    let shaper = WindowTextSystem::new(cx.text_system().clone());
    let popup = view.popup()?;
    let wanted = if view.is_simple(cx) {
        SIMPLE_SIZE
    } else {
        (CARD_W, lay_out(popup, view.is_interactive(cx), unit, &shaper, cx).places.height)
    };
    Some(bounds_of(wanted, unit, screen))
}

fn bounds_of(wanted: (f32, f32), unit: Pixels, screen: Bounds<Pixels>) -> Bounds<Pixels> {
    let edges = [screen.left(), screen.top(), screen.right(), screen.bottom()].map(|edge| edge / unit);
    let (x, y) = corner(edges.into(), wanted);
    Bounds { origin: point(unit * x, unit * y), size: size(unit * wanted.0, unit * wanted.1) }
}

pub(super) struct CornerCard {
    popup: Entity<CornerPopup>,
    reply: Entity<InputState>,
    /// Which popup the box belongs to, and its conversation.
    reply_of: Option<(Instant, String)>,
    /// What the empty box says.
    hint: String,
    texts: Texts,
    /// Where the window was put last, and the scale it had then.
    placed: Option<(Bounds<Pixels>, f32)>,
    /// The popup was in use when the button went down, so that click only leaves the box.
    was_held: bool,
    focus: FocusHandle,
    _clock: Task<()>,
    _subscriptions: [Subscription; 2],
}

impl SelectsText for CornerCard {
    fn texts(&mut self) -> &mut Texts {
        &mut self.texts
    }
}

impl CornerCard {
    pub fn new(popup: Entity<CornerPopup>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let reply = cx.new(|cx| InputState::new(window, cx));
        let changed = cx.observe_in(&popup, window, |view, _, window, cx| {
            view.follow_reply(window, cx);
            cx.notify();
        });
        let typed = cx.subscribe_in(&reply, window, |view, reply, event, _, cx| {
            let text = reply.read(cx).value().to_string();
            view.note_activity(cx);
            let send = view.popup.update(cx, |popup, cx| {
                let shown = popup.popup_mut()?;
                match event {
                    InputEvent::Change => shown.reply_draft = text,
                    InputEvent::Focus | InputEvent::Blur => return None,
                    InputEvent::PressEnter { .. } => return shown.can_send().then_some(CardAction::Send),
                }
                cx.notify();
                None
            });
            if let Some(send) = send {
                view.ask(send, cx);
            }
        });
        let clock = cx.spawn_in(window, async move |card, cx| loop {
            cx.background_executor().timer(CLOCK).await;
            let looked = card.update_in(cx, |card, window, cx| {
                card.follow_focus(window, cx);
                let hovered = window.is_window_hovered();
                card.popup.update(cx, |popup, cx| popup.look(hovered, cx));
            });
            if looked.is_err() {
                break;
            }
        });
        let id = Window::window_handle(window).window_id();
        cx.on_release(move |card, cx| card.popup.update(cx, |popup, cx| popup.window_gone(id, cx))).detach();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut card = Self {
            popup,
            reply,
            reply_of: None,
            hint: String::new(),
            texts: Texts::default(),
            placed: None,
            was_held: false,
            focus,
            _clock: clock,
            _subscriptions: [changed, typed],
        };
        card.follow_reply(window, cx);
        card
    }

    fn note_activity(&self, cx: &mut Context<Self>) {
        self.popup.update(cx, |popup, cx| popup.note_activity(cx));
    }

    fn ask(&self, action: CardAction, cx: &mut App) {
        self.popup.update(cx, |_, cx| cx.emit(action));
    }

    fn asks(&self, action: CardAction) -> ClickHandler {
        let popup = self.popup.clone();
        std::rc::Rc::new(move |_, _, cx| popup.update(cx, |_, cx| cx.emit(action)))
    }

    /// Show the answer of the popup that is shown now. The box keeps the focus only while its
    /// conversation stays the same.
    fn follow_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popup) = self.popup.read(cx).popup() else { return };
        let of = (popup.arrived_at, popup.thread_id.clone());
        let (hint, draft) = (reply_hint(popup), popup.reply_draft.clone());
        if self.hint != hint {
            self.hint.clone_from(&hint);
            self.reply.update(cx, |reply, cx| reply.set_placeholder(hint, window, cx));
        }
        if self.reply_of.as_ref() == Some(&of) {
            return;
        }
        let same_chat = self.reply_of.as_ref().is_some_and(|(_, thread)| *thread == of.1);
        self.reply_of = Some(of);
        if self.reply.read(cx).value() != draft {
            self.reply.update(cx, |reply, cx| reply.set_value(draft, window, cx));
        }
        if !same_chat {
            self.focus.focus(window, cx);
        }
        self.follow_focus(window, cx);
    }

    /// The box counts as in use while it has the focus of this window, also when the user works in
    /// another one.
    fn follow_focus(&self, window: &Window, cx: &mut Context<Self>) {
        let focused = self.reply.focus_handle(cx).is_focused(window);
        self.popup.update(cx, |popup, cx| {
            if let Some(popup) = popup.popup_mut().filter(|popup| popup.reply_focused != focused) {
                popup.reply_focused = focused;
                cx.notify();
            }
        });
    }

    /// Keep the window in its corner and as large as what it shows.
    fn keep_place(&mut self, wanted: (f32, f32), window: &mut Window, cx: &mut Context<Self>) {
        let main = self.popup.read(cx).main();
        let Some(screen) = CornerPopup::screen(main, cx) else { return };
        let place = (bounds_of(wanted, pt_px(1.0, window), screen.free), window.scale_factor());
        if self.placed != Some(place) {
            self.placed = Some(place);
            main_window::place(place.0, screen.scale, window, cx);
        }
    }

    fn simple(&mut self, interactive: bool, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        self.keep_place(SIMPLE_SIZE, window, cx);
        let text = self.popup.read(cx).count_text(cx);
        let close = Press::new("popup-close", CLOSE_HINT).on_click(Some(self.asks(CardAction::Dismiss)));
        let close = close.render(window, cx).justify_center().size(pt(CLOSE_SIDE)).text_color(pal.text_muted);
        let row = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .gap(pt(12.0))
            .px(pt(SIMPLE_PAD.0))
            .child(icon(lucide::BELL, 14.0).mt(pt(2.0)).text_color(pal.primary_hover))
            .child(div().flex_1().min_w_0().truncate().role_text(TextRole::Body).child(text))
            .child(div().flex_none().mr(pt(-7.0)).occlude().child(close.child(icon(lucide::X, 11.0).mt(pt(2.0)))));
        frame(SIMPLE_RADIUS, pal.primary).children(self.surface(interactive, cx)).child(row)
    }

    /// The part of the card that opens the conversation.
    fn surface(&self, interactive: bool, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let open = self.asks(CardAction::Open);
        interactive.then(|| {
            div()
                .id("popup-open")
                .debug_selector(|| "popup-open".to_owned())
                .absolute()
                .inset_0()
                .cursor_pointer()
                .on_click(cx.listener(move |view, event, window, cx| {
                    if !view.was_held {
                        open(event, window, cx);
                    }
                }))
        })
    }

    fn card(&mut self, interactive: bool, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let shown = self.popup.read(cx);
        let (masked, remaining) = (shown.is_masked(cx), shown.remaining(cx));
        let Some(popup) = shown.popup().cloned() else { return div() };
        let layout = lay_out(&popup, interactive, pt_px(1.0, window), window.text_system(), cx);
        let places = layout.places;
        self.keep_place((CARD_W, places.height), window, cx);
        let held = popup.is_held();
        let close = Press::new("popup-close", CLOSE_HINT).tooltip(Some(CLOSE_HINT.into()));
        let close = close.on_click(Some(self.asks(CardAction::Dismiss))).render(window, cx);
        let close = close
            .justify_center()
            .size_full()
            .text_color(pal.text_muted)
            .child(icon(lucide::X, 12.5).ml(pt(2.0)).mt(pt(2.0)));
        let age = age_label(popup.arrived_at.elapsed().as_secs());
        let title = at(TEXT_X, PAD_TOP, CLOSE_X - 4.0 - TEXT_X, TITLE_H)
            .flex()
            .items_center()
            .gap(pt(8.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .role_text(TextRole::Body)
                    .strong()
                    .child(written(nfc(&popup.title).to_string())),
            )
            .child(div().flex_none().role_text(TextRole::Caption).text_color(pal.text_muted).child(age));
        let reading = popup.expanded && interactive;
        let toggle = places.toggle.map(|y| self.toggle(y, reading, pal, window, cx));
        let strip = layout.waiting.as_ref().zip(places.waiting);
        let strip = strip.map(|((line, button), y)| self.waiting(y, line, button, pal, window, cx));
        let footer = places.footer.map(|y| self.footer(y, &popup, pal, window, cx));
        let countdown = remaining.map(|share| {
            let bar = div().absolute().left(pt(PAD_X)).bottom(pt(COUNTDOWN_FROM_BOTTOM - COUNTDOWN_H));
            bar.w(pt(INNER_W * share)).h(pt(COUNTDOWN_H)).rounded(pt(1.0)).bg(pal.text_muted.opacity(0.55))
        });
        frame(CARD_RADIUS, pal.border)
            .children(self.surface(interactive && !held, cx))
            .child(face(&popup, masked, pal, window, cx))
            .child(title)
            .child(at(CLOSE_X, CLOSE_Y, CLOSE_SIDE, CLOSE_SIDE).occlude().child(close))
            .child(self.message(layout, reading, cx))
            .children(toggle)
            .children(strip)
            .children(footer)
            .children(countdown)
    }

    /// The text of the message: two rows, or all of it to scroll and select.
    fn message(&self, layout: CardText, reading: bool, cx: &mut Context<Self>) -> AnyElement {
        let place = at(TEXT_X, TEXT_TOP, TEXT_W, layout.places.text_h).role_text(TextRole::Label);
        if !reading {
            let text = StyledText::new(layout.text).with_runs(layout.runs);
            return place.child(div().w_full().line_clamp(PREVIEW_ROWS).text_ellipsis().child(text)).into_any_element();
        }
        let name = self.reply_of.as_ref().map(|(at, _)| format!("{at:?}")).unwrap_or_default();
        let (text, mark) = self.texts.named(name, cx).runs(&layout.text, layout.runs, true);
        let view = cx.weak_entity();
        let watch = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, texts, window, cx| {
                let _ = view.update(cx, |view, cx| view.watch_texts(&texts, window, cx));
            },
        );
        place
            .child(div().id("popup-text").size_full().overflow_y_scroll().child(div().child(text).child(mark)))
            .child(watch.absolute().inset_0())
            .into_any_element()
    }

    fn toggle(&self, y: f32, reading: bool, pal: &Palette, window: &mut Window, cx: &mut App) -> Div {
        let (label, chevron) = (toggle_label(reading), if reading { lucide::CHEVRON_UP } else { lucide::CHEVRON_DOWN });
        let toggle = Press::new("popup-toggle", label).expanded(reading);
        let toggle = toggle.on_click(Some(self.asks(CardAction::ToggleExpanded))).render(window, cx);
        let label = written(format!("{label} {chevron}"));
        let toggle = toggle.occlude().h_full().role_text(TextRole::Label).strong().text_color(pal.primary_text);
        at(TEXT_X, y, TEXT_W, TOGGLE_H).flex().child(toggle.child(label))
    }

    /// The line that tells what waits behind this popup.
    fn waiting(
        &self,
        y: f32,
        line: &str,
        button: &'static str,
        pal: &Palette,
        window: &mut Window,
        cx: &mut App,
    ) -> Div {
        let strip = Press::new("popup-waiting", format!("{line}. {button}")).radius(8.0);
        let strip = strip.on_click(Some(self.asks(CardAction::ShowWaiting))).render(window, cx);
        let strip = strip
            .size_full()
            .gap(pt(8.0))
            .px(pt(10.0))
            .bg(soft_tint(pal, pal.primary))
            .role_text(TextRole::Label)
            .text_color(pal.primary_text)
            .child(div().flex_1().min_w_0().truncate().child(written(nfc(line).to_string())))
            .child(div().flex_none().strong().child(button));
        at(PAD_X, y, INNER_W, STRIP_H).occlude().child(strip)
    }

    /// The answer box and the one button of the card.
    fn footer(
        &self,
        y: f32,
        popup: &IncomingPopupState,
        pal: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let sends = popup.has_draft();
        let label = button_label(popup);
        let action = if sends { CardAction::Send } else { CardAction::Open };
        let tint = soft_tint(pal, pal.primary);
        let (fill, ink) = if sends { (pal.primary, pal.primary_fg) } else { (tint, pal.primary_text) };
        let hover = if sends { hovered_fill(pal, fill) } else { fill };
        let button = Press::new("popup-button", label).radius(8.0).tooltip(sends.then(|| SEND_HINT.into()));
        let button = button
            .on_click(Some(self.asks(action)))
            .render(window, cx)
            .justify_center()
            .h_full()
            .bg(fill)
            .hover(|style| style.bg(hover))
            .role_text(TextRole::Label)
            .strong()
            .text_color(ink)
            .child(label);
        let row = at(PAD_X, y, INNER_W, FOOTER_H).flex().gap(pt(8.0));
        if !popup.can_reply() {
            return row.child(button.occlude().w_full());
        }
        let used = popup.reply_focused || sends;
        let letters = if popup.reply_draft.is_empty() { TextRole::Body } else { TextRole::Label };
        let input = Input::new(&self.reply).appearance(false).aria_label(REPLY_NAME);
        let input = Styled::h(input, pt(FOOTER_H - 8.0)).px(pt(0.0)).py(pt(0.0)).role_text(letters);
        let field = div()
            .debug_selector(|| REPLY_NAME.to_owned())
            .occlude()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .px(pt(9.0))
            .bg(pal.bg_input)
            .border(pt(1.0))
            .border_color(if used { pal.primary } else { pal.border })
            .rounded(pt(8.0))
            .child(input);
        row.child(field).child(button.occlude().w(pt(BUTTON_W)))
    }
}

/// The app does not end from here: only the main window can ask about unsaved work.
fn leave_to_main_window(_: &Quit, _: &mut Window, _: &mut App) {}

/// A part of the card at a fixed place.
fn at(x: f32, y: f32, width: f32, height: f32) -> Div {
    div().absolute().left(pt(x)).top(pt(y)).w(pt(width)).h(pt(height))
}

/// The edge of the window, over which the parts are placed from its corner.
fn frame(radius: f32, line: gpui::Hsla) -> Div {
    let edge = div().absolute().inset_0().rounded(pt(radius)).border(pt(1.0)).border_color(line);
    div().relative().size_full().child(edge)
}

/// Picture of the conversation with the number of unread messages and the logo of the app.
fn face(popup: &IncomingPopupState, masked: bool, pal: &Palette, window: &mut Window, cx: &mut App) -> Div {
    let hides = masked || popup.private;
    let disc = |fill| {
        let disc = div().flex().items_center().justify_center().size_full().rounded(pt(0.5 * AVATAR));
        disc.bg(fill).sized_text(avatar::label_size(0.5 * AVATAR))
    };
    let photo = avatar::photo_url(popup.avatar_url.as_deref()).filter(|_| !hides);
    let picture = match photo.and_then(|url| pictures::avatar(url, cx)) {
        _ if hides => disc(pal.bg_hover).text_color(pal.text_secondary).child(icon(lucide::LOCK, 16.0)),
        Some(photo) => {
            div().size_full().child(img(photo).size_full().rounded(pt(0.5 * AVATAR)).object_fit(ObjectFit::Cover))
        }
        None => {
            let fill = solid(avatar::color(&popup.title, popup.is_group));
            disc(fill).text_color(white()).child(avatar_letter(popup))
        }
    };
    let logo = LOGO.clone().map(|logo| {
        let logo = pictures::fit("corner-popup-logo".to_owned(), logo, LOGO_SIDE, window, cx);
        let badge = at(AVATAR - 14.0, AVATAR - 14.0, 18.0, 18.0).rounded(pt(6.0)).p(pt(2.0)).bg(pal.bg_elevated);
        badge.child(img(logo).size(pt(LOGO_SIDE)))
    });
    let count = badge_label(popup.unread_total).filter(|_| !hides).map(|count| {
        let pill = div()
            .flex()
            .items_center()
            .justify_center()
            .h(pt(15.0))
            .min_w(pt(16.0))
            .px(pt(4.0))
            .rounded(pt(7.5))
            .bg(pal.primary)
            .role_text(TextRole::Caption)
            .strong()
            .text_color(pal.primary_fg)
            .child(count);
        let ring = div().absolute().right(pt(-7.0)).top(pt(-6.0)).p(pt(2.0)).rounded(pt(9.5)).bg(pal.bg_elevated);
        ring.child(pill)
    });
    at(PAD_X, PAD_TOP, AVATAR, AVATAR).child(picture).children(logo).children(count)
}

impl Render for CornerCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        self.texts.clear_drawn();
        let view = cx.weak_entity();
        window.defer(cx, move |window, cx| {
            let _ = view.update(cx, |view, cx| view.settle_texts(window, cx));
        });
        let shown = self.popup.read(cx);
        let (interactive, simple) = (shown.is_interactive(cx), shown.is_simple(cx));
        let content = if shown.popup().is_none() {
            div()
        } else if simple {
            self.simple(interactive, &pal, window, cx)
        } else {
            self.card(interactive, &pal, window, cx)
        };
        div()
            .id("corner-popup")
            .role(Role::Alert)
            .aria_label(WINDOW_TITLE)
            .track_focus(&self.focus)
            .capture_any_mouse_down(cx.listener(|view, _, _, cx| {
                view.note_activity(cx);
                let popup = view.popup.read(cx);
                view.was_held = !popup.is_simple(cx) && popup.popup().is_some_and(IncomingPopupState::is_held);
            }))
            .capture_key_down(cx.listener(|view, _, _, cx| view.note_activity(cx)))
            .on_mouse_move(cx.listener(|view, _, _, cx| view.note_activity(cx)))
            .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    view.ask(CardAction::Dismiss, cx);
                }
            }))
            .on_action(cx.listener(|view, _: &CopySelection, window, cx| {
                if !view.texts.copy(window, cx) {
                    cx.propagate();
                }
            }))
            .on_action(leave_to_main_window)
            .size_full()
            .overflow_hidden()
            .bg(pal.bg_elevated)
            .text_color(pal.text_primary)
            .child(content)
    }
}
