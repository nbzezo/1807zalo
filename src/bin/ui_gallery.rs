//! Every shared GPUI control on one page, with sample data only: no session, no network.
//!
//! `ui_gallery [dark|light] [zoom] [dialog]`; the page has buttons for the same choices.
//! `ui_gallery [dark|light] [zoom] note|long-note` shows the block editor of a note instead.

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    div, px, size, AnyElement, App, AppContext, Bounds, Context, Div, Entity, FocusHandle, InteractiveElement,
    IntoElement, ParentElement, Render, RenderImage, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window, WindowBounds,
    WindowOptions,
};
use gpui_component::input::InputState;
use gpui_component::Root;

use zalo_rust::gpui_ui::components::avatar::{avatar, count_pill};
use zalo_rust::gpui_ui::components::bubble::{bubble, bubble_palette};
use zalo_rust::gpui_ui::components::button::{Button, IconButton, TextButton};
use zalo_rust::gpui_ui::components::chip::{Badge, Chip};
use zalo_rust::gpui_ui::components::context_menu::{context_menu, MenuRow, SubMenu};
use zalo_rust::gpui_ui::components::dialog::Dialog;
use zalo_rust::gpui_ui::components::field::TextField;
use zalo_rust::gpui_ui::components::menu::{menu_divider, MenuItem, NavItem, NavMark};
use zalo_rust::gpui_ui::components::notice::{empty_state, progress_bar, section_header, Notice, Tone};
use zalo_rust::gpui_ui::components::poll_card::{PollCard, PollViewer};
use zalo_rust::gpui_ui::components::popup::popover;
use zalo_rust::gpui_ui::components::segmented::Segmented;
use zalo_rust::gpui_ui::components::select::Select;
use zalo_rust::gpui_ui::components::tile::{AddFileTile, FileTile};
use zalo_rust::gpui_ui::components::toast::{ToastButton, ToastCard};
use zalo_rust::gpui_ui::components::toggle::Toggle;
use zalo_rust::gpui_ui::text::TextRoleExt;
use zalo_rust::gpui_ui::theme::{self, palette, pt, Palette};
use zalo_rust::gpui_ui::views::note_blocks::{NoteBlocks, NoteBlocksEvent};
use zalo_rust::note_blocks::{from_legacy, BlockKind, NoteBlock};
use zalo_rust::personal_notes::{MessageSource, NoteColor};
use zalo_rust::poll::{PollDetail, PollOption};
use zalo_rust::ui_core::appearance::ConversationDensity;
use zalo_rust::ui_core::lucide;
use zalo_rust::ui_core::note_block_edit::BlockEdit;
use zalo_rust::ui_core::poll_card::{PollCardAction, PollCardState};
use zalo_rust::ui_core::toast::ToastKind;
use zalo_rust::ui_core::type_scale::TextRole;

const ZOOMS: [f32; 3] = [0.85, 1.0, 1.3];

struct Gallery {
    dark: bool,
    zoom: f32,
    switch: bool,
    checked: bool,
    view: usize,
    chosen: usize,
    dialog: bool,
    dialog_focus: FocusHandle,
    /// Holds the focus while no control has it, so that Tab works from the start.
    page_focus: FocusHandle,
    empty: Entity<InputState>,
    filled: Entity<InputState>,
    search: Entity<InputState>,
    poll: Rc<PollCardState>,
}

fn sample_poll() -> PollDetail {
    let option = |id: i64, content: &str, voters: &[&str]| PollOption {
        id,
        content: content.into(),
        votes: voters.len() as i64,
        voted: voters.contains(&"1"),
        voters: voters.iter().map(|uid| (*uid).to_owned()).collect(),
    };
    PollDetail {
        question: "Cuối tuần này đi đâu?".into(),
        allow_multi_choices: true,
        options: vec![
            option(1, "Đà Lạt", &["1", "2", "3", "4"]),
            option(2, "Vũng Tàu", &["2"]),
            option(3, "Ở nhà ngủ", &[]),
        ],
        ..PollDetail::default()
    }
}

/// One sample under its caption, in a cell of fixed size so that no sample moves the others.
fn sample(pal: &Palette, title: &'static str, (width, height): (f32, f32), content: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .items_start()
        .w(pt(width))
        .h(pt(height))
        .max_w_full()
        .gap(pt(6.0))
        .child(div().role_text(TextRole::Caption).text_color(pal.text_muted).child(title))
        .child(content)
}

fn row() -> Div {
    div().flex().flex_wrap().items_center().w_full().gap(pt(8.0))
}

fn column() -> Div {
    div().flex().flex_col().w_full().gap(pt(8.0))
}

impl Gallery {
    fn new(dark: bool, zoom: f32, dialog: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let dialog_focus = cx.focus_handle();
        let page_focus = cx.focus_handle();
        if dialog { &dialog_focus } else { &page_focus }.focus(window, cx);
        Self {
            dark,
            zoom,
            switch: true,
            checked: true,
            view: 0,
            chosen: 1,
            dialog,
            dialog_focus,
            page_focus,
            empty: cx.new(|cx| InputState::new(window, cx).placeholder("Tên nhóm")),
            filled: cx.new(|cx| InputState::new(window, cx).default_value("Nguyễn Văn Ánh")),
            search: cx.new(|cx| InputState::new(window, cx).placeholder("Tìm kiếm")),
            poll: Rc::new(PollCardState { detail: Some(sample_poll()), ..PollCardState::default() }),
        }
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> Div {
        let (dark, zoom) = (self.dark, self.zoom);
        let themes = Segmented::new(
            "theme",
            dark,
            [(true, "Tối"), (false, "Sáng")],
            cx.processor(|this, dark, _, cx| {
                this.dark = dark;
                theme::apply(Palette::built_in(dark), cx);
            }),
        );
        let zooms = Segmented::new(
            "zoom",
            zoom,
            ZOOMS.map(|zoom| (zoom, format!("{:.0}%", zoom * 100.0))),
            cx.processor(|this, zoom, _, cx| {
                this.zoom = zoom;
                theme::set_zoom(zoom, cx);
            }),
        );
        let dialog = Button::secondary("open-dialog", "Hộp thoại").on_click(cx.listener(|this, _, window, cx| {
            this.dialog = true;
            this.dialog_focus.focus(window, cx);
            cx.notify();
        }));
        row().child(themes).child(zooms).child(dialog)
    }

    fn buttons(&self) -> Div {
        column()
            .child(
                row()
                    .child(Button::primary("primary", "Lưu").hint("Ctrl+S"))
                    .child(Button::secondary("secondary", "Hủy"))
                    .child(Button::danger("danger", "Xóa vĩnh viễn")),
            )
            .child(
                row()
                    .child(Button::primary("primary-off", "Lưu").enabled(false))
                    .child(Button::secondary("secondary-off", "Hủy").enabled(false))
                    .child(Button::danger("danger-off", "Xóa").enabled(false)),
            )
            .child(
                row()
                    .child(IconButton::new("icon", lucide::SEARCH, "Tìm kiếm"))
                    .child(IconButton::new("icon-on", lucide::PIN, "Bỏ ghim").active(true))
                    .child(IconButton::new("icon-off", lucide::TRASH_2, "Xóa").enabled(false))
                    .child(TextButton::new("text", Some(lucide::PLUS), "Thêm mục")),
            )
    }

    fn choices(&self, pal: &Palette, cx: &mut Context<Self>) -> Div {
        let views = [(0, "Danh sách"), (1, "Lịch"), (2, "Bảng")];
        let view = Segmented::new("view", self.view, views, cx.processor(|this, view, _, cx| {
            this.view = view;
            cx.notify();
        }));
        let switch = Toggle::switch("switch", "Âm thanh", self.switch, cx.processor(|this, on, _, cx| {
            this.switch = on;
            cx.notify();
        }));
        let check = Toggle::round_check("check", "Hoàn thành", self.checked, cx.processor(|this, on, _, cx| {
            this.checked = on;
            cx.notify();
        }));
        column()
            .child(row().child(view))
            .child(
                row()
                    .child(Chip::new("chip-on", "Hôm nay · 3", true))
                    .child(Chip::new("chip", "Quá hạn", false).trailing(lucide::CHEVRON_DOWN))
                    .child(Chip::new("chip-dot", "Việc nhà", false).dot(pal.success)),
            )
            .child(
                row()
                    .child(Badge::new("badge", lucide::CALENDAR, "Mai 09:00", true))
                    .child(Badge::new("badge-off", lucide::TAG, "Nhãn", false)),
            )
            .child(
                row()
                    .child(switch)
                    .child(Toggle::switch("switch-off", "Rung", false, |_, _, _| {}))
                    .child(check)
                    .child(Toggle::round_check("check-off", "Hoàn thành", false, |_, _, _| {}))
                    .child(Toggle::round_check("check-dim", "Hoàn thành", true, |_, _, _| {}).enabled(false)),
            )
    }

    fn fields(&self, cx: &mut Context<Self>) -> Div {
        let quality = ["Thấp", "Vừa", "Cao"];
        let select = Select::new("select", "Chất lượng ảnh", quality, self.chosen, 196.0, cx.processor(|this, chosen, _, cx| {
            this.chosen = chosen;
            cx.notify();
        }));
        column()
            .child(TextField::new(&self.empty, "Tên nhóm"))
            .child(TextField::new(&self.filled, "Tên hiển thị"))
            .child(TextField::new(&self.search, "Tìm kiếm").search())
            .child(row().child(select))
    }

    fn menus(&self, pal: &Palette) -> Div {
        let trigger = Button::secondary("menu-trigger", "Mở menu");
        let menu = popover("menu", trigger, 180.0, |close, _, _| {
            let item = |id: &'static str, text: &'static str| {
                let close = close.clone();
                MenuItem::new(id, text).on_click(move |_, window, cx| close(window, cx))
            };
            vec![
                item("rename", "Đổi tên").icon(lucide::PENCIL).shortcut("F2").into_any_element(),
                item("pin", "Ghim").icon(lucide::PIN).into_any_element(),
                item("locked", "Không dùng được").enabled(false).into_any_element(),
                item("delete", "Xóa").icon(lucide::TRASH_2).danger().into_any_element(),
            ]
        });
        let target = div()
            .px(pt(12.0))
            .py(pt(6.0))
            .rounded(pt(8.0))
            .bg(pal.bg_input_track)
            .role_text(TextRole::Body)
            .child("Nhấn chuột phải");
        let colors = [pal.success, pal.danger];
        let context = context_menu("context", 200.0, target, move |close, _, cx| {
            let done = |item: MenuItem| {
                let close = close.clone();
                item.on_click(move |_, window, cx| close(window, cx))
            };
            let nested = ["Trong 1 giờ", "Trong 4 giờ"].map(|text| done(MenuItem::context(text, text)).into_any_element());
            vec![
                done(MenuItem::context("reply", "Trả lời").icon(lucide::QUOTE)).into(),
                done(MenuItem::context("copy", "Sao chép").icon(lucide::COPY)).into(),
                menu_divider(cx).into(),
                done(MenuItem::context_dot("family", "Gia đình", colors[0], true)).into(),
                done(MenuItem::context_dot("work", "Công việc", colors[1], false)).into(),
                menu_divider(cx).into(),
                MenuRow::Nested(SubMenu {
                    glyph: lucide::BELL,
                    text: "Tắt thông báo".into(),
                    width: 184.0,
                    rows: nested.into(),
                    on_click: None,
                }),
                done(MenuItem::context("remove", "Xóa").icon(lucide::TRASH_2).danger()).into(),
            ]
        });
        row().child(menu).child(context)
    }

    fn lists(&self, pal: &Palette, cx: &App) -> Div {
        div()
            .flex()
            .flex_col()
            .w_full()
            .child(NavItem::new("nav-today", NavMark::Icon(lucide::CALENDAR), "Hôm nay", true).count(3, false))
            .child(NavItem::new("nav-late", NavMark::Icon(lucide::CLOCK), "Quá hạn", false).count(2, true))
            .child(NavItem::new("nav-home", NavMark::Dot(pal.success), "Việc nhà", false))
            .child(section_header("Quá hạn", Some(3), true, cx))
            .child(div().pt(pt(8.0)).w_full().child(progress_bar(2, 5, cx)))
    }

    fn notices(&self) -> Div {
        column()
            .child(
                Notice::new("notice-danger", Tone::Danger, "Không tải được danh sách")
                    .action(Button::secondary("notice-retry", "Thử lại")),
            )
            .child(Notice::new("notice-warning", Tone::Warning, "Chưa đồng bộ xong"))
            .child(Notice::new("notice-info", Tone::Info, "Có bản nháp chưa lưu"))
    }

    fn toasts(&self) -> Div {
        column()
            .items_start()
            .child(ToastCard::new("toast-ok", "✅ Đã lưu ảnh", ToastKind::Info, Some(0.6), |_, _, _| {}).action(
                ToastButton::Plain,
                lucide::FOLDER_OPEN,
                "Mở thư mục",
                |_, _, _| {},
            ))
            .child(
                ToastCard::new(
                    "toast-error",
                    "Gửi tin nhắn thất bại. Kiểm tra kết nối mạng rồi gửi lại tin này nhé.",
                    ToastKind::Error,
                    None,
                    |_, _, _| {},
                )
                .action(ToastButton::Danger, lucide::REFRESH, "Thử lại", |_, _, _| {}),
            )
    }

    fn bubbles(&self, window: &Window, cx: &App) -> Div {
        let message = |outgoing: bool, continues: bool, text: &'static str, time: &'static str| {
            let pal = bubble_palette(outgoing, cx);
            let card = bubble(outgoing, continues, ConversationDensity::Standard, window, cx)
                .max_w(pt(230.0))
                .child(text)
                .child(div().role_text(TextRole::Caption).text_color(pal.text_muted).child(time));
            let line = div().flex().w_full();
            if outgoing { line.justify_end().child(card) } else { line.child(card) }
        };
        div()
            .flex()
            .flex_col()
            .w_full()
            .gap(pt(4.0))
            .child(message(false, false, "Tối nay ăn gì?", "18:02"))
            .child(message(false, true, "Mình thèm phở quá, đi ăn phở nhé!", "18:02"))
            .child(message(true, false, "Ừ, 19 giờ gặp ở quán cũ", "18:05"))
    }

    fn files(&self) -> Div {
        column()
            .child(
                FileTile::new("file", "DOC", "Báo cáo quý 4 bản cuối cùng.docx", "1,2 MB", |_, _, _| {})
                    .on_remove(|_, _, _| {}),
            )
            .child(AddFileTile::new("add-file", "Thêm hoặc kéo thả tệp", |_, _, _| {}))
    }

    fn avatars(&self, cx: &App) -> Div {
        row()
            .child(avatar("Nguyễn Văn Ánh", false, 40.0))
            .child(avatar("Hoàng", false, 32.0))
            .child(avatar("Gia đình", true, 24.0))
            .child(count_pill("3", cx))
            .child(count_pill("99+", cx))
    }

    fn poll(&self, cx: &mut Context<Self>) -> PollCard {
        let people = [("1", "An"), ("2", "Bình"), ("3", "Chi"), ("4", "Dũng")];
        let names: HashMap<String, String> = people.map(|(uid, name)| (uid.to_owned(), name.to_owned())).into();
        let viewer = PollViewer { uid: "1".into(), names: Rc::new(names), now_ms: 0 };
        PollCard::new("poll", "Cuối tuần này đi đâu?", self.poll.clone(), viewer, cx.processor(|this, action, _, cx| {
            this.poll = Rc::new(this.after(action));
            cx.notify();
        }))
    }

    fn loading_poll(&self) -> PollCard {
        let viewer = PollViewer { uid: "1".into(), names: Rc::default(), now_ms: 0 };
        let state = PollCardState { loading: true, ..PollCardState::default() };
        PollCard::new("loading-poll", "Đi mấy giờ?", Rc::new(state), viewer, |_, _, _| {})
    }

    fn after(&self, action: PollCardAction) -> PollCardState {
        let mut selection = self.poll.shown_selection("1");
        let draft = match action {
            PollCardAction::Toggle(id) => {
                match selection.iter().position(|chosen| *chosen == id) {
                    Some(at) => drop(selection.remove(at)),
                    None => selection.push(id),
                }
                Some(selection)
            }
            PollCardAction::Fetch | PollCardAction::Submit(_) | PollCardAction::CancelDraft => None,
        };
        PollCardState { detail: self.poll.detail.clone(), draft, ..PollCardState::default() }
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let nothing = empty_state(lucide::SEARCH, "Không có kết quả", "Thử từ khóa khác", cx);
        let samples: [(&'static str, (f32, f32), AnyElement); 13] = [
            ("Nút", (310.0, 140.0), self.buttons().into_any_element()),
            ("Lựa chọn", (310.0, 170.0), self.choices(&pal, cx).into_any_element()),
            ("Ô nhập", (310.0, 190.0), self.fields(cx).into_any_element()),
            ("Danh sách", (220.0, 170.0), self.lists(&pal, cx).into_any_element()),
            ("Thông báo", (340.0, 190.0), self.notices().into_any_element()),
            ("Toast", (388.0, 190.0), self.toasts().into_any_element()),
            ("Bong bóng", (300.0, 210.0), self.bubbles(window, cx).into_any_element()),
            ("Bình chọn", (340.0, 300.0), self.poll(cx).into_any_element()),
            ("Tệp", (260.0, 140.0), self.files().into_any_element()),
            ("Menu", (260.0, 60.0), self.menus(&pal).into_any_element()),
            ("Ảnh đại diện", (260.0, 70.0), self.avatars(cx).into_any_element()),
            ("Trang trống", (300.0, 160.0), nothing.into_any_element()),
            ("Bình chọn đang tải", (340.0, 130.0), self.loading_poll().into_any_element()),
        ];
        let page = div()
            .id("page")
            .size_full()
            .overflow_y_scroll()
            .p(pt(16.0))
            .child(self.toolbar(cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .pt(pt(16.0))
                    .gap(pt(20.0))
                    .children(samples.map(|(title, size, content)| sample(&pal, title, size, content))),
            );
        let dialog = self.dialog.then(|| {
            Dialog::new(
                &self.dialog_focus,
                "Bỏ thay đổi?",
                "Ghi chú có thay đổi chưa lưu. Nếu đóng bây giờ, các thay đổi này sẽ mất.",
                "Bỏ thay đổi",
                "Ở lại",
                cx.processor(|this, _, window, cx| {
                    this.dialog = false;
                    this.page_focus.focus(window, cx);
                    cx.notify();
                }),
            )
            .alternate("Lưu")
            .danger()
        });
        div().track_focus(&self.page_focus).relative().size_full().bg(pal.bg_app).text_color(pal.text_primary).child(page).children(dialog)
    }
}

const NOTE: &str = "# Chuyến đi Đà Lạt\n## Chuẩn bị\n### Đồ mang theo\n\
Đặt phòng **trước ngày 12**, nhớ *mang áo ấm* và ~~ô dù~~, mã phòng `DL-204`. Đường đèo buổi tối hay có sương mù nên cả \
nhóm hẹn nhau đi từ sáng sớm để tới nơi trước giờ ăn trưa.\n- Vé xe khứ hồi\n- Thuốc say xe\n\
1. Gặp ở bến xe\n2. Ăn sáng\n[] Đổi tiền lẻ\n[x] Sạc pin máy ảnh\n> Đi chậm thôi, đường còn dài.\n\
!> Quán lẩu đóng cửa thứ Hai.\n```\nlet budget = 4_500_000;\n// còn thiếu\nlet rest = 0;\n```\n---\nHết phần chuẩn bị.";

/// The block editor of a note in a scrolled page.
struct NotePage {
    blocks: Entity<NoteBlocks>,
    scroll: ScrollHandle,
}

impl NotePage {
    fn new(long: bool, cx: &mut Context<Self>) -> Self {
        let mut blocks = from_legacy(NOTE, &[]);
        let source = MessageSource {
            thread_id: "1".into(),
            message_id: "2".into(),
            file_id: None,
            display_name: "Nguyễn Văn Ánh".into(),
        };
        let quoted = NoteBlock::new(BlockKind::Message, "Mai 7 giờ xuất phát nhé");
        blocks.push(NoteBlock { source: Some(source), ..quoted });
        for (path, caption) in [("lake.png", "Hồ Xuân Hương"), ("late.png", ""), ("gone.png", "")] {
            blocks.push(NoteBlock { image: Some(path.into()), ..NoteBlock::new(BlockKind::Image, caption) });
        }
        blocks.push(NoteBlock { color: NoteColor::Yellow, ..NoteBlock::new(BlockKind::Text, "Khối có màu nền") });
        if long {
            blocks = blocks.iter().cycle().take(zalo_rust::note_blocks::MAX_BLOCKS).cloned().collect();
        }
        let scroll = ScrollHandle::new();
        // GPUI takes blue first.
        let shade = |x: u32, y: u32| image::Rgba([200 - (y / 2) as u8, 130, 90, 255 - (x / 8) as u8]);
        let picture = image::RgbaImage::from_fn(320, 120, shade);
        let picture = RenderImage::new(vec![image::Frame::new(picture)]);
        let edit = &mut BlockEdit { files: ["lake.png", "late.png"].map(str::to_owned).into(), ..BlockEdit::default() };
        let view = cx.new(|cx| {
            let mut view = NoteBlocks::new(blocks.clone(), scroll.clone());
            view.sync(blocks, edit, cx);
            view.set_previews([("lake.png".to_owned(), picture.into())].into(), cx);
            view
        });
        cx.subscribe(&view, |_, _, event, _| match event {
            NoteBlocksEvent::Changed => println!("changed"),
            NoteBlocksEvent::OpenSource(source) => println!("open message {}", source.message_id),
            NoteBlocksEvent::OpenImage(path) => println!("open picture {path}"),
            NoteBlocksEvent::PasteFiles => println!("paste files"),
        })
        .detach();
        Self { blocks: view, scroll }
    }
}

impl Render for NotePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let page = div().id("note").size_full().overflow_y_scroll().track_scroll(&self.scroll).p(pt(20.0)).pr(pt(30.0));
        div().size_full().bg(pal.bg_app).text_color(pal.text_primary).child(page.child(self.blocks.clone()))
    }
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |word: &str| args.iter().any(|arg| arg == word);
    let (dark, dialog) = (!has("light"), has("dialog"));
    let note = [("note", false), ("long-note", true)].into_iter().find(|(word, _)| has(word)).map(|(_, long)| long);
    let zoom = args.iter().find_map(|arg| arg.parse::<f32>().ok()).unwrap_or(1.0);
    zalo_rust::gpui_ui::application()?.run(move |cx: &mut App| {
        if let Err(e) = zalo_rust::gpui_ui::init(Palette::built_in(dark), "default", cx) {
            eprintln!("[gallery] cannot load the bundled fonts: {e:#}");
            return zalo_rust::gpui_ui::quit_soon(cx);
        }
        theme::set_zoom(zoom, cx);
        let bounds = Bounds::centered(None, size(px(1020.0), px(700.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(480.0), px(400.0))),
            ..WindowOptions::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            window.set_window_title(&SharedString::from("Thư viện giao diện"));
            if let Some(long) = note {
                let page = cx.new(|cx| NotePage::new(long, cx));
                return cx.new(|cx| Root::new(page, window, cx));
            }
            let gallery = cx.new(|cx| Gallery::new(dark, zoom, dialog, window, cx));
            cx.new(|cx| Root::new(gallery, window, cx))
        });
        cx.spawn(async move |cx| {
            if let Err(e) = opened.await {
                eprintln!("[gallery] cannot open the window: {e:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.on_window_closed(|cx, _| cx.quit()).detach();
    });
    Ok(())
}
