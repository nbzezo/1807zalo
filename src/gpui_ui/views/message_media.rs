//! Photos, albums, videos, voice messages and files in a bubble.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, img, point, AnyElement, App, Bounds, Div, Hsla, InteractiveElement, IntoElement, MouseButton,
    ObjectFit, ParentElement, PathBuilder, Pixels, RenderImage, SharedString, Stateful, StatefulInteractiveElement,
    Styled, StyledImage, Window,
};

use super::drive_work::card_line;
use super::google_open::{copy_line, open_with, ARROW};
use super::message_actions::Actions;
use super::rich_text::{is_web, opens, GAP};
use super::selected_text::MessageTexts;
use crate::app_core::model::document_previews::CardPreview;
use crate::app_core::model::drive_files::{FileLineAction, FileMarks, Status};
use crate::app_core::model::google_copies::{CardCopy, Document, GoogleAsk, GoogleCopies};
use crate::app_core::model::print_work::PrintAsk;
use crate::app_core::model::videos::{VideoState, TRY_AGAIN};
use crate::app_core::textures::thumb_cache_key;
use crate::chat::{resolve_attachment_file_name, ChatMessage};
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::paint::{progress_ring, receipt, spinner, SPINNER};
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::components::tooltip;
use crate::gpui_ui::files::{Away, FileAsk};
use crate::gpui_ui::pictures::{self, has_content, pixels, Shown};
use crate::gpui_ui::text::{icon, measure, text_width, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px, shade, soft_stroke, soft_tint, solid, white, Palette};
use crate::text_norm::truncate_chars;
use crate::ui_core::bubble::{with_edited_mark, Receipt};
use crate::ui_core::document_viewer::{
    self, first_page_label, first_page_size, OPEN_PAGES_HINT, OPEN_PAGE_HINT, OPEN_TEXT_HINT, OPEN_VIEWER,
};
use crate::ui_core::lucide;
use crate::ui_core::map_viewer::MapView;
use crate::ui_core::media::{
    album_columns, album_order, album_rendered_width, album_tile, attachment_badge, attachment_kind_label,
    attachment_meta, compute_video_thumb_size, image_file_preview_size, image_file_url, is_sharper, media_source_size,
    photo_display_size, photo_effective_url, photo_expired_width, photo_frame_size, photo_open_target,
    photo_placeholder_size, photo_time_fits_inside, photo_title, previewable_ext, save_button_size, sharper_photo_url,
    shows_video_words, video_thumb_key, video_thumb_url, video_title, voice_bars, voice_duration, voice_wave_width,
    ALBUM_GAP, PHOTO_LOADING, PHOTO_MIN_BUBBLE_WIDTH, PHOTO_MIN_FRAME_WIDTH, VIDEO_DISC, VIDEO_WORDS_DROP,
    VIDEO_WORDS_ROOM,
};
use crate::ui_core::message_kind::{attachment_download_target, strip_recall_prefix, AttachmentKind};
use crate::ui_core::photo_viewer::GalleryPhoto;
use crate::ui_core::tokens;
use crate::ui_core::type_scale::{self, TextRole};

/// Group of a photo or video and what shows over it under the pointer. It is only formed while the
/// pointer is in the window, because GPUI keeps the last place of one that left.
const MEDIA: &str = "media";

const FROM_DRIVE: &str = "Tải ảnh từ Google Drive";

/// What a click on a photo or file asks for.
#[derive(Clone)]
pub(super) enum MediaAsk {
    /// Look at a photo.
    Look(GalleryPhoto),
    /// Print a photo.
    Print(PrintAsk),
    /// Look at a shared place on a large map.
    Map(Box<MapView>),
    File(FileAsk),
    /// Load the preview of the document at `url`.
    Preview {
        msg_id: String,
        url: String,
        file_name: String,
    },
    /// Look at a document whose preview came.
    Document {
        msg_id: String,
        file_name: String,
    },
    /// Look for a picture that did not load, on Drive too.
    PictureAgain {
        key: String,
        url: String,
    },
    /// What the line about a file asks for.
    Drive(FileLineAction),
    /// Open a document with Google, or what follows from that.
    Google(GoogleAsk),
}

pub(super) type AskHandler = Rc<dyn Fn(MediaAsk, &mut App)>;

/// Colors of the bubble, and what its photos and files answer a click with.
pub(super) struct Ink<'a> {
    pub pal: &'a Palette,
    pub text: Hsla,
    /// Said about what cannot be done yet.
    pub ask: AskHandler,
    /// Where the file of the message was saved.
    pub saved: Option<PathBuf>,
    /// How far the video of the message is.
    pub video: VideoState,
    /// Preview of the document in the message.
    pub preview: CardPreview<'a, Arc<RenderImage>>,
    pub actions: &'a Actions,
    pub words: &'a MessageTexts,
    /// What can be done with the files of the conversation.
    pub marks: &'a FileMarks,
    /// Where the file of the message is, for a document card.
    pub state: Option<Status>,
}

impl Ink<'_> {
    pub fn asks(&self, ask: MediaAsk) -> ClickHandler {
        let act = self.ask.clone();
        Rc::new(move |_, _, cx| act(ask.clone(), cx))
    }

    fn plays(&self, url: &str) -> Option<ClickHandler> {
        (!url.is_empty()).then(|| self.asks(MediaAsk::File(FileAsk::Video(url.to_owned()))))
    }

    fn saves(&self, url: &str, file_name: &str) -> ClickHandler {
        if url.is_empty() {
            return Rc::new(|_, _, _| {});
        }
        self.asks(MediaAsk::File(FileAsk::Save { url: url.to_owned(), file_name: file_name.to_owned() }))
    }
}

/// How a photo reaches over the padding of its bubble, to touch the bubble's sides. Such a bubble is
/// as wide as its photo.
#[derive(Clone, Copy)]
pub(super) struct Bleed {
    pub pad: (f32, f32),
    /// Nothing is drawn above the photo, so it also touches the bubble's top.
    pub top: bool,
    /// Corners of the bubble, clockwise from the top left.
    pub corners: [f32; 4],
}

/// Corners of a photo: those of the bubble edge it touches, or its own when it has no bubble.
pub(super) fn photo_corners(bleed: Option<Bleed>) -> [f32; 4] {
    match bleed {
        Some(Bleed { top: true, corners: [left, right, ..], .. }) => [left, right, 0.0, 0.0],
        Some(_) => [0.0; 4],
        None => [12.0; 4],
    }
}

pub(super) fn rounded<T: Styled>(el: T, [top_left, top_right, bottom_right, bottom_left]: [f32; 4]) -> T {
    el.rounded_tl(pt(top_left)).rounded_tr(pt(top_right)).rounded_br(pt(bottom_right)).rounded_bl(pt(bottom_left))
}

/// Move a photo over the padding of its bubble.
pub(super) fn reach_out<T: Styled + FluentBuilder>(el: T, bleed: Option<Bleed>) -> T {
    el.when_some(bleed, |el, bleed| {
        let (across, down) = bleed.pad;
        el.ml(pt(-across)).when(bleed.top, |el| el.mt(pt(-down)))
    })
}

fn over_padding(bleed: Option<Bleed>) -> f32 {
    bleed.map_or(0.0, |bleed| bleed.pad.0 * 2.0)
}

/// One line in the middle of a box, `down` points below its center.
fn centered_line(down: f32, role: TextRole, color: Hsla, text: &'static str) -> Div {
    let line = div().absolute().left_0().right_0().top_0().bottom_0().mt(pt(down * 2.0));
    let line = line.flex().items_center().justify_center().whitespace_nowrap();
    line.role_text(role).text_color(color).child(text)
}

/// Icon in the middle of an empty box, `up` points above its center.
fn centered_icon(up: f32, glyph: &'static str, size: f32, color: Hsla) -> Div {
    let frame = div().absolute().inset_0().mb(pt(up * 2.0)).flex().items_center().justify_center();
    frame.text_color(color).child(icon(glyph, size).top_0())
}

/// Triangle of a play button, whose middle lies a little left of the center of the box.
pub(super) fn play_triangle(size: f32, shift: f32, color: Hsla) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let reach = (size * 0.38).max(3.5);
        let at = |x: f32, y: f32| bounds.center() + point(pt_px(x * reach + shift, window), pt_px(y * reach, window));
        let mut path = PathBuilder::fill();
        path.move_to(at(-0.55, -0.85));
        path.line_to(at(0.95, 0.0));
        path.line_to(at(-0.55, 0.85));
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    canvas(|_, _, _| (), paint).size_full()
}

/// Round face of a video, `side` points wide, which tells what a click on it does. `idle` is shown
/// for one that is not on this machine.
pub(super) fn video_disc(video: VideoState, side: f32, idle: AnyElement) -> Div {
    let ring = solid(tokens::DARK.primary_hover);
    let disc = div().relative().flex().flex_none().items_center().justify_center();
    let disc = disc.size(pt(side)).rounded(pt(side * 0.5)).text_color(white());
    let sign = |glyph| icon(glyph, side * 0.38).top_0();
    match video {
        VideoState::Idle => disc.child(idle),
        VideoState::Here => disc.child(play_triangle(side * 0.42, side * 0.04, white())),
        VideoState::Failed => disc.child(sign(lucide::REFRESH)),
        VideoState::Coming(Some(percent)) => {
            disc.child(progress_ring(percent, side, ring, white().opacity(0.27))).child(sign(lucide::X))
        }
        VideoState::Coming(None) => {
            let turning = div().absolute().inset_0().child(spinner("video-ring", side, ring));
            disc.child(turning).child(sign(lucide::X))
        }
    }
}

/// What a click on a video does, and how far it is, over its picture.
fn video_face(size: (f32, f32), video: VideoState) -> Div {
    let words = video.words().filter(|_| shows_video_words(size));
    let raised = if words.is_some() { VIDEO_WORDS_ROOM * 0.5 } else { 0.0 };
    let middle = size.1 * 0.5 - raised;
    let idle = play_triangle(VIDEO_DISC * 0.42, 2.0, white()).into_any_element();
    let disc = if video == VideoState::Failed && words.is_some() {
        let ink = solid(tokens::fixed::MAP_ATTRIBUTION_TEXT);
        let button =
            div().flex().items_center().gap(pt(4.0)).h(pt(34.0)).my(pt((VIDEO_DISC - 34.0) * 0.5)).px(pt(14.0));
        let button = button.rounded(pt(17.0)).bg(white()).text_color(ink).role_text(TextRole::Label).strong();
        button.child(icon(lucide::REFRESH, type_scale::size(TextRole::Label))).child(TRY_AGAIN)
    } else {
        video_disc(video, VIDEO_DISC, idle).bg(shade(150))
    };
    let row = || div().absolute().left_0().right_0().flex().justify_center();
    let words = words.map(|words| {
        let words = if video == VideoState::Here { format!("{} {words}", lucide::CHECK) } else { words };
        let pill = div().flex().items_center().h(pt(24.0)).px(pt(10.0)).rounded(pt(12.0)).bg(shade(180));
        let pill = pill.role_text(TextRole::Label).text_color(white()).whitespace_nowrap().child(written(words));
        row().top(pt(middle + VIDEO_WORDS_DROP - 12.0)).child(pill)
    });
    div().absolute().inset_0().child(row().top(pt(middle - VIDEO_DISC * 0.5)).child(disc)).children(words)
}

/// Round button over the corner of a photo or video, shown while the pointer is over it.
fn save_button(size: [f32; 2], act: ClickHandler) -> Stateful<Div> {
    const HINT: &str = "Tải về máy";
    let side = save_button_size(size);
    div()
        .id("save")
        .role(Role::Button)
        .aria_label(HINT)
        .absolute()
        .top(pt(6.0))
        .right(pt(6.0))
        .size(pt(side))
        .rounded(pt(side * 0.5))
        .flex()
        .items_center()
        .justify_center()
        .bg(shade(190))
        .text_color(white())
        .invisible()
        .group_hover(MEDIA, |style| style.visible())
        .hover(|style| style.bg(shade(240)))
        .cursor_pointer()
        // The click is not for the photo below.
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            act(event, window, cx);
        })
        .tooltip(|_, cx| tooltip::card(|_| HINT.into_any_element(), cx))
        .child(icon(lucide::DOWNLOAD, side * 0.55).top_0())
}

/// What can be drawn of a photo now.
enum Look {
    Ready(Arc<RenderImage>),
    /// The server only has a tiny picture left.
    Expired,
    Loading,
    /// It did not load and is asked for again soon.
    Retrying,
    Failed,
}

/// The photo of a message.
pub(super) struct Photo<'a> {
    msg: &'a ChatMessage,
    url: &'a str,
    key: String,
    look: Look,
}

impl<'a> Photo<'a> {
    pub fn of(msg: &'a ChatMessage, cx: &mut App) -> Option<Self> {
        let url = photo_effective_url(msg, |key| pictures::gave_up(key, cx))?;
        let key = thumb_cache_key(url);
        let look = match pictures::picture(key.clone(), url, cx) {
            Shown::Ready(image) if has_content(&image) || is_restored(url) => Look::Ready(image),
            Shown::Ready(_) => Look::Expired,
            Shown::Waiting => Look::Loading,
            Shown::Missing if pictures::gave_up(&key, cx) => Look::Failed,
            Shown::Missing => Look::Retrying,
        };
        Some(Self { msg, url, key, look })
    }

    /// The photo as the viewer shows it.
    fn viewed(&self, title: &str) -> MediaAsk {
        let msg = self.msg;
        MediaAsk::Look(GalleryPhoto {
            tex_key: self.key.clone(),
            thumb_url: self.url.to_owned(),
            full_url: photo_open_target(msg, self.url),
            title: title.to_owned(),
            sender: if msg.is_outgoing { "Bạn".to_owned() } else { msg.sender.clone() },
            time: msg.time.clone(),
        })
    }

    fn asks_again(&self, ink: &Ink) -> ClickHandler {
        ink.asks(MediaAsk::PictureAgain { key: self.key.clone(), url: self.url.to_owned() })
    }

    /// Sizes of the box and of the photo in it, for a photo between two widths.
    fn sizes(&self, narrowest: f32, widest: f32) -> ([f32; 2], [f32; 2]) {
        let source = match &self.look {
            Look::Ready(image) => Some(media_source_size(self.msg, Some(pixels(image))).unwrap_or([1.0; 2])),
            _ => media_source_size(self.msg, None),
        };
        match source {
            Some(source) => {
                let photo = photo_display_size(source, widest);
                (photo_frame_size(photo, narrowest, widest), photo)
            }
            None => {
                let empty = photo_placeholder_size(narrowest, widest);
                (empty, empty)
            }
        }
    }

    /// Width of the photo inside the padding of its bubble.
    pub fn width(&self, bleed: Option<Bleed>, widest: f32) -> f32 {
        if matches!(self.look, Look::Expired) {
            return photo_expired_width(widest);
        }
        let narrowest = if bleed.is_some() { PHOTO_MIN_BUBBLE_WIDTH } else { PHOTO_MIN_FRAME_WIDTH };
        let ([width, _], _) = self.sizes(narrowest, widest + over_padding(bleed));
        width - over_padding(bleed)
    }

    /// The photo in a bubble whose content is `width` wide.
    pub fn draw(self, width: f32, bleed: Option<Bleed>, ink: &Ink, window: &mut Window, cx: &mut App) -> Div {
        let msg = self.msg;
        if matches!(self.look, Look::Expired) {
            return self.expired(width, ink, window, cx);
        }
        let widest = width + over_padding(bleed);
        let narrowest = if bleed.is_some() { widest } else { PHOTO_MIN_FRAME_WIDTH };
        let (frame, photo) = self.sizes(narrowest, widest);
        let corners = photo_corners(bleed);
        let time_inside = photo_time_fits_inside(frame);
        let pal = ink.pal;

        let failed = matches!(self.look, Look::Failed);
        let restored = is_restored(self.url);
        let on_drive = ink.marks.is_on_drive(&msg.id);
        let hint = match self.look {
            Look::Ready(_) | Look::Expired => "Bấm để xem ảnh phóng to trong ứng dụng",
            Look::Loading => "Đang tải ảnh · Bấm để xem ảnh phóng to",
            Look::Retrying => "Nhấn để thử tải lại ngay",
            Look::Failed if restored => "Lưu tệp ảnh đã khôi phục",
            Look::Failed if on_drive => FROM_DRIVE,
            Look::Failed => "Ảnh lỗi hoặc đã hết hạn trên Zalo · Nhấn để thử tải lại",
        };
        let save = ink.saves(&photo_open_target(msg, self.url), photo_title(msg));
        let click = match self.look {
            Look::Retrying => self.asks_again(ink),
            Look::Failed if !restored => self.asks_again(ink),
            Look::Failed => save.clone(),
            _ => ink.asks(self.viewed(photo_title(msg))),
        };
        let inside: Vec<AnyElement> = match self.look {
            Look::Ready(thumb) => {
                let unit = pt_px(1.0, window) / gpui::px(1.0) * window.scale_factor();
                let need = photo.map(|side| side * unit);
                let small = (pixels(&thumb)[0] as f32) < need[0] * 0.5;
                let (picture, loading) = sharpest(msg, self.url, thumb, need, cx);
                let gap = [0, 1].map(|side| ((frame[side] - photo[side]) * 0.5).max(0.0).round());
                let inset = gap[0].max(gap[1]);
                let picture = rounded(img(picture), corners.map(|corner| (corner - inset).max(0.0)))
                    .absolute()
                    .left(pt(gap[0]))
                    .top(pt(gap[1]))
                    .w(pt(photo[0].min(frame[0])))
                    .h(pt(photo[1].min(frame[1])))
                    .object_fit(ObjectFit::Fill);
                let edge = rounded(div(), corners).absolute().inset_0().border(pt(1.0)).border_color(pal.border);
                let edge =
                    edge.group_hover(MEDIA, |style| style.bg(shade(88)).border(pt(1.6)).border_color(pal.primary));
                let news = (loading && small).then(|| corner_label("Đang tải ảnh nét…").into_any_element());
                let time =
                    (bleed.is_none() && time_inside).then(|| corner_time(msg)).flatten().map(Div::into_any_element);
                let save = save_button(frame, save);
                let back = (gap != [0.0; 2])
                    .then(|| rounded(div(), corners).absolute().inset_0().bg(palette(cx).bg_app).into_any_element());
                let layers = [back, Some(picture.into_any_element()), Some(edge.into_any_element()), news, time];
                layers.into_iter().flatten().chain([save.into_any_element()]).collect()
            }
            _ => {
                let up = if failed { 20.0 } else { 14.0 };
                let words = div().absolute().inset(pt(6.0)).overflow_hidden();
                let faded = ink.text.opacity(0.7);
                let words = match self.look {
                    Look::Failed if restored => {
                        words.child(centered_line(12.0, TextRole::Label, pal.link_text, "Lưu tệp ảnh đã khôi phục"))
                    }
                    Look::Failed => {
                        let (state, again) = if on_drive {
                            ("Ảnh nằm trên Google Drive", "Nhấn để tải về")
                        } else {
                            ("Ảnh không khả dụng hoặc đã hết hạn", "↻ Nhấn để thử tải lại")
                        };
                        words
                            .child(centered_line(10.0, TextRole::Label, ink.text.opacity(0.75), state))
                            .child(centered_line(29.0, TextRole::Caption, pal.link_text, again))
                    }
                    Look::Retrying => {
                        words.child(centered_line(20.0, TextRole::Label, faded, "Đang thử tải lại ảnh..."))
                    }
                    _ => words.child(centered_line(20.0, TextRole::Label, faded, PHOTO_LOADING)),
                };
                let edge = rounded(div(), corners).absolute().inset_0().bg(ink.text.opacity(0.05));
                let edge = edge
                    .border(pt(1.0))
                    .border_color(pal.border)
                    .group_hover(MEDIA, |style| style.bg(ink.text.opacity(0.09)).border_color(pal.primary));
                let glyph = centered_icon(up, lucide::IMAGE, 26.0, ink.text.opacity(0.45));
                vec![edge.into_any_element(), glyph.into_any_element(), words.into_any_element()]
            }
        };
        let box_view = Press::new("photo", hint)
            .tooltip(Some(hint.into()))
            .on_click(Some(click))
            .radius(if bleed.is_some() { 0.0 } else { 12.0 })
            .render(window, cx)
            .when(window.is_window_hovered(), |el| el.group(MEDIA))
            .w(pt(frame[0]))
            .h(pt(frame[1]))
            .children(inside);
        let below = (bleed.is_none() && !time_inside && !msg.time.is_empty()).then(|| {
            let line = div().flex().pt(pt(GAP)).whitespace_nowrap().role_text(TextRole::Caption);
            let line = line.text_color(pal.text_muted).when(msg.is_outgoing, |el| el.justify_end());
            let line = line.items_center().gap(pt(Receipt::GAP)).child(with_edited_mark(msg, msg.time.clone()));
            line.children(Receipt::of(msg).map(|mark| receipt(mark, mark.color_outside(pal))))
        });
        div().w_full().flex().flex_col().child(reach_out(box_view, bleed).self_start()).children(below)
    }

    /// Box that stands for a photo the server no longer has.
    fn expired(self, width: f32, ink: &Ink, window: &mut Window, cx: &mut App) -> Div {
        const HINT: &str = "Bấm để thử mở liên kết ảnh gốc";
        let card = Press::new("photo", HINT)
            .tooltip(Some(HINT.into()))
            .on_click(Some(opens(&photo_open_target(self.msg, self.url))))
            .radius(12.0)
            .render(window, cx)
            .flex_col()
            .w(pt(photo_expired_width(width)))
            .px(pt(15.0))
            .py(pt(13.0))
            .bg(ink.text.opacity(0.05))
            .border(pt(1.0))
            .border_color(ink.pal.border)
            .child(
                div()
                    .h(pt(28.0))
                    .flex()
                    .items_center()
                    .text_color(ink.text.opacity(0.4))
                    .child(icon(lucide::IMAGE, 22.0).top_0()),
            )
            .child(
                div()
                    .pt(pt(GAP + 4.0))
                    .role_text(TextRole::Label)
                    .text_color(ink.text.opacity(0.6))
                    .child("Ảnh đã hết hạn trên Zalo"),
            );
        div().w_full().flex().child(card)
    }
}

fn is_restored(url: &str) -> bool {
    url.starts_with("backup-media:")
}

/// The photo in more detail once it is loaded, and whether that is still on its way. `need`: pixels
/// the photo covers.
fn sharpest(
    msg: &ChatMessage,
    url: &str,
    thumb: Arc<RenderImage>,
    need: [f32; 2],
    cx: &mut App,
) -> (Arc<RenderImage>, bool) {
    let have = pixels(&thumb);
    let Some(url) = sharper_photo_url(msg, url, have, need, |key| pictures::gave_up(key, cx)) else {
        return (thumb, false);
    };
    match pictures::picture(thumb_cache_key(url), url, cx) {
        Shown::Ready(larger) if is_sharper(pixels(&larger), have) => (larger, false),
        Shown::Waiting => (thumb, true),
        _ => (thumb, false),
    }
}

fn corner_label(text: &'static str) -> Div {
    let label = div().absolute().left(pt(10.0)).top(pt(10.0)).px(pt(8.0)).py(pt(3.0)).rounded(pt(8.0));
    label.bg(shade(180)).text_color(white()).whitespace_nowrap().role_text(TextRole::Caption).child(text)
}

/// Send time over the corner of a photo without a bubble.
fn corner_time(msg: &ChatMessage) -> Option<Div> {
    if msg.time.is_empty() {
        return None;
    }
    let time = if msg.edited { format!("{} · đã sửa", msg.time) } else { msg.time.clone() };
    let label = div().absolute().right(pt(8.0)).bottom(pt(7.0)).px(pt(6.0)).py(pt(2.0)).min_h(pt(18.0));
    let label = label.flex().items_center().rounded(pt(8.0)).bg(shade(180)).text_color(white());
    let mark = Receipt::of(msg).map(|mark| {
        let color = if mark == Receipt::Read { solid(tokens::DARK.bubble_out_read) } else { white() };
        receipt(mark, color)
    });
    let label = label.gap(pt(Receipt::GAP)).whitespace_nowrap().role_text(TextRole::Caption);
    Some(label.child(time).children(mark))
}

/// Width of an album inside the padding of its bubble.
pub(super) fn album_width(count: usize, bleed: Option<Bleed>, widest: f32) -> f32 {
    album_rendered_width(count, widest + over_padding(bleed)) - over_padding(bleed)
}

/// Grid of square photos.
pub(super) fn album(
    mut photos: Vec<&ChatMessage>,
    width: f32,
    bleed: Option<Bleed>,
    ink: &Ink,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    album_order(&mut photos, |photo| photo);
    let side = album_tile(photos.len(), width + over_padding(bleed));
    let (columns, photos_sent) = (album_columns(photos.len()), photos.len());
    let last_drawn = photos.iter().rposition(|photo| photo_effective_url(photo, |_| false).is_some());
    let [top_left, top_right, ..] = photo_corners(bleed);
    let rows = photos.chunks(columns).enumerate().map(|(row, photos)| {
        let tiles = photos.iter().enumerate().filter_map(|(column, msg)| {
            let corners = match bleed {
                Some(_) if row == 0 && column == 0 => [top_left, 0.0, 0.0, 0.0],
                Some(_) if row == 0 && column + 1 == columns => [0.0, top_right, 0.0, 0.0],
                Some(_) => [0.0; 4],
                None => [6.0; 4],
            };
            let place = row * columns + column;
            let time = (bleed.is_none() && last_drawn == Some(place)).then(|| corner_time(msg)).flatten();
            let id = ("tile", place);
            let tile = window.with_id(id, |window| album_photo(msg, side, corners, ink, window, cx))?;
            Some(div().id(id).child(tile.children(time).children(ink.actions.mark(msg, photos_sent, true))))
        });
        let tiles: Vec<_> = tiles.collect();
        div().flex().gap(pt(ALBUM_GAP)).children(tiles)
    });
    let rows: Vec<_> = rows.collect();
    reach_out(div().flex().flex_none().flex_col().gap(pt(ALBUM_GAP)).children(rows), bleed)
}

fn album_photo(
    msg: &ChatMessage,
    side: f32,
    corners: [f32; 4],
    ink: &Ink,
    window: &mut Window,
    cx: &mut App,
) -> Option<Stateful<Div>> {
    let photo = Photo::of(msg, cx)?;
    let failed = matches!(photo.look, Look::Failed);
    let on_drive = ink.marks.is_on_drive(&msg.id);
    let hint = if failed && on_drive {
        FROM_DRIVE
    } else if failed {
        "Ảnh không khả dụng · Nhấn để thử tải lại"
    } else {
        "Bấm để xem ảnh phóng to trong ứng dụng"
    };
    let click = if failed { photo.asks_again(ink) } else { ink.asks(photo.viewed("Hình ảnh")) };
    let save = ink.saves(&photo_open_target(msg, photo.url), msg.link_title.as_deref().unwrap_or("Hình ảnh"));
    let tile = Press::new("photo", hint)
        .tooltip(Some(hint.into()))
        .on_click(Some(click))
        .radius(corners[0])
        .render(window, cx)
        .when(window.is_window_hovered(), |el| el.group(MEDIA))
        .size(pt(side));
    let ready = match photo.look {
        Look::Ready(thumb) => {
            let unit = pt_px(1.0, window) / gpui::px(1.0) * window.scale_factor();
            Some(sharpest(msg, photo.url, thumb, [side * unit; 2], cx).0)
        }
        Look::Expired | Look::Loading | Look::Retrying | Look::Failed => None,
    };
    let tile = match ready {
        Some(picture) => tile.child(rounded(img(picture), corners).absolute().size_full().object_fit(ObjectFit::Cover)),
        None => {
            let empty = rounded(div(), corners).absolute().inset_0().bg(ink.text.opacity(0.06));
            let up = if failed { 8.0 } else { 0.0 };
            let words = ink.text.opacity(0.65);
            tile.child(empty).child(centered_icon(up, lucide::IMAGE, 20.0, ink.text.opacity(0.4))).when(failed, |el| {
                let state = if on_drive { "Trên Drive" } else { "Lỗi ảnh" };
                el.child(centered_line(14.0, TextRole::Caption, words, state))
            })
        }
    };
    let edge = rounded(div(), corners).absolute().inset(pt(-0.8)).border(pt(1.6)).border_color(ink.pal.primary);
    let edge = edge.invisible().group_hover(MEDIA, |style| style.visible());
    Some(tile.child(edge).child(save_button([side; 2], save)))
}

/// Picture of an image file or a video.
struct Preview {
    /// Still loading when there is none.
    picture: Option<Arc<RenderImage>>,
    source: [f32; 2],
}

/// A file, video or voice message.
pub(super) struct FileCard<'a> {
    msg: &'a ChatMessage,
    kind: AttachmentKind,
    name: String,
    preview: Option<Preview>,
    /// Address of the picture of an image file.
    picture_url: Option<String>,
    /// The picture that came with the file did not load.
    thumb_failed: bool,
    /// Google can open the document.
    google: Option<CardCopy>,
}

impl<'a> FileCard<'a> {
    pub fn of(msg: &'a ChatMessage, kind: AttachmentKind, cx: &mut App) -> Self {
        let url = msg.link_url.as_deref().unwrap_or_default();
        let name = resolve_attachment_file_name(msg.link_title.as_deref(), strip_recall_prefix(&msg.text), url);
        let mut card = Self { msg, kind, name, preview: None, picture_url: None, thumb_failed: false, google: None };
        match kind {
            AttachmentKind::Image => card.load_image(cx),
            AttachmentKind::Video if msg.backup_media_ref.is_none() => card.load_video(cx),
            _ => {}
        }
        card
    }

    /// Offer to open a document with Google where that is possible.
    pub fn with_google(mut self, copies: &GoogleCopies) -> Self {
        self.google = if self.is_document() { copies.card(&self.msg.id, &self.name) } else { None };
        self
    }

    fn load_image(&mut self, cx: &mut App) {
        let restored = self.msg.backup_media_ref.as_deref();
        let restored = restored.filter(|url| !pictures::gave_up(&thumb_cache_key(url), cx));
        let Some(url) = restored.or_else(|| image_file_url(self.msg)) else { return };
        self.picture_url = Some(url.to_owned());
        let source = [4.0, 3.0];
        match pictures::picture(thumb_cache_key(url), url, cx) {
            Shown::Ready(image) if has_content(&image) || is_restored(url) => {
                self.preview = Some(Preview { picture: Some(image), source });
            }
            Shown::Waiting => self.preview = Some(Preview { picture: None, source }),
            Shown::Ready(_) | Shown::Missing => self.thumb_failed = true,
        }
    }

    fn load_video(&mut self, cx: &mut App) {
        let msg = self.msg;
        let preview = |shown: Shown| match shown {
            Shown::Ready(image) if has_content(&image) => {
                let source = media_source_size(msg, Some(pixels(&image)))?;
                Some(Preview { picture: Some(image), source })
            }
            Shown::Waiting => media_source_size(msg, None).map(|source| Preview { picture: None, source }),
            Shown::Ready(_) | Shown::Missing => None,
        };
        if let Some(url) = video_thumb_url(msg) {
            let shown = pictures::picture(thumb_cache_key(url), url, cx);
            let waiting = matches!(shown, Shown::Waiting);
            self.preview = preview(shown);
            if waiting || self.preview.is_some() {
                return;
            }
            self.thumb_failed = true;
        }
        if let Some(url) = msg.link_url.as_deref().filter(|url| is_web(url)) {
            self.preview = preview(pictures::video_frame(video_thumb_key(url), url, cx));
        }
    }

    fn preview_size(&self, widest: f32) -> Option<(f32, f32)> {
        let [width, height] = self.preview.as_ref()?.source;
        Some(match self.kind {
            AttachmentKind::Image => image_file_preview_size(widest),
            _ => compute_video_thumb_size(width as usize, height as usize, widest),
        })
    }

    /// Whether the card shows a name and buttons, below which it says where the file is.
    pub fn is_document(&self) -> bool {
        match self.kind {
            AttachmentKind::Image => self.preview.is_none(),
            AttachmentKind::Video | AttachmentKind::Voice | AttachmentKind::Audio => false,
            _ => self.msg.backup_media_ref.is_none(),
        }
    }

    /// Whether the card draws the send time beside the file type.
    pub fn holds_time(&self) -> bool {
        match self.kind {
            AttachmentKind::Video | AttachmentKind::Voice | AttachmentKind::Audio => false,
            AttachmentKind::Image => self.preview.is_none(),
            _ => self.msg.backup_media_ref.is_none(),
        }
    }

    pub fn width(&self, widest: f32, window: &Window) -> f32 {
        if let Some((width, _)) = self.preview_size(widest) {
            let least = if self.kind == AttachmentKind::Image { 212.0 } else { 0.0 };
            return width.max(least).min(widest);
        }
        if !self.thumb_failed && self.msg.link_thumb.as_deref().is_some_and(is_web) {
            return widest.min(260.0);
        }
        let title = self.msg.link_title.as_deref().filter(|title| !title.is_empty()).unwrap_or(&self.name);
        let text = measure(&truncate_chars(title, 110), 13.5, widest.min(340.0), window).longest + 58.0;
        let playable = matches!(self.kind, AttachmentKind::Video | AttachmentKind::Voice | AttachmentKind::Audio);
        let buttons = if playable { 0.0 } else { self.buttons_width(window) };
        let most = widest.min(buttons.max(380.0));
        text.max(180.0).max(buttons.max(280.0).min(most)).min(most).ceil()
    }

    pub fn draw(self, width: f32, time: Option<AnyElement>, ink: &Ink, window: &mut Window, cx: &mut App) -> Div {
        match self.kind {
            AttachmentKind::Image => match self.preview_size(width) {
                Some(size) => self.image(size, ink, window, cx),
                None => self.document(width, time, ink, window, cx),
            },
            _ if self.msg.backup_media_ref.is_some() => {
                let button = FormButton::plain("save-restored", format!("Lưu tệp đã khôi phục: {}", self.name));
                let url = self.msg.backup_media_ref.clone().unwrap_or_default();
                let save = match self.kind {
                    AttachmentKind::Video => ink.saves(&url, &self.name),
                    _ => ink.asks(MediaAsk::File(FileAsk::SaveAs { url, file_name: self.name.clone() })),
                };
                div().flex().child(button.small().on_click(move |event, window, cx| save(event, window, cx)))
            }
            AttachmentKind::Video => match self.preview_size(width) {
                Some(size) => self.video(size, ink, window, cx),
                None => self.plain_video(ink, window, cx),
            },
            AttachmentKind::Voice | AttachmentKind::Audio => self.voice(width, ink, window, cx),
            _ => self.document(width, time, ink, window, cx),
        }
    }

    /// The picture of the file, or the box it will fill.
    fn picture(&self, (width, height): (f32, f32), ink: &Ink) -> Div {
        let frame = div().relative().flex_none().w(pt(width)).h(pt(height)).rounded(pt(8.0));
        match self.preview.as_ref().and_then(|preview| preview.picture.clone()) {
            Some(picture) => {
                let fit = if self.kind == AttachmentKind::Image { ObjectFit::Cover } else { ObjectFit::Fill };
                frame.child(img(picture).size_full().rounded(pt(8.0)).object_fit(fit))
            }
            None => frame.bg(ink.text.opacity(0.06)).when(self.kind == AttachmentKind::Image, |el| {
                el.child(centered_icon(0.0, lucide::IMAGE, 22.0, ink.text.opacity(0.4)))
            }),
        }
    }

    fn image(self, size: (f32, f32), ink: &Ink, window: &mut Window, cx: &mut App) -> Div {
        const ZOOM: &str = "Phóng to ảnh";
        let view = self.picture_url.as_ref().map_or_else(
            || -> ClickHandler { Rc::new(|_, _, _| {}) },
            |url| {
                let msg = self.msg;
                let full = [msg.backup_media_ref.as_deref(), msg.link_url.as_deref()].into_iter().flatten().next();
                let full = full.filter(|full| !full.is_empty() && !full.to_ascii_lowercase().contains("/renewmedia"));
                ink.asks(MediaAsk::Look(GalleryPhoto {
                    tex_key: thumb_cache_key(url),
                    thumb_url: url.clone(),
                    full_url: full.unwrap_or(url).to_owned(),
                    title: self.name.clone(),
                    sender: msg.sender.clone(),
                    time: msg.time.clone(),
                }))
            },
        );
        let save_act = ink.saves(attachment_download_target(self.msg).unwrap_or_default(), &self.name);
        let edge = div().absolute().inset_0().rounded(pt(8.0)).border(pt(1.0)).border_color(ink.pal.border);
        let picture = Press::new("image", ZOOM)
            .tooltip(Some(ZOOM.into()))
            .on_click(Some(view.clone()))
            .radius(8.0)
            .render(window, cx)
            .child(self.picture(size, ink).child(edge));
        let open =
            CardButton { id: "open", glyph: None, label: "Mở", hint: "Xem ảnh phóng to trong ứng dụng" };
        let save = CardButton { id: "save", glyph: None, label: "Lưu về máy", hint: "Tải ảnh về máy" };
        let open = open.draw(true, view, ink.pal, window, cx).px_0().w(pt(54.0));
        let save = save.draw(false, save_act, ink.pal, window, cx).px_0().w(pt(88.0));
        let name = file_name(&self.name, 42, ink.words).truncate().role_text(TextRole::Label).text_color(ink.text);
        let meta = attachment_meta(AttachmentKind::Image, &self.name);
        let meta = div()
            .pt(pt(GAP))
            .role_text(TextRole::Caption)
            .text_color(ink.text.opacity(0.7))
            .child(ink.words.written(meta));
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(div().flex().justify_center().child(picture))
            .child(div().w_full().pt(pt(GAP + 6.0)).child(name))
            .child(meta)
            .child(div().flex().gap(pt(4.0)).pt(pt(GAP + 6.0)).child(open).child(save))
    }

    fn video(self, size: (f32, f32), ink: &Ink, window: &mut Window, cx: &mut App) -> Div {
        let hint = ink.video.hint();
        let url = self.msg.link_url.as_deref().unwrap_or_default();
        let save = ink.saves(url, video_title(self.msg, &self.name));
        let picture = Press::new("video", hint)
            .tooltip(Some(hint.into()))
            .on_click(ink.plays(url))
            .radius(8.0)
            .render(window, cx)
            .when(window.is_window_hovered(), |el| el.group(MEDIA))
            .child(self.picture(size, ink).child(video_face(size, ink.video)))
            .child(save_button([size.0, size.1], save));
        let title = truncate_chars(video_title(self.msg, &self.name), 60).into_owned();
        let line = div().w_full().pt(pt(GAP + 4.0)).role_text(TextRole::Label).text_color(ink.text);
        let title = line.child(ink.words.written(title));
        div().w_full().flex().flex_col().items_start().child(picture).child(title)
    }

    /// A video without a picture.
    fn plain_video(self, ink: &Ink, window: &mut Window, cx: &mut App) -> Div {
        let (glyph, kind) = attachment_kind_label(AttachmentKind::Video);
        let title = truncate_chars(video_title(self.msg, &self.name), 48).into_owned();
        let title = labelled(glyph, TextRole::Body).text_color(ink.text).child(ink.words.written(title).min_w_0());
        let hint = ink.video.line(kind);
        let play = ink.plays(self.msg.link_url.as_deref().unwrap_or_default());
        let play = Press::new("video", hint.clone()).on_click(play).render(window, cx);
        let play = play.self_start().mt(pt(GAP + 2.0)).role_text(TextRole::Label).text_color(ink.pal.link_text);
        div().w_full().flex().flex_col().child(title).child(play.child(ink.words.linked(hint)))
    }

    fn voice(self, width: f32, ink: &Ink, window: &mut Window, cx: &mut App) -> Div {
        const HINT: &str = "Bấm để nghe tin nhắn thoại";
        let listen = self.msg.voice_playback_url().map(|url| {
            let (file_name, msg_id) = (self.name.clone(), self.msg.id.clone());
            ink.asks(MediaAsk::File(FileAsk::Play { url, file_name, msg_id }))
        });
        let pal = ink.pal;
        let (glyph, kind) = attachment_kind_label(self.kind);
        let play = Press::new("play", HINT)
            .tooltip(Some(HINT.into()))
            .on_click(listen)
            .radius(17.0)
            .render(window, cx)
            .size(pt(34.0))
            .bg(pal.primary)
            .border(pt(1.0))
            .border_color(palette(cx).border)
            .child(play_triangle(15.0, 1.5, pal.primary_fg));
        let across = voice_wave_width(width);
        let bars = voice_bars(&self.msg.id, across).into_iter().enumerate().map(|(place, height)| {
            let bar = div().absolute().left(pt(place as f32 * 5.0 + 0.25)).top(pt((16.0 - height) * 0.5));
            bar.w(pt(2.5)).h(pt(height)).rounded(pt(1.0)).bg(pal.primary)
        });
        let wave = div().relative().w(pt(across)).h(pt(16.0)).children(bars);
        let length = div().text_color(ink.text.opacity(0.75)).child(ink.words.written(voice_duration(self.msg)));
        let words = div()
            .flex()
            .flex_col()
            .gap(pt(GAP))
            .role_text(TextRole::Label)
            .child(labelled(glyph, TextRole::Label).text_color(ink.text).child(ink.words.written(kind)))
            .child(wave)
            .child(length);
        div().w_full().flex().items_start().gap(pt(8.0)).child(play).child(words)
    }

    fn buttons(&self) -> Vec<CardButton> {
        let button = |id, glyph, label, hint| CardButton { id, glyph: Some(glyph), label, hint };
        let mut buttons = vec![
            button("open", lucide::EXTERNAL_LINK, "Mở", "Mở bản có trên máy, chưa có thì lấy từ mạng"),
            button("save", lucide::DOWNLOAD, "Lưu về máy", "Chọn nơi lưu, tải về rồi mở thư mục"),
        ];
        if previewable_ext(&self.name) {
            buttons.push(button("preview", lucide::EYE, "Xem trước", "Xem trước trang tài liệu ngay trong app"));
        }
        let folder = "Mở thư mục chứa tập tin (chưa có trên máy thì chọn nơi lưu trước)";
        buttons.push(button("folder", lucide::FOLDER_OPEN, "Mở thư mục", folder));
        buttons
    }

    /// Width that keeps every button on one row.
    fn buttons_width(&self, window: &Window) -> f32 {
        let buttons = self.buttons();
        let widths = buttons.iter().map(|button| button.width(window) + 1.0);
        let arrow = if self.google.is_some() { ARROW } else { 0.0 };
        (widths.sum::<f32>() + arrow + (buttons.len() - 1) as f32 * GAP).ceil()
    }

    fn document(self, width: f32, time: Option<AnyElement>, ink: &Ink, window: &mut Window, cx: &mut App) -> Div {
        let pal = ink.pal;
        let (letters, color) = attachment_badge(self.kind);
        let (glyph, _) = attachment_kind_label(self.kind);
        // Its edge keeps the blue of a document apart from the bubble of the user.
        let badge = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(pt(40.0))
            .rounded(pt(8.0))
            .bg(solid(color))
            .text_color(white())
            .role_text(TextRole::Label)
            .strong()
            .when(self.msg.is_outgoing, |el| el.border(pt(1.0)).border_color(white().opacity(0.45)));
        let badge = match letters {
            Some(letters) => badge.child(letters),
            None => badge.child(icon(glyph, 20.0).top_0()),
        };
        let name = file_name(&self.name, 50, ink.words)
            .self_start()
            .max_w_full()
            .role_text(TextRole::Body)
            .text_color(ink.text);
        let folder = ink.saved.as_deref().and_then(Path::parent);
        let about = folder.map_or_else(
            || attachment_meta(self.kind, &self.name),
            |folder| format!("{} Đã lưu · {}", lucide::CHECK, folder.display()),
        );
        let kind = ink.words.written(about);
        let kind = kind.flex_1().truncate().role_text(TextRole::Caption).text_color(ink.text.opacity(0.7));
        let place = ink.saved.as_ref().map(|path| SharedString::from(path.display().to_string()));
        let kind = match place {
            Some(place) => {
                tooltip::attach(kind.id("saved-place"), "saved-place".into(), place, window, cx).into_any_element()
            }
            None => kind.into_any_element(),
        };
        let line = div().flex().items_center().gap(pt(8.0)).role_text(TextRole::Body).child(kind).children(time);
        let words = div().flex_1().min_w_0().flex().flex_col().gap(pt(2.0)).child(name).child(line);
        let address = self.msg.link_url.as_deref().unwrap_or_default();
        let renewed = address.to_ascii_lowercase().contains("/renewmedia");
        let target = attachment_download_target(self.msg).unwrap_or_default().to_owned();
        let file = |id: &str| {
            let file_name = self.name.clone();
            Some(match id {
                "open" => {
                    let away = match address {
                        address if ink.marks.is_on_drive(&self.msg.id) => Away::Drive(address.to_owned()),
                        "" if !target.is_empty() => Away::Download(target.clone()),
                        address if renewed => Away::Download(address.to_owned()),
                        address => Away::Link(address.to_owned()),
                    };
                    FileAsk::Open { url: target.clone(), msg_id: self.msg.id.clone(), file_name, away }
                }
                _ if target.is_empty() => return None,
                "save" => FileAsk::SaveAs { url: target.clone(), file_name },
                _ => FileAsk::Reveal { url: target.clone(), msg_id: self.msg.id.clone(), file_name, is_media: false },
            })
        };
        let can_load = ink.preview.can_load();
        let buttons = self.buttons().into_iter().filter(|button| can_load || button.id != "preview").map(|button| {
            let first = button.id == "open";
            let act = match button.id {
                "preview" => ink.asks(MediaAsk::Preview {
                    msg_id: self.msg.id.clone(),
                    url: target.clone(),
                    file_name: self.name.clone(),
                }),
                id => file(id).map_or_else(
                    || Rc::new(|_: &_, _: &mut _, _: &mut _| {}) as ClickHandler,
                    |ask| ink.asks(MediaAsk::File(ask)),
                ),
            };
            let google = self.google.as_ref().filter(|_| first);
            let here = act.clone();
            let button = button.draw(first, act, pal, window, cx);
            let Some(google) = google else { return button.into_any_element() };
            let document = Document { msg_id: self.msg.id.clone(), file_name: self.name.clone() };
            let there = ink.asks(MediaAsk::Google(GoogleAsk::Open(document)));
            let arrow = open_with(google, CardButton::colors(true, pal), here, there);
            div().flex().flex_none().child(button.rounded_r(pt(0.0))).child(arrow).into_any_element()
        });
        let buttons: Vec<_> = buttons.collect();
        let preview = self.preview(width, ink, window, cx);
        let state = ink.state.as_ref();
        let state = state.map(|state| {
            card_line(state, (pal, self.msg.is_outgoing), |action| ink.asks(MediaAsk::Drive(action)), window, cx)
        });
        let document = || Document { msg_id: self.msg.id.clone(), file_name: self.name.clone() };
        let at_google = self.google.as_ref().and_then(|copy| copy.line(&document()));
        let at_google = at_google.map(|line| {
            copy_line(line, (pal, self.msg.is_outgoing), |ask| ink.asks(MediaAsk::Google(ask)), window, cx)
        });
        div()
            .w_full()
            .flex()
            .flex_col()
            .pb(pt(GAP + 4.0))
            .child(div().flex().items_start().gap(pt(10.0)).child(badge).child(words))
            .child(div().flex().flex_wrap().gap(pt(GAP)).pt(pt(GAP + 8.0)).children(buttons))
            .children(preview)
            .children(state)
            .children(at_google)
    }

    /// What is below the buttons of a document whose preview was asked for.
    fn preview(&self, width: f32, ink: &Ink, window: &mut Window, cx: &mut App) -> Option<Div> {
        let pal = ink.pal;
        let below = |gap: f32| div().w_full().flex().flex_col().items_start().gap(pt(gap + GAP)).pt(pt(gap + GAP));
        let open = ink.asks(MediaAsk::Document { msg_id: self.msg.id.clone(), file_name: self.name.clone() });
        let button = |hint: &'static str, open: ClickHandler| {
            let button = FormButton::raised("open-document", OPEN_VIEWER).role(TextRole::Label).tooltip(hint);
            button.width(92.0).height(26.0).on_click(move |event, window, cx| open(event, window, cx))
        };
        Some(match ink.preview {
            CardPreview::None => return None,
            CardPreview::Page(picture, pages) => {
                let size = first_page_size(width, pixels(picture));
                let name = format!("docthumb_{}", self.msg.id);
                let picture = pictures::fit(name, picture.clone(), size.0.max(size.1), window, cx);
                let label = div().absolute().right(pt(6.0)).bottom(pt(6.0)).w(pt(72.0)).h(pt(18.0)).rounded(pt(6.0));
                let label = label.flex().items_center().justify_center().whitespace_nowrap().bg(shade(200));
                let label = label.role_text(TextRole::Caption).text_color(white()).child(first_page_label(pages));
                let edge = div().absolute().inset_0().rounded(pt(8.0)).border(pt(1.0)).border_color(pal.border);
                let page = Press::new("document-page", OPEN_PAGE_HINT)
                    .tooltip(Some(OPEN_PAGE_HINT.into()))
                    .on_click(Some(open.clone()))
                    .radius(8.0)
                    .render(window, cx)
                    .w(pt(size.0))
                    .h(pt(size.1))
                    .bg(white())
                    .child(img(picture).size_full().rounded(pt(8.0)).object_fit(ObjectFit::Fill))
                    .child(edge)
                    .child(label);
                below(6.0).child(page).child(button(OPEN_PAGES_HINT, open))
            }
            CardPreview::Text(snippet) => {
                let text = (!snippet.trim().is_empty()).then(|| {
                    let frame = div().w_full().px(pt(9.0)).py(pt(7.0)).rounded(pt(8.0)).bg(pal.bg_input);
                    let frame = frame.border(pt(1.0)).border_color(pal.border);
                    let text = ink.words.written(snippet.to_owned()).role_text(TextRole::Label);
                    frame.child(text.text_color(ink.text.opacity(0.8)))
                });
                below(4.0).children(text).child(button(OPEN_TEXT_HINT, open))
            }
            CardPreview::Loading => {
                let row = div().flex().items_center().gap(pt(8.0)).role_text(TextRole::Label);
                let row =
                    row.text_color(ink.text.opacity(0.7)).child(spinner("document-loading", SPINNER, pal.text_primary));
                below(4.0).child(row.child(document_viewer::LOADING))
            }
            CardPreview::Failed(why) => {
                let why = ink.words.written(format!("Lỗi: {why}")).w_full();
                below(4.0).child(why.role_text(TextRole::Label).text_color(pal.danger_text))
            }
        })
    }
}

/// Icon before the words that are added to the row.
fn labelled(glyph: &'static str, role: TextRole) -> Div {
    let size = type_scale::size(role);
    div().flex().items_start().gap(pt(size * 0.6)).role_text(role).child(icon(glyph, size).mt(pt(2.0)))
}

/// Name of a file, whole in the hint.
fn file_name(name: &str, longest: usize, words: &MessageTexts) -> Stateful<Div> {
    let whole: SharedString = name.to_owned().into();
    words.written(truncate_chars(name, longest).into_owned()).id("file-name").min_w_0().tooltip(move |_, cx| {
        let whole = whole.clone();
        tooltip::card(move |_| div().max_w(pt(420.0)).child(whole.clone()).into_any_element(), cx)
    })
}

/// Button in a file card.
struct CardButton {
    id: &'static str,
    glyph: Option<&'static str>,
    label: &'static str,
    hint: &'static str,
}

impl CardButton {
    const PAD: f32 = 8.0;
    /// Between the icon and the label, in widths of the icon.
    const APART: f32 = 0.3;

    fn width(&self, window: &Window) -> f32 {
        let size = type_scale::size(TextRole::Label);
        let glyph = if self.glyph.is_some() { size * (1.0 + Self::APART) } else { 0.0 };
        text_width(self.label.to_owned(), size, window).ceil() + glyph + 2.0 * Self::PAD
    }

    /// Of its words, its ground and its edge.
    fn colors(primary: bool, pal: &Palette) -> (Hsla, Hsla, Hsla) {
        if primary {
            (pal.primary_hover, soft_tint(pal, pal.primary), soft_stroke(pal, pal.primary))
        } else {
            (pal.text_primary, pal.bg_elevated, pal.border)
        }
    }

    fn draw(self, primary: bool, act: ClickHandler, pal: &Palette, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let (color, fill, edge) = Self::colors(primary, pal);
        let size = type_scale::size(TextRole::Label);
        Press::new(self.id, self.hint)
            .tooltip(Some(self.hint.into()))
            .on_click(Some(act))
            .radius(8.0)
            .render(window, cx)
            .justify_center()
            .h(pt(28.0))
            .px(pt(Self::PAD - 1.0))
            .gap(pt(size * Self::APART))
            .whitespace_nowrap()
            .role_text(TextRole::Label)
            .text_color(color)
            .bg(fill)
            .border(pt(1.0))
            .border_color(edge)
            .children(self.glyph.map(|glyph| icon(glyph, size)))
            .child(self.label)
    }
}
