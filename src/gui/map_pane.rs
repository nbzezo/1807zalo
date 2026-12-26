//! Large map of a shared place, in place of the conversation it was sent to.

use super::*;
use crate::app_core::desktop::open_external_url;
use crate::ui_core::map_viewer::{
    card_bottom, card_width, map_size, CARD_MARGIN, CARD_PADDING, CLOSE_SIDE, TOOLS_BOTTOM, TOOL_MARGIN, TOOL_SIDE,
};

const BUTTON_HEIGHT: f32 = 34.0;
const COORDS_HEIGHT: f32 = 36.0;
const GAP: f32 = 12.0;

/// Panel that floats over the map.
fn panel(painter: &egui::Painter, rect: Rect, radius: u8, pal: &ThemePalette) {
    let shadow = egui::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(80) };
    painter.add(shadow.as_shape(rect, CornerRadius::same(radius)));
    let stroke = Stroke::new(1.0_f32, pal.border);
    painter.rect(rect, CornerRadius::same(radius), pal.bg_elevated, stroke, egui::StrokeKind::Inside);
}

/// Button with only a sign, on a panel.
fn sign_button(ui: &mut egui::Ui, rect: Rect, radius: u8, glyph: &str, name: &str, pal: &ThemePalette) -> bool {
    let button = ui.allocate_rect(rect, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    if button.hovered() {
        ui.painter().rect_filled(rect.shrink(1.0), CornerRadius::same(radius), pal.bg_hover);
    }
    draw_lucide_icon(ui.painter(), rect.center(), glyph, 17.0, pal.text_primary);
    button.on_hover_text_named(name).clicked()
}

fn wide_button(ui: &mut egui::Ui, rect: Rect, text: String, primary: bool, pal: &ThemePalette) -> bool {
    let (fill, ink) = if primary { (pal.primary, pal.primary_fg) } else { (pal.bg_input, pal.text_primary) };
    let button = egui::Button::new(RichText::new(text).role(TextRole::Body).color(ink)).fill(fill);
    let button = button.stroke(Stroke::new(1.0_f32, pal.border)).corner_radius(CornerRadius::same(8));
    ui.put(rect, button).on_hover_cursor(CursorIcon::PointingHand).clicked()
}

impl ZaloGuiApp {
    pub(super) fn close_map(&mut self) {
        if let Some(drawn) = self.map_viewer.take().as_ref().and_then(MapView::drawn) {
            self.map_textures.remove(drawn.key);
        }
    }

    /// Draw the open map over the rest of the pane. `thread_id` is the conversation on screen: the
    /// map of another one closes. Returns whether there is a map.
    pub(super) fn render_map_pane(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, thread_id: Option<&str>) -> bool {
        if self.map_viewer.as_ref().is_some_and(|map| Some(map.thread_id()) != thread_id) {
            self.close_map();
        }
        let Some(mut map) = self.map_viewer.take() else { return false };
        let pane = ui.available_rect_before_wrap();
        let size = map_size(pane.size().into());
        let (key, command) = map.picture(size);
        if self.map_textures.contains_key(&key) {
            if let Some(old) = map.came(size) {
                self.map_textures.remove(&old);
            }
        } else if !self.failed_maps.contains_key(&key)
            && self.loading_maps.insert(key.clone())
            && !worker::send_command(command)
        {
            self.loading_maps.remove(&key);
            self.failed_maps.insert(key.clone(), map_viewer::NO_WORKER.to_owned());
        }
        let stage = ui.allocate_rect(pane, Sense::click_and_drag());
        self.paint_map(&ui.painter().with_clip_rect(pane), pane, &map, pal);
        if stage.dragged() {
            let by = stage.drag_delta();
            map.drag((by.x, by.y));
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if stage.drag_stopped() {
            map.release();
        }
        let card = self.map_card(ui, pane, &map, pal);
        let scrolled = ui.input(|i| i.smooth_scroll_delta().y);
        let over = ui.input(|i| i.pointer.hover_pos()).filter(|at| pane.contains(*at) && !card.contains(*at));
        if scrolled != 0.0 && over.is_some_and(|at| ui.ctx().layer_id_at(at) == Some(ui.layer_id())) {
            map.wheel(scrolled);
        }
        self.map_status(ui, pane, (&key, map.drawn().is_some()), pal);
        let closes = Self::map_tools(ui, pane, &mut map, pal);
        self.map_viewer = Some(map);
        if closes {
            self.close_map();
        }
        true
    }

    fn paint_map(&self, painter: &egui::Painter, pane: Rect, map: &MapView, pal: &ThemePalette) {
        let drawn = map.drawn().and_then(|drawn| Some((self.map_textures.get(drawn.key)?, drawn)));
        if let Some((texture, drawn)) = drawn {
            painter.rect_filled(pane, CornerRadius::ZERO, rgb(fixed::MAP_PLACEHOLDER));
            let place = Rect::from_center_size(pane.center() + drawn.offset.into(), drawn.size.into());
            let all = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            painter.image(texture.id(), place, all, Color32::WHITE);
        } else {
            messages::paint_map_fallback_grid(painter, pane, pal.is_dark);
        }
        messages::paint_map_pin(painter, pane.center() + map.pin().into());
        let ink = rgb(fixed::MAP_ATTRIBUTION_TEXT);
        let source = painter.layout_no_wrap(map_viewer::SOURCE.to_owned(), role_font(TextRole::Caption), ink);
        let size = source.size() + Vec2::new(12.0, 6.0);
        let pill = Rect::from_min_size(pane.right_bottom() - size - Vec2::splat(6.0), size);
        painter.rect_filled(pill, CornerRadius::same(4), Color32::from_white_alpha(230));
        painter.galley(pill.min + Vec2::new(6.0, 3.0), source, ink);
    }

    /// What the place is, and where to go from here. Returns the room it takes.
    fn map_card(&mut self, ui: &mut egui::Ui, pane: Rect, map: &MapView, pal: &ThemePalette) -> Rect {
        let width = card_width(pane.width());
        let inner = width - 2.0 * CARD_PADDING;
        let lines = [
            Some((map.heading().to_owned(), role_font_weighted(TextRole::Title, Weight::SemiBold), pal.text_primary)),
            map.address().map(|text| (text.to_owned(), role_font(TextRole::Label), pal.text_secondary)),
            map.sent().map(|text| (text, role_font(TextRole::Caption), pal.text_muted)),
        ];
        let lines: Vec<_> = lines
            .into_iter()
            .flatten()
            .map(|(text, font, ink)| {
                let mut job = egui::text::LayoutJob::simple(text, font, ink, inner);
                job.wrap.max_rows = 3;
                (ui.painter().layout_job(job), ink)
            })
            .collect();
        let words: f32 = lines.iter().map(|(line, _)| line.size().y + 3.0).sum::<f32>() - 3.0;
        let height = 2.0 * CARD_PADDING + words + 2.0 * GAP + COORDS_HEIGHT + BUTTON_HEIGHT;
        let corner = pane.left_bottom() + Vec2::new(CARD_MARGIN, -card_bottom(pane.width()) - height);
        let card = Rect::from_min_size(corner, Vec2::new(width, height));
        ui.allocate_rect(card, Sense::click_and_drag());
        panel(ui.painter(), card, 14, pal);
        let mut at = card.min + Vec2::splat(CARD_PADDING);
        for (line, ink) in lines {
            let down = line.size().y + 3.0;
            ui.painter().galley(at, line, ink);
            at.y += down;
        }
        at.y += GAP - 3.0;
        let coords = Rect::from_min_size(at, Vec2::new(inner, COORDS_HEIGHT));
        ui.painter().rect_filled(coords, CornerRadius::same(8), pal.bg_input_track);
        let text = ui.painter().layout_no_wrap(map.coords(), role_font(TextRole::Label), pal.text_secondary);
        let place = Pos2::new(coords.left() + 10.0, coords.center().y - text.size().y * 0.5);
        ui.painter().galley(place, text, pal.text_secondary);
        let copy = Rect::from_center_size(coords.right_center() - Vec2::new(18.0, 0.0), Vec2::splat(28.0));
        if sign_button(ui, copy, 6, lucide::COPY, "Sao chép tọa độ", pal) {
            ui.ctx().copy_text(map.coords());
            self.show_toast(map_viewer::COPIED);
        }
        at.y += COORDS_HEIGHT + GAP;
        let half = Vec2::new((inner - 8.0) * 0.5, BUTTON_HEIGHT);
        let mut open = None;
        if wide_button(ui, Rect::from_min_size(at, half), format!("{} Chỉ đường", lucide::ROUTE), true, pal) {
            open = Some(map.directions_url());
        }
        let second = Rect::from_min_size(at + Vec2::new(half.x + 8.0, 0.0), half);
        if wide_button(ui, second, format!("{} Google Maps", lucide::EXTERNAL_LINK), false, pal) {
            open = Some(map.google_url());
        }
        if let Some(Err(why)) = open.map(|url| open_external_url(&url)) {
            self.show_toast(why);
        }
        card
    }

    /// Say that the map is on its way, or why it did not come.
    fn map_status(&mut self, ui: &mut egui::Ui, pane: Rect, (key, is_drawn): (&str, bool), pal: &ThemePalette) {
        let failed = self.failed_maps.get(key).cloned();
        let Some(text) = failed.clone().or_else(|| (!is_drawn).then(|| map_viewer::LOADING.to_owned())) else { return };
        let most = (pane.width() - 160.0).max(120.0);
        let text = ui.painter().layout(text, role_font(TextRole::Body), Color32::WHITE, most);
        let size = text.size() + Vec2::new(24.0, 12.0);
        let pill = Rect::from_min_size(Pos2::new(pane.center().x - size.x * 0.5, pane.top() + 20.0), size);
        ui.painter().rect_filled(pill, CornerRadius::same(14), Color32::from_black_alpha(200));
        ui.painter().galley(pill.min + Vec2::new(12.0, 6.0), text, Color32::WHITE);
        if failed.is_some() {
            let again = Rect::from_min_size(pill.center_bottom() + Vec2::new(-50.0, 8.0), Vec2::new(100.0, 30.0));
            if wide_button(ui, again, format!("{} Thử lại", lucide::REFRESH), false, pal) {
                self.failed_maps.remove(key);
            }
        }
    }

    /// Buttons that move and close the map. Returns whether it closes.
    fn map_tools(ui: &mut egui::Ui, pane: Rect, map: &mut MapView, pal: &ThemePalette) -> bool {
        let tool = Vec2::splat(TOOL_SIDE);
        let bottom = pane.right_bottom() - Vec2::new(TOOL_MARGIN, TOOLS_BOTTOM);
        let back = Rect::from_min_size(bottom - tool, tool);
        let out = back.translate(Vec2::new(0.0, -8.0 - TOOL_SIDE));
        let closer = out.translate(Vec2::new(0.0, -TOOL_SIDE));
        panel(ui.painter(), back, 10, pal);
        panel(ui.painter(), closer.union(out), 10, pal);
        if sign_button(ui, closer, 9, lucide::PLUS, "Phóng to", pal) {
            map.zoom_by(1);
        }
        if sign_button(ui, out, 9, lucide::MINUS, "Thu nhỏ", pal) {
            map.zoom_by(-1);
        }
        let split = Stroke::new(1.0_f32, pal.border);
        ui.painter().hline(out.shrink2(Vec2::new(8.0, 0.0)).x_range(), out.top(), split);
        if sign_button(ui, back, 9, lucide::CROSSHAIR, "Về ghim", pal) {
            map.recenter();
        }
        let corner = pane.right_top() + Vec2::new(-TOOL_MARGIN - CLOSE_SIDE, TOOL_MARGIN);
        let close = Rect::from_min_size(corner, Vec2::splat(CLOSE_SIDE));
        panel(ui.painter(), close, 18, pal);
        sign_button(ui, close, 17, lucide::X, "Đóng bản đồ", pal)
    }
}
