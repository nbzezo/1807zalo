//! "Thêm thành viên" dialog: pick friends and add them to the group whose info panel is open.

use super::*;
use crate::group_invite::{candidates, Candidate};

const ROW_HEIGHT: f32 = 40.0;

/// Inputs the candidate list was built from: query, thread, friend and member counts.
type ListKey = (String, usize, usize, usize);

pub(crate) struct GroupInviteUi {
    group_id: String,
    group_name: String,
    query: String,
    selected: Vec<(String, String)>,
    sending: bool,
    error: String,
    rows: Vec<Candidate>,
    rows_key: Option<ListKey>,
}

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
        self.acct.dialogs.group_invite = Some(GroupInviteUi {
            group_id: group_id.to_string(),
            group_name: group_name.to_string(),
            query: String::new(),
            selected: Vec::new(),
            sending: false,
            error: String::new(),
            rows: Vec::new(),
            rows_key: None,
        });
    }

    fn refresh_group_invite_rows(&self, dialog: &mut GroupInviteUi) {
        let data = &self.acct.thread_data;
        let profile = &self.acct.profile;
        let members = data.group_members_map.get(&dialog.group_id).map(Vec::as_slice).unwrap_or_default();
        let key = (dialog.query.clone(), data.threads.len(), profile.friend_ids.len(), members.len());
        if dialog.rows_key.as_ref() == Some(&key) {
            return;
        }
        dialog.rows = candidates(&data.threads, &profile.friend_ids, members, &self.user_uin, &profile.send2me_id, &dialog.query);
        dialog.rows.retain(|row| {
            let hidden = data.threads.iter().find(|t| t.id == row.id).is_some_and(|t| t.presentation.hidden);
            !self.is_thread_hidden(&row.id, hidden) || self.acct.dialogs.unlocked_hidden_threads.contains(&row.id)
        });
        dialog.selected.retain(|(id, _)| !members.iter().any(|member| member.id == *id));
        dialog.rows_key = Some(key);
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
        egui::Window::new("Thêm thành viên")
            .id(Id::unique("group_invite_dialog"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(width)
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.label(
                    RichText::new(format!("Nhóm: {}", truncate_chars(&dialog.group_name, 40)))
                        .role(TextRole::Label)
                        .color(pal.text_secondary),
                );
                ui.add_enabled_ui(!dialog.sending, |ui| {
                    controls::search_field(ui, pal, &mut dialog.query, "Tìm bạn bè theo tên", "Tìm bạn bè để thêm", width);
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
                    egui::ScrollArea::vertical()
                        .id_salt("group_invite_friends")
                        .max_height(list_height)
                        .min_scrolled_height(list_height)
                        .auto_shrink([false, false])
                        .show_rows(ui, ROW_HEIGHT, dialog.rows.len(), |ui, range| {
                            if dialog.rows.is_empty() {
                                controls::empty_state(ui, pal, lucide::USERS, "Không có bạn bè phù hợp", "Chỉ hiện bạn bè chưa ở trong nhóm.");
                            }
                            for row in dialog.rows.get(range).unwrap_or_default() {
                                let mut checked = dialog.selected.iter().any(|(id, _)| *id == row.id);
                                if self.group_invite_row(ui, pal, row, &mut checked) {
                                    if checked {
                                        dialog.selected.push((row.id.clone(), row.name.clone()));
                                    } else {
                                        dialog.selected.retain(|(id, _)| *id != row.id);
                                    }
                                }
                            }
                        });
                });
                if !dialog.error.is_empty() {
                    controls::notice(ui, pal, controls::Tone::Danger, &dialog.error, None);
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    cancel = controls::secondary_button(ui, pal, "Đóng", true).clicked();
                    let count = dialog.selected.len();
                    let text = if dialog.sending { "Đang thêm…".to_string() } else { format!("Thêm ({count})") };
                    send = controls::primary_button(ui, pal, &text, count > 0 && !dialog.sending).clicked();
                });
            });
        if send {
            let sent = WORKER_TX.get().is_some_and(|tx| {
                tx.send(WorkerCmd::InviteToGroup {
                    uin: self.user_uin.clone(),
                    activation_gen: crate::account_manager::account_epoch(),
                    group_id: dialog.group_id.clone(),
                    user_ids: dialog.selected.iter().map(|(id, _)| id.clone()).collect(),
                })
                .is_ok()
            });
            dialog.sending = sent;
            dialog.error = if sent { String::new() } else { "Không gửi được yêu cầu. Hãy thử lại.".into() };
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

    pub(super) fn accept_group_invite(&mut self, group_id: &str, result: Result<crate::group_invite::InviteOutcome, String>) {
        let open = self.acct.dialogs.group_invite.as_ref().is_some_and(|dialog| dialog.sending && dialog.group_id == group_id);
        match result {
            Ok(outcome) => {
                if open {
                    self.acct.dialogs.group_invite = None;
                }
                let text = outcome.summary(|id| {
                    let friend = self.acct.thread_data.threads.iter().find(|t| !t.is_group && t.id == id);
                    friend.map_or_else(|| "Người dùng Zalo".to_string(), |t| t.name.clone())
                });
                if outcome.rejected.is_empty() {
                    self.show_toast(text);
                } else {
                    self.show_error_toast(text, None);
                }
                self.request_group_members(group_id);
            }
            Err(error) => {
                let text = format!("Không thêm được thành viên: {error}");
                match self.acct.dialogs.group_invite.as_mut().filter(|_| open) {
                    Some(dialog) => {
                        dialog.sending = false;
                        dialog.error = text;
                    }
                    None => self.show_error_toast(text, None),
                }
            }
        }
    }
}
