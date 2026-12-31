//! One row of the message list: a date, a notice or a bubble.

use std::borrow::Cow;
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, img, AnyElement, App, Context, Div, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    Stateful, StatefulInteractiveElement, Styled, Window,
};

use super::call_player::call_player;
use super::contact_card::contact_width;
use super::message_cards::{
    call_card, call_width, link_card, link_width, translation, unsent_actions, Quote, Reactions, STICKER,
};
use super::message_media::{album, album_width, Bleed, FileCard, Ink, MediaAsk, Photo};
use super::message_oa::{oa_card, oa_width};
use super::message_ops::GUTTER;
use super::message_place::{location_card, mark_card, Placed};
use super::rich_text::{RichText, TimePlace, GAP};
use super::selected_text::MessageTexts;
use super::shared_cards::shared_width;
use super::workspace::Workspace;
use crate::app_core::model::calls::connecting_label;
use crate::app_core::model::videos::VideoState;
use crate::chat::{text_emoticons_to_emoji, ChatMessage, Thread};
use crate::clock::normalize_ts_ms;
use crate::gpui_ui::components::avatar::photo as avatar_photo;
use crate::gpui_ui::components::bubble::{bubble, bubble_palette};
use crate::gpui_ui::components::paint::receipt;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::components::tooltip;
use crate::gpui_ui::pictures::{self, Shown};
use crate::gpui_ui::text::{color_emoji, icon, measure_runs, text_width, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt};
use crate::message_model::DeliveryState;
use crate::outgoing::can_retry;
use crate::text_norm::{nfc, truncate_chars};
use crate::ui_core::bubble::{
    has_card, max_width, shows_time, spoken_label, time_note, Receipt, MEASURE_SIZE, RADIUS, TIME_DROP, TIME_GAP,
};
use crate::ui_core::chat_rows::{
    format_time_divider_label, is_system_notice_message, message_key, same_message_cluster, sender_fallback,
    sender_is_name,
};
use crate::ui_core::location_card::{inline_map_size, location_width, text_beside_location};
use crate::ui_core::lucide;
use crate::ui_core::map_viewer::{sharer, MapView};
use crate::ui_core::markdown::{mention_names, tag_runs, strip_markdown_syntax_for_width, MdOptions};
use crate::ui_core::media::{caption_source, photo_caption};
use crate::ui_core::message_kind::{attachment_download_target, notice_icon};
use crate::ui_core::message_text::{
    is_end_to_end, kept_after_recall, shown_text, vanish_badge_label, without_recall_mark, Content,
};
use crate::ui_core::type_scale::{self, TextRole};

const AVATAR: f32 = 30.0;
/// Between the avatar and the bubble.
const AVATAR_GAP: f32 = 8.0;
/// Right of a bubble sent from here.
const OUTGOING_MARGIN: f32 = 14.0;
/// Below something that happened in the conversation.
const EVENT_GAP: f32 = 10.0;

impl Workspace {
    /// The row at `place` of the list, `width` points wide.
    pub(super) fn message_row(
        &self,
        place: usize,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let thread = self.data.selected()?;
        let row = self.chat.rows.get(place)?;
        let (first, last) = (*row.messages.first()?, *row.messages.last()?);
        let msg = thread.messages.get(first)?;
        let pal = palette(cx);
        let words = self.chat.texts.of(msg, cx);
        let notice_only = is_system_notice_message(msg);
        let picking = self.is_picking();
        let width = if picking { width - GUTTER } else { width };
        let divider = row.divider.then(|| {
            div().w_full().flex().justify_center().pb(pt(10.0)).when(row.pos > 0, |el| el.pt(pt(10.0))).child(
                div()
                    .py(pt(4.0))
                    .role_text(TextRole::Label)
                    .text_color(pal.text_muted)
                    .whitespace_nowrap()
                    .child(words.written(format_time_divider_label(msg))),
            )
        });
        let (content, end) = if notice_only {
            let text = msg.text.trim().to_owned();
            let line = div().w_full().pb(pt(EVENT_GAP)).child(event_line(notice_icon(msg), msg, text, &words, cx));
            let poll = self.chat.polls.get(&first).map(|poll| {
                let card = self.poll_card(poll, words.clone(), cx);
                let wide = (width - 24.0).clamp(160.0, 400.0);
                div().w_full().flex().justify_center().pb(pt(10.0)).child(div().w(pt(wide)).child(card))
            });
            (div().w_full().child(line).children(poll), width)
        } else {
            let previous = if row.pos > 0 { first.checked_sub(1) } else { None };
            let previous = previous.and_then(|index| thread.messages.get(index));
            let next = thread.messages.get(last + 1);
            let shape = BubbleShape {
                place,
                continues: previous.is_some_and(|other| {
                    same_message_cluster(other, msg, thread.is_group) && self.call_event(other, thread, cx).is_none()
                }),
                continued: next.is_some_and(|other| {
                    same_message_cluster(msg, other, thread.is_group) && self.call_event(other, thread, cx).is_none()
                }),
                latest: self.chat.latest_outgoing.is_some_and(|index| row.messages.contains(&index)),
                width,
                first,
                end: last + 1,
            };
            let card = has_card(msg);
            let gap = self.settings.read(cx).conversation_density.message_gap(shape.continued, card);
            // Names the parts of this bubble apart from those of the others.
            let state = self.files_below(&row.messages);
            window.with_id(("bubble", place), |window| {
                let (bubble, end, says_state) = self.message_bubble(thread, msg, shape, &words, window, cx);
                let state = state.filter(|_| !says_state);
                let line = state.map(|state| self.file_line(&state, msg.is_outgoing, window, cx));
                let row = div().w_full().pb(pt(gap)).child(bubble);
                (Self::with_file_line(row, line, window), end)
            })
        };
        let mark = self.chat.jump.filter(|target| row.messages.contains(&target.index)).map(|target| {
            let edge = pal.primary.opacity(target.strength);
            let frame =
                div().absolute().left(pt(-3.0)).w(pt(end + 6.0)).top(pt(-3.0)).bottom(pt(-3.0)).rounded(pt(8.0));
            frame.border(pt(2.0)).border_color(edge).bg(pal.primary.opacity(0.12 * target.strength))
        });
        let content = content.relative().children(mark);
        if !picking {
            return Some(div().w_full().children(divider).child(content));
        }
        let pick = if notice_only { None } else { self.pick_mark(&row.messages, window, cx) };
        let content = div().relative().w_full().pl(pt(GUTTER)).child(content).children(pick);
        Some(div().w_full().children(divider).child(content))
    }

    /// Icon and words of a call that is told as an event. One with a recording, a mark or
    /// reactions keeps its card, which has room for them.
    fn call_event(&self, msg: &ChatMessage, thread: &Thread, cx: &App) -> Option<(&'static str, String)> {
        let Content::Call(call) = Content::of(msg) else { return None };
        let marked = msg.is_starred || !msg.reactions.is_empty() || kept_after_recall(msg);
        if marked || self.call_audio(&call, msg, thread, cx).is_some() {
            return None;
        }
        Some((if call.is_video { lucide::VIDEO } else { lucide::PHONE }, call.event_text()?))
    }

    /// The bubble, how far to the right it goes, and whether it says where its file is.
    fn message_bubble(
        &self,
        thread: &Thread,
        sent: &ChatMessage,
        shape: BubbleShape,
        words: &MessageTexts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Div, f32, bool) {
        let known = if thread.is_group { self.chat.members.as_saved(sent) } else { Cow::Borrowed(sent) };
        let msg = &*known;
        let out = msg.is_outgoing;
        if let Some((glyph, text)) = self.call_event(msg, thread, cx) {
            let line = event_line(glyph, msg, text, words, cx)
                .id(("bubble", shape.place))
                .role(Role::ListItem)
                .aria_label(spoken_label(msg, thread.is_group, &thread.name, None))
                .relative()
                .children(self.chat.actions.mark(msg, 1, true));
            return (div().w_full().flex().child(line), shape.width, false);
        }
        let settings = self.settings.read(cx);
        let density = settings.conversation_density;
        let options = MdOptions { enabled: settings.render_markdown, zalo_bold: settings.zalo_single_star_bold };
        let (pad_x, pad_y) = density.bubble_padding();
        let widest = (max_width(shape.width) - 24.0).max(90.0);
        let asked = msg.clone();
        let who = Self::on_click(cx, move |view, _, cx| view.ask_reactors(&asked, cx));

        let mut content = Content::of(msg);
        let mut sticker = None;
        if let Content::Sticker(key, url) = &content {
            match pictures::fitted(key.clone(), url, STICKER, window, cx) {
                Shown::Ready(picture) => sticker = Some(picture),
                Shown::Waiting => {}
                Shown::Missing => content = Content::Text,
            }
        }
        // An album is one bubble.
        let photos = thread.messages.get(shape.first + 1..shape.end).unwrap_or_default();
        let mut photo = None;
        if matches!(content, Content::Photo) {
            photo = Photo::of(msg, cx);
            if photo.is_none() && photos.is_empty() {
                content = Content::Text;
            }
        }
        let file = match content {
            Content::File(kind) => Some(FileCard::of(msg, kind, cx).with_google(&self.google.copies)),
            _ => None,
        };
        let is_photo = matches!(content, Content::Photo);
        let is_sticker = matches!(content, Content::Sticker(..));
        let is_call = matches!(content, Content::Call(_));
        let gone = matches!(content, Content::Gone(_));
        let card = match content {
            Content::Call(_)
            | Content::Contact(_)
            | Content::Location(_)
            | Content::Bank(_)
            | Content::Reminder(_)
            | Content::Oa(_)
            | Content::Link(_)
            | Content::Photo
            | Content::File(_) => true,
            Content::Text | Content::Mark(_) => has_card(msg),
            Content::Gone(_) | Content::Sticker(..) => false,
        };
        let kept = kept_after_recall(msg);
        let quoted = self.chat.quoted.get(&shape.first).and_then(|index| thread.messages.get(*index));
        let quote = Quote::of(msg, quoted, &self.chat.members, cx);
        let caption = std::iter::once(msg).chain(photos).find_map(|photo| Some((photo, photo_caption(photo)?)));
        let caption = caption.filter(|_| is_photo);
        let bare = is_sticker || (is_photo && caption.is_none() && !kept && quote.is_none());
        // Bare content stands on the background of the conversation, a call on a card of its own.
        let pal = if bare || is_call { palette(cx) } else { bubble_palette(out, cx) };
        let (ink, meta) =
            if out { (pal.bubble_out_text, pal.bubble_out_meta) } else { (pal.bubble_in_text, pal.bubble_in_meta) };
        let quote_width = quote.as_ref().map_or(0.0, |quote| quote.width(widest, window));
        let time = self.chat.time(cx.background_executor().now());
        let faces = self.data.reactor_faces(thread, msg, Reactions::FACES, self.me());
        let reactions = Reactions::of(msg, self.chat.pops.of(message_key(msg), time, self.motion(cx)), faces);
        let is_marked = reactions.is_some();

        let time = shows_time(msg, shape.continued, card);
        let unsettled =
            matches!(msg.delivery, DeliveryState::Pending | DeliveryState::Failed | DeliveryState::DeliveryUnknown);
        let note = ((time || (out && unsettled)) && !is_call && !bare).then(|| time_note(msg, &pal));
        let strength = if shape.latest {
            self.chat.receipt_strength(self.motion(cx), cx.background_executor().now())
        } else {
            1.0
        };
        let mark = Receipt::of(msg).map(|mark| (mark, mark.color(&pal).opacity(strength)));
        let small = type_scale::size(TextRole::Caption);
        let note_width = note
            .as_ref()
            .map(|(note, _)| (text_width(note.clone(), small, window) + Receipt::room(msg)).ceil() + TIME_GAP);
        // The time stands beside the reactions when there are any, not beside the text.
        let foot_width = reactions.as_ref().map_or(0.0, |marks| marks.width(window) + note_width.unwrap_or(0.0));
        let note_width = note_width.filter(|_| !is_marked);

        let named = sender_is_name(msg);
        let (fallback, picture) = sender_fallback(msg, thread, &self.chat.members);
        let sender = if named { msg.sender.as_str() } else { fallback };
        let shows_sender = !out && !shape.continues && thread.is_group && named;
        let label = truncate_chars(&msg.sender, 22).into_owned();
        let secret = !gone && !is_sticker && !is_call && is_end_to_end(msg);
        let over = (is_photo && !bare).then(|| Bleed {
            pad: (pad_x, pad_y),
            top: quote.is_none() && !kept && !secret,
            corners: [RADIUS; 4],
        });

        let inside = match &content {
            Content::Sticker(..) => STICKER,
            Content::Call(_) => call_width(widest),
            Content::Contact(_) => contact_width(widest),
            Content::Location(_) => location_width(widest, pad_x),
            Content::Bank(_) | Content::Reminder(_) => shared_width(widest),
            Content::Oa(card) => oa_width(card, widest),
            Content::Link(link) => link_width(link, msg, widest, window, cx),
            Content::Photo => match &photo {
                Some(photo) if photos.is_empty() => photo.width(over, widest),
                _ => album_width(photos.len() + 1, over, widest),
            },
            Content::File(_) => file.as_ref().map_or(widest, |file| file.width(widest, window)),
            Content::Text | Content::Mark(_) | Content::Gone(_) => {
                let text = match content {
                    Content::Gone(text) => format!("{}  {text}", lucide::BAN),
                    _ => strip_markdown_syntax_for_width(&nfc(without_recall_mark(&msg.text))),
                };
                // Bold letters are wider, so text that may hold some is measured with them.
                let run = |len: usize, bold: bool| {
                    let mut run = window.text_style().to_run(len);
                    if bold {
                        run.font.weight = FontWeight::SEMIBOLD;
                    }
                    run
                };
                let runs = match tag_runs(msg, &text, options.zalo_bold).filter(|_| !gone) {
                    Some(parts) => parts.into_iter().map(|(len, bold)| run(len, bold)).collect(),
                    None => vec![run(text.len(), !gone && msg.text.contains(['*', '@']))],
                };
                let size = measure_runs(&text, &color_emoji(&text, runs), MEASURE_SIZE, widest, window);
                let beside = Some(size.last + note_width.unwrap_or(0.0)).filter(|width| *width <= widest);
                let least = if time && shape.latest && out { 96.0 } else { 44.0 };
                // A time that does not fit beside the text still needs a row as wide as itself.
                let alone = note_width.map_or(0.0, |width| width - TIME_GAP);
                let text = size.longest.max(beside.unwrap_or(alone));
                text.max(quote_width).max(foot_width).max(least).min(widest).ceil() + 4.0
            }
        };
        let inside =
            inside.max(if kept { 160.0 } else { 0.0 }).max(if is_photo { 0.0 } else { quote_width }).min(widest);
        let start = if out { 0.0 } else { AVATAR + AVATAR_GAP };
        let pad_x = match (is_sticker, bare) {
            (true, _) => 2.0,
            (false, true) => 0.0,
            (false, false) => pad_x,
        };
        let inside = inside.min((shape.width - start - 2.0 * pad_x - 16.0).max(120.0));
        // A map has a least width.
        let inside =
            if matches!(content, Content::Location(_)) { inline_map_size(inside + 2.0 * pad_x)[0] - 2.0 * pad_x } else { inside };
        let inner = if bare || is_photo || matches!(content, Content::Location(_) | Content::Oa(_)) {
            inside
        } else {
            inside + 2.0
        };

        let head = shows_sender.then(|| {
            Press::new("sender", format!("Xem thông tin {sender}"))
                .on_click(Some(Self::opens_sender(sent, &sent.sender, cx)))
                .render(window, cx)
                .self_start()
                .ml(pt(-2.0))
                .px(pt(4.0))
                .mb(pt(4.0))
                .whitespace_nowrap()
                .role_text(TextRole::Label)
                .strong()
                .text_color(palette(cx).text_secondary)
                // A hint would cover the message and its reactions.
                .hover(|name| name.bg(palette(cx).bg_hover))
                .child(written(label))
        });
        let quote = quote.map(|quote| quote.draw(&pal, out, Self::jumps_to(msg, cx), words, window, cx));

        let (tagged_in, source) = match caption {
            Some((photo, caption)) => (photo, caption_source(photo, caption)),
            None => (msg, without_recall_mark(&msg.text)),
        };
        let rich = RichText {
            pal: &pal,
            ink,
            options,
            names: mention_names(tagged_in, source),
            on_person: Self::opens_tagged(tagged_in, source, cx),
            tags: Rc::default(),
            words,
        };
        let rows = |rows: Vec<AnyElement>| div().w_full().flex().flex_col().gap(pt(GAP)).children(rows);
        let mut time_place = TimePlace::Foot;
        let has_time = note.is_some();
        let mut note = note;
        let held = file.as_ref().filter(|file| file.holds_time()).and_then(|_| note.take());
        let held = held.map(|(note, color)| time_text(note, color, mark, msg, words).into_any_element());
        let view = cx.entity();
        let ask = Rc::new(move |ask: MediaAsk, cx: &mut App| view.update(cx, |view, cx| view.media_asked(ask, cx)));
        let saved = attachment_download_target(msg).and_then(|url| self.files.read(cx).path_for(url));
        let saved = saved.map(ToOwned::to_owned);
        let video = file.as_ref().and(msg.link_url.as_deref());
        let video = video.map_or(VideoState::Idle, |url| self.files.read(cx).video(url, &self.account.uin));
        let paint = Ink {
            pal: &pal,
            text: ink,
            ask,
            saved,
            video,
            preview: self.previews.card(&msg.id),
            actions: &self.chat.actions,
            words,
            marks: self.file_marks(),
            state: self.drive.lines.as_ref().and_then(|lines| lines.status(&[&msg.id])),
        };
        let says_state = paint.state.is_some() && file.as_ref().is_some_and(FileCard::is_document);
        let body = match &content {
            Content::Gone(text) => div()
                .w_full()
                .flex()
                .items_center()
                .gap(pt(4.0))
                .italic()
                .text_color(pal.text_secondary)
                .child(icon(lucide::BAN, type_scale::size(TextRole::Body)))
                .child(words.written((*text).to_owned())),
            Content::Sticker(..) => {
                let frame = div().size(pt(STICKER));
                frame.children(sticker.map(|picture| img(picture).size_full()))
            }
            Content::Call(call) => {
                let again = Self::calls(call.is_video, |is_video, _| connecting_label(is_video), cx);
                let card = call_card(call, &msg.time, inner, again, words, window, cx);
                let audio = self.call_audio(call, msg, thread, cx);
                card.children(audio.map(|audio| call_player(&audio, inner, &Self::hears(cx), words, window, cx)))
            }
            Content::Contact(contact) => {
                let time = note.take().map(|(note, color)| time_text(note, color, mark, msg, words).into_any_element());
                self.contact_card(contact, time, &pal, words, window, cx)
            }
            Content::Bank(account) => {
                let time = note.take().map(|(note, color)| time_text(note, color, mark, msg, words).into_any_element());
                self.bank_card(account, out, time, words, window, cx)
            }
            Content::Reminder(reminder) => {
                let time = note.take().map(|(note, color)| time_text(note, color, mark, msg, words).into_any_element());
                self.reminder_card(reminder, msg, time, words, window, cx)
            }
            Content::Location(place) => {
                let beside = text_beside_location(msg, place).map(|text| {
                    let text = text_emoticons_to_emoji(text);
                    rows(rich.draw(&text, inner, None, window, cx).0).pb(pt(GAP + 6.0))
                });
                let bleed = Bleed {
                    pad: (pad_x, pad_y),
                    top: quote.is_none() && !kept && !secret && beside.is_none(),
                    corners: [RADIUS; 4],
                };
                let time = note.take().map(|(note, color)| time_text(note, color, mark, msg, words).into_any_element());
                let card = location_card(
                    place,
                    MapView::new(place, sharer(msg, &thread.name), &msg.time),
                    Placed { width: inside, bleed, time },
                    meta,
                    &paint,
                    window,
                    cx,
                );
                div().w_full().flex().flex_col().children(beside).child(card)
            }
            Content::Mark(card) => mark_card(card, ink, meta, &pal, words),
            Content::Oa(card) => oa_card(card, msg, inside, meta, &paint, window, cx),
            Content::Link(link) => {
                let caption = (!link.caption.is_empty() && link.caption != link.url).then(|| {
                    let caption = text_emoticons_to_emoji(&link.caption);
                    rows(rich.draw(&caption, inner, None, window, cx).0).pb(pt(GAP + 4.0))
                });
                let link = link_card(link, msg, inner, (ink, meta, pal.link_text), words, window, cx);
                div().w_full().flex().flex_col().children(caption).child(link)
            }
            Content::Photo => {
                let photo = match photo {
                    Some(photo) if photos.is_empty() => photo.draw(inner, over, &paint, window, cx),
                    _ => album(std::iter::once(msg).chain(photos).collect(), inner, over, &paint, window, cx),
                };
                let caption = caption.map(|(_, caption)| {
                    let caption = text_emoticons_to_emoji(caption);
                    let (lines, place) = rich.draw(&caption, inner, note_width, window, cx);
                    time_place = place;
                    rows(lines).pt(pt(GAP + 5.0))
                });
                div().w_full().flex().flex_col().child(photo).children(caption)
            }
            Content::File(_) => div().w_full().children(file.map(|file| file.draw(inner, held, &paint, window, cx))),
            Content::Text => {
                let (lines, place) = rich.draw(&shown_text(&msg.text), inner, note_width, window, cx);
                time_place = place;
                rows(lines)
            }
        };
        let safe = secret.then(|| {
            let size = type_scale::size(TextRole::Label);
            let line = div().flex().items_center().gap(pt(size * 0.3)).pb(pt(GAP + 2.0));
            let line = line.role_text(TextRole::Label).text_color(meta).child(icon(lucide::LOCK, size));
            line.child(words.written("Mã hóa đầu cuối"))
        });
        let foot = if card { GAP + 8.0 } else { GAP + 3.5 };
        let (time_place, foot) = if is_marked { (TimePlace::Foot, 0.0) } else { (time_place, foot) };
        let time = note.map(|(note, color)| time_line(time_text(note, color, mark, msg, words), time_place, foot));
        let (time_beside, time_foot) = if time_place == TimePlace::Foot { (None, time) } else { (time, None) };
        let translated = translation(msg, &pal, words);
        let marks = reactions.map(|marks| marks.draw(&pal, who, window, cx).flex_none());
        // Reactions on the left, the time on the right of the same line.
        let time_foot = match marks {
            Some(marks) => {
                let line = div().w_full().flex().items_end().justify_between().pt(pt(GAP + 4.0)).child(marks);
                Some(line.children(time_foot.map(|time| time.w_auto().flex_none())))
            }
            None => time_foot,
        };
        let unsent = (out && can_retry(msg)).then(|| {
            let (first, second) = (msg.id.clone(), msg.id.clone());
            let again = Self::on_click(cx, move |view, _, cx| view.send_again(&first, cx));
            let discard = Self::on_click(cx, move |view, _, cx| view.drop_unsent(&second, cx));
            unsent_actions(&pal, (again, discard), window, cx)
        });
        let left = thread
            .vanish
            .as_ref()
            .filter(|_| !gone)
            .and_then(|vanish| vanish.remaining_ms(normalize_ts_ms(msg.ts), crate::login::unix_now() * 1000));
        let left = vanish_badge_label(left).map(|left| {
            let apart = if has_time { GAP + 1.0 } else { GAP };
            let color = if out { pal.text_muted } else { meta };
            div().pt(pt(apart)).role_text(TextRole::Caption).italic().text_color(color).child(words.written(left))
        });

        let status = if is_call { None } else { Receipt::of(msg).map(Receipt::words) };
        let name = spoken_label(msg, thread.is_group, &thread.name, status);
        let frame = if bare {
            div().flex().flex_col().p(pt(pad_x))
        } else {
            let frame = bubble(out, density, cx);
            frame.when(is_call, |el| {
                let edge = 1.0;
                el.px(pt(pad_x - edge))
                    .py(pt(pad_y.max(10.0) - edge))
                    .bg(pal.bg_elevated)
                    .border(pt(edge))
                    .border_color(pal.border)
            })
        };
        let frame = frame
            .w(pt(inner + 2.0 * pad_x))
            .when(kept && !bare, |el| el.border(pt(1.2)).border_color(pal.warning))
            .children(quote)
            .children(safe)
            .when(kept && !is_sticker && !is_call, |el| el.child(kept_badge(words, cx)))
            .child(body)
            .children(time_beside)
            .children(translated)
            .children(time_foot)
            .children(unsent)
            .children(left);
        let answered = self.compose.model.replying_to.as_ref().map(|message| message.id.as_str());
        let answered = answered.is_some_and(|id| std::iter::once(msg).chain(photos).any(|shown| shown.id == id));
        let ring = answered.then(|| {
            let ring = div().absolute().inset(pt(-2.0)).rounded(pt(RADIUS + 2.0));
            ring.border(pt(2.0)).border_color(palette(cx).primary)
        });
        let bubble = div()
            .id(("bubble", shape.place))
            .role(Role::ListItem)
            .aria_label(name)
            .relative()
            .flex_none()
            .child(frame)
            .children(ring)
            .children(self.chat.actions.mark(msg, photos.len() + 1, card).filter(|_| photos.is_empty()));

        let line = div().w_full().flex().items_start();
        if out {
            return (
                line.justify_end().pr(pt(OUTGOING_MARGIN)).child(bubble),
                shape.width - OUTGOING_MARGIN,
                says_state,
            );
        }
        let avatar = div().flex_none().w(pt(AVATAR)).mr(pt(AVATAR_GAP));
        let face = (!shape.continues).then(|| {
            let name = if named { &sent.sender } else { sender };
            Press::new("sender-face", format!("Ảnh của {sender}"))
                .untabbed()
                .radius(AVATAR * 0.5)
                .on_click(Some(Self::opens_sender(sent, name, cx)))
                .render(window, cx)
                .child(avatar_photo(sender, false, picture, AVATAR, cx))
        });
        let avatar = avatar.children(face);
        let bubble = div().flex().flex_col().items_start().flex_none().children(head).child(bubble);
        (line.child(avatar).child(bubble), start + inner + 2.0 * pad_x, says_state)
    }
}

/// Place of a bubble among its neighbors.
#[derive(Clone, Copy)]
struct BubbleShape {
    /// Place of its row in the list.
    place: usize,
    /// The message above is from the same sender, or the one below.
    continues: bool,
    continued: bool,
    /// No newer message was sent from here.
    latest: bool,
    /// Width of the row.
    width: f32,
    /// Places of the first message in the row and of the one after its last.
    first: usize,
    end: usize,
}

fn time_text(
    note: String,
    color: Hsla,
    mark: Option<(Receipt, Hsla)>,
    msg: &ChatMessage,
    words: &MessageTexts,
) -> Stateful<Div> {
    const EDITED: &str = "Tin này đã được sửa (thu hồi + gửi lại). Mở menu chuột phải → Xem lịch sử sửa.";
    let line = div().flex().flex_none().items_center().gap(pt(Receipt::GAP)).whitespace_nowrap();
    let line = line.role_text(TextRole::Caption).italic().text_color(color).child(words.written(note)).id("time");
    let Some((mark, color)) = mark else { return line };
    let told = if msg.edited { EDITED } else { mark.words() };
    line.child(receipt(mark, color))
        .tooltip(move |_, cx| tooltip::card(move |_| div().max_w(pt(420.0)).child(told).into_any_element(), cx))
}

/// `foot`: space above a time that stands apart.
fn time_line(line: Stateful<Div>, place: TimePlace, foot: f32) -> Div {
    match place {
        TimePlace::Beside => {
            div().relative().w_full().h_0().child(line.absolute().right_0().bottom(pt(2.0 - TIME_DROP)))
        }
        TimePlace::Below => div().w_full().flex().justify_end().pt(pt(GAP)).child(line),
        TimePlace::Foot => div().w_full().flex().justify_end().pt(pt(foot)).child(line),
    }
}

/// Tells that a message was kept although its sender took it back.
fn kept_badge(words: &MessageTexts, cx: &Context<Workspace>) -> Div {
    let pal = palette(cx);
    let badge = div()
        .flex()
        .items_center()
        .gap(pt(4.0))
        .px(pt(8.0))
        .py(pt(3.0))
        .rounded(pt(6.0))
        .bg(pal.warning_bg)
        .role_text(TextRole::Label)
        .text_color(pal.warning)
        .whitespace_nowrap()
        .child(icon(lucide::SHIELD_CHECK, type_scale::size(TextRole::Label)))
        .child(words.written("Đã thu hồi (giữ lại)"));
    div().flex().pb(pt(10.0)).child(badge)
}

/// Something that happened in the conversation: its icon below the pictures of the senders, its
/// time and its words.
fn event_line(
    glyph: &'static str,
    msg: &ChatMessage,
    text: String,
    words: &MessageTexts,
    cx: &Context<Workspace>,
) -> Div {
    const ICON: f32 = 17.0;
    const TIME: f32 = 52.0;
    let time = (!msg.time.is_empty())
        .then(|| div().flex_none().min_w(pt(TIME)).pr(pt(8.0)).child(words.written(msg.time.clone())));
    div()
        .flex()
        .items_start()
        .min_w_0()
        .max_w_full()
        .role_text(TextRole::Body)
        .text_color(palette(cx).text_muted)
        .child(div().flex_none().w(pt(AVATAR)).mr(pt(AVATAR_GAP)).flex().justify_center().child(icon(glyph, ICON)))
        .children(time)
        .child(div().min_w_0().child(words.written(text)))
}
