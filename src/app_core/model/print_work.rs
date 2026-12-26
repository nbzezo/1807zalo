//! The photo in the print window: loading it, how it is laid out, printing it and saving its page.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use crate::app_core::events::GuiEvent;
use crate::app_core::model::downloads::Told;
use crate::app_core::textures::backup_media_scope;
use crate::app_core::worker::WorkerCmd;
use crate::image_print::{PrintColorMode, PrintOptions, PrinterInfo};

const CANNOT_LOAD: &str = "Không thể khởi động tác vụ nạp ảnh để in";
const CANNOT_PRINT: &str = "Không thể gửi lệnh tới luồng in ảnh";
const CANNOT_SAVE: &str = "Không thể gửi lệnh xuất trang in PNG";
/// Name of a photo without one.
const NO_TITLE: &str = "Hình ảnh";

/// A photo to print. `fallback_url` is tried when `url` does not load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintAsk {
    pub url: String,
    pub fallback_url: Option<String>,
    pub title: String,
}

/// What a loaded photo consists of.
pub struct PrintPhoto {
    /// The file as it was loaded, which is what gets printed.
    pub bytes: Arc<Vec<u8>>,
    pub size: (u32, u32),
    /// A copy that is small enough to draw.
    pub preview: Arc<image::RgbaImage>,
}

/// Everything that changes the pixels of the preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviewKey {
    request_id: u64,
    pub quarter_turns: u8,
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
    pub color_mode: PrintColorMode,
}

/// State of the print window.
pub struct PrintWork {
    request_id: u64,
    ask: PrintAsk,
    pub loading: bool,
    pub printing: bool,
    pub exporting: bool,
    pub show_margin_guide: bool,
    pub show_advanced: bool,
    pub error: Option<String>,
    pub printers: Vec<PrinterInfo>,
    pub options: PrintOptions,
    pub photo: Option<PrintPhoto>,
}

/// Answers of an earlier window must not reach a later one, whichever account opened it.
fn next_request() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

impl PrintWork {
    /// Start loading the photo. `options` are those used last.
    pub fn open(ask: PrintAsk, options: &PrintOptions, send: impl FnOnce(WorkerCmd) -> bool) -> Self {
        let title = match ask.title.trim() {
            "" => NO_TITLE.to_owned(),
            title => title.to_owned(),
        };
        let mut options = options.clone();
        options.reset_per_photo_transforms();
        let mut work = Self {
            request_id: 0,
            ask: PrintAsk { title, ..ask },
            loading: false,
            printing: false,
            exporting: false,
            show_margin_guide: false,
            show_advanced: false,
            error: None,
            printers: Vec::new(),
            options,
            photo: None,
        };
        work.load(send);
        work
    }

    /// Look for printers and load the photo, also once more. What the user chose stays.
    pub fn load(&mut self, send: impl FnOnce(WorkerCmd) -> bool) {
        self.request_id = next_request();
        self.tidy_options();
        (self.loading, self.error, self.photo) = (true, None, None);
        self.printers.clear();
        let command = WorkerCmd::LoadPrintPreview {
            request_id: self.request_id,
            url: self.ask.url.clone(),
            fallback_url: self.ask.fallback_url.clone(),
            backup_scope: backup_media_scope(),
        };
        if !send(command) {
            self.loading = false;
            self.error = Some(CANNOT_LOAD.to_owned());
        }
    }

    pub fn title(&self) -> &str {
        &self.ask.title
    }

    pub fn request_id(&self) -> u64 {
        self.request_id
    }

    /// The page is being printed or saved.
    pub fn is_busy(&self) -> bool {
        self.printing || self.exporting
    }

    /// Whether the photo can be turned, and printers looked for again.
    pub fn can_edit(&self) -> bool {
        !self.loading && !self.is_busy()
    }

    pub fn can_export(&self) -> bool {
        self.can_edit() && self.photo.is_some()
    }

    pub fn can_print(&self) -> bool {
        self.can_export() && !self.printers.is_empty()
    }

    pub fn preview_key(&self) -> PreviewKey {
        PreviewKey {
            request_id: self.request_id,
            quarter_turns: self.options.normalized_rotation(),
            flip_horizontal: self.options.flip_horizontal,
            flip_vertical: self.options.flip_vertical,
            color_mode: self.options.color_mode,
        }
    }

    /// The printer that is chosen, if it is there.
    pub fn printer(&self) -> Option<&PrinterInfo> {
        let name = self.options.printer_name.trim();
        self.printers.iter().find(|printer| printer.name.eq_ignore_ascii_case(name))
    }

    fn loaded(&mut self, printers: Vec<PrinterInfo>, photo: Result<PrintPhoto, String>) {
        self.loading = false;
        self.printers = printers;
        let usual = || self.printers.iter().find(|printer| printer.is_default).or(self.printers.first());
        if let Some(name) = self.printer().or_else(usual).map(|printer| printer.name.clone()) {
            self.options.printer_name = name;
        }
        match photo {
            Ok(photo) => (self.photo, self.error) = (Some(photo), None),
            Err(why) => self.error = Some(why),
        }
    }

    /// Print the page. The caller keeps the options for the next time.
    pub fn print(&mut self, send: impl FnOnce(WorkerCmd) -> bool) {
        let Some(photo) = self.photo.as_ref().filter(|_| self.can_print()) else { return };
        let image_bytes = photo.bytes.clone();
        self.tidy_options();
        self.printing = send(WorkerCmd::ExecuteImagePrint {
            request_id: self.request_id,
            image_bytes,
            doc_name: self.ask.title.clone(),
            options: self.options.clone(),
        });
        self.error = (!self.printing).then(|| CANNOT_PRINT.to_owned());
    }

    /// Save the page as a picture. The caller keeps the options for the next time.
    pub fn export(&mut self, download_dir: String, send: impl FnOnce(WorkerCmd) -> bool) {
        let Some(photo) = self.photo.as_ref().filter(|_| self.can_export()) else { return };
        let image_bytes = photo.bytes.clone();
        self.tidy_options();
        self.exporting = send(WorkerCmd::ExportPrintPagePng {
            request_id: self.request_id,
            image_bytes,
            doc_name: self.ask.title.clone(),
            options: self.options.clone(),
            download_dir,
        });
        self.error = (!self.exporting).then(|| CANNOT_SAVE.to_owned());
    }

    fn tidy_options(&mut self) {
        self.options.copies = self.options.clamped_copies();
        self.options.scale_percent = self.options.clamped_scale_percent();
    }
}

/// What follows from an answer of the worker about printing.
#[derive(Default)]
pub struct Came {
    /// The page is on its way to the printer, so the window closes.
    pub closes: bool,
    /// What the user is told, also when the window that asked is gone.
    pub told: Option<Told>,
}

/// Take an answer of the worker for the open print window, if there is one.
pub fn came(open: Option<&mut PrintWork>, event: GuiEvent) -> Came {
    let work = |request_id| open.filter(|work| work.request_id == request_id);
    match event {
        GuiEvent::PrintImageReady { request_id, printers, image_bytes, image_dims, preview } => {
            if let Some(work) = work(request_id) {
                let photo = PrintPhoto { bytes: image_bytes, size: image_dims, preview: Arc::new(preview) };
                work.loaded(printers, Ok(photo));
            }
            Came::default()
        }
        GuiEvent::PrintImageFailed { request_id, printers, error } => {
            if let Some(work) = work(request_id) {
                work.loaded(printers, Err(error));
            }
            Came::default()
        }
        GuiEvent::ImagePrintFinished { request_id, result } => {
            let closes = work(request_id).is_some_and(|work| {
                (work.printing, work.error) = (false, result.as_ref().err().cloned());
                result.is_ok()
            });
            let told = match result {
                Ok(printer) => Told::Info(format!("Đã gửi lệnh in tới {printer}")),
                Err(why) => Told::Failed(format!("Lỗi in ảnh: {why}")),
            };
            Came { closes, told: Some(told) }
        }
        GuiEvent::PrintPageExported { request_id, result } => {
            if let Some(work) = work(request_id) {
                (work.exporting, work.error) = (false, result.as_ref().err().cloned());
            }
            let told = match result {
                Ok((name, path)) => Told::Saved { text: format!("Đã lưu trang in \"{name}\" tại {path}"), path },
                Err(why) => Told::Failed(format!("Lỗi lưu trang in: {why}")),
            };
            Came { closes: false, told: Some(told) }
        }
        _ => Came::default(),
    }
}
