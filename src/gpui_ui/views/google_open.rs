//! Documents of conversations opened with Google Docs, Sheets and Slides: the arrow beside "Mở", the
//! line below the buttons and the questions before a copy goes up.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, ClickEvent, Context, Div, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, Styled, Window,
};
use gpui_component::popover::Popover;
use gpui_component::Selectable;

use super::backup_work::progress_bar;
use super::drive_work::{line_button, line_frame, status_words, tone_color, ButtonLook};
use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::model::backup_page::{with_drive, Job};
use crate::app_core::model::drive_files::Tone;
use crate::app_core::model::google_copies::{
    CardCopy, CopyLine, GoogleAsk, GoogleCopies, Next, Question, BUSY, CHOOSE, NO_QUESTION, OPEN_HERE, OPEN_HERE_ABOUT,
    SIGN_IN,
};
use crate::app_core::worker::{send_command, WorkerCmd};
use crate::chat::ChatMessage;
use crate::gpui_ui::components::check_box::faint_check_box;
use crate::gpui_ui::components::dialog::{Dialog, DialogChoice};
use crate::gpui_ui::components::menu::MenuItem;
use crate::gpui_ui::components::popup::popover;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::components::tooltip;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{pt, Palette};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::{self, TextRole};

/// Width of the arrow beside "Mở".
pub(super) const ARROW: f32 = 24.0;
const MENU_WIDTH: f32 = 290.0;

/// The documents opened with Google, and the question about the first one.
#[derive(Default)]
pub struct GoogleWork {
    pub(super) copies: GoogleCopies,
    /// The message asked about; another conversation may be on screen once the user has answered.
    asked: Option<ChatMessage>,
    focus: Option<FocusHandle>,
}

/// The arrow half of "Mở", in the colors of its bubble.
#[derive(IntoElement)]
struct Arrow {
    colors: (gpui::Hsla, gpui::Hsla, gpui::Hsla),
    open: bool,
}

impl Selectable for Arrow {
    fn selected(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for Arrow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (color, fill, edge) = self.colors;
        Press::new("open-with-arrow", CHOOSE)
            .tooltip((!self.open).then(|| CHOOSE.into()))
            .radius(8.0)
            .expanded(self.open)
            .render(window, cx)
            .rounded_l(pt(0.0))
            .justify_center()
            .w(pt(ARROW))
            .h(pt(28.0))
            .text_color(color)
            .bg(fill)
            .border(pt(1.0))
            .border_l(pt(0.0))
            .border_color(edge)
            .child(icon(lucide::CHEVRON_DOWN, 14.0))
    }
}

/// The arrow with its menu: `here` opens the document as "Mở" does, `there` with Google. `colors`:
/// of its icon, its ground and its edge.
pub(super) fn open_with(
    copy: &CardCopy,
    colors: (gpui::Hsla, gpui::Hsla, gpui::Hsla),
    here: ClickHandler,
    there: ClickHandler,
) -> Popover {
    let ((name, about), idle) = (copy.choice(), copy.is_idle());
    popover("open-with", Arrow { colors, open: false }, MENU_WIDTH, move |close, _, _| {
        let then = |act: &ClickHandler| {
            let (close, act) = (close.clone(), act.clone());
            move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
                close(window, cx);
                act(event, window, cx);
            }
        };
        let machine = MenuItem::new("open-here", OPEN_HERE).icon(lucide::EXTERNAL_LINK).about(OPEN_HERE_ABOUT);
        let google = MenuItem::new("open-google", name.clone()).icon(lucide::GLOBE).about(about).enabled(idle);
        vec![
            machine.on_click(then(&here)).into_any_element(),
            google.on_click(then(&there)).into_any_element(),
        ]
    })
}

/// The line about the copy, below the buttons of its card. `pal`: the colors of the bubble.
pub(super) fn copy_line(
    line: CopyLine,
    (pal, outgoing): (&Palette, bool),
    act: impl Fn(GoogleAsk) -> ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let hint = SharedString::from(line.text.clone());
    // Why it failed is read in full, the rest is short.
    let failed = line.tone == Tone::Warning;
    let words = if failed {
        warning(line.glyph, line.text, pal).into_any_element()
    } else {
        let words = status_words(line.glyph, line.text, line.tone, pal).flex_1().id("google-line");
        tooltip::attach(words, "google-line".into(), hint, window, cx).into_any_element()
    };
    let buttons: Vec<_> = line
        .buttons
        .into_iter()
        .map(|(name, main, ask)| {
            let look = match ask {
                GoogleAsk::Stop(_) => ButtonLook::Plain,
                _ if main => ButtonLook::Main,
                _ => ButtonLook::Quiet,
            };
            line_button((name, name), look, (pal, outgoing), act(ask), window, cx).child(name)
        })
        .collect();
    let row = div().flex().items_center().gap(pt(6.0)).min_h(pt(28.0)).child(words).children(buttons);
    let track = line.percent.map(|percent| {
        let bar = progress_bar(f32::from(percent) / 100.0, cx);
        div().w_full().pt(pt(6.0)).child(bar)
    });
    line_frame(row, pal).children(track)
}

fn warning(glyph: &'static str, words: String, pal: &Palette) -> Div {
    let mark = icon(glyph, type_scale::size(TextRole::Caption)).flex_none().mt(pt(2.0));
    let line = div().flex().flex_1().min_w_0().items_start().gap(pt(4.0)).role_text(TextRole::Caption);
    line.text_color(tone_color(Tone::Warning, pal)).child(mark).child(div().flex_1().min_w_0().child(words))
}

impl Workspace {
    /// Learn whether Google can be used, and which documents are there.
    pub(super) fn follow_google(&mut self) {
        let connected = self.saved_backup().is_ok_and(|view| view.drive_email.is_some());
        let usable = !self.stored_only && (connected || with_drive());
        let reporter = self.reporter();
        self.google.copies.follow(usable, connected, &reporter);
    }

    /// Whether the user is asked before a document goes to Google.
    pub fn asks_about_google(&self) -> bool {
        self.google.copies.question().is_some()
    }

    /// Do what the card of a document asks for.
    pub fn google_asked(&mut self, ask: GoogleAsk, cx: &mut Context<Self>) {
        if let GoogleAsk::Open(document) | GoogleAsk::Connect(document) = &ask {
            let thread = self.data.selected();
            let msg = thread.and_then(|thread| thread.messages.iter().find(|msg| msg.id == document.msg_id));
            self.google.asked = msg.cloned();
        }
        let (unasked, reporter) = (self.settings.read(cx).google_docs_unasked, self.reporter());
        let next = self.google.copies.ask(ask, unasked, &reporter);
        self.go_on_with_google(next, cx);
    }

    /// Signing in to Google ended.
    pub(super) fn google_connected(&mut self, done: bool, cx: &mut Context<Self>) {
        let unasked = self.settings.read(cx).google_docs_unasked;
        let next = self.google.copies.connected(done, unasked);
        self.go_on_with_google(next, cx);
    }

    fn go_on_with_google(&mut self, next: Option<Next>, cx: &mut Context<Self>) {
        match next {
            Some(Next::Open(document, transfer)) => {
                let msg = self.google.asked.take().filter(|msg| msg.id == document.msg_id);
                let sent = msg.is_some_and(|msg| {
                    send_command(WorkerCmd::OpenWithGoogle { origin: self.stamp(), msg: Box::new(msg), transfer })
                });
                if !sent {
                    self.google.copies.not_started(&document.msg_id);
                }
            }
            Some(Next::Connect) => {
                let told = if self.start_job(Job::connect_drive(false), cx) {
                    WorkspaceEvent::Told(SIGN_IN.to_owned())
                } else {
                    self.google.copies.connected(false, false);
                    WorkspaceEvent::Failed(BUSY.to_owned())
                };
                cx.emit(told);
            }
            None => {}
        }
        cx.notify();
    }

    /// The question before a document goes to Google.
    pub(super) fn google_question(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some((question, document)) = self.google.copies.question() else {
            self.google.focus = None;
            return None;
        };
        let (title, body, yes, no) = question.texts(&document.file_name);
        let focus = self.google.focus.get_or_insert_with(|| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            focus
        });
        let focus = focus.clone();
        let answer = cx.listener(|view, choice: &DialogChoice, _, cx| view.answer_google(*choice, cx));
        let dialog = Dialog::new(&focus, title, body, yes, no, move |choice, window, cx| answer(&choice, window, cx));
        let quiet = (question == Question::Upload).then(|| {
            let tick = Rc::new(cx.listener(|view, _: &ClickEvent, _, cx| {
                view.google.copies.quiet = !view.google.copies.quiet;
                cx.notify();
            }));
            faint_check_box("google-quiet", NO_QUESTION, self.google.copies.quiet, tick, window, cx)
        });
        Some(dialog.when_some(quiet, Dialog::choice).into_any_element())
    }

    fn answer_google(&mut self, choice: DialogChoice, cx: &mut Context<Self>) {
        let yes = choice == DialogChoice::Confirm;
        if yes && self.google.copies.quiet {
            self.settings.update(cx, |settings, cx| {
                settings.google_docs_unasked = true;
                settings.save();
                cx.notify();
            });
        }
        let next = self.google.copies.answer(yes);
        self.go_on_with_google(next, cx);
    }
}
