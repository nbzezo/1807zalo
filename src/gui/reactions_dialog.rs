//! "Who reacted" dialog opened by clicking a message's reaction pill.
//!
//! The list is built only from the reaction ledger (`ReactionSummary::reactor_ids`), so every name
//! shown is a sender Zalo really reported. Counts that no known reactor explains (the part of a
//! history snapshot that has no per-user event) are listed as "Chưa rõ người thả" instead of
//! being attributed to anybody.

use super::*;
use crate::app_core::model::message_actions::{Me, Reactors};

impl ZaloGuiApp {
    pub(super) fn render_reactions_dialog(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let Some((thread_id, msg_id)) = self.acct.dialogs.reactions_dialog.clone() else {
            return;
        };
        let me = Me { uin: &self.user_uin, name: &self.user_name, avatar: self.user_avatar.as_deref() };
        let Some(Reactors { total, tabs, tab, rows }) =
            self.acct.thread_data.reactors(&thread_id, &msg_id, self.acct.dialogs.reactions_tab, me)
        else {
            self.acct.dialogs.reactions_dialog = None;
            return;
        };

        let screen = ctx.content_rect();
        let dlg_w = (screen.width() - 24.0).clamp(240.0, 340.0);
        let dlg_h = (screen.height() - 32.0).clamp(240.0, 380.0);
        let mut open = true;
        let mut close_dialog = false;
        let mut next_tab = tab;
        egui::Window::new("Cảm xúc")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(dlg_w, dlg_h))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("Tất cả {total}")).role(TextRole::Label).strong(),
                            )
                            .selected(tab.is_none()),
                        )
                        .clicked()
                    {
                        next_tab = None;
                    }
                    for s in &tabs {
                        let kind = s.kind;
                        let label = RichText::new(s.count.to_string()).role(TextRole::Label).strong();
                        let tex_key = crate::ui_core::reaction_pictures::emoji_to_tex_key(&s.emoji);
                        let button = match (!tex_key.is_empty())
                            .then(|| self.emoji_textures.get(tex_key))
                            .flatten()
                        {
                            Some(tex) => egui::Button::image_and_text(
                                egui::Image::new(tex).fit_to_exact_size(Vec2::splat(16.0)),
                                label,
                            ),
                            None => egui::Button::new(
                                RichText::new(format!("{} {}", s.emoji, s.count)).role(TextRole::Label),
                            ),
                        };
                        if ui.add(button.selected(tab == Some(kind))).clicked() {
                            next_tab = Some(kind);
                        }
                    }
                    if total > 0 {
                        let clear_btn = ui.add(
                            egui::Button::new(
                                RichText::new(format!("{} Bỏ thả cảm xúc", lucide::X))
                                    .role(TextRole::Label)
                                    .color(pal.danger_text),
                            ),
                        );
                        if clear_btn.clicked() {
                            self.status_msg = "Đang bỏ thả cảm xúc…".into();
                            let found = self.acct.thread_data.threads.iter().find(|t| t.id == thread_id);
                            let found = found.and_then(|t| Some((t, t.messages.iter().find(|m| m.id == msg_id)?)));
                            if let (Some((thread, msg)), Some(tx)) = (found, WORKER_TX.get()) {
                                let _ = tx.send(WorkerCmd::React {
                                    origin: crate::account_manager::AccountStamp::new(self.user_uin.clone(), self.active_account_epoch),
                                    to_id: thread_id.clone(),
                                    is_group: thread.is_group,
                                    msg: msg.clone(),
                                    reaction: crate::chat::CLEAR_REACTION_CODE.to_string(),
                                });
                            }
                            close_dialog = true;
                        }
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if rows.is_empty() {
                            ui.label(
                                RichText::new("Chưa có dữ liệu cảm xúc.")
                                    .color(pal.text_muted)
                                    .role(TextRole::Label),
                            );
                        }
                        for row in &rows {
                            ui.horizontal(|ui| {
                                let (av_rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                                if row.who.is_none() {
                                    ui.painter().circle_filled(
                                        av_rect.center(),
                                        17.0,
                                        pal.bg_input,
                                    );
                                    ui.painter().text(
                                        av_rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        "?",
                                        icon_font(15.0),
                                        pal.text_muted,
                                    );
                                } else {
                                    paint_user_avatar(
                                        ui.painter(),
                                        (av_rect.center(), 17.0),
                                        row.name(),
                                        false,
                                        row.who.as_ref().and_then(|(_, avatar)| avatar.as_deref()),
                                        &self.sticker_textures,
                                        &mut self.loading_stickers,
                                    );
                                }
                                ui.add_space(6.0);
                                ui.label(RichText::new(crate::text_norm::nfc(row.name())).role(TextRole::Body).color(
                                    if row.who.is_none() {
                                        pal.text_muted
                                    } else {
                                        pal.text_primary
                                    },
                                ));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    for (emoji, n) in &row.emoji {
                                        if *n > 1 {
                                            ui.label(
                                                RichText::new(n.to_string())
                                                    .role(TextRole::Label)
                                                    .color(pal.text_secondary),
                                            );
                                        }
                                        let tex_key = crate::ui_core::reaction_pictures::emoji_to_tex_key(emoji);
                                        match (!tex_key.is_empty())
                                            .then(|| self.emoji_textures.get(tex_key))
                                            .flatten()
                                        {
                                            Some(tex) => {
                                                ui.add(
                                                    egui::Image::new(tex)
                                                        .fit_to_exact_size(Vec2::splat(20.0)),
                                                );
                                            }
                                            None => {
                                                ui.label(RichText::new(emoji).role(TextRole::Title));
                                            }
                                        }
                                    }
                                });
                            });
                            ui.add_space(4.0);
                        }
                    });
            });
        self.acct.dialogs.reactions_tab = next_tab;
        if !open || close_dialog {
            self.acct.dialogs.reactions_dialog = None;
        }
    }
}
