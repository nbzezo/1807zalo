//! Opening a message that may not be in RAM yet (wave 4c.2): look it up in the open
//! conversation, else load the stored block that joins it to the loaded rows, then scroll to it.
//! Also the "Quay lại chỗ đang đọc" bar that returns to the message the user jumped from.

use super::*;
use crate::history_jump::{
    JumpOutcome, AMBIGUOUS_MESSAGE, FAILED_MESSAGE, LOOKING, LOOKING_AFTER_SECS, MISSING_MESSAGE,
};

impl ZaloGuiApp {
    /// Scroll to `reference` in the open conversation `thread_id`, loading it from SQLite when
    /// it is not in RAM. `from` is the message the user jumped from; it becomes the way back.
    pub(super) fn open_message(&mut self, thread_id: &str, reference: String, from: Option<String>, highlight_secs: u64) {
        match self.resolve_quote(thread_id, &reference) {
            crate::quote_index::QuoteLookup::Duplicate => self.show_toast(AMBIGUOUS_MESSAGE),
            crate::quote_index::QuoteLookup::Unique(_) => {
                self.start_quote_jump(thread_id, reference, from, highlight_secs);
            }
            crate::quote_index::QuoteLookup::Missing => self.request_stored_message(thread_id, &reference, from),
        }
    }

    fn start_quote_jump(&mut self, thread_id: &str, reference: String, from: Option<String>, highlight_secs: u64) {
        if let Some(from) = from.filter(|f| *f != reference) {
            self.history_jump.set_return_point(thread_id, &from);
        }
        self.filter_starred_only = false;
        self.acct.dialogs.in_chat_search_open = false;
        self.acct.dialogs.in_chat_search_query.clear();
        self.acct.thread_data.quote_jump = Some(QuoteJump::new(thread_id, reference, highlight_secs));
    }

    fn request_stored_message(&mut self, thread_id: &str, reference: &str, from: Option<String>) {
        let Some(thread) = self
            .acct.thread_data.threads
            .get(self.acct.thread_data.selected_thread_index)
            .filter(|t| t.id == thread_id)
        else {
            return;
        };
        let Some(worker) = WORKER_TX.get() else {
            return;
        };
        let anchors = crate::history_jump::anchor_ids(&thread.messages);
        let request = self.history_jump.begin(
            &self.user_uin,
            thread_id,
            crate::account_manager::account_epoch(),
            crate::history_coverage::generation(thread_id),
            reference,
            from,
        );
        if worker.send(WorkerCmd::LoadAroundMessage { request, anchors }).is_err() {
            self.history_jump.not_sent();
        }
    }

    /// Note over the messages while the message of a jump is looked up in the store.
    pub(super) fn show_jump_search(&self, ui: &egui::Ui, thread_id: &str) {
        let looks = self.history_jump.looks_in(thread_id);
        let waited = ui.ctx().animate_bool_with_time(Id::unique("jump_search_wait"), looks, LOOKING_AFTER_SECS);
        if !looks || waited < 1.0 {
            return;
        }
        let pal = self.palette();
        let place = ui.available_rect_before_wrap();
        egui::Area::new(Id::unique("jump_search_note"))
            .order(egui::Order::Middle)
            .pivot(egui::Align2::CENTER_TOP)
            .fixed_pos(Pos2::new(place.center().x, place.top() + 10.0))
            .interactable(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(pal.bg_elevated)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(10, 5))
                    .stroke_inside()
                    .show(ui, |ui| {
                        let text = RichText::new(LOOKING).role(TextRole::Label).color(pal.text_secondary);
                        ui.add(egui::Label::new(text).extend());
                    });
            });
    }

    /// Apply a jump reply if it is still current: merge the block, then scroll to the target.
    pub(super) fn on_around_message_loaded(
        &mut self,
        ctx: &egui::Context,
        request: crate::history_jump::JumpRequest,
        outcome: JumpOutcome,
    ) {
        let Some(thread_id) = self.acct.thread_data.threads.get(self.acct.thread_data.selected_thread_index).map(|t| t.id.clone()) else {
            return;
        };
        let Some(done) = self.history_jump.finish(
            &request,
            &self.user_uin,
            &thread_id,
            crate::account_manager::account_epoch(),
            crate::history_coverage::generation(&thread_id),
        ) else {
            return;
        };
        match outcome {
            JumpOutcome::Loaded { thread, .. } => {
                ensure_cjk_font(ctx, thread_texts(std::slice::from_ref(&*thread)));
                self.acct.thread_data.add_jump_block(*thread);
                self.chat_data_version.bump();
                match self.resolve_quote(&thread_id, &done.request.reference) {
                    crate::quote_index::QuoteLookup::Unique(_) => {
                        self.start_quote_jump(&thread_id, done.request.reference, done.from, 3);
                        ctx.request_repaint();
                    }
                    crate::quote_index::QuoteLookup::Duplicate => self.show_toast(AMBIGUOUS_MESSAGE),
                    crate::quote_index::QuoteLookup::Missing => self.show_toast(MISSING_MESSAGE),
                }
            }
            JumpOutcome::Missing => self.show_toast(MISSING_MESSAGE),
            JumpOutcome::Ambiguous => self.show_toast(AMBIGUOUS_MESSAGE),
            JumpOutcome::TooFar { target_ts } => {
                self.show_toast(crate::history_jump::too_far_message(target_ts));
            }
            JumpOutcome::Failed => {
                self.show_toast_kind(FAILED_MESSAGE, super::toast::ToastKind::Warning);
            }
        }
    }

    /// Bar above the chat with "Quay lại chỗ đang đọc" after a jump; hidden otherwise.
    pub(super) fn show_jump_return_bar(&mut self, ui: &mut egui::Ui, thread_id: &str) {
        if self.history_jump.return_point(thread_id).is_none() {
            return;
        }
        let pal = self.palette();
        let mut go_back = false;
        let mut dismiss = false;
        egui::Frame::new()
            .fill(pal.bg_sidebar)
            .stroke(Stroke::new(1.0_f32, pal.border))
            .inner_margin(Margin::symmetric(18, 6))
            .stroke_inside()
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let back = egui::Button::new(
                        RichText::new("↩ Quay lại chỗ đang đọc")
                            .role(TextRole::Label)
                            .color(pal.text_secondary)
                            .strong(),
                    )
                    .fill(pal.bg_elevated)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(CornerRadius::same(6));
                    go_back = ui
                        .add(back)
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text_named("Về lại tin nhắn trước khi nhảy tới tin gốc")
                        .clicked();
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        dismiss = ui
                            .add(egui::Button::new(
                                RichText::new(lucide::X).role(TextRole::Label).color(pal.text_muted),
                            ).frame(false))
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text_named("Ẩn")
                            .clicked();
                    });
                });
            });
        if go_back {
            if let Some(point) = self.history_jump.take_return_point() {
                self.open_message(&point.thread_id, point.reference, None, 3);
                ui.ctx().request_repaint();
            }
        } else if dismiss {
            self.history_jump.take_return_point();
        }
    }
}
