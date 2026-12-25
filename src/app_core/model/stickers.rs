//! Stickers to choose from: the packs, the store, the search, and what fits the text being typed.

use std::collections::{HashMap, HashSet};

use crate::account_manager::AccountStamp;
use crate::app_core::sticker_packs::{
    builtin_pack_stickers, instant_contextual_stickers, load_custom_sticker_packs, PresetSticker, FEATURED_PACK_TABS,
    ONION_STICKERS, POPULAR_STICKERS,
};
use crate::app_core::worker::{WorkerCmd, WORKER_TX};
use crate::chat::{normalize_sticker_keyword, StickerItem, StickerPackInfo};
use crate::mem_compact::cap_hash_map;
use crate::ui_core::message_text::sticker_address;
use crate::vn_search::fold_vn_search;

/// Packs that are never suggested while typing.
const NOT_SUGGESTED: &[u64] = &[0, 50, 10788, 11190, 11984, 11998, 12002, 12003, 12024, 12658];
const MAX_SUGGESTED: usize = 16;
/// Packs of the store shown at once.
const MAX_SHOWN_PACKS: usize = 120;
/// Packs from the store and answers to typed texts kept in memory.
const KEPT_PACKS: usize = 16;
const KEPT_SUGGESTIONS: usize = 48;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StickerTab {
    Popular,
    Onion,
    Pack(u64),
    Search,
    Store,
    Emoji,
}

/// What a pack has to show.
#[derive(Debug, Clone, Copy)]
pub enum Pack<'a> {
    Ready(&'a [StickerItem]),
    Loading,
    Failed,
}

/// Stickers that fit the text being typed.
#[derive(Debug, Clone, Default)]
pub struct Suggested {
    pub items: Vec<StickerItem>,
    /// The server is asked once typing paused.
    pub waits: bool,
}

pub struct Stickers {
    /// The panel is open.
    pub open: bool,
    pub tab: StickerTab,
    pub expanded: bool,
    /// Place in the emoji groups.
    pub emoji_category: usize,
    pub store: Vec<StickerPackInfo>,
    pub store_loading: bool,
    store_attempted: bool,
    pub store_filter: String,
    packs: HashMap<u64, Vec<StickerItem>>,
    loading_packs: HashSet<u64>,
    failed_packs: HashSet<u64>,
    /// Packs the server does not need to send.
    own_packs: HashSet<u64>,
    /// Packs in the bar at the bottom of the panel.
    pub pinned: Vec<(u64, String)>,
    pub query: String,
    pub results: Vec<StickerItem>,
    pub searching: bool,
    /// Text of the last search.
    searched: String,
    /// Texts the server has stickers for.
    keywords: HashSet<String>,
    suggestions: HashMap<String, Vec<StickerItem>>,
    loading_suggestions: HashSet<String>,
    /// The user closed the suggestions for this text.
    dismissed: String,
}

impl Default for Stickers {
    fn default() -> Self {
        let packs = FEATURED_PACK_TABS.iter().filter_map(|&(id, _)| Some((id, builtin_pack_stickers(id)?)));
        let mut stickers = Self {
            open: false,
            tab: StickerTab::Popular,
            expanded: false,
            emoji_category: 0,
            store: Vec::new(),
            store_loading: false,
            store_attempted: false,
            store_filter: String::new(),
            packs: packs.collect(),
            loading_packs: HashSet::new(),
            failed_packs: HashSet::new(),
            own_packs: FEATURED_PACK_TABS.iter().map(|&(id, _)| id).collect(),
            pinned: FEATURED_PACK_TABS.iter().map(|&(id, name)| (id, name.to_owned())).collect(),
            query: String::new(),
            results: Vec::new(),
            searching: false,
            searched: String::new(),
            keywords: HashSet::new(),
            suggestions: HashMap::new(),
            loading_suggestions: HashSet::new(),
            dismissed: String::new(),
        };
        stickers.reload_custom_packs();
        stickers
    }
}

fn ask(command: WorkerCmd) {
    if let Some(tx) = WORKER_TX.get() {
        let _ = tx.send(command);
    }
}

/// Command that sends `item` to a conversation.
pub fn send_command(origin: AccountStamp, to_id: &str, is_group: bool, item: &StickerItem) -> WorkerCmd {
    WorkerCmd::SendSticker {
        origin,
        to_id: to_id.to_owned(),
        sticker_id: item.sticker_id,
        cate_id: item.cate_id,
        sticker_type: item.sticker_type,
        is_group,
    }
}

fn presets(presets: &[PresetSticker]) -> Vec<StickerItem> {
    let item = |preset: &PresetSticker| StickerItem {
        sticker_id: preset.sticker_id,
        cate_id: preset.cate_id,
        sticker_type: preset.sticker_type,
        label: preset.label.to_owned(),
    };
    presets.iter().map(item).collect()
}

/// Name and stickers of the tabs that need no server.
pub fn preset_tab(tab: StickerTab) -> Option<(&'static str, Vec<StickerItem>)> {
    match tab {
        StickerTab::Popular => Some(("Phổ biến", presets(POPULAR_STICKERS))),
        StickerTab::Onion => Some(("Củ hành", presets(ONION_STICKERS))),
        _ => None,
    }
}

/// Whether the pack came with the app and stays in the bar.
pub fn is_featured(pack: u64) -> bool {
    FEATURED_PACK_TABS.iter().any(|&(id, _)| id == pack)
}

impl Stickers {
    /// Read the packs the user wrote into `custom_stickers.json`. Returns how many there are.
    pub fn reload_custom_packs(&mut self) -> usize {
        let custom = load_custom_sticker_packs();
        let count = custom.len();
        for pack in custom {
            if !self.is_pinned(pack.cate_id) {
                self.pinned.push((pack.cate_id, pack.name));
            }
            if let Some(items) = builtin_pack_stickers(pack.cate_id) {
                self.packs.insert(pack.cate_id, items);
                self.own_packs.insert(pack.cate_id);
            }
        }
        count
    }

    /// Ask for the list of the store, unless it is here or was asked for.
    pub fn want_store(&mut self) {
        if !self.store_attempted && self.store.is_empty() && !self.store_loading {
            self.fetch_store();
        }
    }

    pub fn fetch_store(&mut self) {
        self.store_loading = true;
        self.store_attempted = true;
        ask(WorkerCmd::FetchStickerStore);
    }

    /// Packs of the store whose name has the text of its filter.
    pub fn shown_store(&self) -> Vec<StickerPackInfo> {
        let filter = self.store_filter.trim().to_lowercase();
        let fits = |pack: &&StickerPackInfo| filter.is_empty() || pack.name.to_lowercase().contains(&filter);
        self.store.iter().filter(fits).take(MAX_SHOWN_PACKS).cloned().collect()
    }

    pub fn is_pinned(&self, pack: u64) -> bool {
        self.pinned.iter().any(|(id, _)| *id == pack)
    }

    pub fn pack_name(&self, pack: u64) -> String {
        let pinned = self.pinned.iter().find(|(id, _)| *id == pack);
        pinned.map_or_else(|| format!("Bộ #{pack}"), |(_, name)| name.clone())
    }

    pub fn pack(&self, pack: u64) -> Pack<'_> {
        match self.packs.get(&pack) {
            Some(items) => Pack::Ready(items),
            None if self.loading_packs.contains(&pack) => Pack::Loading,
            None => Pack::Failed,
        }
    }

    /// Show a pack, and add it to the bar if it is not there.
    pub fn open_pack(&mut self, pack: u64, name: String) {
        self.query_typed(String::new());
        if !self.is_pinned(pack) {
            self.pinned.insert(0, (pack, name.clone()));
        }
        self.tab = StickerTab::Pack(pack);
        if !self.packs.contains_key(&pack) && !self.failed_packs.contains(&pack) {
            self.fetch_pack(pack, name);
        }
    }

    /// Open a tab. What was searched for stays while the emoji or the store are looked at.
    pub fn open_tab(&mut self, tab: StickerTab) {
        if matches!(tab, StickerTab::Popular | StickerTab::Onion) {
            self.query_typed(String::new());
        }
        self.tab = tab;
    }

    /// Go back from the emoji or the store to the stickers.
    pub fn back_to_stickers(&mut self) {
        self.tab = if self.query.trim().is_empty() { StickerTab::Popular } else { StickerTab::Search };
    }

    /// Ask for a pack again.
    pub fn retry_pack(&mut self, pack: u64) {
        self.failed_packs.remove(&pack);
        self.fetch_pack(pack, self.pack_name(pack));
    }

    fn fetch_pack(&mut self, cate_id: u64, name: String) {
        if self.loading_packs.insert(cate_id) {
            ask(WorkerCmd::FetchStickerPack { cate_id, name });
        }
    }

    /// Take a pack out of the bar.
    pub fn remove_pack(&mut self, pack: u64) {
        self.pinned.retain(|(id, _)| *id != pack);
        self.tab = StickerTab::Popular;
    }

    /// Cache key and address of the picture that stands for a pack.
    pub fn pack_picture(&self, pack: u64) -> Option<(String, String)> {
        let stored = self.store.iter().find(|stored| stored.id == pack && !stored.icon_url.is_empty());
        if let Some(stored) = stored {
            return Some(store_picture(stored));
        }
        let first = self.packs.get(&pack)?.first()?;
        Some(sticker_address(first.cate_id, first.sticker_id))
    }

    /// The text of the search changed. An empty one ends the search.
    pub fn query_typed(&mut self, query: String) {
        self.query = query;
        if !self.query.trim().is_empty() {
            self.tab = StickerTab::Search;
            return;
        }
        if self.tab == StickerTab::Search {
            self.tab = StickerTab::Popular;
        }
        self.results.clear();
        self.searched.clear();
        self.searching = false;
    }

    /// Text to search for that was not searched yet.
    pub fn unsearched(&self) -> Option<&str> {
        Some(self.query.trim()).filter(|query| !query.is_empty() && *query != self.searched)
    }

    /// Search for the text now.
    pub fn search(&mut self) {
        let keyword = self.query.trim().to_owned();
        if keyword.is_empty() {
            return;
        }
        self.tab = StickerTab::Search;
        self.searching = true;
        self.searched.clone_from(&keyword);
        ask(WorkerCmd::SearchStickers { keyword });
    }

    /// Open the panel with more stickers for the text being typed.
    pub fn search_typed(&mut self, text: &str) {
        let query = normalize_sticker_keyword(text.trim());
        if !query.is_empty() {
            self.open = true;
            self.query = query;
            self.search();
        }
    }

    pub fn store_came(&mut self, packs: Vec<StickerPackInfo>) {
        self.store_loading = false;
        self.store_attempted = true;
        self.store = packs;
    }

    pub fn pack_came(&mut self, pack: u64, name: String, items: Vec<StickerItem>) {
        self.loading_packs.remove(&pack);
        if items.is_empty() {
            self.failed_packs.insert(pack);
            return;
        }
        self.failed_packs.remove(&pack);
        if !self.is_pinned(pack) {
            self.pinned.insert(0, (pack, name));
        }
        self.packs.insert(pack, items);
    }

    /// Take the answer to a search. Returns false for a search that was replaced by another.
    pub fn found(&mut self, keyword: &str, items: Vec<StickerItem>) -> bool {
        if keyword != self.searched {
            return false;
        }
        self.searching = false;
        self.results = items;
        true
    }

    pub fn keywords_came(&mut self, keywords: Vec<String>) {
        self.keywords.extend(keywords);
    }

    pub fn suggestions_came(&mut self, keyword: String, items: Vec<StickerItem>) {
        self.loading_suggestions.remove(&keyword);
        self.suggestions.insert(keyword, items);
    }

    /// Whether the server is being asked for suggestions.
    pub fn is_suggesting(&self) -> bool {
        !self.loading_suggestions.is_empty()
    }

    /// Hide the suggestions until the text changes.
    pub fn dismiss(&mut self, text: &str) {
        text.trim().clone_into(&mut self.dismissed);
    }

    /// Suggest for the same text again.
    pub fn forget_dismissed(&mut self) {
        self.dismissed.clear();
    }

    /// Stickers for the `text` in the message box. The server is only asked once typing `paused`, so
    /// that a word is complete.
    pub fn suggest(&mut self, text: &str, paused: bool) -> Suggested {
        let text = text.trim();
        if text.is_empty() {
            self.dismissed.clear();
            return Suggested::default();
        }
        let unfit = text.contains('\n')
            || text.starts_with(['#', '@', '/'])
            || text.split_whitespace().count() > 5
            || text.chars().count() > 36;
        if unfit || self.dismissed == text {
            return Suggested::default();
        }
        let has_letters = text.chars().any(char::is_alphabetic);
        let known = instant_contextual_stickers(text);
        let Some(keyword) = self.keyword(text, has_letters, known.as_ref().map(|(keyword, _)| *keyword)) else {
            return Suggested::default();
        };
        if !self.suggestions.contains_key(&keyword) {
            if has_letters && !paused {
                return Suggested { items: Vec::new(), waits: true };
            }
            if self.loading_suggestions.insert(keyword.clone()) {
                ask(WorkerCmd::SuggestComposerStickers { keyword: keyword.clone() });
            }
        }
        let found = self.suggestions.get(&keyword).into_iter().flatten().take(18).cloned();
        let mut seen = HashSet::new();
        let items = found
            .chain(known.into_iter().flat_map(|(_, items)| items))
            .filter(|item| !NOT_SUGGESTED.contains(&item.cate_id) && seen.insert(item.sticker_id))
            .take(MAX_SUGGESTED)
            .collect();
        Suggested { items, waits: false }
    }

    /// What to ask the server for `text`. `known` is the feeling that a smiley or a common word stands
    /// for.
    fn keyword(&self, text: &str, has_letters: bool, known: Option<&str>) -> Option<String> {
        if !has_letters {
            return known.map(str::to_owned);
        }
        let low = normalize_sticker_keyword(text);
        let is_address =
            low.starts_with("www.") || ["://", ".com", ".vn", ".net"].iter().any(|part| low.contains(part));
        let digits = low.chars().filter(char::is_ascii_digit).count();
        let is_phrase = !is_address
            && digits <= 2
            && (1..=5).contains(&low.split_whitespace().count())
            && (2..=32).contains(&low.chars().count());
        if is_phrase {
            return Some(low);
        }
        if let Some(known) = known {
            return Some(known.to_owned());
        }
        let folded = fold_vn_search(&low);
        [low, folded].into_iter().find(|word| self.keywords.contains(word))
    }

    /// Ask again for texts that had no answer, as another account may have one.
    pub fn retry_suggestions(&mut self) {
        self.suggestions.retain(|_, items| !items.is_empty());
    }

    /// The screen of the account goes away. Answers that are still on their way will not come here.
    pub fn leave(&mut self) {
        self.open = false;
        self.store_loading = false;
        self.store_attempted = !self.store.is_empty();
        self.loading_packs.clear();
        self.loading_suggestions.clear();
        self.retry_suggestions();
        self.query_typed(String::new());
        self.dismissed.clear();
    }

    /// Drop what was not used for long. Packs that are only on this machine stay.
    pub fn compact(&mut self) {
        cap_hash_map(&mut self.suggestions, KEPT_SUGGESTIONS, None);
        let (own, mut stored): (HashMap<_, _>, HashMap<_, _>) =
            std::mem::take(&mut self.packs).into_iter().partition(|(id, _)| self.own_packs.contains(id));
        let shown = match self.tab {
            StickerTab::Pack(pack) => Some(pack),
            _ => None,
        };
        cap_hash_map(&mut stored, KEPT_PACKS, shown.as_ref());
        stored.extend(own);
        self.packs = stored;
    }
}

/// Cache key and address of the picture of a pack in the store.
pub fn store_picture(pack: &StickerPackInfo) -> (String, String) {
    (format!("pack_ic_{}", pack.id), pack.icon_url.clone())
}
