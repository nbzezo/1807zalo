//! Previews of the documents in messages: which are on their way, which failed, and what came.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use image::RgbaImage;

use crate::app_core::worker::WorkerCmd;
use crate::mem_compact::{cap_hash_map, BoundedCache, CompressedTextCache};
use crate::ui_core::document_viewer::{snippet, Document, DocumentView};

const TEXTS: (usize, usize) = (32, 1024 * 1024);
const PAGES: (usize, usize) = (4, 4 * 1024 * 1024);
const PICTURES: (usize, usize) = (6, 3 * 1024 * 1024);
/// Failures and views remembered.
const REMEMBERED: usize = 96;
const NO_WORKER: &str = "Kết nối nền không khả dụng";
const NOTHING_IN_IT: &str = "Tài liệu không có nội dung để xem trước.";

/// What the card of a document shows below its buttons.
#[derive(Debug, PartialEq, Eq)]
pub enum CardPreview<'a, P> {
    /// It was not asked for, or it is not kept any more.
    None,
    Loading,
    Failed(&'a str),
    /// The first of so many pages.
    Page(&'a P, usize),
    /// The beginning of the text.
    Text(&'a str),
}

impl<P> Clone for CardPreview<'_, P> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<P> Copy for CardPreview<'_, P> {}

impl<P> CardPreview<'_, P> {
    /// Whether the card offers to load the preview.
    pub fn can_load(&self) -> bool {
        matches!(self, Self::None | Self::Failed(_))
    }
}

struct FirstPage<P> {
    msg_id: String,
    picture: P,
    pages: usize,
    bytes: usize,
}

/// `P` is a picture a frontend can draw. The previews belong to the account shown: the answers of
/// the worker name only the message, so one that was not asked for since [`Self::clear`] is dropped.
pub struct DocumentPreviews<P> {
    loading: HashSet<String>,
    failed: HashMap<String, String>,
    texts: CompressedTextCache,
    /// Beginnings of the texts kept.
    snippets: HashMap<String, String>,
    pages: BoundedCache<String, Arc<[Box<[u8]>]>>,
    /// Oldest first.
    first_pages: VecDeque<FirstPage<P>>,
    /// How the documents were looked at last.
    views: HashMap<String, DocumentView>,
}

impl<P> Default for DocumentPreviews<P> {
    fn default() -> Self {
        Self {
            loading: HashSet::new(),
            failed: HashMap::new(),
            texts: CompressedTextCache::new(TEXTS.0, TEXTS.1),
            snippets: HashMap::new(),
            pages: BoundedCache::new(PAGES.0, PAGES.1),
            first_pages: VecDeque::new(),
            views: HashMap::new(),
        }
    }
}

impl<P> DocumentPreviews<P> {
    /// Load the preview of the file at `url`. Returns what to tell the user.
    pub fn ask(
        &mut self,
        msg_id: String,
        url: String,
        file_name: String,
        send: impl FnOnce(WorkerCmd) -> bool,
    ) -> Option<String> {
        if url.is_empty() || !self.loading.insert(msg_id.clone()) {
            return None;
        }
        self.failed.remove(&msg_id);
        let told = format!("⏳ Đang trích nội dung \"{file_name}\"…");
        if send(WorkerCmd::FetchDocPreview { msg_id: msg_id.clone(), url, file_name }) {
            return Some(told);
        }
        self.refused(msg_id, NO_WORKER.to_owned());
        None
    }

    /// The preview of a message came. `draw` makes a picture that can be drawn. Returns the pictures
    /// that are not kept any more.
    pub fn came(
        &mut self,
        msg_id: String,
        text: &str,
        pages: Vec<Box<[u8]>>,
        first_page: Option<RgbaImage>,
        draw: impl FnOnce(RgbaImage) -> P,
    ) -> Vec<P> {
        if !self.loading.contains(&msg_id) {
            return Vec::new();
        }
        if text.trim().is_empty() && pages.is_empty() {
            self.refused(msg_id, NOTHING_IN_IT.to_owned());
            return Vec::new();
        }
        self.loading.remove(&msg_id);
        self.failed.remove(&msg_id);
        let count = pages.len();
        if count > 0 {
            let bytes = pages.iter().map(|page| page.len()).sum();
            self.pages.insert(msg_id.clone(), pages.into(), bytes);
        }
        let dropped = first_page.map(|image| {
            let bytes = image.as_raw().len();
            let first = FirstPage { msg_id: msg_id.clone(), picture: draw(image), pages: count.max(1), bytes };
            self.keep(first)
        });
        self.texts.insert(msg_id.clone(), text);
        self.snippets.insert(msg_id, snippet(text));
        self.snippets.retain(|id, _| self.texts.contains_key(id));
        dropped.unwrap_or_default()
    }

    /// Returns the pictures that had to go for `first`.
    fn keep(&mut self, first: FirstPage<P>) -> Vec<P> {
        let kept = &mut self.first_pages;
        let mut dropped = Vec::new();
        if let Some(at) = kept.iter().position(|other| other.msg_id == first.msg_id) {
            dropped.extend(kept.remove(at));
        }
        kept.push_back(first);
        while kept.len() > PICTURES.0
            || (kept.len() > 1 && kept.iter().map(|first| first.bytes).sum::<usize>() > PICTURES.1)
        {
            dropped.extend(kept.pop_front());
        }
        dropped.into_iter().map(|first| first.picture).collect()
    }

    /// There is no preview of a message.
    pub fn refused(&mut self, msg_id: String, why: String) {
        if self.loading.remove(&msg_id) {
            self.failed.insert(msg_id.clone(), why);
            cap_hash_map(&mut self.failed, REMEMBERED, Some(&msg_id));
        }
    }

    pub fn card(&self, msg_id: &str) -> CardPreview<'_, P> {
        let snippet = self.snippets.get(msg_id).map(String::as_str);
        let opens = snippet.is_some_and(|text| !text.is_empty()) || self.pages.contains_key(&msg_id.to_owned());
        let first = self.first_pages.iter().find(|first| first.msg_id == msg_id);
        match (first.filter(|_| opens), snippet.filter(|_| opens)) {
            (Some(first), _) => CardPreview::Page(&first.picture, first.pages),
            (None, Some(text)) => CardPreview::Text(text),
            _ if self.loading.contains(msg_id) => CardPreview::Loading,
            _ => self.failed.get(msg_id).map_or(CardPreview::None, |why| CardPreview::Failed(why)),
        }
    }

    /// The document of a message, when anything of it is still kept.
    pub fn open(&self, msg_id: String, file_name: String) -> Option<Document> {
        let text = self.texts.get_text(&msg_id).unwrap_or_default();
        let pages = self.pages.get(&msg_id).cloned().unwrap_or_default();
        (!text.is_empty() || !pages.is_empty()).then(|| Document::new(msg_id, file_name, text, pages))
    }

    /// How a document was looked at last.
    pub fn view(&self, document: &Document) -> DocumentView {
        let last = self.views.get(&document.msg_id).cloned();
        last.unwrap_or_else(|| DocumentView::new(!document.pages.is_empty()))
    }

    pub fn keep_view(&mut self, msg_id: &str, view: DocumentView) {
        self.views.insert(msg_id.to_owned(), view);
        cap_hash_map(&mut self.views, REMEMBERED, Some(&msg_id.to_owned()));
    }

    /// Forget everything, as for another account. Returns the pictures.
    pub fn clear(&mut self) -> Vec<P> {
        let old = std::mem::take(self);
        old.first_pages.into_iter().map(|first| first.picture).collect()
    }
}
