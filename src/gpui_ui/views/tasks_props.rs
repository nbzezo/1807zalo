//! Properties of the open task: tiles for what is set, chips for what can be added, and the
//! popovers that change them.

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, AppContext, Context, Div, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use super::tasks_detail::{card_note, DateSlot};
use super::tasks_fields::TaskField;
use super::tasks_nav::one_line;
use super::tasks_page::{caption, card_line, label_text};
use super::tasks_toolbar::ticked;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::attachments::PickMode;
use crate::app_core::model::labels::LabelChange;
use crate::gpui_ui::components::button::TextButton;
use crate::gpui_ui::components::check_box::check_box;
use crate::gpui_ui::components::chip::Chip;
use crate::gpui_ui::components::date_editor::{DateEditor, DatePicked, DATE_EDITOR_WIDTH};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::menu::MenuItem;
use crate::gpui_ui::components::paint::dashed_outline;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::components::segmented::Segmented;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, solid, Palette};
use crate::labels::DEFAULT_LABELS;
use crate::personal_tasks::{RelatedKind, RelatedParty, TaskKind, TaskPriority, TaskRepeat};
use crate::ui_core::control_metrics::{CHIP_DOT, CHIP_PAD_X};
use crate::ui_core::date_pick::{format_field, parse_field, span_text};
use crate::ui_core::lucide;
use crate::ui_core::note_board::preview;
use crate::ui_core::task_board::{priority_name, state_name};
use crate::ui_core::task_props::{Prop, PropPart};
use crate::ui_core::task_words::{repeat_name, CLOSED_STATES, OPEN_STATES, PRIORITIES};
use crate::ui_core::type_scale::TextRole;

const TILE_HEIGHT: f32 = 30.0;
const TILE_PAD: f32 = 10.0;
/// Widest text in a tile.
const TILE_TEXT: f32 = 220.0;
const AVATAR: f32 = 20.0;
const ADD_HEIGHT: f32 = 28.0;
const BODY_WIDTH: f32 = 240.0;
const LABELS_WIDTH: f32 = 260.0;
const RELATED_WIDTH: f32 = 300.0;
const SCHEDULE_WIDTH: f32 = 320.0;
/// Most people and groups offered as related.
const RELATED_SHOWN: usize = 48;

fn priority_ink(pal: &Palette, priority: TaskPriority) -> Hsla {
    match priority {
        TaskPriority::Urgent => pal.danger,
        TaskPriority::High => pal.warning,
        TaskPriority::Medium => pal.primary,
        TaskPriority::Low => pal.text_muted,
    }
}

impl Workspace {
    /// What is set, each with its value; a click opens its popover.
    pub(super) fn property_tiles(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(editor) = self.open_editor() else { return div() };
        let appointment = editor.task.content.kind == TaskKind::Appointment;
        let now = chrono::Local::now().naive_local();
        let tiles: Vec<(Prop, Vec<PropPart>)> =
            Prop::tiles(editor).into_iter().map(|prop| (prop, prop.parts(editor, self.label_catalog(), now))).collect();
        let mut row = div().flex().flex_wrap().gap_x(pt(8.0)).gap_y(pt(4.0));
        for (prop, parts) in tiles {
            row = row.child(self.property_tile(prop, prop.caption(appointment), &parts, width, window, cx));
        }
        row
    }

    fn property_tile(
        &mut self,
        prop: Prop,
        name: &'static str,
        parts: &[PropPart],
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let pal = palette(cx);
        let words = parts.iter().map(|part| match part {
            PropPart::Text(text) => text.as_str(),
            PropPart::Label { name, .. } | PropPart::Avatar(name) => name.as_str(),
            PropPart::Priority(priority) => priority_name(*priority),
        });
        let spoken = format!("{name}: {}", words.collect::<Vec<_>>().join(", "));
        let mut value = div().flex().items_center().min_w_0();
        let mut before_is_avatar = false;
        for (at, part) in parts.iter().enumerate() {
            let is_avatar = matches!(part, PropPart::Avatar(_));
            let gap = match (at, is_avatar && before_is_avatar) {
                (0, _) => 0.0,
                (_, true) => -4.0,
                (_, false) => 8.0,
            };
            before_is_avatar = is_avatar;
            let dotted = |ink: Hsla, text: String| {
                let dot = div().flex_none().size(pt(CHIP_DOT)).rounded(pt(CHIP_DOT * 0.5)).mr(pt(6.0)).bg(ink);
                div().flex().items_center().min_w_0().child(dot).child(one_line(text).max_w(pt(TILE_TEXT)))
            };
            let part = match part {
                PropPart::Text(text) => div().min_w_0().child(one_line(text.clone()).max_w(pt(TILE_TEXT))),
                PropPart::Label { color, name } => dotted(solid(*color), name.clone()),
                PropPart::Priority(priority) => {
                    dotted(priority_ink(&pal, *priority), priority_name(*priority).to_owned())
                }
                PropPart::Avatar(name) => div().flex_none().child(initials_circle(name, AVATAR, cx)),
            };
            value = value.child(part.ml(pt(gap)));
        }
        let key = SharedString::from(prop.key());
        let toggle = self.prop_toggle(prop, key.clone(), cx);
        let tile = Press::new(key.clone(), spoken.clone())
            .tooltip(Some(spoken.into()))
            .radius(8.0)
            .on_click(Some(toggle))
            .render(window, cx)
            .h(pt(TILE_HEIGHT))
            .max_w(pt(width.max(60.0)))
            .px(pt(TILE_PAD))
            .bg(pal.bg_input_track)
            .hover(|style| style.bg(pal.bg_hover))
            .role_text(TextRole::Label)
            .text_color(pal.text_primary)
            .child(value);
        let rows = move |view: &mut Self, window: &mut Window, cx: &mut Context<Self>| view.prop_body(prop, window, cx);
        let tile = self.with_task_card(&key, tile, BODY_WIDTH, rows, window, cx);
        div().flex().flex_col().gap(pt(3.0)).child(caption(name, cx).strong()).child(tile)
    }

    /// Opens the popover of `prop`, with the date editor it needs.
    fn prop_toggle(&self, prop: Prop, key: SharedString, cx: &Context<Self>) -> ClickHandler {
        Self::on_click(cx, move |view, window, cx| {
            view.tasks.date = None;
            view.tasks.minutes_of = None;
            view.tasks.card.toggle(key.clone(), window, cx);
            if view.tasks.card.is_open() {
                match prop {
                    Prop::Due => view.open_date(false, window, cx),
                    Prop::Start => view.open_date(true, window, cx),
                    Prop::Time => {
                        let end = view.tasks.time_end;
                        view.open_date(!end, window, cx);
                    }
                    Prop::Location => {
                        view.task_line(TaskField::Location, "Thêm địa điểm", window, cx);
                        view.focus_task_field(TaskField::Location, window, cx);
                    }
                    _ => {}
                }
            }
            cx.notify();
        })
    }

    /// Make the date editor for the start or the end of the task.
    fn open_date(&mut self, is_start: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.open_editor() else { return };
        let text = if is_start { editor.start.clone() } else { editor.due.clone() };
        let clear = match (editor.task.content.kind, is_start) {
            (TaskKind::Appointment, _) => None,
            (TaskKind::Work, true) => Some("Bỏ ngày bắt đầu"),
            (TaskKind::Work, false) => Some("Bỏ hạn"),
        };
        let editor = cx.new(|cx| DateEditor::new(&text, clear, window, cx));
        let picked = cx.subscribe(&editor, move |view, _, DatePicked(text), cx| {
            view.edit_task(
                |editor| {
                    if is_start && editor.task.content.kind == TaskKind::Appointment {
                        keep_length(editor, text);
                    }
                    let field = if is_start { &mut editor.start } else { &mut editor.due };
                    field.clone_from(text);
                },
                cx,
            );
        });
        self.tasks.date = Some(DateSlot { is_start, editor, _picked: picked });
    }

    /// The date editor, showing the present value.
    fn date_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let slot = self.tasks.date.as_ref()?;
        let editor = self.open_editor()?;
        let text = if slot.is_start { editor.start.clone() } else { editor.due.clone() };
        let shown = slot.editor.clone();
        shown.update(cx, |shown, cx| shown.follow(&text, window, cx));
        Some(shown.into_any_element())
    }

    /// Chips for the properties without a value; "Checklist" adds a line at once.
    pub(super) fn add_chips(&mut self, missing: &[Prop], window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let mut chips = div().flex().flex_wrap().gap(pt(6.0));
        for prop in missing {
            let prop = *prop;
            // The same as that of its tile, under which the open card goes on once the property is set.
            let key = SharedString::from(prop.key());
            let text = format!("+ {}", prop.add_name());
            let click: ClickHandler = if prop == Prop::Checklist {
                Self::on_click(cx, |view, _, cx| view.add_check_line(cx))
            } else {
                self.prop_toggle(prop, key.clone(), cx)
            };
            let chip = Press::new(key.clone(), text.clone())
                .radius(11.0)
                .on_click(Some(click))
                .render(window, cx)
                .h(pt(ADD_HEIGHT))
                .px(pt(CHIP_PAD_X))
                .whitespace_nowrap()
                .role_text(TextRole::Label)
                .text_color(pal.text_secondary)
                .hover(|style| style.bg(pal.bg_hover))
                .child(dashed_outline(pal.text_muted.opacity(150.0 / 255.0), 11.0))
                .child(text);
            let rows =
                move |view: &mut Self, window: &mut Window, cx: &mut Context<Self>| view.prop_body(prop, window, cx);
            chips = chips.child(self.with_task_card(&key, chip, BODY_WIDTH, rows, window, cx));
        }
        chips
    }

    /// What the popover of `prop` holds.
    fn prop_body(&mut self, prop: Prop, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        match prop {
            Prop::Labels => self.labels_body(window, cx),
            Prop::Due | Prop::Start => self.date_body(window, cx).into_iter().collect(),
            Prop::Time => self.time_body(window, cx),
            Prop::State => self.state_body(cx),
            Prop::Priority => {
                let now = self.open_editor().map(|editor| editor.task.content.priority);
                let rows = PRIORITIES.into_iter().enumerate().map(|(at, priority)| {
                    let item = ticked(("prop-priority", at), priority_name(priority), now == Some(priority));
                    Self::card_row(item, cx, move |view, cx| {
                        view.edit_task(|editor| editor.task.content.priority = priority, cx);
                    })
                });
                let mut rows: Vec<_> = rows.collect();
                rows.push(card_note("Cờ màu cũng hiện ở dòng trong danh sách.", BODY_WIDTH, cx));
                rows
            }
            Prop::Remind | Prop::Repeat => self.schedule_body(window, cx),
            Prop::Location => self.location_body(window, cx),
            Prop::Related => self.related_body(window, cx),
            Prop::Files => self.files_body(cx),
            Prop::Checklist => Vec::new(),
        }
    }

    fn state_body(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(editor) = self.open_editor() else { return Vec::new() };
        let once = editor.task.content.repeat == TaskRepeat::Once;
        let now = editor.task.content.state;
        let rows = OPEN_STATES.into_iter().chain(CLOSED_STATES).enumerate().map(|(at, state)| {
            let item = ticked(("prop-state", at), state_name(state), now == state).enabled(!state.terminal() || once);
            Self::card_row(item, cx, move |view, cx| {
                view.edit_task(|editor| editor.task.content.state = state, cx);
            })
        });
        let mut rows: Vec<_> = rows.collect();
        if !once {
            let told = "Hoàn thành / Đã hủy chỉ áp dụng kỳ đang xem: đổi trong danh sách hoặc lịch.";
            rows.push(card_note(told, BODY_WIDTH, cx));
        }
        rows
    }

    /// Start and end of an appointment in one calendar, and shortcuts for its length.
    fn time_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let end = self.tasks.time_end;
        let page = cx.weak_entity();
        let sides = [(false, "Bắt đầu"), (true, "Kết thúc")];
        let sides = Segmented::new("task-time-side", end, sides, move |end, window, cx| {
            let _ = page.update(cx, |view, cx| {
                view.tasks.time_end = end;
                view.open_date(!end, window, cx);
                cx.notify();
            });
        });
        let mut body = div().flex().flex_col().w(pt(DATE_EDITOR_WIDTH)).gap(pt(8.0)).child(div().flex().child(sides));
        body = body.children(self.date_body(window, cx));
        let Some(editor) = self.open_editor() else { return Vec::new() };
        if let Some(start) = parse_field(&editor.start) {
            let due = parse_field(&editor.due);
            let chips = [30_i64, 60, 90, 120].into_iter().enumerate().map(|(at, minutes)| {
                let target = start + chrono::Duration::minutes(minutes);
                Chip::new(("task-length", at), span_text(minutes), due == Some(target)).on_click(
                    cx.listener(move |view, _, _, cx| view.edit_task(|editor| editor.due = format_field(target), cx)),
                )
            });
            let chips = div().flex().flex_wrap().gap(pt(4.0)).children(chips);
            body = body.child(label_text("Thời lượng", cx)).child(chips);
        }
        let told = caption("Lịch hẹn cần cả giờ bắt đầu và giờ kết thúc.", cx);
        vec![body.child(told).into_any_element()]
    }

    /// Repeating and the reminder before the deadline.
    fn schedule_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(editor) = self.open_editor() else { return Vec::new() };
        let (repeat, before) = (editor.task.content.repeat, editor.task.content.remind_before_ms);
        let repeats = [TaskRepeat::Once, TaskRepeat::Daily, TaskRepeat::Weekly, TaskRepeat::Monthly];
        let page = cx.weak_entity();
        let repeats = repeats.map(|repeat| (repeat, repeat_name(repeat)));
        let repeats = Segmented::new("task-repeat", repeat, repeats, move |repeat, _, cx| {
            let _ = page.update(cx, |view, cx| {
                view.edit_task(|editor| editor.task.content.repeat = repeat, cx);
            });
        });
        let chip = |at: usize, text: &'static str, value: Option<i64>| {
            Chip::new(("task-remind", at), text, before == value).on_click(cx.listener(move |view, _, _, cx| {
                view.edit_task(|editor| editor.task.content.remind_before_ms = value, cx);
            }))
        };
        let minutes = [(5_i64, "5 phút"), (15, "15 phút"), (30, "30 phút"), (60, "1 giờ")];
        let chips = std::iter::once(chip(0, "Không nhắc", None))
            .chain(minutes.iter().enumerate().map(|(at, (minutes, text))| chip(at + 1, text, Some(minutes * 60_000))));
        let chips = div().flex().flex_wrap().gap(pt(6.0)).children(chips.collect::<Vec<_>>());
        let muted =
            |text: &'static str| div().role_text(TextRole::Label).text_color(palette(cx).text_muted).child(text);
        let mut body = div()
            .flex()
            .flex_col()
            .w(pt(SCHEDULE_WIDTH))
            .gap(pt(8.0))
            .child(muted("Lặp lại"))
            .child(div().flex().child(repeats))
            .child(caption("Đổi mốc hoặc quy tắc lặp sẽ bắt đầu lịch mới và bỏ trạng thái các kỳ cũ.", cx))
            .child(muted("Nhắc trước hạn"))
            .child(chips);
        if let Some(before) = before {
            let shown = (before / 60_000).to_string();
            if self.tasks.minutes_of.replace(before) != Some(before) {
                self.tasks.minutes = shown;
            }
            let field = self.task_box(TaskField::Minutes, "", "Số phút nhắc trước", window, cx);
            let unit = label_text("phút", cx);
            body =
                body.child(div().flex().items_center().gap(pt(8.0)).child(div().w(pt(64.0)).child(field)).child(unit));
        }
        let told = "Công việc tính theo hạn (hoặc bắt đầu nếu chưa có hạn); lịch hẹn tính theo giờ bắt đầu. Cần bật thông báo và để ứng dụng chạy để nhận nhắc.";
        vec![body.child(caption(told, cx)).into_any_element()]
    }

    /// The minutes of the reminder were typed.
    pub(super) fn task_minutes_typed(&mut self) {
        let typed = self.tasks.minutes.trim().parse::<i64>().ok().filter(|minutes| *minutes >= 0);
        let Some(before) = typed.and_then(|minutes| minutes.checked_mul(60_000)) else { return };
        if let Some(editor) = self.tasks.data.detail.editor.as_mut().filter(|editor| editor.operation.is_none()) {
            editor.task.content.remind_before_ms = Some(before);
            self.tasks.minutes_of = Some(before);
        }
    }

    fn location_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let field = self.task_box(TaskField::Location, "Thêm địa điểm", "Địa điểm", window, cx);
        let mut rows = vec![div().w(pt(280.0)).child(field).into_any_element()];
        if self.open_editor().is_some_and(|editor| !editor.task.content.location.is_empty()) {
            let clear = TextButton::new("task-location-clear", None, "Xóa địa điểm");
            let clear = clear.on_click(cx.listener(|view, _, window, cx| {
                view.edit_task(|editor| editor.task.content.location.clear(), cx);
                view.close_task_card(window, cx);
            }));
            rows.push(div().flex().pt(pt(8.0)).child(clear).into_any_element());
        }
        rows
    }

    /// Labels of the task, and a new one from what is searched.
    fn labels_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let search = self.task_line(TaskField::LabelQuery, "Tìm nhãn", window, cx);
        let typed = self.tasks.data.detail.label_query.trim().to_owned();
        let query = typed.to_lowercase();
        let chosen = self.open_editor().map(|editor| editor.task.label_ids.clone()).unwrap_or_default();
        let catalog = self.label_catalog().to_vec();
        let found: Vec<_> = catalog.iter().filter(|label| label.name.to_lowercase().contains(&query)).collect();
        let boxes = found.into_iter().map(|label| {
            let (id, on) = (label.id, chosen.contains(&label.id));
            let turn = Self::on_click(cx, move |view, _, cx| {
                view.edit_task(
                    |editor| {
                        editor.task.label_ids.retain(|other| *other != id);
                        if !on {
                            editor.task.label_ids.push(id);
                        }
                    },
                    cx,
                );
            });
            let dot = Some(solid(label.color));
            check_box(("task-label", id as u64), label.name.clone(), on, dot, turn, window, cx).into_any_element()
        });
        let boxes: Vec<_> = boxes.collect();
        let list = div().id("task-labels-list").flex().flex_col().gap(pt(6.0)).max_h(pt(220.0)).overflow_y_scroll();
        let search = TextField::new(&search, "Tìm nhãn").search();
        let mut rows = vec![div()
            .flex()
            .flex_col()
            .w(pt(LABELS_WIDTH))
            .gap(pt(8.0))
            .child(search)
            .child(list.children(boxes))
            .into_any_element()];
        let exact = catalog.iter().any(|label| label.name.trim().to_lowercase() == query);
        if !query.is_empty() && !exact {
            let make = MenuItem::new("task-label-new", format!("Tạo nhãn “{typed}”")).icon(lucide::PLUS);
            let make = make.on_click(cx.listener(move |view, _, _, cx| view.make_task_label(typed.clone(), cx)));
            rows.push(make.into_any_element());
        } else if catalog.is_empty() {
            rows.push(card_note("Chưa có nhãn. Gõ tên để tạo nhãn mới.", LABELS_WIDTH, cx));
        }
        rows.push(card_line(cx));
        let manage = MenuItem::new("task-label-manage", "Quản lý phân loại…").icon(lucide::TAG);
        rows.push(Self::card_row(manage, cx, |_, cx| cx.emit(WorkspaceEvent::ManageLabels { create: false })));
        rows
    }

    /// Make a label and put it on the open task once it is stored.
    fn make_task_label(&mut self, name: String, cx: &mut Context<Self>) {
        let color = DEFAULT_LABELS[self.label_catalog().len() % DEFAULT_LABELS.len()].1;
        self.tasks.label_wanted = Some((self.tasks.data.detail.nonce, name.trim().to_owned()));
        self.change_labels(LabelChange::Create { name, color }, cx);
    }

    /// The labels changed: the one asked for may be there now.
    pub(super) fn task_labels_changed(&mut self, cx: &mut Context<Self>) {
        let catalog = self.label_catalog().to_vec();
        self.tasks.data.view.keep_labels(&catalog);
        self.tasks.stale = true;
        let Some((nonce, name)) = self.tasks.label_wanted.clone() else { return };
        if nonce != self.tasks.data.detail.nonce {
            self.tasks.label_wanted = None;
            return;
        }
        let Some(label) = catalog.iter().find(|label| label.name.trim() == name) else { return };
        let id = label.id;
        self.tasks.label_wanted = None;
        self.tasks.data.detail.label_query.clear();
        self.edit_task(
            |editor| {
                if !editor.task.label_ids.contains(&id) {
                    editor.task.label_ids.push(id);
                }
            },
            cx,
        );
    }

    /// People and groups the task is about.
    fn related_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let hint = "Tìm tên trong danh bạ và nhóm";
        let search = self.task_line(TaskField::RelatedQuery, hint, window, cx);
        let search = TextField::new(&search, "Tìm cá nhân và nhóm liên quan").search();
        let related = self.open_editor().map(|editor| editor.task.related.clone()).unwrap_or_default();
        let query = crate::vn_search::NameQuery::new(&self.tasks.data.detail.related_query);
        let mut rows = Vec::new();
        if query.is_empty() && !related.is_empty() {
            rows.push(caption(format!("Đã chọn · {}", related.len()), cx).strong().into_any_element());
            for (at, party) in related.iter().enumerate() {
                rows.push(self.party_row(("task-party", at), party.clone(), true, window, cx));
            }
        }
        let title = if query.is_empty() { "Gần đây" } else { "Kết quả" };
        rows.push(caption(title, cx).strong().into_any_element());
        let mut seen = std::collections::HashSet::new();
        let locked = self.locked_threads(cx);
        let found: Vec<RelatedParty> = self
            .data
            .threads
            .iter()
            .filter(|thread| thread.id != self.account.send2me_id && !locked.contains(&thread.id))
            .filter(|thread| query.matches(&thread.name))
            .filter(|thread| seen.insert((thread.is_group, thread.id.clone())))
            .take(RELATED_SHOWN)
            .map(|thread| RelatedParty {
                kind: if thread.is_group { RelatedKind::Group } else { RelatedKind::Person },
                id: thread.id.clone(),
                display_name: thread.name.clone(),
            })
            .collect();
        for (at, party) in found.into_iter().enumerate() {
            let on = related.iter().any(|other| other.kind == party.kind && other.id == party.id);
            if !(on && query.is_empty()) {
                rows.push(self.party_row(("task-party-found", at), party, on, window, cx));
            }
        }
        let list = div().id("task-related-list").flex().flex_col().gap(pt(3.0)).max_h(pt(260.0)).overflow_y_scroll();
        let told = "Tối đa 48 kết quả từ danh bạ và nhóm đã tải. Nhập tên để thu hẹp.";
        vec![div()
            .flex()
            .flex_col()
            .w(pt(RELATED_WIDTH))
            .gap(pt(8.0))
            .child(search)
            .child(list.children(rows))
            .child(caption(told, cx))
            .into_any_element()]
    }

    /// A person or group; a click adds or removes it.
    fn party_row(
        &self,
        id: (&'static str, usize),
        party: RelatedParty,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pal = palette(cx);
        let kind = if party.kind == RelatedKind::Group { "Nhóm" } else { "Cá nhân" };
        let name = party.display_name.clone();
        let turn = Self::on_click(cx, move |view, _, cx| {
            let party = party.clone();
            view.edit_task(
                |editor| {
                    editor.task.related.retain(|other| !(other.kind == party.kind && other.id == party.id));
                    if !on {
                        editor.task.related.push(party);
                    }
                },
                cx,
            );
        });
        let text = one_line(preview(&name, 40)).role_text(TextRole::Label).text_color(pal.text_primary);
        Press::new(id, format!("{kind} · {name}"))
            .toggle(Role::CheckBox, on)
            .on_click(Some(turn))
            .render(window, cx)
            .w_full()
            .h(pt(34.0))
            .px(pt(6.0))
            .gap(pt(8.0))
            .hover(|style| style.bg(pal.bg_hover))
            .child(initials_circle(&name, 24.0, cx))
            .child(text)
            .child(caption(kind, cx).flex_none())
            .when(on, |el| el.child(div().flex_1()).child(icon(lucide::CHECK, 15.0).text_color(pal.primary_text)))
            .into_any_element()
    }

    /// Where a file can come from.
    fn files_body(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let enabled = self.may_add_task_files();
        let local = MenuItem::new("files-local", "Tệp trên máy…").icon(lucide::PAPERCLIP).enabled(enabled);
        let photos = MenuItem::new("files-photos", "Ảnh…").icon(lucide::IMAGE).enabled(enabled);
        let sent = MenuItem::new("files-sent", "Tệp trong hội thoại…").icon(lucide::FOLDER_OPEN).enabled(enabled);
        vec![
            Self::card_row(local, cx, |view, cx| view.pick_task_files(PickMode::Files, None, false, cx)),
            Self::card_row(photos, cx, |view, cx| view.pick_task_files(PickMode::Images, None, false, cx)),
            Self::card_row(sent, cx, |view, cx| view.choose_sent_file(cx)),
            card_note("Có thể kéo tệp vào ngăn hoặc dán ảnh bằng Ctrl+V.", BODY_WIDTH, cx),
        ]
    }
}

/// The start of an appointment moves to `start`: its end moves along.
fn keep_length(editor: &mut crate::task_editor::TaskEditor, start: &str) {
    if let (Some(before), Some(after), Some(end)) =
        (parse_field(&editor.start), parse_field(start), parse_field(&editor.due))
    {
        editor.due = format_field(end + (after - before));
    }
}

/// Circle with both initials, which the avatars of the chat list leave out at this size.
fn initials_circle(name: &str, size: f32, cx: &App) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(pt(size))
        .rounded(pt(size * 0.5))
        .bg(solid(crate::ui_core::avatar::color(name, false)))
        .role_text(TextRole::Caption)
        .strong()
        .text_color(palette(cx).primary_fg)
        .child(crate::ui_core::avatar::initials(name))
}
