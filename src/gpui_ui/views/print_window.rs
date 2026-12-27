//! The window that prints a photo. What it knows is in [`crate::app_core::model::print_work`],
//! its words and the page it lays out in [`crate::ui_core::print_window`].

use std::sync::Arc;

use gpui::{
    div, px, size, AnyWindowHandle, App, AppContext, Bounds, Context, Div, Entity, EventEmitter, FocusHandle,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, RenderImage, ScrollHandle, Stateful, Styled,
    Task, TitlebarOptions, Window, WindowBounds, WindowDecorations, WindowOptions,
};
use gpui_component::Root;

use super::lock::LockView;
use super::print_stage::stage;
use crate::app_core::app_icon::APP_ICON_PNG;
use crate::app_core::events::GuiEvent;
use crate::app_core::model::downloads::Told;
use crate::app_core::model::print_work::{self, Came, PreviewKey, PrintAsk, PrintWork};
use crate::app_core::settings::AppSettings;
use crate::app_core::worker::send_command;
use crate::gpui_ui::components::paint::{spinner, SPINNER};
use crate::gpui_ui::components::popup::menu_has_focus;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::main_window;
use crate::gpui_ui::pictures::drawable;
use crate::gpui_ui::scrolling::{self, Scrolling};
use crate::gpui_ui::shell::watch_pointer;
use crate::gpui_ui::shortcuts::Quit;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, transparent, view_size, zoom};
use crate::image_print::apply_image_transforms;
use crate::ui_core::lucide;
use crate::ui_core::print_window as words;
use crate::ui_core::type_scale::TextRole;

const APP_ID: &str = "1807zalo";
/// Height of the buttons under the settings.
const BUTTON: f32 = 34.0;

/// Something the shell does for the window.
pub enum PrintEvent {
    Closed,
    Told(Told),
}

pub struct PrintView {
    pub(super) work: PrintWork,
    settings: Entity<AppSettings>,
    /// Hears that the app is in use.
    lock: Entity<LockView>,
    /// The preview that is drawn, already turned and colored.
    pub(super) picture: Option<(PreviewKey, Arc<RenderImage>)>,
    /// The next one is being made.
    making: Option<(PreviewKey, Task<()>)>,
    window: Option<AnyWindowHandle>,
    closed: bool,
    /// Has the focus while no control does.
    focus: FocusHandle,
    pub(super) scroll: ScrollHandle,
    scrolling: Entity<Scrolling>,
}

impl EventEmitter<PrintEvent> for PrintView {}

impl PrintView {
    /// Open the window for the photo of `ask`.
    pub fn open(ask: PrintAsk, settings: Entity<AppSettings>, lock: Entity<LockView>, cx: &mut App) -> Entity<Self> {
        let view = cx.new(|cx| Self {
            work: PrintWork::open(ask, &settings.read(cx).print_options, send_command),
            scrolling: Scrolling::new(settings.clone(), cx),
            settings,
            lock,
            picture: None,
            making: None,
            window: None,
            closed: false,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        });
        open_window(view.clone(), cx);
        view
    }

    /// Print another photo in the same window.
    pub fn show(&mut self, ask: PrintAsk, cx: &mut Context<Self>) {
        self.work = PrintWork::open(ask, &self.settings.read(cx).print_options, send_command);
        if let Some(window) = self.window {
            let title = words::window_title(self.work.title());
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, _| {
                    window.set_window_title(&title);
                    window.activate_window();
                });
            });
        }
        cx.notify();
    }

    pub fn work(&self) -> &PrintWork {
        &self.work
    }

    /// `None` while it is being opened.
    pub fn window(&self) -> Option<AnyWindowHandle> {
        self.window
    }

    /// Whether the preview shows the photo as it is turned and colored now.
    pub fn is_drawn(&self) -> bool {
        self.picture.as_ref().is_some_and(|(key, _)| *key == self.work.preview_key())
    }

    pub fn came(&mut self, event: GuiEvent, cx: &mut Context<Self>) {
        let Came { closes, told } = print_work::came(Some(&mut self.work), event);
        if let Some(told) = told {
            cx.emit(PrintEvent::Told(told));
        }
        if closes {
            self.close(cx);
        }
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.closed, true) {
            return;
        }
        if let Some(window) = self.window.take() {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, _| window.remove_window());
            });
        }
        cx.emit(PrintEvent::Closed);
    }

    /// Hide the window with the main one, or show it again. One that is still opening stays.
    pub fn show_window(&mut self, visible: bool, cx: &mut Context<Self>) {
        if let Some(window) = self.window {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, cx| main_window::show_beside(visible, window, cx));
            });
        }
    }

    /// Something the user did to the state.
    pub(super) fn on_work(cx: &Context<Self>, change: impl Fn(&mut PrintWork) + 'static) -> ClickHandler {
        std::rc::Rc::new(cx.listener(move |view, _, _, cx| {
            change(&mut view.work);
            cx.notify();
        }))
    }

    /// Look for printers and load the photo again.
    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        let options = self.work.options.clone();
        self.settings.update(cx, |settings, _| settings.print_options = options);
        self.work.load(send_command);
        cx.notify();
    }

    fn print(&mut self, cx: &mut Context<Self>) {
        if self.work.can_print() {
            self.work.print(send_command);
            self.keep_options(cx);
        }
    }

    fn export(&mut self, cx: &mut Context<Self>) {
        let folder = self.settings.read(cx).download_dir.clone();
        self.work.export(folder, send_command);
        self.keep_options(cx);
    }

    /// Start with these options the next time.
    fn keep_options(&self, cx: &mut Context<Self>) {
        let options = self.work.options.clone();
        self.settings.update(cx, |settings, _| {
            settings.print_options = options;
            settings.save();
        });
        cx.notify();
    }

    /// Enter prints only while no control has the focus: that control takes the key itself.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if menu_has_focus(window) {
            return;
        }
        let can_turn = self.work.can_edit();
        match event.keystroke.key.as_str() {
            "escape" if !self.work.is_busy() => self.close(cx),
            "enter" if self.focus.is_focused(window) => self.print(cx),
            "[" if can_turn => self.work.options.rotate_ccw(),
            "]" | "r" if can_turn => self.work.options.rotate_cw(),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Have the preview made as the photo is turned and colored now, away from the window's thread.
    fn follow_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(photo) = &self.work.photo else {
            self.making = None;
            return self.replace_picture(None, window, cx);
        };
        let key = self.work.preview_key();
        if self.is_drawn() {
            self.making = None;
            return;
        }
        if self.making.as_ref().is_some_and(|(made, _)| *made == key) {
            return;
        }
        let (preview, options) = (photo.preview.clone(), self.work.options.clone());
        let made = cx.background_spawn(async move { drawable(apply_image_transforms(&preview, &options)) });
        let task = cx.spawn_in(window, async move |view, cx| {
            let picture = made.await;
            let _ = view.update_in(cx, |view, window, cx| {
                view.replace_picture(Some((key, picture)), window, cx);
                cx.notify();
            });
        });
        self.making = Some((key, task));
    }

    fn replace_picture(
        &mut self,
        picture: Option<(PreviewKey, Arc<RenderImage>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((_, before)) = std::mem::replace(&mut self.picture, picture) {
            cx.drop_image(before, Some(window));
        }
    }

    /// What goes on, and the buttons.
    fn footer(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let work = &self.work;
        let status = work.is_busy().then(|| {
            let text = if work.printing { words::PRINTING } else { words::EXPORTING };
            let text = div().role_text(TextRole::Label).text_color(pal.text_secondary).child(text);
            let turning = spinner("print-status", SPINNER, pal.text_primary);
            div().flex().items_center().gap(pt(8.0)).mb(pt(14.0)).child(turning).child(text)
        });
        let (can_export, can_print) = (work.can_export(), work.can_print());
        let save = match work.exporting {
            true => (None, "Đang lưu…"),
            false => (Some(lucide::DOWNLOAD), "Lưu PNG"),
        };
        let print = match work.printing {
            true => (None, "Đang in…"),
            false => (Some(lucide::PRINTER), "In ảnh"),
        };
        let raised = |button: Stateful<Div>| button.bg(pal.bg_elevated).border_color(pal.border);
        let save = Press::new("print-save", save.1)
            .enabled(can_export)
            .tooltip(Some(words::SAVE_HINT.into()))
            .on_click(Some(std::rc::Rc::new(cx.listener(|view, _, _, cx| view.export(cx)))))
            .labelled(save, 92.0, window, cx);
        let save = raised(save).text_color(if can_export { pal.text_primary } else { pal.text_muted });
        let cancel = Press::new("print-cancel", "Hủy")
            .enabled(!work.is_busy())
            .on_click(Some(std::rc::Rc::new(cx.listener(|view, _, _, cx| view.close(cx)))))
            .labelled((None, "Hủy"), 66.0, window, cx);
        let cancel = raised(cancel).text_color(pal.text_primary);
        let print = Press::new("print-go", print.1)
            .enabled(can_print)
            .on_click(Some(std::rc::Rc::new(cx.listener(|view, _, _, cx| view.print(cx)))))
            .labelled(print, 104.0, window, cx)
            .border_color(transparent())
            .bg(if can_print { pal.primary } else { pal.primary.opacity(0.45) })
            .text_color(pal.primary_fg);
        let buttons = div().flex().items_center().gap(pt(8.0)).child(save).child(div().flex_1());
        div()
            .flex()
            .flex_col()
            .flex_none()
            .relative()
            .px(pt(16.0))
            .py(pt(12.0))
            .child(div().absolute().top_0().left_0().right_0().h(pt(1.0)).bg(pal.border))
            .children(status)
            .child(buttons.child(cancel).child(print))
    }
}

impl Press {
    /// A button of the footer with this icon and text.
    fn labelled(
        self,
        (glyph, text): (Option<&'static str>, &'static str),
        width: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        self.radius(8.0)
            .fade_disabled()
            .render(window, cx)
            .justify_center()
            .min_w(pt(width))
            .h(pt(BUTTON))
            .px(pt(9.0))
            .gap(pt(3.4))
            .border(pt(1.0))
            .role_text(TextRole::Label)
            .whitespace_nowrap()
            .children(glyph.map(|glyph| icon(glyph, 12.0).mt(pt(2.0))))
            .child(text)
    }
}

impl Render for PrintView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_preview(window, cx);
        let pal = palette(cx);
        let sidebar = div()
            .flex()
            .flex_col()
            .flex_none()
            .h_full()
            .w(pt(words::sidebar_width(view_size(window).0)))
            .relative()
            .bg(pal.bg_sidebar)
            .child(self.settings_pane(window, cx))
            .child(self.footer(window, cx))
            .child(div().absolute().top_0().bottom_0().left_0().w(pt(1.0)).bg(pal.border));
        let stage = stage(self, window, cx);
        div()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(|view, _, _, cx| view.lock.update(cx, |lock, cx| lock.note_activity(cx))))
            .on_key_down(cx.listener(Self::on_key))
            .on_action(quit_elsewhere)
            .flex()
            .size_full()
            .bg(pal.bg_chat_canvas)
            .child(scrolling::follow(self.scrolling.clone()))
            .child(stage)
            .child(sidebar)
            .child(watch_pointer(self.lock.clone()))
    }
}

/// The app is quit from its main window, which asks about unsaved work.
fn quit_elsewhere(_: &Quit, _: &mut Window, _: &mut App) {}

fn open_window(view: Entity<PrintView>, cx: &mut App) {
    let scaled = |(width, height): (f32, f32)| size(px(width * zoom(cx)), px(height * zoom(cx)));
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(words::window_title(view.read(cx).work.title()).into()),
            ..TitlebarOptions::default()
        }),
        window_decorations: Some(WindowDecorations::Server),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, scaled(words::SIZE), cx))),
        window_min_size: Some(scaled(words::LEAST_SIZE)),
        app_id: Some(APP_ID.into()),
        icon: image::load_from_memory(APP_ICON_PNG).ok().map(|icon| Arc::new(icon.into_rgba8())),
        ..WindowOptions::default()
    };
    let shown = view.clone();
    let opened = cx.open_window(options, move |window, cx| {
        shown.update(cx, |view, cx| {
            view.focus.focus(window, cx);
            cx.on_focus_lost(window, |view, window, cx| view.focus.focus(window, cx)).detach();
        });
        let closing = shown.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = closing.update(cx, |view, cx| {
                view.window = None;
                view.close(cx);
            });
            true
        });
        cx.new(|cx| Root::new(shown, window, cx))
    });
    cx.spawn(async move |cx| {
        let window = match opened.await {
            Ok(window) => AnyWindowHandle::from(window),
            Err(error) => {
                crate::logger::log_error("gpui::print_window", &format!("{error:#}"));
                return view.update(cx, |view, cx| {
                    cx.emit(PrintEvent::Told(Told::Failed("Không mở được cửa sổ in ảnh.".to_owned())));
                    view.close(cx);
                });
            }
        };
        let title = view.update(cx, |view, _| {
            view.window = (!view.closed).then_some(window);
            (!view.closed).then(|| words::window_title(view.work.title()))
        });
        let _ = window.update(cx, |_, window, _| match title {
            Some(title) => window.set_window_title(&title),
            None => window.remove_window(),
        });
    })
    .detach();
}
