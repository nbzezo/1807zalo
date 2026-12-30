//! What a bubble holds besides its text: the quoted message, small cards, reactions and notes.

use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, img, point, AnyElement, App, ClipboardItem, Div, ElementId, FontWeight, Hsla, InteractiveElement,
    IntoElement, MouseButton, ObjectFit, ParentElement, PathBuilder, RenderImage, SharedString, Stateful,
    StatefulInteractiveElement, Styled, StyledImage, TextRun, Window,
};

use super::rich_text::{is_web, opens, GAP};
use super::selected_text::MessageTexts;
use crate::app_core::textures::thumb_cache_key;
use crate::call_card::{CallCardView, CallOutcome};
use crate::chat::{sidebar_sender_id, ChatMessage};
use crate::contact_card::CONTACT_LINK_SRC;
use crate::app_core::model::message_actions::ReactorFaces;
use crate::gpui_ui::components::avatar::face;
use crate::gpui_ui::components::context_menu::{context_menu, Close, ContextMenu, MenuRow};
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::menu::MenuItem;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::components::tooltip;
use crate::gpui_ui::pictures::{self, has_content, Shown};
use crate::gpui_ui::text::{icon, measure, measure_runs, text_width, Measured, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px, shade, transparent, white, Palette};
use crate::member_lookup::{preview_as_saved, MemberLookup};
use crate::text_norm::truncate_chars;
use crate::ui_core::lucide;
use crate::ui_core::message_text::{
    extract_clean_domain, quoted_sender, reaction_counts, resolve_quote_view, ContactCard, LinkCard, ResolvedQuoteView,
};
use crate::ui_core::type_scale::{self, TextRole};

const CALL_WIDTH: f32 = 256.0;
const CONTACT_WIDTH: f32 = 280.0;
pub(super) const STICKER: f32 = 116.0;

fn size_of(role: TextRole) -> f32 {
    type_scale::size(role)
}

/// The message a bubble answers.
pub(super) struct Quote {
    view: ResolvedQuoteView,
    sender: String,
    picture: Option<std::sync::Arc<RenderImage>>,
}

impl Quote {
    const PICTURE: f32 = 36.0;

    pub fn of(msg: &ChatMessage, quoted: Option<&ChatMessage>, members: &MemberLookup, cx: &mut App) -> Option<Self> {
        let mut view = resolve_quote_view(msg, quoted)?;
        if let Some(quoted) = quoted {
            view.text = preview_as_saved(&view.text, quoted, |id| members.saved(id)).into_owned();
        }
        let mut load = |key: String, url: &str| match pictures::picture(key, url, cx) {
            Shown::Ready(image) if has_content(&image) => Ok(image),
            Shown::Missing => Err(true),
            _ => Err(false),
        };
        let picture = match (&view.thumb_url, &view.sticker_key_url) {
            (Some(url), _) => match (load(thumb_cache_key(url), url), &view.thumb_fallback_url) {
                (Err(true), Some(other)) => load(thumb_cache_key(other), other).ok(),
                (found, _) => found.ok(),
            },
            (None, Some((key, url))) => load(key.clone(), url).ok(),
            (None, None) => None,
        };
        let id = quoted.filter(|quoted| !quoted.is_outgoing).and_then(sidebar_sender_id);
        let sender = id.and_then(|id| members.saved(&id)).unwrap_or_else(|| quoted_sender(msg));
        Some(Self { view, sender: sender.to_owned(), picture })
    }

    /// Room for the picture.
    fn beside(&self) -> f32 {
        if self.picture.is_some() || self.view.is_media_quote {
            42.0
        } else {
            0.0
        }
    }

    pub fn width(&self, widest: f32, window: &Window) -> f32 {
        let text = truncate_chars(&self.view.text, 80);
        let wrap = (widest - 28.0 - self.beside()).max(60.0);
        let text = measure(&text, size_of(TextRole::Label), wrap, window).longest;
        let sender = text_width(self.sender.clone(), size_of(TextRole::Caption), window);
        (text.max(sender) + 30.0 + self.beside()).min(widest)
    }

    pub fn draw(
        self,
        pal: &Palette,
        out: bool,
        jump: ClickHandler,
        texts: &MessageTexts,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        const HINT: &str = "Đi tới tin nhắn gốc đã tải";
        let fill = match (pal.is_dark, out) {
            (true, _) => shade(42),
            (false, true) => white().opacity(150.0 / 255.0),
            (false, false) => pal.bg_selected,
        };
        let view = &self.view;
        let frame = div().relative().flex_none().size(pt(Self::PICTURE));
        let picture = match self.picture {
            Some(picture) => Some(
                frame
                    .child(img(picture).size_full().rounded(pt(5.0)).object_fit(ObjectFit::Cover))
                    .when(view.is_video, |el| el.child(play_mark())),
            ),
            None if view.is_media_quote => {
                let glyph = if view.is_video {
                    lucide::FILM
                } else if view.sticker_key_url.is_some() || view.text.starts_with("[Nhãn dán]") {
                    lucide::SMILE
                } else {
                    lucide::IMAGE
                };
                let frame = frame.flex().items_center().justify_center().rounded(pt(5.0)).bg(pal.bg_hover);
                let frame = frame.border(pt(1.0)).border_color(pal.border).text_color(pal.text_secondary);
                Some(frame.child(icon(glyph, 16.0)))
            }
            None => None,
        };
        let meta = if out { pal.bubble_out_meta } else { pal.bubble_in_meta };
        let words = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(pt(2.0))
            .role_text(TextRole::Label)
            .child(div().text_color(pal.primary_hover).child(texts.passed(self.sender)))
            .child(div().text_color(meta).child(texts.passed(truncate_chars(&view.text, 84).into_owned())));
        Press::new("quote", HINT)
            .tooltip(Some(HINT.into()))
            .on_click(Some(jump))
            .radius(8.0)
            .render(window, cx)
            .w_full()
            .items_start()
            .gap(pt(8.0))
            .px(pt(8.0))
            .py(pt(3.0))
            .mb(pt(4.0))
            .bg(fill)
            .child(div().flex_none().w(pt(3.0)).h(pt(28.0)).rounded(pt(2.0)).bg(pal.primary_hover))
            .children(picture)
            .child(words)
            .into_any_element()
    }
}

/// Dark disc with a triangle, over a picture that stands for a video.
fn play_mark() -> impl IntoElement {
    let paint = |bounds: gpui::Bounds<gpui::Pixels>, (), window: &mut Window, _: &mut App| {
        let at = |x: f32, y: f32| bounds.center() + point(pt_px(x, window), pt_px(y, window));
        let mut path = PathBuilder::fill();
        path.move_to(at(-2.5, -4.0));
        path.line_to(at(-2.5, 4.0));
        path.line_to(at(4.0, 0.0));
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, white());
        }
    };
    let disc = div().size(pt(16.0)).rounded(pt(8.0)).bg(shade(145)).child(canvas(|_, _, _| (), paint).size_full());
    div().absolute().inset_0().flex().items_center().justify_center().child(disc)
}

/// Lets a click on a part of a card open `url`.
pub(super) fn link_part(id: impl Into<ElementId>, url: &str, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let name: SharedString = url.to_owned().into();
    let part = Press::new(id, name.clone()).tooltip(Some(name)).on_click(Some(opens(url)));
    part.radius(4.0).render(window, cx)
}

/// Menu row that copies `url`.
pub(super) fn copy_link_row(url: &str, close: &Close) -> MenuRow {
    let (close, url) = (close.clone(), url.to_owned());
    let copy = MenuItem::context("copy-link", "Sao chép liên kết").icon(lucide::COPY);
    let copy = copy.on_click(move |_, window, cx| {
        close(window, cx);
        cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
    });
    copy.into()
}

/// A right click on `target` offers to copy `url`.
pub(super) fn with_link_menu(id: impl Into<ElementId>, url: &str, target: impl IntoElement) -> ContextMenu {
    let url = url.to_owned();
    context_menu(id, 164.0, target, move |close, _, _| vec![copy_link_row(&url, close)])
}

/// Picture of a link, and whether it can be shown or may still come.
fn link_picture(msg: &ChatMessage, cx: &mut App) -> Shown {
    match msg.link_thumb.as_deref().filter(|url| is_web(url)) {
        Some(url) => pictures::picture(thumb_cache_key(url), url, cx),
        None => Shown::Missing,
    }
}

pub(super) fn link_width(card: &LinkCard, msg: &ChatMessage, widest: f32, window: &Window, cx: &mut App) -> f32 {
    if !matches!(link_picture(msg, cx), Shown::Missing) {
        return widest.min(260.0);
    }
    let wide = |text: &str, size| measure(&truncate_chars(text, 110), size, widest.min(340.0), window).longest;
    let title = msg.link_title.as_deref().filter(|title| !title.is_empty()).unwrap_or(&card.url);
    let detail = msg.link_desc.as_deref().unwrap_or_default();
    let site = extract_clean_domain(&card.url);
    let text = wide(title, 13.8).max(wide(&card.caption, 13.8)).max(wide(detail, 12.3)).max(wide(&site, 12.6)) + 8.0;
    let most = widest.min(360.0);
    text.max(160.0_f32.min(most)).min(most).ceil()
}

/// Picture, title, description and address of a link.
pub(super) fn link_card(
    card: &LinkCard,
    msg: &ChatMessage,
    width: f32,
    colors: (Hsla, Hsla, Hsla),
    words: &MessageTexts,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let (ink, meta, link) = colors;
    let across = width.min(260.0);
    let down = (across * 0.56).min(132.0).round();
    let picture = match link_picture(msg, cx) {
        Shown::Ready(picture) => {
            let picture = img(picture).size_full().rounded(pt(6.0)).object_fit(ObjectFit::Cover);
            Some(link_part("link-picture", &card.url, window, cx).child(picture))
        }
        Shown::Waiting => Some(div().id("link-picture").flex_none().rounded(pt(6.0)).bg(ink.opacity(0.06))),
        Shown::Missing => None,
    };
    let picture = picture.map(|el| el.w(pt(across)).h(pt(down)).mb(pt(GAP + 5.0)));
    let title = card.title.clone().map(|title| {
        let part = link_part("link-title", &card.url, window, cx).self_start().flex_shrink(1.0).max_w_full();
        part.role_text(TextRole::Body).text_color(ink).child(words.linked(title).min_w_0())
    });
    let after_title = if title.is_some() { GAP + 2.0 } else { 0.0 };
    let detail = card.detail.clone().map(|detail| {
        let part = link_part("link-detail", &card.url, window, cx).self_start().flex_shrink(1.0).max_w_full();
        part.mt(pt(after_title)).role_text(TextRole::Label).text_color(meta).child(words.linked(detail).min_w_0())
    });
    let apart = if title.is_some() || detail.is_some() { GAP + 3.0 } else { 0.0 };
    let size = size_of(TextRole::Label);
    let gap = size * 0.3;
    let address = link_part("link-address", &card.url, window, cx)
        .max_w_full()
        .items_start()
        .gap(pt(gap))
        .role_text(TextRole::Label)
        .text_color(link)
        .child(icon(lucide::EXTERNAL_LINK, size).mt(pt(2.0)))
        .child(words.address(card.address.clone(), &card.url, size + gap).min_w_0());
    let address = div().flex().mt(pt(apart)).child(with_link_menu("link-menu", &card.url, address));
    div().w_full().flex().flex_col().children(picture).children(title).children(detail).child(address)
}

pub(super) fn contact_width(widest: f32) -> f32 {
    widest.min(CONTACT_WIDTH)
}

pub(super) fn contact_card(
    card: &ContactCard,
    msg: &ChatMessage,
    pal: &Palette,
    texts: &MessageTexts,
    cx: &mut App,
) -> Div {
    const PICTURE: f32 = 44.0;
    let frame = div().flex_none().size(pt(PICTURE)).rounded(pt(PICTURE * 0.5));
    let picture = match link_picture(msg, cx) {
        Shown::Ready(image) if has_content(&image) => {
            frame.child(img(image).size_full().rounded(pt(PICTURE * 0.5)).object_fit(ObjectFit::Cover))
        }
        _ => {
            let user = icon(lucide::USER, size_of(TextRole::Title));
            frame.flex().items_center().justify_center().bg(pal.border).text_color(pal.text_muted).child(user)
        }
    };
    let words = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(pt(2.0))
        .role_text(TextRole::Body)
        .text_color(pal.text_primary)
        .child(texts.written(card.name.clone()).truncate())
        .children(card.line().map(|line| texts.written(line.to_owned())))
        .child(div().role_text(TextRole::Caption).text_color(pal.text_muted).child(texts.written(CONTACT_LINK_SRC)));
    let copy = card.phone().map(|phone| {
        let phone = phone.to_owned();
        let button = FormButton::plain("copy-phone", "Sao chép số").small().glyph(lucide::COPY);
        let button = button.on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(phone.clone())));
        div().flex().pt(pt(GAP + 4.0)).child(button)
    });
    div()
        .w_full()
        .flex()
        .flex_col()
        .px(pt(9.0))
        .py(pt(7.0))
        .rounded(pt(8.0))
        .bg(pal.bg_elevated)
        .border(pt(1.0))
        .border_color(pal.border)
        .child(div().flex().items_start().gap(pt(8.0)).child(picture).child(words))
        .children(copy)
}

pub(super) fn call_width(widest: f32) -> f32 {
    widest.min(CALL_WIDTH)
}

/// Outcome of a call with its time and a button to call again. The button moves below the text
/// when both do not fit in a row.
pub(super) fn call_card(
    card: &CallCardView,
    time: &str,
    width: f32,
    again: ClickHandler,
    texts: &MessageTexts,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    const ICON: f32 = 40.0;
    const BUTTON: f32 = 32.0;
    const SPACE: f32 = 12.0;
    const AGAIN: &str = "Gọi lại";
    let pal = palette(cx);
    let missed = card.outcome == CallOutcome::Missed;
    let accent = match card.outcome {
        CallOutcome::Missed => pal.danger_text,
        CallOutcome::Ended => pal.accent_online,
        CallOutcome::NotConnected => pal.text_secondary,
    };
    let glyph = if card.is_video { lucide::VIDEO } else { lucide::PHONE };
    let bold = |text: &str, size: f32| {
        let mut run: TextRun = window.text_style().to_run(text.len());
        run.font.weight = FontWeight::SEMIBOLD;
        let Measured { longest, .. } = measure_runs(text, &[run], size, f32::MAX, window);
        longest.ceil()
    };
    let subtitle = card.subtitle(time);
    let label = size_of(TextRole::Label);
    let text = bold(&card.title, size_of(TextRole::Body)).max(text_width(subtitle.clone(), label, window).ceil());
    let room = width - ICON - 2.0 * SPACE;
    let pill = bold(AGAIN, label) + 44.0;
    let below = text > room - BUTTON;
    let named = below || (missed && text <= room - pill);

    let badge = match (missed, card.is_incoming) {
        (true, _) => lucide::X,
        (false, true) => lucide::ARROW_DOWN_LEFT,
        (false, false) => lucide::ARROW_UP_RIGHT,
    };
    let disc = |size: f32, fill: Hsla| {
        div().flex().flex_none().items_center().justify_center().size(pt(size)).rounded(pt(size * 0.5)).bg(fill)
    };
    let mark = disc(14.0, accent).text_color(pal.bg_elevated).child(icon(badge, 10.0).top_0());
    let picture = disc(ICON, accent.opacity(if pal.is_dark { 0.20 } else { 0.11 }))
        .relative()
        .text_color(accent)
        .child(icon(glyph, 18.0).top_0())
        .child(disc(18.0, pal.bg_elevated).absolute().left(pt(25.0)).top(pt(25.0)).child(mark));
    let words = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(pt(1.0))
        .pt(pt(2.0))
        .child(
            div()
                .role_text(TextRole::Body)
                .strong()
                .text_color(if missed { pal.danger_text } else { pal.text_primary })
                .child(texts.written(card.title.clone())),
        )
        .child(div().role_text(TextRole::Label).text_color(pal.text_secondary).child(texts.written(subtitle)));

    let hint = if card.is_video { "Gọi video lại" } else { AGAIN };
    let (rest, over) = if pal.is_dark { (0.24, 0.34) } else { (0.12, 0.20) };
    let button = Press::new("call-again", hint)
        .tooltip(Some(hint.into()))
        .on_click(Some(again))
        .radius(16.0)
        .render(window, cx)
        .justify_center()
        .h(pt(BUTTON))
        .map(|el| if below { el.w_full() } else { el.w(pt(if named { pill } else { BUTTON })) })
        .hover(|style| style.bg(pal.primary.opacity(over)).border_color(transparent()).text_color(pal.primary_text));
    let button = if named {
        let text = div().role_text(TextRole::Label).strong().whitespace_nowrap().child(AGAIN);
        let button = button.gap(pt(6.0)).bg(pal.primary.opacity(rest)).text_color(pal.primary_text);
        button.child(icon(glyph, 14.0).top_0()).child(text)
    } else {
        let button = button.border(pt(1.0)).border_color(pal.border).text_color(pal.text_secondary);
        button.child(icon(glyph, 15.0).top_0())
    };

    let row = div().flex().items_start().gap(pt(SPACE)).min_h(pt(ICON)).child(picture).child(words);
    let card_view = div().w_full().flex().flex_col();
    let card_view = if below {
        card_view.child(row).child(button.mt(pt(8.0)))
    } else {
        card_view.child(row.child(div().flex().items_center().h(pt(ICON)).child(button)))
    };
    let reason = card.detail.clone();
    card_view.children(
        reason.map(|reason| {
            div().mt(pt(GAP + 6.0)).role_text(TextRole::Label).text_color(pal.text_secondary).child(reason)
        }),
    )
}

/// Star and reactions of a message.
pub(super) struct Reactions {
    starred: bool,
    items: Vec<(String, u64)>,
    total: u64,
    /// Emoji just given, with how much bigger they are now.
    popping: Vec<(String, f32)>,
    faces: ReactorFaces,
}

impl Reactions {
    const HEIGHT: f32 = 24.0;
    const STAR: f32 = 24.0;
    const EMOJI: f32 = 16.0;
    const SPACE: f32 = 2.0;
    const PAD: f32 = 7.0;
    const FACE: f32 = 18.0;
    /// How far a face covers the one before it.
    const COVER: f32 = 5.0;
    /// Pictures of people shown at most.
    pub const FACES: usize = 3;

    pub fn of(msg: &ChatMessage, popping: Vec<(String, f32)>, faces: ReactorFaces) -> Option<Self> {
        let (items, total) = reaction_counts(msg);
        (total > 0 || msg.is_starred).then_some(Self { starred: msg.is_starred, items, total, popping, faces })
    }

    /// How many reacted besides the people shown, or how many did when nobody is.
    fn count(&self) -> Option<String> {
        match (self.faces.people.is_empty(), self.faces.others) {
            (true, _) => Some(self.total.to_string()),
            (false, 0) => None,
            (false, others) => Some(format!("+{others}")),
        }
    }

    pub fn width(&self, window: &Window) -> f32 {
        let star = if self.starred { Self::STAR } else { 0.0 };
        if self.total == 0 {
            return star;
        }
        let between = if self.starred { 2.0 * Self::SPACE } else { 0.0 };
        let count = |count| text_width(count, size_of(TextRole::Label), window).ceil() + 2.0 * Self::SPACE;
        let count = self.count().map_or(0.0, count);
        let shown = self.items.len().min(3) as f32;
        let faces = self.faces.people.len() as f32 * (Self::FACE + 2.0 - Self::COVER);
        let faces = if faces > 0.0 { faces + Self::COVER + Self::SPACE } else { 0.0 };
        star + between + 2.0 * Self::PAD + shown * (Self::EMOJI + Self::SPACE) + faces + count
    }

    pub fn draw(self, pal: &Palette, who: ClickHandler, window: &mut Window, cx: &mut App) -> Div {
        let pill = || {
            let pill = div().flex().flex_none().items_center().h(pt(Self::HEIGHT)).rounded(pt(Self::HEIGHT * 0.5));
            pill.bg(pal.text_primary.opacity(0.14))
        };
        let star = self.starred.then(|| {
            pill()
                .justify_center()
                .w(pt(Self::STAR))
                .text_color(pal.reaction_star)
                .child(icon(lucide::STAR, 11.0))
                .id("star")
                .tooltip(|_, cx| tooltip::card(|_| "Tin nhắn đã đánh dấu".into_any_element(), cx))
        });
        let emoji = |text: &str, side: f32, cx: &mut App| {
            let frame = div().flex().flex_none().items_center().justify_center().size(pt(side));
            match pictures::reaction(text, cx) {
                Some(picture) => frame.child(img(picture).size_full()),
                None => frame.sized_text(side * 0.8).child(text.to_owned()),
            }
        };
        let counts = (self.total > 0).then(|| {
            let popping = &self.popping;
            let size = |text: &str| popping.iter().find(|(popped, _)| popped == text).map_or(1.0, |(_, size)| *size);
            let shown = self.items.iter().take(3).map(|(text, _)| {
                let size = size(text);
                let around = pt(0.5 * Self::EMOJI * (1.0 - size));
                let place = div().relative().flex_none().size(pt(Self::EMOJI));
                place.child(emoji(text, Self::EMOJI * size, cx).absolute().left(around).top(around))
            });
            let shown: Vec<_> = shown.collect();
            let items = self.items.clone();
            let ask = who.clone();
            let button = Press::new("reactions", format!("{} lượt thả cảm xúc", self.total))
                .radius(Self::HEIGHT * 0.5)
                .on_click(Some(who))
                .render(window, cx)
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .on_aux_click(move |event, window, cx| ask(event, window, cx))
                .tooltip(move |_, cx| {
                    let items = items.clone();
                    let list = move |cx: &mut App| {
                        let list = items.iter().map(|(text, count)| {
                            let count = div().role_text(TextRole::Label).child(count.to_string());
                            div().flex().items_center().gap(pt(3.0)).child(emoji(text, 18.0, cx)).child(count)
                        });
                        div().flex().gap(pt(10.0)).children(list.collect::<Vec<_>>()).into_any_element()
                    };
                    tooltip::card(list, cx)
                });
            let faces = self.faces.people.iter().enumerate().map(|(at, (name, url))| {
                let face = face(name, url.as_deref(), Self::FACE, pal.bg_elevated, cx);
                if at == 0 { face.ml(pt(Self::SPACE)) } else { face.ml(pt(-Self::COVER)) }
            });
            let faces: Vec<_> = faces.collect();
            let faces = (!faces.is_empty()).then(|| div().flex().flex_none().items_center().children(faces));
            let total = self.count().map(|count| div().px(pt(Self::SPACE)).child(count));
            let inside = pill().gap(pt(Self::SPACE)).px(pt(Self::PAD - 1.0)).role_text(TextRole::Label);
            let inside = inside.text_color(pal.text_primary).whitespace_nowrap();
            button.child(inside.children(shown).children(faces).children(total))
        });
        div().flex().gap(pt(2.0 * Self::SPACE)).children(star).children(counts)
    }
}

/// The translation under a message.
pub(super) fn translation(msg: &ChatMessage, pal: &Palette, texts: &MessageTexts) -> Option<Div> {
    let text = msg.translation.as_deref().filter(|text| !text.trim().is_empty())?;
    let size = size_of(TextRole::Label);
    let words = div()
        .flex()
        .items_start()
        .gap(pt(size * 0.3))
        .role_text(TextRole::Label)
        .italic()
        .text_color(pal.text_muted)
        .child(icon(lucide::GLOBE, size).mt(pt(2.0)))
        .child(texts.written(text.to_owned()).min_w_0());
    let line = div().w_full().h(pt(1.0)).bg(pal.border);
    Some(div().w_full().flex().flex_col().pt(pt(GAP + 7.0)).gap(pt(GAP + 3.0)).child(line).child(words))
}

/// What can be done with a message that was not sent.
pub(super) fn unsent_actions(
    pal: &Palette,
    (again, discard): (ClickHandler, ClickHandler),
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let mut link = |id: &'static str, text: &'static str, hint: &'static str, act| {
        let press = Press::new(id, text).tooltip(Some(hint.into())).on_click(Some(act));
        press.render(window, cx).role_text(TextRole::Label).text_color(pal.text_primary).underline().child(text)
    };
    let again = link("send-again", "Gửi lại", "Gửi lại tin nhắn này", again);
    let drop = link("drop-unsent", "Xoá", "Bỏ tin nhắn chưa gửi được", discard);
    div().flex().gap(pt(8.0)).pt(pt(GAP)).child(again).child(drop)
}
