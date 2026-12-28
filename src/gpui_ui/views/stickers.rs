//! Choosing stickers and emoji: what the panel over the message box and the stickers suggested
//! while typing do. [`super::sticker_panel`] draws them.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use gpui::{App, AppContext, Bounds, Context, Entity, Pixels, ScrollHandle, Subscription, Task, Window};
use gpui_component::input::{InputEvent, InputState};

use super::chat::send;
use super::workspace::{Slide, Workspace};
use crate::app_core::events::GuiEvent;
use crate::app_core::model::stickers::{send_command, StickerTab, Stickers, Suggested};
use crate::chat::StickerItem;
use crate::ui_core::sticker_panel::{SEARCH_HINT, SEARCH_PAUSE, STORE_HINT, SUGGEST_PAUSE};

/// A key that moves through the suggested stickers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum StripKey {
    Up,
    Down,
    Left,
    Right,
}

pub(super) struct StickerBox {
    pub model: Stickers,
    pub search: Entity<InputState>,
    pub store_filter: Entity<InputState>,
    search_pause: Option<Task<()>>,
    /// How far each tab was scrolled.
    pub scrolls: HashMap<(StickerTab, usize), ScrollHandle>,
    pub dock_scroll: ScrollHandle,
    pub strip_scroll: ScrollHandle,
    pub slide: Slide,
    /// Upper left corner of the message box in the window, in points.
    pub corner: Rc<Cell<(f32, f32)>>,
    /// The button that opens the panel.
    pub button: Rc<Cell<Bounds<Pixels>>>,
    /// What fits the text being typed.
    pub suggested: Vec<StickerItem>,
    /// That text, and when it was changed last.
    typed: (String, Instant),
    suggest_pause: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

impl StickerBox {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(SEARCH_HINT));
        let store_filter = cx.new(|cx| InputState::new(window, cx).placeholder(STORE_HINT));
        let searched = cx.subscribe(&search, |view, field, event, cx| match event {
            InputEvent::Change => {
                let query = field.read(cx).value().to_string();
                view.sticker_query_typed(query, cx);
            }
            InputEvent::PressEnter { .. } => view.search_stickers(cx),
            InputEvent::Focus | InputEvent::Blur => {}
        });
        let filtered = cx.subscribe(&store_filter, |view, field, event, cx| {
            if matches!(event, InputEvent::Change) {
                view.stickers.model.store_filter = field.read(cx).value().to_string();
                cx.notify();
            }
        });
        Self {
            model: Stickers::default(),
            search,
            store_filter,
            search_pause: None,
            scrolls: HashMap::new(),
            dock_scroll: ScrollHandle::new(),
            strip_scroll: ScrollHandle::new(),
            slide: Slide::default(),
            corner: Rc::default(),
            button: Rc::default(),
            suggested: Vec::new(),
            typed: (String::new(), cx.background_executor().now()),
            suggest_pause: None,
            _subscriptions: [searched, filtered],
        }
    }
}

impl Workspace {
    /// The stickers to choose from, for tests and the next screen.
    pub fn stickers(&self) -> &Stickers {
        &self.stickers.model
    }

    /// The stickers suggested for the text being typed, for tests.
    pub fn suggested_stickers(&self) -> &[StickerItem] {
        if self.shows_strip() {
            &self.stickers.suggested
        } else {
            &[]
        }
    }

    /// Go on with the packs of the screen before this one.
    pub fn keep_stickers(&mut self, stickers: Stickers) {
        self.stickers.model = stickers;
    }

    /// Give the packs to the screen after this one.
    pub fn take_stickers(&mut self) -> Stickers {
        let mut stickers = std::mem::take(&mut self.stickers.model);
        stickers.leave();
        stickers
    }

    /// Read the packs of the user's file again. Returns how many there are.
    pub fn reload_packs(&mut self, cx: &mut Context<Self>) -> usize {
        cx.notify();
        self.stickers.model.reload_custom_packs()
    }

    pub(super) fn toggle_stickers(&mut self, cx: &mut Context<Self>) {
        let model = &mut self.stickers.model;
        model.open = !model.open;
        self.want_store();
        cx.notify();
    }

    /// The panel shows the store and its pictures however it was opened.
    fn want_store(&mut self) {
        if self.stickers.model.open && !self.stored_only {
            self.stickers.model.want_store();
        }
    }

    /// Open one of the tabs at the top of the panel.
    pub(super) fn open_sticker_tab(&mut self, tab: StickerTab, cx: &mut Context<Self>) {
        let model = &mut self.stickers.model;
        if tab == StickerTab::Popular {
            model.back_to_stickers();
            if model.unsearched().is_some() {
                self.search_stickers(cx);
            }
        } else {
            model.open_tab(tab);
        }
        cx.notify();
    }

    pub(super) fn close_stickers(&mut self, cx: &mut Context<Self>) {
        self.stickers.model.open = false;
        cx.notify();
    }

    pub(super) fn sticker_query_typed(&mut self, query: String, cx: &mut Context<Self>) {
        let stickers = &mut self.stickers;
        stickers.model.query_typed(query);
        let waits = stickers.model.unsearched().is_some();
        stickers.search_pause = waits.then(|| {
            cx.spawn(async move |view, cx| {
                cx.background_executor().timer(SEARCH_PAUSE).await;
                let _ = view.update(cx, |view, cx| {
                    if view.stickers.model.tab == StickerTab::Search {
                        view.search_stickers(cx);
                    }
                });
            })
        });
        cx.notify();
    }

    fn search_stickers(&mut self, cx: &mut Context<Self>) {
        self.stickers.search_pause = None;
        self.stickers.model.search();
        cx.notify();
    }

    /// Bring the fields of the panel up to date with what the program changed.
    pub(super) fn sync_sticker_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let StickerBox { model, search, store_filter, .. } = &self.stickers;
        for (field, text) in [(search, &model.query), (store_filter, &model.store_filter)] {
            let shown = field.read(cx);
            if !shown.is_composing() && shown.value().as_ref() != text.as_str() {
                field.update(cx, |field, cx| field.set_value(text.clone(), window, cx));
            }
        }
    }

    /// Take what the worker found.
    pub fn stickers_came(&mut self, event: GuiEvent, cx: &mut Context<Self>) {
        let model = &mut self.stickers.model;
        match event {
            GuiEvent::StickerStoreLoaded(packs) => model.store_came(packs),
            GuiEvent::StickerPackItemsLoaded { cate_id, name, items } => model.pack_came(cate_id, name, items),
            GuiEvent::StickerSearchResults { keyword, items } => {
                model.found(&keyword, items);
            }
            GuiEvent::StickerSuggestKeywordsLoaded(keywords) => model.keywords_came(keywords),
            GuiEvent::ComposerStickerSuggestions { keyword, items } => model.suggestions_came(keyword, items),
            _ => return,
        }
        cx.notify();
    }

    /// Send `item` to the open conversation.
    pub(super) fn send_sticker(&mut self, item: &StickerItem, cx: &mut Context<Self>) {
        if self.is_switching(cx) {
            return;
        }
        if let Some((id, is_group)) = self.open_chat().filter(|_| !self.stored_only) {
            send(send_command(self.stamp(), &id, is_group, item));
            self.end_search(cx);
        }
        self.focus_box(cx);
    }

    /// Send a sticker of the panel.
    pub(super) fn pick_sticker(&mut self, item: &StickerItem, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.stickers.model.open) {
            self.send_sticker(item, cx);
        }
    }

    /// Add `emoji` to the end of the text.
    pub(super) fn pick_emoji(&mut self, emoji: &str, cx: &mut Context<Self>) {
        self.take_marked(cx);
        self.compose.model.input_message.push_str(emoji);
        self.focus_box(cx);
    }

    /// Look for stickers that fit the text in the message box.
    pub(super) fn suggest_stickers(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let (stickers, model) = (&mut self.stickers, &mut self.compose.model);
        if stickers.typed.0 != model.input_message {
            stickers.typed = (model.input_message.clone(), now);
            stickers.suggest_pause = None;
            model.composer_sticker_selected = None;
        }
        // Picking one would replace the edited text.
        let wanted = !self.stored_only && model.editing_message.is_none() && self.settings.read(cx).suggests_stickers();
        let rested = now.duration_since(stickers.typed.1);
        let suggested = if wanted {
            stickers.model.suggest(&model.input_message, rested >= SUGGEST_PAUSE)
        } else {
            Suggested::default()
        };
        if suggested.waits && stickers.suggest_pause.is_none() {
            stickers.suggest_pause = Some(cx.spawn(async move |view, cx| {
                cx.background_executor().timer(SUGGEST_PAUSE.saturating_sub(rested)).await;
                let _ = view.update(cx, |view, cx| {
                    view.stickers.suggest_pause = None;
                    cx.notify();
                });
            }));
        }
        stickers.suggested = suggested.items;
        if !self.shows_strip() {
            self.compose.model.composer_sticker_selected = None;
        }
    }

    /// Whether the suggested stickers are on screen.
    pub(super) fn shows_strip(&self) -> bool {
        !self.stickers.suggested.is_empty() && self.compose.names.is_empty() && !self.stickers.model.open
    }

    /// Let a key move through the suggested stickers. Returns whether it did.
    pub(super) fn step_strip(&mut self, key: StripKey, cx: &mut Context<Self>) -> bool {
        if !self.shows_strip() || self.is_composing(cx) {
            return false;
        }
        let count = self.stickers.suggested.len();
        let picked = &mut self.compose.model.composer_sticker_selected;
        *picked = match (key, *picked) {
            (StripKey::Up, _) => Some(0),
            (_, None) => return false,
            (StripKey::Down, _) => None,
            (StripKey::Left, Some(at)) => Some((at + count - 1) % count),
            (StripKey::Right, Some(at)) => Some((at + 1) % count),
        };
        if let Some(at) = *picked {
            self.stickers.strip_scroll.scroll_to_item(at);
        }
        cx.notify();
        true
    }

    /// Send the suggested sticker that the keys chose. Returns whether there was one.
    pub(super) fn send_stepped_sticker(&mut self, cx: &mut Context<Self>) -> bool {
        let picked = self.compose.model.composer_sticker_selected;
        if !self.shows_strip() || self.is_composing(cx) {
            return false;
        }
        let Some(item) = picked.and_then(|at| self.stickers.suggested.get(at)).cloned() else { return false };
        self.send_suggested(&item, cx);
        true
    }

    /// Send a suggested sticker in the place of the text.
    pub(super) fn send_suggested(&mut self, item: &StickerItem, cx: &mut Context<Self>) {
        self.clear_box();
        self.stickers.model.forget_dismissed();
        self.send_sticker(item, cx);
    }

    pub(super) fn hide_strip(&mut self, cx: &mut Context<Self>) {
        self.stickers.model.dismiss(&self.compose.model.input_message);
        self.focus_box(cx);
    }

    /// Look for more stickers that fit the text.
    pub(super) fn more_stickers(&mut self, cx: &mut Context<Self>) {
        self.stickers.model.search_typed(&self.compose.model.input_message);
        self.want_store();
        cx.notify();
    }

    fn is_composing(&self, cx: &App) -> bool {
        self.compose.field.read(cx).is_composing()
    }
}
