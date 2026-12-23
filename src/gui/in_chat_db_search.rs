//! In-chat search over stored history (wave 4c.3): starts the background scan when typing
//! pauses, adds stored-only hits to the result count, and lists them under the search bar.
//! Picking one opens it through the jump of wave 4c.2.

use super::*;
use crate::in_chat_db_search::{progress_line, DbSearchRequest, SearchKey};

/// Characters of a stored hit's text shown in the list.
const SNIPPET_CHARS: usize = 120;

impl ZaloGuiApp {
    /// Follow the chat filter for this frame and start a scan once typing pauses. Returns how
    /// many stored hits are not in RAM, to add to the RAM result count.
    pub(super) fn in_chat_db_search_frame(&mut self, ctx: &egui::Context, thread_id: &str, version: u64) -> usize {
        let query = if self.acct.dialogs.in_chat_search_open {
            self.acct.dialogs.in_chat_search_query.as_str()
        } else {
            ""
        };
        let key = SearchKey::filtering(&self.user_uin, thread_id, query, self.filter_starred_only);
        let now = ctx.input(|i| i.time);
        let filtering = key.is_some();
        if let Some(request) =
            self.in_chat_db_search
                .observe(key, crate::account_manager::account_epoch(), now)
        {
            self.start_in_chat_db_search(ctx, request);
        } else if filtering {
            let wait = self.in_chat_db_search.wait_left(now);
            if wait > 0.0 {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
            }
        }
        let messages = self
            .acct.thread_data.threads
            .get(self.acct.thread_data.selected_thread_index)
            .map_or(&[][..], |t| t.messages.as_slice());
        self.in_chat_db_search.outside_ram(version, messages).len()
    }

    fn start_in_chat_db_search(&self, ctx: &egui::Context, request: DbSearchRequest) {
        let db = crate::store::db_path_for_account(&request.key.account);
        let tx = self.event_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let batch = crate::store::MessageStore::open_no_migrate(&db)
                .and_then(|store| {
                    crate::in_chat_db_search::scan(
                        &store,
                        &request.key.thread_id,
                        &request.key.query,
                        request.key.starred_only,
                        request.from,
                    )
                })
                .map_err(|e| crate::logger::log_error("in_chat_db_search", &format!("scan failed: {e}")))
                .ok();
            let _ = tx.send(GuiEvent::InChatDbSearchDone { request, batch });
            ctx.request_repaint();
        });
    }

    /// Stored results under the search bar: progress, "Tìm tiếp tin cũ hơn", and the hits that
    /// are not in RAM. Hidden when the view does not filter.
    pub(super) fn show_in_chat_db_results(&mut self, ui: &mut egui::Ui, thread_id: &str, version: u64, ram_count: usize) {
        let query = if self.acct.dialogs.in_chat_search_open {
            self.acct.dialogs.in_chat_search_query.as_str()
        } else {
            ""
        };
        if SearchKey::filtering(&self.user_uin, thread_id, query, self.filter_starred_only).is_none() {
            return;
        }
        let messages = self
            .acct.thread_data.threads
            .get(self.acct.thread_data.selected_thread_index)
            .map_or(&[][..], |t| t.messages.as_slice());
        let hits = self.in_chat_db_search.outside_ram(version, messages).to_vec();
        let searching = self.in_chat_db_search.is_searching();
        let failed = self.in_chat_db_search.failed();
        let progress = progress_line(
            self.in_chat_db_search.oldest_ts(),
            self.in_chat_db_search.reached_start(),
            ram_count + hits.len(),
        );
        let can_continue = self.in_chat_db_search.can_continue();
        if hits.is_empty() && !searching && !failed && progress.is_none() {
            return;
        }
        let pal = self.palette();
        let mut open: Option<String> = None;
        let mut more = false;
        egui::Frame::new()
            .fill(pal.bg_sidebar)
            .stroke(Stroke::new(1.0_f32, pal.border))
            .inner_margin(Margin::symmetric(18, 6))
            .stroke_inside()
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let status = if searching {
                        "Đang tìm trong tin nhắn đã lưu trên máy…".to_string()
                    } else if failed {
                        "Không đọc được tin nhắn đã lưu trên máy.".to_string()
                    } else {
                        progress.clone().unwrap_or_else(|| {
                            format!("{} kết quả cũ hơn trong tin nhắn đã lưu", hits.len())
                        })
                    };
                    ui.label(RichText::new(status).role(TextRole::Label).color(pal.text_secondary));
                    if can_continue {
                        more = ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Tìm tiếp tin cũ hơn")
                                        .role(TextRole::Label)
                                        .color(pal.text_secondary)
                                        .strong(),
                                )
                                .fill(pal.bg_elevated)
                                .stroke(Stroke::new(1.0_f32, pal.border))
                                .corner_radius(CornerRadius::same(6)),
                            )
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked();
                    }
                });
                if hits.is_empty() {
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt(("in_chat_db_hits", thread_id))
                    .max_height(180.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for hit in &hits {
                            let when = crate::clock::local_datetime(hit.ts)
                                .map(|d| d.format("%d/%m/%Y %H:%M").to_string())
                                .unwrap_or_default();
                            let snippet: String = hit.text.replace('\n', " ").chars().take(SNIPPET_CHARS).collect();
                            let line = if hit.sender.is_empty() {
                                format!("{when} · {snippet}")
                            } else {
                                format!("{when} · {}: {snippet}", hit.sender)
                            };
                            let resp = ui
                                .add(
                                    egui::Label::new(
                                        RichText::new(line).role(TextRole::Body).color(pal.text_primary),
                                    )
                                    .truncate()
                                    .sense(Sense::click()),
                                )
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text_named("Mở tin nhắn này trong khung chat");
                            if resp.clicked() {
                                open = Some(hit.msg_id.clone());
                            }
                        }
                    });
            });
        if more {
            if let Some(request) = self.in_chat_db_search.more() {
                self.start_in_chat_db_search(ui.ctx(), request);
            }
        }
        if let Some(msg_id) = open {
            self.open_message(thread_id, msg_id, None, 3);
            ui.ctx().request_repaint();
        }
    }
}
