//! GPUI feasibility spike: multi-line input with IME, custom title bar, the app's
//! real tray code, and extra windows. Not product code.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use gpui_kit::component::button::*;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::*;
use gpui_kit::*;

/// The shipping tray module, compiled unchanged against the `eframe` shim.
#[cfg(target_os = "windows")]
#[allow(dead_code)]
#[path = "../../../src/gui/windows_tray.rs"]
mod windows_tray;

/// Stubs for what the tray module takes from the app.
#[allow(dead_code)]
struct ChatMessage;

#[allow(dead_code)]
#[derive(Default)]
struct TrayMessageAlerts;

#[allow(dead_code)]
impl TrayMessageAlerts {
    fn record(&mut self, _: &str, _: &str, _: &[ChatMessage], _: &str, _: i64) -> bool {
        false
    }
}

#[allow(dead_code)]
mod clock {
    pub fn normalize_ts_ms(ts: i64) -> i64 {
        ts
    }
}

#[allow(dead_code)]
mod login {
    pub fn unix_now() -> i64 {
        0
    }
}

struct Spike {
    input: Entity<TextareaState>,
}

/// Secondary window content (call window / corner notification stand-in).
struct Extra {
    text: &'static str,
}

impl Render for Extra {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .v_flex()
            .size_full()
            .gap_2()
            .p_4()
            .bg(rgb(0xFFFFFF))
            .text_color(rgb(0x1D1D1F))
            .child(self.text)
            .child(
                Button::new("close-extra")
                    .label("Đóng")
                    .on_click(|_, window, _| window.remove_window()),
            )
    }
}

fn open_extra(kind: WindowKind, text: &'static str, cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(360.), px(160.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        kind,
        ..Default::default()
    };
    gpui_kit::open_window(options, cx, move |_, cx| cx.new(|_| Extra { text })).detach();
}

#[cfg(target_os = "windows")]
fn native_handle(window: &Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

/// Park the window with the app's own tray code, then restore it when the icon is clicked.
#[cfg(target_os = "windows")]
fn park_in_tray(window: &Window, cx: &mut App) {
    let Some(handle) = native_handle(window) else {
        return;
    };
    cx.spawn(async move |cx| {
        let (wake, woken) = async_channel::unbounded();
        let waker = eframe::egui::Context::new(move || {
            let _ = wake.try_send(());
        });
        // Win32 calls stay outside any GPUI update: they re-enter GPUI's window procedure.
        let Ok(tray) = windows_tray::Tray::new(&waker, handle as usize) else {
            return;
        };
        let _ = tray.notify("Bản thử GPUI đang chạy dưới khay hệ thống");
        while woken.recv().await.is_ok() {
            match tray.take_action() {
                Some(windows_tray::Action::Open) => {
                    tray.restore_window();
                    return;
                }
                Some(windows_tray::Action::Quit) => {
                    let _ = cx.update(|cx| cx.quit());
                    return;
                }
                Some(windows_tray::Action::ExplorerRestarted) => {
                    tray.register();
                }
                None => {}
            }
        }
    })
    .detach();
}

#[cfg(not(target_os = "windows"))]
fn park_in_tray(_: &Window, _: &mut App) {}

fn caption_button(id: &'static str, glyph: &'static str, area: WindowControlArea) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .w(px(46.))
        .h_full()
        .hover(|style| style.bg(rgb(0xD9DDE4)))
        .window_control_area(area)
        .child(glyph)
}

impl Render for Spike {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chars = self.input.read(cx).value().chars().count();
        div()
            .v_flex()
            .size_full()
            .bg(rgb(0xECEEF2))
            .text_color(rgb(0x1D1D1F))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(36.))
                    .border_b_1()
                    .border_color(rgb(0xD9DDE4))
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .flex()
                            .items_center()
                            .px_3()
                            .window_control_area(WindowControlArea::Drag)
                            .child("1807zalo · bản thử GPUI"),
                    )
                    .child(caption_button("min", "–", WindowControlArea::Min))
                    .child(caption_button("max", "□", WindowControlArea::Max))
                    .child(caption_button("close", "×", WindowControlArea::Close)),
            )
            .child(
                div()
                    .v_flex()
                    .gap_3()
                    .p_4()
                    .child("Dấu tiếng Việt: ắ ằ ẳ ẵ ặ ữ ự ỹ ỵ · CJK: 你好 こんにちは 안녕 · Emoji: 😀 ❤️ 👨‍👩‍👧 🇻🇳")
                    .child("Gõ thử bằng Unikey/EVKey (Telex, VNI), cả nhiều dòng:")
                    .child(Textarea::new(&self.input))
                    .child(format!("Số ký tự đã nhận: {chars}"))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(Button::new("hide").primary().label("Thu xuống tray").on_click(
                                |_, window, cx| park_in_tray(window, cx),
                            ))
                            .child(Button::new("normal").label("Mở cửa sổ phụ").on_click(
                                |_, _, cx| open_extra(WindowKind::Normal, "Cửa sổ phụ (như cửa sổ cuộc gọi)", cx),
                            ))
                            .child(Button::new("popup").label("Mở popup").on_click(
                                |_, _, cx| open_extra(WindowKind::PopUp, "Popup luôn nổi (như thông báo góc)", cx),
                            )),
                    ),
            )
    }
}

fn main() {
    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);
        let bounds = Bounds::centered(None, size(px(1020.), px(700.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(480.), px(360.))),
            titlebar: Some(TitlebarOptions {
                title: Some("1807zalo GPUI".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 8));
            cx.new(|cx| {
                cx.observe(&input, |_, _, cx| cx.notify()).detach();
                Spike { input }
            })
        })
        .detach();
    });
}
