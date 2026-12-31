//! "Thông tin cá nhân": what others see of the account, and "Đổi ảnh đại diện".

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, img, AnyElement, App, AppContext, Context, Div, DragMoveEvent, ElementId, Empty, Entity, EventEmitter,
    FocusHandle, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Point, Render, RenderImage,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState};

use super::chat_tools::{ToolAnswer, Waiting};
use super::form_parts::{about, buttons, chips, field_name, named_field, room_for};
use super::message_windows::WindowClosed;
use super::shared_cards::{fault_line, trouble_notice};
use super::workspace::Workspace;
use crate::app_core::attachments::pick_single_image;
use crate::app_core::model::fetched::Fetched;
use crate::app_core::model::own_details::{DetailsForm, NAME_REFUSED, NO_NETWORK_SAVE};
use crate::app_core::textures::thumb_cache_key;
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::button::Button;
use crate::gpui_ui::components::chip::Chip;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::floating_window::FloatingWindow;
use crate::gpui_ui::components::notice::{Notice, Tone};
use crate::gpui_ui::components::paint::{spinner, SPINNER};
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::components::slider::Slider;
use crate::gpui_ui::pictures::{drawable, picture, Shown};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px, view_size};
use crate::own_profile::{cut_picture, open_picture, Crop, Gender, UsedPicture};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;
use crate::zalo_tools::{ToolDone, ToolJob, Trouble};

const WIDTH: f32 = 420.0;
const FACE: f32 = 64.0;
/// Side of the square the new picture is placed in.
const STAGE: f32 = 260.0;
const USED: f32 = 48.0;
/// Longest side of the picture on screen; what is sent is cut out of the file itself.
const PREVIEW: u32 = 1400;
const BAD_PICTURE: &str = "Không đọc được ảnh này. Hãy chọn ảnh JPG hoặc PNG khác.";

/// Dragged picture.
struct Pull;

impl Render for Pull {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// A picture file that was chosen.
struct Chosen {
    whole: Arc<image::DynamicImage>,
    shown: Arc<RenderImage>,
}

impl Chosen {
    fn size(&self) -> (u32, u32) {
        (self.whole.width(), self.whole.height())
    }
}

#[derive(Default)]
struct PictureChange {
    chosen: Option<Chosen>,
    crop: Crop,
    /// Where the pointer was when the picture was last moved.
    pulled_from: Option<Point<Pixels>>,
    used: Fetched<Vec<UsedPicture>>,
    /// The picked one of [`Self::used`].
    again: Option<UsedPicture>,
    /// A file dialog is open, or its file is being read.
    is_picking: bool,
    /// The picture is being cut out.
    is_cutting: bool,
    error: Option<&'static str>,
}

enum Job {
    Read(Waiting),
    Save(Waiting),
    Used(Waiting),
    Picture(Waiting),
}

impl Job {
    fn waiting(&self) -> &Waiting {
        match self {
            Self::Read(waiting) | Self::Save(waiting) | Self::Used(waiting) | Self::Picture(waiting) => waiting,
        }
    }
}

struct Fields {
    name: Entity<InputState>,
    bio: Entity<InputState>,
    birthday: Entity<InputState>,
    _typed: [Subscription; 3],
}

pub struct OwnProfileWindow {
    workspace: Entity<Workspace>,
    form: Fetched<DetailsForm>,
    fields: Option<Fields>,
    fault: Option<&'static str>,
    trouble: Option<Trouble>,
    /// The page that changes the picture, while it is open.
    picture: Option<PictureChange>,
    jobs: Vec<Job>,
    focus: FocusHandle,
    _answers: Subscription,
}

impl EventEmitter<WindowClosed> for OwnProfileWindow {}

impl OwnProfileWindow {
    /// Takes the focus.
    pub fn new(workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let answers = cx.subscribe_in(&workspace, window, |view, _, answer: &ToolAnswer, window, cx| {
            view.answered(answer, window, cx);
        });
        let mut own = Self {
            workspace,
            form: Fetched::default(),
            fields: None,
            fault: None,
            trouble: None,
            picture: None,
            jobs: Vec::new(),
            focus,
            _answers: answers,
        };
        own.read(cx);
        own
    }

    pub fn form(&self) -> Option<&DetailsForm> {
        self.form.known()
    }

    /// The boxes of the name, the introduction and the day of birth, once they are known.
    pub fn boxes(&self) -> Option<[Entity<InputState>; 3]> {
        self.fields.as_ref().map(|fields| [fields.name.clone(), fields.bio.clone(), fields.birthday.clone()])
    }

    pub fn changes_picture(&self) -> bool {
        self.picture.is_some()
    }

    /// What the window says did not work.
    pub fn trouble(&self) -> Option<&str> {
        self.trouble.as_ref().map(|trouble| trouble.text.as_str()).or(self.fault)
    }

    fn ask(&mut self, job: ToolJob, told: Option<&'static str>, cx: &mut Context<Self>) -> Option<Waiting> {
        self.workspace.update(cx, |page, cx| page.ask_tool(job, told, cx))
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        self.form.start();
        match self.ask(ToolJob::ReadProfile, None, cx) {
            Some(waiting) => self.jobs.push(Job::Read(waiting)),
            None => self.form.answered(Err("Chưa gửi được yêu cầu.".to_owned())),
        }
        cx.notify();
    }

    fn is_saving(&self) -> bool {
        self.jobs.iter().any(|job| matches!(job, Job::Save(_)))
    }

    fn is_sending_picture(&self) -> bool {
        self.jobs.iter().any(|job| matches!(job, Job::Picture(_)))
    }

    fn answered(&mut self, answer: &ToolAnswer, window: &mut Window, cx: &mut Context<Self>) {
        let Some(place) = self.jobs.iter().position(|job| job.waiting().is_for(answer)) else { return };
        let job = self.jobs.swap_remove(place);
        match (job, &answer.result) {
            (Job::Read(_), Ok(ToolDone::Profile(details))) => {
                let form = DetailsForm::of(details.clone());
                self.show_fields(&form, window, cx);
                self.form.answered(Ok(form));
            }
            (Job::Read(_), Err(trouble)) => self.form.answered(Err(trouble.text.clone())),
            (Job::Save(_), Ok(_)) => cx.emit(WindowClosed),
            (Job::Save(_), Err(trouble)) => {
                let renames = self.form().is_some_and(DetailsForm::renames);
                let text = match (trouble.is_refused, renames) {
                    (true, true) => format!("{NAME_REFUSED} {}", trouble.text),
                    (true, false) => trouble.text.clone(),
                    (false, _) => NO_NETWORK_SAVE.to_owned(),
                };
                self.trouble = Some(Trouble { text, ..trouble.clone() });
            }
            (Job::Used(_), result) => {
                let read = match result {
                    Ok(ToolDone::Pictures(all)) => Ok(all.clone()),
                    Ok(_) => Ok(Vec::new()),
                    Err(trouble) => Err(trouble.text.clone()),
                };
                self.picture.iter_mut().for_each(|change| change.used.answered(read.clone()));
            }
            (Job::Picture(_), Ok(_)) => self.picture = None,
            (Job::Picture(_), Err(trouble)) => self.trouble = Some(trouble.clone()),
            (Job::Read(_), Ok(_)) => self.form.answered(Err("Không đọc được thông tin.".to_owned())),
        }
        cx.notify();
    }

    fn show_fields(&mut self, form: &DetailsForm, window: &mut Window, cx: &mut Context<Self>) {
        type Set = fn(&mut DetailsForm, String);
        let mut field = |text: &str, hint: &'static str, set: Set| {
            let state = cx.new(|cx| {
                let mut state = InputState::new(window, cx).placeholder(hint);
                state.set_value(text.to_owned(), window, cx);
                state
            });
            let typed = cx.subscribe(&state, move |view, field, event, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = field.read(cx).value().to_string();
                    view.change(|form| set(form, text), cx);
                }
            });
            (state, typed)
        };
        let (name, named) = field(&form.now.name, "Tên mọi người thấy trên Zalo", |form, text| form.now.name = text);
        let (bio, told) = field(&form.now.bio, "Vài chữ về bạn", |form, text| form.now.bio = text);
        let (birthday, born) = field(&form.birthday, "Ví dụ: 25/12/1990", |form, text| form.birthday = text);
        self.fields = Some(Fields { name, bio, birthday, _typed: [named, told, born] });
    }

    pub fn change(&mut self, change: impl FnOnce(&mut DetailsForm), cx: &mut Context<Self>) {
        if let Some(form) = self.form.known_mut() {
            change(form);
        }
        self.fault = None;
        self.trouble = None;
        cx.notify();
    }

    /// "Lưu thay đổi".
    pub fn save(&mut self, cx: &mut Context<Self>) {
        if self.is_saving() {
            return;
        }
        let Some(form) = self.form.known() else { return };
        match form.changes(chrono::Local::now().date_naive()) {
            Err(fault) => self.fault = Some(fault),
            Ok(now) => {
                let job = ToolJob::SaveProfile { before: form.before.clone(), now };
                self.trouble = None;
                if let Some(waiting) = self.ask(job, Some("Đã lưu thông tin cá nhân"), cx) {
                    self.jobs.push(Job::Save(waiting));
                }
            }
        }
        cx.notify();
    }

    /// "Đổi ảnh đại diện".
    pub fn change_picture(&mut self, cx: &mut Context<Self>) {
        let mut change = PictureChange::default();
        change.used.start();
        match self.ask(ToolJob::ListPictures, None, cx) {
            Some(waiting) => self.jobs.push(Job::Used(waiting)),
            None => return,
        }
        self.trouble = None;
        self.picture = Some(change);
        cx.notify();
    }

    fn pick_file(&mut self, cx: &mut Context<Self>) {
        let Some(change) = self.picture.as_mut().filter(|change| !change.is_picking) else { return };
        change.is_picking = true;
        change.error = None;
        let read = cx.background_spawn(async { pick_single_image().map(|path| read_picture(&path)) });
        cx.spawn(async move |view, cx| {
            let read = read.await;
            let _ = view.update(cx, |view, cx| view.picture_read(read, cx));
        })
        .detach();
        cx.notify();
    }

    /// Place the picture in the file `path`.
    pub fn take_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let read = Some(read_picture(&path));
        self.picture_read(read, cx);
    }

    fn picture_read(&mut self, read: Option<Option<Chosen>>, cx: &mut Context<Self>) {
        let Some(change) = &mut self.picture else { return };
        change.is_picking = false;
        match read {
            None => {}
            Some(None) => change.error = Some(BAD_PICTURE),
            Some(Some(chosen)) => {
                change.chosen = Some(chosen);
                change.crop = Crop::default();
                change.again = None;
                change.error = None;
            }
        }
        self.trouble = None;
        cx.notify();
    }

    fn zoom(&mut self, part: f32, cx: &mut Context<Self>) {
        if let Some(change) = &mut self.picture {
            if let Some(chosen) = &change.chosen {
                let zoom = 1.0 + part * (Crop::MOST - 1.0);
                change.crop = Crop { zoom, ..change.crop }.inside(chosen.size());
            }
        }
        cx.notify();
    }

    fn pull(&mut self, to: Point<Pixels>, side: Pixels, cx: &mut Context<Self>) {
        let Some(change) = &mut self.picture else { return };
        let (Some(chosen), Some(from)) = (&change.chosen, change.pulled_from.replace(to)) else { return };
        let by = to - from;
        change.crop = change.crop.pulled(chosen.size(), f32::from(side), (f32::from(by.x), f32::from(by.y)));
        cx.notify();
    }

    /// "Dùng ảnh này".
    pub fn use_picture(&mut self, cx: &mut Context<Self>) {
        if self.is_sending_picture() {
            return;
        }
        let Some(change) = self.picture.as_mut().filter(|change| !change.is_cutting) else { return };
        if let Some(again) = &change.again {
            let job = ToolJob::ReusePicture(again.id.clone());
            return self.send_picture(job, cx);
        }
        let Some(chosen) = &change.chosen else { return };
        let (whole, crop) = (chosen.whole.clone(), change.crop);
        change.is_cutting = true;
        let cut = cx.background_spawn(async move { cut_picture(&whole, crop) });
        cx.spawn(async move |view, cx| {
            let cut = cut.await;
            let _ = view.update(cx, |view, cx| {
                let Some(change) = &mut view.picture else { return };
                change.is_cutting = false;
                match cut {
                    Ok(jpeg) => view.send_picture(ToolJob::SendPicture(Arc::new(jpeg)), cx),
                    Err(_) => change.error = Some(BAD_PICTURE),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn send_picture(&mut self, job: ToolJob, cx: &mut Context<Self>) {
        self.trouble = None;
        if let Some(waiting) = self.ask(job, Some("Đã đổi ảnh đại diện"), cx) {
            self.jobs.push(Job::Picture(waiting));
        }
        cx.notify();
    }

    fn details(&self, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        if let Some(error) = self.form.error() {
            let again = Button::secondary("own-again", "Thử lại");
            let again = again.on_click(cx.listener(|view, _, _, cx| view.read(cx)));
            return Notice::new("own-error", Tone::Danger, error.to_owned()).action(again).into_any_element();
        }
        let (Some(form), Some(fields)) = (self.form.known(), &self.fields) else {
            let wait = div().flex().items_center().gap(pt(8.0)).py(pt(18.0)).role_text(TextRole::Body);
            let wait = wait.text_color(pal.text_secondary).child(Spin);
            return wait.child("Đang tải thông tin…").into_any_element();
        };
        let account = self.workspace.read(cx).account().clone();
        let change = Button::accent("own-picture", "Đổi ảnh đại diện").glyph(lucide::IMAGE_PLUS);
        let change = change.on_click(cx.listener(|view, _, _, cx| view.change_picture(cx)));
        let face = div()
            .flex()
            .items_center()
            .gap(pt(12.0))
            .child(photo(&account.name, false, account.avatar.as_deref(), FACE, cx).flex_none())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(pt(5.0))
                    .child(change)
                    .child(about("Mọi người trên Zalo đều thấy ảnh này.", cx)),
            );
        let bio = named_field("Giới thiệu", TextField::new(&fields.bio, "Giới thiệu"), cx);
        let is_open = !form.before.is_business;
        let name = is_open.then(|| named_field("Tên Zalo", TextField::new(&fields.name, "Tên Zalo"), cx));
        let more = is_open.then(|| {
            let glyph = icon(lucide::CALENDAR, 14.0).text_color(pal.text_muted);
            let birthday = TextField::new(&fields.birthday, "Ngày sinh").suffix(glyph);
            let genders = Gender::ALL.map(|gender| {
                let id = ElementId::NamedInteger("own-gender".into(), gender as u64);
                let pick = cx.listener(move |view, _, _, cx| view.change(|form| form.now.gender = Some(gender), cx));
                Chip::new(id, gender.label(), form.now.gender == Some(gender)).on_click(pick)
            });
            div()
                .flex()
                .flex_wrap()
                .gap(pt(14.0))
                .child(div().w(pt(180.0)).child(named_field("Ngày sinh", birthday, cx)))
                .child(named_field("Giới tính", chips(genders), cx))
        });
        let business = (!is_open).then(|| {
            about("Đây là tài khoản kinh doanh. Tên, ngày sinh và giới tính đổi trong ứng dụng Zalo trên điện thoại.", cx)
        });
        let is_saving = self.is_saving();
        let cancel = Button::secondary("own-close", "Hủy").on_click(cx.listener(|_, _, _, cx| cx.emit(WindowClosed)));
        let save = Button::primary("own-save", if is_saving { "Đang lưu…" } else { "Lưu thay đổi" });
        let save = save.enabled(form.is_changed() && !is_saving);
        let save = save.on_click(cx.listener(|view, _, _, cx| view.save(cx)));
        div()
            .flex()
            .flex_col()
            .gap(pt(12.0))
            .child(face)
            .children(name)
            .child(bio)
            .children(more)
            .children(business)
            .children(self.fault.map(|fault| fault_line(fault, cx)))
            .children(self.trouble.as_ref().map(trouble_notice))
            .child(buttons([cancel, save]))
            .into_any_element()
    }

    /// The square with the picture, whose corners outside the circle are darker.
    fn stage(&self, change: &PictureChange, side: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let square = div().relative().flex_none().size(pt(side)).overflow_hidden().rounded(pt(10.0)).bg(pal.bg_input);
        let outer = side * std::f32::consts::SQRT_2 + 2.0;
        let out = (outer - side) / 2.0;
        let ring = div()
            .absolute()
            .left(pt(-out))
            .top(pt(-out))
            .size(pt(outer))
            .rounded(pt(outer / 2.0))
            .border(pt(out))
            .border_color(pal.bg_elevated.opacity(0.72));
        if let Some(again) = &change.again {
            let shown = picture(thumb_cache_key(&again.small), &again.small, cx);
            let face = match shown {
                Shown::Ready(image) => img(image).size_full().into_any_element(),
                _ => div().size_full().into_any_element(),
            };
            return square.child(face).child(ring).into_any_element();
        }
        let Some(chosen) = &change.chosen else {
            let account = self.workspace.read(cx).account().clone();
            let now = photo(&account.name, false, account.avatar.as_deref(), side, cx);
            return div().flex_none().child(now).into_any_element();
        };
        let ((left, top), (width, height)) = change.crop.placed(chosen.size(), side);
        let whole = img(chosen.shown.clone()).absolute().left(pt(left)).top(pt(top)).w(pt(width)).h(pt(height));
        let side_px = pt_px(side, window);
        let press = cx.listener(|view, event: &gpui::MouseDownEvent, _, _| {
            view.picture.iter_mut().for_each(|change| change.pulled_from = Some(event.position));
        });
        let pull = cx.listener(move |view, event: &DragMoveEvent<Pull>, _, cx| {
            view.pull(event.event.position, side_px, cx);
        });
        square
            .id("own-stage")
            .cursor_move()
            .on_mouse_down(MouseButton::Left, press)
            .on_drag(Pull, |_, _, _, cx| cx.new(|_| Pull))
            .on_drag_move(pull)
            .child(whole)
            .child(ring)
            .into_any_element()
    }

    fn used(&self, change: &PictureChange, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let pal = palette(cx);
        let all = change.used.known().cloned().unwrap_or_default();
        let line = |text: &str, cx: &App| div().child(about(SharedString::from(text.to_owned()), cx));
        let content = if let Some(error) = change.used.error() {
            line(error, cx)
        } else if change.used.is_reading() {
            line("Đang tải…", cx)
        } else if all.is_empty() {
            return None;
        } else {
            let faces: Vec<_> = all
                .iter()
                .map(|used| {
                    let on = change.again.as_ref() == Some(used);
                    let pick = used.clone();
                    let pick = cx.listener(move |view, _, _, cx| {
                        view.picture.iter_mut().for_each(|change| change.again = Some(pick.clone()));
                        view.trouble = None;
                        cx.notify();
                    });
                    let face = photo("", false, Some(&used.small), USED, cx);
                    Press::new(ElementId::Name(format!("used-{}", used.id).into()), "Ảnh đã dùng")
                        .toggle(Role::RadioButton, on)
                        .radius(USED / 2.0 + 3.0)
                        .on_click(Some(Rc::new(pick)))
                        .render(window, cx)
                        .flex_none()
                        .p(pt(1.0))
                        .border(pt(2.0))
                        .border_color(if on { pal.primary } else { pal.border })
                        .when(!on, |el| el.hover(|style| style.border_color(pal.primary)))
                        .child(face)
                })
                .collect();
            let faces = div().flex().flex_wrap().gap(pt(7.0)).children(faces);
            div().child(div().id("own-used").max_h(pt(118.0)).overflow_y_scroll().child(faces))
        };
        Some(div().w_full().flex().flex_col().gap(pt(6.0)).child(field_name("Ảnh đã dùng", cx)).child(content))
    }

    fn picture_page(&self, change: &PictureChange, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let view = view_size(window);
        let side = STAGE.min(view.0 - 110.0).min((view.1 - 370.0).max(140.0));
        let pal = palette(cx);
        let places = change.again.is_none() && change.chosen.is_some();
        let slider = places.then(|| {
            let own = cx.entity();
            let part = (change.crop.zoom - 1.0) / (Crop::MOST - 1.0);
            let zoom = move |part: f32, _: &mut Window, cx: &mut App| own.update(cx, |view, cx| view.zoom(part, cx));
            let name = div().role_text(TextRole::Label).text_color(pal.text_secondary).child("Thu phóng");
            let row = div().flex().items_center().gap(pt(10.0)).child(name);
            row.child(Slider::new("own-zoom", "Thu phóng", part, zoom).room(side - 80.0))
        });
        let hint = places.then(|| about("Kéo ảnh để chọn phần hiện trong vòng tròn", cx));
        let is_sending = self.is_sending_picture() || change.is_cutting;
        let ready = change.again.is_some() || change.chosen.is_some();
        let back = Button::secondary("picture-back", "Quay lại").enabled(!is_sending);
        let back = back.on_click(cx.listener(|view, _, _, cx| {
            view.picture = None;
            view.trouble = None;
            cx.notify();
        }));
        let other = if change.chosen.is_some() { "Chọn ảnh khác" } else { "Chọn ảnh" };
        let pick = Button::secondary("picture-pick", other).enabled(!is_sending && !change.is_picking);
        let pick = pick.on_click(cx.listener(|view, _, _, cx| view.pick_file(cx)));
        let take = Button::primary("picture-use", if is_sending { "Đang gửi ảnh…" } else { "Dùng ảnh này" });
        let take = take.enabled(ready && !is_sending).on_click(cx.listener(|view, _, _, cx| view.use_picture(cx)));
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(pt(10.0))
            .child(self.stage(change, side, window, cx))
            .children(slider)
            .children(hint)
            .children(self.used(change, window, cx))
            .children(change.error.map(|error| fault_line(error, cx)))
            .children(self.trouble.as_ref().map(|trouble| div().w_full().child(trouble_notice(trouble))))
            .child(buttons([back, pick, take]).w_full())
    }
}

/// The picture in the file `path`, if it is one.
fn read_picture(path: &std::path::Path) -> Option<Chosen> {
    let whole = open_picture(path).ok()?;
    let is_large = whole.width().max(whole.height()) > PREVIEW;
    let small = if is_large { whole.thumbnail(PREVIEW, PREVIEW) } else { whole.clone() };
    Some(Chosen { shown: drawable(small.into_rgba8()), whole: Arc::new(whole) })
}

/// A turning circle in the main color.
#[derive(IntoElement)]
struct Spin;

impl gpui::RenderOnce for Spin {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        spinner("own-profile-busy", SPINNER, palette(cx).primary)
    }
}

impl Render for OwnProfileWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = room_for(WIDTH, window);
        let (title, content) = match &self.picture {
            Some(change) => ("Đổi ảnh đại diện", self.picture_page(change, window, cx).into_any_element()),
            None => ("Thông tin cá nhân", self.details(cx)),
        };
        let close = cx.listener(|_, _, _, cx| cx.emit(WindowClosed));
        FloatingWindow::new("own-profile-window", title, div().child(content), close)
            .for_form(width)
            .track_focus(&self.focus)
    }
}
