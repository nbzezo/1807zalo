//! Group poll card: question, options with counts and voters, and voting.

use std::collections::HashMap;
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, relative, Anchor, AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window,
};
use gpui_component::Selectable;

use super::menu::MenuItem;
use super::paint::{check_ring, dots_icon, spinner, SPINNER};
use super::popup::popover;
use super::press::{ClickHandler, Press};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, transparent, Palette};
use crate::poll::{selection_changed, PollDetail, PollOption, VoteBlock};
use crate::ui_core::lucide;
use crate::ui_core::poll_card::{flags_line, summary, voter_line, PollCardAction, PollCardState};
use crate::ui_core::type_scale::TextRole;

const MAX_WIDTH: f32 = 400.0;
const ROW_HEIGHT: f32 = 34.0;

type TextMaker = Rc<dyn Fn(SharedString) -> Div>;
type ActionHandler = Rc<dyn Fn(PollCardAction, &mut Window, &mut App)>;

/// Who looks at the card, and when.
#[derive(Clone, Default)]
pub struct PollViewer {
    pub uid: String,
    /// Display names of the group's members by user id.
    pub names: Rc<HashMap<String, String>>,
    pub now_ms: i64,
}

#[derive(IntoElement)]
pub struct PollCard {
    id: ElementId,
    /// Question from the chat event, shown until the detail arrives.
    question: SharedString,
    state: Rc<PollCardState>,
    viewer: PollViewer,
    on_action: ActionHandler,
    texts: TextMaker,
}

impl PollCard {
    pub fn new(
        id: impl Into<ElementId>,
        question: impl Into<SharedString>,
        state: Rc<PollCardState>,
        viewer: PollViewer,
        on_action: impl Fn(PollCardAction, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self { id: id.into(), question: question.into(), state, viewer, on_action: Rc::new(on_action), texts: Rc::new(|text| div().child(text)) }
    }

    /// Draw the words with `texts`, which may let the reader select them.
    pub fn texts(mut self, texts: impl Fn(SharedString) -> Div + 'static) -> Self {
        self.texts = Rc::new(texts);
        self
    }

    fn text(&self, text: impl Into<SharedString>) -> Div {
        (self.texts)(text.into())
    }

    fn button(&self, key: &'static str, text: &'static str, action: Option<PollCardAction>, window: &mut Window, cx: &mut App) -> gpui::Stateful<Div> {
        let on_action = self.on_action.clone();
        Press::new((self.id.clone(), key), text)
            .radius(8.0)
            .enabled(action.is_some())
            .fade_disabled()
            .on_click(action.map(|action| -> ClickHandler {
                Rc::new(move |_, window, cx| on_action(action.clone(), window, cx))
            }))
            .render(window, cx)
            .px(pt(10.0))
            .py(pt(6.0))
            .whitespace_nowrap()
            .child(text)
    }

    fn option(&self, detail: &PollDetail, option: &PollOption, view: &OptionView, window: &mut Window, cx: &mut App) -> Div {
        let pal = view.pal;
        let selected = view.selection.contains(&option.id);
        let share = if view.hidden || option.votes <= 0 { 0.0 } else { option.votes as f32 / view.max_votes as f32 };
        let radius = if detail.allow_multi_choices { 3.0 } else { 7.0 };
        let mark = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .relative()
            .size(pt(14.0))
            .rounded(pt(radius))
            .map(|el| {
                if selected {
                    el.bg(pal.primary).text_color(pal.primary_fg).child(icon(lucide::CHECK, 10.0))
                } else {
                    el.child(check_ring(14.0, radius).border_color(pal.text_muted))
                }
            });
        let (id, on_action) = (option.id, self.on_action.clone());
        let row = Press::new((self.id.clone(), format!("option-{id}")), option.content.clone())
            .toggle(if detail.allow_multi_choices { Role::CheckBox } else { Role::RadioButton }, selected)
            .enabled(view.can_vote)
            .radius(8.0)
            .on_click(Some(Rc::new(move |_, window, cx| on_action(PollCardAction::Toggle(id), window, cx))))
            .render(window, cx)
            .w_full()
            .min_h(pt(ROW_HEIGHT))
            .px(pt(8.0))
            .gap(pt(9.0))
            .bg(pal.bg_input_track)
            .border(pt(1.0))
            .border_color(if selected { pal.primary } else { transparent() })
            .when(view.can_vote, |el| el.hover(|style| style.border_color(pal.primary)))
            .when(share > 0.0, |el| {
                let fill = pal.primary.opacity(0.22);
                el.child(div().absolute().left(pt(-1.0)).top(pt(-1.0)).bottom(pt(-1.0)).w(relative(share)).rounded(pt(8.0)).bg(fill))
            })
            .child(mark)
            .child(div().relative().flex_1().min_w_0().child(option.content.clone()))
            .when(!view.hidden, |el| {
                let votes = div().relative().flex_none().role_text(TextRole::Label).text_color(pal.text_secondary);
                el.child(votes.child(option.votes.to_string()))
            });
        let voters = (!view.hidden && !detail.is_anonymous && !option.voters.is_empty())
            .then(|| voter_line(&option.voters, &self.viewer.names, &self.viewer.uid));
        div()
            .flex()
            .flex_col()
            .child(row)
            .children(voters.map(|line| caption(&pal).child(self.text(line))))
    }

    fn footer(&self, detail: &PollDetail, view: &OptionView, block: Option<VoteBlock>, window: &mut Window, cx: &mut App) -> Div {
        let pal = view.pal;
        let current = detail.my_choices(&self.viewer.uid);
        let changed = selection_changed(&view.selection, &current);
        let end: Vec<AnyElement> = if self.state.voting {
            vec![spinner((self.id.clone(), "voting"), SPINNER, pal.text_primary).into_any_element()]
        } else if let Some(block) = block {
            let glyph = if block == VoteBlock::Closed { lucide::LOCK } else { lucide::CLOCK };
            let reason = caption(&pal).flex().items_center().gap(pt(3.0)).child(icon(glyph, 11.0)).child(self.text(block.label()));
            vec![reason.into_any_element()]
        } else {
            let text = if current.is_empty() { "Bình chọn" } else { "Đổi lựa chọn" };
            let vote = self.button("vote", text, changed.then(|| PollCardAction::Submit(view.selection.clone())), window, cx);
            let vote = vote.px(pt(9.0)).py(pt(5.0)).border(pt(1.0)).border_color(pal.border);
            let vote = if changed {
                vote.bg(pal.primary).text_color(pal.primary_fg)
            } else {
                vote.bg(pal.bg_input_track).text_color(pal.text_muted)
            };
            let cancel = (self.state.draft.is_some() && changed).then(|| {
                let cancel = self.button("cancel", "Hủy", Some(PollCardAction::CancelDraft), window, cx);
                cancel.text_color(pal.text_primary).into_any_element()
            });
            cancel.into_iter().chain([vote.into_any_element()]).collect()
        };
        div()
            .flex()
            .items_center()
            .gap(pt(8.0))
            .role_text(TextRole::Label)
            .child(div().flex_1().min_w_0().text_color(pal.text_secondary).child(self.text(summary(detail, view.hidden))))
            .children(end)
    }

    /// "…" for the one who made the poll, while it runs.
    fn creator_menu(&self) -> Option<Div> {
        let detail = self.state.detail.as_ref()?;
        if detail.closed || self.viewer.uid.is_empty() || detail.creator != self.viewer.uid {
            return None;
        }
        let on_action = self.on_action.clone();
        let dots = Dots { id: (self.id.clone(), "more").into(), open: false };
        let menu = popover((self.id.clone(), "menu"), dots, 190.0, move |close, _, _| {
            let (close, on_action) = (close.clone(), on_action.clone());
            let end = MenuItem::new("poll-end", "Kết thúc bình chọn").icon(lucide::LOCK);
            let end = end.on_click(move |_, window, cx| {
                close(window, cx);
                on_action(PollCardAction::End, window, cx);
            });
            vec![end.into_any_element()]
        });
        // The button is taller than the line it stands in.
        Some(div().flex_none().my(pt(-8.0)).mr(pt(-6.0)).child(menu.anchor(Anchor::TopRight)))
    }

    fn body(&self, detail: &PollDetail, window: &mut Window, cx: &mut App) -> Div {
        let block = detail.vote_block(&self.viewer.uid, self.viewer.now_ms);
        let view = OptionView {
            pal: palette(cx),
            hidden: detail.results_hidden(&self.viewer.uid),
            selection: self.state.shown_selection(&self.viewer.uid),
            max_votes: detail.options.iter().map(|option| option.votes).max().unwrap_or(0).max(1),
            can_vote: block.is_none() && !self.state.voting,
        };
        let mut body = div().flex().flex_col().children(flags_line(detail).map(|flags| caption(&view.pal).child(self.text(flags))));
        let mut gap = 8.0;
        for option in &detail.options {
            body = body.child(self.option(detail, option, &view, window, cx).pt(pt(gap)));
            gap = 5.0;
        }
        body.child(self.footer(detail, &view, block, window, cx).pt(pt(9.0))).when(
            detail.is_hide_vote_preview && block.is_none(),
            |el| el.child(caption(&view.pal).child(self.text("Bạn không thể thay đổi lựa chọn sau khi bình chọn"))),
        )
    }
}

/// The button of the menu of the one who made the poll.
#[derive(IntoElement)]
struct Dots {
    id: ElementId,
    open: bool,
}

impl Selectable for Dots {
    fn selected(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for Dots {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        const NAME: &str = "Thao tác với bình chọn";
        let pal = palette(cx);
        let press = Press::new(self.id, NAME).tooltip((!self.open).then(|| NAME.into()));
        let button = press.render(window, cx).size(pt(28.0)).justify_center().text_color(pal.text_secondary);
        button.hover(|style| style.bg(pal.bg_hover).text_color(pal.text_primary)).child(dots_icon(15.0))
    }
}

/// What every option of one card shares.
struct OptionView {
    pal: Palette,
    hidden: bool,
    selection: Vec<i64>,
    max_votes: i64,
    can_vote: bool,
}

fn caption(pal: &Palette) -> Div {
    div().role_text(TextRole::Caption).text_color(pal.text_muted)
}

impl RenderOnce for PollCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let state = self.state.clone();
        let question = state
            .detail
            .as_ref()
            .map(|detail| detail.question.trim())
            .filter(|question| !question.is_empty())
            .map_or_else(|| self.question.clone(), |question| question.to_owned().into());
        let label = || div().pt(pt(6.0)).role_text(TextRole::Label);
        let head = div()
            .flex()
            .items_center()
            .justify_between()
            .child(caption(&pal).child(self.text("BÌNH CHỌN")))
            .children(self.creator_menu());
        let question = div().role_text(TextRole::Title).child(self.text(question));
        let body = match (&state.detail, &state.error) {
            (Some(detail), _) => self.body(detail, window, cx),
            (None, Some(error)) if !state.loading => {
                let text = format!("Có lỗi xảy ra khi lấy thông tin bình chọn ({error})");
                let retry = self.button("retry", "Thử lại", Some(PollCardAction::Fetch), window, cx);
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .child(label().text_color(pal.danger_text).child(self.text(text)))
                    .child(retry.px(pt(9.0)).py(pt(5.0)).border(pt(1.0)).border_color(pal.border).hover(|style| style.bg(pal.bg_hover)))
            }
            (None, _) => label()
                .flex()
                .items_center()
                .gap(pt(8.0))
                .text_color(pal.text_secondary)
                .child(spinner((self.id.clone(), "loading"), SPINNER, pal.text_primary))
                .child(self.text("Đang tải bình chọn…")),
        };
        div()
            .flex()
            .flex_col()
            .w_full()
            .max_w(pt(MAX_WIDTH))
            .p(pt(11.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(12.0))
            .role_text(TextRole::Body)
            .text_color(pal.text_primary)
            .child(head)
            .child(question)
            .child(body)
    }
}
