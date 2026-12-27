//! The window that prints a photo in the GPUI frontend. The account is made up; the worker is only
//! the receiving end of a channel, so nothing reaches a printer.
#![cfg(feature = "gpui-tests")]

use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use gpui::{
    point, px, AppContext, Entity, KeyUpEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels,
    Point, TestAppContext, VisualTestContext,
};
use gpui_component::Root;
use tokio::sync::mpsc::UnboundedReceiver;
use zalo_rust::account_manager::account_epoch;
use zalo_rust::app_core::events::{GuiEvent, GuiTx};
use zalo_rust::app_core::model::lock::LockModel;
use zalo_rust::app_core::model::print_work::PrintWork;
use zalo_rust::app_core::model::stored_list::{Account, StoredList};
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::worker::{WorkerCmd, WORKER_TX};
use zalo_rust::app_lock::AppLockConfig;
use zalo_rust::chat::{ChatMessage, OaRichCard, Thread};
use zalo_rust::gpui_ui::bridge::event_channel;
use zalo_rust::gpui_ui::shell::{Shell, Start};
use zalo_rust::gpui_ui::shortcuts::{LOCK_KEYS, QUIT_KEYS, TASK_CAPTURE_KEYS};
use zalo_rust::gpui_ui::theme::Palette;
use zalo_rust::gpui_ui::views::workspace::WorkspaceEvent;
use zalo_rust::image_print::{
    PaperSize, PrintAlignment, PrintColorMode, PrintFitMode, PrintGridLayout, PrintMarginPreset, PrintOptions,
    PrintOrientation, PrintQuality, PrinterInfo,
};
use zalo_rust::login::unix_now;
use zalo_rust::ui_core::photo_viewer::photos_of;
use zalo_rust::ui_core::print_window as words;

const UIN: &str = "1000000000701";
const PHOTO: &str = "https://photo-stal-1.zdn.vn/1.jpg";

/// The commands of one test at a time, as the program has a single worker.
fn worker() -> MutexGuard<'static, UnboundedReceiver<WorkerCmd>> {
    static COMMANDS: OnceLock<Mutex<UnboundedReceiver<WorkerCmd>>> = OnceLock::new();
    let commands = COMMANDS.get_or_init(|| {
        let dir = Box::leak(Box::new(tempfile::tempdir().unwrap()));
        std::env::set_current_dir(dir.path()).unwrap();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        assert!(WORKER_TX.set(tx).is_ok());
        Mutex::new(rx)
    });
    let mut commands = commands.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    while commands.try_recv().is_ok() {}
    commands
}

/// The first waiting command that `is_it` picks.
fn sent<R>(commands: &mut UnboundedReceiver<WorkerCmd>, is_it: impl Fn(WorkerCmd) -> Option<R>) -> Option<R> {
    std::iter::from_fn(|| commands.try_recv().ok()).find_map(is_it)
}

fn printed(command: WorkerCmd) -> Option<PrintOptions> {
    match command {
        WorkerCmd::ExecuteImagePrint { options, .. } => Some(options),
        _ => None,
    }
}

fn loaded(command: WorkerCmd) -> Option<(String, Option<String>)> {
    match command {
        WorkerCmd::LoadPrintPreview { url, fallback_url, .. } => Some((url, fallback_url)),
        _ => None,
    }
}

fn photo() -> ChatMessage {
    ChatMessage {
        id: "1001".into(),
        client_message_id: "51001".into(),
        sender: "An".into(),
        text: "[Hình ảnh]".into(),
        link_thumb: Some(PHOTO.into()),
        link_title: Some("Biển".into()),
        ts: unix_now() * 1000,
        ..ChatMessage::default()
    }
}

struct App {
    shell: Entity<Shell>,
    events: GuiTx,
    main: VisualTestContext,
}

/// The app, signed in, with a photo in its conversation.
fn open(cx: &mut TestAppContext) -> App {
    open_with(photo(), cx)
}

fn open_with(message: ChatMessage, cx: &mut TestAppContext) -> App {
    cx.update(|cx| zalo_rust::gpui_ui::init(Palette::built_in(true), "", cx).unwrap());
    let (events, source) = event_channel();
    let account = Account { uin: UIN.into(), name: "Người dùng thử".into(), ..Account::default() };
    let lock = AppLockConfig { enabled: true, ..AppLockConfig::default() };
    let start = Start {
        settings: AppSettings::default(),
        account: Some(account.clone()),
        expired: None,
        lock: LockModel::new(lock, false, false, unix_now()),
        has_accounts: true,
    };
    let mut shell = None;
    let (_, main) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Shell::new(start, source, window, cx));
        shell = Some(view.clone());
        Root::new(view, window, cx)
    });
    main.update(|window, _| window.activate_window());
    main.simulate_resize(gpui::size(px(1100.0), px(746.0)));
    main.run_until_parked();
    let mut thread = Thread { id: "101".into(), name: "An".into(), messages: vec![message], ..Thread::default() };
    thread.presentation.is_friend = Some(true);
    let list = StoredList {
        account,
        epoch: account_epoch(),
        threads: vec![thread],
        labels: Some(Default::default()),
        ..Default::default()
    };
    assert!(events.send(GuiEvent::StoredListLoaded(Box::new(list))).is_ok());
    let main = main.clone();
    let mut app = App { shell: shell.unwrap(), events, main };
    app.settle();
    app
}

impl App {
    fn settle(&mut self) {
        self.main.executor().advance_clock(std::time::Duration::from_millis(1));
        self.main.run_until_parked();
    }

    fn event(&mut self, event: GuiEvent) {
        assert!(self.events.send(event).is_ok());
        self.settle();
    }

    /// Open the print window from the photo viewer.
    fn print_photo(&mut self) -> VisualTestContext {
        let view = self.main.read(|cx| self.shell.read(cx).workspace().cloned()).expect("signed in");
        self.main.update(|_, cx| {
            view.update(cx, |_, cx| cx.emit(WorkspaceEvent::ShowPhoto(photos_of(&[photo()]).into(), 0)))
        });
        self.settle();
        self.main.simulate_keystrokes("ctrl-p");
        self.settle();
        self.window()
    }

    /// The print window with the photo in it, and three printers to choose from.
    fn print_loaded_photo(&mut self) -> VisualTestContext {
        let window = self.print_photo();
        self.photo_comes();
        window
    }

    fn photo_comes(&mut self) {
        let printers = [("Canon", true, false), ("HP", false, true), ("PDF", false, false)];
        let printers =
            printers.map(|(name, is_default, is_offline)| PrinterInfo { name: name.into(), is_default, is_offline });
        let (request_id, image_bytes) = (self.work(PrintWork::request_id), Arc::new(vec![1, 2, 3]));
        let preview = image::RgbaImage::from_pixel(120, 80, image::Rgba([90, 120, 150, 255]));
        let printers = printers.into();
        self.event(GuiEvent::PrintImageReady { request_id, printers, image_bytes, image_dims: (1200, 800), preview });
        assert!(self.main.read(|cx| self.shell.read(cx).print_window().unwrap().read(cx).is_drawn()));
    }

    /// Pick "In ảnh…" from the menu of what is in the conversation.
    fn choose_print(&mut self) {
        for (x, y) in (120..680).step_by(20).flat_map(|y| [440, 500, 560, 700].map(|x| (x, y))) {
            let position = point(px(x as f32), px(y as f32));
            let button = MouseButton::Right;
            self.main.simulate_event(MouseDownEvent { button, position, click_count: 1, ..Default::default() });
            self.main.simulate_event(MouseUpEvent { button, position, click_count: 1, ..Default::default() });
            self.settle();
            if self.main.debug_bounds("In ảnh…").is_some() {
                return press(&mut self.main, "In ảnh…");
            }
        }
        panic!("nothing can be printed");
    }

    fn window(&self) -> VisualTestContext {
        let window = self.main.read(|cx| self.shell.read(cx).print_window().and_then(|view| view.read(cx).window()));
        VisualTestContext::from_window(window.expect("the print window is open"), &self.main)
    }

    fn is_open(&self) -> bool {
        self.main.read(|cx| self.shell.read(cx).print_window().is_some()) || self.main.windows().len() > 1
    }

    fn work<R>(&self, read: impl FnOnce(&PrintWork) -> R) -> R {
        self.main.read(|cx| read(self.shell.read(cx).print_window().expect("open").read(cx).work()))
    }

    fn options(&self) -> PrintOptions {
        self.work(|work| work.options.clone())
    }

    fn toasts(&self) -> Vec<String> {
        self.main.read(|cx| self.shell.read(cx).toasts().read(cx).texts().map(str::to_owned).collect())
    }
}

fn place(cx: &mut VisualTestContext, name: &'static str) -> Point<Pixels> {
    cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not drawn")).center()
}

/// Click the control `name` where it is, which differs between systems.
fn press(cx: &mut VisualTestContext, name: &'static str) {
    let place = place(cx, name);
    cx.simulate_click(place, Modifiers::none());
    cx.run_until_parked();
}

fn key(cx: &mut VisualTestContext, keys: &'static str) {
    let window = cx.update(|window, _| window.window_handle());
    cx.simulate_keystrokes(keys);
    if cx.windows().contains(&window) {
        cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse(keys).unwrap() });
        cx.run_until_parked();
    }
}

#[gpui::test]
fn a_photo_is_printed_from_the_viewer_as_it_was_laid_out(cx: &mut TestAppContext) {
    let mut commands = worker();
    let mut app = open(cx);
    let mut window = app.print_photo();
    assert_eq!(sent(&mut commands, loaded), Some((PHOTO.to_owned(), Some(PHOTO.to_owned()))));
    assert!(app.work(|work| work.loading && work.title() == "Biển"));
    press(&mut window, "In ảnh");
    press(&mut window, words::TURN_RIGHT);
    assert!(sent(&mut commands, printed).is_none(), "there is nothing to print yet");
    assert_eq!(app.options(), PrintOptions::default());

    app.photo_comes();
    // High enough for all settings.
    window.simulate_resize(gpui::size(px(960.0), px(1400.0)));
    press(&mut window, "Máy in: Canon (Mặc định)");
    press(&mut window, "HP (Ngoại tuyến)");
    press(&mut window, "Cỡ giấy: A4 (210 × 297 mm)");
    press(&mut window, "A5 (148 × 210 mm)");
    for name in ["Tăng số bản", "Tăng số bản", "Giảm số bản", "Dọc", "Đen trắng", "4 ảnh", "Phủ kín", "5 mm"] {
        press(&mut window, name);
    }
    press(&mut window, "Tùy chọn nâng cao");
    for name in ["Cuối", "Cao", "Kẻ viền cắt quanh ảnh", words::TURN_LEFT, words::FLIP_ACROSS, words::FLIP_DOWN] {
        press(&mut window, name);
    }
    let chosen = PrintOptions {
        printer_name: "HP".into(),
        paper_size: PaperSize::A5,
        orientation: PrintOrientation::Portrait,
        fit_mode: PrintFitMode::FillFullPage,
        copies: 2,
        color_mode: PrintColorMode::Grayscale,
        margin_preset: PrintMarginPreset::Narrow,
        grid_layout: PrintGridLayout::Four,
        scale_percent: 100,
        alignment: PrintAlignment::End,
        quality: PrintQuality::High,
        draw_tile_border: true,
        rotation_quarter_turns: 3,
        flip_horizontal: true,
        flip_vertical: true,
    };
    assert_eq!(app.options(), chosen);
    press(&mut window, "In ảnh");
    assert_eq!(sent(&mut commands, printed), Some(chosen.clone()));
    press(&mut window, "Hủy");
    key(&mut window, "escape");
    assert!(app.is_open(), "the printer has the page");

    let request_id = app.work(PrintWork::request_id);
    app.event(GuiEvent::ImagePrintFinished { request_id, result: Ok("HP".into()) });
    assert!(!app.is_open());
    assert_eq!(app.toasts().last().map(String::as_str), Some("Đã gửi lệnh in tới HP"));
    app.main.simulate_keystrokes("ctrl-p");
    app.settle();
    let kept = PrintOptions { rotation_quarter_turns: 0, flip_horizontal: false, flip_vertical: false, ..chosen };
    assert_eq!(app.options(), kept, "the next photo is only turned back");
}

#[gpui::test]
fn the_keys_turn_print_and_close(cx: &mut TestAppContext) {
    let mut commands = worker();
    let mut app = open(cx);
    let mut window = app.print_loaded_photo();
    for (keys, turns) in [("[", 3), ("]", 0), ("r", 1)] {
        key(&mut window, keys);
        assert_eq!(app.options().rotation_quarter_turns, turns, "{keys}");
    }
    key(&mut window, "tab");
    key(&mut window, "enter");
    assert!(sent(&mut commands, printed).is_none(), "the control with the focus has the key");
    // Escape closes the open list first.
    press(&mut window, "Máy in: Canon (Mặc định)");
    assert!(window.debug_bounds("PDF").is_some());
    key(&mut window, "escape");
    assert!(app.is_open() && window.debug_bounds("PDF").is_none());
    key(&mut window, QUIT_KEYS);
    assert!(app.is_open(), "the app is quit from its main window");
    key(&mut window, "escape");
    assert!(!app.is_open());

    let mut window = app.print_loaded_photo();
    key(&mut window, "enter");
    assert!(sent(&mut commands, printed).is_some());
}

#[gpui::test]
fn the_page_is_saved_and_a_failure_is_said(cx: &mut TestAppContext) {
    let mut commands = worker();
    let mut app = open(cx);
    let mut window = app.print_photo();
    let request_id = app.work(PrintWork::request_id);
    let printers = vec![PrinterInfo { name: "PDF".into(), is_default: false, is_offline: false }];
    app.event(GuiEvent::PrintImageFailed { request_id, printers, error: "Máy chủ trả về mã HTTP 404".into() });
    window.simulate_resize(gpui::size(px(960.0), px(1400.0)));
    assert!(window.debug_bounds("Máy in: PDF").is_some());
    press(&mut window, "Lưu PNG");
    assert!(sent(&mut commands, |command| matches!(command, WorkerCmd::ExportPrintPagePng { .. }).then_some(())).is_none());
    press(&mut window, "Thử lại");
    assert_eq!(sent(&mut commands, loaded).map(|(url, _)| url).as_deref(), Some(PHOTO));
    assert!(app.work(|work| work.loading && work.error.is_none()));
    app.photo_comes();
    press(&mut window, "Thu phóng");
    assert!(matches!(app.options().scale_percent, 110 | 115), "the middle of the slider");
    let scale = app.options().scale_percent;
    key(&mut window, "tab");
    for _ in 0..40 {
        key(&mut window, "end");
        if app.options().scale_percent != scale {
            break;
        }
        key(&mut window, "tab");
    }
    let most = app.options().scale_percent;
    assert!(most > scale, "the slider takes the keys");
    key(&mut window, "left");
    assert_eq!(app.options().scale_percent, most - 5);
    key(&mut window, "right");
    assert_eq!(app.options().scale_percent, most);
    key(&mut window, "home");
    assert!(app.options().scale_percent < scale);

    press(&mut window, "Lưu PNG");
    let saves = |command| match command {
        WorkerCmd::ExportPrintPagePng { request_id, doc_name, .. } => Some((request_id, doc_name)),
        _ => None,
    };
    let (request_id, name) = sent(&mut commands, saves).expect("the page is asked for");
    assert_eq!(name, "Biển");
    assert!(window.debug_bounds("Đang lưu…").is_some());
    app.event(GuiEvent::PrintPageExported { request_id, result: Err("hết chỗ".into()) });
    assert_eq!(app.toasts().last().map(String::as_str), Some("Lỗi lưu trang in: hết chỗ"));
    assert_eq!(app.work(|work| work.error.clone()).as_deref(), Some("hết chỗ"));

    // Closed meanwhile, as with the button of the window.
    press(&mut window, "Lưu PNG");
    assert!(window.simulate_close());
    app.settle();
    assert!(app.main.read(|cx| app.shell.read(cx).print_window().is_none()));
    let result = Ok(("print_Biển.png".to_owned(), "/tmp/print_Biển.png".to_owned()));
    app.event(GuiEvent::PrintPageExported { request_id, result });
    let told = "Đã lưu trang in \"print_Biển.png\" tại /tmp/print_Biển.png";
    assert_eq!(app.toasts().last().map(String::as_str), Some(told));
}

#[gpui::test]
fn another_photo_takes_the_window_and_the_lock_closes_it(cx: &mut TestAppContext) {
    let mut commands = worker();
    let mut app = open(cx);
    app.print_loaded_photo();
    let before = app.work(PrintWork::request_id);
    app.main.simulate_keystrokes("escape");
    app.settle();
    // The menu of the message in the conversation.
    app.choose_print();
    let _ = sent(&mut commands, loaded).expect("the first photo");
    assert!(sent(&mut commands, loaded).is_some(), "the second one");
    assert!(app.work(|work| work.loading && work.request_id() != before));
    assert_eq!(app.main.windows().len(), 2, "one window for both");

    app.main.simulate_keystrokes(TASK_CAPTURE_KEYS);
    app.main.run_until_parked();
    app.main.simulate_input("Gọi An");
    std::fs::write("session.json", "{}").unwrap();
    app.main.simulate_keystrokes(LOCK_KEYS);
    app.settle();
    std::fs::remove_file("session.json").unwrap();
    assert!(app.main.read(|cx| app.shell.read(cx).lock().read(cx).model().locked));
    assert!(!app.is_open());
    let page = app.main.read(|cx| app.shell.read(cx).workspace().cloned()).unwrap();
    let left = app.main.update(|_, cx| {
        page.update(cx, |page, cx| {
            assert!(page.capture().is_none() && page.start_capture(cx));
            page.capture().map(|capture| capture.text.clone())
        })
    });
    assert_eq!(left.as_deref(), Some("Gọi An"), "the line of the box that the lock closed comes back");
}

#[gpui::test]
fn everything_fits_in_the_smallest_window(cx: &mut TestAppContext) {
    let _commands = worker();
    let mut app = open(cx);
    let mut window = app.print_loaded_photo();
    let (width, height) = words::LEAST_SIZE;
    window.simulate_resize(gpui::size(px(width), px(height)));
    for name in ["Lưu PNG", "Hủy", "In ảnh", words::RESET, "Máy in: Canon (Mặc định)", words::REFRESH_HINT, "Tài liệu"] {
        let place = window.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not drawn"));
        let inside = place.left() >= px(0.0) && place.right() <= px(width) && place.bottom() <= px(height);
        assert!(inside, "{name}: {place:?}");
    }
}

#[gpui::test]
fn the_picture_of_an_official_card_is_printed_from_its_menu(cx: &mut TestAppContext) {
    let mut commands = worker();
    let banner = "https://photo-stal-1.zdn.vn/oa.jpg";
    let card = OaRichCard { title: Some("Bản tin".into()), banner_thumb: Some(banner.into()), ..Default::default() };
    let mut app = open_with(ChatMessage { link_thumb: None, oa_card: Some(card), text: String::new(), ..photo() }, cx);
    let image = image::RgbaImage::from_pixel(600, 300, image::Rgba([90, 120, 150, 255]));
    app.event(GuiEvent::StickerImageReady { key: zalo_rust::app_core::thumb_cache_key(banner), image });
    app.choose_print();
    assert_eq!(sent(&mut commands, loaded), Some((banner.to_owned(), None)));
    assert_eq!(app.work(|work| work.title().to_owned()), "Bản tin");
}
