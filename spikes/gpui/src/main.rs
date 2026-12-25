//! GPUI feasibility spike: multi-line input with IME, custom title bar, hide/restore of the
//! native window, and extra windows. Not product code.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use gpui_kit::component::button::*;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::*;
use gpui_kit::*;
use std::time::Duration;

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

#[cfg(not(target_os = "windows"))]
fn native_handle(_: &Window) -> Option<isize> {
    None
}

/// Show or hide the top-level window the way the app's tray code does.
#[cfg(target_os = "windows")]
fn set_native_visible(handle: isize, visible: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE, SW_SHOW};
    // SAFETY: `handle` comes from the live GPUI window; Win32 rejects a stale one.
    unsafe {
        ShowWindow(handle as _, if visible { SW_SHOW } else { SW_HIDE });
    }
}

#[cfg(not(target_os = "windows"))]
fn set_native_visible(_: isize, _: bool) {}

fn hide_for_three_seconds(window: &Window, cx: &mut App) {
    let Some(handle) = native_handle(window) else {
        return;
    };
    cx.spawn(async move |cx| {
        set_native_visible(handle, false);
        cx.background_executor().timer(Duration::from_secs(3)).await;
        set_native_visible(handle, true);
    })
    .detach();
}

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
                            .child(Button::new("hide").primary().label("Ẩn cửa sổ 3 giây").on_click(
                                |_, window, cx| hide_for_three_seconds(window, cx),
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
