//! Measures, words and contents of the document preview: its window and the card in a bubble. Sizes
//! are pairs of width and height in points.

use std::sync::Arc;

use crate::chat::attachment_file_extension;
use crate::doc_preview::{
    is_archive_ext, is_code_ext, is_spreadsheet_ext, parse_sheets_from_text, snippet_lines, SheetPreview,
    MAX_SHEET_COLS,
};
use crate::text_norm::truncate_chars;

const MIN_ZOOM: f32 = 0.5;
const MAX_ZOOM: f32 = 2.0;
pub const ZOOM_STEP: f32 = 0.15;
/// Letters shown of the name of the document in the title.
const TITLE_CHARS: usize = 52;
/// Lines of the text shown in the card.
const SNIPPET_LINES: usize = 6;
/// What the text of a listed archive starts with.
const ARCHIVE_MARK: &str = "=== [Archive:";

pub const SEARCH_HINT: &str = "Tìm trong tài liệu…";
pub const SEARCH_NAME: &str = "Tìm trong tài liệu";
pub const TEXT_TAB: &str = "Văn bản";
pub const COPIED: &str = "Đã sao chép nội dung xem trước.";
pub const NO_ROWS: &str = "Không có dòng nào khớp từ khoá.";
pub const EMPTY_SHEET: &str = "Bảng tính không có dữ liệu.";
pub const ARCHIVE_COLUMNS: [&str; 4] = ["Loại", "Gốc", "Nén", "Đường dẫn"];
pub const OPEN_VIEWER: &str = "Xem đầy đủ";
pub const OPEN_PAGE_HINT: &str = "Bấm để mở trình xem tài liệu đầy đủ";
pub const OPEN_PAGES_HINT: &str = "Mở trình xem trang đầy đủ trong app";
pub const OPEN_TEXT_HINT: &str = "Mở toàn bộ nội dung trong app";
pub const LOADING: &str = "Đang dựng bản xem trước…";

/// Size the window opens with in a main window this large.
pub fn window_size((width, height): (f32, f32)) -> (f32, f32) {
    ((width * 0.78).clamp(480.0, 920.0), (height * 0.82).clamp(380.0, 780.0))
}

pub fn window_title(file_name: &str) -> String {
    truncate_chars(file_name, TITLE_CHARS).into_owned()
}

pub fn pages_tab(pages: usize) -> String {
    format!("Xem trực quan ({pages} trang)")
}

/// Words under the page at `at`.
pub fn page_label(at: usize, pages: usize) -> String {
    format!("Trang {} / {pages}", at + 1)
}

/// Words on the first page in the card.
pub fn first_page_label(pages: usize) -> String {
    if pages > 1 {
        page_label(0, pages)
    } else {
        "Trang 1".to_owned()
    }
}

/// Height over width of a picture of `pixels`.
fn aspect([width, height]: [usize; 2]) -> f32 {
    height.max(1) as f32 / width.max(1) as f32
}

/// Size of a page of `pixels` in a body `room` wide.
pub fn page_size(room: f32, zoom: f32, pixels: [usize; 2]) -> (f32, f32) {
    let width = ((room - 24.0).max(240.0) * zoom).max(200.0);
    (width, (width * aspect(pixels)).max(120.0))
}

/// Size of the first page of `pixels` in a card `room` wide.
pub fn first_page_size(room: f32, pixels: [usize; 2]) -> (f32, f32) {
    let (widest, aspect) = (room.clamp(160.0, 320.0), aspect(pixels));
    let height = (widest * aspect).clamp(110.0, 260.0);
    ((height / aspect).min(widest).max(120.0), height)
}

/// The beginning of a document, for its card.
pub fn snippet(text: &str) -> String {
    let lines = snippet_lines(text, SNIPPET_LINES);
    let lines = lines.lines().map(|line| {
        let words = line.trim();
        let is_mark = |mark: &str| words.starts_with(mark) && words.ends_with(mark);
        if is_mark("---") || is_mark("===") {
            format!("• {}", words.trim_matches(['-', '=', ' ']))
        } else {
            line.to_owned()
        }
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// Letters over the column at `at`: "A" to "Z", then "AA".
pub fn column_label(mut at: usize) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push(char::from(b'A' + (at % 26) as u8));
        if at < 26 {
            break;
        }
        at = at / 26 - 1;
    }
    letters.into_iter().rev().collect()
}

/// How the content of a document is laid out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    Sheets(Vec<SheetPreview>),
    /// List of the files in an archive.
    Archive,
    /// Numbered lines. `is_patch`: lines that start with + and - were added and removed.
    Code {
        is_patch: bool,
    },
    Text,
}

/// An opened document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    pub msg_id: String,
    pub file_name: String,
    pub text: String,
    /// PNG files of the first pages.
    pub pages: Arc<[Box<[u8]>]>,
    pub body: Body,
}

impl Document {
    pub fn new(msg_id: String, file_name: String, text: String, pages: Arc<[Box<[u8]>]>) -> Self {
        let ext = attachment_file_extension(&file_name);
        let body = if is_spreadsheet_ext(&ext) {
            Body::Sheets(parse_sheets_from_text(&text, &ext))
        } else if is_archive_ext(&ext) && text.starts_with(ARCHIVE_MARK) {
            Body::Archive
        } else if is_code_ext(&ext) {
            Body::Code { is_patch: matches!(ext.to_ascii_lowercase().as_str(), "diff" | "patch") }
        } else {
            Body::Text
        };
        Self { msg_id, file_name, text, pages, body }
    }

    /// Whether the text can be shown beside the pages.
    pub fn has_text(&self) -> bool {
        !self.text.trim().is_empty()
    }

    pub fn sheets(&self) -> &[SheetPreview] {
        match &self.body {
            Body::Sheets(sheets) => sheets,
            _ => &[],
        }
    }

    /// How long the document is. `sheet` is the place of the sheet shown.
    pub fn measures(&self, sheet: usize) -> String {
        let letters = self.text.chars().count();
        match &self.body {
            Body::Sheets(sheets) => {
                let rows = sheets.get(sheet).map_or(0, |sheet| sheet.rows.len());
                format!("{} sheet · {rows} dòng · {letters} ký tự", sheets.len())
            }
            _ => format!("{} dòng · {letters} ký tự", self.text.lines().count()),
        }
    }
}

/// How a document is looked at.
#[derive(Debug, Clone, PartialEq)]
pub struct DocumentView {
    pub query: String,
    pub sheet: usize,
    /// The text is shown, not the pages.
    pub shows_text: bool,
    pub zoom: f32,
}

impl DocumentView {
    pub fn new(has_pages: bool) -> Self {
        Self { query: String::new(), sheet: 0, shows_text: !has_pages, zoom: 1.0 }
    }

    /// Make the pages larger, or smaller when `by` is negative.
    pub fn zoom_by(&mut self, by: f32) {
        self.zoom = (self.zoom + by).clamp(MIN_ZOOM, MAX_ZOOM);
    }

    pub fn zoom_label(&self) -> String {
        format!("{}%", (self.zoom * 100.0).round())
    }

    pub fn search(&self) -> Search {
        Search(self.query.trim().to_lowercase())
    }
}

/// Text looked for in a document, whatever the case of its letters.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Search(String);

impl Search {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn finds(&self, line: &str) -> bool {
        self.is_empty() || line.to_lowercase().contains(&self.0)
    }

    /// The lines that match, each with its number.
    pub fn lines<'a>(&'a self, text: &'a str) -> impl Iterator<Item = (usize, &'a str)> + 'a {
        text.lines().enumerate().filter(|(_, line)| self.finds(line)).map(|(at, line)| (at + 1, line))
    }

    /// The rows of a sheet that match, each with its number, and how many columns the sheet has.
    pub fn rows<'a>(&self, sheet: &'a SheetPreview) -> (Vec<(usize, &'a [String])>, usize) {
        let columns = sheet.rows.iter().map(Vec::len).max().unwrap_or(0).min(MAX_SHEET_COLS);
        let rows = sheet.rows.iter().enumerate();
        let rows = rows.filter(|(_, row)| self.is_empty() || row.iter().any(|cell| self.finds(cell)));
        (rows.map(|(at, row)| (at + 1, row.as_slice())).collect(), columns)
    }
}

/// What is said above the lines that match.
pub fn found_label(lines: usize) -> String {
    format!("Tìm thấy {lines} dòng khớp:")
}

/// A line of the list of an archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveRow<'a> {
    Entry { is_folder: bool, size: &'a str, packed: &'a str, path: &'a str },
    Note(&'a str),
}

impl<'a> ArchiveRow<'a> {
    fn of(line: &'a str) -> Self {
        let mut parts = line.splitn(4, '\t');
        match (parts.next(), parts.next(), parts.next(), parts.next()) {
            (Some(kind), Some(size), Some(packed), Some(path)) => {
                Self::Entry { is_folder: kind == "DIR", size, packed, path }
            }
            _ => Self::Note(line),
        }
    }
}

/// Heading of the list of an archive, and the rows below it that match.
pub fn archive<'a>(text: &'a str, search: &Search) -> (&'a str, Vec<ArchiveRow<'a>>) {
    let mut lines = text.lines();
    let heading = lines.next().unwrap_or_default().trim_matches(['=', ' ', '[', ']']);
    (heading, lines.filter(|line| search.finds(line)).map(ArchiveRow::of).collect())
}

/// What a line of code is, for its color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Comment,
    Added,
    Removed,
    /// A named value of JSON.
    Named,
    Plain,
}

impl LineKind {
    pub fn of(line: &str, is_patch: bool) -> Self {
        let words = line.trim_start();
        if ["//", "#", "--", "/*"].iter().any(|mark| words.starts_with(mark)) {
            Self::Comment
        } else if is_patch && line.starts_with('+') {
            Self::Added
        } else if is_patch && line.starts_with('-') {
            Self::Removed
        } else if words.starts_with('"') && words.contains("\":") {
            Self::Named
        } else {
            Self::Plain
        }
    }
}
