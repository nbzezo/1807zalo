use super::*;
use crate::app_core::model::stickers::{is_featured, preset_tab, send_command, store_picture, Pack, StickerTab};
use crate::ui_core::message_text::sticker_address;
use crate::ui_core::sticker_panel::{self, StickerPanel};

impl ZaloGuiApp {
    pub(super) fn render_sticker_picker_popover(
        &mut self,
        ctx: &egui::Context,
        composer_rect: Rect,
        toggle_btn_rect: Rect,
        thread_id: &str,
        is_group: bool,
        pal: &ThemePalette,
    ) {
        self.stickers.want_store();

        let open_t = self.anim_bool(
            ui_ctx_or(ctx),
            Id::unique("sticker_picker_open_anim"),
            self.stickers.open,
            0.14,
        );
        if open_t <= 0.01 && !self.stickers.open {
            self.sticker_picker_last_rect = None;
            return;
        }

        let layout = compute_sticker_popover_layout(
            ctx.content_rect(),
            composer_rect,
            self.stickers.expanded,
        );
        let y_offset = (1.0 - open_t) * 10.0;
        let anchor_pos = Pos2::new(layout.rect.left(), layout.rect.top() + y_offset);
        let shadow_alpha = if pal.is_dark { 100 } else { 32 };
        let popover_h = layout.rect.height();
        let popover_w = layout.rect.width();

        let area_resp = egui::Area::new(Id::unique("zalo_sticker_picker_popover"))
            .order(egui::Order::Foreground)
            .fixed_pos(anchor_pos)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(pal.bg_elevated)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(CornerRadius::same(12))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 4],
                        blur: 14,
                        spread: 0,
                        color: Color32::from_black_alpha(shadow_alpha),
                    })
                    .stroke_inside()
                    .show(ui, |ui| {
                        ui.set_width(popover_w);
                        ui.set_height(popover_h);
                        ui.spacing_mut().item_spacing.y = 0.0;

                        self.render_sticker_popover_header(ui, pal);
                        ui.painter().hline(
                            ui.max_rect().left()..=ui.max_rect().right(),
                            ui.cursor().top(),
                            Stroke::new(1.0_f32, pal.border),
                        );
                        ui.add_space(1.0);

                        let is_store_mode = self.stickers.tab == StickerTab::Store;
                        let is_emoji_mode = self.stickers.tab == StickerTab::Emoji;
                        let footer_h = if !is_store_mode && !is_emoji_mode { 46.0 } else { 0.0 };
                        let body_h = (ui.available_height() - footer_h).max(120.0);

                        ui.allocate_ui_with_layout(
                            Vec2::new(popover_w, body_h),
                            Layout::top_down(Align::Min),
                            |ui| {
                                egui::Frame::new()
                                    .inner_margin(Margin::symmetric(12, 8))
                                    .show(ui, |ui| {
                                        ui.set_width((popover_w - 24.0).max(120.0));
                                        ui.set_min_height((body_h - 16.0).max(100.0));
                                        if is_store_mode {
                                            self.render_sticker_store_panel(ui, layout.rect.width(), pal);
                                        } else if is_emoji_mode {
                                            self.render_emoji_tab_panel(ui, layout.rect.width(), pal);
                                        } else {
                                            self.render_sticker_body_panel(
                                                ui,
                                                &layout,
                                                thread_id,
                                                is_group,
                                                pal,
                                            );
                                        }
                                    });
                            },
                        );

                        if !is_store_mode && !is_emoji_mode {
                            self.render_sticker_bottom_dock(ui, popover_w, pal);
                        }
                    });
            });

        let actual_rect = area_resp.response.rect;
        self.sticker_picker_last_rect = Some(actual_rect);

        if self.stickers.open && ctx.input(|i| i.pointer.primary_pressed()) {
            if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                if !actual_rect.contains(pos) && !toggle_btn_rect.contains(pos) {
                    self.stickers.open = false;
                }
            }
        }
    }

    fn render_sticker_popover_header(&mut self, ui: &mut egui::Ui, pal: &ThemePalette) {
        egui::Frame::new()
            .inner_margin(Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let sticker_active = matches!(
                        self.stickers.tab,
                        StickerTab::Popular
                            | StickerTab::Onion
                            | StickerTab::Pack(_)
                            | StickerTab::Search
                    );
                    let emoji_active = self.stickers.tab == StickerTab::Emoji;
                    let store_active = self.stickers.tab == StickerTab::Store;

                    if sticker_mode_tab_btn(
                        ui,
                        lucide::SPARKLES,
                        "Sticker",
                        sticker_active,
                        pal,
                    )
                    .clicked()
                        && !sticker_active
                    {
                        self.stickers.back_to_stickers();
                    }
                    if sticker_mode_tab_btn(ui, lucide::SMILE, "Emoji", emoji_active, pal).clicked()
                    {
                        self.stickers.tab = StickerTab::Emoji;
                    }
                    let store_lbl = if self.stickers.store.is_empty() {
                        "Kho nhãn".to_string()
                    } else {
                        format!("Kho ({})", self.stickers.store.len())
                    };
                    if sticker_mode_tab_btn(ui, lucide::STORE, &store_lbl, store_active, pal)
                        .clicked()
                    {
                        self.stickers.tab = StickerTab::Store;
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let (close_rect, close_resp) =
                            ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                        if close_resp.hovered() {
                            ui.painter().rect_filled(
                                close_rect,
                                CornerRadius::same(6),
                                pal.bg_hover,
                            );
                        }
                        draw_lucide_icon(
                            ui.painter(),
                            close_rect.center(),
                            lucide::X,
                            13.5,
                            if close_resp.hovered() {
                                pal.text_primary
                            } else {
                                pal.text_muted
                            },
                        );
                        if close_resp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text_named("Đóng (Esc)")
                            .clicked()
                        {
                            self.stickers.open = false;
                            self.composer_focus_pending = true;
                        }

                        let (exp_rect, exp_resp) =
                            ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                        if exp_resp.hovered() {
                            ui.painter().rect_filled(
                                exp_rect,
                                CornerRadius::same(6),
                                pal.bg_hover,
                            );
                        }
                        draw_expand_arrows_icon(
                            ui.painter(),
                            exp_rect.center(),
                            self.stickers.expanded,
                            if exp_resp.hovered() {
                                pal.text_primary
                            } else {
                                pal.text_muted
                            },
                        );
                        if exp_resp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text_named(if self.stickers.expanded {
                                "Thu gọn khung nhãn dán"
                            } else {
                                "Mở rộng khung nhãn dán"
                            })
                            .clicked()
                        {
                            self.stickers.expanded = !self.stickers.expanded;
                        }
                    });
                });
            });
    }

    fn render_sticker_body_panel(
        &mut self,
        ui: &mut egui::Ui,
        layout: &StickerPopoverLayout,
        thread_id: &str,
        is_group: bool,
        pal: &ThemePalette,
    ) {
        let mut search_now = false;
        let mut clear_search = false;
        let search_outer_w = ui.available_width();

        egui::Frame::new()
            .fill(pal.bg_input)
            .stroke(Stroke::new(1.0_f32, pal.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(9, 5))
            .stroke_inside()
            .show(ui, |ui| {
                ui.set_width((search_outer_w - 18.0).max(120.0));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                    draw_lucide_icon(ui.painter(), ic_r.center(), lucide::SEARCH, 13.0, pal.text_muted);

                    let has_q = !self.stickers.query.is_empty();
                    let edit_w = (ui.available_width() - if has_q { 22.0 } else { 4.0 }).max(80.0);
                    let te = egui::TextEdit::singleline(&mut self.stickers.query)
                        .frame(PLAIN_TEXT_FRAME)
                        .hint_text(sticker_panel::SEARCH_HINT)
                        .text_color(pal.text_primary)
                        .font(role_font(TextRole::Label))
                        .desired_width(edit_w);
                    let resp = ui.add(te);
                    if resp.changed() {
                        self.last_sticker_search_edit_at = std::time::Instant::now();
                        self.stickers.query_typed(self.stickers.query.clone());
                    }
                    let enter = (resp.lost_focus() || resp.has_focus())
                        && ui.input(|i| i.key_pressed(Key::Enter));
                    if enter && !self.stickers.query.trim().is_empty() {
                        search_now = true;
                    }

                    if has_q {
                        let (clr_r, clr_resp) =
                            ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
                        let clr_resp = clr_resp.widen_hit(ui);
                        if clr_resp.hovered() {
                            ui.painter().circle_filled(clr_r.center(), 8.0, pal.bg_hover);
                        }
                        draw_lucide_icon(
                            ui.painter(),
                            clr_r.center(),
                            lucide::X,
                            11.5,
                            if clr_resp.hovered() {
                                pal.text_primary
                            } else {
                                pal.text_muted
                            },
                        );
                        if clr_resp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text_named("Xóa từ khóa tìm kiếm")
                            .clicked()
                        {
                            clear_search = true;
                        }
                    }
                });
            });

        if clear_search {
            self.stickers.query_typed(String::new());
        }
        if self.stickers.unsearched().is_some() && !search_now {
            let elapsed = self.last_sticker_search_edit_at.elapsed();
            let debounce = sticker_panel::SEARCH_PAUSE;
            search_now = elapsed >= debounce;
            if !search_now {
                ui.ctx().request_repaint_after(debounce - elapsed + Duration::from_millis(10));
            }
        }
        if search_now {
            self.stickers.search();
        } else if !self.stickers.query.trim().is_empty() {
            self.stickers.tab = StickerTab::Search;
        }

        ui.add_space(6.0);

        match self.stickers.tab {
            StickerTab::Search => {
                let items = self.stickers.results.clone();
                if self.stickers.searching {
                    render_loading_note(ui, sticker_panel::SEARCHING, pal);
                } else if items.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(48.0);
                        ui.label(
                            RichText::new(sticker_panel::NOTHING_FOUND)
                            .role(TextRole::Label)
                            .color(pal.text_muted),
                        );
                    });
                } else {
                    self.render_sticker_items_grid_columns(
                        ui,
                        &items,
                        layout,
                        thread_id,
                        is_group,
                        pal,
                    );
                }
            }
            StickerTab::Popular | StickerTab::Onion => {
                let Some((title, items)) = preset_tab(self.stickers.tab) else { return };
                render_pack_subheader(ui, title, items.len(), false, pal);
                ui.add_space(4.0);
                self.render_sticker_items_grid_columns(
                    ui,
                    &items,
                    layout,
                    thread_id,
                    is_group,
                    pal,
                );
            }
            StickerTab::Pack(cid) => {
                let pack_name = self.stickers.pack_name(cid);
                let (items, loading) = match self.stickers.pack(cid) {
                    Pack::Ready(items) => (items.to_vec(), false),
                    Pack::Loading => (Vec::new(), true),
                    Pack::Failed => (Vec::new(), false),
                };
                if render_pack_subheader(ui, &pack_name, items.len(), !is_featured(cid), pal) {
                    self.stickers.remove_pack(cid);
                    return;
                }
                if !items.is_empty() {
                    ui.add_space(4.0);
                    self.render_sticker_items_grid_columns(ui, &items, layout, thread_id, is_group, pal);
                } else if loading {
                    render_loading_note(ui, sticker_panel::PACK_LOADING, pal);
                } else if render_retry_note(ui, sticker_panel::PACK_FAILED, "Thử tải lại", pal) {
                    self.stickers.retry_pack(cid);
                }
            }
            StickerTab::Store | StickerTab::Emoji => {}
        }
    }

    fn render_sticker_store_panel(
        &mut self,
        ui: &mut egui::Ui,
        popover_w: f32,
        pal: &ThemePalette,
    ) {
        let search_outer_w = ui.available_width();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let bar_w = (search_outer_w - 34.0).max(120.0);
            egui::Frame::new()
                .fill(pal.bg_input)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(9, 5))
                .stroke_inside()
                .show(ui, |ui| {
                    ui.set_width((bar_w - 18.0).max(90.0));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                        draw_lucide_icon(
                            ui.painter(),
                            ic_r.center(),
                            lucide::SEARCH,
                            13.0,
                            pal.text_muted,
                        );
                        let has_q = !self.stickers.store_filter.is_empty();
                        let edit_w = (ui.available_width() - if has_q { 22.0 } else { 4.0 }).max(60.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.stickers.store_filter)
                                .frame(PLAIN_TEXT_FRAME)
                                .hint_text(sticker_panel::STORE_HINT)
                                .text_color(pal.text_primary)
                                .font(role_font(TextRole::Label))
                                .desired_width(edit_w),
                        );
                        if has_q {
                            let (clr_r, clr_resp) =
                                ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
                            let clr_resp = clr_resp.widen_hit(ui);
                            if clr_resp.hovered() {
                                ui.painter().circle_filled(clr_r.center(), 8.0, pal.bg_hover);
                            }
                            draw_lucide_icon(
                                ui.painter(),
                                clr_r.center(),
                                lucide::X,
                                11.5,
                                pal.text_muted,
                            );
                            if clr_resp
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.stickers.store_filter.clear();
                            }
                        }
                    });
                });

            let (ref_r, ref_resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
            ui.painter().rect_filled(
                ref_r,
                CornerRadius::same(8),
                if ref_resp.hovered() { pal.bg_hover } else { pal.bg_input },
            );
            ui.painter().rect_stroke(
                ref_r,
                CornerRadius::same(8),
                Stroke::new(1.0_f32, pal.border),
                egui::StrokeKind::Inside,
            );
            draw_lucide_icon(
                ui.painter(),
                ref_r.center(),
                lucide::REFRESH,
                13.5,
                if ref_resp.hovered() { pal.text_primary } else { pal.text_secondary },
            );
            if ref_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text_named("Tải lại kho nhãn dán")
                .clicked()
            {
                self.stickers.fetch_store();
            }
        });
        ui.add_space(8.0);

        if self.stickers.store.is_empty() {
            if self.stickers.store_loading {
                render_loading_note(ui, sticker_panel::STORE_LOADING, pal);
            } else if render_retry_note(ui, sticker_panel::STORE_FAILED, "Thử tải lại kho", pal) {
                self.stickers.fetch_store();
            }
            return;
        }

        let packs_snapshot = self.stickers.shown_store();

        if packs_snapshot.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(40.0);
                ui.label(
                    RichText::new(sticker_panel::NO_PACK_FOUND)
                        .role(TextRole::Label)
                        .color(pal.text_muted),
                );
            });
            return;
        }

        let inner_w = ui.available_width().max(200.0);
        let gap = 8.0_f32;
        let (store_cols, card_w) = sticker_panel::store_grid(popover_w, inner_w, gap);

        let mut open_pack: Option<(u64, String)> = None;
        egui::ScrollArea::vertical()
            .id_salt("sticker_store_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                for row in packs_snapshot.chunks(store_cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for pack in row {
                            let (icon_key, icon_url) = store_picture(pack);
                            if !icon_url.is_empty() {
                                self.request_sticker_image(icon_key.clone(), icon_url);
                            }
                            let is_pinned = self.stickers.is_pinned(pack.id);

                            let (card_rect, card_resp) =
                                ui.allocate_exact_size(Vec2::new(card_w, 56.0), Sense::click());
                            let card_bg = if card_resp.hovered() {
                                pal.bg_hover
                            } else {
                                pal.bg_input
                            };
                            let card_border = if card_resp.hovered() {
                                pal.primary
                            } else {
                                pal.border
                            };
                            ui.painter().rect_filled(card_rect, CornerRadius::same(8), card_bg);
                            ui.painter().rect_stroke(
                                card_rect,
                                CornerRadius::same(8),
                                Stroke::new(1.0_f32, card_border),
                                egui::StrokeKind::Inside,
                            );

                            let ic_rect = Rect::from_min_size(
                                Pos2::new(card_rect.left() + 8.0, card_rect.top() + 8.0),
                                Vec2::splat(40.0),
                            );
                            if let Some(tex) = self.sticker_textures.get(&icon_key) {
                                crate::gui::mark_texture_used(&icon_key);
                                paint_aspect_texture(ui.painter(), tex, ic_rect, 40.0);
                            } else {
                                ui.painter().rect_filled(
                                    ic_rect,
                                    CornerRadius::same(6),
                                    pal.bg_input_track,
                                );
                                draw_icon_sticker(
                                    ui.painter(),
                                    ic_rect.center(),
                                    16.0,
                                    pal.text_muted,
                                );
                            }

                            let text_x = card_rect.left() + 56.0;
                            let max_chars = ((card_w - 118.0) / 7.2).round().max(12.0) as usize;
                            ui.painter().text(
                                Pos2::new(text_x, card_rect.top() + 19.0),
                                egui::Align2::LEFT_CENTER,
                                truncate_chars(&pack.name, max_chars),
                                role_font(TextRole::Label),
                                pal.text_primary,
                            );
                            ui.painter().text(
                                Pos2::new(text_x, card_rect.top() + 38.0),
                                egui::Align2::LEFT_CENTER,
                                format!("{} nhãn dán", pack.total_image),
                                role_font(TextRole::Caption),
                                pal.text_muted,
                            );

                            let action_lbl = if is_pinned { "Mở" } else { "+ Thêm" };
                            let action_col = if is_pinned { pal.text_secondary } else { pal.primary };
                            ui.painter().text(
                                Pos2::new(card_rect.right() - 10.0, card_rect.center().y),
                                egui::Align2::RIGHT_CENTER,
                                action_lbl,
                                role_font(TextRole::Caption),
                                action_col,
                            );

                            if card_resp
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text_named(&pack.name)
                                .clicked()
                            {
                                open_pack = Some((pack.id, pack.name.clone()));
                            }
                        }
                    });
                }
            });

        if let Some((cid, pname)) = open_pack {
            self.stickers.open_pack(cid, pname);
        }
    }

    fn render_emoji_tab_panel(
        &mut self,
        ui: &mut egui::Ui,
        popover_w: f32,
        pal: &ThemePalette,
    ) {
        let active_cat = self
            .stickers.emoji_category
            .min(sticker_panel::EMOJI_CATEGORIES.len().saturating_sub(1));

        egui::ScrollArea::horizontal()
            .id_salt("sticker_emoji_cat_scroll")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    for (idx, &(cat_name, _)) in sticker_panel::EMOJI_CATEGORIES.iter().enumerate() {
                        let is_sel = idx == active_cat;
                        let btn = egui::Button::new(
                            RichText::new(cat_name)
                                .role(TextRole::Label)
                                .color(if is_sel { pal.primary_text } else { pal.text_secondary })
                                .strong(),
                        )
                        .fill(if is_sel { pal.bg_selected } else { pal.bg_input_track })
                        .stroke(NO_BUTTON_OUTLINE)
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(0.0, 26.0));
                        if ui
                            .add(btn)
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.stickers.emoji_category = idx;
                        }
                    }
                });
            });

        ui.add_space(6.0);
        let (_, emojis) = sticker_panel::EMOJI_CATEGORIES[active_cat];
        let inner_w = ui.available_width().max(180.0);
        let gap = 4.0_f32;
        let (cols, cell_side) = sticker_panel::emoji_grid(popover_w, inner_w, gap);

        let mut picked_emoji: Option<&'static str> = None;
        egui::ScrollArea::vertical()
            .id_salt(("sticker_emoji_grid", active_cat))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = gap;
                for row in emojis.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for &emoji in row {
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::splat(cell_side), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(rect, CornerRadius::same(8), pal.bg_hover);
                            }
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                emoji,
                                FontId::proportional(if resp.hovered() { 23.0 } else { 21.0 }),
                                pal.text_primary,
                            );
                            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                picked_emoji = Some(emoji);
                            }
                        }
                    });
                }
            });

        if let Some(emoji) = picked_emoji {
            self.acct.composer.input_message.push_str(emoji);
            self.composer_focus_pending = true;
        }
    }

    fn render_sticker_bottom_dock(
        &mut self,
        ui: &mut egui::Ui,
        popover_w: f32,
        pal: &ThemePalette,
    ) {
        ui.painter().hline(
            ui.max_rect().left()..=ui.max_rect().right(),
            ui.cursor().top(),
            Stroke::new(1.0_f32, pal.border),
        );

        egui::Frame::new()
            .fill(pal.bg_sidebar)
            .corner_radius(CornerRadius {
                nw: 0,
                ne: 0,
                sw: 12,
                se: 12,
            })
            .inner_margin(Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.set_width((popover_w - 20.0).max(160.0));
                ui.set_height(34.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;

                    let pop_active = self.stickers.tab == StickerTab::Popular;
                    let (pop_r, pop_resp) =
                        ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                    if pop_active {
                        ui.painter().rect_filled(pop_r, CornerRadius::same(8), pal.bg_selected);
                        ui.painter().rect_stroke(
                            pop_r,
                            CornerRadius::same(8),
                            Stroke::new(1.5_f32, pal.primary),
                            egui::StrokeKind::Middle,
                        );
                    } else if pop_resp.hovered() {
                        ui.painter().rect_filled(pop_r, CornerRadius::same(8), pal.bg_hover);
                    }
                    draw_lucide_icon(
                        ui.painter(),
                        pop_r.center(),
                        lucide::FLAME,
                        16.0,
                        if pop_active { pal.primary } else { pal.text_secondary },
                    );
                    if pop_resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text_named("Nhãn dán phổ biến")
                        .clicked()
                    {
                        self.stickers.open_tab(StickerTab::Popular);
                    }

                    let (left_r, left_resp) =
                        ui.allocate_exact_size(Vec2::new(20.0, 34.0), Sense::click());
                    let left_resp = left_resp.widen_hit(ui);
                    if left_resp.hovered() {
                        ui.painter().rect_filled(left_r, CornerRadius::same(6), pal.bg_hover);
                    }
                    draw_lucide_icon(
                        ui.painter(),
                        left_r.center(),
                        lucide::CHEVRON_LEFT,
                        14.0,
                        if left_resp.hovered() { pal.text_primary } else { pal.text_muted },
                    );
                    if left_resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text_named("Cuộn bộ nhãn sang trái")
                        .clicked()
                    {
                        self.sticker_dock_scroll_delta = 140.0;
                    }

                    let scroll_w = (ui.available_width() - 62.0).max(60.0);
                    let pending_dock_delta = std::mem::take(&mut self.sticker_dock_scroll_delta);
                    let pinned_snapshot = self.stickers.pinned.clone();
                    let wheel_y = ui.input(|i| i.smooth_scroll_delta.y);

                    egui::ScrollArea::horizontal()
                        .id_salt("sticker_bottom_dock_scroll")
                        .max_width(scroll_w)
                        .max_height(34.0)
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                        )
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            if pending_dock_delta.abs() > 0.1 {
                                ui.scroll_with_delta(Vec2::new(pending_dock_delta, 0.0));
                            } else if wheel_y.abs() > 0.1
                                && ui.rect_contains_pointer(ui.max_rect())
                            {
                                ui.scroll_with_delta(Vec2::new(wheel_y, 0.0));
                            }

                            ui.spacing_mut().interact_size.y = 34.0;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;

                                let onion_active = self.stickers.tab == StickerTab::Onion;
                                let (onion_key, onion_url) = sticker_address(0, 1);
                                self.request_sticker_image(onion_key.clone(), onion_url);
                                let (on_r, on_resp) =
                                    ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                                paint_dock_pack_tile(
                                    ui.painter(),
                                    on_r,
                                    onion_active,
                                    on_resp.hovered(),
                                    self.sticker_textures.get(&onion_key),
                                    pal,
                                );
                                if self.sticker_textures.contains_key(&onion_key) {
                                    crate::gui::mark_texture_used(&onion_key);
                                }
                                if on_resp
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .on_hover_text_named("Củ hành (30)")
                                    .clicked()
                                {
                                    self.stickers.open_tab(StickerTab::Onion);
                                }

                                for (cid, pname) in pinned_snapshot {
                                    let tab = StickerTab::Pack(cid);
                                    let active = self.stickers.tab == tab;
                                    let thumb = self.stickers.pack_picture(cid);
                                    let thumb_key = thumb.as_ref().map(|(key, _)| key.clone());
                                    if let Some((k, u)) = thumb {
                                        self.request_sticker_image(k, u);
                                    }
                                    let tex = thumb_key
                                        .as_deref()
                                        .and_then(|k| self.sticker_textures.get(k));
                                    if let Some(k) = thumb_key.as_deref() {
                                        if tex.is_some() {
                                            crate::gui::mark_texture_used(k);
                                        }
                                    }

                                    let (p_r, p_resp) =
                                        ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                                    paint_dock_pack_tile(
                                        ui.painter(),
                                        p_r,
                                        active,
                                        p_resp.hovered(),
                                        tex,
                                        pal,
                                    );
                                    if p_resp
                                        .on_hover_cursor(CursorIcon::PointingHand)
                                        .on_hover_text_named(&pname)
                                        .clicked()
                                    {
                                        self.stickers.open_pack(cid, pname);
                                    }
                                }
                            });
                        });

                    let (right_r, right_resp) =
                        ui.allocate_exact_size(Vec2::new(20.0, 34.0), Sense::click());
                    let right_resp = right_resp.widen_hit(ui);
                    if right_resp.hovered() {
                        ui.painter().rect_filled(right_r, CornerRadius::same(6), pal.bg_hover);
                    }
                    draw_lucide_icon(
                        ui.painter(),
                        right_r.center(),
                        lucide::CHEVRON_RIGHT,
                        14.0,
                        if right_resp.hovered() { pal.text_primary } else { pal.text_muted },
                    );
                    if right_resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text_named("Cuộn bộ nhãn sang phải")
                        .clicked()
                    {
                        self.sticker_dock_scroll_delta = -140.0;
                    }

                    let store_active = self.stickers.tab == StickerTab::Store;
                    let (add_r, add_resp) =
                        ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                    if store_active || add_resp.hovered() {
                        ui.painter().rect_filled(
                            add_r,
                            CornerRadius::same(8),
                            if store_active { pal.bg_selected } else { pal.bg_hover },
                        );
                    }
                    draw_lucide_icon(
                        ui.painter(),
                        add_r.center(),
                        lucide::PLUS,
                        16.0,
                        if store_active { pal.primary } else { pal.text_secondary },
                    );
                    if add_resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text_named("Mở Kho Nhãn Dán Zalo")
                        .clicked()
                    {
                        self.stickers.tab = StickerTab::Store;
                    }
                });
            });
    }

    fn render_sticker_items_grid_columns(
        &mut self,
        ui: &mut egui::Ui,
        items: &[crate::chat::StickerItem],
        layout: &StickerPopoverLayout,
        thread_id: &str,
        is_group: bool,
        pal: &ThemePalette,
    ) {
        let cols = layout.cols.max(1);
        let cell_size = layout.cell_size;
        let gap = layout.grid_gap;
        let mut send_choice: Option<crate::chat::StickerItem> = None;

        egui::ScrollArea::vertical()
            .id_salt(("sticker_items_grid", self.sticker_tab_salt()))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = gap;
                for row in items.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for item in row {
                            let (key, url) = sticker_address(item.cate_id, item.sticker_id);
                            self.request_sticker_image(key.clone(), url);

                            let (cell_rect, cell_resp) =
                                ui.allocate_exact_size(Vec2::splat(cell_size), Sense::click());
                            if cell_resp.hovered() {
                                ui.painter().rect_filled(
                                    cell_rect,
                                    CornerRadius::same(8),
                                    pal.bg_hover,
                                );
                            }

                            if let Some(tex) = self.sticker_textures.get(&key) {
                                crate::gui::mark_texture_used(&key);
                                let max_side =
                                    (cell_size - if cell_resp.hovered() { 4.0 } else { 8.0 })
                                        .max(24.0);
                                paint_aspect_texture(ui.painter(), tex, cell_rect, max_side);
                            } else {
                                ui.painter().rect_filled(
                                    cell_rect.shrink(8.0),
                                    CornerRadius::same(8),
                                    pal.bg_input_track,
                                );
                            }

                            if cell_resp
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text_named(&item.label)
                                .clicked()
                            {
                                send_choice = Some(item.clone());
                            }
                        }
                    });
                }
            });

        let send_choice = if send_choice.is_some() && self.send_gate_closed() { None } else { send_choice };
        if let Some(item) = send_choice {
            self.stickers.open = false;
            self.composer_focus_pending = true;
            if let Some(tx) = WORKER_TX.get() {
                let _ = tx.send(send_command(self.stamp(), thread_id, is_group, &item));
            }
        }
    }

    /// Resolve contextual sticker suggestions for the current `self.acct.composer.input_message` (matching Zalo Web App's
    /// live auto-call sticker suggestion bar above the composer when typing keywords, phrases, or emoticons).
    pub(super) fn resolve_contextual_sticker_suggestions(
        &mut self,
        ctx: &egui::Context,
    ) -> Vec<crate::chat::StickerItem> {
        if self.acct.composer.input_message != self.last_composer_text {
            self.last_composer_text = self.acct.composer.input_message.clone();
            self.last_composer_edit_at = std::time::Instant::now();
            self.acct.composer.composer_sticker_selected = None;
        }
        // Picking one would replace the edited text.
        let suggested = if self.settings.suggests_stickers() && self.acct.composer.editing_message.is_none() {
            let elapsed = self.last_composer_edit_at.elapsed();
            let pause = sticker_panel::SUGGEST_PAUSE;
            let suggested = self.stickers.suggest(&self.acct.composer.input_message, elapsed >= pause);
            if suggested.waits {
                ctx.request_repaint_after(pause.saturating_sub(elapsed) + Duration::from_millis(8));
            }
            suggested.items
        } else {
            Vec::new()
        };
        if suggested.is_empty() {
            self.acct.composer.composer_sticker_selected = None;
        }
        suggested
    }

    /// Render the floating contextual sticker suggestion popover (`egui::Area`) anchored directly
    /// above `composer_rect` (matching Zalo PC's `PopoverIdentitiesDefine.STICKER_SUGGESTION`).
    pub(super) fn render_contextual_sticker_popover(
        &mut self,
        ctx: &egui::Context,
        composer_rect: Rect,
        items: &[crate::chat::StickerItem],
        thread_id: &str,
        is_group: bool,
        pal: &ThemePalette,
    ) {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.stickers.dismiss(&self.acct.composer.input_message);
            self.acct.composer.composer_sticker_selected = None;
            self.composer_focus_pending = true;
            return;
        }

        let strip_h = 80.0_f32;
        let strip_w = composer_rect.width().max(200.0);
        let pos = Pos2::new(composer_rect.left(), (composer_rect.top() - strip_h - 6.0).max(48.0));

        let mut send_item: Option<crate::chat::StickerItem> = None;
        let mut dismiss_clicked = false;
        let mut open_search_clicked = false;
        let is_loading_live = self.stickers.is_suggesting();
        let selected_idx = self.acct.composer.composer_sticker_selected;

        egui::Area::new(Id::unique("zalo_contextual_sticker_popover"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(pal.bg_elevated)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(CornerRadius::same(12))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 4],
                        blur: 14,
                        spread: 0,
                        color: Color32::from_black_alpha(if pal.is_dark { 100 } else { 32 }),
                    })
                    .inner_margin(Margin::symmetric(14, 7))
                    .stroke_inside()
                    .show(ui, |ui| {
                        let inner_w = (strip_w - 28.0).max(160.0);
                        ui.set_width(inner_w);
                        ui.set_max_height(64.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Gợi ý").role(TextRole::Caption).color(pal.text_muted));
                            ui.add_space(6.0);
                            let scroll_w = (inner_w - 108.0).max(100.0);
                            let wheel_y = ui.input(|i| i.smooth_scroll_delta.y);
                            egui::ScrollArea::horizontal()
                                .id_salt("contextual_sticker_suggest_scroll")
                                .max_width(scroll_w)
                                .max_height(64.0)
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                )
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    if wheel_y.abs() > 0.1
                                        && ui.rect_contains_pointer(ui.max_rect())
                                    {
                                        ui.scroll_with_delta(Vec2::new(wheel_y, 0.0));
                                    }
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 10.0;
                                        for (idx, item) in items.iter().enumerate() {
                                            let (key, url) = sticker_address(item.cate_id, item.sticker_id);

                                            self.request_sticker_image(key.clone(), url);

                                            let (cell_rect, cell_resp) = ui.allocate_exact_size(
                                                Vec2::new(62.0, 62.0),
                                                Sense::click(),
                                            );
                                            let hovered = cell_resp.hovered();
                                            let is_kb_sel = selected_idx == Some(idx);
                                            if hovered || is_kb_sel {
                                                ui.painter().rect_filled(
                                                    cell_rect,
                                                    CornerRadius::same(10),
                                                    if is_kb_sel {
                                                        pal.primary.linear_multiply(0.18)
                                                    } else {
                                                        pal.bg_hover
                                                    },
                                                );
                                                ui.painter().rect_stroke(
                                                    cell_rect,
                                                    CornerRadius::same(10),
                                                    Stroke::new(1.3_f32, pal.primary),
                                                    egui::StrokeKind::Middle,
                                                );
                                            }

                                            if let Some(tex) = self.sticker_textures.get(&key) {
                                                let [tw, th] = tex.resolution();
                                                let tw_f = (tw.max(1)) as f32;
                                                let th_f = (th.max(1)) as f32;
                                                let box_side = if hovered || is_kb_sel {
                                                    58.0_f32
                                                } else {
                                                    54.0_f32
                                                };
                                                let scale =
                                                    (box_side / tw_f).min(box_side / th_f);
                                                let draw_size =
                                                    Vec2::new(tw_f * scale, th_f * scale);
                                                let img_rect = Rect::from_center_size(
                                                    cell_rect.center(),
                                                    draw_size,
                                                );
                                                ui.painter().image(
                                                    tex.id(),
                                                    img_rect,
                                                    Rect::from_min_max(
                                                        Pos2::ZERO,
                                                        Pos2::new(1.0, 1.0),
                                                    ),
                                                    Color32::WHITE,
                                                );
                                            } else {
                                                ui.painter().rect_filled(
                                                    cell_rect.shrink(6.0),
                                                    CornerRadius::same(8),
                                                    pal.bg_elevated,
                                                );
                                                ui.painter().text(
                                                    cell_rect.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    truncate_chars(&item.label, 8),
                                                    role_font(TextRole::Caption),
                                                    pal.text_muted,
                                                );
                                            }

                                            if cell_resp
                                                .on_hover_cursor(CursorIcon::PointingHand)
                                                .on_hover_text_named(
                                                    "Bấm để gửi nhãn dán (hoặc dùng phím ↑ ← → Enter)",
                                                )
                                                .clicked()
                                            {
                                                send_item = Some(item.clone());
                                            }
                                        }
                                    });
                                });

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let (close_slot, close_resp) =
                                    ui.allocate_exact_size(Vec2::new(26.0, 62.0), Sense::click());
                                let close_center = close_slot.center();
                                if close_resp.hovered() {
                                    ui.painter()
                                        .circle_filled(close_center, 12.0, pal.bg_hover);
                                }
                                draw_lucide_icon(
                                    ui.painter(),
                                    close_center,
                                    lucide::X,
                                    13.5,
                                    if close_resp.hovered() {
                                        pal.text_primary
                                    } else {
                                        pal.text_muted
                                    },
                                );
                                if close_resp
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .on_hover_text_named("Ẩn thanh gợi ý nhãn dán (Esc)")
                                    .clicked()
                                {
                                    dismiss_clicked = true;
                                }

                                let (more_slot, more_resp) =
                                    ui.allocate_exact_size(Vec2::new(26.0, 62.0), Sense::click());
                                let more_center = more_slot.center();
                                if more_resp.hovered() {
                                    ui.painter()
                                        .circle_filled(more_center, 12.0, pal.bg_hover);
                                }
                                if is_loading_live {
                                    ui.put(
                                        Rect::from_center_size(more_center, Vec2::new(14.0, 14.0)),
                                        egui::Spinner::new().size(SPINNER_SIZE).color(pal.primary),
                                    );
                                } else {
                                    draw_lucide_icon(
                                        ui.painter(),
                                        more_center,
                                        lucide::SEARCH,
                                        13.0,
                                        if more_resp.hovered() {
                                            pal.primary
                                        } else {
                                            pal.text_muted
                                        },
                                    );
                                }
                                if more_resp
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .on_hover_text_named("Xem thêm nhãn dán cho từ khóa này")
                                    .clicked()
                                {
                                    open_search_clicked = true;
                                }
                            });
                        });
                    });
            });

        if open_search_clicked {
            self.stickers.search_typed(&self.acct.composer.input_message);
        }
        if dismiss_clicked {
            self.stickers.dismiss(&self.acct.composer.input_message);
            self.acct.composer.composer_sticker_selected = None;
            self.composer_focus_pending = true;
        }
        let send_item = if send_item.is_some() && self.send_gate_closed() { None } else { send_item };
        if let Some(chosen) = send_item {
            self.acct.composer.input_message.clear();
            self.stickers.forget_dismissed();
            self.acct.composer.composer_sticker_selected = None;
            self.composer_focus_pending = true;
            if let Some(tx) = WORKER_TX.get() {
                let _ = tx.send(send_command(self.stamp(), thread_id, is_group, &chosen));
            }
        }
    }


    pub(super) fn sticker_tab_salt(&self) -> u64 {
        match self.stickers.tab {
            StickerTab::Popular => 1,
            StickerTab::Onion => 2,
            StickerTab::Search => 3,
            StickerTab::Store => 4,
            StickerTab::Emoji => 5,
            StickerTab::Pack(cid) => 1000 + cid,
        }
    }
}

/// Geometry calculated for [`ZaloGuiApp::render_sticker_picker_popover`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct StickerPopoverLayout {
    pub rect: Rect,
    pub cols: usize,
    pub cell_size: f32,
    pub grid_gap: f32,
}

/// Compute non-clipping popover bounds anchored above `composer_rect` within `screen_rect`.
pub(super) fn compute_sticker_popover_layout(
    screen_rect: Rect,
    composer_rect: Rect,
    expanded: bool,
) -> StickerPopoverLayout {
    let screen = (screen_rect.width(), screen_rect.height());
    let composer = composer_rect.left_top() - screen_rect.min;
    let panel = StickerPanel::fit(screen, (composer.x, composer.y), expanded);
    let corner = screen_rect.min + Vec2::new(panel.left, panel.top);
    StickerPopoverLayout {
        rect: Rect::from_min_size(corner, Vec2::new(panel.width, panel.height)),
        cols: panel.cols,
        cell_size: panel.cell,
        grid_gap: panel.gap,
    }
}

fn render_loading_note(ui: &mut egui::Ui, text: &str, pal: &ThemePalette) {
    ui.vertical_centered(|ui| {
        ui.add_space(48.0);
        ui.spinner();
        ui.add_space(6.0);
        ui.label(RichText::new(text).role(TextRole::Label).color(pal.text_muted));
    });
}

/// Say that something did not load. Returns whether to try again.
fn render_retry_note(ui: &mut egui::Ui, text: &str, retry: &str, pal: &ThemePalette) -> bool {
    let clicked = ui.vertical_centered(|ui| {
        ui.add_space(40.0);
        ui.label(RichText::new(text).role(TextRole::Label).color(pal.text_muted));
        ui.add_space(8.0);
        let label = RichText::new(format!("{} {retry}", lucide::REFRESH)).role(TextRole::Label).color(pal.text_primary);
        let button = egui::Button::new(label)
            .fill(pal.bg_input)
            .stroke(Stroke::new(1.0_f32, pal.border))
            .corner_radius(CornerRadius::same(8));
        ui.add(button).on_hover_cursor(CursorIcon::PointingHand).clicked()
    });
    clicked.inner
}

fn ui_ctx_or(ctx: &egui::Context) -> &egui::Context {
    ctx
}

fn sticker_mode_tab_btn(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    active: bool,
    pal: &ThemePalette,
) -> egui::Response {
    let text_col = if active { pal.primary } else { pal.text_secondary };
    let btn = egui::Button::new(
        RichText::new(format!("{icon} {label}"))
            .role(TextRole::Label)
            .color(text_col)
            .strong(),
    )
    .fill(if active { pal.bg_selected } else { Color32::TRANSPARENT })
    .stroke(NO_BUTTON_OUTLINE)
    .corner_radius(CornerRadius::same(8))
    .min_size(Vec2::new(0.0, 28.0));
    ui.add(btn).on_hover_cursor(CursorIcon::PointingHand)
}

fn render_pack_subheader(
    ui: &mut egui::Ui,
    title: &str,
    count: usize,
    show_remove: bool,
    pal: &ThemePalette,
) -> bool {
    let mut remove_clicked = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(
            RichText::new(title)
                .role(TextRole::Label)
                .color(pal.text_primary)
                .strong(),
        );
        if count > 0 {
            egui::Frame::new()
                .fill(pal.bg_input_track)
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(count.to_string())
                            .role(TextRole::Caption)
                            .color(pal.text_muted),
                    );
                });
        }
        if show_remove {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let del_btn = egui::Button::new(
                    RichText::new(format!("{} Xoá", lucide::TRASH_2))
                        .role(TextRole::Label)
                        .color(pal.danger)
                        .strong(),
                )
                .fill(pal.soft_tint(pal.danger))
                .stroke(NO_BUTTON_OUTLINE)
                .corner_radius(CornerRadius::same(6))
                .min_size(Vec2::new(0.0, 22.0));
                if ui
                    .add(del_btn)
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text_named("Gỡ bộ nhãn khỏi thanh nhanh")
                    .clicked()
                {
                    remove_clicked = true;
                }
            });
        }
    });
    remove_clicked
}

fn paint_dock_pack_tile(
    painter: &egui::Painter,
    rect: Rect,
    active: bool,
    hovered: bool,
    tex: Option<&TextureHandle>,
    pal: &ThemePalette,
) {
    if active {
        painter.rect_filled(rect, CornerRadius::same(8), pal.bg_selected);
        painter.rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.5_f32, pal.primary),
            egui::StrokeKind::Middle,
        );
    } else if hovered {
        painter.rect_filled(rect, CornerRadius::same(8), pal.bg_hover);
    }
    if let Some(tex) = tex {
        paint_aspect_texture(painter, tex, rect, 26.0);
    } else {
        draw_icon_sticker(
            painter,
            rect.center(),
            15.0,
            if active { pal.primary } else { pal.text_muted },
        );
    }
}

fn paint_aspect_texture(
    painter: &egui::Painter,
    tex: &TextureHandle,
    container: Rect,
    max_side: f32,
) {
    let [tw, th] = tex.resolution();
    let tw_f = tw.max(1) as f32;
    let th_f = th.max(1) as f32;
    let scale = (max_side / tw_f).min(max_side / th_f);
    let draw_rect = Rect::from_center_size(container.center(), Vec2::new(tw_f * scale, th_f * scale));
    painter.image(
        tex.id(),
        draw_rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
}

fn draw_expand_arrows_icon(painter: &egui::Painter, center: Pos2, expanded: bool, color: Color32) {
    let s = Stroke::new(1.4_f32, color);
    let d = 5.0_f32;
    if expanded {
        painter.line_segment(
            [Pos2::new(center.x - d, center.y + d), Pos2::new(center.x - 1.5, center.y + 1.5)],
            s,
        );
        painter.line_segment(
            [Pos2::new(center.x + d, center.y - d), Pos2::new(center.x + 1.5, center.y - 1.5)],
            s,
        );
        painter.line_segment(
            [Pos2::new(center.x - 1.5, center.y + 1.5), Pos2::new(center.x - 5.0, center.y + 1.5)],
            s,
        );
        painter.line_segment(
            [Pos2::new(center.x - 1.5, center.y + 1.5), Pos2::new(center.x - 1.5, center.y + 5.0)],
            s,
        );
        painter.line_segment(
            [Pos2::new(center.x + 1.5, center.y - 1.5), Pos2::new(center.x + 5.0, center.y - 1.5)],
            s,
        );
        painter.line_segment(
            [Pos2::new(center.x + 1.5, center.y - 1.5), Pos2::new(center.x + 1.5, center.y - 5.0)],
            s,
        );
    } else {
        painter.line_segment(
            [Pos2::new(center.x - d, center.y + d), Pos2::new(center.x + d, center.y - d)],
            s,
        );
        painter.line_segment(
            [Pos2::new(center.x + 1.5, center.y - d), Pos2::new(center.x + d, center.y - d)],
            s,
        );
        painter.line_segment(
            [Pos2::new(center.x + d, center.y - 1.5), Pos2::new(center.x + d, center.y - d)],
            s,
        );
        painter.line_segment(
            [Pos2::new(center.x - 1.5, center.y + d), Pos2::new(center.x - d, center.y + d)],
            s,
        );
        painter.line_segment(
            [Pos2::new(center.x - d, center.y + 1.5), Pos2::new(center.x - d, center.y + d)],
            s,
        );
    }
}
