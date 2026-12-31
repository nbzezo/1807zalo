//! What can be done with a message: its right-click menu and the bar beside it.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, deferred, div, img, AnyElement, App, Bounds, ClipboardItem, Context, Div, Hitbox, HitboxBehavior,
    InteractiveElement, IntoElement, MouseMoveEvent, ParentElement, Pixels, Point, Stateful, Styled, Window,
};

use super::chat::send;
use super::message_media::MediaAsk;
use super::message_ops::MessageAsk;
use super::selected_text::SelectsText;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::desktop::open_external_url;
use crate::app_core::model::print_work::PrintAsk;
use crate::app_core::model::videos::LINK_COPIED;
use crate::app_core::textures::backup_media_scope;
use crate::app_core::worker::{send_command, WorkerCmd};
use crate::chat::{ChatMessage, CLEAR_REACTION_CODE};
use crate::chat_motion::{menu_moving, menu_slide, reaction_motion};
use crate::gpui_ui::components::context_menu::{menu_popup, Close, MenuLook, MenuRow, SubMenu};
use crate::gpui_ui::components::menu::MenuItem;
use crate::gpui_ui::components::popup::menu_has_focus;
use crate::gpui_ui::components::press::{is_drag, ClickHandler, Press};
use crate::gpui_ui::files::FileAsk;
use crate::gpui_ui::pictures;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{hover_bar_shadow, palette, pt, pt_px, reaction_picker_shadow};
use crate::location::{format_coords, google_maps_url};
use crate::outgoing::is_unconfirmed;
use crate::ui_core::document_viewer::{Document, DocumentView};
use crate::ui_core::hover_bar::{has_hover_bar, Area, Bubble, HoverBar, BAR_BUTTON, BAR_GAP, BAR_PAD, PICKER_PAD};
use crate::ui_core::lucide;
use crate::ui_core::map_viewer::{sharer, MapView};
use crate::ui_core::message_menu::{
    answers_double_click, has_reactions, menu_entries, menu_width, photo_name, MenuChoice, MenuEntry, MenuFacts,
    MenuRows, MenuTone, AUTO_SOURCE, MORE_REACTIONS, REACTION_LIST, TRANSLATE_SOURCES,
};
use crate::ui_core::photo_viewer::{photos_of, GalleryPhoto};
use crate::ui_core::type_scale::TextRole;

/// Tells a message apart from the other ones on screen.
pub(super) type MessageId = (String, i64);

pub(super) fn message_id(msg: &ChatMessage) -> MessageId {
    (msg.id.clone(), msg.ts)
}

/// A place on screen where the pointer can do something with a message.
struct Spot {
    id: MessageId,
    area: Bounds<Pixels>,
    outgoing: bool,
    has_bar: bool,
    answers: bool,
}

/// The actions of the messages on screen.
#[derive(Clone, Default)]
pub(super) struct Actions {
    spots: Rc<RefCell<Vec<Spot>>>,
    /// Where the bar and its reactions cover the messages.
    floats: Rc<RefCell<Vec<Hitbox>>>,
    bar: Option<HoverBar<MessageId>>,
    /// The message whose menu is open.
    pub menu_of: Option<MessageId>,
    /// When it opened, on the clock of the list.
    opened: f64,
    /// Where the main button was pressed.
    pressed: Point<Pixels>,
}

impl Actions {
    /// Marks the element it is in as `msg`. `photos` were sent as one album; one of them alone has
    /// a menu only.
    pub fn mark(&self, msg: &ChatMessage, photos: usize, has_card: bool) -> Option<AnyElement> {
        if is_unconfirmed(msg) {
            return None;
        }
        let (id, outgoing, spots) = (message_id(msg), msg.is_outgoing, self.spots.clone());
        let (has_bar, answers) = (has_hover_bar(msg, photos), photos < 2 && answers_double_click(msg, has_card));
        let place = canvas(
            move |area, _, _| spots.borrow_mut().push(Spot { id, area, outgoing, has_bar, answers }),
            |_, (), _, _| (),
        );
        Some(place.absolute().inset_0().into_any_element())
    }

    fn at(&self, position: Point<Pixels>, wanted: impl Fn(&Spot) -> bool) -> Option<MessageId> {
        let spots = self.spots.borrow();
        spots.iter().find(|spot| wanted(spot) && spot.area.contains(&position)).map(|spot| spot.id.clone())
    }
}

pub(super) fn area_of(bounds: Bounds<Pixels>, unit: Pixels) -> Area {
    let (from, to) = (bounds.origin, bounds.bottom_right());
    Area { left: from.x / unit, top: from.y / unit, right: to.x / unit, bottom: to.y / unit }
}

/// What a row of the menu does.
type Run = Box<dyn Fn(&mut Workspace, &ChatMessage, &mut Context<Workspace>)>;

impl Workspace {
    /// The list of messages with what the pointer can do to them. `list` fills the area.
    pub(super) fn with_actions(&mut self, area: Div, window: &mut Window, cx: &mut Context<Self>) -> Div {
        self.chat.actions.spots.borrow_mut().clear();
        self.chat.actions.floats.borrow_mut().clear();
        // Its message is gone, or another conversation was opened.
        let known = self.chat.actions.menu_of.as_ref().is_some_and(|id| self.message_with(id).is_some());
        if self.message_menu.read(cx).is_open() && !known {
            self.message_menu.update(cx, |menu, cx| menu.close(window, cx));
        }
        let view = cx.weak_entity();
        let watch = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, messages, window, cx| {
                let _ = view.update(cx, |view, cx| view.watch_texts(&messages, window, cx));
                // The messages may have moved under a pointer at rest.
                let (moved, still) = (messages.clone(), view.clone());
                window.defer(cx, move |window, cx| {
                    let _ = still.update(cx, |view, cx| {
                        view.follow_pointer(&moved, window, cx);
                    });
                });
                window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                    if phase.bubble() {
                        let _ = view.update(cx, |view, cx| view.follow_pointer(&messages, window, cx));
                    }
                });
            },
        );
        area.capture_any_mouse_down(
            cx.listener(|view, event: &gpui::MouseDownEvent, _, _| view.chat.actions.pressed = event.position),
        )
        .on_mouse_down(
            gpui::MouseButton::Right,
            cx.listener(|view, event: &gpui::MouseDownEvent, window, cx| view.open_menu(event.position, window, cx)),
        )
        .on_mouse_up(
            gpui::MouseButton::Left,
            cx.listener(|view, event: &gpui::MouseUpEvent, window, cx| {
                if event.modifiers.secondary(cx) || event.modifiers.control {
                    // Not after dragging something here.
                    let moved = event.position - view.chat.actions.pressed;
                    if !is_drag(moved, window) {
                        view.open_menu(event.position, window, cx);
                    }
                    return;
                }
                let answers =
                    event.click_count == 2 && !view.is_picking() && view.settings.read(cx).double_click_to_reply;
                let spot = view.chat.actions.at(event.position, |spot| answers && spot.answers);
                if let Some(message) = spot.and_then(|id| view.message_with(&id).cloned()) {
                    view.reply_to(message, cx);
                }
            }),
        )
        .child(watch.absolute().inset_0())
        .children(self.message_menu(window, cx))
        .children(self.hover_bar(window, cx))
    }

    /// Show the bar of the message under the pointer. `messages`: where they are.
    fn follow_pointer(&mut self, messages: &Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        let (at, unit) = (window.mouse_position(), pt_px(1.0, window));
        let over = |hitbox: &Hitbox| hitbox.is_hovered_at(at, window);
        let reached = window.is_window_hovered()
            && !menu_has_focus(window)
            && !self.is_picking()
            && !self.message_menu.read(cx).is_open()
            && (over(messages) || self.chat.actions.floats.borrow().iter().any(over));
        let bar = reached.then(|| {
            let spots = self.chat.actions.spots.borrow();
            let bubbles = spots.iter().filter(|spot| spot.has_bar).map(|spot| Bubble {
                key: spot.id.clone(),
                area: area_of(spot.area, unit),
                outgoing: spot.outgoing,
            });
            let (bubbles, pointer): (Vec<_>, _) = (bubbles.collect(), (at.x / unit, at.y / unit));
            HoverBar::follow(self.chat.actions.bar.as_ref(), pointer, area_of(messages.bounds, unit), &bubbles)
        });
        let bar = bar.flatten();
        if self.chat.actions.bar != bar {
            self.chat.actions.bar = bar;
            cx.notify();
        }
    }

    /// Open the menu of the message at `position`.
    fn open_menu(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.chat.actions.at(position, |_| true).filter(|_| !self.is_picking()) {
            // The menu keeps the focus it takes.
            window.prevent_default();
            cx.stop_propagation();
            self.open_menu_of(id, position, window, cx);
        }
    }

    fn open_menu_of(&mut self, id: MessageId, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.chat.actions.menu_of = Some(id);
        self.chat.actions.opened = self.chat.time(cx.background_executor().now());
        self.chat.actions.bar = None;
        self.message_menu.update(cx, |menu, cx| menu.open(at, window, cx));
        cx.notify();
    }

    pub fn message_menu_is_open(&self, cx: &App) -> bool {
        self.message_menu.read(cx).is_open()
    }

    fn message_with(&self, id: &MessageId) -> Option<&ChatMessage> {
        self.data.selected()?.messages.iter().find(|msg| msg.id == id.0 && msg.ts == id.1)
    }

    fn message_menu(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let state = self.message_menu.clone();
        if !state.read(cx).is_open() {
            return None;
        }
        let id = self.chat.actions.menu_of.as_ref()?;
        let msg = self.message_with(id)?;
        let thread_id = &self.data.selected()?.id;
        let facts = MenuFacts {
            now_ms: crate::login::unix_now() * 1000,
            note_open: self.note_is_open(),
            translating: self.translations.is_waiting(thread_id, &msg.id),
            uploadable: self.file_marks().is_uploadable(&msg.id),
            on_drive: self.file_marks().is_on_drive(&msg.id),
            kept: self.file_marks().kept_here(&msg.id),
        };
        let entries = menu_entries(msg, facts);
        let age = self.chat.time(cx.background_executor().now()) - self.chat.actions.opened;
        let scale = self.motion(cx).secs(1.0);
        if menu_moving(REACTION_LIST.len(), age, scale) {
            window.request_animation_frame();
        }
        let width = menu_width(msg);
        let (view, id, clears) = (cx.entity(), id.clone(), has_reactions(msg));
        let rows = move |entries, close: &Close, window: &mut Window, cx: &mut App| {
            // Runs a choice after the menu closed.
            let pick = |run: Run| -> ClickHandler {
                let (view, close, id) = (view.clone(), close.clone(), id.clone());
                Rc::new(move |_, window, cx| {
                    close(window, cx);
                    view.update(cx, |view, cx| {
                        if let Some(msg) = view.message_with(&id).cloned() {
                            run(view, &msg, cx);
                        }
                    });
                })
            };
            menu_rows(entries, clears, (age, scale), &pick, window, cx)
        };
        let height = MenuRows::count(&entries).outer_height();
        let look = MenuLook::Message { height, slide: menu_slide(age, scale) };
        let rows = move |close: &Close, window: &mut Window, cx: &mut App| rows(entries, close, window, cx);
        menu_popup(&state, look, width, rows, window, cx)
    }

    /// Do what the user picked for `msg`.
    fn choose(&mut self, choice: &MenuChoice, msg: &ChatMessage, cx: &mut Context<Self>) {
        match choice {
            MenuChoice::CopyText => cx.write_to_clipboard(ClipboardItem::new_string(msg.text.clone())),
            MenuChoice::CopyVideoLink(url) => {
                cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                cx.emit(WorkspaceEvent::Told(LINK_COPIED.to_owned()));
            }
            MenuChoice::CopyImage { url, fallback_url } => {
                self.copy_picture(url.clone(), fallback_url.clone(), cx);
            }
            MenuChoice::ShowMap => {
                let name = self.data.selected().map(|thread| thread.name.clone()).unwrap_or_default();
                if let Some(place) = msg.resolved_location() {
                    self.open_map(MapView::new(&place, sharer(&self.as_saved(msg), &name), &msg.time), cx);
                }
            }
            MenuChoice::OpenGoogleMaps => {
                if let Some(place) = msg.resolved_location() {
                    let _ = open_external_url(&google_maps_url(place.lat, place.lon));
                }
            }
            MenuChoice::CopyCoords => {
                if let Some(place) = msg.resolved_location() {
                    cx.write_to_clipboard(ClipboardItem::new_string(format_coords(place.lat, place.lon)));
                }
            }
            MenuChoice::Reply => self.reply_to(msg.clone(), cx),
            MenuChoice::Edit => self.edit(msg, cx),
            MenuChoice::HideTranslation => self.show_translation(msg, None, cx),
            MenuChoice::Translating => {}
            MenuChoice::Translate => self.translate(msg, AUTO_SOURCE, cx),
            MenuChoice::ClearReaction => self.react(msg, CLEAR_REACTION_CODE),
            MenuChoice::Forward => self.share(msg, cx),
            MenuChoice::TogglePin => self.toggle_message_pin(msg, cx),
            MenuChoice::ToggleStar => self.toggle_star(msg, cx),
            MenuChoice::StartMultiSelect => self.start_picking(msg, cx),
            MenuChoice::ShowEditHistory => {
                let (msg_id, text) = (msg.id.clone(), msg.text.clone());
                cx.emit(WorkspaceEvent::AskMessage(MessageAsk::History { msg_id, text }));
            }
            MenuChoice::Recall => self.recall(msg, cx),
            MenuChoice::DeleteForMe => self.delete_for_me(msg),
            MenuChoice::ShowPhoto => {
                if let Some(photo) = GalleryPhoto::of(msg) {
                    self.look_at(GalleryPhoto { title: photo_name(msg), ..photo }, cx);
                }
            }
            MenuChoice::SaveMedia { url, file_name } => {
                self.file_asked(FileAsk::Save { url: url.clone(), file_name: file_name.clone() }, cx);
            }
            MenuChoice::SaveFileAs { url, file_name } => {
                self.file_asked(FileAsk::SaveAs { url: url.clone(), file_name: file_name.clone() }, cx);
            }
            MenuChoice::RevealFile { url, file_name, is_media } => {
                let (url, file_name, msg_id) = (url.clone(), file_name.clone(), msg.id.clone());
                self.file_asked(FileAsk::Reveal { url, msg_id, file_name, is_media: *is_media }, cx);
            }
            MenuChoice::PlayVoice { url, file_name } => {
                let (url, file_name, msg_id) = (url.clone(), file_name.clone(), msg.id.clone());
                self.file_asked(FileAsk::Play { url, file_name, msg_id }, cx);
            }
            MenuChoice::CreateTask(kind) => self.make_task_of(msg, *kind, cx),
            MenuChoice::Remind => self.ask_reminder(msg, cx),
            MenuChoice::ScheduleReminder => self.schedule_about(msg, cx),
            MenuChoice::AddToNote => self.add_message_to_note(msg, cx),
            MenuChoice::QuoteToNote => self.quote_message(msg, cx),
            MenuChoice::Print { url, fallback_url, title } => {
                let (url, fallback_url, title) = (url.clone(), fallback_url.clone(), title.clone());
                cx.emit(WorkspaceEvent::Print(PrintAsk { url, fallback_url, title }));
            }
            MenuChoice::UploadToDrive => self.upload_file_of(msg, cx),
            MenuChoice::FetchAndKeep => self.fetch_and_keep(msg, cx),
            MenuChoice::KeepOnMachine(keep) => self.keep_file(msg, *keep, cx),
        }
    }

    /// Do what a click on a photo or file asks for.
    pub(super) fn media_asked(&mut self, ask: MediaAsk, cx: &mut Context<Self>) {
        match ask {
            MediaAsk::Look(photo) => self.look_at(photo, cx),
            MediaAsk::Print(ask) => cx.emit(WorkspaceEvent::Print(ask)),
            MediaAsk::Map(view) => self.open_map(*view, cx),
            MediaAsk::File(ask) => self.file_asked(ask, cx),
            MediaAsk::Preview { msg_id, url, file_name } => {
                if let Some(told) = self.previews.ask(msg_id, url, file_name, send_command) {
                    cx.emit(WorkspaceEvent::Told(told));
                }
                self.previews_changed(cx);
            }
            MediaAsk::Document { msg_id, file_name } => {
                if let Some(document) = self.previews.open(msg_id, file_name) {
                    let view = self.previews.view(&document);
                    cx.emit(WorkspaceEvent::ShowDocument(document.into(), view));
                }
            }
            MediaAsk::Stored { msg_id, url, file_name } => self.open_stored(url, file_name, msg_id, cx),
            MediaAsk::PictureAgain { key, url } => self.ask_picture_again(key, url, cx),
            MediaAsk::Drive(action) => self.act_on_files(action, cx),
        }
    }

    fn previews_changed(&mut self, cx: &mut Context<Self>) {
        self.chat.changed();
        cx.notify();
    }

    /// The preview of a document came.
    pub fn document_came(
        &mut self,
        msg_id: String,
        text: &str,
        pages: Vec<Box<[u8]>>,
        first_page: Option<image::RgbaImage>,
        cx: &mut Context<Self>,
    ) {
        let dropped = self.previews.came(msg_id, text, pages, first_page, pictures::drawable);
        dropped.into_iter().for_each(|picture| cx.drop_image(picture, None));
        self.previews_changed(cx);
    }

    pub fn document_refused(&mut self, msg_id: String, why: String, cx: &mut Context<Self>) {
        self.previews.refused(msg_id, why);
        self.previews_changed(cx);
    }

    /// How `document` was looked at last.
    pub fn document_view(&self, document: &Document) -> DocumentView {
        self.previews.view(document)
    }

    /// Give back the memory of the previews before the screen closes.
    pub fn forget_documents(&mut self, cx: &mut Context<Self>) {
        self.previews.clear().into_iter().for_each(|picture| cx.drop_image(picture, None));
    }

    pub(super) fn file_asked(&mut self, ask: FileAsk, cx: &mut Context<Self>) {
        let origin = self.stamp();
        self.files.update(cx, |files, cx| files.ask(ask, origin, cx));
    }

    /// Show `photo` large, among the other photos of the open conversation if it is one of them.
    pub(super) fn look_at(&mut self, photo: GalleryPhoto, cx: &mut Context<Self>) {
        let photos = self.data.selected().map(|thread| photos_of(&thread.messages)).unwrap_or_default();
        let at = photos.iter().position(|other| other.tex_key == photo.tex_key);
        let photos = if at.is_some() { photos } else { vec![photo.clone()] };
        let at = at.unwrap_or(0);
        // The words are those of the place that was clicked.
        let photos =
            photos.into_iter().enumerate().map(|(place, other)| if place == at { photo.clone() } else { other });
        cx.emit(WorkspaceEvent::ShowPhoto(photos.collect(), at));
    }

    pub(super) fn copy_picture(&mut self, url: String, fallback_url: Option<String>, cx: &mut Context<Self>) {
        cx.emit(WorkspaceEvent::Told("⏳ Đang sao chép ảnh…".to_owned()));
        send(WorkerCmd::CopyImageToClipboard { url, fallback_url, backup_scope: backup_media_scope() });
    }

    fn show_translation(&mut self, msg: &ChatMessage, text: Option<String>, cx: &mut Context<Self>) {
        let at = self.data.selected_thread_index;
        let messages = self.data.threads.get_mut(at).map(|thread| thread.messages.iter_mut());
        if let Some(msg) = messages.and_then(|mut all| all.find(|other| other.id == msg.id && other.ts == msg.ts)) {
            msg.translation = text;
        }
        self.chat.changed();
        cx.notify();
    }

    fn translate(&mut self, msg: &ChatMessage, source: &str, cx: &mut Context<Self>) {
        let Some(thread) = self.data.selected() else { return };
        let target = &self.settings.read(cx).translate_target;
        let told = match self.translations.ask(&thread.id, msg, source, target) {
            Some(command) => {
                send(command);
                "🌐 Đang dịch…"
            }
            None => "⏳ Đang dịch tin này…",
        };
        cx.emit(WorkspaceEvent::Told(told.to_owned()));
        cx.notify();
    }

    /// The answer to a translation came.
    pub fn translated(
        &mut self,
        message: (&str, &str),
        generation: u64,
        result: Result<String, String>,
        cx: &mut Context<Self>,
    ) {
        let (text, failed) = result.map_or_else(|why| (None, Some(why)), |text| (Some(text), None));
        if self.translations.answered(&mut self.data.threads, message, generation, text) {
            if let Some(why) = failed {
                cx.emit(WorkspaceEvent::Told(why));
            }
            self.chat.changed();
            cx.notify();
        }
    }

    /// Quick actions beside the message under the pointer.
    fn hover_bar(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let bar = self.chat.actions.bar.as_ref()?;
        let msg = self.message_with(&bar.bubble.key)?;
        let pal = palette(cx);
        let unit = pt_px(1.0, window);
        let view = area_of(self.chat.view(), unit);
        let place = bar.place(view);
        let round = |button: Stateful<Div>| button.size(pt(BAR_BUTTON)).justify_center();
        let quiet = |button: Stateful<Div>| {
            let button = round(button).text_color(pal.text_secondary);
            button.hover(|style| style.bg(pal.bg_hover).text_color(pal.text_primary))
        };
        let reacted = |reaction: &'static str| {
            let msg = msg.clone();
            Self::on_click(cx, move |view, _, _| view.react(&msg, reaction))
        };
        let heart = Press::new("bar-heart", "Thả tim").on_click(Some(reacted("❤️"))).render(window, cx);
        let heart = round(heart).group("bar-heart").when(bar.picker.is_some(), |el| el.bg(pal.bg_hover)).children(
            pictures::reaction("❤️", cx)
                .map(|picture| img(picture).size(pt(14.0)).group_hover("bar-heart", |style| style.size(pt(16.0)))),
        );
        let action = |id: &'static str, hint: &'static str, glyph, act, window: &mut Window, cx: &mut Context<Self>| {
            let button = Press::new(id, hint).tooltip(Some(hint.into())).on_click(Some(act));
            quiet(button.render(window, cx)).child(icon(glyph, 13.5).top_0())
        };
        let answered = msg.clone();
        let answer = Self::on_click(cx, move |view, _, cx| view.reply_to(answered.clone(), cx));
        let reply = action("bar-reply", "Trả lời", lucide::QUOTE, answer, window, cx);
        let shared = msg.clone();
        let share = Self::on_click(cx, move |view, _, cx| view.share(&shared, cx));
        let forward = action("bar-forward", "Chia sẻ", lucide::FORWARD, share, window, cx);
        // The menu opens below the button.
        let corner = (place.left + BAR_PAD.0 + 3.0 * (BAR_BUTTON + BAR_GAP), place.top + BAR_PAD.1 + BAR_BUTTON);
        let corner = gpui::point(corner.0 * unit, corner.1 * unit);
        let id = message_id(msg);
        let more = Self::on_click(cx, move |view, window, cx| view.open_menu_of(id.clone(), corner, window, cx));
        let more = Press::new("bar-more", "Thêm tùy chọn").tooltip(Some("Thêm tùy chọn".into())).on_click(Some(more));
        let dots = (0..3).map(|_| div().size(pt(2.8)).rounded(pt(1.4)).bg(pal.text_secondary));
        let dots = dots.map(|dot| dot.group_hover("bar-more", |style| style.bg(pal.text_primary)));
        let more = quiet(more.render(window, cx)).group("bar-more").gap(pt(1.4)).children(dots);
        // The buttons need a little less than the room kept for them.
        let place = Area { right: place.left + 4.0 * BAR_BUTTON + 3.0 * BAR_GAP + 2.0 * BAR_PAD.0, ..place };
        let buttons = self
            .float(place, view)
            .flex()
            .items_center()
            .px(pt(BAR_PAD.0 - 1.0))
            .gap(pt(BAR_GAP))
            .bg(pal.bg_popover)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(8.0))
            .shadow(hover_bar_shadow(&pal, window))
            .children([heart, reply, forward, more]);
        let picker = self.reaction_picker(bar, msg, view, window, cx);
        Some(div().absolute().top_0().left_0().child(deferred(div().child(buttons).children(picker))))
    }

    /// Something over the messages at `place` that keeps the bar while the pointer is on it.
    fn float(&self, place: Area, view: Area) -> Div {
        let floats = self.chat.actions.floats.clone();
        let keep = canvas(
            move |bounds, window, _| {
                let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
                floats.borrow_mut().push(hitbox);
            },
            |_, (), _, _| (),
        );
        div()
            .absolute()
            .left(pt(place.left - view.left))
            .top(pt(place.top - view.top))
            .w(pt(place.width()))
            .h(pt(place.height()))
            .occlude()
            .child(keep.absolute().inset_0())
    }

    /// Reactions offered while the pointer rests on the heart.
    fn reaction_picker(
        &self,
        bar: &HoverBar<MessageId>,
        msg: &ChatMessage,
        view: Area,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let (place, expanded) = (bar.picker_place(view)?, bar.picker?);
        let pal = palette(cx);
        let react = |reaction: &'static str, cx: &Context<Self>| {
            let msg = msg.clone();
            Self::on_click(cx, move |view, _, _| view.react(&msg, reaction))
        };
        let cell = |id: usize, name: &'static str, area: Area, click, window: &mut Window, cx: &mut Context<Self>| {
            let button = Press::new(("picker", id), name).tooltip(Some(name.into())).on_click(Some(click));
            let button = button.radius(area.height() * 0.5).render(window, cx).absolute();
            button
                .left(pt(area.left - place.area.left - 1.0))
                .top(pt(area.top - place.area.top - 1.0))
                .w(pt(area.width()))
                .h(pt(area.height()))
                .justify_center()
                .role_text(TextRole::Heading)
                .hover(|style| style.bg(pal.bg_hover))
        };
        let quick: Vec<_> = REACTION_LIST
            .into_iter()
            .enumerate()
            .map(|(at, (emoji, key, name))| {
                let cell = cell(at, name, place.quick_cell(at), react(emoji, cx), window, cx).group(key);
                match pictures::reaction(emoji, cx) {
                    Some(picture) => {
                        cell.child(img(picture).size(pt(26.0)).group_hover(key, |style| style.size(pt(31.0))))
                    }
                    None => cell.child(emoji),
                }
            })
            .collect();
        let toggle = Self::on_click(cx, |view, _, cx| {
            if let Some(expanded) = view.chat.actions.bar.as_mut().and_then(|bar| bar.picker.as_mut()) {
                *expanded = !*expanded;
            }
            cx.notify();
        });
        let last = REACTION_LIST.len();
        let (name, glyph) = if expanded { ("Thu gọn", lucide::MINUS) } else { ("Thêm cảm xúc", lucide::PLUS) };
        let knob = div().size(pt(24.0)).rounded(pt(12.0)).flex().items_center().justify_center().bg(pal.bg_hover);
        let knob = knob.text_color(pal.text_secondary).child(icon(glyph, 14.0).top_0());
        let plus = cell(last, name, place.quick_cell(last), toggle, window, cx).child(knob);
        let more = MORE_REACTIONS.into_iter().enumerate().filter(|_| expanded);
        let more: Vec<_> = more
            .map(|(at, (emoji, name))| {
                cell(last + 1 + at, name, place.more_cell(at), react(emoji, cx), window, cx).child(emoji)
            })
            .collect();
        let line = expanded.then(|| {
            let line = div().absolute().left(pt(PICKER_PAD.0)).right(pt(PICKER_PAD.0)).h(pt(1.0)).bg(pal.border);
            line.top(pt(place.divider() - place.area.top - 1.5))
        });
        let card = self.float(place.area, view).bg(pal.bg_popover).border(pt(1.0)).border_color(pal.border);
        let card = card.rounded(pt(if expanded { 16.0 } else { 22.0 })).shadow(reaction_picker_shadow(&pal, window));
        Some(card.children(line).children(quick).child(plus).children(more))
    }
}

/// The reactions and the rows below them. `(age, scale)`: how the menu enters.
fn menu_rows(
    entries: Vec<MenuEntry>,
    clears: bool,
    (age, scale): (f64, f32),
    pick: &dyn Fn(Run) -> ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> Vec<MenuRow> {
    let pal = palette(cx);
    let react = |reaction: &'static str| pick(Box::new(move |view, msg, _| view.react(msg, reaction)));
    let reactions: Vec<_> = REACTION_LIST
        .into_iter()
        .enumerate()
        .map(|(at, (emoji, _, name))| {
            let enters = reaction_motion(at, age, scale);
            let button = Press::new(("menu-reaction", at), name).tooltip(Some(name.into())).radius(4.0);
            let button =
                button.on_click(Some(react(emoji))).render(window, cx).px(pt(10.0)).py(pt(6.0)).opacity(enters.opacity);
            let button = button.top(pt(enters.rise)).hover(|style| style.bg(pal.bg_hover));
            match pictures::reaction(emoji, cx) {
                Some(picture) => button.child(img(picture).size(pt(18.0))),
                None => button.role_text(TextRole::Title).child(emoji),
            }
        })
        .collect();
    let clear = clears.then(|| {
        const NAME: &str = "Bỏ thả cảm xúc";
        let button = Press::new("menu-unreact", NAME).tooltip(Some(NAME.into())).radius(4.0);
        let button = button.on_click(Some(react(CLEAR_REACTION_CODE))).render(window, cx).px(pt(10.0)).py(pt(6.0));
        button.text_color(pal.text_muted).hover(|style| style.bg(pal.bg_hover)).child(icon(lucide::X, 13.0).top_0())
    });
    let top = div().flex().items_center().gap(pt(4.0)).children(reactions).children(clear);
    let mut rows: Vec<MenuRow> = vec![top.into()];
    let mut group = None;
    for (at, entry) in entries.into_iter().enumerate() {
        if group != Some(entry.group) {
            group = Some(entry.group);
            let line = div().w_full().h(pt(1.0)).bg(pal.border);
            rows.push(div().flex().items_center().h(pt(6.0)).child(line).into());
        }
        let color = match entry.tone {
            MenuTone::Plain => pal.text_primary,
            MenuTone::Muted => pal.text_muted,
            MenuTone::Warning => pal.warning,
            MenuTone::Danger => pal.danger_text,
        };
        let choice = entry.choice;
        let waits = choice == MenuChoice::Translating;
        let translates = choice == MenuChoice::Translate;
        let click = pick(Box::new(move |view, msg, cx| view.choose(&choice, msg, cx)));
        if translates {
            let sources = TRANSLATE_SOURCES.into_iter().map(|(code, name)| {
                let click = pick(Box::new(move |view, msg, cx| view.translate(msg, code, cx)));
                let item = MenuItem::message(code, name, color);
                item.on_click(move |event, window, cx| click(event, window, cx)).into_any_element()
            });
            let title = div().role_text(TextRole::Caption).text_color(pal.text_muted).child("Dịch từ ngôn ngữ");
            rows.push(MenuRow::Nested(SubMenu {
                glyph: entry.glyph,
                text: entry.label.into(),
                width: 150.0,
                rows: std::iter::once(title.into_any_element()).chain(sources).collect(),
                on_click: Some(click),
            }));
            continue;
        }
        let item = MenuItem::message(("menu-message", at), entry.label, color).icon(entry.glyph).enabled(!waits);
        rows.push(item.on_click(move |event, window, cx| click(event, window, cx)).into());
    }
    rows
}
