//! Card of an official account or mini app: banner, words, items and buttons.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, img, AnyElement, App, Div, Hsla, InteractiveElement, IntoElement, ObjectFit, ParentElement, RenderImage,
    SharedString, Stateful, Styled, StyledImage, Window,
};

use super::message_cards::{copy_link_row, link_part, with_link_menu};
use super::message_media::{Ink, MediaAsk};
use super::rich_text::{opens, GAP};
use super::selected_text::MessageTexts;
use crate::app_core::model::print_work::PrintAsk;
use crate::app_core::textures::thumb_cache_key;
use crate::chat::{ChatMessage, OaCardButton, OaCardItem, OaRichCard};
use crate::gpui_ui::components::context_menu::context_menu;
use crate::gpui_ui::components::menu::MenuItem;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::pictures::{self, has_content, pixels, Shown};
use crate::gpui_ui::text::{icon, text_width, TextRoleExt};
use crate::gpui_ui::theme::{pt, Palette};
use crate::text_norm::truncate_chars;
use crate::ui_core::lucide;
use crate::ui_core::message_text::extract_clean_domain;
use crate::ui_core::oa_card::{
    compute_oa_banner_size, compute_oa_card_width, is_openable_oa_url, normalize_oa_card_copy,
    oa_button_without_address, oa_card_badge_label, oa_card_has_banner, resolve_oa_button_url, resolve_oa_card_header,
    resolve_oa_card_primary_url, OaWords, BODY_SIZE, DETAIL_SIZE,
};
use crate::ui_core::photo_viewer::GalleryPhoto;
use crate::ui_core::type_scale::{self, TextRole};

const BANNER: &str = "oa-banner";
const BANNER_RADIUS: f32 = 8.0;
const THUMB: f32 = 50.0;
const THUMB_RADIUS: f32 = 6.0;

pub(super) fn oa_width(card: &OaRichCard, widest: f32) -> f32 {
    compute_oa_card_width(widest, oa_card_has_banner(card), !card.items.is_empty())
}

/// What can be drawn of a picture now.
enum Look {
    Ready(std::sync::Arc<RenderImage>),
    Loading,
    /// It did not load and is asked for again soon.
    Retrying,
    Failed,
}

impl Look {
    fn of(key: &str, url: &str, cx: &mut App) -> Self {
        match pictures::picture(key.to_owned(), url, cx) {
            Shown::Ready(image) if has_content(&image) => Self::Ready(image),
            Shown::Waiting => Self::Loading,
            Shown::Missing if !pictures::gave_up(key, cx) => Self::Retrying,
            Shown::Ready(_) | Shown::Missing => Self::Failed,
        }
    }
}

fn asks_again(key: &str) -> ClickHandler {
    let key = key.to_owned();
    std::rc::Rc::new(move |_, _, cx| pictures::ask_again(&key, cx))
}

/// Colors of the card and the address it opens.
struct Card<'a> {
    pal: &'a Palette,
    ink: Hsla,
    meta: Hsla,
    words: &'a MessageTexts,
    url: Option<&'a str>,
    width: f32,
}

impl Card<'_> {
    fn write(&self, url: Option<&str>, text: String) -> Div {
        if url.is_some() {
            self.words.linked(text)
        } else {
            self.words.written(text)
        }
    }

    fn divider(&self) -> AnyElement {
        div().w_full().h(pt(1.0)).bg(self.pal.border).into_any_element()
    }

    /// `content`, which opens `url` when there is one.
    fn part(
        &self,
        id: impl Into<SharedString>,
        url: Option<&str>,
        content: Div,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let Some(url) = url else { return content.into_any_element() };
        let id: SharedString = id.into();
        let part = link_part(id.clone(), url, window, cx).max_w_full().flex_shrink(1.0).child(content.min_w_0());
        div().flex().child(with_link_menu(format!("{id}-menu"), url, part)).into_any_element()
    }

    /// Empty box in the place of a picture.
    fn empty(&self, el: Stateful<Div>, height: f32, radius: f32, reacts: bool) -> Stateful<Div> {
        let pal = self.pal;
        el.w_full()
            .h(pt(height))
            .rounded(pt(radius))
            .justify_center()
            .bg(pal.bg_input_track)
            .border(pt(1.0))
            .border_color(pal.border)
            .text_color(pal.text_muted)
            .when(reacts, |el| el.hover(|style| style.border_color(pal.primary)))
    }

    /// Picture above the text, and what shows it large and prints it.
    fn banner(&self, url: &str, [view, print]: [ClickHandler; 2], window: &mut Window, cx: &mut App) -> AnyElement {
        let pal = self.pal;
        let key = thumb_cache_key(url);
        let look = Look::of(&key, url, cx);
        let button = |hint: &str, act: ClickHandler| {
            let hint: SharedString = hint.to_owned().into();
            Press::new(BANNER, hint.clone()).radius(BANNER_RADIUS).tooltip(Some(hint)).on_click(Some(act))
        };
        // The icon and the line are centered 9 points above and 12 below the middle.
        let waits = |glyph: &'static str, size: f32, text: &'static str| {
            let line = |shift: f32| {
                let line = div().absolute().left_0().right_0().top_0().bottom_0().flex().items_center();
                line.justify_center()
                    .map(|el| if shift < 0.0 { el.mb(pt(-2.0 * shift)) } else { el.mt(pt(2.0 * shift)) })
            };
            let text = line(12.0).role_text(TextRole::Caption).whitespace_nowrap().child(text);
            [line(-9.0).child(icon(glyph, size).top_0()), text]
        };
        let height = (self.width * 0.44).clamp(64.0, 128.0);
        match look {
            Look::Ready(image) => {
                let [across, down] = pixels(&image);
                let (across, down) = compute_oa_banner_size(across, down, self.width);
                let act = self.url.map_or_else(|| view.clone(), opens);
                let frame = button(self.url.unwrap_or("Nhấn để xem ảnh phóng to"), act).render(window, cx);
                let frame = frame.group(BANNER).w(pt(across)).h(pt(down));
                let edge = div().absolute().inset_0().rounded(pt(BANNER_RADIUS)).border(pt(1.0));
                let edge = edge.border_color(pal.border).group_hover(BANNER, |style| style.border_color(pal.primary));
                let picture = img(image).size_full().rounded(pt(BANNER_RADIUS)).object_fit(ObjectFit::Cover);
                let url = self.url.map(str::to_owned);
                let menu =
                    context_menu("oa-banner-menu", 176.0, frame.child(picture).child(edge), move |close, _, _| {
                        let row = |id: &'static str, text: &'static str, glyph: &'static str, act: &ClickHandler| {
                            let (close, act) = (close.clone(), act.clone());
                            MenuItem::context(id, text).icon(glyph).on_click(move |event, window, cx| {
                                close(window, cx);
                                act(event, window, cx);
                            })
                        };
                        let view = row("oa-view", "Xem ảnh phóng to", lucide::IMAGE, &view).into();
                        let print = row("oa-print", "In ảnh…", lucide::PRINTER, &print).into();
                        [view, print].into_iter().chain(url.as_ref().map(|url| copy_link_row(url, close))).collect()
                    });
                div().flex().child(menu).into_any_element()
            }
            Look::Loading => {
                let layers = waits(lucide::IMAGE, 20.0, "Đang tải ảnh bìa…");
                let Some(url) = self.url else {
                    let frame = div().id(BANNER).relative().flex().items_center();
                    return self.empty(frame, height, BANNER_RADIUS, false).children(layers).into_any_element();
                };
                let frame = button(url, opens(url)).render(window, cx);
                let frame = self.empty(frame, height, BANNER_RADIUS, true).children(layers);
                with_link_menu("oa-banner-menu", url, frame).into_any_element()
            }
            Look::Retrying => {
                let frame = button("Nhấn để thử tải lại ảnh bìa ngay", asks_again(&key)).render(window, cx);
                let layers = waits(lucide::REFRESH, 18.0, "Đang thử tải lại ảnh…");
                self.empty(frame, height, BANNER_RADIUS, true).children(layers).into_any_element()
            }
            Look::Failed => {
                let frame = button("Tải lại ảnh bìa", asks_again(&key)).render(window, cx);
                let frame =
                    self.empty(frame, 42.0, BANNER_RADIUS, true).px(pt(9.0)).hover(|style| style.bg(pal.bg_hover));
                let size = type_scale::size(TextRole::Caption);
                let again = |text: &'static str| {
                    let line = div().flex().flex_none().items_center().gap(pt(size * 0.3)).text_color(pal.link_text);
                    line.child(icon(lucide::REFRESH, size)).child(text)
                };
                let frame = frame.role_text(TextRole::Caption).whitespace_nowrap();
                if self.width < 210.0 {
                    return frame.child(again("Tải lại ảnh bìa")).into_any_element();
                }
                let told = div().flex_1().min_w_0().overflow_hidden().child("Không tải được ảnh bìa");
                let frame = frame.gap(pt(8.0)).child(icon(lucide::IMAGE, 14.0)).child(told);
                frame.child(again("Thử tải lại")).into_any_element()
            }
        }
    }

    /// Small picture beside an item.
    fn thumb(&self, id: String, picture: &str, url: Option<&str>, window: &mut Window, cx: &mut App) -> AnyElement {
        let key = thumb_cache_key(picture);
        let look = Look::of(&key, picture, cx);
        let glyph = |glyph: &'static str, size: f32| icon(glyph, size).top_0();
        let frame = match look {
            Look::Retrying | Look::Failed => {
                const HINT: &str = "Thử tải lại ảnh";
                let button = Press::new(id, HINT).radius(THUMB_RADIUS).tooltip(Some(HINT.into()));
                let button = button.on_click(Some(asks_again(&key))).render(window, cx);
                let frame = self.empty(button, THUMB, THUMB_RADIUS, true);
                return frame.w(pt(THUMB)).child(glyph(lucide::REFRESH, 15.0)).into_any_element();
            }
            Look::Ready(image) => {
                let image = img(image).size_full().rounded(pt(THUMB_RADIUS)).object_fit(ObjectFit::Cover);
                div().size(pt(THUMB)).child(image)
            }
            Look::Loading => {
                let pal = self.pal;
                let frame = div().size(pt(THUMB)).rounded(pt(THUMB_RADIUS)).flex().items_center().justify_center();
                let frame = frame.bg(pal.bg_input_track).border(pt(1.0)).border_color(pal.border);
                frame.text_color(pal.text_muted).child(glyph(lucide::IMAGE, 16.0))
            }
        };
        self.part(id, url, frame, window, cx)
    }

    /// Title, detail and picture of an item, or `None` when it has none of them.
    fn item(&self, place: usize, item: &OaCardItem, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let (title, detail) = (normalize_oa_card_copy(&item.title), normalize_oa_card_copy(&item.description));
        let address = |url: &'_ Option<String>| {
            url.as_deref().map(str::trim).filter(|url| is_openable_oa_url(url)).map(str::to_owned)
        };
        let thumb = address(&item.thumb);
        if title.is_empty() && detail.is_empty() && thumb.is_none() {
            return None;
        }
        let url = address(&item.url).or_else(|| self.url.map(str::to_owned));
        let url = url.as_deref();
        let detail = Some(detail).filter(|detail| !detail.is_empty() && *detail != title);
        let after_title = if title.is_empty() { 0.0 } else { GAP + 2.0 };
        let title = (!title.is_empty()).then(|| {
            let words = div().role_text(TextRole::Body).text_color(self.ink);
            let words = words.child(self.write(url, truncate_chars(&title, 110).into_owned()));
            self.part(format!("oa-item-{place}-title"), url, words, window, cx)
        });
        let detail = detail.map(|detail| {
            let words = div().role_text(TextRole::Label).text_color(self.meta);
            let words = words.child(self.write(url, truncate_chars(&detail, 120).into_owned()));
            div().mt(pt(after_title)).child(self.part(format!("oa-item-{place}-detail"), url, words, window, cx))
        });
        let thumb = thumb.filter(|_| self.width >= 160.0);
        let thumb = thumb.map(|thumb| {
            let thumb = self.thumb(format!("oa-item-{place}-thumb"), &thumb, url, window, cx);
            div().flex_none().ml(pt(GAP + 4.0)).child(thumb)
        });
        let hover = div().absolute().left(pt(-2.0)).right(pt(-2.0)).top(pt(-2.0)).bottom(pt(-2.0)).rounded(pt(6.0));
        let group: SharedString = format!("oa-item-{place}").into();
        let fill = self.pal.bg_hover;
        let hover = url.map(|_| hover.group_hover(group.clone(), move |style| style.bg(fill)));
        let words = div().relative().flex_1().min_w_0().children(title).children(detail);
        let row = div().id(group.clone()).group(group).relative().w_full().flex().items_start();
        Some(row.children(hover).child(words).children(thumb.map(Styled::relative)).into_any_element())
    }

    fn button(
        &self,
        place: usize,
        button: &OaCardButton,
        (width, in_a_row): (f32, bool),
        is_primary: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let pal = self.pal;
        let url = resolve_oa_button_url(button, self.url);
        let (fill, edge, ink) = match (url, is_primary) {
            (Some(_), true) => (pal.primary, pal.primary, pal.primary_fg),
            (Some(_), false) => (pal.bg_elevated, pal.border, pal.text_primary),
            (None, _) => (pal.bg_input_track, pal.border, pal.text_muted),
        };
        let text: SharedString = truncate_chars(button.label.trim(), 42).into_owned().into();
        let hint = url.map_or_else(|| oa_button_without_address(button), str::to_owned);
        let id: SharedString = format!("oa-button-{place}").into();
        let drawn = Press::new(id.clone(), text.clone())
            .radius(8.0)
            .enabled(url.is_some())
            .tooltip(Some(hint.into()))
            .on_click(url.map(opens))
            .render(window, cx)
            .w(pt(width))
            .min_h(pt(30.0))
            .px(pt(9.0))
            .when(in_a_row, |el| el.justify_center())
            .bg(fill)
            .border(pt(1.0))
            .border_color(edge)
            .role_text(TextRole::Label)
            .text_color(ink)
            .child(div().min_w_0().truncate().child(text));
        match url {
            Some(url) => with_link_menu(format!("{id}-menu"), url, drawn).into_any_element(),
            None => drawn.into_any_element(),
        }
    }

    fn buttons(&self, buttons: &[&OaCardButton], window: &mut Window, cx: &mut App) -> AnyElement {
        let main = buttons.iter().position(|button| resolve_oa_button_url(button, self.url).is_some());
        let short = buttons.iter().all(|button| button.label.trim().chars().count() <= 18);
        let in_a_row = buttons.len() <= 2 && self.width >= 240.0 && short;
        let width = if in_a_row && buttons.len() == 2 { ((self.width - 6.0) * 0.5).max(80.0) } else { self.width };
        let drawn: Vec<_> = buttons
            .iter()
            .enumerate()
            .map(|(place, button)| self.button(place, button, (width, in_a_row), main == Some(place), window, cx))
            .collect();
        let list = div().flex();
        let list = if in_a_row { list.gap(pt(6.0)) } else { list.flex_col().gap(pt(5.0)) };
        list.children(drawn).into_any_element()
    }

    /// Row that opens the card when it has no buttons.
    fn footer(&self, url: &str, window: &mut Window, cx: &mut App) -> AnyElement {
        const HEIGHT: f32 = 26.0;
        let pal = self.pal;
        let label = if self.width >= 200.0 { "Xem chi tiết" } else { "Chi tiết" };
        let room = self.width - 8.0 - text_width(label, type_scale::size(TextRole::Label), window) - 28.0;
        let site = extract_clean_domain(url);
        let site = (room >= 48.0 && !site.is_empty()).then(|| {
            let site = div().min_w_0().overflow_hidden().child(truncate_chars(&site, 28).into_owned());
            site.role_text(TextRole::Caption).text_color(self.meta)
        });
        let row = link_part("oa-open", url, window, cx)
            .rounded(pt(6.0))
            .w(pt(self.width))
            .h(pt(HEIGHT))
            .px(pt(4.0))
            .gap(pt(6.0))
            .whitespace_nowrap()
            .role_text(TextRole::Label)
            .text_color(pal.link_text)
            .hover(|style| style.bg(pal.bg_hover))
            .child(div().flex_none().child(label))
            .child(div().flex_1().min_w_0().flex().justify_end().children(site))
            .child(icon(lucide::EXTERNAL_LINK, 12.0));
        with_link_menu("oa-open-menu", url, row).into_any_element()
    }
}

/// The card in a bubble whose content is `width` wide.
pub(super) fn oa_card(
    card: &OaRichCard,
    msg: &ChatMessage,
    width: f32,
    meta: Hsla,
    ink: &Ink,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let pal = ink.pal;
    let url = resolve_oa_card_primary_url(card);
    let (banner, title, detail, skips_first) = resolve_oa_card_header(card);
    let banner = banner.map(|banner| {
        let title = title.map(normalize_oa_card_copy).filter(|title| !title.is_empty());
        let title = title.unwrap_or_else(|| "Ảnh Zalo OA".to_owned());
        let print = PrintAsk { url: banner.to_owned(), fallback_url: None, title: title.clone() };
        let view = ink.asks(MediaAsk::Look(GalleryPhoto {
            tex_key: thumb_cache_key(banner),
            thumb_url: banner.to_owned(),
            full_url: banner.to_owned(),
            title,
            sender: if msg.is_outgoing { "Bạn".to_owned() } else { msg.sender.clone() },
            time: msg.time.clone(),
        }));
        (banner, [view, ink.asks(MediaAsk::Print(print))])
    });
    let look = Card { pal, ink: ink.text, meta, words: ink.words, url, width };
    let coming = pictures::wants_oa_card(&msg.id, card, cx) && banner.is_none();
    // Space above a part, and the part.
    let mut parts: Vec<(f32, AnyElement)> = Vec::new();
    // Space the last part keeps below itself.
    let mut below = 0.0;
    if let Some(badge) = oa_card_badge_label(card) {
        let badge = div().role_text(TextRole::Label).text_color(pal.text_secondary).child(ink.words.written(badge));
        parts.push((0.0, badge.into_any_element()));
        below = GAP + 4.0;
    }
    if coming {
        let size = type_scale::size(TextRole::Caption);
        let line = div().flex().items_center().gap(pt(size * 0.3)).role_text(TextRole::Caption).whitespace_nowrap();
        let line = line.child(icon(lucide::REFRESH, size)).child("Đang tải nội dung OA…");
        let frame = look.empty(div().id("oa-coming").flex().items_center(), 36.0, BANNER_RADIUS, false).child(line);
        parts.push((below, frame.into_any_element()));
        below = GAP + 6.0;
    }
    if let Some((banner, acts)) = banner {
        parts.push((below, look.banner(banner, acts, window, cx)));
        below = GAP + 8.0;
    }
    let clean = |text: Option<&str>| text.map(normalize_oa_card_copy).filter(|text| !text.is_empty());
    let words = OaWords::of(msg, clean(title), clean(detail));
    if let Some(title) = &words.headline {
        let title = look.write(url, truncate_chars(title, 140).into_owned());
        let title = title.role_text(TextRole::Body).text_color(look.ink);
        parts.push((below, look.part("oa-title", url, title, window, cx)));
        below = GAP;
    }
    if let Some(body) = &words.body {
        let apart = if words.headline.is_some() { 4.0 } else { 0.0 };
        let body = look.write(url, truncate_chars(body, 900).into_owned());
        let body = if words.body_only {
            body.sized_text(BODY_SIZE).text_color(look.ink)
        } else {
            body.sized_text(DETAIL_SIZE).text_color(look.meta)
        };
        parts.push((below + apart, look.part("oa-detail", url, body, window, cx)));
        below = GAP;
    }
    for (place, item) in card.items.iter().skip(usize::from(skips_first)).enumerate() {
        let Some(item) = look.item(place, item, window, cx) else { continue };
        if !parts.is_empty() || place > 0 {
            parts.push((below + 6.0, look.divider()));
            below = GAP + 6.0;
        }
        parts.push((below, item));
        below = GAP;
    }
    let buttons: Vec<_> = card.buttons.iter().filter(|button| !button.label.trim().is_empty()).collect();
    if !buttons.is_empty() {
        if !parts.is_empty() {
            parts.push((below + 7.0, look.divider()));
            below = GAP + 7.0;
        }
        parts.push((below, look.buttons(&buttons, window, cx)));
    } else if let Some(url) = url {
        if parts.is_empty() {
            below = 4.0;
        } else {
            parts.push((below + 7.0, look.divider()));
            below = GAP + 6.0;
        }
        parts.push((below, look.footer(url, window, cx)));
    }
    let parts = parts.into_iter().map(|(above, part)| div().w_full().pt(pt(above)).child(part));
    div().w(pt(width)).flex().flex_col().children(parts)
}
