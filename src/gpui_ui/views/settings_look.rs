//! Page of the settings window for colors, type and motion.

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, Context, Div, Hsla, InteractiveElement, IntoElement, ParentElement, Styled, Window};
use gpui_component::ActiveTheme;

use super::settings::{SettingsEvent, SettingsWindow};
use super::settings_rows::{act, button, caption, card, divider, label, line, pill, ring, rows, titled, LINE, ROW_GAP};
use crate::app_core::model::feed::is_on;
use crate::app_core::model::settings_page::{
    font_choice, font_choices, is_animation_speed, is_text_size, reset_appearance, sample_inks, CustomColor, Slider,
    Switch, ANIMATION_SPEEDS, TEXT_SIZES, THEME_MODES,
};
use crate::app_core::sticker_packs::export_custom_stickers_template;
use crate::gpui_ui::components::color_button::ColorButton;
use crate::gpui_ui::components::paint::check_box;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::components::select::Select;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, see_through, solid, white};
use crate::ui_core::appearance::{ConversationDensity, ThemeStyle};
use crate::ui_core::lucide;
use crate::ui_core::palette::{format_hex_color, ThemePalette};
use crate::ui_core::tokens::{self, fixed};
use crate::ui_core::type_scale::TextRole;

const FEED: &str = "Tường nhà / Nhật ký bạn bè";

impl SettingsWindow {
    pub(super) fn appearance(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let about_mode = "Chọn chủ đề Sáng, Tối hoặc tự động theo hệ điều hành";
        let about_type = "Tối ưu hóa hiển thị ký tự tiếng Việt và tỷ lệ giao diện";
        let about_files = "Tùy biến giao diện qua tệp chủ đề hoặc nạp thêm bộ nhãn dán ngoài";
        let modes = self.modes(window, cx);
        let modes = self.section("Chế độ hiển thị", Some(about_mode), modes, cx);
        let about_style = "Giữ giao diện quen thuộc hoặc dùng bảng màu có chiều sâu";
        let styles = self.styles(window, cx);
        let kind = self.typeface(window, cx);
        let motion = self.motion(window, cx);
        let colors = self.colors(window, cx);
        let wallpaper = rows([self.switch(Switch::AvatarWallpaper, cx)], cx);
        let feed = self.feed(window, cx);
        let sections = [
            div().flex().flex_col().gap(pt(ROW_GAP)).child(feed).child(modes),
            self.section("Kiểu giao diện", Some(about_style), styles, cx),
            self.section("Phông chữ & Kích thước hiển thị", Some(about_type), kind, cx),
            self.section("Hiệu ứng chuyển động", None, motion, cx),
            self.section("Tùy biến màu sắc giao diện & Tin nhắn", None, colors, cx),
            self.section("Hình nền trò chuyện", None, wallpaper, cx),
            self.section("Chủ đề & Bộ nhãn dán tùy chỉnh", Some(about_files), Self::files(cx), cx),
        ];
        sections.map(IntoElement::into_any_element).into()
    }

    fn feed(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let on = is_on(self.settings.read(cx), &self.uin);
        let change = cx.listener(move |view, _, _, cx| {
            let uin = view.uin.clone();
            view.change(cx, |settings| {
                settings.feed_enabled_by_uin.insert(uin, !on);
            });
            if on {
                cx.emit(SettingsEvent::FeedOff);
            }
        });
        let row = Press::new("feed", FEED)
            .toggle(gpui::accesskit::Role::CheckBox, on)
            .radius(6.0)
            .on_click(Some(std::rc::Rc::new(change)))
            .render(window, cx)
            .self_start()
            .gap(pt(5.0))
            .min_h(pt(LINE))
            .child(self.anchor(FEED))
            .child(check_box(on, &pal))
            .child(div().role_text(TextRole::Body).child(FEED));
        let about = caption("Chỉ tải khi mở Nhật ký. Áp dụng cho tài khoản này.", cx).text_color(pal.text_secondary);
        card(cx).gap(pt(ROW_GAP)).child(row).child(about)
    }

    fn modes(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let width = ((self.card - 28.0) / 3.0).clamp(84.0, 148.0);
        let gap = if width < 112.0 { 8.0 } else { 14.0 };
        let stored = self.settings.read(cx).theme_mode.clone();
        let samples = THEME_MODES.map(|(mode, name)| {
            let chosen = stored == mode;
            let edge = if chosen { 1.8 } else { 1.0 };
            let part = |width: f32, height: f32| div().absolute().w(pt(width)).h(pt(height)).rounded(pt(4.0));
            let bubble = if mode == "light" { fixed::PREVIEW_LIGHT_BUBBLE } else { fixed::PREVIEW_DARK_BUBBLE };
            let half = div().absolute().top_0().bottom_0().left_0().w(gpui::relative(0.5));
            let half = half.rounded_l(pt(7.0)).bg(solid(fixed::PREVIEW_LIGHT_SURFACE));
            let sample = div()
                .relative()
                .w_full()
                .h(pt(84.0))
                .rounded(pt(8.0))
                .border(pt(edge))
                .border_color(if chosen { pal.primary } else { pal.border })
                .when(!chosen, |el| el.group_hover(mode, |style| style.border_color(pal.text_secondary)))
                .bg(if mode == "light" { white() } else { solid(fixed::PREVIEW_DARK_SURFACE) })
                .when(mode == "system", |el| el.child(half))
                .child(part(10.0, 10.0).rounded(pt(5.0)).left(pt(13.0 - edge)).top(pt(17.0 - edge)).bg(pal.primary))
                .child(part(58.0, 20.0).left(pt(28.0 - edge)).top(pt(15.0 - edge)).bg(solid(bubble)))
                .child(part(42.0, 16.0).right(pt(10.0 - edge)).bottom(pt(10.0 - edge)).bg(pal.primary));
            let ink = if chosen { pal.primary } else { pal.text_primary };
            let text = label(name).text_color(ink).when(chosen, |el| el.strong());
            let start = pt(width * 0.5 - 34.75);
            let text = div()
                .flex()
                .items_center()
                .w_full()
                .h(pt(20.0))
                .pl(start)
                .gap(pt(5.5))
                .child(ring(chosen, 7.0, cx))
                .child(text);
            let pick = cx.listener(move |view, _, _, cx| {
                view.change(cx, |settings| settings.theme_mode = mode.to_owned());
                view.save(cx);
                cx.emit(SettingsEvent::Mode);
            });
            Press::new(mode, name)
                .toggle(gpui::accesskit::Role::RadioButton, chosen)
                .radius(8.0)
                .on_click(Some(std::rc::Rc::new(pick)))
                .render(window, cx)
                .group(mode)
                .flex_col()
                .w(pt(width))
                .h(pt(117.0))
                .gap(pt(12.0))
                .child(sample)
                .child(text)
        });
        card(cx).child(div().flex().flex_wrap().justify_center().gap(pt(gap)).children(samples))
    }

    /// The styles, each drawn in its own colors of the mode in use.
    fn styles(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let width = ((self.card - 14.0) / 2.0).clamp(84.0, 229.0);
        let stored = self.settings.read(cx).theme_style;
        let samples = ThemeStyle::ALL.map(|style| {
            let chosen = stored == style;
            let edge = if chosen { 1.8 } else { 1.0 };
            let own = tokens::styled(pal.is_dark, style);
            let name = style.label();
            let key = if style == ThemeStyle::Depth { "style-depth" } else { "style-classic" };
            let line = |width: f32| div().w(gpui::relative(width)).h(pt(6.0)).rounded(pt(4.0));
            let column = || div().flex().flex_col().h_full().gap(pt(6.0)).p(pt(8.0));
            let divided = |el: Div| el.border_r(pt(1.0)).border_color(solid(own.border));
            let nav = divided(column()).w(gpui::relative(0.2)).bg(solid(own.bg_app));
            let nav = nav.children([1.0, 0.7, 0.85].map(|part| line(part).bg(solid(own.text_muted)).opacity(0.5)));
            let row = |fill| div().w_full().h(pt(18.0)).rounded(pt(4.0)).bg(solid(fill));
            let list = divided(column()).w(gpui::relative(0.3)).bg(solid(own.bg_sidebar));
            let list = list.child(row(own.primary)).child(row(own.bg_hover)).child(row(own.bg_hover));
            let bubble = |fill| div().w(gpui::relative(0.6)).h(pt(16.0)).rounded(pt(8.0)).bg(solid(fill));
            let canvas = solid(own.bg_chat_canvas);
            let canvas = if style == ThemeStyle::Depth { solid(own.bg_app).blend(canvas.opacity(0.5)) } else { canvas };
            let chat = column().flex_1().min_w_0().bg(canvas);
            let chat = chat.child(bubble(own.bubble_in_bg)).child(bubble(own.bubble_out_bg).self_end());
            let sample = div()
                .flex()
                .w_full()
                .h(pt(84.0))
                .rounded(pt(8.0))
                .overflow_hidden()
                .border(pt(edge))
                .border_color(if chosen { pal.primary } else { pal.border })
                .when(!chosen, |el| el.group_hover(key, |el| el.border_color(pal.text_secondary)))
                .child(nav)
                .child(list)
                .child(chat);
            let ink = if chosen { pal.primary_text } else { pal.text_primary };
            let title = label(name).text_color(ink).when(chosen, |el| el.strong());
            let text = div().flex().items_center().justify_center().w_full().h(pt(20.0)).gap(pt(5.5));
            let pick = cx.listener(move |view, _, _, cx| {
                view.change(cx, |settings| settings.theme_style = style);
                view.save(cx);
                cx.emit(SettingsEvent::Look);
                view.told(format!("Đã chuyển sang kiểu {name}"), cx);
            });
            Press::new(key, name)
                .toggle(gpui::accesskit::Role::RadioButton, chosen)
                .radius(8.0)
                .on_click(Some(std::rc::Rc::new(pick)))
                .render(window, cx)
                .group(key)
                .flex_col()
                .w(pt(width))
                .h(pt(117.0))
                .gap(pt(12.0))
                .child(sample)
                .child(text.child(ring(chosen, 7.0, cx)).child(title))
        });
        card(cx).child(div().flex().flex_wrap().justify_center().gap(pt(14.0)).children(samples))
    }

    fn typeface(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let fonts = font_choices();
        let settings = self.settings.read(cx);
        let (font, density) = (font_choice(settings), settings.conversation_density);
        let sizes = TEXT_SIZES.map(|(name, size)| (name, size, is_text_size(settings, size)));
        let chosen = fonts.iter().position(|(key, _)| *key == font).unwrap_or_default();
        let (keys, names): (Vec<_>, Vec<_>) = fonts.into_iter().unzip();
        let title = "Phông chữ hiển thị";
        let pick = act(cx, move |view: &mut Self, index: usize, _, cx| {
            let Some(key) = keys.get(index) else { return };
            view.change(cx, |settings| settings.font_family = (*key).to_owned());
            cx.emit(SettingsEvent::Look);
        });
        let list = Select::new("font", title, names, chosen, 218.0_f32.min(self.card), pick).filled();
        let font = line(titled(title, "Hỗ trợ đầy đủ dấu tiếng Việt", cx), list).relative().child(self.anchor(title));
        let pills = |pills: Vec<AnyElement>| div().flex().flex_wrap().gap(pt(6.0)).children(pills);
        let sizes = sizes.map(|(name, size, chosen)| {
            let pick = cx.listener(move |view, _, _, cx| {
                view.change(cx, |settings| settings.font_scale = size);
                cx.emit(SettingsEvent::Look);
            });
            pill(name, chosen, None, pick, window, cx).into_any_element()
        });
        let title = "Thu phóng giao diện";
        let about = "Điều chỉnh kích thước chữ và biểu tượng";
        let sizes = line(titled(title, about, cx), pills(sizes.into())).relative().child(self.anchor(title));
        let slider = self.slider(Slider::TextSize, true, cx);
        let sizes = div().flex().flex_col().gap(pt(12.0)).child(sizes).child(slider);
        let levels = ConversationDensity::ALL.map(|level| {
            let pick = cx.listener(move |view, _, _, cx| {
                view.change(cx, |settings| settings.conversation_density = level);
            });
            pill(level.label(), density == level, Some(level.description()), pick, window, cx).into_any_element()
        });
        let title = "Mật độ hội thoại";
        let levels = line(titled(title, density.description(), cx), pills(levels.into()));
        let levels = levels.relative().child(self.anchor(title));
        rows([font, sizes, levels].map(IntoElement::into_any_element), cx)
    }

    fn motion(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let settings = self.settings.read(cx);
        let on = settings.animations_enabled;
        let speeds = ANIMATION_SPEEDS.map(|(name, speed)| (name, speed, is_animation_speed(settings, speed)));
        let speeds = speeds.map(|(name, speed, chosen)| {
            let pick = cx.listener(move |view, _, _, cx| {
                if view.settings.read(cx).animations_enabled {
                    view.change(cx, |settings| settings.animation_speed = speed);
                    cx.emit(SettingsEvent::Look);
                }
            });
            pill(name, chosen, None, pick, window, cx).into_any_element()
        });
        let title = "Mức tốc độ nhanh";
        let speeds = div().flex().flex_wrap().gap(pt(6.0)).children(speeds);
        let speeds = line(label(title).text_color(pal.text_secondary), speeds).relative().child(self.anchor(title));
        let slider = self.slider(Slider::AnimationSpeed, on, cx);
        let speeds = div().flex().flex_col().gap(pt(12.0)).child(speeds).child(slider);
        let speeds = speeds.when(!on, |el| el.opacity(0.5));
        rows([self.switch(Switch::Animations, cx), speeds.into_any_element()], cx)
    }

    /// Color in use for `color`.
    fn color(&self, color: CustomColor, cx: &Context<Self>) -> Hsla {
        color.custom(self.settings.read(cx)).map_or_else(|| color.of(&palette(cx)), see_through)
    }

    fn colors(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let part = |title: &'static str| {
            let text = label(title).text_color(pal.text_secondary).pb(pt(12.0)).relative();
            text.child(self.anchor(title))
        };
        let mut swatches = div().flex().flex_wrap().gap_x(pt(8.0)).gap_y(pt(6.0));
        for (name, hex, ink) in fixed::ACCENT_SWATCHES {
            let chosen = self.settings.read(cx).custom_primary_color.as_deref() == Some(hex);
            let pick = cx.listener(move |view, _, _, cx| {
                view.change(cx, |settings| settings.custom_primary_color = Some(hex.to_owned()));
                cx.emit(SettingsEvent::Look);
            });
            let text = div().role_text(TextRole::Caption).child(name);
            let edge = if chosen { 1.5 } else { 1.0 };
            let swatch = Press::new(name, name)
                .toggle(gpui::accesskit::Role::RadioButton, chosen)
                .radius(8.0)
                .on_click(Some(std::rc::Rc::new(pick)))
                .render(window, cx)
                .w(pt(98.0))
                .h(pt(LINE))
                .pl(pt(8.0 - edge))
                .gap(pt(6.0))
                .border(pt(edge))
                .map(|el| match chosen {
                    true => el.bg(pal.bg_selected).border_color(pal.primary).text_color(pal.primary),
                    false => el
                        .bg(pal.bg_input)
                        .border_color(pal.border)
                        .hover(|style| style.bg(pal.bg_hover).border_color(pal.text_secondary)),
                })
                .child(div().size(pt(12.0)).rounded(pt(6.0)).bg(solid(ink)))
                .child(text);
            swatches = swatches.child(swatch);
        }
        let mut own = div().flex().flex_col().gap(pt(12.0));
        for color in CustomColor::ALL {
            own = own.child(self.color_row(color, window, cx));
        }
        let reset = button("reset-look", "Khôi phục mặc định").on_click(cx.listener(|view, _, _, cx| {
            view.change(cx, reset_appearance);
            cx.emit(SettingsEvent::Look);
            view.told("Đã khôi phục cài đặt phông chữ và màu sắc về mặc định", cx);
        }));
        let darkened = [CustomColor::BubbleOut, CustomColor::BubbleIn].iter().any(|color| {
            let own = color.custom(self.settings.read(cx)).map(see_through);
            own.is_some_and(|own| rgba(own) != rgba(color.of(&pal)))
        });
        let note = "Ở nền tối, màu bong bóng quá sáng tự chuyển sang tông đậm để dễ đọc.";
        let note = (pal.is_dark && darkened)
            .then(|| div().role_text(TextRole::Caption).text_color(pal.text_muted).pt(pt(8.0)).child(note));
        card(cx)
            .child(part("Bảng màu gợi ý"))
            .child(swatches)
            .child(divider(cx))
            .child(part("Tùy chỉnh màu chi tiết"))
            .child(own)
            .child(divider(cx))
            .child(part("Xem trước"))
            .child(self.sample(cx))
            .children(note)
            .child(div().flex().pt(pt(16.0)).child(reset))
    }

    fn color_row(&self, color: CustomColor, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let shown = self.color(color, cx);
        let pick = act(cx, move |view: &mut Self, [r, g, b]: [u8; 3], _, cx| {
            view.change(cx, |settings| color.set(Some([r, g, b, u8::MAX]), settings));
            cx.emit(SettingsEvent::Look);
        });
        let reset = cx.listener(move |view, _, _, cx| {
            view.change(cx, |settings| color.set(None, settings));
            cx.emit(SettingsEvent::Look);
        });
        let reset = color.stored(self.settings.read(cx)).is_some().then(|| {
            Press::new((color.title(), 0usize), "Khôi phục mặc định")
                .tooltip(Some("Khôi phục mặc định".into()))
                .radius(6.0)
                .on_click(Some(std::rc::Rc::new(reset)))
                .render(window, cx)
                .justify_center()
                .size(pt(28.0))
                .bg(if pal.is_dark { pal.bg_hover } else { pal.bg_input_track })
                .border(pt(1.0))
                .border_color(pal.border)
                .child(icon(lucide::REFRESH, 12.0))
        });
        let code = label(format_hex_color(rgba(shown))).text_color(pal.text_secondary);
        let code = code.font_family(cx.theme().mono_font_family.clone());
        let end = div().flex().items_center().gap(pt(8.0));
        let end = end.child(ColorButton::new(color.title(), color.title(), shown, pick)).child(code).children(reset);
        line(label(color.title()), end).relative().child(self.anchor(color.title()))
    }

    /// Two messages in the colors chosen.
    fn sample(&self, cx: &Context<Self>) -> Div {
        let pal = palette(cx);
        let bubble = |color: CustomColor, outgoing: bool, text: &'static str, time: &'static str| {
            // The palette may hold a darker tone than the one picked.
            let fill = color.of(&pal);
            let (ink, time_ink) = sample_inks(rgba(fill), outgoing);
            let edge = if outgoing { 0.0 } else { 1.0 };
            let time = div().role_text(TextRole::Caption).text_color(solid(time_ink)).child(time);
            div()
                .flex()
                .flex_col()
                .when(outgoing, |el| el.items_end())
                .gap(pt(ROW_GAP))
                .px(pt(10.0 - edge))
                .py(pt(8.0 - edge))
                .border(pt(edge))
                .border_color(pal.bubble_in_border)
                .bg(fill)
                .rounded(pt(8.0))
                .child(label(text).text_color(solid(ink)))
                .child(time)
        };
        let theirs = "Chào bạn! Màu sắc và phông chữ mới hiển thị thế nào?";
        let theirs = bubble(CustomColor::BubbleIn, false, theirs, "10:45");
        let ours = "Rất rõ ràng, giao diện cập nhật tức thì!";
        let ours = bubble(CustomColor::BubbleOut, true, ours, "10:46 · Đã gửi");
        div()
            .flex()
            .flex_col()
            .gap(pt(12.0))
            .px(pt(11.0))
            .py(pt(9.0))
            .bg(pal.bg_chat_canvas)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(8.0))
            .child(div().flex().child(theirs))
            .child(div().flex().justify_end().child(ours))
    }

    fn files(cx: &Context<Self>) -> Div {
        let write_theme = button("write-theme", "Xuất mẫu theme.json").on_click(cx.listener(|view, _, _, cx| {
            match ThemePalette::export_template("theme.json") {
                Ok(()) => view.told("Đã xuất mẫu theme.json tại thư mục ứng dụng", cx),
                Err(error) => cx.emit(SettingsEvent::Failed(format!("Lỗi xuất theme.json: {error}"))),
            }
        }));
        let read_theme = button("read-theme", "Tải lại theme.json").on_click(cx.listener(|view, _, _, cx| {
            cx.emit(SettingsEvent::Look);
            view.told("Đã áp dụng lại bảng màu từ theme.json", cx);
        }));
        let write_packs = button("write-packs", "Xuất mẫu nhãn dán JSON").on_click(cx.listener(|view, _, _, cx| {
            match export_custom_stickers_template("custom_stickers.json") {
                Ok(()) => view.told("Đã xuất mẫu custom_stickers.json tại thư mục ứng dụng", cx),
                Err(error) => cx.emit(SettingsEvent::Failed(format!("Lỗi xuất custom_stickers.json: {error}"))),
            }
        }));
        let read_packs = button("read-packs", "Nạp lại bộ nhãn dán");
        let read_packs = read_packs.on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::ReloadStickers)));
        let buttons = div().flex().flex_wrap().gap_x(pt(8.0)).gap_y(pt(6.0));
        card(cx).child(buttons.child(write_theme).child(read_theme).child(write_packs).child(read_packs))
    }
}

fn rgba(color: Hsla) -> [u8; 4] {
    let color = color.to_rgb();
    [color.r, color.g, color.b, color.a].map(|part| (part * 255.0).round() as u8)
}
