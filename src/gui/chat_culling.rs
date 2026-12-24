//! egui side of the culled chat list (wave 4b).
//!
//! [`draw_rows`] draws the rows of a [`RowLayout`] that are near the viewport (plus pinned
//! rows) inside a `ScrollArea::show_viewport` closure, with spacers of the exact remaining
//! height above, between and below them, and measures every drawn row.
//!
//! [`ChatScroll`] keeps the reading position across data and height changes. Per pass:
//! 1. [`ChatScroll::before_show`], before the scroll area: an active jump writes the target
//!    offset; otherwise, away from the bottom, the anchor row's shift caused by the rebuilt
//!    layout is added to the stored offset, so the pass is drawn in the right place.
//! 2. [`draw_rows`] first measures, unseen, the rows above the anchor that come near the viewport
//!    for the first time, and places everything so that the anchor stays where it is.
//! 3. [`ChatScroll::after_show`]: the shift found in step 2 is added to the offset for the next
//!    pass. A row that changed height while it was drawn (or a jump target that moved) means the
//!    pass was drawn in the wrong place: the offset is corrected and the pass is discarded.
//!
//! Only the shift caused by layout changes is applied, never a stored absolute offset, so
//! wheel input, kinetic scrolling and scrollbar drags made in the same pass are kept.
//! Priority, one mechanism per pass: jump, then stick-to-bottom, then the anchor.
//!
//! [`ChatScroll::follow_end`] replaces one jump to the bottom by a short glide. While it runs the
//! view counts as being at the bottom; a user scroll ends it.

use eframe::egui::{self, layers::ShapeIdx, Context, Id, Rect, Ui, Vec2};

use crate::chat_motion::{AppearTracker, Follow, TypingTail};
use crate::row_layout::{Anchor, AnchorGuard, RowLayout, ANCHOR_EPSILON};

/// Passes a jump keeps re-centering its target while estimated heights above it settle.
pub const JUMP_SETTLE_FRAMES: u32 = 12;

/// A row drawn in this pass: content-y top and measured height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawnRow {
    pub row: usize,
    pub top: f32,
    pub height: f32,
}

/// What [`draw_rows`] did.
#[derive(Debug, Default, Clone)]
pub struct DrawReport {
    /// Content y of the top of row 0 (the list header's height).
    pub rows_origin: f32,
    pub drawn: Vec<DrawnRow>,
    /// A row measured before changed height.
    pub remeasured: bool,
    /// Rows measured for the first time.
    pub first_measures: usize,
    /// Rows measured before placing anything, see [`DrawRows::measure_above`].
    pub measured_ahead: usize,
    /// Height those rows gained. The rows were placed this much higher, so the reading position
    /// already is where it belongs and only the stored offset is behind.
    pub shift: f32,
}

/// Inputs of [`draw_rows`].
#[derive(Debug, Clone, Copy)]
pub struct DrawRows<'a> {
    /// Screen y of content y 0: `ui.max_rect().top()` of the scroll area's content `Ui`.
    pub content_top: f32,
    /// The viewport passed to the `show_viewport` closure.
    pub viewport: Rect,
    /// Draw only rows near the viewport; `false` draws every row.
    pub cull: bool,
    pub overscan: f32,
    /// Rows always drawn: jump target, open menu, translation in flight.
    pub pinned: &'a [usize],
    /// The row at the reading position ([`ChatScroll::reading_row`]). Rows above it that were
    /// never drawn get their real height before anything is placed.
    pub measure_above: Option<usize>,
}

/// Rounds of [`measure_ahead`]: rows shorter than estimated bring further rows near the viewport.
const MEASURE_ROUNDS: usize = 8;

/// Draws the rows of `layout` near the viewport, then stores their measured heights.
///
/// `draw_row(ui, row, pos)` draws one row; `pos` is its first message's position in the
/// visible list. Each row is wrapped in `push_id` keyed by its stable key, so widget ids do
/// not depend on which rows were skipped. The layout's prefix sums stay frozen while
/// drawing; spacers use the heights known before this pass. Below the first drawn row the
/// band ends at the real drawn geometry, so rows smaller than estimated cannot leave the
/// viewport blank.
pub fn draw_rows(
    ui: &mut Ui,
    layout: &mut RowLayout,
    opts: &DrawRows<'_>,
    mut draw_row: impl FnMut(&mut Ui, usize, usize),
) -> DrawReport {
    let rows_origin = ui.cursor().top() - opts.content_top;
    let n = layout.len();
    let mut pins: Vec<usize> = opts.pinned.iter().copied().filter(|&r| r < n).collect();
    pins.sort_unstable();
    pins.dedup();
    let (measured_ahead, shift) = match opts.measure_above {
        Some(limit) if opts.cull => measure_ahead(ui, layout, opts, rows_origin, limit, &mut draw_row),
        _ => (0, 0.0),
    };
    if shift != 0.0 {
        ui.add_space(-shift);
    }
    let rows_top = rows_origin - shift;
    let start = if opts.cull {
        layout
            .row_at(opts.viewport.top() - rows_top - opts.overscan)
            .unwrap_or(0)
    } else {
        0
    };
    let band_bottom = opts.viewport.bottom() - rows_top + opts.overscan;
    let mut next = 0usize;
    let mut measured: Vec<(usize, f32, f32)> = Vec::new();

    for &pin in pins.iter().filter(|&&p| p < start) {
        place_row(ui, layout, pin, &mut next, opts.content_top, &mut measured, &mut draw_row);
    }
    let mut row = start.max(next);
    while row < n {
        if opts.cull && row > start {
            let y = ui.cursor().top() - opts.content_top - rows_top;
            if y >= band_bottom {
                break;
            }
        }
        place_row(ui, layout, row, &mut next, opts.content_top, &mut measured, &mut draw_row);
        row += 1;
    }
    let below: Vec<usize> = pins.iter().copied().filter(|&p| p >= next).collect();
    for pin in below {
        place_row(ui, layout, pin, &mut next, opts.content_top, &mut measured, &mut draw_row);
    }
    let rest = layout.total() - layout.y_of(next);
    if rest > 0.0 {
        ui.add_space(rest);
    }

    let mut report = DrawReport {
        rows_origin,
        measured_ahead,
        shift,
        ..DrawReport::default()
    };
    for (row, top, height) in measured {
        let was_measured = layout.is_measured(row);
        let delta = layout.record(row, height);
        if !was_measured {
            report.first_measures += 1;
        } else if delta.abs() > ANCHOR_EPSILON {
            report.remeasured = true;
        }
        report.drawn.push(DrawnRow { row, top, height });
    }
    report
}

/// Gives the never drawn rows between the top of the band and row `limit` their real height.
/// Returns how many were measured and how far `limit` moved.
fn measure_ahead(
    ui: &mut Ui,
    layout: &mut RowLayout,
    opts: &DrawRows<'_>,
    rows_origin: f32,
    limit: usize,
    draw_row: &mut impl FnMut(&mut Ui, usize, usize),
) -> (usize, f32) {
    let old_top = layout.y_of(limit);
    let mut count = 0;
    for _ in 0..MEASURE_ROUNDS {
        let shift = layout.y_of(limit) - old_top;
        let band_top = opts.viewport.top() - rows_origin + shift - opts.overscan;
        let first = layout.row_at(band_top).unwrap_or(limit);
        let unknown: Vec<usize> = (first..limit).filter(|&row| !layout.is_measured(row)).collect();
        if unknown.is_empty() {
            break;
        }
        count += unknown.len();
        for row in unknown {
            let height = measure_row(ui, layout, row, draw_row);
            layout.record(row, height);
        }
    }
    (count, layout.y_of(limit) - old_top)
}

/// Height of `row`, drawn invisibly outside the window. Its widget ids differ from those of the
/// real row, and the parent's id counter is restored as in [`place_row`].
fn measure_row(
    ui: &mut Ui,
    layout: &RowLayout,
    row: usize,
    draw_row: &mut impl FnMut(&mut Ui, usize, usize),
) -> f32 {
    const FAR_ABOVE: f32 = 10_000.0;
    let place = ui.available_rect_before_wrap();
    let rect = Rect::from_min_size(
        egui::pos2(place.left(), ui.clip_rect().top().max(0.0) - FAR_ABOVE),
        Vec2::new(place.width(), FAR_ABOVE / 2.0),
    );
    let key = layout.key(row).unwrap_or_default();
    let mut hidden = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("chat_row_measure", key))
            .max_rect(rect)
            .layout(*ui.layout())
            .invisible(),
    );
    ui.skip_ahead_auto_ids(usize::MAX);
    hidden.set_clip_rect(Rect::NOTHING);
    let top = hidden.cursor().top();
    draw_row(&mut hidden, row, layout.pos(row));
    hidden.cursor().top() - top
}

/// Draws one row at its place and records its height.
///
/// egui mixes the parent's auto-id counter into every id inside `push_id`, and `push_id` bumps
/// it by one. The bump is taken back (the counter wraps), so ids depend on the row key alone and
/// a text selection survives when the set of drawn rows changes.
fn place_row(
    ui: &mut Ui,
    layout: &mut RowLayout,
    row: usize,
    next: &mut usize,
    content_top: f32,
    measured: &mut Vec<(usize, f32, f32)>,
    draw_row: &mut impl FnMut(&mut Ui, usize, usize),
) {
    let gap = layout.y_of(row) - layout.y_of(*next);
    if gap > 0.0 {
        ui.add_space(gap);
    }
    let top = ui.cursor().top();
    let pos = layout.pos(row);
    let key = layout.key(row).unwrap_or_default();
    ui.push_id(("chat_row", key), |ui| draw_row(ui, row, pos));
    ui.skip_ahead_auto_ids(usize::MAX);
    let height = ui.cursor().top() - top;
    measured.push((row, top - content_top, height));
    *next = row + 1;
}

/// A jump to a row requested by the caller this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JumpRequest {
    pub row: usize,
    /// The jump was just issued (start it); otherwise it is the same jump still highlighted.
    pub fresh: bool,
}

/// The scroll area's result, as [`ChatScroll::after_show`] needs it.
#[derive(Debug, Clone, Copy)]
pub struct ShownArea {
    pub id: Id,
    /// `ScrollAreaOutput::state.offset.y`: after this pass's input and clamping.
    pub offset_y: f32,
    pub content_h: f32,
    pub inner_h: f32,
}

/// What [`ChatScroll::after_show`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AfterShow {
    /// Offset at the end of the pass, after any correction.
    pub offset_y: f32,
    /// The anchor was corrected and the pass discarded.
    pub corrected: bool,
    /// The anchor guard tripped on this pass.
    pub tripped: bool,
    /// The list is gliding to its end: the view counts as being at the bottom.
    pub following: bool,
    /// Height of the content that `offset_y` refers to.
    pub content_h: f32,
}

/// A requested glide to the end of the list.
#[derive(Debug, Clone, Copy, PartialEq)]
struct FollowRequest {
    secs: f32,
    /// Also when the view is scrolled up.
    from_anywhere: bool,
}

/// Part of the viewport height that one glide travels at most.
const FOLLOW_REACH: f32 = 0.5;

#[derive(Debug, Clone)]
struct Jump {
    key: String,
    frames_left: u32,
    stable: u32,
}

/// Reading-position state of one conversation view.
#[derive(Debug, Clone)]
pub struct ChatScroll {
    anchor: Option<Anchor>,
    rows_origin: f32,
    tail_pad: f32,
    viewport_h: f32,
    at_bottom: bool,
    jump: Option<Jump>,
    guard: AnchorGuard,
    restore_once: bool,
    /// Offset at the end of the last pass; a different stored offset was written by someone else.
    last_offset: Option<f32>,
    follow_request: Option<FollowRequest>,
    follow: Option<Follow>,
    /// Offset the running glide asked for in this pass.
    follow_drawn: f32,
    /// Height the caller adds below the last row (the typing bubble), part of `tail_pad`.
    tail_h: f32,
    tail_changed: bool,
    /// Anchor corrections made so far (both phases), for tests and counters.
    pub corrections: u32,
}

impl Default for ChatScroll {
    fn default() -> Self {
        Self {
            anchor: None,
            rows_origin: 0.0,
            tail_pad: 0.0,
            viewport_h: 0.0,
            at_bottom: true,
            jump: None,
            guard: AnchorGuard::default(),
            restore_once: false,
            last_offset: None,
            follow_request: None,
            follow: None,
            follow_drawn: 0.0,
            tail_h: 0.0,
            tail_changed: false,
            corrections: 0,
        }
    }
}

impl ChatScroll {
    /// The view was at the bottom at the end of the last pass.
    pub fn at_bottom(&self) -> bool {
        self.at_bottom
    }

    /// A jump is still settling.
    pub fn jumping(&self) -> bool {
        self.jump.is_some()
    }

    /// The anchor oscillated; the caller turns culling off for this conversation.
    pub fn tripped(&self) -> bool {
        self.guard.tripped()
    }

    pub fn anchor(&self) -> Option<&Anchor> {
        self.anchor.as_ref()
    }

    /// The row at the reading position, for [`DrawRows::measure_above`]. `None` while something
    /// else decides the offset: the bottom, a jump, or a conversation whose anchor oscillated.
    pub fn reading_row(&self, layout: &RowLayout) -> Option<usize> {
        if self.at_bottom || self.jump.is_some() || self.follow.is_some() || self.guard.tripped() {
            return None;
        }
        layout.row_of_key(self.anchor.as_ref()?.key()?)
    }

    /// Glide to the end of the list in the next pass, over `secs` seconds. Without
    /// `from_anywhere` it is ignored when the view is not at the bottom.
    pub fn follow_end(&mut self, secs: f32, from_anywhere: bool) {
        if secs > 0.0 {
            self.follow_request = Some(FollowRequest { secs, from_anywhere });
        }
    }

    /// The list is gliding to its end.
    pub fn following(&self) -> bool {
        self.follow.is_some()
    }

    /// Distance the running glide travels in total; zero without one.
    pub fn follow_gap(&self) -> f32 {
        self.follow.as_ref().map_or(0.0, Follow::gap)
    }

    /// Height the caller draws below the last row in this pass.
    pub fn set_tail(&mut self, height: f32) {
        let change = height - self.tail_h;
        self.tail_changed = change != 0.0;
        self.tail_h = height;
        self.tail_pad = (self.tail_pad + change).max(0.0);
    }

    /// Offset of the end of the list, from the heights known so far.
    fn end_offset(&self, layout: &mut RowLayout) -> f32 {
        (self.rows_origin + layout.total() + self.tail_pad - self.viewport_h).max(0.0)
    }

    /// Runs the requested or current glide. Returns `true` when it owns this pass.
    fn drive_follow(&mut self, ctx: &Context, scroll_id: Id, layout: &mut RowLayout) -> bool {
        let now = ctx.input(|i| i.time);
        if let Some(req) = self.follow_request.take() {
            if (self.at_bottom || req.from_anywhere) && self.last_offset.is_some() {
                let from = stored_offset(ctx, scroll_id).y;
                self.follow = Some(Follow::start(from, now, req.secs));
            }
        }
        let end = self.end_offset(layout);
        let reach = self.viewport_h * FOLLOW_REACH;
        let Some(follow) = self.follow.as_mut() else {
            return false;
        };
        let target = follow.offset(end, now, reach);
        write_offset(ctx, scroll_id, target, false);
        self.follow_drawn = target;
        true
    }

    /// Phase 1, before `ScrollArea::show_viewport`: starts or continues a jump, or applies the
    /// anchor shift caused by the rebuilt layout to the stored offset.
    pub fn before_show(
        &mut self,
        ctx: &Context,
        scroll_id: Id,
        layout: &mut RowLayout,
        viewport_h: f32,
        jump: Option<JumpRequest>,
    ) {
        if viewport_h > 0.0 {
            self.viewport_h = viewport_h;
        }
        let stored = stored_offset(ctx, scroll_id).y;
        if self.last_offset.is_some_and(|last| (last - stored).abs() > ANCHOR_EPSILON) {
            self.anchor = layout.capture_anchor(stored - self.rows_origin);
        }
        match jump {
            Some(req) if req.fresh => {
                self.jump = layout.key(req.row).map(|key| Jump {
                    key: key.to_owned(),
                    frames_left: JUMP_SETTLE_FRAMES,
                    stable: 0,
                });
            }
            Some(_) => {}
            None => self.jump = None,
        }
        if user_scrolls(ctx) && jump.is_some_and(|j| !j.fresh) {
            self.jump = None;
        }
        if let Some(target) = self.jump_target(layout) {
            if let Some(j) = self.jump.as_mut() {
                j.frames_left = j.frames_left.saturating_sub(1);
            }
            if (target - stored_offset(ctx, scroll_id).y).abs() > 1.0 {
                write_offset(ctx, scroll_id, target, true);
            }
            self.follow_request = None;
            self.follow = None;
            return;
        }
        self.jump = None;
        if self.drive_follow(ctx, scroll_id, layout) {
            return;
        }
        if self.at_bottom {
            if self.tail_changed {
                let end = self.end_offset(layout);
                write_offset(ctx, scroll_id, end, false);
            }
            return;
        }
        if self.guard.tripped() && !self.restore_once {
            return;
        }
        self.restore_once = false;
        let Some(anchor) = self.anchor.as_mut() else {
            return;
        };
        let Some(shift) = layout.anchor_shift(anchor) else {
            return;
        };
        if shift.abs() > ANCHOR_EPSILON {
            let current = stored_offset(ctx, scroll_id).y;
            write_offset(ctx, scroll_id, (current + shift).max(0.0), false);
            anchor.shift(shift);
            self.corrections += 1;
        }
    }

    /// Phase 2, after the scroll area: corrects the jump target or the anchor for the rows
    /// measured in this pass (discarding the pass), then captures the reading position.
    ///
    /// `bottom_resync` is the bottom offset the caller is snapping to in this pass, if any;
    /// stick-to-bottom then wins over the anchor.
    pub fn after_show(
        &mut self,
        ctx: &Context,
        layout: &mut RowLayout,
        shown: ShownArea,
        report: &DrawReport,
        bottom_resync: Option<f32>,
    ) -> AfterShow {
        let origin_shift = report.rows_origin - self.rows_origin;
        self.rows_origin = report.rows_origin;
        let content_h = shown.content_h + report.shift;
        self.tail_pad = (content_h - (report.rows_origin + layout.total())).max(0.0);
        if shown.inner_h > 0.0 {
            self.viewport_h = shown.inner_h;
        }
        let max_offset = (content_h - shown.inner_h).max(0.0);
        let mut out = AfterShow {
            offset_y: bottom_resync.unwrap_or(shown.offset_y),
            content_h,
            ..AfterShow::default()
        };
        let mut correction = 0.0;
        if let Some(target) = self.jump_target(layout) {
            let moved = (target - shown.offset_y).abs() > 1.0;
            if moved {
                write_offset(ctx, shown.id, target, true);
                request_pass(ctx, "chat_jump_settle");
                out.offset_y = target;
            }
            if let Some(j) = self.jump.as_mut() {
                j.stable = if moved { 0 } else { j.stable + 1 };
                if j.stable >= 2 || j.frames_left == 0 {
                    self.jump = None;
                }
            }
        } else if self.follow.is_some() {
            self.settle_follow(ctx, shown, max_offset, &mut out);
        } else if bottom_resync.is_none() && !self.at_bottom && !self.guard.tripped() {
            if let Some(anchor) = self.anchor.as_mut() {
                if let Some(shift) = layout.anchor_shift(anchor) {
                    let drift = shift + origin_shift;
                    if drift.abs() > ANCHOR_EPSILON {
                        let target = (shown.offset_y + drift).max(0.0);
                        write_offset(ctx, shown.id, target, false);
                        anchor.shift(shift);
                        out.offset_y = target;
                        if (drift - report.shift).abs() > ANCHOR_EPSILON {
                            request_pass(ctx, "chat_anchor");
                            out.corrected = true;
                            correction = drift;
                            self.corrections += 1;
                        }
                    }
                }
            }
        }
        if self.guard.observe(correction, report.remeasured) {
            out.tripped = true;
            self.restore_once = true;
        }
        self.at_bottom = self.jump.is_none() && (out.following || out.offset_y >= max_offset - 1.0);
        self.anchor = layout.capture_anchor(out.offset_y - self.rows_origin);
        self.last_offset = Some(out.offset_y);
        out
    }

    /// Checks the glide against the heights measured in this pass and redoes the pass when it was
    /// drawn in the wrong place. Scrolling this list up ends the glide where the user put it.
    fn settle_follow(&mut self, ctx: &Context, shown: ShownArea, max_offset: f32, out: &mut AfterShow) {
        if user_scrolls(ctx) && shown.offset_y < self.follow_drawn - ANCHOR_EPSILON {
            self.follow = None;
            return;
        }
        let now = ctx.input(|i| i.time);
        let reach = self.viewport_h * FOLLOW_REACH;
        let Some(follow) = self.follow.as_mut() else {
            return;
        };
        let target = follow.offset(max_offset, now, reach);
        let done = follow.done(now);
        out.offset_y = target;
        out.following = true;
        if (target - shown.offset_y).abs() > ANCHOR_EPSILON {
            write_offset(ctx, shown.id, target, false);
            request_pass(ctx, "chat_follow");
        } else if done {
            self.follow = None;
        }
        if !done {
            ctx.request_repaint();
        }
    }

    /// Offset that centers the jump target, clamped to the content.
    fn jump_target(&mut self, layout: &mut RowLayout) -> Option<f32> {
        let key = self.jump.as_ref()?.key.clone();
        let Some(row) = layout.row_of_key(&key) else {
            self.jump = None;
            return None;
        };
        let top = self.rows_origin + layout.y_of(row);
        let want = top + layout.height(row) * 0.5 - self.viewport_h * 0.5;
        Some(want.min(self.end_offset(layout)).max(0.0))
    }
}

/// The user may be scrolling something in this pass: wheel, trackpad or a drag.
fn user_scrolls(ctx: &Context) -> bool {
    ctx.input(|i| {
        i.events.iter().any(|e| matches!(e, egui::Event::MouseWheel { .. }))
            || i.smooth_scroll_delta() != Vec2::ZERO
            || i.pointer.is_decidedly_dragging()
    })
}

/// Id of the scroll area that `ui` shows with `.id_salt(salt)`. egui salts with an `IdSalt`, whose
/// hash is not the hash of `salt` itself, so `make_persistent_id(salt)` names something else.
pub fn scroll_area_id(ui: &egui::Ui, salt: impl std::hash::Hash + std::fmt::Debug) -> Id {
    ui.make_persistent_id(egui::IdSalt::new(salt))
}

/// Data key of an offset written by [`write_offset`] that the scroll area has not shown yet.
fn pending_offset_id(id: Id) -> Id {
    id.with("pending_scroll_offset")
}

/// Offset the scroll area `id` will use the next time it is shown.
pub fn stored_offset(ctx: &Context, id: Id) -> Vec2 {
    ctx.data(|d| d.get_temp::<Vec2>(pending_offset_id(id)))
        .or_else(|| egui::scroll_area::State::load(ctx, id).map(|s| s.unclamped_offset()))
        .unwrap_or(Vec2::ZERO)
}

/// Sets the vertical offset the scroll area starts its next pass with. `reset` drops any
/// running scroll animation and velocity (a jump); otherwise the rest of the state is kept.
///
/// egui keeps the stored offset private, so the value waits in the context until
/// [`apply_stored_offset`] hands it to the scroll area.
pub fn write_offset(ctx: &Context, id: Id, y: f32, reset: bool) {
    let x = stored_offset(ctx, id).x;
    if reset {
        egui::scroll_area::State::default().store(ctx, id);
    }
    ctx.data_mut(|d| d.insert_temp(pending_offset_id(id), Vec2::new(x, y)));
}

/// Hands an offset written since the last pass to the scroll area about to be shown.
pub fn apply_stored_offset(
    ctx: &Context,
    id: Id,
    area: egui::ScrollArea,
) -> egui::ScrollArea {
    match ctx.data_mut(|d| d.remove_temp::<Vec2>(pending_offset_id(id))) {
        Some(offset) => area.scroll_offset(offset),
        None => area,
    }
}

/// Index of the next shape painted in `ui`'s layer.
pub fn next_shape(ui: &Ui) -> ShapeIdx {
    ui.ctx()
        .graphics(|g| g.get(ui.layer_id()).map_or(ShapeIdx(0), |list| list.next_idx()))
}

/// Moves everything painted in `ui`'s layer since `start` down by `dy`, still clipped to `clip`.
/// Widgets keep their place for the pointer.
pub fn shift_shapes(ui: &Ui, start: ShapeIdx, dy: f32, clip: Rect) {
    if dy == 0.0 {
        return;
    }
    let shift = egui::emath::TSTransform::from_translation(Vec2::new(0.0, dy));
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(ui.layer_id());
        for i in start.0..list.next_idx().0 {
            list.mutate_shape(ShapeIdx(i), |shape| {
                shape.transform(shift);
                shape.clip_rect = shape.clip_rect.intersect(clip);
            });
        }
    });
}

/// Asks egui to redo this frame, or to paint another frame when no pass is left.
fn request_pass(ctx: &Context, reason: &'static str) {
    ctx.request_discard(reason);
    if !ctx.will_discard() {
        ctx.request_repaint();
    }
}

/// Data key of the open bubble context menu: `(message key, anchor pos, message index)`.
pub const CONTEXT_MENU_KEY: &str = "active_bubble_context_menu";
/// Data key of the bubble showing the hover reaction bar: `"{id}_{ts}"`.
pub const HOVER_BAR_KEY: &str = "active_hover_reaction_bubble";

/// Whether this frame may draw only the rows near the viewport.
///
/// Off when the setting is off, when culling was turned off for the conversation, or while the
/// primary button drags something other than a text selection (the scrollbar): those frames
/// draw every row, as before 4b.
/// Selecting text keeps culling: egui ignores labels outside the clip rect, so drawing every row
/// adds nothing, while remeasuring the rows above moves the selected label off screen for one
/// pass and egui drops the selection.
/// A press that is still a possible click keeps culling: drawing every row would remeasure the
/// rows above, move the button under the pointer before the release, and egui would drop the
/// click.
pub fn should_cull(ctx: &Context, setting_on: bool, disabled_for_thread: bool) -> bool {
    if !setting_on || disabled_for_thread {
        return false;
    }
    let selecting = ctx.plugin::<egui::text_selection::LabelSelectionState>().lock().has_selection();
    let dragging = ctx.input(|i| i.pointer.primary_down() && i.pointer.is_decidedly_dragging());
    selecting || !dragging
}

/// Message index of the bubble whose context menu is open.
pub fn context_menu_message(ctx: &Context) -> Option<usize> {
    ctx.data(|d| d.get_temp::<(String, egui::Pos2, usize)>(Id::unique(CONTEXT_MENU_KEY)))
        .map(|(_, _, idx)| idx)
}

/// `(id, ts)` of the bubble showing the hover reaction bar.
pub fn hover_bar_message(ctx: &Context) -> Option<(String, i64)> {
    let key: String = ctx.data(|d| d.get_temp(Id::unique(HOVER_BAR_KEY)))?;
    let (id, ts) = key.rsplit_once('_')?;
    Some((id.to_owned(), ts.parse().ok()?))
}

/// Returns `Some(target_bottom_y)` when the list rendered at a stale offset while forced or
/// stuck to the bottom, so the frame discards and re-renders aligned to the bottom.
pub fn bottom_resync(
    force_bottom: bool,
    jump_active: bool,
    rendered_offset_y: f32,
    post_offset_y: f32,
    content_h: f32,
    inner_h: f32,
) -> Option<f32> {
    if jump_active || !content_h.is_finite() || !inner_h.is_finite() {
        return None;
    }
    let max_offset = (content_h - inner_h).max(0.0);
    let rendered_stale = (rendered_offset_y - max_offset).abs() > 1.0;
    let stuck_at_bottom = (post_offset_y - max_offset).abs() <= 1.0;
    if (force_bottom && (rendered_stale || !stuck_at_bottom)) || (stuck_at_bottom && rendered_stale)
    {
        Some(max_offset)
    } else {
        None
    }
}

/// Stores the bottom offset and redoes the frame there (or paints another frame).
pub fn snap_to_bottom(ctx: &Context, scroll_id: Id, target_y: f32) {
    write_offset(ctx, scroll_id, target_y, true);
    request_pass(ctx, "chat_scroll_bottom_sync");
}

/// Culled-list state of the open conversation, kept by the app between frames.
#[derive(Debug, Default)]
pub struct ChatCullView {
    account: String,
    thread: String,
    pub layout: RowLayout,
    pub scroll: ChatScroll,
    /// Key of the inputs the layout was last built from.
    pub build_key: Option<u64>,
    /// Conversations whose anchor oscillated: culling stays off for them this session.
    disabled: std::collections::HashSet<(String, String)>,
    /// Stable key of the newest message while the view was last at the bottom.
    pub seen_newest: Option<String>,
    /// Messages entering the open conversation.
    pub appear: AppearTracker,
    /// Typing bubble below the newest message.
    pub typing: TypingTail,
    /// Loads older messages near the top; it tells conversations apart itself.
    pub older: crate::history_sync::AutoOlder,
}

impl ChatCullView {
    /// Points the view at `(account, thread)`; another conversation starts from scratch.
    pub fn open(&mut self, account: &str, thread: &str) {
        if self.account == account && self.thread == thread {
            return;
        }
        self.account = account.to_owned();
        self.thread = thread.to_owned();
        self.layout = RowLayout::default();
        self.scroll = ChatScroll::default();
        self.build_key = None;
        self.seen_newest = None;
        self.appear.clear();
        self.typing = TypingTail::default();
    }

    /// Culling was turned off for the open conversation.
    pub fn disabled(&self) -> bool {
        self.disabled
            .contains(&(self.account.clone(), self.thread.clone()))
    }

    /// Turns culling off for the open conversation. Returns `true` the first time.
    pub fn disable(&mut self) -> bool {
        self.disabled
            .insert((self.account.clone(), self.thread.clone()))
    }
}
