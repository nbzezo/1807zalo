//! Notes pinned to the desktop ("Dán lên màn hình"), like Windows Sticky Notes: each one is
//! its own native window that reopens where the user left it, optionally above other apps.
//! Several can be open at once; the body and checklist are editable in place, unless the
//! same note is open in the app's editor, where the sticky turns read-only to avoid races.

use super::*;
use crate::personal_notes::{PersonalNote, PersonalNotes, StickyPlacement};

/// Seconds after the last keystroke (or move) before a sticky is written to disk.
const SAVE_DELAY_S: f64 = 0.8;
/// Seconds between re-reads of an idle sticky, so edits made in the app show up.
const REFRESH_S: f64 = 2.0;
/// Most notes that can sit on the desktop at once.
pub(super) const MAX_STICKIES: usize = 8;

pub(super) struct Sticky {
    placement: StickyPlacement,
    /// Geometry the window was created with. The viewport builder must keep it, or egui
    /// would move the window back every frame.
    opened_at: StickyPlacement,
    saved_place: StickyPlacement,
    place_changed_at: Option<f64>,
    note: PersonalNote,
    body: String,
    edited_at: Option<f64>,
    refreshed_at: f64,
    error: String,
}

#[derive(Default)]
pub(super) struct StickiesUi {
    account: String,
    loaded: bool,
    list: Vec<Sticky>,
}

/// What the user did in one sticky window this frame.
#[derive(Default)]
struct StickyOutcome {
    close: bool,
    open_in_app: bool,
    toggle_on_top: bool,
    edited: bool,
    outer: Option<Rect>,
    inner: Option<Rect>,
}

fn with_notes<T>(account: &str, run: impl FnOnce(&PersonalNotes) -> anyhow::Result<T>) -> anyhow::Result<T> {
    let store = crate::store::MessageStore::open(&crate::store::db_path_for_account(account))?;
    let notes = PersonalNotes::new(&store.conn, account)?;
    run(&notes)
}

fn viewport_id(account: &str, note_id: i64) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(("note_sticky", account, note_id))
}

fn sticky_from(placement: StickyPlacement, note: PersonalNote, now: f64) -> Sticky {
    Sticky {
        placement,
        opened_at: placement,
        saved_place: placement,
        place_changed_at: None,
        body: note.body.clone(),
        note,
        edited_at: None,
        refreshed_at: now,
        error: String::new(),
    }
}

impl ZaloGuiApp {
    /// "Dán lên màn hình": open the note as its own window next to the app.
    pub(super) fn pin_note_to_desktop(&mut self, ctx: &egui::Context, note_id: i64) {
        let account = self.user_uin.clone();
        self.load_note_stickies(ctx);
        if self.notes_ui.stickies.list.iter().any(|sticky| sticky.placement.note_id == note_id) {
            ctx.send_viewport_cmd_to(viewport_id(&account, note_id), egui::ViewportCommand::Focus);
            self.show_toast("Ghi chú này đã có trên màn hình.");
            return;
        }
        if self.notes_ui.stickies.list.len() >= MAX_STICKIES {
            self.show_toast(format!("Chỉ dán được tối đa {MAX_STICKIES} ghi chú lên màn hình. Hãy gỡ bớt một ghi chú."));
            return;
        }
        let offset = 28.0 * self.notes_ui.stickies.list.len() as f32;
        let (x, y) = ctx
            .input(|input| input.viewport().outer_rect)
            .map_or((120.0 + offset, 120.0 + offset), |main| (main.right() - StickyPlacement::DEFAULT_WIDTH - 24.0 - offset, main.top() + 72.0 + offset));
        let placement = StickyPlacement {
            note_id,
            x,
            y,
            width: StickyPlacement::DEFAULT_WIDTH,
            height: StickyPlacement::DEFAULT_HEIGHT,
            on_top: true,
        }
        .sanitized();
        let result = with_notes(&account, |notes| {
            let note = notes
                .load(note_id)?
                .filter(|note| note.deleted_at_ms.is_none())
                .ok_or_else(|| anyhow::anyhow!("Ghi chú không còn khả dụng"))?;
            notes.save_sticky(placement)?;
            Ok(note)
        });
        match result {
            Ok(note) => {
                let now = ctx.input(|input| input.time);
                self.notes_ui.stickies.list.push(sticky_from(placement, note, now));
                self.show_toast("Đã dán ghi chú lên màn hình. Kéo để đặt chỗ, đóng cửa sổ để gỡ.");
            }
            Err(error) => self.show_error_toast(format!("Chưa dán được ghi chú: {error}"), None),
        }
    }

    fn load_note_stickies(&mut self, ctx: &egui::Context) {
        let stickies = &mut self.notes_ui.stickies;
        if stickies.loaded && stickies.account == self.user_uin {
            return;
        }
        stickies.account = self.user_uin.clone();
        stickies.loaded = true;
        stickies.list.clear();
        let now = ctx.input(|input| input.time);
        let result = with_notes(&self.user_uin, |notes| {
            let mut list = Vec::new();
            for placement in notes.stickies()?.into_iter().take(MAX_STICKIES) {
                if let Some(note) = notes.load(placement.note_id)? {
                    list.push(sticky_from(placement, note, now));
                }
            }
            Ok(list)
        });
        match result {
            Ok(list) => self.notes_ui.stickies.list = list,
            Err(error) => {
                crate::logger::log_error("notes", &format!("desktop notes not loaded: {error}"));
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
        if self.notes_ui.stickies.list.is_empty() {
            return;
        }
        let account = self.user_uin.clone();
        let now = ctx.input(|input| input.time);
        let editing = self.notes_ui.drafts.get(&account).and_then(|draft| draft.note.id);
        let animations = (self.settings.animations_enabled, self.settings.normalized_animation_speed());
        let mut list = std::mem::take(&mut self.notes_ui.stickies.list);
        let mut removed = Vec::new();
        let mut open_in_app = None;
        for sticky in &mut list {
            let read_only = editing == sticky.note.id;
            let outcome = show_sticky(ctx, pal, animations, &account, sticky, read_only);
            if (outcome.close || outcome.open_in_app) && sticky.edited_at.is_some() && !read_only {
                self.save_sticky_note(&account, sticky);
            }
            if outcome.close {
                removed.push(sticky.placement.note_id);
                continue;
            }
            if outcome.open_in_app {
                open_in_app = Some(sticky.note.clone());
            }
            if outcome.toggle_on_top {
                sticky.placement.on_top = !sticky.placement.on_top;
                sticky.place_changed_at = Some(now - SAVE_DELAY_S);
            }
            if outcome.edited {
                sticky.edited_at = Some(now);
            }
            if let (Some(outer), Some(inner)) = (outcome.outer, outcome.inner) {
                let seen = StickyPlacement {
                    x: outer.left(),
                    y: outer.top(),
                    width: inner.width(),
                    height: inner.height(),
                    ..sticky.placement
                };
                if seen != sticky.placement {
                    sticky.placement = seen;
                    sticky.place_changed_at = Some(now);
                }
            }
        }
        let pointer_down = ctx.input(|input| input.pointer.any_down());
        for sticky in &mut list {
            if removed.contains(&sticky.placement.note_id) {
                continue;
            }
            if sticky.edited_at.is_some_and(|at| now - at >= SAVE_DELAY_S) && editing != sticky.note.id {
                self.save_sticky_note(&account, sticky);
            }
            if sticky.place_changed_at.is_some_and(|at| now - at >= SAVE_DELAY_S) && !pointer_down {
                sticky.place_changed_at = None;
                if sticky.placement != sticky.saved_place {
                    match with_notes(&account, |notes| notes.save_sticky(sticky.placement)) {
                        Ok(()) => sticky.saved_place = sticky.placement,
                        Err(error) => crate::logger::log_error("notes", &format!("desktop note position not saved: {error}")),
                    }
                }
            }
            if sticky.edited_at.is_none() && now - sticky.refreshed_at >= REFRESH_S {
                sticky.refreshed_at = now;
                match with_notes(&account, |notes| notes.load(sticky.placement.note_id)) {
                    Ok(Some(note)) if note.deleted_at_ms.is_none() => {
                        if note.revision != sticky.note.revision {
                            sticky.body = note.body.clone();
                            sticky.note = note;
                        }
                    }
                    Ok(_) => removed.push(sticky.placement.note_id),
                    Err(error) => crate::logger::log_error("notes", &format!("desktop note not refreshed: {error}")),
                }
            }
        }
        for id in &removed {
            if let Err(error) = with_notes(&account, |notes| notes.remove_sticky(*id)) {
                crate::logger::log_error("notes", &format!("desktop note not removed: {error}"));
            }
        }
        list.retain(|sticky| !removed.contains(&sticky.placement.note_id));
        self.notes_ui.stickies.list = list;
        if let Some(note) = open_in_app {
            self.nav_open_notes();
            if self.page == Page::Notes && self.edit_personal_note(ctx, note) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
        if !self.notes_ui.stickies.list.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    /// Write a sticky's body and checklist. When the note changed elsewhere meanwhile, keep
    /// what was typed here on top of the newer note and try again on the next frame.
    fn save_sticky_note(&mut self, account: &str, sticky: &mut Sticky) {
        let mut note = sticky.note.clone();
        note.body = sticky.body.clone();
        let now_ms = chrono::Utc::now().timestamp_millis();
        match with_notes(account, |notes| notes.save(&note, now_ms)) {
            Ok(saved) => {
                sticky.note = saved;
                sticky.edited_at = None;
                sticky.error.clear();
                self.notes_ui.loaded = false;
            }
            Err(error) => match with_notes(account, |notes| notes.load(sticky.placement.note_id)) {
                Ok(Some(current)) if current.revision != sticky.note.revision && current.deleted_at_ms.is_none() => {
                    sticky.note = PersonalNote { body: sticky.body.clone(), ..current };
                    sticky.error = "Ghi chú vừa đổi ở nơi khác; đã giữ chữ bạn gõ và lưu lại.".into();
                }
                _ => {
                    sticky.edited_at = None;
                    sticky.error = format!("Chưa lưu được: {error}");
                }
            },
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
) -> StickyOutcome {
    let mut outcome = StickyOutcome::default();
    let title = sticky.note.title.trim();
    let title = if title.is_empty() { "Ghi chú không tiêu đề".to_owned() } else { super::note_board::preview(title, 60) };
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
                    ui.label(RichText::new("Đang mở trong cửa sổ soạn của ứng dụng; sửa ở đó.").role(TextRole::Caption).color(ink_soft));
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
                        for (index, item) in sticky.note.checklist.iter_mut().enumerate() {
                            let text = RichText::new(super::note_board::preview(&item.text, 120)).role(TextRole::Label);
                            let text = if item.checked { text.strikethrough().color(ink_soft) } else { text.color(ink) };
                            let row = ui.push_id(("sticky_check", index), |ui| ui.checkbox(&mut item.checked, text)).inner;
                            outcome.edited |= row.changed();
                        }
                    });
                });
            });
        outcome.close |= vp_ctx.input(|input| input.viewport().close_requested());
        (outcome.outer, outcome.inner) = vp_ctx.input(|input| (input.viewport().outer_rect, input.viewport().inner_rect));
    });
    outcome
}
