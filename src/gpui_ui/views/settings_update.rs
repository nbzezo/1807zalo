//! Newer releases: the page of the settings, the strip over the messages and the two windows with
//! the notes of a release.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, img, point, AnyElement, App, AvailableSpace, Bounds, ClickEvent, Context, Div, Entity,
    InteractiveElement, IntoElement, ParentElement, Pixels, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::backup_work::progress_bar;
use super::chat::STRIP_GAP;
use super::login::LOGO;
use super::settings::{SettingsEvent, SettingsWindow};
use super::settings_backup::buttons;
use super::settings_rows::{body, button, caption, card, label, rows};
use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::desktop::open_external_url;
use crate::app_core::model::updates::{
    ReadyCard, Updates, CHECKED_FIRST, INSTALLS_AFTER, NOTES_NOT_KEPT, NO_CHECKSUM, NO_NOTES, VERSION,
};
use crate::app_core::worker::set_receive_beta_updates;
use crate::gpui_ui::components::button::TextButton;
use crate::gpui_ui::components::detail_pane::Floor;
use crate::gpui_ui::components::floating_window::FloatingWindow;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::live::announce;
use crate::gpui_ui::components::paint;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::components::tooltip;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, popup_shadow, pt, pt_px, soft_stroke, soft_tint, view_edges, view_size, white};
use crate::release_notes::{sections, CachedRelease, NoteItem};
use crate::ui_core::lucide;
use crate::ui_core::title_bar::HEIGHT;
use crate::ui_core::type_scale::{self, TextRole};

const SIDE: f32 = 16.0;

/// Release notes as titled sections of entries: the bold lead on its own line, the rest below it.
/// `room`: more room between their parts, as on the page of the settings.
fn notes(text: &str, room: f32, cx: &App) -> Div {
    let pal = palette(cx);
    let sections = sections(text);
    let list = div().flex().flex_col().w_full();
    if sections.is_empty() {
        return list.child(body(NO_NOTES).text_color(pal.text_secondary));
    }
    let entry = |item: &NoteItem| {
        let lead = item.title.clone().map(|lead| body(lead).strong().text_color(pal.text_primary));
        let ink = if lead.is_some() { pal.text_secondary } else { pal.text_primary };
        let text = (!item.text.is_empty()).then(|| body(item.text.clone()).text_color(ink));
        let words = div().flex().flex_col().flex_1().min_w_0().gap(pt(6.0)).children(lead).children(text);
        let dot = body("•").flex_none().text_color(pal.primary_hover);
        div().flex().items_start().pl(pt(4.0)).gap(pt(12.0)).child(dot).child(words)
    };
    list.children(sections.iter().enumerate().map(|(place, section)| {
        let part = div().flex().flex_col().gap(pt(12.0)).when(place > 0, |el| el.pt(pt(28.0 + room)));
        if section.heading.is_empty() {
            let lines = section.items.iter().map(|item| body(item.text.clone()).text_color(pal.text_secondary));
            return part.gap(pt(6.0)).children(lines);
        }
        let heading = label(section.heading.clone()).strong().text_color(pal.primary_hover);
        let count = label(format!("· {}", section.items.len())).text_color(pal.text_muted);
        part.child(div().flex().gap(pt(8.0)).pb(pt(3.0 + room)).child(heading).child(count))
            .children(section.items.iter().map(entry))
    }))
}

fn page_link(url: &str, open_failed: impl Fn(&mut Window, &mut App) + 'static) -> FormButton {
    let url = url.to_owned();
    FormButton::raised("release-page", "Xem trên GitHub").on_click(move |_, window, cx| {
        if open_external_url(&url).is_err() {
            open_failed(window, cx);
        }
    })
}

/// Told when the page of a release could not be opened.
pub type PageFailed = Rc<dyn Fn(&mut Window, &mut App)>;

/// What the buttons of the window about a new release do.
pub struct UpdateClicks {
    pub install: ClickHandler,
    pub later: ClickHandler,
    pub skip: ClickHandler,
    /// The page of the release could not be opened.
    pub page_failed: PageFailed,
}

/// Window about a new release, over the whole app.
pub fn update_window(updates: &Entity<Updates>, clicks: UpdateClicks, window: &Window, cx: &App) -> Option<AnyElement> {
    let model = updates.read(cx);
    let info = model.newer()?;
    let pal = palette(cx);
    let (width, height) = view_size(window);
    let run =
        |click: ClickHandler| move |event: &ClickEvent, window: &mut Window, cx: &mut App| click(event, window, cx);
    let free = !model.downloading;
    let install = model.install_label().unwrap_or("Cập nhật ngay");
    let install = FormButton::raised("update-install", install).enabled(model.can_install());
    let later = FormButton::raised("update-later", "Để sau").enabled(free);
    let skip = FormButton::raised("update-skip", "Bỏ qua bản này").enabled(free);
    let failed = clicks.page_failed.clone();
    let row = buttons()
        .child(install.on_click(run(clicks.install)))
        .child(later.on_click(run(clicks.later.clone())))
        .child(skip.on_click(run(clicks.skip)))
        .child(page_link(&info.html_url, move |window, cx| failed(window, cx)));
    let lacks = info.expected_sha256.is_none().then(|| body(NO_CHECKSUM));
    let download = model.downloading.then(|| {
        let line = model.download_line().map(body);
        let mark = paint::spinner("update-spinner", paint::SPINNER, pal.text_primary);
        div().flex().flex_col().gap(pt(6.0)).child(mark).children(line).child(body(CHECKED_FIRST))
    });
    let background = model.background_line().map(body);
    let status = (!model.status.is_empty()).then(|| body(model.status.clone()));
    let line = div().h(pt(1.0)).w_full().bg(pal.border);
    let all = div().id("update-notes").w_full().max_h(pt((height - 300.0).max(48.0))).overflow_y_scroll();
    let content = div()
        .flex()
        .flex_col()
        .gap(pt(8.0))
        .child(body(Updates::versions(info)))
        .child(row)
        .children(lacks)
        .children(download)
        .children(background)
        .children(status)
        .child(line)
        .child(div().role_text(TextRole::Title).child("Có gì mới?"))
        .child(all.child(notes(&info.release_notes, 0.0, cx).pb(pt(12.0))));
    let card =
        FloatingWindow::new("update-window", "Đã có phiên bản mới", content, run(clicks.later)).with_bare_title();
    let card = card.as_wide_as((width - 32.0).clamp(120.0, 560.0) - 12.0);
    Some(div().absolute().inset_0().occlude().bg(pal.scrim).child(card).into_any_element())
}

/// Width of the card about a release that is ready, and its distance from the edge of the window and
/// from what is below it.
const CARD_WIDTH: f32 = 340.0;
const CARD_MARGIN: f32 = 16.0;
const CARD_GAP: f32 = 12.0;

/// What the buttons of the card about a release that is ready do.
pub struct CardClicks {
    pub install: ClickHandler,
    pub later: ClickHandler,
    pub notes: ClickHandler,
}

/// Card about a release that is ready to be installed. It takes neither the keys nor the rest of the
/// window.
fn update_card(card: ReadyCard, clicks: CardClicks, window: &Window, cx: &App) -> Div {
    let pal = palette(cx);
    let run =
        |click: ClickHandler| move |event: &ClickEvent, window: &mut Window, cx: &mut App| click(event, window, cx);
    let title = div().role_text(TextRole::Title).text_color(pal.text_primary).child(card.title.clone());
    let failed = (!card.error.is_empty()).then(|| label(card.error).text_color(pal.danger_text));
    let foot = if card.installing {
        div().flex().pt(pt(4.0)).child(paint::spinner("ready-spinner", paint::SPINNER, pal.primary))
    } else {
        let notes = TextButton::new("ready-notes", None, "Xem có gì mới").on_click(run(clicks.notes));
        let later = FormButton::filled("ready-later", "Để sau").role(TextRole::Label).height(30.0);
        let install = FormButton::primary("ready-install", card.install, true).role(TextRole::Label).height(30.0);
        let right = div().flex().justify_end().gap(pt(8.0));
        let right = right.child(later.on_click(run(clicks.later))).child(install.on_click(run(clicks.install)));
        div().flex().flex_col().gap(pt(10.0)).child(div().flex().child(notes)).child(right)
    };
    div()
        .relative()
        .flex()
        .flex_col()
        .gap(pt(8.0))
        .w(pt(CARD_WIDTH.min((view_size(window).0 - 2.0 * CARD_MARGIN).max(160.0))))
        .p(pt(15.0))
        .occlude()
        .bg(pal.bg_elevated)
        .border(pt(1.0))
        .border_color(pal.border)
        .rounded(pt(12.0))
        .shadow(popup_shadow(&pal, window))
        .child(announce("ready-news", card.title, false))
        .child(title)
        .child(body(card.text).text_color(pal.text_secondary))
        .children(failed)
        .child(foot)
}

/// [`update_card`] at the bottom right, above what `floor` knows of by the time the card is laid out. `taken` gets how much of the window's lower edge it takes.
pub(in crate::gpui_ui) fn placed_card(
    card: ReadyCard,
    clicks: CardClicks,
    floor: Option<Floor>,
    taken: Rc<Cell<f32>>,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let card = update_card(card, clicks, window, cx);
    let place = move |_: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
        let mut card = card.into_any_element();
        let size = card.layout_as_root(AvailableSpace::min_size(), window, cx);
        let (_, _, right, bottom) = view_edges(window);
        let gap = floor.as_ref().map_or(0.0, Floor::gap);
        let (right, bottom) = (pt_px(right - gap - CARD_MARGIN, window), pt_px(bottom, window));
        let above = floor.and_then(|floor| floor.top()).map(|top| top - pt_px(CARD_GAP, window));
        let foot = above.unwrap_or(bottom - pt_px(gap + CARD_MARGIN, window));
        let top = (foot - size.height).max(pt_px(HEIGHT, window));
        card.prepaint_at(point(right - size.width, top), window, cx);
        let takes = (bottom - top) / pt_px(1.0, window);
        if (taken.replace(takes) - takes).abs() > 0.5 {
            window.on_next_frame(|window, _| window.refresh());
        }
        card
    };
    canvas(place, |_, mut card, window, cx| card.paint(window, cx)).absolute().size_0()
}

/// Window with the notes of the running release.
pub fn notes_window(
    release: Option<&CachedRelease>,
    close: ClickHandler,
    page_failed: PageFailed,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let (width, height) = view_size(window);
    let shut = close.clone();
    let shut = FormButton::raised("notes-close", "Đóng").on_click(move |event, window, cx| shut(event, window, cx));
    let list = div().id("release-notes").w_full().max_h(pt((height - 180.0).max(48.0))).overflow_y_scroll();
    let list = match release {
        Some(release) => {
            let page = page_link(&release.url, move |window, cx| page_failed(window, cx));
            list.child(notes(&release.body, 0.0, cx).pb(pt(4.0))).child(div().flex().pt(pt(8.0)).child(page))
        }
        None => list.child(body(NOTES_NOT_KEPT)),
    };
    let content = div().flex().flex_col().gap(pt(8.0)).child(div().flex().child(shut)).child(list);
    let title = format!("Có gì mới trong phiên bản {VERSION}");
    let card = FloatingWindow::new("notes-window", title, content, move |event, window, cx| close(event, window, cx));
    card.as_wide_as((width - 32.0).clamp(120.0, 560.0) - 12.0).into_any_element()
}

impl Workspace {
    pub fn updates(&self) -> &Entity<Updates> {
        &self.updates
    }

    /// Strip over the messages about a new release.
    pub(super) fn update_strip(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let updates = self.updates.read(cx);
        let text = updates.banner(self.settings.read(cx))?;
        let info = updates.newer()?;
        let (version, about) = (info.latest_version.clone(), info.release_notes.trim().to_owned());
        let may_install = !updates.is_busy() && updates.has_file();
        let pal = palette(cx);
        let ink = pal.accent_online;
        let words = label(text).text_color(ink).truncate().id("update-strip");
        let words = match about.as_str() {
            "" => words,
            about => tooltip::attach(words, "update-strip".into(), about.to_owned().into(), window, cx),
        };
        let install = may_install.then(|| {
            let install = Self::on_click(cx, |_, _, cx| cx.emit(WorkspaceEvent::InstallUpdate));
            let name = format!("⬇ Cập nhật v{version}");
            let button = Press::new("strip-install", name.clone()).radius(5.0).on_click(Some(install));
            let button = button.render(window, cx).px(pt(10.0)).h(pt(28.0)).bg(ink).text_color(white());
            button.role_text(TextRole::Label).whitespace_nowrap().child(name)
        });
        let updates = self.updates.clone();
        let more = FormButton::raised("strip-more", "Chi tiết").small().on_click(move |_, _, cx| {
            updates.update(cx, |updates, cx| {
                updates.show(false);
                cx.notify();
            });
        });
        let updates = self.updates.clone();
        const HIDE: &str = "Ẩn thanh thông báo cập nhật";
        let hide: ClickHandler = Rc::new(move |_, _, cx| {
            updates.update(cx, |updates, cx| {
                updates.banner_hidden = true;
                cx.notify();
            });
        });
        let hide = Press::new("strip-hide", HIDE).tooltip(Some(HIDE.into())).radius(8.0).on_click(Some(hide));
        let hide = hide.render(window, cx).justify_center().size(pt(18.0)).child(icon(lucide::X, 13.0));
        let strip = div().flex().flex_none().items_center().gap(pt(8.0)).w_full().px(pt(13.0)).py(pt(5.0));
        let strip = strip.mt(pt(STRIP_GAP)).bg(ink.opacity(0.14)).border(pt(1.0)).border_color(ink);
        Some(strip.child(words.flex_1().min_w_0()).children(install).child(more).child(hide))
    }
}

impl SettingsWindow {
    pub(super) fn update_page(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let version = self.version(window, cx);
        let beta = self.settings.read(cx).receive_beta_updates;
        let auto = self.settings.read(cx).auto_download_updates;
        let flip = |view: &mut Self, on: bool, _: &mut Window, cx: &mut Context<Self>| {
            view.change(cx, |settings| settings.auto_download_updates = on);
            let settings = view.settings.clone();
            view.updates(cx).update(cx, |updates, cx| {
                updates.auto_changed(settings.read(cx));
                cx.notify();
            });
        };
        let auto_about = "Tải sẵn bản mới trong nền. Ứng dụng chỉ cài khi bạn bấm Cập nhật và mở lại";
        let auto = self.toggle_row("Tự động cập nhật", Some(auto_about), auto, flip, cx);
        let title = "Nhận bản cập nhật thử nghiệm";
        let about = "Bao gồm các bản dựng thử nghiệm trước khi phát hành chính thức";
        let flip = |view: &mut Self, on: bool, _: &mut Window, cx: &mut Context<Self>| {
            view.change(cx, |settings| settings.receive_beta_updates = on);
            set_receive_beta_updates(on);
            view.on_updates(cx, Updates::channel_changed);
        };
        let beta = self.toggle_row(title, Some(about), beta, flip, cx);
        let channel = rows([auto.into_any_element(), beta.into_any_element()], cx);
        let sections =
            [self.section("Phiên bản ứng dụng", None, version, cx), self.section("Kênh cập nhật", None, channel, cx)];
        sections.map(IntoElement::into_any_element).into()
    }

    pub(super) fn updates(&self, cx: &App) -> Entity<Updates> {
        self.workspace.read(cx).updates().clone()
    }

    fn on_updates(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Updates)) {
        self.updates(cx).update(cx, |updates, cx| {
            change(updates);
            cx.notify();
        });
    }

    /// The running version, a newer one, and what can be done about it.
    fn version(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let updates = self.updates(cx);
        let updates = updates.read(cx);
        let newer = updates.newer().is_some();
        let (summary, info) = (updates.summary(), updates.info.clone());
        let (checking, downloading) = (updates.checking, updates.is_busy());
        let (ready, background) = (updates.install_label(), updates.background_line());
        let install = newer && updates.has_file();
        let (download, failure) = (updates.download(), updates.failure().map(str::to_owned));

        let chip = div().flex().items_center().h(pt(29.0)).px(pt(6.0)).rounded(pt(6.0)).border(pt(1.0));
        let chip = chip.border_color(soft_stroke(&pal, pal.primary)).bg(soft_tint(&pal, pal.primary));
        let chip = chip.child(label(format!("v{VERSION}")).text_color(pal.primary_hover));
        let name = div().role_text(TextRole::Title).child("1807zalo");
        let name = div().flex().items_center().gap(pt(8.0)).child(name).child(chip);
        let ink = if newer { pal.accent_online } else { pal.text_secondary };
        let summary = label(summary).text_color(ink);
        let words = div().flex().flex_col().flex_1().min_w_0().gap(pt(8.0)).child(name).child(summary);
        let logo = img(LOGO.clone()).flex_none().size(pt(44.0));
        let head = div().flex().items_start().gap(pt(16.0)).child(logo).child(words);

        let main = match &info {
            Some(info) if install => {
                let text = match (background, ready) {
                    (Some(text), _) => text,
                    _ if downloading => "Đang cập nhật…".to_owned(),
                    (None, Some(text)) => text.to_owned(),
                    (None, None) => format!("Cập nhật v{}", info.latest_version),
                };
                let button = FormButton::solid("page-install", text, pal.accent_online).enabled(!downloading);
                let button = button
                    .role(TextRole::Label)
                    .height(30.0)
                    .when(!downloading && ready.is_none(), |button| button.letter(lucide::DOWNLOAD))
                    .when(updates.downloading, |button| button.width(132.0));
                button.on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::InstallUpdate)))
            }
            _ => {
                let text = if checking { "Đang kiểm tra…" } else { "Kiểm tra cập nhật" };
                let button = button("page-check", text).enabled(!checking && !downloading).width(146.0);
                let button = button.when(!checking, |button| button.letter(lucide::REFRESH));
                button.on_click(cx.listener(|view, _, _, cx| view.on_updates(cx, |updates| updates.check(false))))
            }
        };
        let about = button("page-notes", format!("Có gì mới ở v{VERSION}"))
            .letter(lucide::SPARKLES)
            .tooltip("Xem ghi chú phát hành của phiên bản đang dùng")
            .on_click(cx.listener(|view, _, _, cx| view.on_updates(cx, |updates| updates.notes_open = true)));
        let download = download.map(|(done, text)| {
            let mark = paint::spinner("page-spinner", paint::SPINNER, pal.primary);
            let line = div().flex().items_center().gap(pt(12.0)).child(mark).child(label(text));
            let bar = progress_bar(done, cx);
            let after = caption(INSTALLS_AFTER, cx);
            div().flex().flex_col().pt(pt(24.0)).gap(pt(10.0)).child(line.pb(pt(4.0))).child(bar).child(after)
        });
        let failure = failure.map(|why| label(why).text_color(pal.danger).pt(pt(16.0)));
        let edge = if newer { pal.accent_online } else { pal.border };
        let card = card(cx).px(pt(SIDE - 1.0)).border_color(edge).child(head);
        let card = card.child(buttons().pt(pt(16.0)).child(main).child(about)).children(download).children(failure);
        let Some(info) = info else { return card };

        let failed = cx.listener(|_, error: &String, _, cx| cx.emit(SettingsEvent::Failed(format!("Lỗi: {error}"))));
        let url = info.html_url.clone();
        let open: ClickHandler = Rc::new(move |_, window, cx| {
            if let Err(error) = open_external_url(&url) {
                failed(&error, window, cx);
            }
        });
        const LINK: &str = "Chi tiết bản phát hành";
        let size = type_scale::size(TextRole::Label);
        let link = Press::new("page-link", LINK).role(gpui::accesskit::Role::Link).on_click(Some(open));
        let link = link.render(window, cx).gap(pt(size * 0.3)).role_text(TextRole::Label);
        let link = link.text_color(pal.primary_hover).child(LINK).child(icon(lucide::EXTERNAL_LINK, size));
        let published = (!info.published_at.is_empty()).then(|| format!("Phát hành: {}", info.published_at));
        let published = div().child(caption(SharedString::from(published.unwrap_or_default()), cx));
        let foot = div().flex().items_center().justify_between().pt(pt(30.0)).pb(pt(8.0)).child(published).child(link);
        let line = div().h(pt(1.0)).mt(pt(20.0)).mb(pt(15.0)).bg(pal.border);
        let title = div().role_text(TextRole::Title).pb(pt(22.0)).child(Updates::notes_title(&info));
        card.child(line).child(title).child(notes(&info.release_notes, 4.0, cx)).child(foot)
    }
}
