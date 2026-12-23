//! Headless egui tests of the culled chat list (wave 4b): `gui::chat_culling` driving a real
//! `ScrollArea::show_viewport` with multipass, 300 rows of 20–400 pt whose estimates are
//! deliberately wrong. Every assertion reads the rects of the final (displayed) pass.

use std::collections::HashMap;

use eframe::egui::{self, Context, Event, Id, Pos2, RawInput, Rect, Sense, Vec2};
use zalo_rust::gui::chat_culling::{
    apply_stored_offset, bottom_resync, context_menu_message, draw_rows, scroll_area_id, should_cull, snap_to_bottom, stored_offset, write_offset, ChatScroll,
    DrawRows, JumpRequest, ShownArea, CONTEXT_MENU_KEY,
};
use zalo_rust::row_layout::{LayoutEpoch, RowLayout, RowShape, RowSpec, OVERSCAN_PT};

const VIEW_W: f32 = 480.0;
const VIEW_H: f32 = 600.0;
const HEADER: f32 = 30.0;

#[derive(Clone)]
struct TestRow {
    key: String,
    height: f32,
    sig: u64,
}

struct Harness {
    ctx: Context,
    rows: Vec<TestRow>,
    layout: RowLayout,
    scroll: ChatScroll,
    cull_setting: bool,
    labels: bool,
    dirty: bool,
    jump: Option<usize>,
    jump_fresh: bool,
    time: f64,
    scroll_id: Option<Id>,
    drawn: Vec<String>,
    rects: HashMap<String, Rect>,
    viewport: Rect,
    offset: f32,
    content_h: f32,
    passes: usize,
    jump_flag_consumed: usize,
    copied: String,
}

fn heights(n: usize, seed: u64) -> Vec<f32> {
    let mut x = seed;
    (0..n)
        .map(|_| {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            20.0 + ((x >> 33) % 381) as f32
        })
        .collect()
}

impl Harness {
    fn new(n: usize, cull_setting: bool) -> Self {
        let rows = heights(n, 7)
            .into_iter()
            .enumerate()
            .map(|(i, height)| TestRow {
                key: format!("m{i}"),
                height,
                sig: 1,
            })
            .collect();
        let mut layout = RowLayout::default();
        layout.set_epoch(LayoutEpoch {
            width: VIEW_W as i32,
            pixels_per_point: 1.0,
            font_size: 14.0,
            display: 0,
        });
        let mut h = Self {
            ctx: Context::default(),
            rows,
            layout,
            scroll: ChatScroll::default(),
            cull_setting,
            labels: false,
            dirty: true,
            jump: None,
            jump_fresh: false,
            time: 0.0,
            scroll_id: None,
            drawn: Vec::new(),
            rects: HashMap::new(),
            viewport: Rect::NOTHING,
            offset: 0.0,
            content_h: 0.0,
            passes: 0,
            jump_flag_consumed: 0,
            copied: String::new(),
        };
        // The app theme turns rubber-banding off as well (`apply_to_ctx_with_anim`).
        h.ctx.all_styles_mut(|style| style.spacing.scroll.kinetic.rubber_band = false);
        h.frames(3);
        h
    }

    fn specs(&self) -> Vec<RowSpec> {
        self.rows
            .iter()
            .enumerate()
            .map(|(i, r)| RowSpec {
                key: r.key.clone(),
                pos: i,
                messages: vec![i],
                shape: RowShape::Text { chars: 30, lines: 1 },
                divider: false,
                extra_lines: 0,
                signature: r.sig,
            })
            .collect()
    }

    fn frame_with(&mut self, events: Vec<Event>) {
        if self.dirty {
            self.layout.rebuild(self.specs());
            self.dirty = false;
        }
        self.time += 1.0 / 60.0;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(VIEW_W, VIEW_H))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let ctx = self.ctx.clone();
        self.passes = 0;
        let mut out = ctx.run_ui(input, |root| self.pass(root));
        out.textures_delta.clear();
        self.copied = out
            .platform_output
            .commands
            .into_iter()
            .find_map(|command| match command {
                egui::OutputCommand::CopyText(text) => Some(text),
                _ => None,
            })
            .unwrap_or_default();
    }

    fn pass(&mut self, root: &mut egui::Ui) {
        let ctx = &root.ctx().clone();
        self.passes += 1;
        self.drawn.clear();
        self.rects.clear();
        egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show(root, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let scroll_id = scroll_area_id(ui, "list");
                self.scroll_id = Some(scroll_id);
                let jump = self
                    .jump
                    .and_then(|m| self.layout.row_of_message(m))
                    .map(|row| JumpRequest {
                        row,
                        fresh: self.jump_fresh,
                    });
                let mut pinned: Vec<usize> = Vec::new();
                if let Some(j) = jump {
                    pinned.push(j.row);
                }
                if let Some(row) = context_menu_message(ctx).and_then(|m| self.layout.row_of_message(m)) {
                    pinned.push(row);
                }
                let cull = should_cull(ctx, self.cull_setting, self.scroll.tripped());
                if self.cull_setting {
                    self.scroll
                        .before_show(ctx, scroll_id, &mut self.layout, VIEW_H, jump);
                }
                let rendered = stored_offset(ctx, scroll_id).y;
                let rows = &self.rows;
                let labels = self.labels;
                let layout = &mut self.layout;
                let drawn = &mut self.drawn;
                let rects = &mut self.rects;
                let area = egui::ScrollArea::vertical()
                    .id_salt("list")
                    .auto_shrink([false, false])
                    .animated(false)
                    .stick_to_bottom(jump.is_none());
                let out = apply_stored_offset(ctx, scroll_id, area)
                    .show_viewport(ui, |ui, viewport| {
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        let content_top = ui.max_rect().top();
                        ui.add_space(HEADER);
                        draw_rows(
                            ui,
                            layout,
                            &DrawRows {
                                content_top,
                                viewport,
                                cull,
                                overscan: OVERSCAN_PT,
                                pinned: &pinned,
                            },
                            |ui, _row, pos| {
                                let r = &rows[pos];
                                let top = ui.cursor().top();
                                if labels {
                                    ui.label(format!("dòng {pos}"));
                                }
                                let used = ui.cursor().top() - top;
                                let (rect, _) = ui.allocate_exact_size(
                                    Vec2::new(200.0, (r.height - used).max(0.0)),
                                    Sense::hover(),
                                );
                                let rect = Rect::from_min_max(Pos2::new(rect.left(), top), rect.max);
                                drawn.push(r.key.clone());
                                rects.insert(r.key.clone(), rect);
                            },
                        )
                    });
                if self.jump_fresh {
                    self.jump_fresh = false;
                    self.jump_flag_consumed += 1;
                }
                let resync = bottom_resync(
                    false,
                    jump.is_some(),
                    rendered,
                    out.state.unclamped_offset().y,
                    out.content_size.y,
                    out.inner_rect.height(),
                );
                if let Some(y) = resync {
                    snap_to_bottom(ctx, out.id, y);
                }
                let mut offset = resync.unwrap_or(out.state.unclamped_offset().y);
                if self.cull_setting {
                    let after = self.scroll.after_show(
                        ctx,
                        &mut self.layout,
                        ShownArea {
                            id: out.id,
                            offset_y: out.state.unclamped_offset().y,
                            content_h: out.content_size.y,
                            inner_h: out.inner_rect.height(),
                        },
                        &out.inner,
                        resync,
                    );
                    offset = after.offset_y;
                }
                self.viewport = out.inner_rect;
                self.offset = offset;
                self.content_h = out.content_size.y;
            });
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame_with(Vec::new());
        }
    }

    /// Moves the view like a scrollbar drag: a small wheel step first, since a user scroll
    /// is what makes egui leave stick-to-bottom, then the offset itself.
    fn set_offset(&mut self, y: f32) {
        self.frame_with(wheel(2.0));
        self.frames(2);
        let id = self.scroll_id.expect("ran a frame");
        write_offset(&self.ctx, id, y, false);
    }

    /// Final-pass top visible row and its screen y.
    fn top_visible(&self) -> (String, f32) {
        let top = self.viewport.top();
        let key = self
            .drawn
            .iter()
            .filter(|k| self.rects[*k].bottom() > top)
            .min_by(|a, b| self.rects[*a].top().total_cmp(&self.rects[*b].top()))
            .expect("a visible row")
            .clone();
        let y = self.rects[&key].top();
        (key, y)
    }

    fn real_total(&self) -> f32 {
        HEADER + self.rows.iter().map(|r| r.height).sum::<f32>()
    }

    /// Real content y of the viewport top: rows above the top visible row at real height.
    fn real_view_top(&self) -> f32 {
        let (key, y) = self.top_visible();
        let idx = self.rows.iter().position(|r| r.key == key).expect("row");
        let above: f32 = HEADER + self.rows[..idx].iter().map(|r| r.height).sum::<f32>();
        above + (self.viewport.top() - y)
    }

    fn index_of(&self, key: &str) -> usize {
        self.rows.iter().position(|r| r.key == key).expect("row")
    }

    fn settle_in_middle(&mut self) {
        self.set_offset(self.content_h / 2.0);
        self.frames(6);
        assert!(!self.scroll.at_bottom());
    }
}

fn wheel(dy: f32) -> Vec<Event> {
    vec![
        Event::PointerMoved(Pos2::new(VIEW_W / 2.0, VIEW_H / 2.0)),
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, dy),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        },
    ]
}

#[test]
fn case1_total_height_matches_full_drawing_once_measured() {
    let mut full = Harness::new(300, false);
    full.frames(2);
    let mut culled = Harness::new(300, true);
    let mut y = 0.0;
    while y < culled.real_total() {
        culled.set_offset(y);
        culled.frames(2);
        y += 300.0;
    }
    culled.frames(2);
    assert!(
        (full.content_h - culled.content_h).abs() <= 0.5,
        "full {} vs culled {}",
        full.content_h,
        culled.content_h
    );
    assert_eq!(full.drawn.len(), 300);
}

#[test]
fn case2_draws_about_the_viewport_plus_overscan() {
    let mut h = Harness::new(300, true);
    h.settle_in_middle();
    let band = h.viewport.expand2(Vec2::new(0.0, OVERSCAN_PT));
    let expected = h
        .rows
        .iter()
        .filter(|r| h.rects.get(&r.key).is_some_and(|rect| rect.intersects(band)))
        .count();
    let visible = h
        .drawn
        .iter()
        .filter(|k| h.rects[*k].intersects(h.viewport))
        .count();
    assert!(visible >= 1);
    assert!(h.drawn.len() >= visible);
    assert!(h.drawn.len() <= expected + 2, "drawn {} expected {}", h.drawn.len(), expected);
    assert!(h.drawn.len() < 60, "drawn {}", h.drawn.len());
}

#[test]
fn case3_insert_rows_at_top_keeps_the_anchor() {
    let mut h = Harness::new(300, true);
    h.settle_in_middle();
    let (key, y) = h.top_visible();
    let extra: Vec<TestRow> = heights(50, 99)
        .into_iter()
        .enumerate()
        .map(|(i, height)| TestRow {
            key: format!("old{i}"),
            height,
            sig: 1,
        })
        .collect();
    h.rows.splice(0..0, extra);
    h.dirty = true;
    h.frames(1);
    let after = h.rects.get(&key).expect("anchor drawn").top();
    assert!((after - y).abs() <= 1.0, "anchor moved {}", after - y);
}

#[test]
fn case4_row_above_grows_and_the_anchor_stays() {
    let mut h = Harness::new(300, true);
    h.settle_in_middle();
    let (key, y) = h.top_visible();
    let above = h.index_of(&key) - 1;
    h.rows[above].height += 200.0;
    h.frames(1);
    let after = h.rects[&key].top();
    assert!((after - y).abs() <= 1.0, "anchor moved {}", after - y);
    assert!(h.passes <= 2);

    // Same with new data (signature change), as a translation arriving would do.
    let (key, y) = h.top_visible();
    let above = h.index_of(&key) - 1;
    h.rows[above].height += 200.0;
    h.rows[above].sig = 2;
    h.dirty = true;
    h.frames(1);
    let after = h.rects[&key].top();
    assert!((after - y).abs() <= 1.0, "anchor moved {}", after - y);
}

#[test]
fn case5_new_message_at_bottom_stays_at_bottom() {
    let mut h = Harness::new(300, true);
    h.frames(3);
    assert!(h.scroll.at_bottom());
    h.rows.push(TestRow {
        key: "new".into(),
        height: 180.0,
        sig: 1,
    });
    h.dirty = true;
    h.frames(1);
    let max = h.content_h - h.viewport.height();
    assert!((h.offset - max).abs() <= 1.0, "offset {} max {}", h.offset, max);
    let rect = h.rects["new"];
    assert!(rect.bottom() <= h.viewport.bottom() + 1.0 && rect.top() >= h.viewport.top());
}

#[test]
fn case6_history_image_and_new_message_in_one_frame_keep_the_anchor() {
    let mut h = Harness::new(300, true);
    h.settle_in_middle();
    let (key, y) = h.top_visible();
    let anchor_idx = h.index_of(&key);
    h.rows[anchor_idx - 1].height += 150.0;
    h.rows[anchor_idx - 1].sig = 3;
    let history: Vec<TestRow> = heights(30, 5)
        .into_iter()
        .enumerate()
        .map(|(i, height)| TestRow {
            key: format!("hist{i}"),
            height,
            sig: 1,
        })
        .collect();
    h.rows.splice(0..0, history);
    h.rows.push(TestRow {
        key: "incoming".into(),
        height: 90.0,
        sig: 1,
    });
    h.dirty = true;
    h.frames(1);
    let after = h.rects[&key].top();
    assert!((after - y).abs() <= 1.0, "anchor moved {}", after - y);
}

#[test]
fn case7_jump_to_far_unmeasured_row_lands_within_three_frames() {
    let mut h = Harness::new(300, true);
    assert!(h.scroll.at_bottom());
    let target = 20;
    assert!(!h.layout.is_measured(target));
    h.jump = Some(target);
    h.jump_fresh = true;
    let key = h.rows[target].key.clone();
    let mut landed_at = None;
    for frame in 1..=3 {
        h.frames(1);
        if h.rects.get(&key).is_some_and(|r| h.viewport.contains_rect(*r)) {
            landed_at = Some(frame);
            break;
        }
    }
    assert!(landed_at.is_some(), "target not in viewport after 3 frames");
    assert_eq!(h.jump_flag_consumed, 1, "jump flag consumed once");
    h.frames(4);
    let rect = h.rects[&key];
    assert!(h.viewport.contains_rect(rect), "target drifted out while settling");
}

#[test]
fn case8_drag_outside_text_draws_every_row() {
    let mut h = Harness::new(300, true);
    h.labels = true;
    h.settle_in_middle();
    assert!(h.drawn.len() < 300);
    let (key, _) = h.top_visible();
    let start = h.rects[&key].left_top() + Vec2::new(150.0, 6.0);
    h.frame_with(vec![
        Event::PointerMoved(start),
        Event::PointerButton {
            pos: start,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    h.frame_with(vec![Event::PointerMoved(start + Vec2::new(30.0, 120.0))]);
    h.frames(1);
    assert_eq!(h.drawn.len(), h.rows.len(), "held button: no row skipped");
    let end = start + Vec2::new(30.0, 120.0);
    h.frame_with(vec![Event::PointerButton {
        pos: end,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    h.frames(1);
    assert!(h.drawn.len() < h.rows.len(), "released: culled again");
}

/// A real click spans frames: press, hold still, release. While it can still be a click the
/// list must stay culled and nothing under the pointer may move, or egui drops the click
/// (the file card's "Mở" / "Lưu về máy" / "Xem trước" buttons did nothing in v0.13.0).
#[test]
fn case8b_click_held_across_frames_keeps_culling_and_rows_in_place() {
    let mut h = Harness::new(300, true);
    h.labels = true;
    h.settle_in_middle();
    let culled = h.drawn.len();
    assert!(culled < 300);
    let (key, _) = h.top_visible();
    let before = h.rects[&key];
    let at = before.left_top() + Vec2::new(4.0, 6.0);
    h.frame_with(vec![
        Event::PointerMoved(at),
        Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    h.frames(3);
    assert_eq!(h.drawn.len(), culled, "a pending click must not switch to drawing every row");
    assert_eq!(h.rects[&key], before, "the row under a pending click moved");
    h.frame_with(vec![Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    assert_eq!(h.rects[&key], before, "the row moved on release");
}

fn primary(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

impl Harness {
    /// Drags from `from` to `to` over several frames like a real mouse, then releases.
    fn drag_select(&mut self, from: Pos2, to: Pos2) {
        self.frame_with(vec![Event::PointerMoved(from)]);
        self.frame_with(vec![primary(from, true)]);
        for step in 1..=80 {
            self.frame_with(vec![Event::PointerMoved(from.lerp(to, step as f32 / 80.0))]);
        }
        self.frame_with(vec![primary(to, false)]);
        self.frames(3);
    }

    fn copy(&mut self) -> String {
        self.frame_with(vec![Event::Copy]);
        self.copied.clone()
    }

    /// Rows whose label is on screen, top to bottom.
    fn rows_on_screen(&self) -> Vec<String> {
        let mut keys: Vec<String> = self
            .drawn
            .iter()
            .filter(|k| {
                let r = self.rects[*k];
                r.top() >= self.viewport.top() && r.top() + 20.0 <= self.viewport.bottom()
            })
            .cloned()
            .collect();
        keys.sort_by(|a, b| self.rects[a].top().total_cmp(&self.rects[b].top()));
        keys
    }
}

/// Rows above were never measured. Starting a selection must not move the label off screen or
/// change its id, or egui drops the selection and Ctrl+C copies nothing.
#[test]
fn drag_selects_text_in_one_message_and_copies_it() {
    for at_bottom in [true, false] {
        let mut h = Harness::new(300, true);
        h.labels = true;
        h.frames(3);
        if !at_bottom {
            h.settle_in_middle();
        }
        assert!(h.drawn.len() < 300, "the list starts culled");
        let key = h.rows_on_screen()[0].clone();
        let from = h.rects[&key].left_top() + Vec2::new(0.0, 6.0);
        h.drag_select(from, from + Vec2::new(150.0, 0.0));
        assert!(h.drawn.len() < 300, "selecting text keeps the list culled");
        assert_eq!(h.copy(), format!("dòng {}", h.index_of(&key)), "at_bottom={at_bottom}");
    }
}

#[test]
fn drag_selects_text_across_messages_and_copies_it() {
    let mut h = Harness::new(300, true);
    h.labels = true;
    h.settle_in_middle();
    let keys = h.rows_on_screen();
    let from = h.rects[&keys[0]].left_top() + Vec2::new(0.0, 6.0);
    let to = h.rects[&keys[1]].left_top() + Vec2::new(51.0, 6.0);
    h.drag_select(from, to);
    let copied = h.copy();
    let lines: Vec<&str> = copied.lines().filter(|l| !l.is_empty()).collect();
    let first = h.index_of(&keys[0]);
    assert_eq!(lines, [format!("dòng {first}"), format!("dòng {}", first + 1)]);
}

/// History loading above shifts every row index; the selection must stay on its message.
#[test]
fn selection_survives_rows_inserted_above() {
    let mut h = Harness::new(100, true);
    h.labels = true;
    h.settle_in_middle();
    let key = h.rows_on_screen()[0].clone();
    let from = h.rects[&key].left_top() + Vec2::new(0.0, 6.0);
    h.drag_select(from, from + Vec2::new(150.0, 0.0));
    let old: Vec<TestRow> = (0..5)
        .map(|i| TestRow { key: format!("old{i}"), height: 60.0, sig: 1 })
        .collect();
    h.rows.splice(0..0, old);
    h.dirty = true;
    h.frames(3);
    assert_eq!(h.copy(), format!("dòng {}", h.index_of(&key)));
}

/// Scrolling draws and measures other rows; the selection stays while its label is on screen.
#[test]
fn selection_survives_scrolling() {
    for dy in [40.0, -40.0] {
        let mut h = Harness::new(300, true);
        h.labels = true;
        h.settle_in_middle();
        let keys = h.rows_on_screen();
        let key = keys[keys.len() / 2].clone();
        let from = h.rects[&key].left_top() + Vec2::new(0.0, 6.0);
        h.drag_select(from, from + Vec2::new(150.0, 0.0));
        let want = format!("dòng {}", h.index_of(&key));
        let mut steps = 0;
        loop {
            h.frame_with(wheel(dy));
            h.frames(12);
            if !h.rows_on_screen().contains(&key) {
                break;
            }
            steps += 1;
            assert_eq!(h.copy(), want, "dy={dy} step={steps}");
        }
        assert!(steps > 2, "scrolled with the label on screen");
    }
}

#[test]
fn should_cull_waits_for_a_decided_drag() {
    let ctx = Context::default();
    let mut time = 0.0;
    let mut step = |events: Vec<Event>| {
        time += 1.0 / 60.0;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(VIEW_W, VIEW_H))),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut cull = None;
        ctx.run_pass(input, |ctx| cull = Some(should_cull(ctx, true, false)))
            .drop_without_applying_deltas();
        cull.expect("ran a pass")
    };
    let at = Pos2::new(100.0, 100.0);
    assert!(step(vec![Event::PointerMoved(at)]));
    let press = Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    };
    assert!(step(vec![press]), "press frame");
    assert!(step(Vec::new()), "held still: still a click");
    assert!(!step(vec![Event::PointerMoved(at + Vec2::new(0.0, 40.0))]), "moved past the click threshold");
    assert!(!step(Vec::new()), "drag goes on");
}

#[test]
fn case9_row_with_open_menu_is_drawn_when_scrolled_out() {
    let mut h = Harness::new(300, true);
    h.settle_in_middle();
    let (key, _) = h.top_visible();
    let idx = h.index_of(&key);
    h.ctx.data_mut(|d| {
        d.insert_temp(Id::unique(CONTEXT_MENU_KEY), (format!("{key}_0"), Pos2::ZERO, idx));
    });
    h.set_offset(0.0);
    h.frames(3);
    assert!(h.drawn.contains(&key), "menu row dropped");
    assert!(!h.rects[&key].intersects(h.viewport));
    assert!(h.drawn.len() < 80);
}

#[test]
fn wheel_input_is_not_undone_while_rows_get_measured() {
    let mut h = Harness::new(300, true);
    h.settle_in_middle();
    let before = h.real_view_top();
    for _ in 0..30 {
        h.frame_with(wheel(40.0));
    }
    h.frames(30);
    let moved = before - h.real_view_top();
    assert!((moved - 1200.0).abs() <= 2.0, "scrolled {moved} for 1200 of wheel");
}

#[test]
fn single_pass_budget_still_converges() {
    let mut h = Harness::new(300, true);
    h.ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::MIN);
    h.settle_in_middle();
    let (key, y) = h.top_visible();
    let above = h.index_of(&key) - 1;
    h.rows[above].height += 200.0;
    h.frames(2);
    let after = h.rects[&key].top();
    assert!((after - y).abs() <= 1.0, "anchor moved {}", after - y);
}
