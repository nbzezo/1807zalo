//! Shows the preview of a document: its pages, or its text as a table, a list or lines.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, img, list, px, uniform_list, AnyElement, App, AppContext, ClickEvent, ClipboardItem, Context, Div,
    ElementId, Entity, EventEmitter, FocusHandle, HitboxBehavior, Hsla, InteractiveElement, IntoElement, ListAlignment,
    ListHorizontalSizingBehavior, ListState, ObjectFit, ParentElement, Pixels, Render, RenderImage, ScrollHandle,
    ScrollStrategy, SharedString, StatefulInteractiveElement, Styled, StyledImage, Subscription, TextRun,
    UniformListScrollHandle, Window,
};
use gpui_component::input::InputState;
use gpui_component::ActiveTheme;

use super::selected_text::{SelectsText, Texts};
use super::settings_rows::pill;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::floating_window::{chosen_size, FloatingWindow, LEAST, ROOMY_PAD};
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::paint::{spinner, SPINNER};
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::fonts;
use crate::gpui_ui::pictures::{self, pixels};
use crate::gpui_ui::scrolling::{self, BAR_ROOM};
use crate::gpui_ui::text::{icon, measure_runs, text_width, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px, view_size, white, Palette};
use crate::ui_core::document_viewer::{
    self as words, archive, column_label, found_label, page_label, page_size, pages_tab, window_size, window_title,
    ArchiveRow, Body, Document, DocumentView, LineKind, Search, ZOOM_STEP,
};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::{self, TextRole};

/// Between two controls, and between two lines.
const GAP: (f32, f32) = (8.0, 6.0);
/// Between the columns of a sheet, of an archive, and between the number of a line and its text.
const SHEET_GAP: f32 = 12.0;
const ARCHIVE_GAP: f32 = 14.0;
const CODE_GAP: f32 = 10.0;
/// Between two rows of a table.
const ROW_GAP: f32 = 4.0;
const NARROWEST_COLUMN: f32 = 40.0;
const LOWEST_ROW: f32 = 18.0;
const SEARCH_WIDTH: f32 = 185.0;
const CLEAR_HINT: &str = "Xoá tìm kiếm";
/// Each smaller copy of a page is this much larger than the one before, so that zooming needs few.
const COPY_STEP: f32 = std::f32::consts::SQRT_2;

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

pub struct ViewerClosed;

enum Pages {
    /// They are being read.
    Reading,
    /// Those that could be read.
    Ready(Vec<Arc<RenderImage>>),
}

/// The text as it is laid out for a search.
enum Content {
    Nothing(&'static str),
    /// Headings and rows, each row with its number, and how wide the columns are.
    Sheet {
        heads: Vec<String>,
        rows: Vec<(usize, Vec<SharedString>)>,
        widths: Vec<f32>,
    },
    Archive {
        heading: SharedString,
        rows: Vec<Listed>,
        widths: [f32; 4],
        widest: f32,
    },
    Code {
        rows: Vec<(usize, SharedString, LineKind)>,
        widest: f32,
    },
    Whole(SharedString),
    Found(Vec<(usize, SharedString)>),
}

/// A line of the list of an archive.
enum Listed {
    Entry { is_folder: bool, cells: [SharedString; 3] },
    Note(SharedString),
}

/// What [`Content`] was laid out for: the search, the sheet and the size of a point.
type Shape = (Search, usize, Pixels);

pub struct DocumentViewer {
    document: Arc<Document>,
    view: DocumentView,
    pages: Pages,
    content: Rc<Content>,
    shape: Option<Shape>,
    search: Entity<InputState>,
    texts: Texts,
    scroll: ScrollHandle,
    rows: UniformListScrollHandle,
    found: ListState,
    workspace: Entity<Workspace>,
    focus: FocusHandle,
    _typed: Subscription,
}

impl EventEmitter<ViewerClosed> for DocumentViewer {}

impl SelectsText for DocumentViewer {
    fn texts(&mut self) -> &mut Texts {
        &mut self.texts
    }
}

/// `text` in one line, with the room a tab takes.
fn one_line(text: &str) -> SharedString {
    text.replace(['\n', '\r'], " ").replace('\t', "    ").into()
}

fn row_height(role: TextRole) -> f32 {
    (type_scale::size(role) * fonts::line_ratio()).max(LOWEST_ROW)
}

/// Width of the widest of `lines` in the font for code.
fn code_width<'a>(lines: impl Iterator<Item = &'a str>, role: TextRole, window: &Window, cx: &App) -> f32 {
    let text = lines.collect::<Vec<_>>().join("\n");
    let mut run: TextRun = window.text_style().to_run(text.len());
    run.font.family = cx.theme().mono_font_family.clone();
    measure_runs(&text, &[run], type_scale::size(role), f32::MAX, window).longest.ceil() + 1.0
}

fn label_width(text: &str, role: TextRole, window: &Window) -> f32 {
    text_width(text.to_owned(), type_scale::size(role), window).ceil() + 1.0
}

/// Width of a table with these columns.
fn table_width(widths: &[f32], gap: f32) -> f32 {
    widths.iter().sum::<f32>() + gap * widths.len().saturating_sub(1) as f32
}

fn page_key(msg_id: &str, at: usize) -> String {
    format!("docpage_{msg_id}_{at}")
}

impl Content {
    fn of(document: &Document, search: &Search, sheet: usize, window: &Window, cx: &App) -> Self {
        let text = document.text.as_str();
        match &document.body {
            Body::Sheets(sheets) => {
                let Some(sheet) = sheets.get(sheet) else { return Self::Nothing(words::EMPTY_SHEET) };
                let (rows, columns) = search.rows(sheet);
                if rows.is_empty() {
                    return Self::Nothing(words::NO_ROWS);
                }
                let heads: Vec<_> = (0..columns).map(column_label).collect();
                let mut widths = vec![NARROWEST_COLUMN; columns + 1];
                for (head, width) in heads.iter().zip(widths.iter_mut().skip(1)) {
                    *width = width.max(label_width(head, TextRole::Label, window));
                }
                let rows = rows.into_iter().map(|(number, row)| {
                    let cells: Vec<_> = row.iter().take(columns).map(|cell| one_line(cell)).collect();
                    for (cell, width) in cells.iter().zip(widths.iter_mut().skip(1)) {
                        *width = width.max(label_width(cell, TextRole::Label, window));
                    }
                    (number, cells)
                });
                let rows = rows.collect();
                Self::Sheet { heads, rows, widths }
            }
            Body::Archive => {
                let (heading, rows) = archive(text, search);
                let mut widths = words::ARCHIVE_COLUMNS
                    .map(|head| label_width(head, TextRole::Caption, window).max(NARROWEST_COLUMN));
                let roles = [TextRole::Label, TextRole::Caption, TextRole::Mono];
                let mut widest = 0.0_f32;
                let rows = rows.into_iter().map(|row| match row {
                    ArchiveRow::Entry { is_folder, size, packed, path } => {
                        let cells = [size, packed, path].map(one_line);
                        for ((cell, role), width) in cells.iter().zip(roles).zip(widths.iter_mut().skip(1)) {
                            *width = width.max(code_width(std::iter::once(cell.as_ref()), role, window, cx));
                        }
                        Listed::Entry { is_folder, cells }
                    }
                    ArchiveRow::Note(line) => {
                        let line = one_line(line);
                        widest = widest.max(label_width(&line, TextRole::Caption, window));
                        Listed::Note(line)
                    }
                });
                let rows = rows.collect();
                let widest = widest.max(table_width(&widths, ARCHIVE_GAP));
                Self::Archive { heading: one_line(heading), rows, widths, widest }
            }
            Body::Code { is_patch } => {
                let rows = search.lines(text).map(|(at, line)| (at, one_line(line), LineKind::of(line, *is_patch)));
                let rows: Vec<_> = rows.collect();
                let line = code_width(rows.iter().map(|(_, line, _)| line.as_ref()), TextRole::Mono, window, cx);
                Self::Code { widest: Self::number_width(&rows, window, cx) + CODE_GAP + line, rows }
            }
            Body::Text if search.is_empty() => {
                Self::Whole(text.replace("\r\n", "\n").replace('\r', "\n").replace('\t', "    ").into())
            }
            Body::Text => Self::Found(search.lines(text).map(|(at, line)| (at, one_line(line))).collect()),
        }
    }

    /// Width of the numbers of lines of code.
    fn number_width(rows: &[(usize, SharedString, LineKind)], window: &Window, cx: &App) -> f32 {
        let last = rows.last().map_or(0, |(number, ..)| *number);
        code_width(std::iter::once(format!("{last:>4}").as_str()), TextRole::Caption, window, cx)
    }
}

impl DocumentViewer {
    /// Takes the focus. `view` is how the document was looked at last.
    pub fn new(
        document: Arc<Document>,
        view: DocumentView,
        workspace: Entity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query = view.query.clone();
        let search = cx.new(|cx| {
            let mut field = InputState::new(window, cx).placeholder(words::SEARCH_HINT);
            field.set_value(query, window, cx);
            field
        });
        let typed = cx.observe(&search, |view, field, cx| {
            let typed = field.read(cx).value();
            if typed.as_ref() != view.view.query {
                view.view.query = typed.to_string();
                cx.notify();
            }
        });
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let pages = if document.pages.is_empty() { Pages::Ready(Vec::new()) } else { Pages::Reading };
        if matches!(pages, Pages::Reading) {
            Self::read_pages(document.pages.clone(), cx);
        }
        Self {
            document,
            view,
            pages,
            content: Rc::new(Content::Nothing("")),
            shape: None,
            search,
            texts: Texts::default(),
            scroll: ScrollHandle::new(),
            rows: UniformListScrollHandle::new(),
            found: ListState::new(0, ListAlignment::Top, px(400.0)),
            workspace,
            focus,
            _typed: typed,
        }
    }

    fn read_pages(files: Arc<[Box<[u8]>]>, cx: &Context<Self>) {
        let read = cx.background_spawn(async move {
            let pages = files.iter().filter_map(|png| image::load_from_memory(png).ok());
            pages.map(|page| pictures::drawable(page.to_rgba8())).collect::<Vec<_>>()
        });
        cx.spawn(async move |view, cx| {
            let pages = read.await;
            let _ = view.update(cx, |view, cx| {
                view.view.shows_text |= pages.is_empty();
                view.pages = Pages::Ready(pages);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn view(&self) -> &DocumentView {
        &self.view
    }

    /// How many pages can be shown; `None` while they are being read.
    pub fn pages(&self) -> Option<usize> {
        match &self.pages {
            Pages::Reading => None,
            Pages::Ready(pages) => Some(pages.len()),
        }
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// Copy what is selected in the text. Returns `false` when nothing is.
    pub fn copy_selected_text(&self, window: &Window, cx: &mut App) -> bool {
        self.texts.copy(window, cx)
    }

    /// Give back the memory of the pages and remember how the document was looked at.
    pub fn finish(&mut self, cx: &mut Context<Self>) {
        if let Pages::Ready(pages) = &mut self.pages {
            for (at, page) in std::mem::take(pages).into_iter().enumerate() {
                pictures::drop_picture(&page_key(&self.document.msg_id, at), cx);
                cx.drop_image(page, None);
            }
        }
        let (msg_id, view) = (&self.document.msg_id, self.view.clone());
        self.workspace.update(cx, |workspace, _| workspace.previews.keep_view(msg_id, view));
    }

    fn change(&mut self, change: impl FnOnce(&mut DocumentView), cx: &mut Context<Self>) {
        change(&mut self.view);
        cx.notify();
    }

    fn act(cx: &Context<Self>, act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) -> Click {
        Box::new(cx.listener(move |view, _, window, cx| act(view, window, cx)))
    }

    /// Whether the pages are on screen, not the text.
    fn shows_pages(&self) -> bool {
        let is_there = !matches!(&self.pages, Pages::Ready(pages) if pages.is_empty());
        is_there && !self.view.shows_text
    }

    /// Lay the text out again when something it depends on changed.
    fn lay_out(&mut self, window: &Window, cx: &App) {
        self.view.sheet = self.view.sheet.min(self.document.sheets().len().saturating_sub(1));
        let shape = (self.view.search(), self.view.sheet, pt_px(1.0, window));
        if self.shape.as_ref() == Some(&shape) {
            return;
        }
        let is_other = self.shape.as_ref().is_some_and(|old| (&old.0, old.1) != (&shape.0, shape.1));
        self.content = Rc::new(Content::of(&self.document, &shape.0, shape.1, window, cx));
        if let Content::Found(lines) = &*self.content {
            self.found.reset(lines.len() + 1);
        }
        if is_other {
            self.rows.scroll_to_item(0, ScrollStrategy::Top);
            self.scroll.set_offset(Default::default());
        }
        self.shape = Some(shape);
    }

    fn header(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let pages = self.pages().unwrap_or(self.document.pages.len());
        let row = div().flex().flex_none().items_center().gap(pt(GAP.0)).min_h(pt(30.0));
        let row = if pages > 0 {
            let show =
                |shows_text: bool| Self::act(cx, move |view, _, cx| view.change(|v| v.shows_text = shows_text, cx));
            let (to_pages, to_text) = (show(false), show(true));
            let pages = pill(pages_tab(pages), !self.view.shows_text, None, to_pages, window, cx).into_any_element();
            let text = self
                .document
                .has_text()
                .then(|| pill(words::TEXT_TAB, self.view.shows_text, None, to_text, window, cx).into_any_element());
            let row = row.child(pages).children(text);
            if self.view.shows_text {
                row
            } else {
                row.children(self.zoom_buttons(cx))
            }
        } else {
            let about = self.document.measures(self.view.sheet);
            row.child(div().role_text(TextRole::Caption).text_color(pal.text_muted).child(about))
        };
        let clear = (!self.view.query.is_empty()).then(|| {
            let clear = Self::act(cx, |view, window, cx| {
                view.search.update(cx, |field, cx| field.set_value("", window, cx));
            });
            let button = Press::new("document-search-clear", CLEAR_HINT).tooltip(Some(CLEAR_HINT.into()));
            let button = button.on_click(Some(Rc::new(clear))).render(window, cx);
            button.justify_center().size(pt(20.0)).text_color(pal.text_muted).child(icon(lucide::X, 11.5))
        });
        let copy = Self::act(cx, |view, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(view.document.text.clone()));
            view.workspace.update(cx, |_, cx| cx.emit(WorkspaceEvent::Told(words::COPIED.to_owned())));
        });
        let copy =
            FormButton::plain("document-copy", "Sao chép").role(TextRole::Label).ink(pal.primary_text).on_click(copy);
        let search = TextField::new(&self.search, words::SEARCH_NAME).search_at_end();
        row.child(div().flex_1())
            .child(div().flex_none().w(pt(SEARCH_WIDTH)).child(search))
            .children(clear)
            .child(copy.width(88.0).height(28.0))
    }

    fn zoom_buttons(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let button = |id: &'static str, text: &'static str, change: fn(&mut DocumentView)| {
            let act = Self::act(cx, move |view, _, cx| view.change(change, cx));
            FormButton::filled(id, text).role(TextRole::Label).height(30.0).on_click(act)
        };
        let label = div().role_text(TextRole::Label).text_color(palette(cx).text_secondary);
        vec![
            button("document-smaller", "−", |view| view.zoom_by(-ZOOM_STEP)).into_any_element(),
            label.child(self.view.zoom_label()).into_any_element(),
            button("document-larger", "+", |view| view.zoom_by(ZOOM_STEP)).into_any_element(),
            button("document-fit", "Vừa", |view| view.zoom = 1.0).into_any_element(),
        ]
    }

    /// Names of the sheets, when there are several.
    fn sheet_tabs(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let pal = palette(cx);
        let sheets = self.document.sheets();
        if sheets.len() < 2 {
            return None;
        }
        let mut row = div().flex().flex_none().flex_wrap().gap_x(pt(GAP.0)).gap_y(pt(GAP.1));
        for (at, sheet) in sheets.iter().enumerate() {
            let shown = at == self.view.sheet;
            let show = Self::act(cx, move |view, _, cx| view.change(|view| view.sheet = at, cx));
            let tab = Press::new(("document-sheet", at), sheet.name.clone())
                .toggle(gpui::accesskit::Role::RadioButton, shown)
                .on_click(Some(Rc::new(show)))
                .render(window, cx)
                .h(pt(24.0))
                .px(pt(8.0))
                .whitespace_nowrap()
                .role_text(TextRole::Label)
                .text_color(if shown { pal.primary_text } else { pal.text_secondary })
                .map(|el| if shown { el.bg(pal.bg_selected) } else { el.hover(|style| style.bg(pal.bg_hover)) })
                .child(sheet.name.clone());
            row = row.child(tab);
        }
        Some(row)
    }

    fn body(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let note =
            |role: TextRole, color: Hsla, text: SharedString| div().role_text(role).text_color(color).child(text);
        let room = div().relative().flex_1().min_h_0().w_full();
        if self.shows_pages() {
            return match &self.pages {
                Pages::Reading => {
                    let row = div().flex().items_center().gap(pt(GAP.0));
                    let row = row.child(spinner("document-reading", SPINNER, pal.text_primary));
                    room.child(row.child(note(TextRole::Label, pal.text_muted, words::LOADING.into())))
                }
                Pages::Ready(pages) => {
                    room.child(self.page_column(pages, width, window, cx)).children(self.bars(window, cx))
                }
            };
        }
        match &*self.content {
            Content::Nothing(why) => room.child(note(TextRole::Label, pal.text_muted, (*why).into())),
            Content::Sheet { rows, .. } => self.table(room, rows.len() + 1, Self::sheet_rows, window, cx),
            Content::Archive { heading, rows, .. } => {
                let heading = note(TextRole::Label, pal.primary_text, heading.clone()).flex_none().truncate();
                let list = div().relative().flex_1().min_h_0();
                let list = self.table(list, rows.len() + 1, Self::archive_rows, window, cx);
                room.flex().flex_col().gap(pt(2.0 * GAP.1)).child(heading).child(list)
            }
            Content::Code { rows, .. } if rows.is_empty() => room,
            Content::Code { rows, .. } => self.table(room, rows.len(), Self::code_rows, window, cx),
            Content::Whole(text) => {
                let text = self.texts.named("document".to_owned(), cx).written(text.clone());
                let text = text.w_full().role_text(TextRole::Body).text_color(pal.text_primary);
                let column = div().id("document-text").size_full().pr(pt(BAR_ROOM)).overflow_y_scroll();
                room.child(column.track_scroll(&self.scroll).child(text)).child(scrolling::bar(
                    &self.scroll,
                    window,
                    cx,
                ))
            }
            Content::Found(_) => {
                let draw = cx.processor(|view: &mut Self, place: usize, _, cx| view.found_line(place, cx));
                let lines = list(self.found.clone(), draw).size_full();
                room.child(div().size_full().pr(pt(BAR_ROOM)).child(lines)).child(scrolling::bar(
                    &self.found,
                    window,
                    cx,
                ))
            }
        }
    }

    fn bars(&self, window: &Window, cx: &App) -> [Div; 2] {
        [scrolling::bar(&self.scroll, window, cx), scrolling::bar_below(&self.scroll, window, cx)]
    }

    fn page_column(
        &self,
        pages: &[Arc<RenderImage>],
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pal = palette(cx);
        let room = width - BAR_ROOM;
        let mut widest = room;
        let mut column = div().flex().flex_col().items_center().pb(pt(BAR_ROOM));
        for (at, page) in pages.iter().enumerate() {
            let size = page_size(room, self.view.zoom, pixels(page));
            widest = widest.max(size.0 + 2.0);
            let side = COPY_STEP.powf(size.0.max(size.1).max(1.0).log(COPY_STEP).ceil());
            let picture = pictures::fit(page_key(&self.document.msg_id, at), page.clone(), side, window, cx);
            let picture = img(picture).w(pt(size.0)).h(pt(size.1)).rounded(pt(8.0)).object_fit(ObjectFit::Fill);
            let frame = div().flex_none().bg(white()).rounded(pt(8.0)).border(pt(1.0)).border_color(pal.border);
            let label = div().flex_none().pt(pt(4.0 + GAP.1)).pb(pt(12.0 + GAP.1)).role_text(TextRole::Caption);
            let label = label.text_color(pal.text_muted).child(page_label(at, pages.len()));
            column = column.child(frame.child(picture)).child(label);
        }
        let area = div().id("document-pages").size_full().overflow_scroll().track_scroll(&self.scroll);
        area.child(column.w(pt(widest)))
    }

    /// `count` rows of one height in `room`, scrolled both ways. The first one is as wide as any.
    fn table(
        &self,
        room: Div,
        count: usize,
        draw: fn(&mut Self, Range<usize>, &mut Window, &mut Context<Self>) -> Vec<AnyElement>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let rows = uniform_list("document-rows", count, cx.processor(draw))
            .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
            .track_scroll(&self.rows)
            .size_full();
        room.child(div().size_full().pr(pt(BAR_ROOM)).pb(pt(BAR_ROOM)).child(rows))
            .child(scrolling::bar(&self.rows, window, cx))
            .child(scrolling::bar_below(&self.rows, window, cx))
    }

    fn sheet_rows(&mut self, range: Range<usize>, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (pal, content) = (palette(cx), self.content.clone());
        let Content::Sheet { heads, rows, widths } = &*content else { return Vec::new() };
        let draw = |place: usize| {
            let row = table_row(place, table_width(widths, SHEET_GAP), SHEET_GAP, TextRole::Label, &pal);
            let number = div().role_text(TextRole::Caption).text_color(pal.text_muted);
            let mut across = widths.iter().map(|width| div().flex_none().w(pt(*width)));
            let first = across.next().unwrap_or_else(div);
            if place == 0 {
                let heads = across.zip(heads).map(|(cell, head)| cell.text_color(pal.primary_text).child(head.clone()));
                return row.child(first.text_color(pal.text_muted).child("#")).children(heads);
            }
            let Some((at, cells)) = rows.get(place - 1) else { return row };
            let texts = self.texts.named(format!("row-{}-{at}", self.view.sheet), cx);
            let cells = across.zip(cells).map(|(cell, text)| cell.child(texts.written(text.clone())));
            let cells: Vec<_> = cells.collect();
            row.child(first.child(number.child(at.to_string()))).text_color(pal.text_primary).children(cells)
        };
        range.map(|place| draw(place).into_any_element()).collect()
    }

    fn archive_rows(&mut self, range: Range<usize>, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (pal, content) = (palette(cx), self.content.clone());
        let Content::Archive { rows, widths, widest, .. } = &*content else { return Vec::new() };
        let mono = cx.theme().mono_font_family.clone();
        let draw = |place: usize| {
            let row = table_row(place, *widest, ARCHIVE_GAP, TextRole::Mono, &pal);
            let cells = widths.iter().map(|width| div().flex_none().w(pt(*width)));
            if place == 0 {
                let heads = cells.zip(words::ARCHIVE_COLUMNS).map(|(cell, head)| cell.child(head));
                let row = row.role_text(TextRole::Caption).strong().text_color(pal.text_muted);
                return row.children(heads);
            }
            let texts = self.texts.named(format!("entry-{place}"), cx);
            let (is_folder, parts) = match rows.get(place - 1) {
                Some(Listed::Entry { is_folder, cells }) => (*is_folder, cells),
                Some(Listed::Note(line)) => {
                    let line = texts.written(line.clone()).role_text(TextRole::Caption);
                    return row.child(line.text_color(pal.text_muted));
                }
                None => return row,
            };
            let looks = [
                (TextRole::Label, pal.text_secondary),
                (TextRole::Caption, pal.text_muted),
                (TextRole::Mono, pal.text_primary),
            ];
            let (glyph, color) =
                if is_folder { (lucide::FOLDER, pal.warning) } else { (lucide::FILE_TEXT, pal.text_muted) };
            let glyph = div().flex().text_color(color).child(icon(glyph, 12.0)).into_any_element();
            let parts = parts.iter().zip(looks).map(|(text, (role, color))| {
                texts.written(text.clone()).role_text(role).text_color(color).into_any_element()
            });
            let parts = std::iter::once(glyph).chain(parts);
            row.font_family(mono.clone()).children(cells.zip(parts).map(|(cell, part)| cell.child(part)))
        };
        range.map(|place| draw(place).into_any_element()).collect()
    }

    fn code_rows(&mut self, range: Range<usize>, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (pal, content) = (palette(cx), self.content.clone());
        let Content::Code { rows, widest } = &*content else { return Vec::new() };
        let mono = cx.theme().mono_font_family.clone();
        let rows = rows.get(range).unwrap_or_default().iter().map(|(number, line, kind)| {
            let color: Hsla = match kind {
                LineKind::Comment => pal.text_muted,
                LineKind::Added => pal.accent_online,
                LineKind::Removed => pal.danger_text,
                LineKind::Named => pal.primary_hover,
                LineKind::Plain => pal.text_primary,
            };
            let texts = self.texts.named(format!("line-{number}"), cx);
            let mark = div().flex_none().role_text(TextRole::Caption).text_color(pal.text_muted);
            div()
                .flex()
                .items_center()
                .w(pt(*widest))
                .h(pt(row_height(TextRole::Mono) + GAP.1))
                .gap(pt(CODE_GAP))
                .whitespace_nowrap()
                .font_family(mono.clone())
                .child(mark.child(format!("{number:>4}")))
                .child(texts.written(line.clone()).flex_none().role_text(TextRole::Mono).text_color(color))
                .into_any_element()
        });
        rows.collect()
    }

    /// A line that matches the search, or how many there are.
    fn found_line(&mut self, place: usize, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let Content::Found(lines) = &*self.content else { return div().into_any_element() };
        let Some(before) = place.checked_sub(1) else {
            let label = div().pb(pt(4.0 + GAP.1)).role_text(TextRole::Label).text_color(pal.primary_text);
            return label.child(found_label(lines.len())).into_any_element();
        };
        let Some((number, line)) = lines.get(before) else { return div().into_any_element() };
        let mark = div().flex_none().role_text(TextRole::Caption).text_color(pal.text_muted);
        let mark = mark.font_family(cx.theme().mono_font_family.clone()).child(format!("L{number}"));
        let text = self.texts.named(format!("line-{number}"), cx).written(line.clone());
        let text = text.flex_1().min_w_0().role_text(TextRole::Body).text_color(pal.text_primary);
        div().flex().items_start().w_full().gap(pt(GAP.0)).pb(pt(GAP.1)).child(mark).child(text).into_any_element()
    }
}

/// An empty row of a table whose every second row is tinted.
fn table_row(place: usize, width: f32, gap: f32, role: TextRole, pal: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .w(pt(width))
        .h(pt(row_height(role) + ROW_GAP))
        .gap(pt(gap))
        .whitespace_nowrap()
        .role_text(role)
        .when(place % 2 == 1, |el| el.bg(pal.bg_hover))
}

impl Render for DocumentViewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.lay_out(window, cx);
        self.texts.clear_drawn();
        let view = cx.weak_entity();
        window.defer(cx, move |window, cx| {
            let _ = view.update(cx, |view, cx| view.settle_texts(window, cx));
        });
        let view = cx.weak_entity();
        let watch = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, texts, window, cx| {
                let _ = view.update(cx, |view, cx| view.watch_texts(&texts, window, cx));
            },
        );
        let title = window_title(&self.document.file_name);
        let id = ElementId::from(SharedString::from(format!("document-viewer {title}")));
        let (width, height) = window_size(view_size(window));
        let shown = chosen_size(&id, window, cx).map_or(width, |(width, _)| width);
        let header = self.header(window, cx);
        let tabs = self.sheet_tabs(window, cx);
        let body = self.body(shown - 2.0 * ROOMY_PAD, window, cx).child(watch.absolute().top_0().left_0().size_full());
        let close = cx.listener(|_, _, _, cx| cx.emit(ViewerClosed));
        let close = FormButton::plain("document-close", "Đóng").role(TextRole::Label).on_click(close);
        let close = close.ink(palette(cx).text_secondary).width(92.0).height(30.0);
        let content = div()
            .flex()
            .flex_col()
            .size_full()
            .gap(pt(2.0 * GAP.1))
            .child(header)
            .children(tabs)
            .child(body)
            .child(div().flex().flex_none().justify_end().child(close));
        let close = cx.listener(|_, _, _, cx| cx.emit(ViewerClosed));
        let card = FloatingWindow::new(id, title, content, close).led_by(lucide::FILE_TEXT);
        card.holding(width, height).resizable(LEAST).track_focus(&self.focus)
    }
}
