//! Settings window over the main screen: its pages, the search for a row and storing what changed.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, AppContext, Context, Div, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, Subscription, Task, Window,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::FocusTrapElement;

use super::chat::send;
use super::lock::LockView;
use super::passcode_form::PasscodeForm;
use super::settings_backup::BackupView;
use super::settings_rows::{divider, label};
use super::settings_storage::{StoragePlace, DRIVE_STORAGE};
use super::settings_sync::KEY_HINT;
use super::sync_work::is_syncing;
use super::workspace::Workspace;
use crate::account_manager::AccountProfile;
use crate::app_core::model::hidden_pin::PinTask;
use crate::app_core::model::settings_page::{
    language_code, Choice, Slider, Switch, MAX_QUICK_REPLIES, MAX_QUICK_REPLY_CHARS,
};
use crate::app_core::settings::AppSettings;
use crate::app_core::worker::WorkerCmd;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, settings_shadow, soft_tint, view_size};
use crate::gpui_ui::{pictures, scrolling};
use crate::media::list_media_devices_nonblocking;
use crate::saved_accounts_cache::SavedAccountsCache;
use crate::storage_manager::{is_scanning, latest_snapshot, trigger_scan};
use crate::ui_core::lucide;
use crate::ui_core::settings_search::{
    page_title, search, tab_title, SaveDebouncer, SettingsTab, NO_MATCH_TEXT, SEARCH_HINT, SEARCH_LIMIT, TAB_GROUPS,
};
use crate::ui_core::type_scale::TextRole;

const HEADER: f32 = 52.0;
const FOOTER: f32 = 48.0;
/// How often work in the background is looked at.
const CHECK: Duration = Duration::from_millis(120);

/// What the rest of the window has to do about a change.
pub enum SettingsEvent {
    Closed,
    /// Colors, typeface, size or animations.
    Look,
    /// The light or dark mode was picked.
    Mode,
    /// The conversations are to be split into "Ưu tiên" and "Khác", or no longer.
    SplitInbox(bool),
    /// The page of friends' posts was switched off.
    FeedOff,
    ReloadStickers,
    /// Pictures and pages from outside Zalo may be fetched again.
    PreviewsOn,
    /// The user wants another folder for downloads.
    PickDownloads,
    LockHiddenChats,
    /// The PIN of the hidden conversations is to be set, changed or taken away.
    ManagePin(PinTask),
    SetUpLock,
    LockNow,
    /// The user wants to log out, which is asked once more.
    LogOut,
    /// Download the new release and put it in place.
    InstallUpdate,
    /// Open the saved account with this id.
    OpenAccount(String),
    AddAccount,
    /// Read messages from a file, or from the folder of another Zalo.
    ImportFile,
    ImportFolder,
    /// The user wants another folder for everything the app keeps.
    MoveStorage,
    Told(String),
    Warned(String),
    Failed(String),
}

/// Text fields whose text belongs to one setting.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    Translate,
    Proxy,
    AiAddress,
    AiKey,
    AiModel,
    /// Name of the files that a second window works with.
    Profile,
}

impl Field {
    const ALL: [Self; 6] = [Self::Translate, Self::Proxy, Self::AiAddress, Self::AiKey, Self::AiModel, Self::Profile];

    fn hint(self) -> &'static str {
        match self {
            Self::Translate => "vi",
            Self::Proxy => "http://user:pass@ip:port hoặc socks5://127.0.0.1:1080",
            Self::AiAddress => "https://.../v1 — trống = theo opencode.json",
            Self::AiKey => "sk-... (biến CTDOZ_API_KEY ưu tiên hơn)",
            Self::AiModel => "agnes-2.0-flash — trống = theo opencode.json",
            Self::Profile => "acc2, work, shop…",
        }
    }

    fn of(self, settings: &mut AppSettings) -> &mut String {
        match self {
            Self::Translate => &mut settings.translate_target,
            Self::Proxy => &mut settings.proxy_url,
            Self::AiAddress => &mut settings.llm_base_url,
            Self::AiKey => &mut settings.llm_api_key,
            Self::AiModel => &mut settings.llm_model,
            Self::Profile => &mut settings.multi_profile_name,
        }
    }
}

/// What other parts of the app keep in files.
pub(super) struct Helpers {
    /// Automatic answers that are on, and all of them.
    pub answers: (usize, usize),
    /// Model and address that opencode uses.
    pub opencode: Option<(String, String)>,
}

impl Helpers {
    pub(super) fn read() -> Self {
        let rules = crate::api_mcp::load_autoreply_rules();
        let active = rules.iter().filter(|rule| rule.enabled).count();
        Self { answers: (active, rules.len()), opencode: crate::llm::opencode_model_info() }
    }
}

pub struct SettingsWindow {
    pub(super) settings: Entity<AppSettings>,
    pub(super) uin: String,
    tab: SettingsTab,
    query: Entity<InputState>,
    fields: Vec<(Field, Entity<InputState>)>,
    /// One for each ready answer to a declined call, and one for a new answer.
    pub(super) replies: Vec<Entity<InputState>>,
    pub(super) new_reply: Entity<InputState>,
    /// Read when the page that shows it opens.
    pub(super) helpers: Option<Helpers>,
    /// What the AI settings lead to, once asked.
    pub(super) ai_check: Option<String>,
    pub(super) scroll: ScrollHandle,
    /// Room for the rows of a card.
    pub(super) card: f32,
    /// Row to scroll to when the page is next drawn.
    pub(super) target: Rc<Cell<Option<&'static str>>>,
    /// Hidden conversations are open to read.
    pub(super) unlocked: bool,
    #[cfg(windows)]
    pub(super) autostart: Option<bool>,
    pub(super) lock: Entity<LockView>,
    /// Changes the passcode of the app or takes it away.
    pub(super) lock_form: Option<Entity<PasscodeForm>>,
    /// The main screen, which reads messages over.
    pub(super) workspace: Entity<Workspace>,
    pub(super) accounts: SavedAccountsCache<AccountProfile>,
    /// Internal id that opens the chosen backup.
    pub(super) backup_key: Entity<InputState>,
    pub(super) key_steps_open: bool,
    pub(super) storage_place: StoragePlace,
    pub(super) backup_view: BackupView,
    /// Pictures and files kept for speed are being deleted.
    pub(super) clearing: bool,
    /// Draws a page again while something it shows goes on.
    progress: Option<Task<()>>,
    unsaved: SaveDebouncer,
    epoch: Instant,
    saving: Option<Task<()>>,
    devices: Option<Task<()>>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SettingsEvent> for SettingsWindow {}

impl SettingsWindow {
    /// Takes the focus.
    /// `unlocked`: the PIN of the hidden conversations was given.
    pub fn new(
        settings: Entity<AppSettings>,
        uin: String,
        unlocked: bool,
        lock: Entity<LockView>,
        workspace: Entity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(SEARCH_HINT));
        let mut stored = settings.read(cx).clone();
        let mut subscriptions = vec![cx.observe(&query, |_, _, cx| cx.notify())];
        let mut fields = Vec::new();
        for field in Field::ALL {
            let text = field.of(&mut stored).clone();
            let input = cx.new(|cx| {
                let input = InputState::new(window, cx).placeholder(field.hint()).masked(field == Field::AiKey);
                input.default_value(text)
            });
            subscriptions.push(cx.subscribe_in(&input, window, move |view, input, event, window, cx| match event {
                InputEvent::Change => {
                    let typed = input.read(cx).value().to_string();
                    view.change(cx, |settings| *field.of(settings) = typed);
                }
                InputEvent::Blur if field == Field::Translate => {
                    let code = language_code(&input.read(cx).value());
                    view.change(cx, |settings| settings.translate_target.clone_from(&code));
                    input.update(cx, |input, cx| input.set_value(code, window, cx));
                }
                _ => cx.notify(),
            }));
            fields.push((field, input));
        }
        let draft = stored.quick_reply_draft.clone();
        let new_reply =
            cx.new(|cx| InputState::new(window, cx).placeholder("Nhập mẫu phản hồi nhanh mới…").default_value(draft));
        subscriptions.push(cx.subscribe_in(&new_reply, window, |view, input, event, window, cx| match event {
            InputEvent::Change => {
                keep_short(input, window, cx);
                let typed = short(&input.read(cx).value());
                view.settings.update(cx, |settings, _| settings.quick_reply_draft = typed);
            }
            InputEvent::PressEnter { .. } => view.add_reply(window, cx),
            _ => cx.notify(),
        }));
        subscriptions.push(cx.observe(&settings, |_, _, cx| cx.notify()));
        subscriptions.push(cx.observe(&lock, |_, _, cx| cx.notify()));
        let backup_key = cx.new(|cx| InputState::new(window, cx).placeholder(KEY_HINT).masked(true));
        subscriptions.push(cx.subscribe(&backup_key, |view, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                let typed = input.read(cx).value();
                view.workspace.update(cx, |workspace, _| workspace.type_backup_key(&typed));
                cx.notify();
            }
        }));
        // Text still being composed is not reported as typed.
        subscriptions.push(cx.observe(&backup_key, |view, input, cx| {
            let input = input.read(cx);
            if input.is_composing() {
                let typed = input.value();
                view.workspace.update(cx, |workspace, _| workspace.type_backup_key(&typed));
                cx.notify();
            }
        }));
        subscriptions.push(cx.observe(&workspace, |view, _, cx| {
            if matches!(view.tab, SettingsTab::Sync | SettingsTab::Backup | SettingsTab::DataStorage | SettingsTab::Account) {
                cx.notify();
            }
        }));
        let updates = workspace.read(cx).updates().clone();
        subscriptions.push(cx.observe(&updates, |_, _, cx| cx.notify()));
        let access = workspace.read(cx).notification_access.clone();
        subscriptions.push(cx.observe(&access, |_, _, cx| cx.notify()));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut view = Self {
            settings,
            uin,
            tab: SettingsTab::General,
            query,
            fields,
            replies: Vec::new(),
            new_reply,
            helpers: None,
            ai_check: None,
            scroll: ScrollHandle::new(),
            card: 0.0,
            target: Rc::default(),
            unlocked,
            lock,
            lock_form: None,
            workspace,
            accounts: SavedAccountsCache::default(),
            backup_key,
            key_steps_open: false,
            storage_place: StoragePlace::default(),
            backup_view: BackupView::default(),
            clearing: false,
            progress: None,
            #[cfg(windows)]
            autostart: None,
            unsaved: SaveDebouncer::default(),
            epoch: cx.background_executor().now(),
            saving: None,
            devices: None,
            focus,
            _subscriptions: subscriptions,
        };
        view.show_replies(window, cx);
        view.look_for_devices(false, cx);
        view
    }

    /// What takes the keys when the field that had them is gone.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// The field with the language that messages are translated into.
    pub fn language_field(&self) -> Option<&Entity<InputState>> {
        self.fields.iter().find_map(|(field, input)| (*field == Field::Translate).then_some(input))
    }

    /// The key may have been found, or taken away with another file.
    fn show_backup_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.workspace.read(cx).sync().backup.key.clone();
        self.backup_key.update(cx, |input, cx| {
            if input.value() != key.as_str() && !input.is_composing() {
                input.set_value(key.as_str(), window, cx);
            }
        });
    }

    pub fn tab(&self) -> SettingsTab {
        self.tab
    }

    pub fn show(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.lock_form = None;
        self.storage_place = StoragePlace::default();
        self.target.set(None);
        self.scroll = ScrollHandle::new();
        self.helpers = (tab == SettingsTab::Utilities).then(Helpers::read);
        self.progress = matches!(tab, SettingsTab::Sync | SettingsTab::DataStorage).then(|| Self::follow_progress(cx));
        match tab {
            SettingsTab::Account => {
                self.load_accounts(cx);
                self.workspace.update(cx, |page, cx| page.read_devices(cx));
            }
            SettingsTab::DataStorage if latest_snapshot().is_none() && !is_scanning() => trigger_scan(),
            _ => {}
        }
        cx.notify();
    }

    /// Draw the page again and again while messages are read over or files are counted, and once after.
    fn follow_progress(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |view, cx| {
            let mut was_busy = false;
            loop {
                cx.background_executor().timer(CHECK).await;
                let busy = is_syncing() || is_scanning();
                if (busy || was_busy) && view.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
                was_busy = busy;
            }
        })
    }

    /// Open the page with the row called `title` and scroll there.
    fn show_row(&mut self, tab: SettingsTab, title: &'static str, cx: &mut Context<Self>) {
        if self.tab != tab {
            self.show(tab, cx);
        }
        if tab == SettingsTab::DataStorage {
            let place = if title == DRIVE_STORAGE { StoragePlace::Drive } else { StoragePlace::Machine };
            self.show_storage_of(place, cx);
        }
        self.target.set(Some(title));
        cx.notify();
    }

    pub(super) fn field(&self, field: Field) -> Option<&Entity<InputState>> {
        self.fields.iter().find(|(of, _)| *of == field).map(|(_, input)| input)
    }

    /// The address of the proxy was changed by something else.
    pub fn show_proxy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_stored(&[Field::Proxy], window, cx);
    }

    /// Show the stored text of `fields` after something else changed it.
    pub(super) fn show_stored(&mut self, fields: &[Field], window: &mut Window, cx: &mut Context<Self>) {
        let mut stored = self.settings.read(cx).clone();
        for (field, input) in self.fields.iter().filter(|(field, _)| fields.contains(field)) {
            let text = field.of(&mut stored).clone();
            input.update(cx, |input, cx| {
                if input.value() != text.as_str() && !input.is_composing() {
                    input.set_value(text, window, cx);
                }
            });
        }
    }

    /// Change the settings and store them soon.
    pub(super) fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut AppSettings)) {
        self.settings.update(cx, |settings, cx| {
            change(settings);
            cx.notify();
        });
        self.unsaved.mark(self.now(cx));
        self.save_when_due(cx);
    }

    fn now(&self, cx: &Context<Self>) -> f64 {
        cx.background_executor().now().duration_since(self.epoch).as_secs_f64()
    }

    /// Store the changes once no more came for a moment.
    fn save_when_due(&mut self, cx: &mut Context<Self>) {
        self.saving = self.unsaved.delay_until_due(self.now(cx)).map(|delay| {
            cx.spawn(async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs_f64(delay)).await;
                let _ = view.update(cx, |view, cx| view.save(cx));
            })
        });
    }

    /// The PIN of the hidden conversations changed, which locks them.
    pub fn pin_changed(&mut self, cx: &mut Context<Self>) {
        self.unlocked = false;
        cx.notify();
    }

    pub fn lock_form(&self) -> Option<&Entity<PasscodeForm>> {
        self.lock_form.as_ref()
    }

    /// Nothing waits to be stored.
    pub fn is_saved(&self) -> bool {
        !self.unsaved.is_pending()
    }

    /// Take the words still being composed, which the fields do not report before they are finished.
    pub(super) fn take_marked(&mut self, cx: &mut gpui::App) {
        let marked = |input: &Entity<InputState>, cx: &gpui::App| {
            let input = input.read(cx);
            input.is_composing().then(|| input.value().to_string())
        };
        let fields: Vec<_> =
            self.fields.iter().filter_map(|(field, input)| Some((*field, marked(input, cx)?))).collect();
        let replies = self.replies.iter().enumerate();
        let replies: Vec<_> = replies.filter_map(|(at, input)| Some((at, short(&marked(input, cx)?)))).collect();
        let new_reply = marked(&self.new_reply, cx).map(|text| short(&text));
        if fields.is_empty() && replies.is_empty() && new_reply.is_none() {
            return;
        }
        self.settings.update(cx, |settings, cx| {
            for (field, text) in fields {
                *field.of(settings) = text;
            }
            for (at, text) in replies {
                if let Some(reply) = settings.quick_reply_items.get_mut(at) {
                    *reply = text;
                }
            }
            if let Some(text) = new_reply {
                settings.quick_reply_draft = text;
            }
            cx.notify();
        });
        self.unsaved.mark(cx.background_executor().now().duration_since(self.epoch).as_secs_f64());
    }

    /// Store everything before the window closes.
    pub fn finish(&mut self, cx: &mut gpui::App) {
        self.take_marked(cx);
        let typed = &self.settings.read(cx).translate_target;
        let code = language_code(typed);
        if *typed != code {
            self.settings.update(cx, |settings, _| settings.translate_target = code);
            self.unsaved.mark(cx.background_executor().now().duration_since(self.epoch).as_secs_f64());
        }
        self.save(cx);
    }

    /// Store what is not stored yet.
    pub fn save(&mut self, cx: &mut gpui::App) {
        if self.unsaved.take() {
            self.settings.update(cx, |settings, _| settings.save());
        }
    }

    pub(super) fn flip(&mut self, switch: Switch, on: bool, cx: &mut Context<Self>) {
        self.change(cx, |settings| switch.set(on, settings));
        match switch {
            Switch::OutsidePreviews if on => {
                pictures::retry_refused(cx);
                cx.emit(SettingsEvent::PreviewsOn);
            }
            Switch::Animations => cx.emit(SettingsEvent::Look),
            _ => {}
        }
    }

    pub(super) fn pick(&mut self, choice: Choice, option: usize, cx: &mut Context<Self>) {
        self.change(cx, |settings| choice.pick(option, settings));
    }

    pub(super) fn slide(&mut self, slider: Slider, part: f32, _: &mut Window, cx: &mut Context<Self>) {
        let value = slider.value_at(part);
        if (value - slider.value(self.settings.read(cx))).abs() <= f32::EPSILON {
            return;
        }
        self.change(cx, |settings| slider.set(value, settings));
        if matches!(slider, Slider::TextSize | Slider::AnimationSpeed) {
            cx.emit(SettingsEvent::Look);
        }
    }

    pub(super) fn told(&self, text: impl Into<String>, cx: &mut Context<Self>) {
        cx.emit(SettingsEvent::Told(text.into()));
    }

    /// Fields for the ready answers as they are stored.
    pub(super) fn show_replies(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stored = self.settings.read(cx).quick_reply_items.clone();
        let fields = stored.into_iter().enumerate().map(|(index, text)| {
            let input = cx.new(|cx| InputState::new(window, cx).default_value(text));
            let changed = cx.subscribe_in(&input, window, move |view, input, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    keep_short(input, window, cx);
                    let typed = short(&input.read(cx).value());
                    view.change(cx, |settings| {
                        if let Some(reply) = settings.quick_reply_items.get_mut(index) {
                            *reply = typed;
                        }
                    });
                }
            });
            changed.detach();
            input
        });
        self.replies = fields.collect();
        cx.notify();
    }

    pub(super) fn add_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take_marked(cx);
        let typed = self.new_reply.read(cx).value();
        if typed.trim().is_empty() || self.replies.len() >= MAX_QUICK_REPLIES {
            return;
        }
        self.change(cx, |settings| {
            crate::app_core::model::settings_page::add_quick_reply(&typed, settings);
            settings.quick_reply_draft.clear();
        });
        self.new_reply.update(cx, |input, cx| input.set_value("", window, cx));
        self.show_replies(window, cx);
    }

    /// Look for microphones and cameras, and draw again when the list may have changed.
    pub(super) fn look_for_devices(&mut self, again: bool, cx: &mut Context<Self>) {
        if !list_media_devices_nonblocking(again).2 {
            return;
        }
        self.devices = Some(cx.spawn(async move |view, cx| loop {
            cx.background_executor().timer(CHECK).await;
            let searching = list_media_devices_nonblocking(false).2;
            if view.update(cx, |_, cx| cx.notify()).is_err() || !searching {
                break;
            }
        }));
        cx.notify();
    }

    pub(super) fn use_proxy(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.take_marked(cx);
        if !on {
            self.change(cx, |settings| settings.proxy_url.clear());
            self.save(cx);
            self.show_stored(&[Field::Proxy], window, cx);
        }
        let proxy_url = self.settings.read(cx).proxy_url.trim().to_owned();
        send(WorkerCmd::SetProxy { proxy_url });
    }

    fn tab_row(
        &self,
        tab: SettingsTab,
        glyph: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pal = palette(cx);
        let (title, active) = (tab_title(tab), self.tab == tab);
        let ink = if active { pal.text_primary } else { pal.text_secondary };
        let glyph_ink = match (active, pal.is_dark) {
            (true, true) => pal.primary_hover,
            (true, false) => pal.primary,
            _ => pal.text_secondary,
        };
        let bar = div().absolute().left(pt(2.0)).top(pt(8.0)).w(pt(3.0)).h(pt(16.0)).rounded(pt(2.0)).bg(pal.primary);
        Press::new(title, title)
            .toggle(Role::Tab, active)
            .radius(8.0)
            .on_click(Some(Rc::new(cx.listener(move |view, _, _, cx| view.show(tab, cx)))))
            .render(window, cx)
            .w_full()
            .h(pt(32.0))
            .mb(pt(2.0))
            .pl(pt(11.0))
            .gap(pt(11.0))
            .map(|el| if active { el.bg(pal.bg_selected).child(bar) } else { el.hover(|s| s.bg(pal.bg_hover)) })
            .child(icon(glyph, 14.0).text_color(glyph_ink))
            .child(label(title).text_color(ink).when(active, |el| el.strong()))
            .into_any_element()
    }

    /// Rows found by the search, or a line saying that there are none.
    fn found(&self, query: &str, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pal = palette(cx);
        let found = search(query, SEARCH_LIMIT);
        if found.is_empty() {
            let none = div().pt(pt(6.0)).role_text(TextRole::Caption).text_color(pal.text_muted).child(NO_MATCH_TEXT);
            return vec![none.into_any_element()];
        }
        let rows = found.into_iter().enumerate().map(|(index, entry)| {
            let (tab, title) = (entry.tab, entry.label);
            let page = div().role_text(TextRole::Caption).text_color(pal.text_muted).child(tab_title(tab));
            Press::new(("found", index), format!("{title}, {}", tab_title(tab)))
                .radius(8.0)
                .on_click(Some(Rc::new(cx.listener(move |view, _, _, cx| view.show_row(tab, title, cx)))))
                .render(window, cx)
                .flex_col()
                .items_start()
                .justify_center()
                .w_full()
                .h(pt(40.0))
                .mb(pt(2.0))
                .px(pt(10.0))
                .map(|el| if self.tab == tab { el.bg(pal.bg_selected) } else { el.hover(|s| s.bg(pal.bg_hover)) })
                .child(label(title).w_full().truncate())
                .child(page)
                .into_any_element()
        });
        rows.collect()
    }

    fn sidebar(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let thin = pal.border.opacity(0.65);
        let heading = div().flex().flex_none().items_center().h(pt(HEADER)).pl(pt(18.0));
        let heading = heading.border_b(pt(1.0)).border_color(thin).role_text(TextRole::Title).strong().child("Cài đặt");
        let query = self.query.read(cx).value();
        let mut rows = Vec::new();
        if query.trim().is_empty() {
            for (index, group) in TAB_GROUPS.into_iter().enumerate() {
                if index > 0 {
                    rows.push(divider(cx).mt(pt(6.0)).mb(pt(6.0)).mr(pt(8.0)).into_any_element());
                }
                rows.extend(group.iter().map(|(tab, glyph)| self.tab_row(*tab, glyph, window, cx)));
            }
        } else {
            rows = self.found(&query, window, cx);
        }
        let leave = Press::new("settings-logout", "Đăng xuất")
            .tooltip(Some("Đăng xuất khỏi tài khoản Zalo hiện tại".into()))
            .radius(8.0)
            .on_click(Some(Rc::new(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::LogOut)))))
            .render(window, cx)
            .w_full()
            .h(pt(34.0))
            .pl(pt(11.0))
            .gap(pt(11.0))
            .text_color(pal.danger_text)
            .hover(|style| style.bg(soft_tint(&pal, pal.danger)))
            .child(icon(lucide::LOG_OUT, 14.0))
            .child(label("Đăng xuất").strong());
        let list = div().id("settings-tabs").flex().flex_col().flex_1().min_h_0().p(pt(10.0)).overflow_y_scroll();
        let footer = div().flex().flex_none().items_center().h(pt(FOOTER)).px(pt(10.0));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(pt(width))
            .h_full()
            .bg(pal.bg_sidebar)
            .rounded_l(pt(11.0))
            .border_r(pt(1.0))
            .border_color(pal.border)
            .child(heading)
            .child(
                div()
                    .flex_none()
                    .h(pt(43.0))
                    .px(pt(10.0))
                    .pt(pt(7.0))
                    .child(TextField::new(&self.query, SEARCH_HINT).height(28.0).tight()),
            )
            .child(list.children(rows))
            .child(footer.border_t(pt(1.0)).border_color(thin).child(leave))
    }

    fn page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        match self.tab {
            SettingsTab::General => self.general(window, cx),
            SettingsTab::Privacy => self.privacy(window, cx),
            SettingsTab::Appearance => self.appearance(window, cx),
            SettingsTab::Notifications => self.notifications(window, cx),
            SettingsTab::Messages => self.messages(window, cx),
            SettingsTab::Utilities => self.utilities(cx),
            SettingsTab::Account => self.account(window, cx),
            SettingsTab::Sync => self.sync(window, cx),
            SettingsTab::DataStorage => self.storage(window, cx),
            SettingsTab::Backup => self.backup(window, cx),
            SettingsTab::Update => self.update_page(window, cx),
        }
    }
}

/// The part of `typed` that fits in a ready answer.
fn short(typed: &str) -> String {
    typed.chars().take(MAX_QUICK_REPLY_CHARS).collect()
}

fn keep_short(input: &Entity<InputState>, window: &mut Window, cx: &mut Context<SettingsWindow>) {
    let typed = input.read(cx).value();
    if typed.chars().count() > MAX_QUICK_REPLY_CHARS {
        input.update(cx, |input, cx| input.set_value(short(&typed), window, cx));
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.tab == SettingsTab::Sync {
            self.show_backup_key(window, cx);
        }
        let question = match self.tab {
            SettingsTab::Backup => self.restore_question(window, cx),
            SettingsTab::DataStorage => self.month_question(window, cx),
            _ => None,
        };
        let pal = palette(cx);
        let (view_width, view_height) = view_size(window);
        let width = (view_width * 0.90).min(view_width - 16.0).clamp(280.0, 860.0);
        let height = (view_height * 0.88).min(view_height - 16.0).clamp(260.0, 640.0);
        let (side, pad) = if width < 600.0 { (154.0, 14.0) } else { (214.0, 24.0) };
        let inner = (width - side - 1.0 - pad * 2.0 - 12.0).max(220.0);
        self.card = (inner - 32.0).max(180.0);
        let close = Press::new("settings-close", "Đóng")
            .radius(6.0)
            .on_click(Some(Rc::new(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::Closed)))))
            .render(window, cx)
            .justify_center()
            .size(pt(28.0))
            .text_color(pal.text_secondary)
            .hover(|style| style.bg(pal.bg_hover).text_color(pal.text_primary))
            .child(icon(lucide::X, 14.0));
        let title = div().role_text(TextRole::Title).strong().child(page_title(self.tab));
        let header = div().flex().flex_none().items_center().justify_between().h(pt(HEADER)).px(pt(pad));
        let header = header.border_b(pt(1.0)).border_color(pal.border.opacity(0.65)).child(title).child(close);
        let sections = div().flex().flex_col().flex_none().gap(pt(22.0)).w(pt(inner)).children(self.page(window, cx));
        let page = div()
            .id("settings-page")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(pt(pad))
            .pt(pt(16.0))
            .pb(pt(24.0))
            .child(sections);
        let page = div().relative().flex_1().min_h_0().w_full().child(page);
        let content = div().flex().flex_col().flex_1().min_w_0().h_full().child(header);
        let content = content.child(page.child(scrolling::bar(&self.scroll, window, cx)));
        let card = div()
            .flex()
            .w(pt(width))
            .h(pt(height))
            .bg(pal.bg_chat_canvas)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(12.0))
            .shadow(settings_shadow(&pal, window))
            .text_color(pal.text_primary)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.sidebar(side, window, cx))
            .child(content);
        div()
            .id("settings")
            .role(Role::Dialog)
            .aria_label("Cài đặt")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(pal.scrim)
            .occlude()
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::Closed)))
            .child(card)
            .children(question)
            .focus_trap("settings-focus", &self.focus)
    }
}
