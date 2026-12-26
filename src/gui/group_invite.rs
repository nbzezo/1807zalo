//! "Thêm thành viên" dialog: pick friends and add them to the group whose info panel is open.

use super::*;
use crate::app_core::model::group_invite::{self as model, invite_answered, GroupInvite, Host, InviteTold};
use crate::group_invite::{Candidate, InviteOutcome};

const ROW_HEIGHT: f32 = 40.0;

impl ZaloGuiApp {
    fn request_group_members(&mut self, group_id: &str) {
        if self.acct.thread_data.fetching_group_members.insert(group_id.to_string()) {
            if let Some(tx) = WORKER_TX.get() {
                let _ = tx.send(WorkerCmd::FetchGroupMembers { group_id: group_id.to_string() });
            }
        }
    }

    pub(super) fn open_group_invite(&mut self, group_id: &str, group_name: &str) {
        self.request_group_members(group_id);
        self.acct.dialogs.group_invite = Some(GroupInvite::new(group_id, group_name));
    }

    fn refresh_group_invite_rows(&self, dialog: &mut GroupInvite) {
        let profile = &self.acct.profile;
        let host = Host { uin: &self.user_uin, send2me_id: &profile.send2me_id, friend_ids: &profile.friend_ids };
        dialog.refresh(&self.acct.thread_data, host, |t| self.is_thread_hidden_locked(&t.id, t.presentation.hidden));
    }

    pub(super) fn render_group_invite(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let Some(mut dialog) = self.acct.dialogs.group_invite.take() else {
            return;
        };
        self.refresh_group_invite_rows(&mut dialog);
        let screen = ctx.content_rect();
        let width = (screen.width() - 48.0).clamp(240.0, 400.0);
        let list_height = (screen.height() - 300.0).clamp(120.0, 340.0);
        let mut open = true;
        let mut cancel = false;
        let mut send = false;
        egui::Window::new(model::TITLE)
            .id(Id::unique("group_invite_dialog"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(width)
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.label(
                    RichText::new(dialog.group_line())
                        .role(TextRole::Label)
                        .color(pal.text_secondary),
                );
                ui.add_enabled_ui(!dialog.sending, |ui| {
                    controls::search_field(ui, pal, &mut dialog.query, model::SEARCH_HINT, model::SEARCH_NAME, width);
                    if !dialog.selected.is_empty() {
                        let mut removed = None;
                        egui::ScrollArea::vertical().id_salt("group_invite_selected").max_height(64.0).show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                for (id, name) in &dialog.selected {
                                    if controls::removable_chip(ui, pal, name, None).clicked() {
                                        removed = Some(id.clone());
                                    }
                                }
                            });
                        });
                        dialog.selected.retain(|(id, _)| Some(id) != removed.as_ref());
                    }
                    let mut toggled = None;
                    egui::ScrollArea::vertical()
                        .id_salt("group_invite_friends")
                        .max_height(list_height)
                        .min_scrolled_height(list_height)
                        .auto_shrink([false, false])
                        .show_rows(ui, ROW_HEIGHT, dialog.rows.len(), |ui, range| {
                            if dialog.rows.is_empty() {
                                controls::empty_state(ui, pal, lucide::USERS, model::NOBODY.0, model::NOBODY.1);
                            }
                            for row in dialog.rows.get(range).unwrap_or_default() {
                                let mut checked = dialog.picked(&row.id);
                                if self.group_invite_row(ui, pal, row, &mut checked) {
                                    toggled = Some((row.id.clone(), row.name.clone()));
                                }
                            }
                        });
                    if let Some((id, name)) = toggled {
                        dialog.toggle(&id, &name);
                    }
                });
                if !dialog.error.is_empty() {
                    controls::notice(ui, pal, controls::Tone::Danger, &dialog.error, None);
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    cancel = controls::secondary_button(ui, pal, model::CLOSE, true).clicked();
                    send = controls::primary_button(ui, pal, &dialog.button(), dialog.is_ready()).clicked();
                });
            });
        if send {
            let command = dialog.command(&self.user_uin, crate::account_manager::account_epoch());
            dialog.asked(WORKER_TX.get().is_some_and(|tx| tx.send(command).is_ok()));
        }
        if open && !cancel {
            self.acct.dialogs.group_invite = Some(dialog);
        }
    }

    fn group_invite_row(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, row: &Candidate, checked: &mut bool) -> bool {
        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_HEIGHT), Sense::click());
        let mut changed = response.clicked();
        if changed {
            *checked = !*checked;
        }
        if response.hovered() {
            ui.painter().rect_filled(rect, CornerRadius::same(6), pal.bg_hover);
        }
        let mut row_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(8.0, 0.0))).layout(Layout::left_to_right(Align::Center)));
        changed |= controls::round_check(&mut row_ui, pal, checked, true, &row.name).changed();
        let (avatar, _) = row_ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
        paint_user_avatar(
            row_ui.painter(),
            (avatar.center(), 15.0),
            &row.name,
            false,
            row.avatar.as_deref(),
            &self.sticker_textures,
            &mut self.loading_stickers,
        );
        row_ui.add(egui::Label::new(RichText::new(crate::text_norm::nfc(&row.name)).role(TextRole::Body).color(pal.text_primary)).truncate().selectable(false));
        changed
    }

    pub(super) fn accept_group_invite(&mut self, group_id: &str, result: Result<InviteOutcome, String>) {
        let acct = &mut self.acct;
        match invite_answered(&mut acct.dialogs.group_invite, group_id, result, &acct.thread_data.threads) {
            InviteTold::Done(text) => self.show_toast(text),
            InviteTold::Refused(text) => self.show_error_toast(text, None),
            InviteTold::Failed(text) => {
                if let Some(text) = text {
                    self.show_error_toast(text, None);
                }
                return;
            }
        }
        self.request_group_members(group_id);
    }
}
