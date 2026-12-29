//! The line below a call that plays its recording.

use std::rc::Rc;

use gpui::{div, App, Context, Div, Entity, IntoElement, ParentElement, SharedString, Styled, Window};

use super::message_media::play_triangle;
use super::selected_text::MessageTexts;
use super::workspace::Workspace;
use crate::call_card::CallCardView;
use crate::call_library::{clock, CallLine};
use crate::chat::{ChatMessage, Thread};
use crate::clock::normalize_ts_ms;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::components::slider::Slider;
use crate::gpui_ui::recordings::{CallAudio, HearAsk, Heard, Recordings};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

const BUTTON: f32 = 34.0;
const SMALL: f32 = 28.0;
const SPEED: f32 = 36.0;
const SPACE: f32 = 8.0;
/// Room the slider keeps for its knob at both ends.
const KNOB: f32 = 7.0;
/// Below this width the player only plays.
const ROOMY: f32 = 230.0;
/// An arrow key moves this far.
const STEP_MS: f32 = 5000.0;

type AskHandler = Rc<dyn Fn(HearAsk, &mut App)>;

impl Workspace {
    /// What the card of the call in `msg` has below it.
    pub(super) fn call_audio(
        &self,
        card: &CallCardView,
        msg: &ChatMessage,
        thread: &Thread,
        cx: &App,
    ) -> Option<CallAudio> {
        let ts_ms = normalize_ts_ms(msg.ts);
        let line = CallLine { thread_id: &thread.id, thread_name: &thread.name, ts_ms, card };
        self.recordings.read(cx).of(&line)
    }

    /// Do what a click on such a line asks for.
    pub(super) fn hears(cx: &Context<Self>) -> AskHandler {
        let view = cx.entity();
        Rc::new(move |ask, cx| {
            view.update(cx, |view, cx| view.recordings.update(cx, |recordings, cx| recordings.ask(ask, cx)));
        })
    }

    /// The recording that is heard stops: a call comes, or what it belongs to is no longer shown.
    pub fn silence_recordings(&mut self, cx: &mut Context<Self>) {
        self.recordings.update(cx, |recordings, cx| recordings.pause(cx));
    }

    /// Which calls of the account have a recording, and the one that is heard.
    pub fn recordings(&self) -> &Entity<Recordings> {
        &self.recordings
    }
}

/// The line about the recording of a call, `width` points wide.
pub(super) fn call_player(
    audio: &CallAudio,
    width: f32,
    ask: &AskHandler,
    texts: &MessageTexts,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let pal = palette(cx);
    let line = div().w_full().mt(pt(10.0)).pt(pt(10.0)).border_t(pt(1.0)).border_color(pal.border);
    let line = line.flex().items_center().gap(pt(SPACE)).role_text(TextRole::Label).text_color(pal.text_secondary);
    match audio {
        CallAudio::Saving => line.child(icon(lucide::MIC, 14.0)).child(texts.written("Đang lưu ghi âm…")),
        CallAudio::Gone => {
            line.child(icon(lucide::MIC_OFF, 14.0)).child(texts.written("File ghi âm không còn trên máy"))
        }
        CallAudio::Here(heard) => line.children(controls(heard, width, ask, texts, window, cx)),
    }
}

fn controls(
    heard: &Heard,
    width: f32,
    ask: &AskHandler,
    texts: &MessageTexts,
    window: &mut Window,
    cx: &mut App,
) -> Vec<gpui::AnyElement> {
    let pal = palette(cx);
    let asks = |wanted: HearAsk| -> Option<ClickHandler> {
        let ask = ask.clone();
        Some(Rc::new(move |_, _, cx| ask(wanted.clone(), cx)))
    };
    let hint = if heard.playing { "Tạm dừng" } else { "Nghe lại cuộc gọi" };
    let play = Press::new("hear", hint)
        .tooltip(Some(hint.into()))
        .on_click(asks(HearAsk::Toggle(heard.path.clone())))
        .radius(BUTTON * 0.5)
        .render(window, cx)
        .flex_none()
        .justify_center()
        .size(pt(BUTTON))
        .bg(pal.primary);
    let play = if heard.playing {
        let bar = || div().w(pt(4.0)).h(pt(12.0)).rounded(pt(1.0)).bg(pal.primary_fg);
        play.gap(pt(3.0)).child(bar()).child(bar())
    } else {
        play.child(play_triangle(15.0, 1.5, pal.primary_fg))
    };

    let roomy = width >= ROOMY;
    let beside = if roomy { SPEED + SMALL + 2.0 * SPACE } else { 0.0 };
    let room = (width - BUTTON - SPACE - beside).max(60.0);
    let length = heard.length_ms.max(1) as f32;
    let (path, seek) = (heard.path.clone(), ask.clone());
    // Its focus and place are kept by this name, so every recording needs its own.
    let id = SharedString::from(format!("heard-{}", heard.path.display()));
    let bar = Slider::new(id, "Vị trí nghe", heard.at_ms as f32 / length, move |part, _, cx| {
        seek(HearAsk::Seek(path.clone(), part), cx);
    });
    let time = format!("{} / {}", clock(heard.at_ms), clock(heard.length_ms));
    let place = div()
        .flex_none()
        .w(pt(room))
        .flex()
        .flex_col()
        .child(bar.step(STEP_MS / length).room(room).on_card())
        .child(div().pl(pt(KNOB)).whitespace_nowrap().child(texts.written(time)));
    let mut parts = vec![play.into_any_element(), place.into_any_element()];
    if roomy {
        let speed = format!("{}×", heard.speed).replace('.', ",");
        let faster = Press::new("speed", format!("Tốc độ nghe {speed}"))
            .tooltip(Some("Đổi tốc độ nghe".into()))
            .on_click(asks(HearAsk::Faster))
            .radius(8.0)
            .render(window, cx);
        let faster = faster.flex_none().justify_center().w(pt(SPEED)).h(pt(SMALL)).strong().child(speed);
        let folder = Press::new("recording-folder", "Mở thư mục chứa file ghi âm")
            .tooltip(Some("Mở thư mục chứa file ghi âm".into()))
            .on_click(asks(HearAsk::Reveal(heard.path.clone())))
            .radius(8.0)
            .render(window, cx);
        let folder = folder.flex_none().justify_center().size(pt(SMALL)).child(icon(lucide::FOLDER_OPEN, 15.0).top_0());
        parts.extend([faster.into_any_element(), folder.into_any_element()]);
    }
    parts
}
