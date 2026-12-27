//! Notes pinned to the desktop ("Dán lên màn hình"), like Windows Sticky Notes: each one is
//! its own native window that reopens where the user left it, optionally above other apps.
//! Several can be open at once; the body and checklist are editable in place, unless the
//! same note is open in the app's editor, where the sticky turns read-only to avoid races.

use super::*;
use crate::app_core::model::note_stickies::{self, read_stickies, Sticky, StickyInput, MAX_STICKIES};
use crate::app_core::model::notes::store_anew;
use crate::app_core::model::withheld::FromConversation;
use crate::personal_notes::{PersonalNote, PersonalNotes, StickyPlacement};

fn with_notes<T>(account: &str, run: impl FnOnce(&PersonalNotes) -> anyhow::Result<T>) -> anyhow::Result<T> {
    let store = crate::store::MessageStore::open(&crate::store::db_path_for_account(account))?;
    let notes = PersonalNotes::new(&store.conn, account)?;
    run(&notes)
}

fn viewport_id(account: &str, note_id: i64) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(("note_sticky", account, note_id))
}

impl ZaloGuiApp {
    /// "Dán lên màn hình": open the note as its own window next to the app.
    pub(super) fn pin_note_to_desktop(&mut self, ctx: &egui::Context, note_id: i64) {
        let account = self.user_uin.clone();
        self.load_note_stickies(ctx);
        if self.notes_ui.data.stickies.is_pinned(note_id) {
            ctx.send_viewport_cmd_to(viewport_id(&account, note_id), egui::ViewportCommand::Focus);
            self.show_toast(note_stickies::ALREADY_THERE);
            return;
        }
        let corner = ctx.input(|input| input.viewport().outer_rect).map(|main| (main.right(), main.top()));
        let placement = match self.notes_ui.data.stickies.place_for(note_id, corner) {
            Ok(placement) => placement,
            Err(full) => {
                self.show_toast(full);
                return;
            }
        };
        match with_notes(&account, |notes| note_stickies::pin(notes, placement)) {
            Ok(note) => {
                self.notes_ui.data.stickies.pinned(placement, note, ctx.input(|input| input.time));
                self.show_toast(note_stickies::PINNED);
            }
            Err(error) => self.show_error_toast(format!("Chưa dán được ghi chú: {error}"), None),
        }
    }

    fn load_note_stickies(&mut self, ctx: &egui::Context) {
        if self.notes_ui.data.stickies.wants_read(&self.user_uin) {
            let read = with_notes(&self.user_uin, read_stickies);
            self.notes_ui.data.stickies.came(read, ctx.input(|input| input.time));
        }
    }

    /// Before `note` opens in the app: save what was typed in its desktop window a moment ago, so
    /// the editor starts from that text.
    pub(super) fn settle_sticky_of(&mut self, ctx: &egui::Context, note: PersonalNote) -> PersonalNote {
        let stickies = &mut self.notes_ui.data.stickies;
        if self.local_wipe_pending || !stickies.is_unsaved(note.id) {
            return note;
        }
        let now = ctx.input(|input| input.time);
        let saved = with_notes(&self.user_uin, |notes| Ok(stickies.save_now(notes, note.id, now, chrono::Utc::now().timestamp_millis())));
        self.notes_ui.data.board.loaded = false;
        saved.ok().flatten().unwrap_or(note)
    }

    /// The stored notes were deleted: what was typed meanwhile goes on as new notes.
    pub(super) fn keep_typed_notes_of_wipe(&mut self) {
        let typed = self.notes_ui.data.were_wiped(&self.user_uin);
        if typed.is_empty() {
            return;
        }
        let now_ms = chrono::Utc::now().timestamp_millis();
        if let Err(error) = with_notes(&self.user_uin, |notes| store_anew(notes, &typed, now_ms)) {
            self.show_error_toast(format!("Chưa lưu được ghi chú: {error}"), None);
        }
    }

    /// Whether something typed in the notes of this account would go into data that is being
    /// deleted. The user is told to wait.
    pub(super) fn wipe_holds_notes(&mut self) -> bool {
        let notes = &self.notes_ui.data;
        let typed = notes.editor.draft(&self.user_uin).is_some_and(|draft| draft.dirty) || notes.stickies.unsaved_account().is_some();
        let holds = self.local_wipe_pending && typed;
        if holds {
            self.show_toast(crate::account_reset::BEING_WIPED);
        }
        holds
    }

    /// Save what was typed in desktop notes a moment ago, before the app closes, the account
    /// changes or another note opens. Returns whether nothing is left.
    pub(super) fn flush_note_stickies(&mut self) -> bool {
        let stickies = &mut self.notes_ui.data.stickies;
        let Some(account) = stickies.unsaved_account().map(str::to_owned) else { return true; };
        let open_note = self.notes_ui.data.editor.draft(&account).and_then(|draft| draft.note.id);
        let now = self.repaint_ctx.input(|input| input.time);
        match with_notes(&account, |notes| Ok(stickies.save_all(notes, now, chrono::Utc::now().timestamp_millis(), open_note))) {
            Ok(saved) => {
                self.notes_ui.data.board.loaded = false;
                saved
            }
            Err(error) => {
                stickies.postpone(error, now);
                false
            }
        }
    }

    /// Draw every desktop note. Hidden while the app is locked or switching accounts; the
    /// windows come back on their own afterwards.
    pub(super) fn render_note_stickies(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        if !self.is_logged_in || self.account_switch_in_flight || self.lock.locked {
            return;
        }
        self.load_note_stickies(ctx);
        let account = self.user_uin.clone();
        let now = ctx.input(|input| input.time);
        let open_note = self.notes_ui.data.editor.draft(&account).and_then(|draft| draft.note.id);
        let animations = (self.settings.animations_enabled, self.settings.normalized_animation_speed());
        let hidden = self.notes_ui.data.hidden_threads().clone();
        let stickies = &mut self.notes_ui.data.stickies;
        for index in 0..stickies.list.len().min(MAX_STICKIES) {
            let sticky = &mut stickies.list[index];
            if sticky.note.is_from(&hidden) {
                continue;
            }
            let read_only = open_note == sticky.note.id;
            let (input, is_used) = show_sticky(ctx, pal, animations, &account, sticky, read_only);
            stickies.input(index, input, now);
            if is_used {
                self.lock.note_activity(now);
            }
        }
        if stickies.list.is_empty() {
            return;
        }
        let pointer_down = ctx.input(|input| input.pointer.any_down());
        if !self.local_wipe_pending && stickies.is_due(now, open_note, pointer_down) {
            let now_ms = chrono::Utc::now().timestamp_millis();
            match with_notes(&account, |notes| Ok(stickies.settle(notes, now, now_ms, open_note, pointer_down))) {
                Ok(settled) => {
                    if settled.notes_changed {
                        self.notes_ui.data.board.loaded = false;
                    }
                    if let Some(note) = settled.open {
                        self.open_sticky_in_app(ctx, note);
                    }
                }
                Err(error) => stickies.postpone(error, now),
            }
        }
        if !self.notes_ui.data.stickies.list.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    fn open_sticky_in_app(&mut self, ctx: &egui::Context, note: PersonalNote) {
        self.nav_open_notes();
        if self.page == Page::Notes && self.edit_personal_note(ctx, note) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }
}

fn show_sticky(
    ctx: &egui::Context,
    pal: &ThemePalette,
    animations: (bool, f32),
    account: &str,
    sticky: &mut Sticky,
    read_only: bool,
) -> (StickyInput, bool) {
    let (mut outcome, mut is_used) = (StickyInput::default(), false);
    let title = note_board::preview(&note_board::title_or_untitled(&sticky.note), 60);
    let opened = sticky.opened_at;
    let mut builder = egui::ViewportBuilder::default()
        .with_title(format!("{title} — Ghi chú"))
        .with_position([opened.x, opened.y])
        .with_inner_size([opened.width, opened.height])
        .with_min_inner_size([StickyPlacement::MIN_WIDTH, StickyPlacement::MIN_HEIGHT]);
    if sticky.placement.on_top {
        builder = builder.with_always_on_top();
    }
    let (fill, ink) = personal_notes::note_paper(pal, sticky.note.color).unwrap_or((pal.bg_elevated, pal.text_primary));
    let ink_soft = with_alpha(ink, 200);
    ctx.show_viewport_immediate(viewport_id(account, sticky.placement.note_id), builder, |vp_ui, _class| {
        let vp_ctx = &vp_ui.ctx().clone();
        pal.apply_to_ctx_with_anim(vp_ctx, animations.0, animations.1);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(fill).inner_margin(Margin::same(10)))
            .show(vp_ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if personal_notes::card_tool(ui, lucide::X, "Gỡ khỏi màn hình", ink_soft).clicked() {
                            outcome.close = true;
                        }
                        if personal_notes::card_tool(ui, lucide::PENCIL, "Mở trong ứng dụng", ink_soft).clicked() {
                            outcome.open_in_app = true;
                        }
                        let (icon, tip) = if sticky.placement.on_top { (lucide::PIN_OFF, "Bỏ luôn ở trên cùng") } else { (lucide::PIN, "Luôn ở trên cùng") };
                        if personal_notes::card_tool(ui, icon, tip, ink_soft).clicked() {
                            outcome.toggle_on_top = true;
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(&title).font(role_font_weighted(TextRole::Title, Weight::SemiBold)).color(ink)).truncate());
                        });
                    });
                });
                if read_only {
                    ui.label(RichText::new(note_stickies::READ_ONLY).role(TextRole::Caption).color(ink_soft));
                }
                if !sticky.error.is_empty() {
                    ui.label(RichText::new(&sticky.error).role(TextRole::Caption).color(ink));
                }
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.add_enabled_ui(!read_only, |ui| {
                        let body = ui.add(
                            egui::TextEdit::multiline(&mut sticky.body)
                                .frame(PLAIN_TEXT_FRAME)
                                .desired_width(f32::INFINITY)
                                .desired_rows(4)
                                .text_color(ink)
                                .hint_text("Ghi nội dung…"),
                        ).named("Nội dung ghi chú");
                        outcome.edited |= body.changed();
                        for (index, item) in sticky.checklist.iter_mut().enumerate() {
                            let text = RichText::new(note_board::preview(&item.text, 120)).role(TextRole::Label);
                            let text = if item.checked { text.strikethrough().color(ink_soft) } else { text.color(ink) };
                            let row = ui.push_id(("sticky_check", index), |ui| ui.checkbox(&mut item.checked, text)).inner;
                            outcome.edited |= row.changed();
                        }
                    });
                });
            });
        is_used = vp_ctx.input(has_user_input);
        outcome.close |= vp_ctx.input(|input| input.viewport().close_requested());
        let (outer, inner) = vp_ctx.input(|input| (input.viewport().outer_rect, input.viewport().inner_rect));
        outcome.place = outer.zip(inner).map(|(outer, inner)| [outer.left(), outer.top(), inner.width(), inner.height()]);
    });
    (outcome, is_used)
}
