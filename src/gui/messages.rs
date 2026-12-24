use super::*;
use crate::call_card::{CallCardView, CallOutcome};
use crate::message_menu::{MenuGroup, MenuRows};

// Chat Bubble & Sticker Widget Rendering

pub(super) fn strip_recall_prefix(s: &str) -> &str {
    let trimmed = s.trim();
    trimmed
        .strip_prefix("[Đã thu hồi]")
        .map(str::trim)
        .unwrap_or(trimmed)
}

pub(super) fn is_sticker_message(msg: &ChatMessage) -> Option<(u64, u64)> {
    if let Some(sid) = msg.sticker_id {
        if sid > 0 {
            return Some((sid, msg.sticker_cate_id.unwrap_or(0)));
        }
    }
    let check_ami = |s: &str| -> Option<(u64, u64)> {
        let pos = s.find("ami_fat_cat_")?;
        let num_str = s.get(pos + 12..pos + 14)?;
        let idx = num_str.parse::<u64>().ok()?;
        if (1..=15).contains(&idx) {
            Some((999000 + idx, AMI_FAT_CAT_CATE_ID))
        } else {
            None
        }
    };
    if let Some(hit) = check_ami(&msg.text)
        .or_else(|| msg.link_desc.as_deref().and_then(check_ami))
        .or_else(|| msg.link_title.as_deref().and_then(check_ami))
        .or_else(|| msg.link_url.as_deref().and_then(check_ami))
        .or_else(|| msg.link_thumb.as_deref().and_then(check_ami))
    {
        return Some(hit);
    }
    if strip_recall_prefix(&msg.text) == "[Nhãn dán]" {
        return Some((18009, 10130));
    }
    None
}

pub(super) fn render_sticker_widget(
    ui: &mut egui::Ui,
    msg: &ChatMessage,
    sticker_textures: &HashMap<String, TextureHandle>,
    loading_stickers: &mut HashSet<String>,
    failed_stickers: &HashMap<String, (u8, std::time::Instant)>,
) -> bool {
    let Some((sid, cid)) = is_sticker_message(msg) else {
        return false;
    };

    let key = format!("stk_{cid}_{sid}");
    let url = if cid == 0 && (1..=30).contains(&sid) {
        format!("https://stc-chat.zdn.vn/images/stickers/default/thumb/{sid}.png")
    } else {
        format!("https://api.zaloapp.com/api/emoticon/sticker/webpc?eid={sid}&size=130")
    };

    crate::gui::queue_sticker_fetch(sticker_textures, loading_stickers, failed_stickers, key.clone(), url);

    if let Some(tex) = sticker_textures.get(&key) {
        crate::gui::mark_texture_used(&key);
        ui.image((tex.id(), Vec2::new(116.0, 116.0)));
        true
    } else if !failed_stickers.contains_key(&key) {
        ui.allocate_exact_size(Vec2::new(116.0, 116.0), Sense::hover());
        true
    } else {
        false
    }
}

/// Detect whether `msg` is a voice/video call log entry and parse its structured metadata.
pub(super) fn extract_call_card_view(msg: &ChatMessage) -> Option<CallCardView> {
    crate::call_card::parse_call_log(&crate::call_card::CallLogSource {
        id: &msg.id,
        text: strip_recall_prefix(&msg.text),
        is_outgoing: msg.is_outgoing,
        link_title: msg.link_title.as_deref(),
        link_desc: msg.link_desc.as_deref(),
    })
}

const CALL_ICON_SIZE: f32 = 40.0;
const CALL_BUTTON_HEIGHT: f32 = 32.0;
const CALL_CARD_GAP: f32 = 12.0;

/// Lucide glyph centred by its ink: the font's line box sits high, which shows inside a circle.
fn draw_centered_icon(painter: &egui::Painter, center: Pos2, icon: &str, size: f32, color: Color32) {
    let galley = painter.layout_no_wrap(icon.to_owned(), FontId::proportional(size), color);
    let origin = center - galley.mesh_bounds.center().to_vec2();
    painter.galley(origin, galley, color);
}

/// One-row call log: status icon, outcome with time, and a "call again" button.
/// The icon badge repeats the direction so the outcome never relies on colour alone. When the text
/// does not fit beside the button, the button moves below it and the text wraps instead of being cut.
pub(super) fn render_call_card_widget(
    ui: &mut egui::Ui,
    card: &CallCardView,
    time: &str,
    pal: &ThemePalette,
    card_width: f32,
) -> Option<BubbleAction> {
    let accent = match card.outcome {
        CallOutcome::Missed => pal.danger_text,
        CallOutcome::Ended => pal.accent_online,
        CallOutcome::NotConnected => pal.text_secondary,
    };
    let kind_icon = if card.is_video { lucide::VIDEO } else { lucide::PHONE };
    let button_text = "Gọi lại";
    let button_font = role_font_weighted(TextRole::Label, Weight::SemiBold);
    let button_text_w = ui
        .painter()
        .layout_no_wrap(button_text.to_owned(), button_font.clone(), pal.primary_text)
        .size()
        .x;
    let title_font = role_font_weighted(TextRole::Body, Weight::SemiBold);
    let subtitle = card.subtitle(time);
    let text_size = |wrap: f32| {
        let title = ui.painter().layout(card.title.clone(), title_font.clone(), pal.text_primary, wrap);
        let sub = ui.painter().layout(subtitle.clone(), role_font(TextRole::Label), pal.text_secondary, wrap);
        Vec2::new(title.size().x.max(sub.size().x), title.size().y + sub.size().y)
    };
    let text_w = text_size(f32::INFINITY).x.ceil();
    let text_space = card_width - CALL_ICON_SIZE - 2.0 * CALL_CARD_GAP;
    let pill_w = button_text_w.ceil() + 44.0;
    let stacked = text_w > text_space - CALL_BUTTON_HEIGHT;
    let show_pill =
        stacked || (card.outcome == CallOutcome::Missed && text_w <= text_space - pill_w);
    let button_w = match (stacked, show_pill) {
        (true, _) => -CALL_CARD_GAP,
        (false, true) => pill_w,
        (false, false) => CALL_BUTTON_HEIGHT,
    };
    let row_h = if stacked {
        CALL_ICON_SIZE.max(text_size(text_space + CALL_CARD_GAP).y + 4.0)
    } else {
        CALL_ICON_SIZE
    };

    let (row, _) = ui.allocate_exact_size(Vec2::new(card_width, row_h), Sense::hover());

    let icon_center = Pos2::new(row.left() + CALL_ICON_SIZE / 2.0, row.top() + CALL_ICON_SIZE / 2.0);
    ui.painter().circle_filled(
        icon_center,
        CALL_ICON_SIZE / 2.0,
        accent.gamma_multiply(if pal.is_dark { 0.20 } else { 0.11 }),
    );
    draw_centered_icon(ui.painter(), icon_center, kind_icon, 18.0, accent);
    let badge_center = icon_center + Vec2::splat(14.0);
    let badge_icon = match (card.outcome, card.is_incoming) {
        (CallOutcome::Missed, _) => lucide::X,
        (_, true) => lucide::ARROW_DOWN_LEFT,
        (_, false) => lucide::ARROW_UP_RIGHT,
    };
    ui.painter().circle_filled(badge_center, 9.0, pal.bg_elevated);
    ui.painter().circle_filled(badge_center, 7.0, accent);
    draw_centered_icon(ui.painter(), badge_center, badge_icon, 10.0, pal.bg_elevated);

    let text_rect = Rect::from_min_max(
        Pos2::new(row.left() + CALL_ICON_SIZE + CALL_CARD_GAP, row.top()),
        Pos2::new(row.right() - button_w - CALL_CARD_GAP, row.bottom()),
    );
    let title_color = if card.outcome == CallOutcome::Missed {
        pal.danger_text
    } else {
        pal.text_primary
    };
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    text_ui.spacing_mut().item_spacing.y = 1.0;
    text_ui.add_space(2.0);
    text_ui.add(
        egui::Label::new(
            RichText::new(&card.title).font(title_font).color(title_color),
        )
        .wrap(),
    );
    text_ui.add(
        egui::Label::new(
            RichText::new(subtitle).role(TextRole::Label).color(pal.text_secondary),
        )
        .wrap(),
    );

    let button_rect = if stacked {
        Rect::from_min_size(
            row.left_bottom() + Vec2::new(0.0, 8.0),
            Vec2::new(card_width, CALL_BUTTON_HEIGHT),
        )
    } else {
        Rect::from_min_size(
            Pos2::new(row.right() - button_w, row.center().y - CALL_BUTTON_HEIGHT / 2.0),
            Vec2::new(button_w, CALL_BUTTON_HEIGHT),
        )
    };
    let button = ui
        .allocate_rect(button_rect, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text_named(if card.is_video { "Gọi video lại" } else { "Gọi lại" });
    let round = CornerRadius::same(16);
    let hovered = button.hovered();
    if show_pill || hovered {
        let strength = match (pal.is_dark, hovered) {
            (false, false) => 0.12,
            (false, true) => 0.20,
            (true, false) => 0.24,
            (true, true) => 0.34,
        };
        ui.painter()
            .rect_filled(button_rect, round, pal.primary.gamma_multiply(strength));
    } else {
        ui.painter().rect_stroke(
            button_rect,
            round,
            Stroke::new(1.0_f32, pal.border),
            egui::StrokeKind::Inside,
        );
    }
    if show_pill {
        let content_left = button_rect.center().x - pill_w / 2.0;
        let icon_center = Pos2::new(content_left + 19.0, button_rect.center().y);
        draw_centered_icon(ui.painter(), icon_center, kind_icon, 14.0, pal.primary_text);
        ui.painter().text(
            Pos2::new(content_left + 32.0, button_rect.center().y),
            egui::Align2::LEFT_CENTER,
            button_text,
            button_font,
            pal.primary_text,
        );
    } else {
        let color = if hovered { pal.primary_text } else { pal.text_secondary };
        draw_centered_icon(ui.painter(), button_rect.center(), kind_icon, 15.0, color);
    }

    if let Some(detail) = &card.detail {
        ui.add_space(6.0);
        ui.add(
            egui::Label::new(
                RichText::new(detail).role(TextRole::Label).color(pal.text_secondary),
            )
            .wrap(),
        );
    }

    button.clicked().then_some(BubbleAction::CallAgain {
        is_video: card.is_video,
    })
}

/// Open a URL in the user's default system browser. Trả `Err` thân thiện để
/// caller toast cho user thay vì fail im lặng (#107).
pub(super) fn open_external_url(url: &str) -> Result<(), String> {
    open_external_url_with_monitor(url, true)
}

/// Mở URL; `monitor_exit=true` thì spawn watcher báo lỗi khi opener exit fail
/// (xdg-open start được nhưng không mở được URL vẫn toast, #2311).
pub(super) fn open_external_url_with_monitor(
    url: &str,
    #[cfg_attr(not(target_os = "linux"), allow(unused_variables))] monitor_exit: bool,
) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("Liên kết trống".into());
    }

    let is_local_file = trimmed.starts_with("file://")
        || std::path::Path::new(trimmed).exists()
        || (trimmed.len() >= 3
            && trimmed.as_bytes()[1] == b':'
            && (trimmed.as_bytes()[2] == b'\\' || trimmed.as_bytes()[2] == b'/'))
        || trimmed.starts_with(r"\\")
        || (cfg!(unix) && trimmed.starts_with('/'));

    // Chuẩn hoá link không scheme (www.x, x.com/abc) thay vì bỏ qua im lặng.
    let owned;
    let target = if is_local_file {
        owned = trimmed.strip_prefix("file://").unwrap_or(trimmed).to_string();
        &owned
    } else if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        trimmed
    } else if trimmed.contains('.') && !trimmed.contains(' ') && !trimmed.contains("://") {
        owned = format!("https://{trimmed}");
        &owned
    } else {
        return Err(format!("Không mở được liên kết: {trimmed}"));
    };
    #[cfg(target_os = "windows")]
    {
        #[link(name = "shell32")]
        extern "system" {
            fn ShellExecuteW(
                hwnd: *mut std::ffi::c_void,
                lp_operation: *const u16,
                lp_file: *const u16,
                lp_parameters: *const u16,
                lp_directory: *const u16,
                n_show_cmd: i32,
            ) -> isize;
        }
        let op: Vec<u16> = "open\0".encode_utf16().collect();
        let mut file: Vec<u16> = target.encode_utf16().collect();
        file.push(0);
        let rc = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                5, // SW_SHOW
            )
        };
        // ShellExecuteW trả <= 32 khi lỗi (không có handler, bị chặn AV/policy).
        // Không fallback qua `cmd /C start`: cmd diễn giải `&` trong URL thành
        // toán tử shell (`https://x/?a=1&calc` → chạy `calc`). Trả lỗi để caller
        // hiện toast thay vì thực thi lệnh ngoài ý muốn.
        if rc > 32 {
            return Ok(());
        }
        Err("Không mở được liên kết (hệ thống chặn mở URL)".into())
    }
    #[cfg(target_os = "macos")]
    {
        match std::process::Command::new("open").arg(target).spawn() {
            Ok(_) => Ok(()),
            Err(e) => Err(format!("Không mở được liên kết ({e})")),
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        match std::process::Command::new("xdg-open").arg(target).spawn() {
            Ok(mut child) => {
                if monitor_exit {
                    // Free function không có GuiTx: watcher log stderr; launch-fail
                    // vẫn trả Err để caller toast ngay (#2311).
                    std::thread::spawn(move || {
                        if let Ok(status) = child.wait() {
                            if !status.success() {
                                eprintln!("xdg-open exit {status}");
                            }
                        }
                    });
                }
                Ok(())
            }
            Err(e) => Err(format!("Không mở được liên kết ({e})")),
        }
    }
}

/// Native OS folder-picker dialog. Dùng cho chọn thư mục (download dir, data
/// dir, migrate cả thư mục) — khác `attachments::pick_single_file` chỉ chọn được file
/// (#106: nút Open xám vì OFN_FILEMUSTEXIST / `choose file` không cho chọn folder).
pub(super) fn pick_native_folder_dialog(title: &str) -> Option<std::path::PathBuf> {
    #[cfg(target_os = "windows")]
    {
        super::attachments::win::browse_for_folder(title)
    }
    #[cfg(target_os = "macos")]
    {
        let prompt = format!("POSIX path of (choose folder with prompt \"{title}\")");
        if let Ok(out) = std::process::Command::new("osascript")
            .args(["-e", &prompt])
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    return Some(std::path::PathBuf::from(s));
                }
            }
        }
        None
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Ok(out) = std::process::Command::new("zenity")
            .args(["--file-selection", "--directory", "--title", title])
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    return Some(std::path::PathBuf::from(s));
                }
            }
        }
        if let Ok(out) = std::process::Command::new("kdialog")
            .args(["--getexistingdirectory", "."])
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    return Some(std::path::PathBuf::from(s));
                }
            }
        }
        None
    }
}

/// Folder picker outcome distinguishing user cancellation from helper launch failure (#3609).
pub enum FolderPick {
    Picked(std::path::PathBuf),
    Cancelled,
    LaunchFailed(String),
}

/// Which Settings action a background picker result belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickPurpose {
    DownloadDir,
    StorageRoot,
    MigrateDir,
    MigrateFile,
}

pub(super) fn pick_native_folder_dialog_result(title: &str) -> FolderPick {
    match pick_native_folder_dialog(title) {
        Some(p) => FolderPick::Picked(p),
        None => {
            // Missing helper yields a launch-failure hint; explicit user cancellation stays Cancelled.
            #[cfg(target_os = "windows")]
            let missing = false;
            #[cfg(target_os = "macos")]
            let missing = std::process::Command::new("osascript")
                .args(["-e", "return 1"])
                .output()
                .is_err();
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            let missing = std::process::Command::new("zenity")
                .arg("--version")
                .output()
                .is_err()
                && std::process::Command::new("kdialog")
                    .arg("--version")
                    .output()
                    .is_err();
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            let hint = "Không mở được hộp chọn thư mục (thiếu zenity/kdialog) — hãy cài một trong hai rồi thử lại";
            #[cfg(target_os = "macos")]
            let hint = "Không mở được hộp chọn thư mục (osascript lỗi)";
            #[cfg(target_os = "windows")]
            let hint = "Không mở được hộp chọn thư mục";
            if missing {
                return FolderPick::LaunchFailed(hint.into());
            }
            FolderPick::Cancelled
        }
    }
}
/// Deduplication window (seconds) so a single physical `Ctrl+V` / `Shift+Insert` press cannot
/// fire twice across adjacent frames when Windows `GetAsyncKeyState` polling and `egui` keyboard
/// / `Event::Paste` events arrive one frame apart (#220).
const CLIPBOARD_PASTE_DEDUP_SECS: f64 = 0.25;

/// Stateful gate unifying `egui` paste events and Windows `GetAsyncKeyState` edge polling without
/// triggering duplicate pastes for one keypress.
#[derive(Default)]
pub(crate) struct ClipboardPasteGate {
    was_win32_down: bool,
    last_trigger_secs: Option<f64>,
}

impl ClipboardPasteGate {
    /// Evaluate one frame's paste inputs using `egui`'s monotonic `now_secs` clock.
    pub(crate) fn poll(
        &mut self,
        focused: bool,
        now_secs: f64,
        egui_paste: bool,
        win32_down: Option<bool>,
    ) -> bool {
        let edge_triggered = if !focused {
            self.was_win32_down = false;
            false
        } else if let Some(down) = win32_down {
            let prev = self.was_win32_down;
            self.was_win32_down = down;
            down && !prev
        } else {
            false
        };

        if !(egui_paste || edge_triggered) {
            return false;
        }
        if self.last_trigger_secs.is_some_and(|prev| {
            now_secs >= prev && (now_secs - prev) < CLIPBOARD_PASTE_DEDUP_SECS
        }) {
            return false;
        }
        self.last_trigger_secs = Some(now_secs);
        true
    }
}

/// Check whether `egui`'s current frame input contains a non-repeat paste shortcut or `Event::Paste`.
pub(crate) fn egui_paste_event_triggered(i: &egui::InputState) -> bool {
    i.events.iter().any(|e| match e {
        egui::Event::Key {
            key: Key::V,
            pressed: true,
            repeat: false,
            modifiers,
            ..
        } => modifiers.command || modifiers.ctrl || modifiers.mac_cmd,
        egui::Event::Key {
            key: Key::Insert,
            pressed: true,
            repeat: false,
            modifiers,
            ..
        } => modifiers.shift,
        egui::Event::Paste(_) | egui::Event::PasteImage(_) => true,
        _ => false,
    })
}

/// Detect `Ctrl+V` or `Shift+Insert` reliably on Windows even when `egui-winit` swallows `Key::V`
/// because the system clipboard contains an image instead of UTF-8 text, while deduplicating
/// cross-frame `GetAsyncKeyState` + `egui` paste triggers (#220).
pub(super) fn is_clipboard_paste_triggered(ctx: &egui::Context) -> bool {
    let (focused, now_secs, egui_paste) =
        ctx.input(|i| (i.focused, i.time, egui_paste_event_triggered(i)));

    static PASTE_GATE: std::sync::Mutex<ClipboardPasteGate> =
        std::sync::Mutex::new(ClipboardPasteGate {
            was_win32_down: false,
            last_trigger_secs: None,
        });

    #[cfg(target_os = "windows")]
    let win32_down = if !focused {
        None
    } else {
        #[link(name = "user32")]
        extern "system" {
            fn GetAsyncKeyState(v_key: i32) -> i16;
        }
        let (down, modifier_held) = unsafe {
            let ctrl = (GetAsyncKeyState(0x11) as u16 & 0x8000) != 0;
            let v_key = (GetAsyncKeyState(0x56) as u16 & 0x8000) != 0;
            let shift = (GetAsyncKeyState(0x10) as u16 & 0x8000) != 0;
            let ins = (GetAsyncKeyState(0x2D) as u16 & 0x8000) != 0;
            ((ctrl && v_key) || (shift && ins), ctrl || shift)
        };
        if modifier_held {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        Some(down)
    };

    #[cfg(not(target_os = "windows"))]
    let win32_down: Option<bool> = None;

    match PASTE_GATE.lock() {
        Ok(mut gate) => gate.poll(focused, now_secs, egui_paste, win32_down),
        Err(_) => egui_paste,
    }
}

/// Probe formats only; decoding and clipboard I/O remain on the worker.
pub(super) fn clipboard_has_image() -> bool {
    #[cfg(target_os = "windows")]
    unsafe {
        #[link(name = "user32")]
        extern "system" {
            fn IsClipboardFormatAvailable(format: u32) -> i32;
            fn RegisterClipboardFormatA(name: *const u8) -> u32;
        }
        [8, 17, RegisterClipboardFormatA(c"PNG".as_ptr().cast()), RegisterClipboardFormatA(c"image/png".as_ptr().cast())]
            .into_iter().any(|format| format != 0 && IsClipboardFormatAvailable(format) != 0)
    }
    #[cfg(not(target_os = "windows"))]
    { false }
}

/// Save a pasted or captured image as a PNG in the cache of `owner_uin`, the account that started
/// the paste or screenshot (captured before any background work, so a switch meanwhile cannot
/// move the file into another account's cache). `None` when that uin is empty or unsafe as a
/// folder name: nothing is written.
pub(super) fn finalize_clipboard_rgba_image(
    owner_uin: &str,
    rgba: image::RgbaImage,
) -> Option<(std::path::PathBuf, u32, u32, egui::ColorImage)> {
    static CLIPBOARD_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let seq = CLIPBOARD_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = crate::account_manager::ensure_media_cache_dir_for(owner_uin)?
        .join(format!("clipboard_{now_ms}_{seq}.png"));
    crate::clipboard_image_file::write_new_png(&path, &rgba).ok()?;

    let thumb = if width > 240 || height > 240 {
        image::imageops::thumbnail(&rgba, 240, 240)
    } else {
        rgba
    };
    let (tw, th) = thumb.dimensions();
    let col_img =
        egui::ColorImage::from_rgba_unmultiplied([tw as usize, th as usize], thumb.as_raw());
    Some((path, width, height, col_img))
}

/// Read an image from the Windows Clipboard supporting:
/// 1. Registered `"PNG"` / `"image/png"` streams (Snipping Tool, ShareX, Chrome/Edge, Discord)
/// 2. `CF_DIB` (`8`) / `CF_DIBV5` (`17`) 24-bit & 32-bit bitmaps (`BI_RGB` & `BI_BITFIELDS`)
///
/// Copied files (`CF_HDROP`) are handled by [`super::attachments::read_clipboard_file_list`].
///
/// The PNG is written to the cache of `owner_uin` (see [`finalize_clipboard_rgba_image`]).
pub(super) fn read_clipboard_image_to_png(
    owner_uin: &str,
) -> Option<(std::path::PathBuf, u32, u32, egui::ColorImage)> {
    #[cfg(target_os = "windows")]
    {
        const CF_DIB: u32 = 8;
        const CF_DIBV5: u32 = 17;
        #[link(name = "user32")]
        extern "system" {
            fn IsClipboardFormatAvailable(format: u32) -> i32;
            fn RegisterClipboardFormatA(lpsz_format: *const u8) -> u32;
            fn CloseClipboard() -> i32;
            fn GetClipboardData(u_format: u32) -> *mut std::ffi::c_void;
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GlobalLock(h_mem: *mut std::ffi::c_void) -> *const u8;
            fn GlobalUnlock(h_mem: *mut std::ffi::c_void) -> i32;
            fn GlobalSize(h_mem: *mut std::ffi::c_void) -> usize;
        }

        // SAFETY: clipboard handles are inspected and released on this thread; locked data is copied before release.
        unsafe {
            let cf_png = RegisterClipboardFormatA(c"PNG".as_ptr().cast());
            let cf_mime_png = RegisterClipboardFormatA(c"image/png".as_ptr().cast());
            let has_png = cf_png != 0 && IsClipboardFormatAvailable(cf_png) != 0;
            let has_mime_png = cf_mime_png != 0 && IsClipboardFormatAvailable(cf_mime_png) != 0;
            let has_dib = IsClipboardFormatAvailable(CF_DIB) != 0
                || IsClipboardFormatAvailable(CF_DIBV5) != 0;

            if !has_png && !has_mime_png && !has_dib {
                return None;
            }

            if !super::attachments::win::try_open_clipboard() {
                return None;
            }

            // 1. Try raw PNG stream first (preserves exact RGBA and avoids DIB header quirks)
            for fmt in [cf_png, cf_mime_png] {
                if fmt != 0 && IsClipboardFormatAvailable(fmt) != 0 {
                    let hmem = GetClipboardData(fmt);
                    if !hmem.is_null() {
                        let ptr = GlobalLock(hmem);
                        let len = GlobalSize(hmem);
                        if !ptr.is_null() && len > 8 {
                            let bytes = std::slice::from_raw_parts(ptr, len).to_vec();
                            GlobalUnlock(hmem);
                            if let Ok(dyn_img) = image::load_from_memory(&bytes) {
                                CloseClipboard();
                                return finalize_clipboard_rgba_image(owner_uin, dyn_img.to_rgba8());
                            }
                        } else if !ptr.is_null() {
                            GlobalUnlock(hmem);
                        }
                    }
                }
            }

            // Validate while borrowed, then release handles before pixel decoding.
            for format in [CF_DIBV5, CF_DIB] {
                if IsClipboardFormatAvailable(format) == 0 {
                    continue;
                }
                let handle = GetClipboardData(format);
                if handle.is_null() {
                    continue;
                }
                let len = GlobalSize(handle);
                if !(40..=crate::clipboard_dib::MAX_RAW).contains(&len) {
                    continue;
                }
                let ptr = GlobalLock(handle);
                if ptr.is_null() {
                    continue;
                }
                // SAFETY: GlobalSize bounds this locked allocation; no borrowed data escapes.
                let borrowed = std::slice::from_raw_parts(ptr, len);
                let owned = crate::clipboard_dib::validate_dib(borrowed)
                    .ok()
                    .map(|_| borrowed.to_vec());
                GlobalUnlock(handle);
                if let Some(bytes) = owned {
                    CloseClipboard();
                    return crate::clipboard_dib::decode_dib(&bytes)
                        .ok()
                        .and_then(|rgba| finalize_clipboard_rgba_image(owner_uin, rgba));
                }
            }

            CloseClipboard();
            None
        }
    }
    #[cfg(target_os = "macos")]
    {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let tmp = std::env::temp_dir().join(format!("zalo_mac_clip_{now}.png"));
        let tmp_str = tmp.to_str().unwrap_or("/tmp/zalo_mac_clip.png");
        let script = format!(
            "ObjC.import('AppKit');\
            var pb = $.NSPasteboard.generalPasteboard;\
            var img = $.NSImage.alloc.initWithPasteboard(pb);\
            if (!img || img.isNil()) {{ 'none'; }} else {{\
                var tiff = img.TIFFRepresentation;\
                var rep = tiff && !tiff.isNil() ? $.NSBitmapImageRep.imageRepWithData(tiff) : null;\
                var png = rep && !rep.isNil() ? rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $()) : null;\
                if (png && !png.isNil() && png.writeToFileAtomically($( {tmp_str:?} ), true)) {{ 'ok'; }} else {{ 'none'; }}\
            }}"
        );
        if let Ok(out) = std::process::Command::new("osascript")
            .args(["-l", "JavaScript", "-e", &script])
            .output()
        {
            let s = String::from_utf8_lossy(&out.stdout);
            if s.trim() == "ok" && tmp.exists() {
                if let Ok(bytes) = std::fs::read(&tmp) {
                    let _ = std::fs::remove_file(&tmp);
                    if let Ok(dyn_img) = image::load_from_memory(&bytes) {
                        return finalize_clipboard_rgba_image(owner_uin, dyn_img.to_rgba8());
                    }
                }
                let _ = std::fs::remove_file(&tmp);
            }
        }
        None
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        // Wayland (`wl-paste --type image/png`) or X11 (`xclip -selection clipboard -t image/png -o`)
        for (prog, args) in [
            ("wl-paste", &["--no-newline", "--type", "image/png"][..]),
            (
                "xclip",
                &["-selection", "clipboard", "-t", "image/png", "-o"][..],
            ),
        ] {
            if let Ok(out) = std::process::Command::new(prog).args(args).output() {
                if out.status.success() && out.stdout.len() > 8 {
                    if let Ok(dyn_img) = image::load_from_memory(&out.stdout) {
                        return finalize_clipboard_rgba_image(owner_uin, dyn_img.to_rgba8());
                    }
                }
            }
        }
        None
    }
}

/// Format a URL for clean UI display by stripping tracking query strings (`?_r=1&utm_...`)
/// and truncating to `max_chars`.
pub(super) fn clean_display_url(url: &str, max_chars: usize) -> String {
    let trimmed = url.trim();
    let no_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let base = no_scheme
        .split('?')
        .next()
        .unwrap_or(no_scheme)
        .trim_end_matches('/');
    truncate_chars(base, max_chars).into_owned()
}

/// Extract `(user_comment, url, domain)` from a message when `msg.link_url` is set or when
/// `msg.text` contains an embedded `http://` / `https://` URL.
///
/// Note: `user_comment` only contains extra text typed by the sender *outside* the link's own
/// `link_title` / `link_desc` (so `link_desc` is rendered inside the Link Preview Card rather than
/// duplicated as a large paragraph above the card).
pub(super) fn extract_clean_domain(url: &str) -> String {
    url.split("://")
        .nth(1)
        .unwrap_or(url)
        .split('/')
        .next()
        .unwrap_or("Liên kết")
        .trim()
        .strip_prefix("www.")
        .unwrap_or_else(|| {
            url.split("://")
                .nth(1)
                .unwrap_or(url)
                .split('/')
                .next()
                .unwrap_or("Liên kết")
                .trim()
        })
        .to_string()
}

pub(super) fn extract_message_link_view(msg: &ChatMessage) -> Option<(String, String, String)> {
    if let Some(url) = msg.link_url.as_deref().filter(|u| !u.is_empty()) {
        if crate::chat::is_zalo_photo_cdn_url(url) {
            return None;
        }
        let desc_trim = msg.link_desc.as_deref().unwrap_or("").trim();
        let title_trim = msg.link_title.as_deref().unwrap_or("").trim();
        let url_base = url.split('?').next().unwrap_or(url);

        let mut kept_lines = Vec::new();
        for raw_line in msg.text.lines() {
            let mut line = raw_line.trim().to_string();
            if let Some(pos) = line.find("http://").or_else(|| line.find("https://")) {
                let after = &line[pos..];
                let end = after.find(char::is_whitespace).unwrap_or(after.len());
                let found = &after[..end];
                if found == url || found.starts_with(url_base) {
                    line = format!("{}{}", &line[..pos], &after[end..])
                        .trim()
                        .to_string();
                }
            }
            if line.is_empty()
                || line == url
                || line == title_trim
                || line == desc_trim
                || line == "[Chia sẻ]"
                || line == "[Liên kết]"
                || line.eq_ignore_ascii_case("[Link]")
                || (!desc_trim.is_empty() && desc_trim.contains(&line))
                || (!title_trim.is_empty() && title_trim.contains(&line))
            {
                continue;
            }
            kept_lines.push(line);
        }
        let user_comment = kept_lines.join("\n").trim().to_string();
        let domain = extract_clean_domain(url);
        return Some((user_comment, url.to_string(), domain));
    }
    let text = msg.text.trim();
    let pos = text.find("https://").or_else(|| text.find("http://"))?;
    let after = &text[pos..];
    let end = after.find(char::is_whitespace).unwrap_or(after.len());
    let url = after[..end].trim_end_matches([')', ']', ',', ';', '>']);
    if url.len() < 10 || crate::chat::is_zalo_photo_cdn_url(url) {
        return None;
    }
    let raw_caption = format!("{}{}", &text[..pos], &after[end..]);
    let caption = raw_caption
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && *l != "[Chia sẻ]" && *l != "[Liên kết]" && !l.eq_ignore_ascii_case("[Link]"))
        .collect::<Vec<_>>()
        .join("\n");
    let domain = extract_clean_domain(url);
    Some((caption, url.to_string(), domain))
}

/// Convert days since 1970-01-01 into `(year, month, day)` (Howard Hinnant's algorithm).
pub(super) fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (year, m, d)
}

/// Normalize a millisecond or second timestamp to milliseconds (`> 0`).
pub(super) fn normalize_ts_ms(ts: i64) -> i64 {
    if ts <= 0 {
        0
    } else if ts < 10_000_000_000 {
        ts * 1000
    } else {
        ts
    }
}

/// Return `true` when a date/time separator pill should be inserted before `curr`.
pub(super) fn should_show_time_divider(prev: Option<&ChatMessage>, curr: &ChatMessage) -> bool {
    let Some(prev) = prev else {
        return true;
    };
    let prev_ms = normalize_ts_ms(prev.ts);
    let curr_ms = normalize_ts_ms(curr.ts);
    if prev_ms > 0 && curr_ms > 0 {
        let tz_offset_sec = 7 * 3600; // UTC+7 (Vietnam)
        let prev_day = (prev_ms / 1000 + tz_offset_sec) / 86_400;
        let curr_day = (curr_ms / 1000 + tz_offset_sec) / 86_400;
        if prev_day != curr_day {
            return true;
        }
        return (curr_ms - prev_ms).abs() >= 30 * 60 * 1000;
    }
    false
}

/// Format the label for a centered date/time separator pill.
pub(super) fn format_time_divider_label(msg: &ChatMessage) -> String {
    let ts_ms = normalize_ts_ms(msg.ts);
    if ts_ms <= 0 {
        return if msg.time.is_empty() {
            "Cuộc trò chuyện".to_string()
        } else {
            format!("Hôm nay • {}", msg.time)
        };
    }
    let tz_offset_sec = 7 * 3600;
    let local_sec = ts_ms / 1000 + tz_offset_sec;
    let msg_day = local_sec.div_euclid(86_400);
    let sec_of_day = local_sec.rem_euclid(86_400);
    let hh = sec_of_day / 3600;
    let mm = (sec_of_day % 3600) / 60;

    let now_sec = crate::login::unix_now() + tz_offset_sec;
    let today_day = now_sec.div_euclid(86_400);
    let (y, m, d) = civil_from_days(msg_day);

    if msg_day == today_day {
        format!("Hôm nay • {hh:02}:{mm:02}")
    } else if msg_day == today_day - 1 {
        format!("Hôm qua • {hh:02}:{mm:02}")
    } else {
        format!("{d:02}/{m:02}/{y}")
    }
}

/// Render a centered Zalo-style compact date pill (no side hairlines).
pub(super) fn render_date_divider(ui: &mut egui::Ui, msg: &ChatMessage, pal: &ThemePalette) {
    let label = format_time_divider_label(msg);
    let avail_w = ui.available_width();
    ui.horizontal(|ui| {
        let text_w = ui.fonts_mut(|f| {
            f.layout_no_wrap(
                label.clone(),
                role_font(TextRole::Caption),
                pal.text_secondary,
            )
            .size()
            .x
        });
        let pill_w = text_w + 26.0;
        let left_space = ((avail_w - pill_w) * 0.5).max(0.0);
        if left_space > 0.0 {
            ui.add_space(left_space);
        }
        let pill_bg = with_alpha(pal.bg_elevated, 230);
        egui::Frame::new()
            .fill(pill_bg)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(13, 4))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(label)
                        .role(TextRole::Label)
                        .color(pal.text_secondary)
                        .strong(),
                );
            });
    });
}

/// Detect whether `msg` is a system/event notification rather than a user speech bubble.
pub(super) fn is_system_notice_message(msg: &ChatMessage) -> bool {
    if msg.id.starts_with("sys_") || msg.kind == crate::message_model::MessageKind::System {
        return true;
    }
    let t = msg.text.trim();
    t.starts_with("[Hệ thống]")
        || t.starts_with("[Thông báo]")
        || (t.starts_with("Bạn và ") && t.contains("đã trở thành bạn bè"))
        || t.contains("đã thêm bạn vào nhóm")
        || t.contains("đã tham gia nhóm")
        || t.contains("đã rời khỏi nhóm")
        || t.contains("đã đổi tên nhóm")
        || t.contains("đã ghim tin nhắn")
        || t.contains("đã bỏ ghim tin nhắn")
}

/// Render a centered system event pill (e.g., friend connected, group event).
pub(super) fn render_system_notice_pill(ui: &mut egui::Ui, msg: &ChatMessage, pal: &ThemePalette) {
    let avail_w = ui.available_width();
    let text = msg.text.trim();
    ui.horizontal(|ui| {
        let text_w = ui.fonts_mut(|f| {
            f.layout_no_wrap(
                text.to_string(),
                role_font(TextRole::Label),
                pal.text_secondary,
            )
            .size()
            .x
        });
        let pill_w = (text_w + 28.0).min((avail_w - 24.0).max(40.0));
        let left_pad = ((avail_w - pill_w) * 0.5).max(0.0);
        if left_pad > 0.0 {
            ui.add_space(left_pad);
        }
        egui::Frame::new()
            .fill(pal.bg_elevated)
            .stroke(Stroke::new(1.0_f32, pal.border))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(12, 4))
            .stroke_inside()
            .show(ui, |ui| {
                ui.set_max_width(pill_w);
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{} {text}", lucide::SPARKLES))
                            .role(TextRole::Label)
                            .color(pal.text_secondary),
                    )
                    .wrap(),
                );
            });
    });
}

/// Return `true` when two adjacent messages belong to the same visual bubble group.
/// Render chat message text with full Markdown support:
/// - Fenced code blocks (` ```lang ... ``` `)
/// - Headings (`#`, `##`, `###`)
/// - Bullet lists (`- `, `* `) and blockquotes (`> `)
/// - Inline `**bold**`, `*italic*`, `~~strikethrough~~`, `` `inline code` ``, and `[link](url)`
fn strip_markdown_syntax_for_width(s: &str) -> String {
    s.replace("```", "")
        .replace("**", "")
        .replace("__", "")
        .replace("~~", "")
        .replace('`', "")
}
/// Pure markdown helpers (không cần egui::Ui → test được bằng cargo test).
#[derive(Debug, Clone, PartialEq)]
pub(super) enum MdBlock {
    Code { lang: String, body: String },
    Table { headers: Vec<String>, rows: Vec<Vec<String>> },
    Lines(Vec<String>),
}

/// Tách text thành các block: code fence / bảng / dòng thường.
/// Bảng = header `| a | b |` + dòng separator `| --- | --- |` + ≥1 dòng `|...|`.
/// Bảng hỏng cú pháp (separator sai, số cột lệch) → trả về Lines để vẽ plaintext.
fn split_md_blocks(raw: &str) -> Vec<MdBlock> {
    let mut out: Vec<MdBlock> = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    let mut in_code = false;
    let mut code_lang = String::new();
    let mut code_body: Vec<String> = Vec::new();
    let flush = |pending: &mut Vec<String>, out: &mut Vec<MdBlock>| {
        if !pending.is_empty() {
            out.push(MdBlock::Lines(std::mem::take(pending)));
        }
    };
    let lines: Vec<&str> = raw.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim_end();
        if in_code {
            if t.trim_start().starts_with("```") {
                in_code = false;
                out.push(MdBlock::Code { lang: std::mem::take(&mut code_lang), body: code_body.join("\n") });
                code_body.clear();
            } else {
                code_body.push(line.to_string());
            }
            i += 1;
            continue;
        }
        if let Some(lang) = t.trim_start().strip_prefix("```") {
            flush(&mut pending, &mut out);
            in_code = true;
            code_lang = lang.trim().to_string();
            i += 1;
            continue;
        }
        if is_table_header(t) && i + 1 < lines.len() && is_table_separator(lines[i + 1].trim_end()) {
            let headers = split_table_row(t);
            let mut rows: Vec<Vec<String>> = Vec::new();
            let mut j = i + 2;
            let mut ok = false;
            while j < lines.len() {
                let rl = lines[j].trim_end();
                if !rl.trim_start().starts_with('|') || !rl.trim_end().ends_with('|') {
                    break;
                }
                let cells = split_table_row(rl);
                if cells.len() != headers.len() {
                    break;
                }
                rows.push(cells);
                ok = true;
                j += 1;
            }
            if ok {
                flush(&mut pending, &mut out);
                out.push(MdBlock::Table { headers, rows });
                i = j;
                continue;
            }
        }
        pending.push(line.to_string());
        i += 1;
    }
    if in_code {
        // Fence không đóng → vẽ nguyên văn như code (vẫn đẹp hơn rớt mất nội dung).
        let mut all = vec![format!("```{}", code_lang)];
        all.extend(code_body);
        pending.extend(all);
        flush(&mut pending, &mut out);
    } else {
        flush(&mut pending, &mut out);
    }
    out
}

fn is_table_header(line: &str) -> bool {
    let t = line.trim();
    t.starts_with('|') && t.ends_with('|') && t.contains('|') && split_table_row(line).len() >= 2
}

fn is_table_separator(line: &str) -> bool {
    let t = line.trim();
    if !t.starts_with('|') || !t.ends_with('|') {
        return false;
    }
    let cells: Vec<&str> = t.trim_matches('|').split('|').map(str::trim).collect();
    if cells.len() < 2 {
        return false;
    }
    cells.iter().all(|c| {
        let c = c.trim_matches(':');
        !c.is_empty() && c.len() >= 3 && c.chars().all(|ch| ch == '-')
    })
}

fn split_table_row(line: &str) -> Vec<String> {
    line.trim().trim_matches('|').split('|').map(|c| c.trim().to_string()).collect()
}

/// Detect list số `1. ` (1-3 số, dấu chấm + space). Trả về (số, indent, nội dung).
fn parse_ordered_item(line: &str) -> Option<(String, usize, String)> {
    let indent = line.bytes().take_while(|&b| b == b' ').count().min(12);
    let t = line.trim_start();
    let dot = t.find(". ")?;
    let (num, _) = t.split_at(dot);
    if !num.is_empty() && num.len() <= 3 && num.chars().all(|c| c.is_ascii_digit()) {
        Some((num.to_string(), indent, t[dot + 2..].to_string()))
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineMdRun {
    Plain(String),
    Bold(String),
    Underline(String),
    Strike(String),
    Italic(String),
    Code(String),
    Mention(String),
    Link { label: String, url: String },
}

fn try_consume_zalo_bold_span(rest: &str) -> Option<(usize, &str)> {
    if !rest.starts_with('*') || rest.starts_with("**") {
        return None;
    }
    let after = &rest[1..];
    let end = after.find('*')?;
    if end == 0 || end > 120 {
        return None;
    }
    let inner = &after[..end];
    if inner.starts_with(char::is_whitespace)
        || inner.ends_with(char::is_whitespace)
        || inner.contains('\n')
        || inner.contains("http")
        || inner.contains('@')
    {
        return None;
    }
    Some((1 + end + 1, inner))
}

fn push_plain_run(runs: &mut Vec<InlineMdRun>, s: &str) {
    if s.is_empty() {
        return;
    }
    if let Some(InlineMdRun::Plain(last)) = runs.last_mut() {
        last.push_str(s);
    } else {
        runs.push(InlineMdRun::Plain(s.to_string()));
    }
}

fn find_next_single_star(s: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(rel) = s[offset..].find('*') {
        let idx = offset + rel;
        if s.get(idx..idx + 2) != Some("**") {
            return Some(idx);
        }
        offset = idx + 2;
    }
    None
}

fn find_next_italic_underscore(s: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(rel) = s[offset..].find('_') {
        let idx = offset + rel;
        let is_double = s.get(idx..idx + 2) == Some("__");
        let prev_alnum = s[..idx].chars().next_back().is_some_and(char::is_alphanumeric);
        if !is_double && !prev_alnum {
            return Some(idx);
        }
        offset = idx + if is_double { 2 } else { 1 };
    }
    None
}

fn find_next_mention(s: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(rel) = s[offset..].find('@') {
        let idx = offset + rel;
        let prev_ident = s[..idx]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || c == '.' || c == '_');
        if !prev_ident {
            return Some(idx);
        }
        offset = idx + 1;
    }
    None
}

fn find_next_bare_url(s: &str) -> Option<usize> {
    let mut best: Option<usize> = None;
    for scheme in ["https://", "http://"] {
        let mut offset = 0;
        while let Some(rel) = s[offset..].find(scheme) {
            let idx = offset + rel;
            let prev_alnum = s[..idx].chars().next_back().is_some_and(char::is_alphanumeric);
            if !prev_alnum {
                best = Some(best.map_or(idx, |b| b.min(idx)));
                break;
            }
            offset = idx + scheme.len();
        }
    }
    best
}

thread_local! {
    /// Exact display names tagged in the message currently being rendered (from the wire
    /// `mentions` pos/len). Lets the inline parser underline only the name, not the words after.
    static MENTION_NAMES: std::cell::RefCell<Option<Vec<String>>> =
        const { std::cell::RefCell::new(None) };
    /// Clickable tags drawn so far in that message, and which of them was clicked. `None` outside
    /// [`mention_click_action`], so text drawn without it records nothing.
    static DRAWN_MENTIONS: std::cell::RefCell<Option<DrawnMentions>> =
        const { std::cell::RefCell::new(None) };
}

#[derive(Default)]
struct DrawnMentions {
    names: Vec<String>,
    /// Name and how many tags with that name were drawn before it.
    clicked: Option<(String, usize)>,
}

/// Count a drawn tag; returns how many with the same name came before it.
fn note_mention_drawn(name: &str) -> usize {
    DRAWN_MENTIONS.with(|d| {
        let mut drawn = d.borrow_mut();
        let Some(drawn) = drawn.as_mut() else { return 0 };
        let nth = drawn.names.iter().filter(|n| *n == name).count();
        drawn.names.push(name.to_string());
        nth
    })
}

/// User ID of the `nth` drawn `@name` of `msg`, where `drawn` tags show that name. Members can share
/// a name, so the ID comes from the tag's place in `text`. `None` when what was drawn does not match
/// `text`, or code spans may hide a name, and the name alone does not settle it. Names that were only typed count as places too.
pub fn clicked_mention_uid(
    msg: &ChatMessage,
    text: &str,
    name: &str,
    nth: usize,
    drawn: usize,
) -> Option<String> {
    let raw = msg.wire_ref.fields.get("mentions").or_else(|| {
        msg.history_source.as_ref().and_then(|s| s.pointer("/meta/mentionsList"))
    })?;
    let list: Vec<serde_json::Value> = match raw {
        serde_json::Value::Array(a) => a.clone(),
        serde_json::Value::String(s) => serde_json::from_str(s).ok()?,
        _ => return None,
    };
    let num = |v: Option<&serde_json::Value>| {
        v.and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
            .and_then(|n| usize::try_from(n).ok())
    };
    let tags: Vec<(std::ops::Range<usize>, String)> = list
        .iter()
        .filter_map(|m| {
            let pos = num(m.get("pos"))?;
            let end = pos.checked_add(num(m.get("len"))?)?;
            let uid = m.get("uid").or_else(|| m.get("userId"))?;
            let uid = uid.as_str().map(str::to_string).or_else(|| uid.as_u64().map(|n| n.to_string()))?;
            (!uid.is_empty()).then_some((pos..end, uid))
        })
        .collect();
    let names = mention_names(msg, text)?;
    let mut places: Vec<Option<&str>> = Vec::new();
    let mut at = 0;
    while let Some(rel) = find_next_mention(&text[at..]) {
        let start = at + rel;
        let after = &text[start + 1..];
        let found = names.iter().find(|n| {
            after.strip_prefix(n.as_str()).is_some_and(|rest| {
                rest.chars().next().is_none_or(|ch| !ch.is_alphanumeric() && ch != '_')
            })
        });
        if found.is_some_and(|n| n == name) {
            let unit = text[..start].encode_utf16().count();
            places.push(tags.iter().find(|(r, _)| r.contains(&unit)).map(|(_, uid)| uid.as_str()));
        }
        at = start + 1 + found.map_or(0, String::len);
    }
    if places.len() == drawn && !text.contains('`') {
        return places.get(nth).copied().flatten().map(str::to_string);
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut uids = tags.iter().filter_map(|(range, uid)| {
        let label = String::from_utf16(units.get(range.clone())?).ok()?;
        (label.trim().trim_start_matches('@').trim() == name).then_some(uid)
    });
    let first = uids.next()?;
    uids.all(|uid| uid == first).then(|| first.clone())
}

/// Draw text of `msg` that came from `text`; a clicked tag opens the profile of its own member.
fn mention_click_action(
    msg: &ChatMessage,
    text: &str,
    draw: impl FnOnce() -> Option<String>,
) -> Option<BubbleAction> {
    DRAWN_MENTIONS.with(|d| *d.borrow_mut() = Some(DrawnMentions::default()));
    let name = with_mention_names(msg, text, draw);
    let drawn = DRAWN_MENTIONS.with(|d| d.borrow_mut().take()).unwrap_or_default();
    let name = name?;
    let uid = drawn.clicked.filter(|(clicked, _)| *clicked == name).and_then(|(_, nth)| {
        let same = drawn.names.iter().filter(|n| **n == name).count();
        clicked_mention_uid(msg, text, &name, nth, same)
    });
    Some(BubbleAction::OpenMentionProfile { name, uid })
}

/// Names tagged in `msg`, taken from `mentions` (live) or `meta/mentionsList` (history).
/// `pos`/`len` are UTF-16 offsets into the text, as produced by the Zalo web client.
/// `None` when the message carries no mention data.
fn mention_names(msg: &ChatMessage, text: &str) -> Option<Vec<String>> {
    let raw = msg.wire_ref.fields.get("mentions").or_else(|| {
        msg.history_source
            .as_ref()
            .and_then(|s| s.pointer("/meta/mentionsList"))
    });
    let Some(raw) = raw else {
        if let Some(rs) = msg
            .reply_to_sender
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "0" && !s.chars().all(|c| c.is_ascii_digit()))
        {
            if text.contains(&format!("@{rs}")) {
                return Some(vec![rs.to_string()]);
            }
        }
        return None;
    };
    let list: Vec<serde_json::Value> = match raw {
        serde_json::Value::Array(a) => a.clone(),
        serde_json::Value::String(s) => serde_json::from_str(s).ok()?,
        _ => return None,
    };
    let utf16: Vec<u16> = text.encode_utf16().collect();
    let num = |v: Option<&serde_json::Value>| {
        v.and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
            .map(|n| n as usize)
    };
    let mut names: Vec<String> = list
        .iter()
        .filter_map(|m| {
            let pos = num(m.get("pos"))?;
            let len = num(m.get("len"))?;
            let slice = utf16.get(pos..pos.checked_add(len)?)?;
            let name = String::from_utf16(slice).ok()?;
            let name = crate::text_norm::nfc(&name).into_owned();
            let name = name.trim().trim_start_matches('@').trim().to_string();
            (!name.is_empty()).then_some(name)
        })
        .collect();
    names.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    names.dedup();
    Some(names)
}

/// Render `f` with the tagged names of `msg` available to the inline parser.
fn with_mention_names<R>(msg: &ChatMessage, text: &str, f: impl FnOnce() -> R) -> R {
    let names = mention_names(msg, text);
    MENTION_NAMES.with(|m| *m.borrow_mut() = names);
    let out = f();
    MENTION_NAMES.with(|m| *m.borrow_mut() = None);
    out
}

pub fn parse_inline_md_runs_for_message(
    msg: &ChatMessage,
    text: &str,
    zalo_bold: bool,
) -> Vec<InlineMdRun> {
    with_mention_names(msg, text, || parse_inline_md_runs(text, zalo_bold))
}

pub fn parse_inline_md_runs(text: &str, zalo_bold: bool) -> Vec<InlineMdRun> {
    let mut runs: Vec<InlineMdRun> = Vec::new();
    let mut rest = text;

    while !rest.is_empty() {
        let next_bold = rest.find("**");
        let next_under = rest.find("__");
        let next_strike = rest.find("~~");
        let next_code = rest.find('`');
        let next_star = find_next_single_star(rest);
        let next_underscore = find_next_italic_underscore(rest);
        let next_mention = find_next_mention(rest);
        let next_bare_url = find_next_bare_url(rest);
        let next_link = rest.find('[').and_then(|lb| {
            let after_lb = &rest[lb + 1..];
            let rb = after_lb.find("](")?;
            let after_rb = &after_lb[rb + 2..];
            let rp = after_rb.find(')')?;
            Some((lb, lb + 1 + rb, lb + 1 + rb + 2 + rp))
        });

        let min_pos = [
            next_bold,
            next_under,
            next_strike,
            next_code,
            next_star,
            next_underscore,
            next_mention,
            next_bare_url,
            next_link.map(|(lb, _, _)| lb),
        ]
        .into_iter()
        .flatten()
        .min();
        let Some(pos) = min_pos else {
            push_plain_run(&mut runs, rest);
            break;
        };

        if pos > 0 {
            push_plain_run(&mut runs, &rest[..pos]);
            rest = &rest[pos..];
            continue;
        }

        if let Some((0, rb_idx, rp_idx)) = next_link {
            let label = &rest[1..rb_idx];
            let url = &rest[rb_idx + 2..rp_idx];
            runs.push(InlineMdRun::Link {
                label: label.trim_matches('*').trim_matches('`').to_string(),
                url: url.to_string(),
            });
            rest = &rest[rp_idx + 1..];
            continue;
        }

        if next_bare_url == Some(0) {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let raw_token = &rest[..end];
            let clean_url = raw_token.trim_end_matches(|c: char| {
                matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | ')' | ']' | '}' | '>')
            });
            if clean_url.len() > 8 {
                runs.push(InlineMdRun::Link {
                    label: clean_url.to_string(),
                    url: clean_url.to_string(),
                });
                rest = &rest[clean_url.len()..];
                continue;
            }
        }

        // Render @All and @Name mentions as styled chips/links in Zalo Blue
        if rest.starts_with('@') && next_mention == Some(0) {
            let after = &rest[1..];
            let is_all = after.starts_with("All")
                || after.starts_with("all")
                || after.starts_with("ALL")
                || after.starts_with("Tất cả")
                || after.starts_with("tất cả")
                || after.starts_with("Tat ca")
                || after.starts_with("tat ca");
            if is_all {
                let all_len = if after.starts_with("Tất cả") || after.starts_with("tất cả") {
                    "Tất cả".len()
                } else if after.starts_with("Tat ca") || after.starts_with("tat ca") {
                    6
                } else {
                    3
                };
                let next_char = after[all_len..].chars().next();
                if next_char.is_none_or(|ch| {
                    ch.is_whitespace() || matches!(ch, '.' | ',' | '!' | '?' | ':' | ';')
                }) {
                    runs.push(InlineMdRun::Mention(rest[..1 + all_len].to_string()));
                    rest = &after[all_len..];
                    continue;
                }
            }

            let known = MENTION_NAMES.with(|m| m.borrow().clone());
            if let Some(names) = &known {
                if let Some(name) = names.iter().find(|n| {
                    after.starts_with(n.as_str())
                        && after[n.len()..]
                            .chars()
                            .next()
                            .is_none_or(|ch| !ch.is_alphanumeric() && ch != '_')
                }) {
                    let mention_len = 1 + name.len();
                    runs.push(InlineMdRun::Mention(rest[..mention_len].to_string()));
                    rest = &rest[mention_len..];
                    continue;
                }
            }
            let max_words = if known.is_some() { 0 } else { 5 };

            let mut end_idx = 0;
            let mut word_count = 0;
            let mut prev_is_space = false;
            for (idx, ch) in after.char_indices() {
                if ch == '\n'
                    || ch == '\r'
                    || matches!(
                        ch,
                        ',' | '.'
                            | '!'
                            | '?'
                            | ':'
                            | ';'
                            | '('
                            | ')'
                            | '['
                            | ']'
                            | '"'
                            | '\''
                            | '`'
                            | '<'
                            | '>'
                    )
                {
                    break;
                }
                if ch.is_whitespace() {
                    word_count += 1;
                    if word_count >= max_words || prev_is_space {
                        break;
                    }
                    prev_is_space = true;
                } else {
                    if prev_is_space && !ch.is_uppercase() {
                        break;
                    }
                    prev_is_space = false;
                }
                end_idx = idx + ch.len_utf8();
            }
            let candidate_name = after[..end_idx].trim_end();
            if max_words > 0
                && !candidate_name.is_empty()
                && candidate_name.chars().next().is_some_and(char::is_alphanumeric)
            {
                let mention_len = 1 + candidate_name.len();
                runs.push(InlineMdRun::Mention(rest[..mention_len].to_string()));
                rest = &rest[mention_len..];
                continue;
            }
        }

        if rest.starts_with("**") {
            let after = &rest[2..];
            if let Some(end_b) = after.find("**") {
                runs.push(InlineMdRun::Bold(after[..end_b].to_string()));
                rest = &after[end_b + 2..];
                continue;
            }
        }

        if rest.starts_with("__") {
            let after = &rest[2..];
            if let Some(end_u) = after.find("__") {
                runs.push(InlineMdRun::Underline(after[..end_u].to_string()));
                rest = &after[end_u + 2..];
                continue;
            }
        }

        if rest.starts_with("~~") {
            let after = &rest[2..];
            if let Some(end_s) = after.find("~~") {
                runs.push(InlineMdRun::Strike(after[..end_s].to_string()));
                rest = &after[end_s + 2..];
                continue;
            }
        }
        if rest.starts_with('*') && !rest.starts_with("**") {
            if zalo_bold {
                if let Some((consumed, inner)) = try_consume_zalo_bold_span(rest) {
                    runs.push(InlineMdRun::Bold(inner.to_string()));
                    rest = &rest[consumed..];
                    continue;
                }
            }
            let after = &rest[1..];
            if let Some(end_i) = after.find('*') {
                if end_i > 0 && !zalo_bold {
                    runs.push(InlineMdRun::Italic(after[..end_i].to_string()));
                    rest = &after[end_i + 1..];
                    continue;
                }
            }
        }
        if rest.starts_with('_') && !rest.starts_with("__") && next_underscore == Some(0) {
            let after = &rest[1..];
            if let Some(end_i) = after.find('_') {
                let inner = &after[..end_i];
                if end_i > 0
                    && !inner.starts_with(char::is_whitespace)
                    && !inner.ends_with(char::is_whitespace)
                    && after.get(end_i..end_i + 2) != Some("__")
                {
                    runs.push(InlineMdRun::Italic(inner.to_string()));
                    rest = &after[end_i + 1..];
                    continue;
                }
            }
        }

        if rest.starts_with('`') {
            let after = &rest[1..];
            if let Some(end_c) = after.find('`') {
                runs.push(InlineMdRun::Code(after[..end_c].to_string()));
                rest = &after[end_c + 1..];
                continue;
            }
        }

        let mut chars = rest.chars();
        if let Some(ch) = chars.next() {
            let mut buf = [0u8; 4];
            push_plain_run(&mut runs, ch.encode_utf8(&mut buf));
            rest = chars.as_str();
        } else {
            break;
        }
    }

    runs
}

fn append_md_run_to_job(
    job: &mut egui::text::LayoutJob,
    run: &InlineMdRun,
    base_size: f32,
    base_color: Color32,
    pal: &ThemePalette,
) {
    match run {
        InlineMdRun::Plain(s) => job.append(
            s,
            0.0,
            egui::TextFormat {
                font_id: FontId::proportional(base_size),
                color: base_color,
                ..Default::default()
            },
        ),
        InlineMdRun::Bold(s) => job.append(
            s,
            0.0,
            egui::TextFormat {
                font_id: FontId::proportional(base_size + 0.4),
                color: if pal.is_dark {
                    Color32::WHITE
                } else {
                    pal.text_primary
                },
                ..Default::default()
            },
        ),
        InlineMdRun::Underline(s) => job.append(
            s,
            0.0,
            egui::TextFormat {
                font_id: FontId::proportional(base_size),
                color: base_color,
                underline: Stroke::new(1.0_f32, base_color),
                ..Default::default()
            },
        ),
        InlineMdRun::Strike(s) => job.append(
            s,
            0.0,
            egui::TextFormat {
                font_id: FontId::proportional(base_size),
                color: base_color.linear_multiply(0.75),
                strikethrough: Stroke::new(1.0_f32, base_color),
                ..Default::default()
            },
        ),
        InlineMdRun::Italic(s) => job.append(
            s,
            0.0,
            egui::TextFormat {
                font_id: FontId::proportional(base_size),
                color: base_color,
                italics: true,
                ..Default::default()
            },
        ),
        InlineMdRun::Code(s) => job.append(
            s,
            0.0,
            egui::TextFormat {
                font_id: FontId::monospace((base_size - 0.8).max(11.0)),
                color: pal.link_text,
                background: pal.code_bg,
                ..Default::default()
            },
        ),
        InlineMdRun::Mention(s) => job.append(
            s,
            0.0,
            egui::TextFormat {
                font_id: FontId::proportional(base_size),
                color: pal.link_text,
                ..Default::default()
            },
        ),
        InlineMdRun::Link { label, .. } => job.append(
            label,
            0.0,
            egui::TextFormat {
                font_id: FontId::proportional(base_size),
                color: pal.link_text,
                underline: Stroke::new(1.0_f32, pal.link_text),
                ..Default::default()
            },
        ),
    }
}

fn is_all_mention(mention_with_at: &str) -> bool {
    matches!(
        mention_with_at,
        "@All" | "@all" | "@ALL" | "@Tất cả" | "@tất cả" | "@Tat ca" | "@tat ca"
    )
}

fn render_markdown_inline_rich_opts(
    ui: &mut egui::Ui,
    text: &str,
    base_size: f32,
    base_color: Color32,
    pal: &ThemePalette,
    zalo_bold: bool,
    time_note: Option<&TimeNote>,
) -> Option<String> {
    let runs = parse_inline_md_runs(text, zalo_bold);
    let links: Vec<&str> = runs
        .iter()
        .filter_map(|r| match r {
            InlineMdRun::Link { url, .. }
                if url.starts_with("http://") || url.starts_with("https://") =>
            {
                Some(url.as_str())
            }
            _ => None,
        })
        .collect();
    let has_clickable_mention = runs
        .iter()
        .any(|r| matches!(r, InlineMdRun::Mention(s) if !is_all_mention(s)));

    if links.len() <= 1 && !has_clickable_mention && time_note.is_none() {
        let mut job = egui::text::LayoutJob::default();
        for run in &runs {
            append_md_run_to_job(&mut job, run, base_size, base_color, pal);
        }
        if let Some(&url) = links.first() {
            let resp = ui.add(egui::Label::new(job).wrap().sense(Sense::click()));
            if resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text_named(url)
                .clicked()
            {
                let _ = open_external_url(url);
            }
        } else {
            ui.add(egui::Label::new(job).wrap());
        }
        return None;
    }

    let mut clicked_mention: Option<String> = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let mut chunk = egui::text::LayoutJob::default();
        for run in &runs {
            match run {
                InlineMdRun::Link { label, url } => {
                    if !chunk.is_empty() {
                        ui.add(egui::Label::new(std::mem::take(&mut chunk)).wrap());
                    }
                    let mut link_job = egui::text::LayoutJob::default();
                    append_md_run_to_job(
                        &mut link_job,
                        &InlineMdRun::Link {
                            label: label.clone(),
                            url: url.clone(),
                        },
                        base_size,
                        base_color,
                        pal,
                    );
                    let resp = ui.add(egui::Label::new(link_job).wrap().sense(Sense::click()));
                    if resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text_named(url.as_str())
                        .clicked()
                    {
                        let _ = open_external_url(url);
                    }
                }
                InlineMdRun::Mention(s) if !is_all_mention(s) => {
                    if !chunk.is_empty() {
                        ui.add(egui::Label::new(std::mem::take(&mut chunk)).wrap());
                    }
                    let clean = s.trim_start_matches('@').to_string();
                    let nth = note_mention_drawn(&clean);
                    let mut m_job = egui::text::LayoutJob::default();
                    append_md_run_to_job(
                        &mut m_job,
                        &InlineMdRun::Mention(s.clone()),
                        base_size,
                        base_color,
                        pal,
                    );
                    let resp = ui.add(egui::Label::new(m_job).sense(Sense::click()));
                    if resp.hovered() {
                        ui.painter().rect_filled(
                            resp.rect.expand2(Vec2::new(2.0, 1.0)),
                            CornerRadius::same(4),
                            pal.primary.linear_multiply(0.10),
                        );
                    }
                    if resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text_named(format!("Xem thông tin {clean}"))
                        .clicked()
                    {
                        DRAWN_MENTIONS.with(|d| {
                            if let Some(drawn) = d.borrow_mut().as_mut() {
                                drawn.clicked = Some((clean.clone(), nth));
                            }
                        });
                        clicked_mention = Some(clean);
                    }
                }
                _ => {
                    append_md_run_to_job(&mut chunk, run, base_size, base_color, pal);
                }
            }
        }
        if !chunk.is_empty() {
            ui.add(egui::Label::new(chunk).wrap());
        }
        if let Some(note) = time_note {
            note.show_trailing(ui);
        }
    });
    clicked_mention
}

/// Bản có toggle: `enabled=false` → plaintext nguyên văn (không parse gì);
/// `zalo_bold` điều khiển `*đậm*` kiểu Zalo (xem consume_zalo_bold).
pub(super) fn render_chat_markdown_block_opts(
    ui: &mut egui::Ui,
    raw: &str,
    text_col: Color32,
    pal: &ThemePalette,
    MdOptions { enabled, zalo_bold }: MdOptions,
    time_note: Option<&TimeNote>,
) -> Option<String> {
    if !enabled {
        let raw = crate::text_norm::nfc(raw);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add(egui::Label::new(RichText::new(raw.as_ref()).role(TextRole::Body).color(text_col)).wrap());
            if let Some(note) = time_note {
                note.show_trailing(ui);
            }
        });
        return None;
    }
    let mut clicked_mention: Option<String> = None;
    let raw = crate::text_norm::nfc(raw);
    let blocks = split_md_blocks(&raw);
    let last_block = blocks.len().saturating_sub(1);
    for (block_idx, block) in blocks.into_iter().enumerate() {
        match block {
            MdBlock::Code { lang, body } => render_code_block(ui, &lang, &body, pal),
            MdBlock::Table { headers, rows } => {
                if let Some(m) = render_md_table(ui, &headers, &rows, text_col, pal, zalo_bold) {
                    clicked_mention = Some(m);
                }
            }
            MdBlock::Lines(lines) => {
                for (line_idx, line) in lines.iter().enumerate() {
                    let is_last = block_idx == last_block && line_idx + 1 == lines.len();
                    let note = time_note.filter(|_| is_last);
                    let trimmed = line.trim_end();
                    if trimmed.is_empty() {
                        ui.label(RichText::new(" ").role(TextRole::Body));
                        continue;
                    }
                    let t_start = trimmed.trim_start();
                    let line_hit = if let Some(h3) = t_start.strip_prefix("### ") {
                        render_markdown_inline_rich_opts(ui, h3, 15.0, text_col, pal, zalo_bold, note)
                    } else if let Some(h2) = t_start.strip_prefix("## ") {
                        render_markdown_inline_rich_opts(ui, h2, 16.0, text_col, pal, zalo_bold, note)
                    } else if let Some(h1) = t_start.strip_prefix("# ") {
                        render_markdown_inline_rich_opts(ui, h1, 17.0, text_col, pal, zalo_bold, note)
                    } else if let Some(quote) = t_start.strip_prefix("> ") {
                        ui.horizontal(|ui| {
                            let (bar_r, _) = ui.allocate_exact_size(Vec2::new(3.0, 16.0), Sense::hover());
                            ui.painter().rect_filled(bar_r, CornerRadius::same(2), pal.primary_hover);
                            render_markdown_inline_rich_opts(ui, quote, 13.8, text_col.linear_multiply(0.88), pal, zalo_bold, None)
                        })
                        .inner
                    } else if let Some((num, indent, body)) = parse_ordered_item(trimmed) {
                        ui.horizontal(|ui| {
                            ui.add_space(indent as f32 * 4.0);
                            ui.label(RichText::new(format!("{num}.")).role(TextRole::Body).color(text_col));
                            render_markdown_inline_rich_opts(ui, &body, 14.0, text_col, pal, zalo_bold, None)
                        })
                        .inner
                    } else if let Some(bullet) = t_start.strip_prefix("- ").or_else(|| t_start.strip_prefix("* ")) {
                        let bullet_line = format!("• {bullet}");
                        render_markdown_inline_rich_opts(ui, &bullet_line, 14.0, text_col, pal, zalo_bold, note)
                    } else {
                        render_markdown_inline_rich_opts(ui, trimmed, 14.0, text_col, pal, zalo_bold, note)
                    };
                    if line_hit.is_some() && clicked_mention.is_none() {
                        clicked_mention = line_hit;
                    }
                }
            }
        }
    }
    clicked_mention
}

/// Label of the copy button on a Markdown code block.
pub const CODE_COPY_LABEL: &str = "Sao chép";
/// Label shown briefly after the code block was copied.
pub const CODE_COPIED_LABEL: &str = "Đã chép";
/// Tooltip of the code block copy button.
pub const CODE_COPY_TOOLTIP: &str = "Sao chép đoạn code";
/// How long the copy button keeps showing [`CODE_COPIED_LABEL`], in seconds.
pub const CODE_COPIED_FEEDBACK_SECS: f64 = 1.5;

/// Copy-button label given the seconds elapsed since the last copy (`None` if never copied).
pub fn code_copy_label(secs_since_copy: Option<f64>) -> &'static str {
    match secs_since_copy {
        Some(dt) if (0.0..CODE_COPIED_FEEDBACK_SECS).contains(&dt) => CODE_COPIED_LABEL,
        _ => CODE_COPY_LABEL,
    }
}

fn render_code_block(ui: &mut egui::Ui, lang: &str, body: &str, pal: &ThemePalette) {
    let title = if lang.is_empty() { "code".to_string() } else { lang.to_string() };
    egui::Frame::new()
        .fill(pal.bg_input)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(10, 7))
        .stroke_inside()
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).role(TextRole::Caption).color(pal.text_muted).monospace());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let copied_key = ui.scope_id().with(("code_copy_at", body.len(), lang));
                    let now = ui.input(|i| i.time);
                    let copied_at = ui.data(|d| d.get_temp::<f64>(copied_key));
                    let label = code_copy_label(copied_at.map(|t| now - t));
                    let icon = if label == CODE_COPIED_LABEL { lucide::CHECK } else { lucide::COPY };
                    if ui
                        .small_button(RichText::new(format!("{icon} {label}")).color(pal.text_secondary)).widen_hit(ui)
                        .on_hover_text_named(CODE_COPY_TOOLTIP)
                        .clicked()
                    {
                        ui.ctx().copy_text(body.to_string());
                        ui.data_mut(|d| d.insert_temp(copied_key, now));
                    }
                    if let Some(t) = copied_at {
                        let remaining = CODE_COPIED_FEEDBACK_SECS - (now - t);
                        if remaining > 0.0 {
                            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(remaining));
                        }
                    }
                });
            });
            ui.add_space(2.0);
            ui.add(egui::Label::new(RichText::new(body).font(role_font(TextRole::Mono)).color(pal.primary_hover)).wrap());
        });
}

fn render_md_table(ui: &mut egui::Ui, headers: &[String], rows: &[Vec<String>], text_col: Color32, pal: &ThemePalette, zalo_bold: bool) -> Option<String> {
    let table_id = ui.next_auto_id().with(("md_table", headers.len(), rows.len()));
    let mut clicked_mention: Option<String> = None;
    egui::Frame::new()
        .fill(pal.bg_input)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 6))
        .stroke_inside()
        .show(ui, |ui| {
            egui::ScrollArea::horizontal()
                .id_salt(table_id.with("scroll"))
                .show(ui, |ui| {
                    egui::Grid::new(table_id)
                        .striped(true)
                        .spacing([10.0, 4.0])
                        .show(ui, |ui| {
                            for h in headers {
                                ui.label(RichText::new(h).role(TextRole::Body).color(text_col).strong());
                            }
                            ui.end_row();
                            for row in rows {
                                for cell in row {
                                    let hit = render_markdown_inline_rich_opts(
                                        ui, cell, 13.5, text_col, pal, zalo_bold, None,
                                    );
                                    if hit.is_some() && clicked_mention.is_none() {
                                        clicked_mention = hit;
                                    }
                                }
                                ui.end_row();
                            }
                        });
                });
        });
    clicked_mention
}

pub(super) fn same_message_cluster(a: &ChatMessage, b: &ChatMessage, is_group: bool) -> bool {
    if is_system_notice_message(a) || is_system_notice_message(b) {
        return false;
    }
    if a.is_outgoing != b.is_outgoing {
        return false;
    }
    if is_group && a.sender != b.sender {
        return false;
    }
    if should_show_time_divider(Some(a), b) {
        return false;
    }
    let a_ms = normalize_ts_ms(a.ts);
    let b_ms = normalize_ts_ms(b.ts);
    !(a_ms > 0 && b_ms > 0 && (b_ms - a_ms).abs() > 10 * 60 * 1000)
}

/// Cách render markdown của một bubble (truyền từ settings → ít đổi callsite nhất).
#[derive(Debug, Clone, Copy)]
pub(crate) struct MdOptions {
    pub enabled: bool,
    pub zalo_bold: bool,
}

impl Default for MdOptions {
    fn default() -> Self {
        Self { enabled: true, zalo_bold: true }
    }
}

/// Compute a bounded width for the single-photo loading placeholder so it never exceeds `max_text_width`.
fn photo_placeholder_width(max_text_width: f32) -> f32 {
    max_text_width
        .min(280.0)
        .max(110.0_f32.min(max_text_width))
}

/// Resolve the short single-line status text painted inside an unloaded photo placeholder box.
fn photo_placeholder_status_label() -> &'static str {
    "Đang tải hình ảnh..."
}

pub(super) struct MapCacheState<'a> {
    pub textures: &'a HashMap<String, TextureHandle>,
    pub loading: &'a mut HashSet<String>,
    pub failed: &'a mut HashMap<String, String>,
}

/// Default Slippy Map zoom level for inline chat bubble map previews.
pub(super) const INLINE_MAP_ZOOM: u8 = 15;

/// Paint a crisp vector red drop-pin whose bottom tip lands exactly at `tip`.
pub(super) fn paint_map_pin(painter: &egui::Painter, tip: Pos2) {
    painter.circle_filled(
        Pos2::new(tip.x, tip.y + 1.5),
        5.5,
        Color32::from_black_alpha(72),
    );
    let head_center = Pos2::new(tip.x, tip.y - 16.0);
    let radius = 9.5_f32;
    let pin_red = rgb(fixed::MAP_PIN);
    let pin_border = rgb(fixed::MAP_PIN_BORDER);

    let pointer = vec![
        Pos2::new(head_center.x - radius * 0.78, head_center.y + radius * 0.45),
        Pos2::new(head_center.x + radius * 0.78, head_center.y + radius * 0.45),
        tip,
    ];
    painter.add(egui::Shape::convex_polygon(
        pointer,
        pin_red,
        Stroke::new(1.0_f32, pin_border),
    ));
    painter.circle_filled(head_center, radius, pin_red);
    painter.circle_stroke(head_center, radius, Stroke::new(1.2_f32, pin_border));
    painter.circle_filled(head_center, 3.6, Color32::WHITE);
}

/// Paint a stylized vector map grid backdrop used while tiles are loading or offline.
pub(super) fn paint_map_fallback_grid(painter: &egui::Painter, rect: Rect, is_dark: bool) {
    let (bg, minor_road, major_road, park) = if is_dark {
        (
            rgb(fixed::MAP_DARK_BG),
            rgb(fixed::MAP_DARK_MINOR_ROAD),
            rgb(fixed::MAP_DARK_MAJOR_ROAD),
            rgba(fixed::MAP_DARK_PARK),
        )
    } else {
        (
            rgb(fixed::MAP_LIGHT_BG),
            rgb(fixed::MAP_LIGHT_MINOR_ROAD),
            rgb(fixed::MAP_LIGHT_MAJOR_ROAD),
            rgba(fixed::MAP_LIGHT_PARK),
        )
    };
    painter.rect_filled(rect, CornerRadius::same(8), bg);

    let park_rect = Rect::from_min_size(
        Pos2::new(
            rect.left() + rect.width() * 0.08,
            rect.top() + rect.height() * 0.14,
        ),
        Vec2::new(rect.width() * 0.24, rect.height() * 0.30),
    );
    painter.rect_filled(park_rect, CornerRadius::same(4), park);

    let step = 28.0_f32;
    let mut x = rect.left() + step;
    while x < rect.right() {
        painter.line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
            Stroke::new(1.0_f32, minor_road),
        );
        x += step;
    }
    let mut y = rect.top() + step;
    while y < rect.bottom() {
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0_f32, minor_road),
        );
        y += step;
    }
    painter.line_segment(
        [
            Pos2::new(rect.left(), rect.center().y + 12.0),
            Pos2::new(rect.right(), rect.center().y - 16.0),
        ],
        Stroke::new(3.0_f32, major_road),
    );
    painter.line_segment(
        [
            Pos2::new(rect.center().x - 24.0, rect.top()),
            Pos2::new(rect.center().x + 18.0, rect.bottom()),
        ],
        Stroke::new(2.5_f32, major_road),
    );
}

struct LocationCardStyle<'a> {
    sender_label: &'a str,
    time_label: &'a str,
    pal: &'a ThemePalette,
    text_col: Color32,
    meta_col: Color32,
    max_text_width: f32,
}

fn render_location_card(
    ui: &mut egui::Ui,
    loc: &crate::location::LocationData,
    style: &LocationCardStyle<'_>,
    map_cache: &mut MapCacheState<'_>,
) -> Option<BubbleAction> {
    let LocationCardStyle {
        sender_label,
        time_label,
        pal,
        text_col,
        meta_col,
        max_text_width,
    } = *style;
    let mut action = None;
    let map_w = max_text_width.clamp(220.0, 300.0);
    let map_h = (map_w * 0.56).clamp(136.0, 172.0);
    let req_w = 300u32;
    let req_h = 170u32;
    let key =
        crate::location::map_preview_cache_key(loc.lat, loc.lon, INLINE_MAP_ZOOM, req_w, req_h);

    if !map_cache.textures.contains_key(&key)
        && !map_cache.failed.contains_key(&key)
        && map_cache.loading.insert(key.clone())
    {
        let sent = WORKER_TX.get().is_some_and(|tx| {
            tx.send(WorkerCmd::FetchMapPreview {
                key: key.clone(),
                lat: loc.lat,
                lon: loc.lon,
                zoom: INLINE_MAP_ZOOM,
                width: req_w,
                height: req_h,
            })
            .is_ok()
        });
        if !sent {
            map_cache.loading.remove(&key);
            map_cache
                .failed
                .insert(key.clone(), "Kết nối nền không khả dụng".to_string());
        }
    }

    let (map_rect, map_resp) = ui.allocate_exact_size(Vec2::new(map_w, map_h), Sense::click());
    let painter = ui.painter().with_clip_rect(map_rect);
    let rounding = CornerRadius::same(8);

    let failed_err = map_cache.failed.get(&key).cloned();
    if let Some(tex) = map_cache.textures.get(&key) {
        painter.image(
            tex.id(),
            map_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        if map_resp.hovered() {
            painter.rect_filled(
                map_rect,
                rounding,
                Color32::from_black_alpha(24),
            );
        }
        paint_map_pin(&painter, map_rect.center());

        let attr_galley = ui.fonts_mut(|f| {
            f.layout_no_wrap(
                "© OpenStreetMap".to_string(),
                role_font(TextRole::Caption),
                rgb(fixed::MAP_ATTRIBUTION_TEXT),
            )
        });
        let pill_size = attr_galley.size() + Vec2::new(8.0, 4.0);
        let pill_rect = Rect::from_min_size(
            Pos2::new(
                map_rect.right() - pill_size.x - 4.0,
                map_rect.bottom() - pill_size.y - 4.0,
            ),
            pill_size,
        );
        painter.rect_filled(
            pill_rect,
            CornerRadius::same(4),
            Color32::from_white_alpha(205),
        );
        painter.galley(
            pill_rect.min + Vec2::new(4.0, 2.0),
            attr_galley,
            rgb(fixed::MAP_ATTRIBUTION_TEXT),
        );
    } else {
        paint_map_fallback_grid(&painter, map_rect, pal.is_dark);
        paint_map_pin(&painter, map_rect.center() - Vec2::new(0.0, 8.0));
        let status_text = if failed_err.is_some() {
            "Không tải được bản đồ"
        } else {
            "Đang tải bản đồ…"
        };
        let badge_galley = ui.fonts_mut(|f| {
            f.layout_no_wrap(
                status_text.to_string(),
                role_font(TextRole::Caption),
                Color32::WHITE,
            )
        });
        let badge_size = badge_galley.size() + Vec2::new(14.0, 6.0);
        let badge_rect = Rect::from_center_size(
            Pos2::new(map_rect.center().x, map_rect.bottom() - 18.0),
            badge_size,
        );
        painter.rect_filled(
            badge_rect,
            CornerRadius::same(10),
            Color32::from_black_alpha(185),
        );
        painter.galley(
            badge_rect.min + Vec2::new(7.0, 3.0),
            badge_galley,
            Color32::WHITE,
        );
    }

    painter.rect_stroke(map_rect, rounding, Stroke::new(1.0_f32, pal.border), egui::StrokeKind::Inside);

    if map_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if map_resp.clicked() {
        action = Some(BubbleAction::OpenMapPopup {
            lat: loc.lat,
            lon: loc.lon,
            title: loc.label.clone(),
            address: loc.address.clone(),
            sender: sender_label.to_string(),
            time: time_label.to_string(),
        });
    }

    ui.add_space(6.0);

    let title_str = loc
        .label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Vị trí được chia sẻ");
    ui.label(
        RichText::new(format!("{} {title_str}", lucide::PIN))
            .role(TextRole::Body)
            .strong()
            .color(text_col),
    );
    if let Some(addr) = loc
        .address
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != title_str)
    {
        ui.label(RichText::new(addr).role(TextRole::Label).color(meta_col));
    }
    let coords_text = crate::location::format_coords(loc.lat, loc.lon);
    ui.label(
        RichText::new(format!("Tọa độ ({coords_text})"))
            .role(TextRole::Label)
            .color(meta_col),
    );

    ui.add_space(5.0);

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
        if ui
            .small_button(format!("{} Mở rộng", lucide::SEARCH)).widen_hit(ui)
            .clicked()
        {
            action = Some(BubbleAction::OpenMapPopup {
                lat: loc.lat,
                lon: loc.lon,
                title: loc.label.clone(),
                address: loc.address.clone(),
                sender: sender_label.to_string(),
                time: time_label.to_string(),
            });
        }
        if ui
            .small_button(format!("{} Google Maps", lucide::EXTERNAL_LINK)).widen_hit(ui)
            .clicked()
        {
            let _ = open_external_url(&crate::location::google_maps_url(loc.lat, loc.lon));
        }
        if ui
            .small_button(format!("{} Sao chép", lucide::COPY)).widen_hit(ui)
            .clicked()
        {
            ui.ctx().copy_text(coords_text.clone());
        }
        if failed_err.is_some()
            && ui
                .small_button(format!("{} Thử tải lại", lucide::REFRESH)).widen_hit(ui)
                .clicked()
        {
            map_cache.failed.remove(&key);
            if map_cache.loading.insert(key.clone()) {
                let sent = WORKER_TX.get().is_some_and(|tx| {
                    tx.send(WorkerCmd::FetchMapPreview {
                        key: key.clone(),
                        lat: loc.lat,
                        lon: loc.lon,
                        zoom: INLINE_MAP_ZOOM,
                        width: req_w,
                        height: req_h,
                    })
                    .is_ok()
                });
                if !sent {
                    map_cache.loading.remove(&key);
                    map_cache
                        .failed
                        .insert(key.clone(), "Kết nối nền không khả dụng".to_string());
                }
            }
        }
    });

    action
}

/// Replace bracketed media markers and raw sticker tokens with readable labels.
///
/// Whitespace between tokens is kept verbatim so multi-line messages keep their line
/// breaks and blank lines; only the leading and trailing whitespace is trimmed.
fn sanitize_message_markers(text: &str) -> String {
    let replaced = crate::text_norm::nfc(text)
        .replace("[Hình ảnh]", "Hình ảnh")
        .replace("[Tập tin]", "Tập tin");
    let mut out = String::with_capacity(replaced.len());
    for piece in replaced.trim().split_inclusive(char::is_whitespace) {
        let token = piece.trim_end_matches(char::is_whitespace);
        if token.contains("#ami_") || (token.starts_with("[^") && token.ends_with("^]")) {
            out.push_str("Nhãn dán");
            out.push_str(&piece[token.len()..]);
        } else {
            out.push_str(piece);
        }
    }
    out
}

/// Width of the contact card content inside its bubble.
const CONTACT_CARD_WIDTH: f32 = 280.0;

/// Contact card: avatar, name and phone number with a copy button.
fn render_contact_card(
    ui: &mut egui::Ui,
    msg: &ChatMessage,
    pal: &ThemePalette,
    max_text_width: f32,
    sticker_textures: &HashMap<String, TextureHandle>,
    loading_stickers: &mut HashSet<String>,
    failed_stickers: &HashMap<String, (u8, std::time::Instant)>,
) {
    let non_empty = |v: Option<&'_ str>| v.map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    let detail = non_empty(msg.link_desc.as_deref());
    let name = non_empty(msg.link_title.as_deref())
        .or_else(|| detail.clone())
        .or_else(|| non_empty(strip_recall_prefix(msg.text.trim()).strip_prefix(crate::contact_card::CONTACT_TEXT_PREFIX)))
        .unwrap_or_else(|| "Người dùng Zalo".to_string());
    egui::Frame::new()
        .fill(pal.bg_elevated)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .stroke_inside()
        .show(ui, |ui| {
            ui.set_width((max_text_width.min(CONTACT_CARD_WIDTH) - 22.0).max(0.0));
            ui.horizontal(|ui| {
                let size = Vec2::splat(44.0);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let mut texture = None;
                if let Some(url) = msg.link_thumb.as_deref().filter(|u| u.starts_with("https://") || u.starts_with("http://")) {
                    let key = crate::gui::thumb_cache_key(url);
                    crate::gui::queue_sticker_fetch(
                        sticker_textures,
                        loading_stickers,
                        failed_stickers,
                        key.clone(),
                        url.to_string(),
                    );
                    texture = sticker_textures.get(&key).filter(|t| t.resolution()[0] > 2 && t.resolution()[1] > 2);
                }
                if let Some(tex) = texture {
                    let [tw, th] = tex.resolution();
                    egui::Image::new(tex)
                        .uv(cover_uv_for(tw as f32, th as f32, 1.0))
                        .fit_to_exact_size(size)
                        .maintain_aspect_ratio(false)
                        .corner_radius(CornerRadius::from(size.x / 2.0))
                        .paint_at(ui, rect);
                } else {
                    ui.painter().circle_filled(rect.center(), size.x / 2.0, pal.border);
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        lucide::USER,
                        role_font(TextRole::Title),
                        pal.text_muted,
                    );
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(
                        egui::Label::new(
                            RichText::new(&name).role(TextRole::Body).color(pal.text_primary).strong(),
                        )
                        .truncate(),
                    );
                    if let Some(detail) = detail.as_deref().filter(|d| *d != name) {
                        ui.add(
                            egui::Label::new(
                                RichText::new(detail).role(TextRole::Body).color(pal.text_primary),
                            )
                            .wrap(),
                        );
                    }
                    ui.label(
                        RichText::new(crate::contact_card::CONTACT_LINK_SRC)
                            .role(TextRole::Caption)
                            .color(pal.text_muted),
                    );
                });
            });
            if let Some(phone) = detail.filter(|d| crate::contact_card::is_phone_number(d)) {
                ui.add_space(4.0);
                if ui
                    .small_button(format!("{} Sao chép số", lucide::COPY))
                    .widen_hit(ui)
                    .clicked()
                {
                    ui.ctx().copy_text(phone);
                }
            }
        });
}

pub(super) struct MessageBodyOpts<'a> {
    pub thread_name: &'a str,
    pub pal: &'a ThemePalette,
    pub outgoing: bool,
    pub max_text_width: f32,
    pub preview: Option<&'a str>,
    pub preview_page: Option<(&'a TextureHandle, usize)>,
    pub preview_loading: bool,
    pub preview_error: Option<&'a str>,
    pub saved_path: Option<&'a std::path::Path>,
    pub time_note: Option<&'a TimeNote>,
    pub photo_bleed: Option<PhotoBleed>,
    pub md: MdOptions,
}

/// Send time and delivery state of a bubble. A file card draws it in its own header and marks it
/// `placed`; every other body leaves it to the bubble foot.
pub(super) struct TimeNote {
    text: String,
    color: Color32,
    hover: &'static str,
    /// Below one while "Đã xem" lights up, see [`read_receipt_opacity`].
    opacity: f32,
    placed: std::cell::Cell<bool>,
}

impl TimeNote {
    fn new(text: String, color: Color32, hover: &'static str) -> Self {
        Self { text, color, hover, opacity: 1.0, placed: std::cell::Cell::new(false) }
    }

    fn with_opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }

    fn show(&self, ui: &mut egui::Ui, role: TextRole) {
        let color = self.color.gamma_multiply(self.opacity);
        let text = RichText::new(&self.text).role(role).color(color);
        let label = ui.add(egui::Label::new(text).extend());
        if !self.hover.is_empty() {
            label.on_hover_text_named(self.hover);
        }
    }

    fn inline_width(ui: &egui::Ui, text: &str) -> f32 {
        let font = role_font(TextRole::Caption);
        let galley = ui.fonts_mut(|f| f.layout_no_wrap(text.to_string(), font, Color32::WHITE));
        galley.size().x.ceil() + TIME_NOTE_GAP
    }

    /// Place the note after the last text row, against the right edge. Call it last inside a
    /// wrapping row: without room beside the text it moves to a row of its own.
    fn show_trailing(&self, ui: &mut egui::Ui) {
        let right = ui.max_rect().right();
        let font = role_font(TextRole::Caption);
        let size = ui
            .fonts_mut(|f| f.layout_no_wrap(self.text.clone(), font, Color32::WHITE))
            .size();
        let slot = Vec2::new(Self::inline_width(ui, &self.text), size.y);
        let (slot, _) = ui.allocate_exact_size(slot, Sense::hover());
        let rect = Rect::from_min_size(Pos2::new(right - size.x, slot.top()), size);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        self.show(&mut child, TextRole::Caption);
        self.placed.set(true);
    }
}

/// Space kept between the message text and a time on the same row.
const TIME_NOTE_GAP: f32 = 10.0;

/// Time and delivery status under an outgoing message, with its colour.
fn outgoing_status(
    msg: &ChatMessage,
    is_latest_outgoing: bool,
    pal: &ThemePalette,
) -> (String, Color32) {
    use crate::message_model::DeliveryState;
    let (text, color) = match msg.delivery {
        DeliveryState::Pending => (format!("{} · Đang gửi…", msg.time), pal.text_muted),
        DeliveryState::Failed => (format!("{} · Lỗi gửi", msg.time), pal.danger_text),
        DeliveryState::DeliveryUnknown => {
            (format!("{} · Chưa rõ đã gửi", msg.time), pal.danger_text)
        }
        DeliveryState::Read if is_latest_outgoing => {
            (format!("{} · Đã xem", msg.time), pal.primary_text)
        }
        _ if is_latest_outgoing => (format!("{} · Đã nhận", msg.time), pal.bubble_out_meta),
        _ => (msg.time.clone(), pal.bubble_out_meta),
    };
    (with_edited_mark(msg, text), color)
}

/// Opacity of the status of the latest outgoing message. It lights up when the message is read
/// while on screen; a message already read when it is first drawn does not animate.
fn read_receipt_opacity(ui: &egui::Ui, msg: &ChatMessage) -> f32 {
    let read = msg.delivery == crate::message_model::DeliveryState::Read;
    let secs = crate::chat_motion::READ_SECS * super::theme::animation_scale(ui);
    let shown = ui.ctx().animate_value_with_time(
        Id::unique(("read_receipt", &msg.id)),
        if read { 1.0 } else { 0.0 },
        secs,
    );
    if read {
        0.25 + 0.75 * egui::emath::easing::quadratic_in_out(shown)
    } else {
        1.0
    }
}

fn with_edited_mark(msg: &ChatMessage, text: String) -> String {
    if msg.edited {
        format!("{text} · (đã sửa)")
    } else {
        text
    }
}

pub(super) struct MessageBodyMedia<'a, 'b> {
    pub sticker_textures: &'a HashMap<String, TextureHandle>,
    pub loading_stickers: &'b mut HashSet<String>,
    pub failed_stickers: &'a HashMap<String, (u8, std::time::Instant)>,
    pub emoji_textures: &'a HashMap<String, TextureHandle>,
    pub album: &'a [(usize, &'a ChatMessage)],
}

pub(super) fn render_message_body(
    ui: &mut egui::Ui,
    msg: &ChatMessage,
    opts: &MessageBodyOpts<'_>,
    media: &mut MessageBodyMedia<'_, '_>,
    map_cache: &mut MapCacheState<'_>,
) -> Option<BubbleAction> {
    let MessageBodyOpts {
        thread_name,
        pal,
        outgoing,
        max_text_width,
        preview,
        preview_page,
        preview_loading,
        preview_error,
        saved_path,
        time_note,
        photo_bleed,
        md,
    } = *opts;
    let sticker_textures = media.sticker_textures;
    let loading_stickers = &mut *media.loading_stickers;
    let failed_stickers = media.failed_stickers;
    let emoji_textures = media.emoji_textures;
    let album = media.album;
    let mut body_action = None;
    let (text_col, meta_col) = if outgoing {
        (pal.bubble_out_text, pal.bubble_out_meta)
    } else {
        (pal.bubble_in_text, pal.bubble_in_meta)
    };

    let trimmed_text = msg.text.trim();
    if trimmed_text == crate::chat::VANISH_EXPIRED_TEXT {
        ui.label(
            RichText::new(format!("{} {}", lucide::BAN, crate::chat::VANISH_EXPIRED_TEXT))
                .color(meta_col)
                .italics()
                .role(TextRole::Body),
        );
        return None;
    }
    if trimmed_text == "[Tin nhắn đã thu hồi]"
        || (msg.is_outgoing && trimmed_text.starts_with("[Đã thu hồi]"))
    {
        ui.label(
            RichText::new(format!("{} Tin nhắn đã được thu hồi", lucide::BAN))
                .color(meta_col)
                .italics()
                .role(TextRole::Body),
        );
        return None;
    }
    let is_e2ee = msg
        .history_source
        .as_ref()
        .and_then(|v| v.get("isE2EE"))
        .and_then(|x| x.as_i64())
        == Some(1)
        || trimmed_text.contains("[Mã hóa đầu cuối]");
    if is_e2ee {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("{} Mã hóa đầu cuối", lucide::LOCK))
                    .role(TextRole::Label)
                    .color(meta_col)
                    .strong(),
            );
        });
        ui.add_space(2.0);
    }
    let is_anti_recalled = !msg.is_outgoing && trimmed_text.starts_with("[Đã thu hồi]");
    if is_anti_recalled {
        let badge_bg = pal.warning_bg;
        let badge_fg = pal.warning;
        egui::Frame::new()
            .fill(badge_bg)
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!("{} Đã thu hồi (giữ lại)", lucide::SHIELD_CHECK))
                        .role(TextRole::Label)
                        .color(badge_fg)
                        .strong(),
                );
            });
        ui.add_space(4.0);
    }

    let sender_label = if msg.is_outgoing {
        "Bạn".to_string()
    } else if !msg.sender.is_empty() && msg.sender != "0" {
        msg.sender.clone()
    } else {
        thread_name.to_string()
    };

    // Dedicated inline Photo Card when the message is an uploaded/received Zalo photo (#72)
    let is_zalo_photo = is_zalo_photo_message(msg);
    let photo_bleed = photo_bleed.map(|b| PhotoBleed { top: b.top && !is_e2ee, ..b });
    if is_zalo_photo && album.len() >= 2 {
        return render_photo_album_grid(
            ui,
            album,
            &sender_label,
            pal,
            text_col,
            max_text_width,
            sticker_textures,
            loading_stickers,
            failed_stickers,
            emoji_textures,
            photo_bleed,
            time_note,
            md,
        );
    }
    if is_zalo_photo {
        if let Some(thumb_url) = photo_effective_url(msg, failed_stickers) {
            let key = crate::gui::thumb_cache_key(thumb_url);
            crate::gui::queue_sticker_fetch(
                sticker_textures,
                loading_stickers,
                failed_stickers,
                key.clone(),
                thumb_url.to_string(),
            );
            let open_target = photo_open_target(msg, thumb_url);
            let title_label = msg
                .link_title
                .as_deref()
                .map(str::trim)
                .filter(|t| {
                    !t.is_empty()
                        && !t.starts_with("http://")
                        && !t.starts_with("https://")
                        && !t.ends_with(".zdn.vn")
                        && !t.ends_with(".zadn.vn")
                        && !t.ends_with(".dlfl.vn")
                        && !t.contains("zpcloud")
                        && !t.contains("zpg-r")
                        && !t.contains("photo-stal")
                        && !t.contains("photo-zmp")
                })
                .unwrap_or("Hình ảnh")
                .to_string();

            let (min_w, max_w) = match photo_bleed {
                Some(bleed) => {
                    let outer = max_text_width + bleed.pad.x * 2.0;
                    (outer, outer)
                }
                None => (PHOTO_MIN_FRAME_WIDTH, max_text_width),
            };
            let mut time_below = false;

            if let Some(tex) = sticker_textures.get(&key) {
                crate::gui::mark_texture_used(&key);
                let [tw, th] = tex.resolution();
                if (tw <= 2 || th <= 2) && !thumb_url.starts_with("backup-media:") {
                    // Expired or empty tombstone image on Zalo CDN (e.g. 1x1 jpeg)
                    let ph_w = max_text_width.min(260.0).clamp(110.0, 260.0);
                    let ph_frame = egui::Frame::new()
                        .fill(text_col.linear_multiply(0.05))
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(16, 14))
                        .stroke_inside()
                        .show(ui, |ui| {
                            ui.set_min_width(ph_w);
                            ui.vertical_centered(|ui| {
                                let (ir, _) =
                                    ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                                draw_icon_image(
                                    ui.painter(),
                                    ir.center(),
                                    22.0,
                                    text_col.linear_multiply(0.4),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new("Ảnh đã hết hạn trên Zalo")
                                        .role(TextRole::Label)
                                        .color(text_col.linear_multiply(0.6)),
                                );
                            });
                        });
                    if ui
                        .interact(
                            ph_frame.response.rect,
                            Id::unique(("photo_exp_click", &msg.id, msg.ts)),
                            Sense::click(),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text_named("Bấm để thử mở liên kết ảnh gốc")
                        .clicked()
                    {
                        let _ = open_external_url(&open_target);
                    }
                } else {
                    let src = media_source_size(msg, Some([tw, th])).unwrap_or(Vec2::splat(1.0));
                    let image = photo_display_size(src, max_w);
                    let frame = photo_frame_size(image, min_w, max_w);
                    let need = image * ui.ctx().pixels_per_point();
                    let shown = sharpest_photo_texture(
                        msg,
                        (thumb_url, &key, tex),
                        need,
                        sticker_textures,
                        loading_stickers,
                        failed_stickers,
                    );
                    let (rect, resp) = allocate_photo_frame(ui, frame, photo_bleed);
                    let corners = photo_corners(photo_bleed);
                    paint_photo(ui, shown.texture, rect, image, corners, pal);
                    let resp = resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text_named("Bấm để xem ảnh phóng to trong ứng dụng");
                    ui.painter().rect_stroke(
                        resp.rect,
                        corners,
                        Stroke::new(
                            if resp.hovered() { 1.6_f32 } else { 1.0_f32 },
                            if resp.hovered() {
                                pal.primary
                            } else {
                                pal.border
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );
                    // Pointer-in-rect rather than `hovered()`: the save button on top steals
                    // hover, and the dimmed overlay should not flicker off under it.
                    if ui.rect_contains_pointer(resp.rect) {
                        ui.painter().rect_filled(
                            resp.rect,
                            corners,
                            Color32::from_black_alpha(88),
                        );
                    }
                    if shown.sharper_loading && (tw as f32) < need.x * 0.5 {
                        photo_corner_label(ui, resp.rect, "Đang tải ảnh nét…");
                    }
                    time_below = !photo_time_fits_inside(frame);
                    if photo_bleed.is_none() && !msg.time.is_empty() && !time_below {
                        let ts_text = if msg.edited {
                            format!("{} · đã sửa", msg.time)
                        } else {
                            msg.time.clone()
                        };
                        let ts_size = ui
                            .fonts_mut(|f| {
                                f.layout_no_wrap(
                                    ts_text.clone(),
                                    role_font(TextRole::Caption),
                                    Color32::WHITE,
                                )
                                .size()
                            });
                        let pill_sz = Vec2::new(ts_size.x + 12.0, (ts_size.y + 4.0).max(18.0));
                        let pill_rect = Rect::from_min_size(
                            Pos2::new(
                                resp.rect.right() - pill_sz.x - 8.0,
                                resp.rect.bottom() - pill_sz.y - 7.0,
                            ),
                            pill_sz,
                        );
                        ui.painter().rect_filled(
                            pill_rect,
                            CornerRadius::same(8),
                            Color32::from_black_alpha(180),
                        );
                        ui.painter().text(
                            pill_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            ts_text,
                            role_font(TextRole::Caption),
                            Color32::WHITE,
                        );
                    }
                    if media_save_overlay(ui, resp.rect, Id::unique(("photo_save", &msg.id, msg.ts))) {
                        body_action = Some(BubbleAction::SaveMedia {
                            url: open_target.clone(),
                            file_name: title_label.clone(),
                        });
                    } else if resp.clicked() {
                        body_action = Some(BubbleAction::OpenImagePopup {
                            tex_key: shown.key,
                            full_url: open_target,
                            title: title_label,
                            sender: sender_label,
                            time: msg.time.clone(),
                        });
                    }
                }
            } else {
                let exhausted = crate::gui::is_sticker_fetch_exhausted(failed_stickers, &key);
                let retrying = !exhausted && failed_stickers.contains_key(&key);
                let disp = match media_source_size(msg, None) {
                    Some(src) => {
                        let frame = photo_frame_size(photo_display_size(src, max_w), min_w, max_w);
                        time_below = !photo_time_fits_inside(frame);
                        frame
                    }
                    None => Vec2::new(photo_placeholder_width(max_w).max(min_w).min(max_w), 150.0),
                };
                let (rect, resp) = allocate_photo_frame(ui, disp, photo_bleed);
                let corners = photo_corners(photo_bleed);
                let is_hover = resp.hovered();
                let bg_col = if is_hover {
                    text_col.linear_multiply(0.09)
                } else {
                    text_col.linear_multiply(0.05)
                };
                let stroke_col = if is_hover { pal.primary } else { pal.border };
                ui.painter().rect_filled(rect, corners, bg_col);
                ui.painter().rect_stroke(
                    rect,
                    corners,
                    Stroke::new(1.0_f32, stroke_col),
                    egui::StrokeKind::Inside,
                );

                let icon_center = rect.center() - Vec2::new(0.0, if exhausted { 20.0 } else { 14.0 });
                draw_icon_image(
                    ui.painter(),
                    icon_center,
                    26.0,
                    text_col.linear_multiply(0.45),
                );
                let clipped = ui.painter().with_clip_rect(rect.shrink(6.0));
                if exhausted && thumb_url.starts_with("backup-media:") {
                    clipped.text(
                        rect.center() + Vec2::new(0.0, 12.0),
                        egui::Align2::CENTER_CENTER,
                        "Lưu tệp ảnh đã khôi phục",
                        role_font(TextRole::Label),
                        pal.link_text,
                    );
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        body_action = Some(BubbleAction::SaveMedia {
                            url: open_target,
                            file_name: title_label,
                        });
                    }
                } else if exhausted {
                    let on_drive = super::drive_files::is_on_drive(ui.ctx(), &msg.id);
                    let (state, hint, tip) = if on_drive {
                        ("Ảnh nằm trên Google Drive", "Nhấn để tải về", "Tải ảnh từ Google Drive")
                    } else {
                        (
                            "Ảnh không khả dụng hoặc đã hết hạn",
                            "↻ Nhấn để thử tải lại",
                            "Ảnh lỗi hoặc đã hết hạn trên Zalo · Nhấn để thử tải lại",
                        )
                    };
                    clipped.text(
                        rect.center() + Vec2::new(0.0, 10.0),
                        egui::Align2::CENTER_CENTER,
                        state,
                        role_font(TextRole::Label),
                        text_col.linear_multiply(0.75),
                    );
                    clipped.text(
                        rect.center() + Vec2::new(0.0, 29.0),
                        egui::Align2::CENTER_CENTER,
                        hint,
                        role_font(TextRole::Caption),
                        pal.link_text,
                    );
                    if resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text_named(tip)
                        .clicked()
                    {
                        body_action = Some(BubbleAction::RetryMediaFetch {
                            key,
                            url: thumb_url.to_string(),
                        });
                    }
                } else if retrying {
                    clipped.text(
                        rect.center() + Vec2::new(0.0, 20.0),
                        egui::Align2::CENTER_CENTER,
                        "Đang thử tải lại ảnh...",
                        role_font(TextRole::Label),
                        text_col.linear_multiply(0.7),
                    );
                    if resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text_named("Nhấn để thử tải lại ngay")
                        .clicked()
                    {
                        body_action = Some(BubbleAction::RetryMediaFetch {
                            key,
                            url: thumb_url.to_string(),
                        });
                    }
                } else {
                    clipped.text(
                        rect.center() + Vec2::new(0.0, 20.0),
                        egui::Align2::CENTER_CENTER,
                        photo_placeholder_status_label(),
                        role_font(TextRole::Label),
                        text_col.linear_multiply(0.7),
                    );
                    if resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text_named("Đang tải ảnh · Bấm để xem ảnh phóng to")
                        .clicked()
                    {
                        body_action = Some(BubbleAction::OpenImagePopup {
                            tex_key: key,
                            full_url: open_target,
                            title: title_label,
                            sender: sender_label,
                            time: msg.time.clone(),
                        });
                    }
                }
            }
            if time_below && photo_bleed.is_none() && !msg.time.is_empty() {
                photo_time_below(ui, msg, outgoing, max_text_width, pal);
            }
            if let Some(cap) = extract_photo_user_caption(msg) {
                ui.add_space(5.0);
                let cap = crate::chat::text_emoticons_to_emoji(cap);
                if let Some(name) =
                    render_chat_markdown_block_opts(ui, &cap, text_col, pal, md, time_note)
                {
                    if body_action.is_none() {
                        body_action = Some(BubbleAction::OpenMentionProfile { name, uid: None });
                    }
                }
            }
            return body_action;
        }
    }
    // Classified File / Video / Voice / Doc Attachment Card (#74 follow-up)
    if let Some(kind) = classify_attachment(msg) {
        let clean_text = strip_recall_prefix(trimmed_text);
        let url_str = msg.link_url.as_deref().unwrap_or_default();
        let resolved_file_name = crate::chat::resolve_attachment_file_name(
            msg.link_title.as_deref(),
            clean_text,
            url_str,
        );
        return render_attachment_card(
            ui,
            msg,
            kind,
            &resolved_file_name,
            text_col,
            pal,
            max_text_width,
            sticker_textures,
            loading_stickers,
            failed_stickers,
            DocumentPreview {
                preview,
                preview_page,
                preview_loading,
                preview_error,
                saved_path,
                time_note,
            },
        );
    }

    // Compact structured cards for Location, Contact, Poll/Vote, and Album messages.
    let card_text = strip_recall_prefix(trimmed_text);
    if let Some(loc) = msg
        .resolved_location()
        .filter(|_| extract_oa_card_view(msg).is_none())
    {
        let display_text = if let Some(stripped) = msg.text.strip_prefix("[Đã thu hồi] ") {
            stripped
        } else {
            &msg.text
        };
        let trimmed_display = display_text.trim();
        let coords = crate::location::format_coords(loc.lat, loc.lon);
        let has_extra_text = !trimmed_display.is_empty()
            && trimmed_display != "[Vị trí]"
            && trimmed_display != loc.summary_text()
            && trimmed_display != format!("Tọa độ ({coords})");
        let mut mention_action = None;
        if has_extra_text {
            let shown = crate::chat::text_emoticons_to_emoji(display_text);
            mention_action = mention_click_action(msg, display_text, || {
                render_chat_markdown_block_opts(ui, &shown, text_col, pal, md, None)
            });
            ui.add_space(6.0);
        }
        let sender_label = if outgoing {
            "Tôi"
        } else if !msg.sender.trim().is_empty() {
            msg.sender.as_str()
        } else {
            thread_name
        };
        let card_style = LocationCardStyle {
            sender_label,
            time_label: &msg.time,
            pal,
            text_col,
            meta_col,
            max_text_width,
        };
        let map_action = render_location_card(ui, &loc, &card_style, map_cache);
        return map_action.or(mention_action);
    }
    if msg.kind == crate::message_model::MessageKind::Location
        || card_text.starts_with("[Vị trí]")
    {
        egui::Frame::new()
            .fill(pal.bg_elevated)
            .stroke(Stroke::new(1.0_f32, pal.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(10, 7))
            .stroke_inside()
            .show(ui, |ui| {
                ui.set_max_width(max_text_width);
                ui.label(
                    RichText::new(format!("{} Vị trí đã chia sẻ", lucide::MAP_PIN))
                        .role(TextRole::Body)
                        .color(text_col)
                        .strong(),
                );
                let detail = card_text.strip_prefix("[Vị trí]").unwrap_or(card_text).trim();
                if !detail.is_empty() {
                    ui.add(egui::Label::new(RichText::new(detail).role(TextRole::Label).color(meta_col)).wrap());
                }
            });
        return None;
    }
    if msg.kind == crate::message_model::MessageKind::Contact {
        render_contact_card(
            ui,
            msg,
            pal,
            max_text_width,
            sticker_textures,
            loading_stickers,
            failed_stickers,
        );
        return None;
    }
    if card_text.starts_with("[Khảo sát]")
        || card_text.starts_with("[Bình chọn]")
        || card_text.starts_with("[Album]")
    {
        let title_tag = if card_text.starts_with("[Album]") {
            format!("{} Album ảnh", lucide::IMAGE)
        } else {
            format!("{} Bình chọn nhóm", lucide::VOTE)
        };
        let rest = card_text
            .split_once(']')
            .map(|(_, r)| r.trim())
            .unwrap_or(card_text);
        egui::Frame::new()
            .fill(pal.bg_elevated)
            .stroke(Stroke::new(1.0_f32, pal.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(10, 7))
            .stroke_inside()
            .show(ui, |ui| {
                ui.set_max_width(max_text_width);
                ui.label(RichText::new(title_tag).role(TextRole::Body).color(text_col).strong());
                if !rest.is_empty() {
                    ui.add(egui::Label::new(RichText::new(rest).role(TextRole::Label).color(meta_col)).wrap());
                }
            });
        return None;
    }

    if let Some(oa_card) = extract_oa_card_view(msg) {
        return render_oa_rich_card(
            ui,
            msg,
            &oa_card,
            &sender_label,
            pal,
            text_col,
            meta_col,
            max_text_width,
            sticker_textures,
            loading_stickers,
            failed_stickers,
        );
    }

    let Some((caption, url, domain)) = extract_message_link_view(msg) else {
        let display_text = if let Some(stripped) = msg.text.strip_prefix("[Đã thu hồi] ") {
            stripped
        } else {
            &msg.text
        };
        let trimmed = display_text.trim();
        let shown = if matches!(trimmed, "/" | "/-") {
            "Biểu cảm".to_string()
        } else {
            crate::chat::text_emoticons_to_emoji(&sanitize_message_markers(display_text))
                .into_owned()
        };
        return mention_click_action(msg, display_text, || {
            render_chat_markdown_block_opts(ui, &shown, text_col, pal, md, time_note)
        });
    };

    let link_col = pal.link_text;

    // Auto-enrich link metadata if title or thumbnail is missing/expired
    let needs_meta_enrich = msg.link_title.is_none()
        || msg.link_thumb.is_none()
        || msg
            .link_thumb
            .as_deref()
            .map(|th| {
                th.contains("zpcloud.zdn.vn")
                    && !sticker_textures.contains_key(&crate::gui::thumb_cache_key(th))
            })
            .unwrap_or(false);
    if needs_meta_enrich {
        let meta_key = format!("linkmeta_{}", crate::crypto::md5_hex(&url));
        if loading_stickers.insert(meta_key) {
            if let Some(tx) = WORKER_TX.get() {
                let _ = tx.send(WorkerCmd::ParseLinkPreview { origin: crate::account_manager::active_stamp(), url: url.clone() });
            }
        }
    }

    if !caption.is_empty() && caption != url {
        let caption = crate::chat::text_emoticons_to_emoji(&caption);
        let source = msg.text.strip_prefix("[Đã thu hồi] ").unwrap_or(&msg.text);
        let clicked = mention_click_action(msg, source, || {
            render_chat_markdown_block_opts(ui, &caption, text_col, pal, md, None)
        });
        if body_action.is_none() {
            body_action = clicked;
        }
        ui.add_space(4.0);
    }

    // 2. Optional compact thumbnail directly inside the bubble (no nested card box)
    if let Some(thumb_url) = msg.link_thumb.as_deref().filter(|u| !u.is_empty()) {
        let key = crate::gui::thumb_cache_key(thumb_url);
        let is_remote = thumb_url.starts_with("http://") || thumb_url.starts_with("https://");
        if is_remote {
            crate::gui::queue_sticker_fetch(
                sticker_textures,
                loading_stickers,
                failed_stickers,
                key.clone(),
                thumb_url.to_string(),
            );
        }
        let box_size = link_thumb_box_size(max_text_width);
        if let Some(tex) = sticker_textures.get(&key) {
            crate::gui::mark_texture_used(&key);
            let [tw, th] = tex.resolution();
            let img = egui::Image::new(tex)
                .uv(cover_uv_for(tw as f32, th as f32, box_size.x / box_size.y))
                .fit_to_exact_size(box_size)
                .maintain_aspect_ratio(false)
                .corner_radius(CornerRadius::same(6))
                .sense(Sense::click());
            if ui
                .add(img)
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text_named(&url)
                .clicked()
            {
                let _ = open_external_url(&url);
            }
            ui.add_space(5.0);
        } else if is_remote && !failed_stickers.contains_key(&key) {
            let (rect, _) = ui.allocate_exact_size(box_size, Sense::hover());
            ui.painter()
                .rect_filled(rect, CornerRadius::same(6), text_col.linear_multiply(0.06));
            ui.add_space(5.0);
        }
    }

    let display_url = clean_display_url(&url, 60);
    let url_line = if !domain.is_empty() && !display_url.starts_with(&domain) {
        format!("{display_url} · {domain}")
    } else {
        display_url.clone()
    };
    let stripped_url = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(&url);
    let custom_title = msg
        .link_title
        .as_deref()
        .map(str::trim)
        .filter(|t| {
            !t.is_empty()
                && *t != domain
                && *t != url
                && *t != stripped_url
                && !t.eq_ignore_ascii_case("[Link]")
                && *t != "[Liên kết]"
        });
    if let Some(header_title) = custom_title {
        let title_resp = ui
            .add(
                egui::Label::new(
                    RichText::new(truncate_chars(header_title, 95))
                        .role(TextRole::Body)
                        .color(text_col)
                        .strong(),
                )
                .wrap()
                .sense(Sense::click()),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text_named(&url);
        if title_resp.clicked() {
            let _ = open_external_url(&url);
        }
    }

    let desc_opt = msg
        .link_desc
        .as_deref()
        .map(str::trim)
        .filter(|d| {
            !d.is_empty()
                && Some(*d) != custom_title
                && *d != url
                && *d != stripped_url
                && caption.is_empty()
        });
    if let Some(desc) = desc_opt {
        if custom_title.is_some() {
            ui.add_space(2.0);
        }
        let d_resp = ui
            .add(
                egui::Label::new(
                    RichText::new(truncate_chars(desc, 110))
                        .role(TextRole::Label)
                        .color(meta_col),
                )
                .wrap()
                .sense(Sense::click()),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text_named(&url);
        if d_resp.clicked() {
            let _ = open_external_url(&url);
        }
    }

    if custom_title.is_some() || desc_opt.is_some() {
        ui.add_space(3.0);
    }
    let dom_resp = ui
        .add(
            egui::Label::new(
                RichText::new(format!("{} {url_line}", lucide::EXTERNAL_LINK))
                    .role(TextRole::Label)
                    .color(link_col),
            )
            .wrap()
            .sense(Sense::click()),
        )
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text_named(&url);
    if dom_resp.clicked() {
        let _ = open_external_url(&url);
    }
    dom_resp.context_menu(|ui| {
        style_context_menu(ui, pal, 164.0);
        if context_menu_item(ui, Some(lucide::COPY), "Sao chép liên kết", pal, false).clicked() {
            ui.ctx().copy_text(url.clone());
            ui.close();
        }
    });

    body_action
}

/// Display state for an OA rich card banner or item thumbnail slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OaBannerState {
    Loaded,
    Loading,
    Retrying,
    Failed,
}

/// Classify an OA card image slot from texture cache availability and failure tracking.
pub fn classify_oa_banner_state(
    has_texture: bool,
    has_failure: bool,
    exhausted: bool,
) -> OaBannerState {
    if has_texture {
        OaBannerState::Loaded
    } else if !has_failure {
        OaBannerState::Loading
    } else if exhausted {
        OaBannerState::Failed
    } else {
        OaBannerState::Retrying
    }
}

/// Normalize OA card copy line endings (`\r\n` / `\r` to `\n`), collapse extra blank lines, and trim edges.
pub fn normalize_oa_card_copy(raw: &str) -> String {
    let lf = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(lf.len());
    let mut blank_run = 0usize;
    for line in lf.trim().lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            blank_run += 1;
            if blank_run == 1 && !out.is_empty() {
                out.push('\n');
            }
        } else {
            blank_run = 0;
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(trimmed);
        }
    }
    out
}

/// Returns true if `url` is a safe, externally openable HTTP(S) URL.
pub fn is_openable_oa_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed.len() >= 10
        && (trimmed.starts_with("https://") || trimmed.starts_with("http://"))
}

/// Extract a renderable OA / MiniApp rich card from `msg`, skipping vanished or recalled messages.
pub fn extract_oa_card_view(msg: &ChatMessage) -> Option<crate::chat::OaRichCard> {
    let trimmed = msg.text.trim();
    if trimmed == crate::chat::VANISH_EXPIRED_TEXT || trimmed == "[Tin nhắn đã thu hồi]" {
        return None;
    }
    msg.effective_oa_card().filter(|c| !c.is_empty())
}

/// Returns true when the card carries a banner image either at top-level or on its leading header item.
pub fn oa_card_has_banner(card: &crate::chat::OaRichCard) -> bool {
    card.banner_thumb
        .as_deref()
        .is_some_and(is_openable_oa_url)
        || card
            .items
            .first()
            .filter(|it| it.is_header)
            .and_then(|it| it.thumb.as_deref())
            .is_some_and(is_openable_oa_url)
}

/// Compute a safe, responsive OA rich card content width for any viewport width (including `< 320px`).
pub fn compute_oa_card_width(
    max_text_width: f32,
    has_banner: bool,
    has_items: bool,
) -> f32 {
    if !max_text_width.is_finite() || max_text_width <= 0.0 {
        return 0.0;
    }
    let preferred = if has_banner || has_items {
        340.0_f32
    } else {
        300.0_f32
    };
    preferred.min(max_text_width)
}

/// Compute clamped banner dimensions preserving safe aspect ratios across wide and tall cover images.
pub fn compute_oa_banner_size(tw: usize, th: usize, card_width: f32) -> (f32, f32) {
    if !card_width.is_finite() || card_width <= 0.0 {
        return (0.0, 0.0);
    }
    let aspect = if tw > 0 && th > 0 {
        (th as f32 / tw as f32).clamp(0.38_f32, 0.72_f32)
    } else {
        0.52_f32
    };
    let h = (card_width * aspect).min(210.0_f32).clamp(0.0_f32, 210.0_f32);
    (card_width, h)
}

/// Resolve the primary openable URL for an OA card (card URL, header item URL, or first openable CTA).
pub fn resolve_oa_card_primary_url(card: &crate::chat::OaRichCard) -> Option<&str> {
    card.url
        .as_deref()
        .map(str::trim)
        .filter(|u| is_openable_oa_url(u))
        .or_else(|| {
            card.items
                .first()
                .filter(|it| it.is_header)
                .and_then(|it| it.url.as_deref())
                .map(str::trim)
                .filter(|u| is_openable_oa_url(u))
        })
        .or_else(|| {
            card.buttons
                .iter()
                .filter_map(|b| b.url.as_deref())
                .map(str::trim)
                .find(|u| is_openable_oa_url(u))
        })
}

/// Resolve the promoted header (`banner_thumb`, `title`, `description`, `skip_first_item`) so
/// `chat.list.action` header items render as a full-width cover without duplicating row 0.
pub fn resolve_oa_card_header(
    card: &crate::chat::OaRichCard,
) -> (Option<&str>, Option<&str>, Option<&str>, bool) {
    let top_banner = card
        .banner_thumb
        .as_deref()
        .map(str::trim)
        .filter(|u| is_openable_oa_url(u));
    let top_title = card.title.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let top_desc = card
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let Some(first) = card.items.first().filter(|it| it.is_header) {
        let h_thumb = first
            .thumb
            .as_deref()
            .map(str::trim)
            .filter(|u| is_openable_oa_url(u));
        let h_title = Some(first.title.trim()).filter(|s| !s.is_empty());
        let h_desc = Some(first.description.trim()).filter(|s| !s.is_empty());
        let promote_or_dedup = top_title.is_none()
            || (top_title == h_title && (top_banner.is_none() || top_banner == h_thumb));
        if promote_or_dedup {
            return (
                top_banner.or(h_thumb),
                top_title.or(h_title),
                top_desc.or(h_desc),
                true,
            );
        }
    }

    (top_banner, top_title, top_desc, false)
}

fn oa_card_badge_label(card: &crate::chat::OaRichCard) -> Option<String> {
    if let Some(src) = card
        .source_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(truncate_chars(src, 36).into_owned());
    }
    match card.card_type.trim() {
        "miniapp" => Some("Zalo Mini App".to_string()),
        "ecard" => Some("Thiệp Zalo".to_string()),
        _ => None,
    }
}

fn attach_url_copy_menu(resp: &egui::Response, url: &str) {
    let owned = url.to_string();
    resp.context_menu(|ui| {
        let menu_pal = if ui.visuals().dark_mode {
            ThemePalette::dark()
        } else {
            ThemePalette::light()
        };
        style_context_menu(ui, &menu_pal, 164.0);
        if context_menu_item(ui, Some(lucide::COPY), "Sao chép liên kết", &menu_pal, false).clicked()
        {
            ui.ctx().copy_text(owned.clone());
            ui.close();
        }
    });
}

fn resolve_oa_button_url<'a>(
    btn: &'a crate::chat::OaCardButton,
    fallback_url: Option<&'a str>,
) -> Option<&'a str> {
    btn.url
        .as_deref()
        .map(str::trim)
        .filter(|u| is_openable_oa_url(u))
        .or_else(|| {
            if btn
                .action
                .as_deref()
                .is_some_and(|a| a.eq_ignore_ascii_case("oa.open.url"))
            {
                fallback_url
            } else {
                None
            }
        })
}

fn render_oa_divider(ui: &mut egui::Ui, width: f32, pal: &ThemePalette) {
    if width <= 0.0 {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, pal.border);
}

#[allow(clippy::too_many_arguments)]
fn render_oa_rich_card(
    ui: &mut egui::Ui,
    msg: &ChatMessage,
    card: &crate::chat::OaRichCard,
    sender_label: &str,
    pal: &ThemePalette,
    text_col: Color32,
    meta_col: Color32,
    max_text_width: f32,
    sticker_textures: &HashMap<String, TextureHandle>,
    loading_stickers: &mut HashSet<String>,
    failed_stickers: &HashMap<String, (u8, std::time::Instant)>,
) -> Option<BubbleAction> {
    let mut action: Option<BubbleAction> = None;
    let card_width = compute_oa_card_width(
        max_text_width,
        oa_card_has_banner(card),
        !card.items.is_empty(),
    );
    if card_width <= 1.0 {
        return None;
    }
    let primary_url = resolve_oa_card_primary_url(card);
    if card.needs_zinstant_hydrate() {
        if let Some(z_url) = card.zinstant_html_url.as_deref() {
            crate::gui::queue_zinstant_fetch(
                loading_stickers,
                failed_stickers,
                msg.id.clone(),
                z_url.to_string(),
                card.clone(),
            );
        }
    }
    let (banner_url, title_opt, desc_opt, skip_first_item) = resolve_oa_card_header(card);
    let mut rendered_any_top = false;

    ui.set_max_width(card_width);

    if let Some(badge) = oa_card_badge_label(card) {
        ui.label(
            RichText::new(badge)
                .role(TextRole::Label)
                .color(pal.text_secondary)
                .strong(),
        );
        ui.add_space(4.0);
        rendered_any_top = true;
    }

    let zinst_key = format!("zinst_{}", msg.id);
    if card.needs_zinstant_hydrate()
        && banner_url.is_none()
        && loading_stickers.contains(&zinst_key)
    {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(card_width, 36.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), pal.bg_input_track);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0_f32, pal.border),
            egui::StrokeKind::Inside,
        );
        let clip = ui.painter().with_clip_rect(rect.shrink2(Vec2::new(8.0, 2.0)));
        clip.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            format!("{} Đang tải nội dung OA…", lucide::REFRESH),
            role_font(TextRole::Caption),
            pal.text_muted,
        );
        ui.add_space(6.0);
        rendered_any_top = true;
    }

    let clean_title_raw = title_opt.map(normalize_oa_card_copy).filter(|s| !s.is_empty());
    let clean_desc_raw = desc_opt.map(normalize_oa_card_copy).filter(|s| !s.is_empty());

    if let Some(b_url) = banner_url {
        let key = crate::gui::thumb_cache_key(b_url);
        crate::gui::queue_sticker_fetch(
            sticker_textures,
            loading_stickers,
            failed_stickers,
            key.clone(),
            b_url.to_string(),
        );
        let tex_valid = sticker_textures
            .get(&key)
            .filter(|tex| tex.resolution()[0] > 2 && tex.resolution()[1] > 2);
        let has_failure = failed_stickers.contains_key(&key);
        let exhausted =
            has_failure && crate::gui::is_sticker_fetch_exhausted(failed_stickers, &key);
        match classify_oa_banner_state(tex_valid.is_some(), has_failure, exhausted) {
            OaBannerState::Loaded => {
                if let Some(tex) = tex_valid {
                    crate::gui::mark_texture_used(&key);
                    let [tw, th] = tex.resolution();
                    let (bw, bh) = compute_oa_banner_size(tw, th, card_width);
                    let img = egui::Image::new(tex)
                        .fit_to_exact_size(Vec2::new(bw, bh))
                        .maintain_aspect_ratio(false)
                        .uv(cover_uv_for(tw as f32, th as f32, bw / bh.max(1.0)))
                        .corner_radius(CornerRadius::same(8))
                        .sense(Sense::click());
                    let resp = ui.add(img);
                    ui.painter().rect_stroke(
                        resp.rect,
                        CornerRadius::same(8),
                        Stroke::new(
                            1.0_f32,
                            if resp.hovered() {
                                pal.primary
                            } else {
                                pal.border
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );
                    let popup_title = clean_title_raw
                        .as_deref()
                        .unwrap_or("Ảnh Zalo OA")
                        .to_string();
                    let tip = primary_url.unwrap_or("Nhấn để xem ảnh phóng to");
                    let resp = resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text_named(tip);
                    if resp.clicked() {
                        if let Some(u) = primary_url {
                            let _ = open_external_url(u);
                        } else {
                            action = Some(BubbleAction::OpenImagePopup {
                                tex_key: key.clone(),
                                full_url: b_url.to_string(),
                                title: popup_title.clone(),
                                sender: sender_label.to_string(),
                                time: msg.time.clone(),
                            });
                        }
                    }
                    let mut open_popup = false;
                    let mut print_banner = false;
                    resp.context_menu(|ui| {
                        let menu_pal = if ui.visuals().dark_mode {
                            ThemePalette::dark()
                        } else {
                            ThemePalette::light()
                        };
                        style_context_menu(ui, &menu_pal, 176.0);
                        if context_menu_item(
                            ui,
                            Some(lucide::IMAGE),
                            "Xem ảnh phóng to",
                            &menu_pal,
                            false,
                        )
                        .clicked()
                        {
                            open_popup = true;
                            ui.close();
                        }
                        if context_menu_item(
                            ui,
                            Some(lucide::PRINTER),
                            "In ảnh…",
                            &menu_pal,
                            false,
                        )
                        .clicked()
                        {
                            print_banner = true;
                            ui.close();
                        }
                        if let Some(u) = primary_url {
                            if context_menu_item(
                                ui,
                                Some(lucide::COPY),
                                "Sao chép liên kết",
                                &menu_pal,
                                false,
                            )
                            .clicked()
                            {
                                ui.ctx().copy_text(u.to_string());
                                ui.close();
                            }
                        }
                    });
                    if print_banner && action.is_none() {
                        action = Some(BubbleAction::PrintImage {
                            url: b_url.to_string(),
                            fallback_url: None,
                            title: popup_title.clone(),
                        });
                    } else if open_popup && action.is_none() {
                        action = Some(BubbleAction::OpenImagePopup {
                            tex_key: key,
                            full_url: b_url.to_string(),
                            title: popup_title,
                            sender: sender_label.to_string(),
                            time: msg.time.clone(),
                        });
                    }
                    ui.add_space(8.0);
                    rendered_any_top = true;
                }
            }
            OaBannerState::Loading => {
                let ph_h = (card_width * 0.44_f32).min(128.0_f32).clamp(64.0_f32, 128.0_f32);
                let (rect, resp) = ui.allocate_exact_size(
                    Vec2::new(card_width, ph_h),
                    if primary_url.is_some() {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(8), pal.bg_input_track);
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(8),
                    Stroke::new(
                        1.0_f32,
                        if resp.hovered() && primary_url.is_some() {
                            pal.primary
                        } else {
                            pal.border
                        },
                    ),
                    egui::StrokeKind::Inside,
                );
                draw_icon_image(
                    ui.painter(),
                    rect.center() - Vec2::new(0.0, 9.0),
                    20.0,
                    pal.text_muted,
                );
                let clip = ui.painter().with_clip_rect(rect.shrink(6.0));
                clip.text(
                    rect.center() + Vec2::new(0.0, 12.0),
                    egui::Align2::CENTER_CENTER,
                    "Đang tải ảnh bìa…",
                    role_font(TextRole::Caption),
                    pal.text_muted,
                );
                if let Some(u) = primary_url {
                    let resp = resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text_named(u);
                    if resp.clicked() {
                        let _ = open_external_url(u);
                    }
                    attach_url_copy_menu(&resp, u);
                }
                ui.add_space(8.0);
                rendered_any_top = true;
            }
            OaBannerState::Retrying => {
                let ph_h = (card_width * 0.44_f32).min(128.0_f32).clamp(64.0_f32, 128.0_f32);
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(card_width, ph_h), Sense::click());
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(8), pal.bg_input_track);
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(8),
                    Stroke::new(
                        1.0_f32,
                        if resp.hovered() {
                            pal.primary
                        } else {
                            pal.border
                        },
                    ),
                    egui::StrokeKind::Inside,
                );
                draw_icon_refresh(
                    ui.painter(),
                    rect.center() - Vec2::new(0.0, 9.0),
                    18.0,
                    pal.text_muted,
                );
                let clip = ui.painter().with_clip_rect(rect.shrink(6.0));
                clip.text(
                    rect.center() + Vec2::new(0.0, 12.0),
                    egui::Align2::CENTER_CENTER,
                    "Đang thử tải lại ảnh…",
                    role_font(TextRole::Caption),
                    pal.text_muted,
                );
                if resp
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text_named("Nhấn để thử tải lại ảnh bìa ngay")
                    .clicked()
                {
                    action = Some(BubbleAction::RetryMediaFetch {
                        key,
                        url: b_url.to_string(),
                    });
                }
                ui.add_space(8.0);
                rendered_any_top = true;
            }
            OaBannerState::Failed => {
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(card_width, 42.0_f32), Sense::click());
                ui.painter().rect_filled(
                    rect,
                    CornerRadius::same(8),
                    if resp.hovered() {
                        pal.bg_hover
                    } else {
                        pal.bg_input_track
                    },
                );
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(8),
                    Stroke::new(
                        1.0_f32,
                        if resp.hovered() {
                            pal.primary
                        } else {
                            pal.border
                        },
                    ),
                    egui::StrokeKind::Inside,
                );
                let inner = rect.shrink2(Vec2::new(10.0, 4.0));
                let clip = ui.painter().with_clip_rect(inner);
                if card_width >= 210.0 {
                    draw_icon_image(
                        &clip,
                        Pos2::new(inner.left() + 8.0, inner.center().y),
                        14.0,
                        pal.text_muted,
                    );
                    let retry_text = format!("{} Thử tải lại", lucide::REFRESH);
                    let retry_w = ui.fonts_mut(|f| {
                        f.layout_no_wrap(
                            retry_text.clone(),
                            role_font(TextRole::Caption),
                            pal.link_text,
                        )
                        .size()
                        .x
                    });
                    clip.text(
                        Pos2::new(inner.right(), inner.center().y),
                        egui::Align2::RIGHT_CENTER,
                        retry_text,
                        role_font(TextRole::Caption),
                        pal.link_text,
                    );
                    let status_clip = ui.painter().with_clip_rect(Rect::from_min_max(
                        Pos2::new(inner.left() + 22.0, inner.top()),
                        Pos2::new((inner.right() - retry_w - 8.0).max(inner.left() + 22.0), inner.bottom()),
                    ));
                    status_clip.text(
                        Pos2::new(inner.left() + 22.0, inner.center().y),
                        egui::Align2::LEFT_CENTER,
                        "Không tải được ảnh bìa",
                        role_font(TextRole::Caption),
                        pal.text_muted,
                    );
                } else {
                    clip.text(
                        inner.center(),
                        egui::Align2::CENTER_CENTER,
                        format!("{} Tải lại ảnh bìa", lucide::REFRESH),
                        role_font(TextRole::Caption),
                        pal.link_text,
                    );
                }
                if resp
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text_named("Tải lại ảnh bìa")
                    .clicked()
                {
                    action = Some(BubbleAction::RetryMediaFetch {
                        key,
                        url: b_url.to_string(),
                    });
                }
                ui.add_space(8.0);
                rendered_any_top = true;
            }
        }
    }

    let fallback_msg_title = if clean_title_raw.is_none() {
        let msg_norm = normalize_oa_card_copy(msg.text.trim());
        (!msg_norm.is_empty()
            && !msg_norm.starts_with('[')
            && Some(msg_norm.as_str()) != clean_desc_raw.as_deref())
        .then_some(msg_norm)
    } else {
        None
    };

    let (headline_opt, body_desc_opt, primary_body_only) =
        match (clean_title_raw.or(fallback_msg_title), clean_desc_raw) {
            (Some(t), d) => (Some(t), d, false),
            (None, Some(d)) => {
                if !d.contains('\n') && d.chars().count() <= 140 {
                    (Some(d), None, false)
                } else {
                    (None, Some(d), true)
                }
            }
            (None, None) => (None, None, false),
        };

    if let Some(title) = headline_opt.as_deref() {
        let title_widget = egui::Label::new(
            RichText::new(truncate_chars(title, 140))
                .role(TextRole::Body)
                .color(text_col)
                .strong(),
        )
        .wrap()
        .sense(if primary_url.is_some() {
            Sense::click()
        } else {
            Sense::hover()
        });
        let resp = ui.add(title_widget);
        if let Some(u) = primary_url {
            let resp = resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text_named(u);
            if resp.clicked() {
                let _ = open_external_url(u);
            }
            attach_url_copy_menu(&resp, u);
        }
        rendered_any_top = true;
    }

    if let Some(desc) = body_desc_opt
        .as_deref()
        .filter(|d| Some(*d) != headline_opt.as_deref())
    {
        if headline_opt.is_some() {
            ui.add_space(4.0);
        }
        let (desc_size, desc_col) = if primary_body_only {
            (13.2, text_col)
        } else {
            (12.6, meta_col)
        };
        let desc_widget = egui::Label::new(
            RichText::new(truncate_chars(desc, 900))
                .size(desc_size)
                .color(desc_col),
        )
        .wrap()
        .sense(if primary_url.is_some() {
            Sense::click()
        } else {
            Sense::hover()
        });
        let resp = ui.add(desc_widget);
        if let Some(u) = primary_url {
            let resp = resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text_named(u);
            if resp.clicked() {
                let _ = open_external_url(u);
            }
            attach_url_copy_menu(&resp, u);
        }
        rendered_any_top = true;
    }

    let list_items: &[crate::chat::OaCardItem] = if skip_first_item && !card.items.is_empty() {
        &card.items[1..]
    } else {
        &card.items[..]
    };

    for (item_idx, item) in list_items.iter().enumerate() {
        let item_title = normalize_oa_card_copy(&item.title);
        let item_desc = normalize_oa_card_copy(&item.description);
        let item_thumb = item
            .thumb
            .as_deref()
            .map(str::trim)
            .filter(|u| is_openable_oa_url(u));
        if item_title.is_empty() && item_desc.is_empty() && item_thumb.is_none() {
            continue;
        }
        if rendered_any_top || item_idx > 0 {
            ui.add_space(6.0);
            render_oa_divider(ui, card_width, pal);
            ui.add_space(6.0);
        }
        let item_url = item
            .url
            .as_deref()
            .map(str::trim)
            .filter(|u| is_openable_oa_url(u))
            .or(primary_url);

        let thumb_dim = 50.0_f32;
        let show_thumb_slot = item_thumb.is_some() && card_width >= 160.0;
        let text_col_w = if show_thumb_slot {
            (card_width - thumb_dim - 10.0).max(70.0)
        } else {
            card_width
        };

        let row_resp = ui.horizontal_top(|ui| {
            ui.set_width(card_width);
            ui.vertical(|ui| {
                ui.set_width(text_col_w);
                if !item_title.is_empty() {
                    let lbl = ui.add(
                        egui::Label::new(
                            RichText::new(truncate_chars(&item_title, 110))
                                .role(TextRole::Body)
                                .color(text_col)
                                .strong(),
                        )
                        .wrap()
                        .sense(if item_url.is_some() {
                            Sense::click()
                        } else {
                            Sense::hover()
                        }),
                    );
                    if let Some(u) = item_url {
                        let lbl = lbl
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text_named(u);
                        if lbl.clicked() {
                            let _ = open_external_url(u);
                        }
                        attach_url_copy_menu(&lbl, u);
                    }
                }
                if !item_desc.is_empty() && item_desc != item_title {
                    ui.add_space(2.0);
                    let dlbl = ui.add(
                        egui::Label::new(
                            RichText::new(truncate_chars(&item_desc, 120))
                                .role(TextRole::Label)
                                .color(meta_col),
                        )
                        .wrap()
                        .sense(if item_url.is_some() {
                            Sense::click()
                        } else {
                            Sense::hover()
                        }),
                    );
                    if let Some(u) = item_url {
                        let dlbl = dlbl
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text_named(u);
                        if dlbl.clicked() {
                            let _ = open_external_url(u);
                        }
                        attach_url_copy_menu(&dlbl, u);
                    }
                }
            });

            if show_thumb_slot {
                if let Some(t_url) = item_thumb {
                    let tkey = crate::gui::thumb_cache_key(t_url);
                    crate::gui::queue_sticker_fetch(
                        sticker_textures,
                        loading_stickers,
                        failed_stickers,
                        tkey.clone(),
                        t_url.to_string(),
                    );
                    let tex_valid = sticker_textures
                        .get(&tkey)
                        .filter(|tex| tex.resolution()[0] > 2 && tex.resolution()[1] > 2);
                    let has_fail = failed_stickers.contains_key(&tkey);
                    let item_exhausted =
                        has_fail && crate::gui::is_sticker_fetch_exhausted(failed_stickers, &tkey);
                    match classify_oa_banner_state(tex_valid.is_some(), has_fail, item_exhausted) {
                        OaBannerState::Loaded => {
                            if let Some(tex) = tex_valid {
                                crate::gui::mark_texture_used(&tkey);
                                let [tw, th] = tex.resolution();
                                let img = egui::Image::new(tex)
                                    .fit_to_exact_size(Vec2::splat(thumb_dim))
                                    .maintain_aspect_ratio(false)
                                    .uv(cover_uv(tw as f32, th as f32))
                                    .corner_radius(CornerRadius::same(6))
                                    .sense(if item_url.is_some() {
                                        Sense::click()
                                    } else {
                                        Sense::hover()
                                    });
                                let r = ui.add(img);
                                if let Some(u) = item_url {
                                    let r = r
                                        .on_hover_cursor(CursorIcon::PointingHand)
                                        .on_hover_text_named(u);
                                    if r.clicked() {
                                        let _ = open_external_url(u);
                                    }
                                    attach_url_copy_menu(&r, u);
                                }
                            }
                        }
                        OaBannerState::Loading => {
                            let (r, resp) = ui.allocate_exact_size(
                                Vec2::splat(thumb_dim),
                                if item_url.is_some() {
                                    Sense::click()
                                } else {
                                    Sense::hover()
                                },
                            );
                            ui.painter().rect_filled(
                                r,
                                CornerRadius::same(6),
                                pal.bg_input_track,
                            );
                            ui.painter().rect_stroke(
                                r,
                                CornerRadius::same(6),
                                Stroke::new(1.0_f32, pal.border),
                                egui::StrokeKind::Inside,
                            );
                            draw_icon_image(ui.painter(), r.center(), 16.0, pal.text_muted);
                            if let Some(u) = item_url {
                                let resp = resp
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .on_hover_text_named(u);
                                if resp.clicked() {
                                    let _ = open_external_url(u);
                                }
                            }
                        }
                        OaBannerState::Retrying | OaBannerState::Failed => {
                            let (r, resp) =
                                ui.allocate_exact_size(Vec2::splat(thumb_dim), Sense::click());
                            ui.painter().rect_filled(
                                r,
                                CornerRadius::same(6),
                                pal.bg_input_track,
                            );
                            ui.painter().rect_stroke(
                                r,
                                CornerRadius::same(6),
                                Stroke::new(
                                    1.0_f32,
                                    if resp.hovered() {
                                        pal.primary
                                    } else {
                                        pal.border
                                    },
                                ),
                                egui::StrokeKind::Inside,
                            );
                            draw_icon_refresh(ui.painter(), r.center(), 15.0, pal.text_muted);
                            if resp
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text_named("Thử tải lại ảnh")
                                .clicked()
                            {
                                action = Some(BubbleAction::RetryMediaFetch {
                                    key: tkey,
                                    url: t_url.to_string(),
                                });
                            }
                        }
                    }
                }
            }
        });
        if item_url.is_some() {
            let row_click = ui.interact(
                row_resp.response.rect,
                Id::unique(("oa_item", &msg.id, msg.ts, item_idx)),
                Sense::hover(),
            );
            if row_click.hovered() {
                ui.painter().rect_filled(
                    row_resp.response.rect.expand(2.0),
                    CornerRadius::same(6),
                    pal.bg_hover,
                );
            }
        }
        rendered_any_top = true;
    }

    let visible_buttons: Vec<&crate::chat::OaCardButton> = card
        .buttons
        .iter()
        .filter(|b| !b.label.trim().is_empty())
        .collect();
    if !visible_buttons.is_empty() {
        let first_openable_idx = visible_buttons
            .iter()
            .position(|b| resolve_oa_button_url(b, primary_url).is_some());
        if rendered_any_top {
            ui.add_space(7.0);
            render_oa_divider(ui, card_width, pal);
            ui.add_space(7.0);
        }
        let compact_row = visible_buttons.len() <= 2
            && card_width >= 240.0
            && visible_buttons
                .iter()
                .all(|b| b.label.trim().chars().count() <= 18);
        if compact_row {
            let btn_w = if visible_buttons.len() == 1 {
                Some(card_width)
            } else {
                Some(((card_width - 6.0) * 0.5).max(80.0))
            };
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                for (btn_idx, btn) in visible_buttons.iter().enumerate() {
                    let is_primary = first_openable_idx == Some(btn_idx);
                    render_oa_action_button(ui, btn, primary_url, pal, btn_w, is_primary);
                }
            });
        } else {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                for (btn_idx, btn) in visible_buttons.iter().enumerate() {
                    let is_primary = first_openable_idx == Some(btn_idx);
                    render_oa_action_button(ui, btn, primary_url, pal, Some(card_width), is_primary);
                }
            });
        }
    } else if let Some(u) = primary_url {
        if rendered_any_top {
            ui.add_space(7.0);
            render_oa_divider(ui, card_width, pal);
            ui.add_space(6.0);
        } else {
            ui.add_space(4.0);
        }
        let (frect, fresp) =
            ui.allocate_exact_size(Vec2::new(card_width, 26.0_f32), Sense::click());
        if fresp.hovered() {
            ui.painter()
                .rect_filled(frect, CornerRadius::same(6), pal.bg_hover);
        }
        let inner = frect.shrink2(Vec2::new(4.0, 0.0));
        let fclip = ui.painter().with_clip_rect(inner);
        let cta_label = if card_width >= 200.0 {
            "Xem chi tiết"
        } else {
            "Chi tiết"
        };
        let cta_w = ui.fonts_mut(|f| {
            f.layout_no_wrap(cta_label.to_string(), role_font(TextRole::Label), pal.link_text)
                .size()
                .x
        });
        fclip.text(
            Pos2::new(inner.left(), inner.center().y),
            egui::Align2::LEFT_CENTER,
            cta_label,
            role_font(TextRole::Label),
            pal.link_text,
        );
        fclip.text(
            Pos2::new(inner.right(), inner.center().y),
            egui::Align2::RIGHT_CENTER,
            lucide::EXTERNAL_LINK,
            icon_font(12.0),
            pal.link_text,
        );
        let domain = extract_clean_domain(u);
        let dom_space = inner.width() - cta_w - 28.0;
        if dom_space >= 48.0 && !domain.is_empty() {
            let dom_clip = ui.painter().with_clip_rect(Rect::from_min_max(
                Pos2::new(inner.left() + cta_w + 10.0, inner.top()),
                Pos2::new((inner.right() - 18.0).max(inner.left() + cta_w + 10.0), inner.bottom()),
            ));
            dom_clip.text(
                Pos2::new(inner.right() - 18.0, inner.center().y),
                egui::Align2::RIGHT_CENTER,
                truncate_chars(&domain, 28).as_ref(),
                role_font(TextRole::Caption),
                meta_col,
            );
        }
        let fresp = fresp
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text_named(u);
        if fresp.clicked() {
            let _ = open_external_url(u);
        }
        attach_url_copy_menu(&fresp, u);
    }
    action
}

fn render_oa_action_button(
    ui: &mut egui::Ui,
    btn: &crate::chat::OaCardButton,
    fallback_url: Option<&str>,
    pal: &ThemePalette,
    full_width: Option<f32>,
    is_primary: bool,
) {
    let label = truncate_chars(btn.label.trim(), 42);
    let target_url = resolve_oa_button_url(btn, fallback_url);

    let (fill, stroke, txt_col) = if target_url.is_some() && is_primary {
        (pal.primary, Stroke::NONE, pal.primary_fg)
    } else if target_url.is_some() {
        (
            pal.bg_elevated,
            Stroke::new(1.0_f32, pal.border),
            pal.text_primary,
        )
    } else {
        (
            pal.bg_input_track,
            Stroke::new(1.0_f32, pal.border),
            pal.text_muted,
        )
    };
    let mut widget = egui::Button::new(RichText::new(label.as_ref()).role(TextRole::Label).color(txt_col).strong())
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(8));
    if let Some(w) = full_width {
        widget = widget.min_size(Vec2::new(w.max(0.0), 30.0));
    } else {
        widget = widget.min_size(Vec2::new(72.0, 30.0));
    }
    let resp = ui.add(widget);
    if let Some(u) = target_url {
        let resp = resp
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text_named(u);
        if resp.clicked() {
            let _ = open_external_url(u);
        }
        attach_url_copy_menu(&resp, u);
    } else {
        let tip = btn
            .action
            .as_deref()
            .filter(|a| !a.trim().is_empty())
            .map(|a| format!("Thao tác Zalo OA ({a}) — không có liên kết web trực tiếp"))
            .unwrap_or_else(|| "Thao tác Zalo OA — không có liên kết web trực tiếp".to_string());
        resp.on_hover_text_named(tip);
    }
}

/// Classified attachment kind for the file/video/voice/doc bubble (#74 follow-up).
/// Pure filename + `link_src`/text-prefix heuristics; unknown extensions stay `GenericFile`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AttachmentKind {
    Image,
    Video,
    Voice,
    Audio,
    Pdf,
    Word,
    Excel,
    PowerPoint,
    Archive,
    Text,
    GenericFile,
}

pub(super) fn classify_attachment(msg: &crate::chat::ChatMessage) -> Option<AttachmentKind> {
    if !is_zalo_file_or_video_message(msg) {
        return None;
    }
    let trimmed = strip_recall_prefix(&msg.text);
    let is_video = msg.kind == crate::message_model::MessageKind::Video
        || msg.link_src.as_deref() == Some("Video Zalo")
        || trimmed.starts_with("[Video]")
        || msg.link_url.as_deref().is_some_and(|u| {
            let l = u.to_ascii_lowercase();
            l.contains("video") || l.contains(".dlmd.me")
        });
    if is_video {
        return Some(AttachmentKind::Video);
    }
    if msg.kind == crate::message_model::MessageKind::Voice
        || trimmed.starts_with("[Tin nhắn thoại]")
    {
        return Some(AttachmentKind::Voice);
    }
    let name = crate::chat::resolve_attachment_file_name(
        msg.link_title.as_deref(),
        trimmed,
        msg.link_url.as_deref().unwrap_or_default(),
    );
    let ext = crate::chat::attachment_file_extension(&name);
    if ext.is_empty() {
        return Some(AttachmentKind::GenericFile);
    }
    if crate::chat::is_video_file_extension(&ext) {
        return Some(AttachmentKind::Video);
    }
    Some(match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" | "jfif" | "tif" | "tiff"
        | "tga" | "qoi" | "pnm" | "avif" | "heic" | "heif" | "jxl" => AttachmentKind::Image,
        "amr" | "awb" | "opus" => AttachmentKind::Voice,
        "mp3" | "m4a" | "wav" | "ogg" | "flac" | "aac" => AttachmentKind::Audio,
        "pdf" => AttachmentKind::Pdf,
        "doc" | "docx" | "odt" | "rtf" => AttachmentKind::Word,
        "xls" | "xlsx" | "csv" | "ods" => AttachmentKind::Excel,
        "ppt" | "pptx" | "odp" | "key" => AttachmentKind::PowerPoint,
        "zip" | "rar" | "7z" | "tar" | "gz" => AttachmentKind::Archive,
        "txt" | "md" | "log" => AttachmentKind::Text,
        _ => AttachmentKind::GenericFile,
    })
}

pub(super) fn attachment_kind_label(kind: AttachmentKind) -> (&'static str, &'static str) {
    match kind {
        AttachmentKind::Image => (crate::gui::lucide::IMAGE, "Hình ảnh"),
        AttachmentKind::Video => (crate::gui::lucide::FILM, "Video"),
        AttachmentKind::Voice => (crate::gui::lucide::MIC, "Tin nhắn thoại"),
        AttachmentKind::Audio => (crate::gui::lucide::MIC, "Âm thanh"),
        AttachmentKind::Pdf => (crate::gui::lucide::FILE_TEXT, "Tài liệu PDF"),
        AttachmentKind::Word => (crate::gui::lucide::FILE_TEXT, "Tài liệu Word"),
        AttachmentKind::Excel => (crate::gui::lucide::FILE_TEXT, "Bảng tính Excel"),
        AttachmentKind::PowerPoint => (crate::gui::lucide::FILE_TEXT, "Bài thuyết trình"),
        AttachmentKind::Archive => (crate::gui::lucide::FILE_TEXT, "Tập tin nén"),
        AttachmentKind::Text => (crate::gui::lucide::FILE_TEXT, "Tập tin văn bản"),
        AttachmentKind::GenericFile => (crate::gui::lucide::PAPERCLIP, "Tập tin"),
    }
}

/// Cache key for a video-bubble thumbnail derived from the attachment URL.
pub(super) fn video_thumb_key(url: &str) -> String {
    format!("vid_{}", crate::crypto::md5_hex(url))
}
/// Render one classified attachment bubble: video w/ thumbnail, voice w/ play, doc/file card.
#[allow(clippy::too_many_arguments)]
fn render_attachment_card(
    ui: &mut egui::Ui,
    msg: &ChatMessage,
    kind: AttachmentKind,
    file_name: &str,
    text_col: Color32,
    pal: &ThemePalette,
    max_text_width: f32,
    sticker_textures: &HashMap<String, TextureHandle>,
    loading_stickers: &mut HashSet<String>,
    failed_stickers: &HashMap<String, (u8, std::time::Instant)>,
    doc: DocumentPreview<'_>,
) -> Option<BubbleAction> {
    if let Some(url) = &msg.backup_media_ref {
        if kind == AttachmentKind::Image {
            return render_image_file_card(
                ui,
                msg,
                file_name,
                text_col,
                pal,
                max_text_width,
                sticker_textures,
                loading_stickers,
                failed_stickers,
                doc,
            );
        }
        return ui.button(format!("Lưu tệp đã khôi phục: {file_name}")).clicked().then(|| {
            if kind == AttachmentKind::Video {
                return BubbleAction::SaveMedia {
                    url: url.clone(),
                    file_name: file_name.to_string(),
                };
            }
            BubbleAction::SaveFileAs {
                url: url.clone(),
                file_name: file_name.to_string(),
            }
        });
    }
    match kind {
        AttachmentKind::Image => render_image_file_card(
            ui,
            msg,
            file_name,
            text_col,
            pal,
            max_text_width,
            sticker_textures,
            loading_stickers,
            failed_stickers,
            doc,
        ),
        AttachmentKind::Video => render_video_card(
            ui,
            msg,
            file_name,
            text_col,
            pal,
            max_text_width,
            sticker_textures,
            loading_stickers,
            failed_stickers,
        ),
        AttachmentKind::Voice | AttachmentKind::Audio => {
            render_voice_card(ui, msg, kind, file_name, text_col, pal, max_text_width)
        }
        _ => render_doc_card(
            ui,
            msg,
            kind,
            file_name,
            text_col,
            pal,
            doc,
        ),
    }
}

/// Image sent as a file attachment (`chat.file` / `Tập tin · JPG/PNG/WebP/...`):
/// fetches and renders an inline preview thumbnail clickable to open `ImageViewerModal`,
/// keeping filename + `Mở` / `Lưu về máy` controls, and falls back to `render_doc_card`.
#[allow(clippy::too_many_arguments)]
fn render_image_file_card(
    ui: &mut egui::Ui,
    msg: &ChatMessage,
    file_name: &str,
    text_col: Color32,
    pal: &ThemePalette,
    max_text_width: f32,
    sticker_textures: &HashMap<String, TextureHandle>,
    loading_stickers: &mut HashSet<String>,
    failed_stickers: &HashMap<String, (u8, std::time::Instant)>,
    doc: DocumentPreview<'_>,
) -> Option<BubbleAction> {
    let local_url = msg.backup_media_ref.as_deref();
    let preview_url = local_url.filter(|url| {
        !crate::gui::is_sticker_fetch_exhausted(failed_stickers, &crate::gui::thumb_cache_key(url))
    }).or_else(|| {
        [msg.link_thumb.as_deref(), msg.link_url.as_deref()]
            .into_iter()
            .flatten()
            .find(|u| !u.is_empty() && !u.to_ascii_lowercase().contains("/renewmedia"))
    });

    if let Some(url) = preview_url {
        let key = crate::gui::thumb_cache_key(url);
        crate::gui::queue_sticker_fetch(
            sticker_textures,
            loading_stickers,
            failed_stickers,
            key.clone(),
            url.to_string(),
        );
        let tex = sticker_textures.get(&key).filter(|t| {
            let [tw, th] = t.resolution();
            url.starts_with("backup-media:") || (tw > 2 && th > 2)
        });
        if tex.is_some() {
            crate::gui::mark_texture_used(&key);
        }
        let loading = !sticker_textures.contains_key(&key) && !failed_stickers.contains_key(&key);
        if tex.is_some() || loading {
            let (thumb_w, thumb_h) = image_file_preview_size(max_text_width);
            let full_url = msg
                .backup_media_ref
                .as_deref()
                .or(msg.link_url.as_deref())
                .filter(|u| !u.is_empty() && !u.to_ascii_lowercase().contains("/renewmedia"))
                .unwrap_or(url)
                .to_string();
            let mut action = None;
            let avail_w = ui.available_width();
            let left_offset = ((avail_w - thumb_w) * 0.5).max(0.0);
            let img_resp = ui
                .horizontal(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    if left_offset > 0.0 {
                        ui.add_space(left_offset);
                    }
                    let size = Vec2::new(thumb_w, thumb_h);
                    match tex {
                        Some(tex) => {
                            let [tw, th] = tex.resolution();
                            ui.add(
                                egui::Image::new(tex)
                                    .uv(cover_uv_for(tw as f32, th as f32, thumb_w / thumb_h))
                                    .fit_to_exact_size(size)
                                    .maintain_aspect_ratio(false)
                                    .corner_radius(CornerRadius::same(8))
                                    .sense(Sense::click()),
                            )
                        }
                        None => {
                            let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::same(8),
                                text_col.linear_multiply(0.06),
                            );
                            draw_icon_image(
                                ui.painter(),
                                rect.center(),
                                22.0,
                                text_col.linear_multiply(0.4),
                            );
                            resp
                        }
                    }
                })
                .inner
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text_named("Phóng to ảnh");
                ui.painter().rect_stroke(
                    img_resp.rect,
                    CornerRadius::same(8),
                    Stroke::new(1.0_f32, pal.border),
                    egui::StrokeKind::Inside,
                );
                if img_resp.clicked() {
                    action = Some(BubbleAction::OpenImagePopup {
                        tex_key: key.clone(),
                        full_url: full_url.clone(),
                        title: file_name.to_string(),
                        sender: msg.sender.clone(),
                        time: msg.time.clone(),
                    });
                }
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(truncate_chars(file_name, 42))
                            .role(TextRole::Label)
                            .color(text_col)
                            .strong(),
                    )
                    .truncate(),
                )
                .on_hover_text_named(file_name);
                let ext = file_name
                    .rsplit('.')
                    .next()
                    .filter(|_| file_name.contains('.'))
                    .unwrap_or_default()
                    .to_ascii_uppercase();
                let meta = if ext.is_empty() || "Hình ảnh".to_ascii_uppercase().contains(&ext) {
                    "Hình ảnh".to_string()
                } else {
                    format!("Hình ảnh · {ext}")
                };
                ui.label(
                    RichText::new(meta)
                        .role(TextRole::Caption)
                        .color(text_col.linear_multiply(0.7)),
                );
                ui.add_space(6.0);
                let secondary_btn_fill = pal.bg_elevated;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 0.0);
                    let open_resp = ui.add(egui::Button::new(RichText::new("Mở").role(TextRole::Label).color(pal.primary_hover).strong()).fill(pal.soft_tint(pal.primary)).stroke(Stroke::new(1.0_f32, pal.soft_stroke(pal.primary))).corner_radius(CornerRadius::same(8)).min_size(Vec2::new(54.0, 28.0))).on_hover_cursor(CursorIcon::PointingHand).on_hover_text_named("Xem ảnh phóng to trong ứng dụng");
                    if open_resp.clicked() {
                        action = Some(BubbleAction::OpenImagePopup {
                            tex_key: key,
                            full_url,
                            title: file_name.to_string(),
                            sender: msg.sender.clone(),
                            time: msg.time.clone(),
                        });
                    }
                    let save_resp = ui
                        .add(
                            egui::Button::new(
                                RichText::new("Lưu về máy")
                                    .role(TextRole::Label)
                                    .color(pal.text_primary),
                            )
                            .fill(secondary_btn_fill)
                            .stroke(Stroke::new(1.0_f32, pal.border))
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(88.0, 28.0)),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text_named("Tải ảnh về máy");
                    if save_resp.clicked() {
                        if let Some(dl_url) = attachment_download_target(msg) {
                            action = Some(BubbleAction::SaveMedia {
                                url: dl_url.to_string(),
                                file_name: file_name.to_string(),
                            });
                        }
                    }
                });
                return action;
        }
    }

    render_doc_card(
        ui,
        msg,
        AttachmentKind::Image,
        file_name,
        text_col,
        pal,
        doc,
    )
}

pub fn compute_video_thumb_size(tw: usize, th: usize, max_text_width: f32) -> (f32, f32) {
    let tw_f = (tw.max(1)) as f32;
    let th_f = (th.max(1)) as f32;
    if th_f > tw_f {
        // Portrait / vertical video (e.g. 9:16 or 3:4)
        let max_h = 260.0_f32;
        let max_w = max_text_width.max(1.0).clamp(1.0, 220.0);
        let scale = (max_w / tw_f).min(max_h / th_f);
        let w = (tw_f * scale).clamp(140.0_f32.min(max_w), max_w).ceil();
        let h = (th_f * scale).clamp(160.0_f32.min(max_h), max_h).ceil();
        (w, h)
    } else {
        // Landscape / horizontal video (e.g. 16:9 or 4:3)
        let max_w = max_text_width.max(1.0).clamp(1.0, 280.0);
        let max_h = 180.0_f32;
        let scale = (max_w / tw_f).min(max_h / th_f);
        let w = (tw_f * scale).clamp(160.0_f32.min(max_w), max_w).ceil();
        let h = (th_f * scale).clamp(100.0_f32.min(max_h), max_h).ceil();
        (w, h)
    }
}

/// Round download button over the top-right corner of a photo or video, shown while the
/// pointer is over `media_rect`. Registered after the media widget so it wins the click.
/// Returns `true` when it was clicked.
fn media_save_overlay(ui: &mut egui::Ui, media_rect: Rect, id: Id) -> bool {
    if !ui.rect_contains_pointer(media_rect) {
        return false;
    }
    let size = (media_rect.width().min(media_rect.height()) * 0.4).clamp(18.0, 30.0);
    let btn = Rect::from_min_size(
        Pos2::new(media_rect.right() - size - 6.0, media_rect.top() + 6.0),
        Vec2::splat(size),
    );
    let resp = ui
        .interact(btn, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text_named("Tải về máy");
    let alpha = if resp.hovered() { 240 } else { 190 };
    ui.painter().circle_filled(
        btn.center(),
        size * 0.5,
        Color32::from_black_alpha(alpha),
    );
    draw_lucide_icon(
        ui.painter(),
        btn.center(),
        lucide::DOWNLOAD,
        size * 0.55,
        Color32::WHITE,
    );
    resp.clicked()
}

/// Video thumbnail with a play overlay and the title below. With `tex` `None` it draws an
/// empty box of the declared video size, holding the space until the thumbnail loads.
pub(super) fn render_video_thumb_block(
    ui: &mut egui::Ui,
    tex: Option<&TextureHandle>,
    key: &str,
    msg: &ChatMessage,
    title_str: &str,
    text_col: Color32,
    max_text_width: f32,
) -> Option<BubbleAction> {
    let tex_size = tex.map(|t| t.resolution());
    if tex_size.is_some_and(|[tw, th]| tw <= 2 || th <= 2) {
        return None;
    }
    let src = media_source_size(msg, tex_size)?;
    let (thumb_w, img_h) = compute_video_thumb_size(src.x as usize, src.y as usize, max_text_width);
    let size = Vec2::new(thumb_w, img_h);
    let img_resp = match tex {
        Some(tex) => ui.add(
            egui::Image::new(tex)
                .fit_to_exact_size(size)
                .maintain_aspect_ratio(false)
                .corner_radius(CornerRadius::same(8))
                .sense(Sense::click()),
        ),
        None => {
            let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::same(8), text_col.linear_multiply(0.06));
            resp
        }
    }
    .on_hover_cursor(CursorIcon::PointingHand)
    .on_hover_text_named("Bấm để xem video");
    let pill_r = egui::Rect::from_center_size(img_resp.rect.center(), Vec2::new(46.0, 46.0));
    ui.painter()
        .circle_filled(pill_r.center(), 23.0, Color32::from_black_alpha(140));
    draw_icon_play(
        ui.painter(),
        pill_r.center() + Vec2::new(2.0, 0.0),
        20.0,
        Color32::WHITE,
    );
    let save_clicked =
        media_save_overlay(ui, img_resp.rect, Id::unique(("video_save", &msg.id, msg.ts)));
    ui.add_space(4.0);
    ui.label(
        RichText::new(truncate_chars(title_str, 60))
            .role(TextRole::Label)
            .color(text_col),
    );
    if save_clicked {
        if let Some(url) = msg.link_url.as_deref().filter(|u| !u.is_empty()) {
            return Some(BubbleAction::SaveMedia {
                url: url.to_string(),
                file_name: title_str.to_string(),
            });
        }
    }
    if img_resp.clicked() {
        if let Some(url) = msg.link_url.as_deref().filter(|u| !u.is_empty()) {
            return Some(BubbleAction::OpenVideoPlayer {
                url: url.to_string(),
                title: title_str.to_string(),
                sender: msg.sender.clone(),
                time: msg.time.clone(),
                thumb_key: Some(key.to_string()),
            });
        }
    }
    None
}

/// Video bubble: inline thumbnail (Zalo `link_thumb`, photo CDN, or ffmpeg frame) + play overlay.
/// Missing ffmpeg or missing thumbnail falls back to the plain clickable card, never a crash.
#[allow(clippy::too_many_arguments)]
fn render_video_card(
    ui: &mut egui::Ui,
    msg: &ChatMessage,
    file_name: &str,
    text_col: Color32,
    pal: &ThemePalette,
    max_text_width: f32,
    sticker_textures: &HashMap<String, TextureHandle>,
    loading_stickers: &mut HashSet<String>,
    failed_stickers: &HashMap<String, (u8, std::time::Instant)>,
) -> Option<BubbleAction> {
    let raw_title = msg
        .link_title
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or(file_name);
    let title_str = if raw_title.len() > 20 && !raw_title.contains(' ') && !raw_title.contains('.') {
        "Video".to_string()
    } else {
        raw_title.to_string()
    };
    let thumb_url = msg
        .link_thumb
        .as_deref()
        .filter(|u| {
            !u.is_empty()
                && (u.starts_with("http://") || u.starts_with("https://"))
                && !u.to_ascii_lowercase().contains("/renewmedia")
        })
        .or_else(|| {
            msg.link_url
                .as_deref()
                .filter(|u| !u.is_empty() && crate::chat::is_zalo_photo_cdn_url(u))
        });
    if let Some(thumb_url) = thumb_url {
        let key = crate::gui::thumb_cache_key(thumb_url);
        crate::gui::queue_sticker_fetch(
            sticker_textures,
            loading_stickers,
            failed_stickers,
            key.clone(),
            thumb_url.to_string(),
        );
        let tex = sticker_textures.get(&key);
        if tex.is_some() {
            crate::gui::mark_texture_used(&key);
        }
        if tex.is_some() || (msg.media_size.is_some() && !failed_stickers.contains_key(&key)) {
            return render_video_thumb_block(
                ui,
                tex,
                &key,
                msg,
                &title_str,
                text_col,
                max_text_width,
            );
        }
    }
    if let Some(url) = msg.link_url.as_deref().filter(|u| !u.is_empty()) {
        let key = video_thumb_key(url);
        if !sticker_textures.contains_key(&key)
            && !failed_stickers.contains_key(&key)
            && loading_stickers.insert(key.clone())
        {
            if let Some(tx) = WORKER_TX.get() {
                let _ = tx.send(WorkerCmd::FetchVideoThumbnail {
                    scope: super::backup_media_scope(),
                    key: key.clone(),
                    url: url.to_string(),
                });
            }
        }
        let tex = sticker_textures.get(&key);
        if tex.is_some() {
            crate::gui::mark_texture_used(&key);
        }
        if tex.is_some()
            || (msg.media_size.is_some()
                && loading_stickers.contains(&key)
                && !failed_stickers.contains_key(&key))
        {
            return render_video_thumb_block(
                ui,
                tex,
                &key,
                msg,
                &title_str,
                text_col,
                max_text_width,
            );
        }
    }
    render_video_fallback_card(ui, msg, &title_str, file_name, text_col, pal)
}

fn render_video_fallback_card(
    ui: &mut egui::Ui,
    msg: &ChatMessage,
    title_str: &str,
    _file_name: &str,
    text_col: Color32,
    pal: &ThemePalette,
) -> Option<BubbleAction> {
    let link_col = pal.link_text;
    let (icon, kind_label) = attachment_kind_label(AttachmentKind::Video);
    ui.label(
        RichText::new(format!("{icon}  {}", truncate_chars(title_str, 48)))
            .role(TextRole::Body)
            .color(text_col)
            .strong(),
    );
    ui.add_space(2.0);
    let sub_resp = ui
        .add(
            egui::Label::new(
                RichText::new(format!("{kind_label} · Bấm để xem"))
                    .role(TextRole::Label)
                    .color(link_col),
            )
            .sense(Sense::click()),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    if sub_resp.clicked() {
        if let Some(url) = msg.link_url.as_deref().filter(|u| !u.is_empty()) {
            return Some(BubbleAction::OpenVideoPlayer {
                url: url.to_string(),
                title: title_str.to_string(),
                sender: msg.sender.clone(),
                time: msg.time.clone(),
                thumb_key: None,
            });
        }
    }
    None
}

/// Voice bubble: play button + duration. Playback downloads bytes on the worker
/// then opens them in the OS default player (no new audio dep).
fn render_voice_card(
    ui: &mut egui::Ui,
    msg: &ChatMessage,
    kind: AttachmentKind,
    file_name: &str,
    text_col: Color32,
    pal: &ThemePalette,
    max_text_width: f32,
) -> Option<BubbleAction> {
    let (icon, kind_label) = attachment_kind_label(kind);
    let duration = voice_duration_secs(msg);
    let mut action = None;
    ui.horizontal(|ui| {
        let play_resp = ui
            .add(
                egui::Button::new("")
                    .min_size(Vec2::new(34.0, 34.0))
                    .corner_radius(CornerRadius::same(17))
                    .fill(pal.primary),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text_named("Bấm để nghe tin nhắn thoại");
        draw_icon_play(
            ui.painter(),
            play_resp.rect.center() + Vec2::new(1.5, 0.0),
            15.0,
            pal.primary_fg,
        );
        if play_resp.clicked() {
            if let Some(url) = msg.voice_playback_url() {
                action = Some(BubbleAction::PlayVoice {
                    url,
                    file_name: file_name.to_string(),
                    msg_id: msg.id.clone(),
                });
            }
        }
        ui.vertical(|ui| {
            ui.label(
                RichText::new(format!("{icon}  {kind_label}"))
                    .role(TextRole::Label)
                    .color(text_col)
                    .strong(),
            );
            // Vector waveform bars deterministically seeded by message id
            let wave_w = (max_text_width - 52.0).clamp(56.0, 148.0);
            let bar_count = ((wave_w / 5.0) as usize).clamp(8, 24);
            let (wave_rect, _) = ui.allocate_exact_size(Vec2::new(wave_w, 16.0), Sense::hover());
            let mut seed = msg
                .id
                .bytes()
                .fold(0x9E37_79B9_7F4A_7C15_u64, |acc, b| acc.rotate_left(5) ^ (b as u64));
            for i in 0..bar_count {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                let amp = 0.25 + ((seed >> 48) as f32 / 65535.0) * 0.72;
                let bh = (14.0 * amp).max(3.5);
                let bx = wave_rect.left() + (i as f32) * 5.0 + 1.5;
                if bx + 2.5 <= wave_rect.right() {
                    let bar_r = Rect::from_center_size(
                        Pos2::new(bx, wave_rect.center().y),
                        Vec2::new(2.5, bh),
                    );
                    ui.painter().rect_filled(bar_r, CornerRadius::same(1), pal.primary);
                }
            }
            ui.label(
                RichText::new(format_duration_mmss(duration))
                    .role(TextRole::Label)
                    .color(text_col.linear_multiply(0.75)),
            );
        });
    });
    action
}

/// Extensions supported by the in-app universal previewer (`doc_preview::is_previewable_ext`).
pub(super) fn previewable_ext(file_name: &str) -> bool {
    let ext = crate::chat::attachment_file_extension(file_name);
    crate::doc_preview::is_previewable_ext(&ext)
}

struct DocumentPreview<'a> {
    preview: Option<&'a str>,
    preview_page: Option<(&'a TextureHandle, usize)>,
    preview_loading: bool,
    preview_error: Option<&'a str>,
    saved_path: Option<&'a std::path::Path>,
    time_note: Option<&'a TimeNote>,
}

/// File card buttons in display order: icon and label.
const DOC_OPEN: (&str, &str) = (lucide::EXTERNAL_LINK, "Mở");
const DOC_SAVE: (&str, &str) = (lucide::DOWNLOAD, "Lưu về máy");
const DOC_PREVIEW: (&str, &str) = (lucide::EYE, "Xem trước");
const DOC_REVEAL: (&str, &str) = (lucide::FOLDER_OPEN, "Mở thư mục");
const DOC_BUTTON_PAD_X: f32 = 8.0;
const DOC_BUTTON_GAP: f32 = 6.0;

fn doc_button_text((icon, label): (&str, &str)) -> String {
    format!("{icon} {label}")
}

/// Width that keeps every file card button on one row, plus a point per button for rounding.
fn doc_buttons_width(ui: &egui::Ui, file_name: &str) -> f32 {
    let mut buttons = vec![DOC_OPEN, DOC_SAVE];
    if previewable_ext(file_name) {
        buttons.push(DOC_PREVIEW);
    }
    buttons.push(DOC_REVEAL);
    let text_w: f32 = ui.fonts_mut(|f| {
        buttons
            .iter()
            .map(|b| {
                f.layout_no_wrap(doc_button_text(*b), role_font(TextRole::Label), Color32::WHITE)
                    .size()
                    .x
            })
            .sum()
    });
    let count = buttons.len() as f32;
    (text_w + count * (DOC_BUTTON_PAD_X * 2.0 + 1.0) + (count - 1.0) * DOC_BUTTON_GAP).ceil()
}

fn doc_button(
    ui: &mut egui::Ui,
    button: (&str, &str),
    primary: bool,
    hover: &str,
    pal: &ThemePalette,
) -> bool {
    let (color, fill, stroke) = if primary {
        (pal.primary_hover, pal.soft_tint(pal.primary), pal.soft_stroke(pal.primary))
    } else {
        (pal.text_primary, pal.bg_elevated, pal.border)
    };
    ui.add(
        egui::Button::new(RichText::new(doc_button_text(button)).role(TextRole::Label).color(color))
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, stroke))
            .corner_radius(CornerRadius::same(8))
            .min_size(Vec2::new(0.0, 28.0)),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
    .on_hover_text_named(hover)
    .clicked()
}

fn render_doc_card(
    ui: &mut egui::Ui,
    msg: &ChatMessage,
    kind: AttachmentKind,
    file_name: &str,
    text_col: Color32,
    pal: &ThemePalette,
    params: DocumentPreview<'_>,
) -> Option<BubbleAction> {
    let DocumentPreview { preview, preview_page, preview_loading, preview_error, saved_path, time_note } = params;
    let (icon, kind_label) = attachment_kind_label(kind);
    let mut action = None;

    // 1. Header: 40x40 Icon Badge on left + File Name & Metadata on right
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(10.0, 0.0);
        let icon_col = match kind {
            AttachmentKind::Pdf => rgb(fixed::ATTACH_PDF),
            AttachmentKind::Word => rgb(fixed::ATTACH_WORD),
            AttachmentKind::Excel => rgb(fixed::ATTACH_EXCEL),
            AttachmentKind::PowerPoint => rgb(fixed::ATTACH_POWERPOINT),
            AttachmentKind::Archive => rgb(fixed::ATTACH_ARCHIVE),
            _ => pal.primary,
        };
        let (badge_rect, _) = ui.allocate_exact_size(Vec2::new(40.0, 40.0), Sense::hover());
        ui.painter()
            .rect_filled(badge_rect, CornerRadius::same(8), pal.soft_tint(icon_col));
        ui.painter().rect_stroke(
            badge_rect,
            CornerRadius::same(8),
            Stroke::new(1.0_f32, pal.soft_stroke(icon_col)),
            egui::StrokeKind::Inside,
        );
        draw_lucide_icon(ui.painter(), badge_rect.center(), icon, 20.0, icon_col);

        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(0.0, 2.0);
            let display_name = truncate_chars(file_name, 50);
            ui.add(
                egui::Label::new(
                    RichText::new(display_name)
                        .role(TextRole::Body)
                        .color(text_col)
                        .strong(),
                )
                .wrap(),
            )
            .on_hover_text_named(file_name);

            let ext = crate::chat::attachment_file_extension(file_name).to_ascii_uppercase();
            let meta = if ext.is_empty() || kind_label.to_ascii_uppercase().contains(&ext) {
                kind_label.to_string()
            } else if kind_label.eq_ignore_ascii_case("Bài thuyết trình") {
                format!("{kind_label} {ext}")
            } else {
                format!("{kind_label} · {ext}")
            };
            let line = Vec2::new(ui.available_width(), ui.text_style_height(&egui::TextStyle::Body));
            ui.allocate_ui_with_layout(line, Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);
                if let Some(note) = time_note {
                    note.show(ui, TextRole::Caption);
                    note.placed.set(true);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let saved_dir = saved_path.and_then(|p| p.parent());
                    let left = match saved_dir {
                        Some(dir) => format!("{} Đã lưu · {}", lucide::CHECK, dir.display()),
                        None => meta,
                    };
                    let label = ui.add(
                        egui::Label::new(
                            RichText::new(left)
                                .role(TextRole::Caption)
                                .color(text_col.linear_multiply(0.7)),
                        )
                        .truncate(),
                    );
                    if let Some(path) = saved_path {
                        label.on_hover_text_named(path.display().to_string());
                    }
                });
            });
        });
    });

    ui.add_space(8.0);

    // 2. Action buttons: harmonious dimensions, matching rounding and styling
    let secondary_btn_fill = pal.bg_elevated;
    let secondary_btn_stroke = Stroke::new(1.0_f32, pal.border);

    let can_fetch_preview = preview.is_none()
        && preview_page.is_none()
        && !preview_loading
        && preview_error.is_none()
        && previewable_ext(file_name);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(DOC_BUTTON_GAP);
        ui.spacing_mut().button_padding.x = DOC_BUTTON_PAD_X;
        if doc_button(ui, DOC_OPEN, true, "Mở bằng ứng dụng mặc định / trình duyệt", pal) {
            if super::drive_files::is_on_drive(ui.ctx(), &msg.id) {
                action = Some(BubbleAction::OpenStoredFile {
                    url: msg.link_url.clone().unwrap_or_default(),
                    file_name: file_name.to_string(),
                    msg_id: msg.id.clone(),
                });
            } else if let Some(url) = msg.link_url.as_deref().filter(|u| !u.is_empty()) {
                if !url.to_ascii_lowercase().contains("/renewmedia") {
                    let _ = open_external_url(url);
                } else {
                    action = Some(BubbleAction::DownloadFile {
                        url: url.to_string(),
                        file_name: file_name.to_string(),
                    });
                }
            }
        }
        if doc_button(ui, DOC_SAVE, false, "Chọn nơi lưu, tải về rồi mở thư mục", pal) {
            if let Some(url) = attachment_download_target(msg) {
                action = Some(BubbleAction::SaveFileAs {
                    url: url.to_string(),
                    file_name: file_name.to_string(),
                });
            }
        }
        if can_fetch_preview
            && doc_button(ui, DOC_PREVIEW, false, "Xem trước trang tài liệu ngay trong app", pal)
        {
            if let Some(url) = msg.link_url.as_deref().filter(|u| !u.is_empty()) {
                action = Some(BubbleAction::FetchDocPreview {
                    url: url.to_string(),
                    file_name: file_name.to_string(),
                    msg_id: msg.id.clone(),
                });
            }
        }
        let reveal_hint = "Mở thư mục chứa tập tin (chưa lưu thì chọn nơi lưu trước)";
        if doc_button(ui, DOC_REVEAL, false, reveal_hint, pal) {
            if let Some(url) = attachment_download_target(msg) {
                action = Some(BubbleAction::RevealFile {
                    url: url.to_string(),
                    file_name: file_name.to_string(),
                    is_media: false,
                });
            }
        }
    });

    if let Some((page_tex, total_pages)) = preview_page {
        ui.add_space(6.0);
        let [tw, th] = page_tex.resolution();
        let avail_w = ui.available_width().clamp(160.0, 320.0);
        let aspect = (th.max(1) as f32) / (tw.max(1) as f32);
        let disp_h = (avail_w * aspect).clamp(110.0, 260.0);
        let disp_w = (disp_h / aspect).min(avail_w).max(120.0);
        let frame_resp = egui::Frame::new()
            .fill(Color32::WHITE)
            .corner_radius(CornerRadius::same(8))
            .stroke(Stroke::new(1.0_f32, pal.border))
            .stroke_inside()
            .show(ui, |ui| {
                ui.add(
                    egui::Image::new(page_tex)
                        .fit_to_exact_size(Vec2::new(disp_w, disp_h))
                        .corner_radius(CornerRadius::same(8))
                        .sense(Sense::click()),
                )
            });
        let badge_txt = if total_pages > 1 {
            format!("Trang 1 / {total_pages}")
        } else {
            "Trang 1".to_string()
        };
        let pill_rect = Rect::from_min_size(
            Pos2::new(
                frame_resp.response.rect.right() - 78.0,
                frame_resp.response.rect.bottom() - 24.0,
            ),
            Vec2::new(72.0, 18.0),
        );
        ui.painter().rect_filled(
            pill_rect,
            CornerRadius::same(6),
            Color32::from_black_alpha(200),
        );
        ui.painter().text(
            pill_rect.center(),
            egui::Align2::CENTER_CENTER,
            badge_txt,
            role_font(TextRole::Caption),
            Color32::WHITE,
        );
        if frame_resp
            .inner
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text_named("Bấm để mở trình xem tài liệu đầy đủ")
            .clicked()
        {
            action = Some(BubbleAction::OpenDocViewer {
                msg_id: msg.id.clone(),
                file_name: file_name.to_string(),
            });
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let full_resp = ui
                .add(
                    egui::Button::new(
                        RichText::new("Xem đầy đủ").role(TextRole::Label).color(pal.text_primary),
                    )
                    .fill(secondary_btn_fill)
                    .stroke(secondary_btn_stroke)
                    .corner_radius(CornerRadius::same(8))
                    .min_size(Vec2::new(92.0, 26.0)),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text_named("Mở trình xem trang đầy đủ trong app");
            if full_resp.clicked() {
                action = Some(BubbleAction::OpenDocViewer {
                    msg_id: msg.id.clone(),
                    file_name: file_name.to_string(),
                });
            }
        });
    } else if let Some(text) = preview {
        let snippet = crate::doc_preview::snippet_lines(text, 6);
        ui.add_space(4.0);
        if !snippet.trim().is_empty() {
            egui::Frame::new()
                .fill(pal.bg_input)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(10, 8))
                .stroke(Stroke::new(1.0_f32, pal.border))
                .stroke_inside()
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(
                            snippet
                                .lines()
                                .map(|line| {
                                    let trimmed = line.trim();
                                    if (trimmed.starts_with("---") && trimmed.ends_with("---"))
                                        || (trimmed.starts_with("===") && trimmed.ends_with("==="))
                                    {
                                        format!("• {}", trimmed.trim_matches(['-', '=', ' ']))
                                    } else {
                                        line.to_string()
                                    }
                                })
                                .collect::<Vec<_>>()
                                .join("\n"),
                        )
                        .role(TextRole::Label)
                        .color(text_col.linear_multiply(0.8)),
                    );
                });
            ui.add_space(4.0);
        }
        ui.horizontal(|ui| {
            let full_resp = ui
                .add(
                    egui::Button::new(
                        RichText::new("Xem đầy đủ").role(TextRole::Label).color(pal.text_primary),
                    )
                    .fill(secondary_btn_fill)
                    .stroke(secondary_btn_stroke)
                    .corner_radius(CornerRadius::same(8))
                    .min_size(Vec2::new(92.0, 26.0)),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text_named("Mở toàn bộ nội dung trong app");
            if full_resp.clicked() {
                action = Some(BubbleAction::OpenDocViewer {
                    msg_id: msg.id.clone(),
                    file_name: file_name.to_string(),
                });
            }
        });
    } else if preview_loading {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                RichText::new("Đang dựng bản xem trước…")
                    .role(TextRole::Label)
                    .color(text_col.linear_multiply(0.7)),
            );
        });
    } else if let Some(err) = preview_error {
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!("Lỗi: {err}"))
                .role(TextRole::Label)
                .color(pal.danger_text),
        );
    }
    if let Some(asked) = super::drive_files::card_line(ui, pal, &msg.id) {
        action = Some(BubbleAction::DriveFile(asked));
    }
    ui.add_space(4.0);
    action
}

/// Best-effort voice duration in seconds from `history_source` params (`duration`, `fileSize`).
/// Unknown durations render as `--:--`; never fabricates a value.
fn voice_duration_secs(msg: &ChatMessage) -> Option<u64> {
    let from_src = msg.history_source.as_ref().and_then(|v| {
        v.get("meta")
            .and_then(|m| m.get("attachsList"))
            .and_then(|a| a.as_array())
            .and_then(|a| a.first())
            .or(Some(v))
    });
    from_src.and_then(crate::chat::voice_duration_secs_from_value)
}

fn format_duration_mmss(secs: Option<u64>) -> String {
    match secs {
        Some(s) => format!("{:02}:{:02}", s / 60, s % 60),
        None => "--:--".to_string(),
    }
}


pub(super) fn is_zalo_file_or_video_message(msg: &ChatMessage) -> bool {
    let trimmed = strip_recall_prefix(&msg.text);
    msg.kind == crate::message_model::MessageKind::Video
        || msg.kind == crate::message_model::MessageKind::File
        || matches!(
            msg.link_src.as_deref(),
            Some("Tập tin Zalo") | Some("Video Zalo")
        ) || trimmed.starts_with("[Tập tin]")
        || trimmed.starts_with("[Video]")
        || trimmed.starts_with("[Tin nhắn thoại]")
        || msg.link_url.as_deref().is_some_and(|u| {
            let l = u.to_ascii_lowercase();
            l.contains("/renewmedia") || l.contains("video-") || l.contains(".dlmd.me")
        })
}

pub(super) fn attachment_download_target(msg: &ChatMessage) -> Option<&str> {
    [msg.backup_media_ref.as_deref(), msg.link_url.as_deref()]
        .into_iter()
        .flatten()
        .find(|url| !url.is_empty())
}

/// Picture behind "Sao chép tin nhắn" for an image message: `(url, fallback_url)`. Copying such
/// a message's text would only put the "[Hình ảnh]" placeholder on the clipboard.
pub(super) fn message_copy_image_target(msg: &ChatMessage) -> Option<(String, Option<String>)> {
    if is_zalo_photo_message(msg) {
        if let Some(thumb_url) = photo_primary_url(msg) {
            return Some((photo_open_target(msg, thumb_url), Some(thumb_url.to_string())));
        }
    }
    if is_zalo_file_or_video_message(msg)
        && matches!(classify_attachment(msg), Some(AttachmentKind::Image))
    {
        if let Some(url) = attachment_download_target(msg) {
            return Some((url.to_string(), msg.link_thumb.clone()));
        }
    }
    None
}

/// Full-size URL the image viewer opens for a photo message (falls back to the thumb).
pub(super) fn photo_open_target(msg: &ChatMessage, thumb_url: &str) -> String {
    if let Some(url) = &msg.backup_media_ref {
        return url.clone();
    }
    msg.link_url
        .as_deref()
        .filter(|u| !u.is_empty() && crate::chat::is_safe_external_image_url(u))
        .or(Some(thumb_url).filter(|u| crate::chat::is_safe_external_image_url(u)))
        .unwrap_or(thumb_url)
        .to_string()
}

pub(super) fn photo_primary_url(msg: &ChatMessage) -> Option<&str> {
    if let Some(url) = msg
        .backup_media_ref
        .as_deref()
        .filter(|_| matches!(classify_attachment(msg), None | Some(AttachmentKind::Image)))
    {
        return Some(url);
    }
    if let Some(th) = msg
        .link_thumb
        .as_deref()
        .filter(|u| !u.is_empty() && crate::chat::is_zalo_photo_cdn_url(u))
    {
        return Some(th);
    }
    if let Some(lu) = msg
        .link_url
        .as_deref()
        .filter(|u| !u.is_empty() && crate::chat::is_zalo_photo_cdn_url(u))
    {
        return Some(lu);
    }
    let t = strip_recall_prefix(&msg.text);
    if crate::chat::is_zalo_photo_cdn_url(t) {
        return Some(t);
    }
    if let Some(pos) = t.find("https://").or_else(|| t.find("http://")) {
        let after = &t[pos..];
        let end = after.find(char::is_whitespace).unwrap_or(after.len());
        let candidate =
            after[..end].trim_end_matches([')', ']', ',', ';', '>']);
        if crate::chat::is_zalo_photo_cdn_url(candidate) {
            return Some(candidate);
        }
    }
    None
}

pub(super) fn photo_effective_url<'a>(
    msg: &'a ChatMessage,
    failed_stickers: &HashMap<String, (u8, std::time::Instant)>,
) -> Option<&'a str> {
    let original = msg
        .photo_original_url
        .as_deref()
        .filter(|url| crate::chat::is_safe_external_image_url(url));
    let primary = photo_primary_url(msg).or(original)?;
    let mut current = primary;
    for candidate in [msg.link_url.as_deref(), original].into_iter().flatten() {
        let key = crate::gui::thumb_cache_key(current);
        if !crate::gui::is_sticker_fetch_exhausted(failed_stickers, &key) {
            break;
        }
        if candidate != primary
            && (crate::chat::is_zalo_photo_cdn_url(candidate)
                || crate::chat::is_safe_external_image_url(candidate))
        {
            current = candidate;
        }
    }
    Some(current)
}

/// For each message in display order: the album run length when it starts a run of two or
/// more consecutive photos from the same side and sender sharing a `media_group` id (or sent
/// consecutively within a short burst when `media_group` is absent), `0` when it belongs to a
/// run started earlier (not drawn on its own), and `1` otherwise.
pub(crate) fn album_run_lengths(msgs: &[&ChatMessage]) -> Vec<usize> {
    let is_eligible_photo = |m: &ChatMessage| -> bool {
        let text = m.text.trim();
        let recalled = text == "[Tin nhắn đã thu hồi]" || text.starts_with("[Đã thu hồi]");
        !recalled && is_zalo_photo_message(m)
    };
    let album_key = |m: &ChatMessage| -> Option<(String, bool, String)> {
        let group = m.media_group.as_ref()?;
        let sender_key = if m.is_outgoing {
            String::new()
        } else {
            m.sender.clone()
        };
        is_eligible_photo(m).then(|| (group.id.clone(), m.is_outgoing, sender_key))
    };
    let mut out = vec![1usize; msgs.len()];
    let mut i = 0;
    while i < msgs.len() {
        if let Some(key) = album_key(msgs[i]) {
            let mut end = i + 1;
            while end < msgs.len() && album_key(msgs[end]).as_ref() == Some(&key) {
                end += 1;
            }
            if end - i >= 2 {
                out[i] = end - i;
                for slot in &mut out[i + 1..end] {
                    *slot = 0;
                }
            }
            i = end;
            continue;
        }
        if is_eligible_photo(msgs[i]) && msgs[i].media_group.is_none() && msgs[i].ts > 0 {
            let mut end = i + 1;
            while end < msgs.len()
                && end - i < 9
                && is_eligible_photo(msgs[end])
                && msgs[end].media_group.is_none()
                && msgs[end].ts > 0
                && msgs[end].is_outgoing == msgs[i].is_outgoing
                && (msgs[end].is_outgoing || msgs[end].sender == msgs[i].sender)
                && (msgs[end].ts - msgs[end - 1].ts).abs() <= 15_000
            {
                end += 1;
            }
            if end - i >= 2 {
                out[i] = end - i;
                for slot in &mut out[i + 1..end] {
                    *slot = 0;
                }
            }
            i = end;
            continue;
        }
        i += 1;
    }
    out
}

/// Widest a single photo is drawn.
const PHOTO_MAX_WIDTH: f32 = 420.0;
/// Tallest a single photo is drawn.
const PHOTO_MAX_HEIGHT: f32 = 340.0;
/// Narrowest frame around a photo sent on its own, so it stays easy to click.
const PHOTO_MIN_FRAME_WIDTH: f32 = 140.0;
/// Narrowest bubble around a photo with a caption, so the caption stays readable.
const PHOTO_MIN_BUBBLE_WIDTH: f32 = 280.0;
/// Below this height the time label would hide too much of the photo, so it goes underneath.
const PHOTO_TIME_INSIDE_MIN_HEIGHT: f32 = 120.0;

/// On-screen size of a single photo whose source is `src` pixels: at most 420 pt wide (never
/// past `max_width`) and 340 pt tall, never upscaled and always in the source's own shape.
/// [`photo_frame_size`] gives small or very narrow photos a box that is easy to click.
pub fn photo_display_size(src: Vec2, max_width: f32) -> Vec2 {
    let max_w = max_width.clamp(1.0, PHOTO_MAX_WIDTH.max(1.0));
    let (w, h) = (src.x.max(1.0), src.y.max(1.0));
    let scale = (max_w / w).min(PHOTO_MAX_HEIGHT / h).min(1.0);
    Vec2::new(
        (w * scale).ceil().min(max_w),
        (h * scale).ceil().min(PHOTO_MAX_HEIGHT),
    )
}

/// Box a photo drawn at `image` size is centred in. It is larger than the photo only when the
/// photo is narrower than `min_width` or too short to click; the photo is never stretched.
pub fn photo_frame_size(image: Vec2, min_width: f32, max_width: f32) -> Vec2 {
    let min_h = if image.x >= PHOTO_MIN_FRAME_WIDTH { 48.0 } else { 90.0 };
    Vec2::new(image.x.max(min_width.min(max_width)), image.y.max(min_h))
}

fn photo_time_fits_inside(frame: Vec2) -> bool {
    frame.y >= PHOTO_TIME_INSIDE_MIN_HEIGHT && frame.x >= 84.0
}

/// How a photo extends over the padding of the bubble around it, to touch the bubble's sides.
/// Such a bubble is exactly as wide as its photo and the caption wraps to that width.
#[derive(Clone, Copy)]
pub(super) struct PhotoBleed {
    /// Padding of the bubble.
    pad: Vec2,
    /// Nothing is drawn above the photo, so it also touches the bubble's top.
    top: bool,
    /// Corners of the bubble.
    rounding: CornerRadius,
}

impl PhotoBleed {
    fn top_pad(self) -> f32 {
        if self.top { self.pad.y } else { 0.0 }
    }
}

/// Corners of a photo: those of the bubble edge it touches, or its own when it has no bubble.
fn photo_corners(bleed: Option<PhotoBleed>) -> CornerRadius {
    match bleed {
        Some(b) if b.top => CornerRadius { nw: b.rounding.nw, ne: b.rounding.ne, sw: 0, se: 0 },
        Some(_) => CornerRadius::ZERO,
        None => CornerRadius::same(12),
    }
}

/// Reserve the space of a photo. With `bleed` the returned area reaches over the bubble's
/// padding while the layout only counts the part inside it, so the bubble does not grow.
fn allocate_photo_frame(
    ui: &mut egui::Ui,
    frame: Vec2,
    bleed: Option<PhotoBleed>,
) -> (Rect, egui::Response) {
    let Some(b) = bleed else {
        return ui.allocate_exact_size(frame, Sense::click());
    };
    let inside = Vec2::new(frame.x - b.pad.x * 2.0, frame.y - b.top_pad()).max(Vec2::ZERO);
    let (id, slot) = ui.allocate_space(inside);
    let rect = Rect::from_min_size(slot.min - Vec2::new(b.pad.x, b.top_pad()), frame);
    (rect, ui.interact(rect, id, Sense::click()))
}

/// Draw `texture` at `image` size in the middle of `frame`, over a neutral backing when it does
/// not fill the frame. An inset photo gets less rounding, just enough to stay in the frame.
fn paint_photo(
    ui: &egui::Ui,
    texture: &TextureHandle,
    frame: Rect,
    image: Vec2,
    corners: CornerRadius,
    pal: &ThemePalette,
) {
    let gap = ((frame.size() - image) * 0.5).max(Vec2::ZERO).round();
    if gap != Vec2::ZERO {
        ui.painter().rect_filled(frame, corners, pal.bg_app);
    }
    let inset = gap.x.max(gap.y).min(255.0) as u8;
    let area = Rect::from_min_size(frame.min + gap, image.min(frame.size()));
    egui::Image::new(texture)
        .maintain_aspect_ratio(false)
        .corner_radius(CornerRadius {
            nw: corners.nw.saturating_sub(inset),
            ne: corners.ne.saturating_sub(inset),
            sw: corners.sw.saturating_sub(inset),
            se: corners.se.saturating_sub(inset),
        })
        .paint_at(ui, area);
}

/// Short status text over the top-left corner of a photo.
fn photo_corner_label(ui: &egui::Ui, photo: Rect, text: &str) {
    let galley =
        ui.painter().layout_no_wrap(text.to_string(), role_font(TextRole::Caption), Color32::WHITE);
    let pill = Rect::from_min_size(
        photo.min + Vec2::splat(10.0),
        galley.size() + Vec2::new(16.0, 6.0),
    );
    if !photo.contains_rect(pill) {
        return;
    }
    ui.painter().rect_filled(pill, CornerRadius::same(8), Color32::from_black_alpha(180));
    ui.painter().galley(pill.min + Vec2::new(8.0, 3.0), galley, Color32::WHITE);
}

/// Time of a photo too short to carry it, on the conversation background under the photo.
fn photo_time_below(
    ui: &mut egui::Ui,
    msg: &ChatMessage,
    outgoing: bool,
    width: f32,
    pal: &ThemePalette,
) {
    let galley = ui.painter().layout_no_wrap(
        with_edited_mark(msg, msg.time.clone()),
        role_font(TextRole::Caption),
        pal.text_muted,
    );
    let size = galley.size();
    let (slot, _) = ui.allocate_exact_size(Vec2::new(width.max(size.x), size.y), Sense::hover());
    let x = if outgoing { slot.right() - size.x } else { slot.left() };
    ui.painter().galley(Pos2::new(x, slot.top()), galley, pal.text_muted);
}

/// Larger version of a photo to download when the `have` pixels on screen are fewer than the
/// `need` pixels it covers. `None` when `have` is enough, or nothing larger is known. `need` is
/// capped at the size previews are decoded to, which no download could exceed.
pub fn sharper_photo_url<'a>(
    msg: &'a ChatMessage,
    shown_url: &str,
    have: [usize; 2],
    need: Vec2,
    exhausted: impl Fn(&str) -> bool,
) -> Option<&'a str> {
    let decode_cap = crate::gui::worker::target_decode_max_dim("thumb_") as f32;
    let need = need * (decode_cap / need.max_elem().max(1.0)).min(1.0);
    let enough = have[0] as f32 >= need.x * 0.95 && have[1] as f32 >= need.y * 0.95;
    let nothing_larger = msg
        .media_size
        .is_some_and(|[w, h]| w > 0 && h > 0 && w as usize <= have[0] && h as usize <= have[1]);
    if enough || nothing_larger || msg.backup_media_ref.is_some() {
        return None;
    }
    let shown_key = crate::gui::thumb_cache_key(shown_url);
    [msg.link_url.as_deref(), msg.photo_original_url.as_deref()]
        .into_iter()
        .flatten()
        .filter(|url| crate::chat::is_safe_external_image_url(url))
        .find(|url| {
            let key = crate::gui::thumb_cache_key(url);
            key != shown_key && !exhausted(&key)
        })
}

struct ShownPhoto<'a> {
    texture: &'a TextureHandle,
    key: String,
    /// A sharper version is on its way.
    sharper_loading: bool,
}

/// Texture to draw a photo with: the thumbnail, or a larger version once it is downloaded.
/// Starts that download when the thumbnail has too few pixels for the `need` it covers. A
/// download that is no larger or has another shape (an expired link) is ignored.
fn sharpest_photo_texture<'a>(
    msg: &ChatMessage,
    (thumb_url, thumb_key, thumb): (&str, &str, &'a TextureHandle),
    need: Vec2,
    textures: &'a HashMap<String, TextureHandle>,
    loading: &mut HashSet<String>,
    failed: &HashMap<String, (u8, std::time::Instant)>,
) -> ShownPhoto<'a> {
    let have = thumb.resolution();
    let mut shown =
        ShownPhoto { texture: thumb, key: thumb_key.to_string(), sharper_loading: false };
    let exhausted = |key: &str| crate::gui::is_sticker_fetch_exhausted(failed, key);
    let Some(url) = sharper_photo_url(msg, thumb_url, have, need, exhausted) else {
        return shown;
    };
    let key = crate::gui::thumb_cache_key(url);
    crate::gui::queue_sticker_fetch(textures, loading, failed, key.clone(), url.to_string());
    match textures.get(&key) {
        Some(larger) => {
            let [w, h] = larger.resolution().map(|v| v as f32);
            let [tw, th] = have.map(|v| v as f32);
            if w > tw && h > th && ((w * th) / (h * tw) - 1.0).abs() <= 0.03 {
                shown.texture = larger;
                shown.key = key;
            }
        }
        None => shown.sharper_loading = loading.contains(&key),
    }
    shown
}

/// Source size to lay out a single photo or video with. The sender's declared size wins, so the
/// loading placeholder and the loaded thumbnail take the same space. Once the thumbnail (`texture` pixels)
/// is loaded, the declared size is kept only if its aspect ratio matches the thumbnail's, so a
/// wrong or rotated declaration never stretches the image. `None` when neither is known.
pub fn media_source_size(msg: &ChatMessage, texture: Option<[usize; 2]>) -> Option<Vec2> {
    let declared = msg
        .media_size
        .filter(|&[w, h]| w > 0 && h > 0)
        .map(|[w, h]| Vec2::new(w as f32, h as f32));
    let texture = texture
        .filter(|&[tw, th]| tw > 0 && th > 0)
        .map(|[tw, th]| Vec2::new(tw as f32, th as f32));
    match (declared, texture) {
        (Some(d), Some(t)) if ((d.x / d.y) / (t.x / t.y) - 1.0).abs() > 0.03 => Some(t),
        (Some(d), _) => Some(d),
        (None, t) => t,
    }
}

/// Width of an album grid: up to 360 pt, never wider than the bubble's text area.
fn album_grid_width(max_text_width: f32) -> f32 {
    max_text_width.min(360.0).floor()
}

/// Pre-measure exact rendered width of an album grid: sum of tile widths plus gaps.
pub(super) fn album_rendered_width(count: usize, max_text_width: f32) -> f32 {
    let cols = album_columns(count);
    let gap = 3.0_f32;
    let grid_w = album_grid_width(max_text_width);
    let tile = ((grid_w - gap * (cols as f32 - 1.0)) / cols as f32).floor();
    let actual_cols = count.min(cols);
    (tile * actual_cols as f32 + gap * (actual_cols.saturating_sub(1) as f32)).min(grid_w)
}

/// Columns for an album grid: pairs and quads read best two-wide, everything else three-wide.
fn album_columns(count: usize) -> usize {
    match count {
        0..=2 | 4 => 2,
        _ => 3,
    }
}

/// UV sub-rectangle that center-crops a `tw`×`th` texture to a square tile ("cover").
fn cover_uv(tw: f32, th: f32) -> Rect {
    cover_uv_for(tw, th, 1.0)
}

/// UV sub-rectangle that center-crops a `tw`×`th` texture to a box of aspect ratio `target`
/// (width / height), so it fills the box without stretching.
pub fn cover_uv_for(tw: f32, th: f32, target: f32) -> Rect {
    if tw <= 0.0 || th <= 0.0 || target <= 0.0 || !target.is_finite() {
        return Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    }
    let ratio = (tw / th) / target;
    if ratio > 1.0 {
        let span = 1.0 / ratio;
        let start = (1.0 - span) / 2.0;
        Rect::from_min_max(Pos2::new(start, 0.0), Pos2::new(start + span, 1.0))
    } else {
        let span = ratio;
        let start = (1.0 - span) / 2.0;
        Rect::from_min_max(Pos2::new(0.0, start), Pos2::new(1.0, start + span))
    }
}

/// Size of a link preview's thumbnail box. Zalo sends no size for these, so the box is fixed
/// and the thumbnail is center-cropped into it.
fn link_thumb_box_size(max_text_width: f32) -> Vec2 {
    let w = max_text_width.min(260.0);
    Vec2::new(w, (w * 0.56).min(132.0).round())
}

/// Size of an image file's preview: a fixed 4:3 box, since files carry no image size.
pub fn image_file_preview_size(max_text_width: f32) -> (f32, f32) {
    compute_video_thumb_size(4, 3, max_text_width)
}

/// Draw an album as a grid of square, center-cropped thumbnails; clicking a tile opens it.
#[allow(clippy::too_many_arguments)]
fn render_photo_album_grid(
    ui: &mut egui::Ui,
    album: &[(usize, &ChatMessage)],
    sender_label: &str,
    pal: &ThemePalette,
    text_col: Color32,
    max_text_width: f32,
    sticker_textures: &HashMap<String, TextureHandle>,
    loading_stickers: &mut HashSet<String>,
    failed_stickers: &HashMap<String, (u8, std::time::Instant)>,
    emoji_textures: &HashMap<String, TextureHandle>,
    bleed: Option<PhotoBleed>,
    time_note: Option<&TimeNote>,
    md: MdOptions,
) -> Option<BubbleAction> {
    let mut action = None;
    let mut members: Vec<(usize, &ChatMessage)> = album.to_vec();
    members.sort_by_key(|(_, m)| m.media_group.as_ref().map(|g| g.index).unwrap_or(0));
    let cols = album_columns(members.len());
    let gap = 3.0_f32;
    let grid_w = album_grid_width(max_text_width + bleed.map_or(0.0, |b| b.pad.x * 2.0));
    let tile = ((grid_w - gap * (cols as f32 - 1.0)) / cols as f32).floor();
    let need = Vec2::splat(tile * ui.ctx().pixels_per_point());

    let mut over_padding = bleed.map(|b| {
        let rows = members.len().div_ceil(cols) as f32;
        let size = Vec2::new(grid_w, rows * tile + (rows - 1.0) * gap);
        let (rect, _) = allocate_photo_frame(ui, size, Some(b));
        ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)))
    });
    let grid_ui = over_padding.as_mut().unwrap_or(&mut *ui);
    grid_ui.spacing_mut().item_spacing = Vec2::splat(gap);
    for (row_idx, row) in members.chunks(cols).enumerate() {
        grid_ui.horizontal(|ui| {
            for (col_idx, &(member_idx, m)) in row.iter().enumerate() {
                let corners = match bleed {
                    Some(b) => {
                        let outer = photo_corners(Some(b));
                        CornerRadius {
                            nw: if row_idx == 0 && col_idx == 0 { outer.nw } else { 0 },
                            ne: if row_idx == 0 && col_idx + 1 == cols { outer.ne } else { 0 },
                            sw: 0,
                            se: 0,
                        }
                    }
                    None => CornerRadius::same(6),
                };
                let Some(thumb_url) = photo_effective_url(m, failed_stickers) else {
                    continue;
                };
                let key = crate::gui::thumb_cache_key(thumb_url);
                crate::gui::queue_sticker_fetch(
                    sticker_textures,
                    loading_stickers,
                    failed_stickers,
                    key.clone(),
                    thumb_url.to_string(),
                );
                let open_target = photo_open_target(m, thumb_url);
                let size = Vec2::splat(tile);
                let on_drive = super::drive_files::is_on_drive(ui.ctx(), &m.id);
                let is_exhausted = !sticker_textures.contains_key(&key)
                    && crate::gui::is_sticker_fetch_exhausted(failed_stickers, &key);
                let resp = match sticker_textures.get(&key) {
                    Some(tex) => {
                        crate::gui::mark_texture_used(&key);
                        let [tw, th] = tex.resolution();
                        let shown = sharpest_photo_texture(
                            m,
                            (thumb_url, &key, tex),
                            need,
                            sticker_textures,
                            loading_stickers,
                            failed_stickers,
                        );
                        ui.add(
                            egui::Image::new(shown.texture)
                                .uv(cover_uv(tw as f32, th as f32))
                                .fit_to_exact_size(size)
                                .maintain_aspect_ratio(false)
                                .corner_radius(corners)
                                .sense(Sense::click()),
                        )
                    }
                    None => {
                        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                        ui.painter().rect_filled(
                            rect,
                            corners,
                            text_col.linear_multiply(0.06),
                        );
                        draw_icon_image(
                            ui.painter(),
                            rect.center() - Vec2::new(0.0, if is_exhausted { 8.0 } else { 0.0 }),
                            20.0,
                            text_col.linear_multiply(0.4),
                        );
                        if is_exhausted {
                            ui.painter().text(
                                rect.center() + Vec2::new(0.0, 14.0),
                                egui::Align2::CENTER_CENTER,
                                if on_drive { "Trên Drive" } else { "Lỗi ảnh" },
                                role_font(TextRole::Caption),
                                text_col.linear_multiply(0.65),
                            );
                        }
                        resp
                    }
                };
                if resp.hovered() {
                    ui.painter().rect_stroke(
                        resp.rect,
                        corners,
                        Stroke::new(1.6_f32, pal.primary),
                        egui::StrokeKind::Middle,
                    );
                }
                let save_clicked =
                    media_save_overlay(ui, resp.rect, Id::unique(("album_save", &m.id, m.ts)));
                // Each tile has its own menu so reply / delete / recall hit this photo,
                // not the album's first one.
                if let Some(tile_action) = bubble_context_menu(
                    ui,
                    &resp,
                    m,
    (member_idx, sender_label),
                    pal,
                    emoji_textures,
                    false,
                ) {
                    action = Some(BubbleAction::AlbumMember {
                        idx: member_idx,
                        action: Box::new(tile_action),
                    });
                }
                let open_clicked = resp
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text_named(if is_exhausted && on_drive {
                        "Tải ảnh từ Google Drive"
                    } else if is_exhausted {
                        "Ảnh không khả dụng · Nhấn để thử tải lại"
                    } else {
                        "Bấm để xem ảnh phóng to trong ứng dụng"
                    })
                    .clicked();
                if save_clicked {
                    action = Some(BubbleAction::SaveMedia {
                        url: open_target,
                        file_name: m.link_title.clone().unwrap_or_else(|| "Hình ảnh".into()),
                    });
                } else if open_clicked {
                    if is_exhausted {
                        action = Some(BubbleAction::RetryMediaFetch {
                            key,
                            url: thumb_url.to_string(),
                        });
                    } else {
                        action = Some(BubbleAction::OpenImagePopup {
                            tex_key: key,
                            full_url: open_target,
                            title: "Hình ảnh".to_string(),
                            sender: sender_label.to_string(),
                            time: m.time.clone(),
                        });
                    }
                }
            }
        });
    }
    if let Some(cap) = members.iter().find_map(|(_, m)| extract_photo_user_caption(m)) {
        ui.add_space(5.0);
        let cap = crate::chat::text_emoticons_to_emoji(cap);
        if let Some(name) =
            render_chat_markdown_block_opts(ui, &cap, text_col, pal, md, time_note)
        {
            if action.is_none() {
                action = Some(BubbleAction::OpenMentionProfile { name, uid: None });
            }
        }
    }
    action
}

pub(super) fn is_zalo_photo_message(msg: &ChatMessage) -> bool {
    if matches!(
        msg.kind,
        crate::message_model::MessageKind::Location | crate::message_model::MessageKind::Contact
    ) || is_sticker_message(msg).is_some()
        || is_zalo_file_or_video_message(msg)
    {
        return false;
    }
    // msgType photo là authoritative (#118): server đã bảo đây là ảnh thì render
    // ảnh, kể cả khi link_url lạ/không thuộc allowlist CDN (host mới, renewmedia).
    let trimmed = strip_recall_prefix(&msg.text);
    if msg.link_src.as_deref() == Some("Hình ảnh Zalo")
        || trimmed == "[Hình ảnh]"
        || trimmed.starts_with("[Hình ảnh] ")
    {
        return true;
    }
    // Marked photo (link_src/[Hình ảnh]) giữ photo card + viewer kể cả khi
    // link_url extensionless/host lạ — mở bằng photo_primary_url an toàn (#2508).
    let marked_photo = msg.link_src.as_deref() == Some("Hình ảnh Zalo")
        || trimmed == "[Hình ảnh]"
        || trimmed.starts_with("[Hình ảnh] ");
    // If link_url points to a non-image webpage (e.g. YouTube, Google Docs, News), it is a rich link card, not a photo message.
    if !marked_photo {
        if let Some(lu) = msg.link_url.as_deref() {
            if !lu.is_empty() && !crate::chat::is_zalo_photo_cdn_url(lu) {
                return false;
            }
        }
    }
    msg.link_src.as_deref() == Some("Hình ảnh Zalo")
        || trimmed == "[Hình ảnh]"
        || trimmed.starts_with("[Hình ảnh] ")
        || msg
            .link_url
            .as_deref()
            .is_some_and(crate::chat::is_zalo_photo_cdn_url)
        || msg
            .link_thumb
            .as_deref()
            .is_some_and(crate::chat::is_zalo_photo_cdn_url)
        || crate::chat::is_zalo_photo_cdn_url(trimmed)
        || photo_primary_url(msg).is_some()
}

pub(super) fn extract_photo_user_caption(msg: &ChatMessage) -> Option<&str> {
    let is_valid_caption = |s: &str| -> bool {
        let t = s.trim();
        if t.is_empty() || t == "[Hình ảnh]" {
            return false;
        }
        let lower = t.to_ascii_lowercase();
        if [
            ".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp", ".jfif", ".tiff",
        ]
        .iter()
        .any(|ext| lower.ends_with(ext))
        {
            return false;
        }
        !t.starts_with("http://")
            && !t.starts_with("https://")
            && !t.ends_with(".zdn.vn")
            && !t.ends_with(".zadn.vn")
            && !t.ends_with(".dlfl.vn")
            && !t.contains("photo-stal")
            && !t.contains("zpcloud")
            && !t.contains("zpg-r")
            && Some(t) != msg.link_src.as_deref()
    };
    if let Some(desc) = msg.link_desc.as_deref().map(str::trim) {
        if is_valid_caption(desc) {
            return Some(desc);
        }
    }
    let mut trimmed = msg.text.trim();
    if let Some(s) = trimmed.strip_prefix("[Đã thu hồi]") {
        trimmed = s.trim();
    }
    let stripped = trimmed
        .strip_prefix("[Hình ảnh]")
        .map(str::trim)
        .unwrap_or(trimmed);
    if is_valid_caption(stripped) {
        Some(stripped)
    } else {
        None
    }
}
/// Badge `⏳ còn …` cho tin trong thread bật vanish. `None` = không hiển thị.
pub(super) fn vanish_badge_label(remain_ms: Option<i64>) -> Option<String> {
    let ms = remain_ms?;
    if ms <= 0 {
        return None;
    }
    Some(format!("⏳ {}", format_vanish_remaining(ms)))
}

/// Format thời gian còn lại ngắn gọn: `59p`, `23g`, `6ng`.
pub(super) fn format_vanish_remaining(remain_ms: i64) -> String {
    if remain_ms <= 0 {
        return "hết hạn".to_string();
    }
    let secs = remain_ms / 1000;
    if secs < 3600 {
        let m = (secs / 60).max(1);
        format!("{m}p")
    } else if secs < 86_400 {
        format!("{}g", secs / 3600)
    } else {
        format!("{}ng", secs / 86_400)
    }
}

/// Detect primary double-click on a bubble without nesting `egui::Context` locks.
fn check_bubble_double_click_reply(
    ui: &egui::Ui,
    bubble_rect: Rect,
    has_interactive_card: bool,
    vanished: bool,
) -> bool {
    if has_interactive_card || vanished {
        return false;
    }
    let (dbl_reply_enabled, modal_open) = ui.ctx().data(|d| {
        (
            d.get_temp::<bool>(Id::unique("pref_double_click_to_reply"))
                .unwrap_or(true),
            d.get_temp::<bool>(Id::unique("chat_overlay_modal_open"))
                .unwrap_or(false),
        )
    });
    if !dbl_reply_enabled || modal_open {
        return false;
    }
    let (dbl_clicked, interact_pos) = ui.input(|i| {
        (
            i.pointer.button_double_clicked(egui::PointerButton::Primary),
            i.pointer.interact_pos(),
        )
    });
    if !dbl_clicked {
        return false;
    }
    let Some(pos) = interact_pos else {
        return false;
    };
    if !bubble_rect.contains(pos) {
        return false;
    }
    ui.ctx()
        .layer_id_at(pos)
        .is_none_or(|layer| layer == ui.layer_id())
}

/// Buttons under an outgoing message the server has not confirmed.
fn render_unsent_actions(ui: &mut egui::Ui, pal: &ThemePalette) -> Option<BubbleAction> {
    let mut action = None;
    ui.horizontal(|ui| {
        let mut link = |text: &str, hint: &str| {
            ui.add(
                egui::Label::new(
                    RichText::new(text)
                        .role(TextRole::Label)
                        .color(pal.text_primary)
                        .underline(),
                )
                .selectable(false)
                .sense(Sense::click()),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text_named(hint)
            .clicked()
        };
        if link("Gửi lại", "Gửi lại tin nhắn này") {
            action = Some(BubbleAction::ResendUnsent);
        }
        if link("Xoá", "Bỏ tin nhắn chưa gửi được") {
            action = Some(BubbleAction::DiscardUnsent);
        }
    });
    action
}

/// Screen-reader label of a bubble: sender, time, text (capped) and delivery status.
fn bubble_a11y_label(msg: &ChatMessage, is_group: bool, thread_name: &str, is_latest_outgoing: bool) -> String {
    use crate::message_model::DeliveryState;
    let status = match msg.delivery {
        // Nobody "receives" a call log entry.
        _ if extract_call_card_view(msg).is_some() => None,
        DeliveryState::Pending => Some("Đang gửi"),
        DeliveryState::Failed => Some("Lỗi gửi"),
        DeliveryState::DeliveryUnknown => Some("Chưa rõ đã gửi"),
        DeliveryState::Read if msg.is_outgoing && is_latest_outgoing => Some("Đã xem"),
        _ if msg.is_outgoing && is_latest_outgoing => Some("Đã nhận"),
        _ => None,
    };
    let sender = if is_group || thread_name.is_empty() { msg.sender.as_str() } else { thread_name };
    let text = truncate_chars(&msg.text, 300);
    super::a11y::accessible_bubble_label(sender, msg.is_outgoing, &msg.time, &text, status)
}

/// What [`paint_typing_bubble`] shows.
pub(super) struct TypingBubble<'a> {
    /// Space given to the bubble; shorter than the bubble while it opens or closes.
    pub(super) rect: Rect,
    /// `None` for a group member that is not known yet.
    pub(super) name: Option<&'a str>,
    pub(super) avatar: Option<&'a str>,
    pub(super) opacity: f32,
    pub(super) motion: crate::chat_motion::Motion,
}

/// Three hopping dots in an incoming bubble, between the avatar and the name of whoever is typing.
pub(super) fn paint_typing_bubble(
    ui: &egui::Ui,
    response: &egui::Response,
    bubble: TypingBubble<'_>,
    pal: &ThemePalette,
    sticker_textures: &HashMap<String, TextureHandle>,
    loading_stickers: &mut HashSet<String>,
) {
    const AVATAR: f32 = 30.0;
    const BUBBLE_H: f32 = 36.0;
    const PAD: f32 = 15.0;
    const DOT: f32 = 8.0;
    const DOT_GAP: f32 = 5.0;
    const LABEL_GAP: f32 = 10.0;
    let who = bubble.name.filter(|n| !n.trim().is_empty()).unwrap_or("Có người");
    let label = format!("{who} đang soạn tin…");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &label));
    if !ui.is_rect_visible(bubble.rect) {
        return;
    }
    let mut painter = ui.painter().clone();
    painter.multiply_opacity(bubble.opacity);
    let top_left = bubble.rect.left_top();
    paint_user_avatar(
        &painter,
        (top_left + Vec2::splat(AVATAR / 2.0), AVATAR / 2.0),
        who,
        false,
        bubble.avatar,
        sticker_textures,
        loading_stickers,
    );
    let body = Rect::from_min_size(
        top_left + Vec2::new(AVATAR + ui.spacing().item_spacing.x, 0.0),
        Vec2::new(PAD * 2.0 + DOT * 3.0 + DOT_GAP * 2.0, BUBBLE_H),
    );
    let rounding = bubble_cluster_rounding(false, false);
    painter.add(pal.bubble_shadow(false).as_shape(body, rounding));
    let stroke = if pal.bubble_in_border == pal.bubble_in_bg {
        Stroke::NONE
    } else {
        Stroke::new(1.0_f32, pal.bubble_in_border)
    };
    painter.rect(body, rounding, pal.bubble_in_bg, stroke, egui::StrokeKind::Inside);
    let time = ui.input(|i| i.time);
    for index in 0..3 {
        let x = body.left() + PAD + DOT / 2.0 + index as f32 * (DOT + DOT_GAP);
        let lift = crate::chat_motion::dot_lift(index, time, bubble.motion);
        let y = body.center().y + crate::chat_motion::dot_offset(lift, bubble.motion);
        painter.circle_filled(
            Pos2::new(x, y),
            DOT / 2.0,
            pal.bubble_in_meta.lerp_to_gamma(pal.primary_text, lift),
        );
    }
    let left = body.right() + LABEL_GAP;
    let room = bubble.rect.right() - left;
    let text = controls::one_line(ui, &label, role_font(TextRole::Label), pal.text_secondary, room);
    let top = body.center().y - text.size().y / 2.0;
    painter.galley(Pos2::new(left, top), text, pal.text_secondary);
    let next = if bubble.motion.enabled() { 1.0 / crate::chat_motion::DOT_FPS } else { 0.5 };
    ui.ctx().request_repaint_after(std::time::Duration::from_secs_f32(next));
}

pub(super) struct ChatBubble<'a, 'cache> {
    pub(super) msg: &'a ChatMessage,
    pub(super) prev_same_sender: bool,
    pub(super) next_same_sender: bool,
    pub(super) is_latest_outgoing: bool,
    pub(super) is_group: bool,
    pub(super) thread_name: &'a str,
    pub(super) sender_avatar: Option<&'a str>,
    pub(super) pal: &'a ThemePalette,
    pub(super) sticker_textures: &'a HashMap<String, TextureHandle>,
    pub(super) loading_stickers: &'a mut HashSet<String>,
    pub(super) failed_stickers: &'a HashMap<String, (u8, std::time::Instant)>,
    pub(super) map_cache: &'a mut MapCacheState<'cache>,
    pub(super) emoji_textures: &'a HashMap<String, TextureHandle>,
    pub(super) idx: usize,
    pub(super) album: &'a [(usize, &'a ChatMessage)],
    pub(super) quoted_target: Option<&'a ChatMessage>,
    pub(super) vanish_remain: Option<i64>,
    pub(super) pending_translate: bool,
    pub(super) preview: Option<&'a str>,
    pub(super) preview_page: Option<(&'a TextureHandle, usize)>,
    pub(super) preview_loading: bool,
    pub(super) preview_error: Option<&'a str>,
    /// Where this attachment was saved this session.
    pub(super) saved_path: Option<&'a std::path::Path>,
    pub(super) md: MdOptions,
}

pub(super) fn render_chat_bubble(
    ui: &mut egui::Ui,
    params: ChatBubble<'_, '_>,
) -> Option<BubbleAction> {
    let ChatBubble { msg, prev_same_sender, next_same_sender, is_latest_outgoing, is_group, thread_name, sender_avatar, pal, sticker_textures, loading_stickers, failed_stickers, map_cache, emoji_textures, idx, album, quoted_target, vanish_remain, pending_translate, preview, preview_page, preview_loading, preview_error, saved_path, md } = params;
    let avail_w = (ui.available_width() - 8.0).max(140.0);
    let max_bubble_width = (avail_w * 0.72).clamp(140.0, 520.0).min(avail_w);
    let max_text_width = (max_bubble_width - 24.0).max(90.0);
    // Tin đã biến mất: vô hiệu mọi media/link card — chỉ render text hệ thống.
    let vanished = msg.text.trim() == crate::chat::VANISH_EXPIRED_TEXT;
    let recalled_plain = msg.text.trim() == "[Tin nhắn đã thu hồi]"
        || (msg.is_outgoing && msg.text.trim().starts_with("[Đã thu hồi]"));
    let is_anti_recalled_msg = !msg.is_outgoing && msg.text.trim().starts_with("[Đã thu hồi]");
    let suppress_cards = vanished || recalled_plain;
    let has_sticker = !suppress_cards && is_sticker_message(msg).is_some();
    let call_card_opt = if suppress_cards {
        None
    } else {
        extract_call_card_view(msg)
    };
    let is_call_card = call_card_opt.is_some();
    let is_photo_card = !suppress_cards && !has_sticker && !is_call_card && is_zalo_photo_message(msg);
    let is_file_card =
        !suppress_cards && !has_sticker && !is_call_card && is_zalo_file_or_video_message(msg);
    let oa_card_opt =
        if suppress_cards || has_sticker || is_call_card || is_photo_card || is_file_card {
            None
        } else {
            extract_oa_card_view(msg)
        };
    let is_oa_card = oa_card_opt.is_some();
    let is_location_card = !suppress_cards
        && !has_sticker
        && !is_call_card
        && !is_photo_card
        && !is_file_card
        && !is_oa_card
        && msg.resolved_location().is_some();
    let has_link_card = !suppress_cards
        && !has_sticker
        && !is_call_card
        && !is_photo_card
        && !is_file_card
        && !is_oa_card
        && !is_location_card
        && extract_message_link_view(msg).is_some();
    let is_contact_card = !suppress_cards && msg.kind == crate::message_model::MessageKind::Contact;
    let has_interactive_card = is_call_card
        || is_contact_card
        || is_oa_card
        || is_location_card
        || has_link_card
        || is_photo_card
        || is_file_card;

    let show_timestamp = !msg.time.is_empty()
        && (!next_same_sender
            || is_latest_outgoing
            || has_interactive_card
            || !msg.reactions.is_empty()
            || msg.is_starred);

    let is_pending_or_failed = matches!(
        msg.delivery,
        crate::message_model::DeliveryState::Pending
            | crate::message_model::DeliveryState::Failed
            | crate::message_model::DeliveryState::DeliveryUnknown
    );
    // Text bubbles carry reactions on their bottom edge; cards and stickers keep them inside.
    let edge_reactions = (!has_interactive_card && !has_sticker)
        .then(|| ReactionStrip::measure(ui, msg, emoji_textures))
        .flatten();

    let quote_view = resolve_quote_view(msg, quoted_target);
    let quote_w = if let Some(ref qv) = quote_view {
        let has_thumb_tex = quote_active_thumb_key(qv, failed_stickers).is_some_and(|(tkey, _)| {
            sticker_textures
                .get(&tkey)
                .is_some_and(|tex| tex.resolution()[0] > 2 && tex.resolution()[1] > 2)
        });
        let thumb_extra = if has_thumb_tex || qv.is_media_quote {
            42.0_f32
        } else {
            0.0_f32
        };
        let q_body_w = ui.fonts_mut(|f| {
            f.layout(
                truncate_chars(&qv.text, 80).into_owned(),
                role_font(TextRole::Label),
                Color32::WHITE,
                (max_text_width - 28.0 - thumb_extra).max(60.0),
            )
            .size()
            .x
        });
        let who = msg
            .reply_to_sender
            .as_deref()
            .filter(|sn| !sn.is_empty() && !sn.chars().all(|c| c.is_ascii_digit()))
            .unwrap_or("Tin nhắn trích dẫn");
        let q_who_w = ui.fonts_mut(|f| {
            f.layout_no_wrap(who.to_string(), role_font(TextRole::Caption), Color32::WHITE)
                .size()
                .x
        });
        (q_body_w.max(q_who_w) + 30.0 + thumb_extra).min(max_text_width)
    } else {
        0.0_f32
    };

    let photo_caption = if is_photo_card {
        extract_photo_user_caption(msg)
            .or_else(|| album.iter().find_map(|(_, m)| extract_photo_user_caption(m)))
    } else {
        None
    };
    let has_photo_caption = photo_caption.is_some();
    let is_frameless_photo = is_photo_card
        && !has_photo_caption
        && !is_anti_recalled_msg
        && quote_view.is_none();

    let sender_is_name = !msg.sender.is_empty()
        && msg.sender != "0"
        && !msg.sender.chars().all(|c| c.is_ascii_digit());
    let show_group_sender = !msg.is_outgoing && !prev_same_sender && is_group && sender_is_name;

    let (text_pad_h, text_pad_v) = crate::gui::ConversationDensity::current(ui.ctx()).bubble_padding();
    let photo_bleed = (is_photo_card && !is_frameless_photo).then(|| PhotoBleed {
        pad: Vec2::new(text_pad_h, text_pad_v),
        top: !show_group_sender && quote_view.is_none() && !is_anti_recalled_msg,
        rounding: bubble_cluster_rounding(msg.is_outgoing, prev_same_sender),
    });
    let photo_over_pad = photo_bleed.map_or(0.0, |b| b.pad.x * 2.0);

    // Pre-measure exact content width for both outgoing and incoming bubbles so every bubble,
    // photo, and call card hugs its content tightly without horizontal overflow or inner/outer frame mismatch.
    let anti_recall_min_w = if is_anti_recalled_msg {
        160.0_f32
    } else {
        0.0_f32
    };
    let content_width = (if has_sticker {
        116.0_f32
    } else if is_call_card {
        max_text_width.min(256.0)
    } else if let Some(oa_card) = &oa_card_opt {
        compute_oa_card_width(
            max_text_width,
            oa_card_has_banner(oa_card),
            !oa_card.items.is_empty(),
        )
    } else if is_contact_card {
        max_text_width.min(CONTACT_CARD_WIDTH)
    } else if is_location_card {
        max_text_width.min(280.0).max(220.0_f32.min(max_text_width))
    } else if is_photo_card && album.len() >= 2 {
        album_rendered_width(album.len(), max_text_width + photo_over_pad) - photo_over_pad
    } else if is_photo_card {
        let thumb_u = photo_effective_url(msg, failed_stickers).unwrap_or("");
        let tkey = crate::gui::thumb_cache_key(thumb_u);
        let max_w = max_text_width + photo_over_pad;
        let min_w = if photo_bleed.is_some() { PHOTO_MIN_BUBBLE_WIDTH } else { PHOTO_MIN_FRAME_WIDTH };
        let framed = |src| photo_frame_size(photo_display_size(src, max_w), min_w, max_w).x;
        let photo_w = if let Some(tex) = sticker_textures.get(&tkey) {
            crate::gui::mark_texture_used(&tkey);
            let [tw, th] = tex.resolution();
            if tw <= 2 || th <= 2 {
                max_text_width.min(260.0).max(110.0_f32.min(max_text_width)) + photo_over_pad
            } else {
                framed(media_source_size(msg, Some([tw, th])).unwrap_or(Vec2::splat(1.0)))
            }
        } else if let Some(src) = media_source_size(msg, None) {
            framed(src)
        } else {
            photo_placeholder_width(max_w).max(min_w).min(max_w)
        };
        photo_w - photo_over_pad
    } else if is_file_card || has_link_card {
        let att_kind = classify_attachment(msg);
        let is_visual_att = matches!(
            att_kind,
            Some(AttachmentKind::Video) | Some(AttachmentKind::Image)
        );
        let video_thumb_dim = if is_visual_att {
            let thumb_url = msg
                .link_thumb
                .as_deref()
                .filter(|u| {
                    !u.is_empty()
                        && (u.starts_with("http://") || u.starts_with("https://"))
                        && !u.to_ascii_lowercase().contains("/renewmedia")
                })
                .or_else(|| {
                    msg.link_url.as_deref().filter(|u| {
                        !u.is_empty()
                            && !u.to_ascii_lowercase().contains("/renewmedia")
                            && (att_kind == Some(AttachmentKind::Image)
                                || crate::chat::is_zalo_photo_cdn_url(u))
                    })
                });
            let key = thumb_url
                .map(crate::gui::thumb_cache_key)
                .or_else(|| {
                    msg.link_url
                        .as_deref()
                        .filter(|u| !u.is_empty())
                        .map(video_thumb_key)
                });
            let tex_size = key
                .as_ref()
                .and_then(|k| sticker_textures.get(k))
                .map(|t| t.resolution());
            if let Some(ref k) = key {
                if tex_size.is_some() {
                    crate::gui::mark_texture_used(k);
                }
            }
            let failed = key
                .as_ref()
                .is_some_and(|k| failed_stickers.contains_key(k));
            if att_kind == Some(AttachmentKind::Image) {
                let loaded = tex_size.is_some_and(|[tw, th]| tw > 2 && th > 2);
                let loading = key.is_some() && tex_size.is_none() && !failed;
                (loaded || loading).then(|| image_file_preview_size(max_text_width))
            } else if key.is_none()
                || (tex_size.is_none() && failed)
                || tex_size.is_some_and(|[tw, th]| tw <= 2 || th <= 2)
            {
                None
            } else {
                media_source_size(msg, tex_size).map(|src| {
                    compute_video_thumb_size(src.x as usize, src.y as usize, max_text_width)
                })
            }
        } else {
            None
        };
        if let Some((vw, _)) = video_thumb_dim {
            let min_att_w = if att_kind == Some(AttachmentKind::Image) {
                212.0_f32
            } else {
                0.0_f32
            };
            vw.max(min_att_w).min(max_text_width)
        } else {
            let has_thumb_box = msg
                .link_thumb
                .as_deref()
                .filter(|u| !u.is_empty())
                .map(|u| {
                    let key = crate::gui::thumb_cache_key(u);
                    let is_remote = u.starts_with("http://") || u.starts_with("https://");
                    sticker_textures.contains_key(&key)
                        || (is_remote && !failed_stickers.contains_key(&key))
                })
                .unwrap_or(false);
            if has_thumb_box {
                max_text_width.min(260.0)
            } else {
                let (cap, url, dom) = extract_message_link_view(msg).unwrap_or_default();
                let title = msg
                    .link_title
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| {
                        if !url.is_empty() {
                            &url
                        } else {
                            msg.text.trim()
                        }
                    });
                let desc = msg.link_desc.as_deref().unwrap_or("");
                let measure = |s: &str, sz: f32| -> f32 {
                    if s.is_empty() {
                        0.0
                    } else {
                        ui.fonts_mut(|f| {
                            f.layout(
                                truncate_chars(s, 110).into_owned(),
                                FontId::proportional(sz),
                                Color32::WHITE,
                                max_text_width.min(340.0),
                            )
                            .size()
                            .x
                        })
                    }
                };
                let w = if is_file_card {
                    (measure(title, 13.5) + 58.0).max(180.0)
                } else {
                    measure(title, 13.8)
                        .max(measure(&cap, 13.8))
                        .max(measure(desc, 12.3))
                        .max(measure(&dom, 12.6))
                        + 8.0
                };
                let is_doc_card = is_file_card
                    && !matches!(
                        att_kind,
                        Some(AttachmentKind::Video | AttachmentKind::Voice | AttachmentKind::Audio)
                    );
                let doc_row_w = if is_doc_card { doc_buttons_width(ui, title) } else { 0.0 };
                let max_w = if is_file_card { max_text_width.min(doc_row_w.max(380.0)) } else { max_text_width.min(360.0) };
                let safe_max_w = max_w.max(0.0);
                let preferred_min = if is_file_card { doc_row_w.max(280.0) } else { 160.0_f32 };
                let min_card_w = preferred_min.min(safe_max_w);
                w.clamp(min_card_w, safe_max_w.max(min_card_w))
                    .min(max_text_width.max(0.0))
                    .ceil()
            }
        }
    } else {
        let recalled_label_str;
        let display_str = if recalled_plain {
            recalled_label_str = format!("{} Tin nhắn đã được thu hồi", lucide::BAN);
            recalled_label_str.clone()
        } else if let Some(stripped) = msg.text.strip_prefix("[Đã thu hồi] ") {
            strip_markdown_syntax_for_width(stripped)
        } else {
            strip_markdown_syntax_for_width(&msg.text)
        };
        let measure_sz = if recalled_plain { 13.8 } else { 14.2 };
        let galley = ui.fonts_mut(|f| {
            f.layout(display_str, FontId::proportional(measure_sz), Color32::WHITE, max_text_width)
        });
        let mut text_w = galley.size().x;
        if show_timestamp || (msg.is_outgoing && is_pending_or_failed) {
            let note = if msg.is_outgoing {
                outgoing_status(msg, is_latest_outgoing, pal).0
            } else {
                with_edited_mark(msg, msg.time.clone())
            };
            let last_row = galley.rows.last().map_or(0.0, |r| r.rect().width());
            let inline = last_row + TimeNote::inline_width(ui, &note);
            if inline <= max_text_width {
                text_w = text_w.max(inline);
            }
        }
        let sender_w = if show_group_sender {
            ui.fonts_mut(|f| {
                f.layout_no_wrap(
                    truncate_chars(&msg.sender, 22).into_owned(),
                    role_font(TextRole::Label),
                    Color32::WHITE,
                )
                .size()
                .x
            }) + 8.0
        } else {
            0.0_f32
        };
        let marks_w = edge_reactions.as_ref().map_or(0.0, |strip| strip.size.x);
        let ts_min_w = if show_timestamp && is_latest_outgoing && msg.is_outgoing {
            96.0_f32
        } else {
            44.0_f32
        };
        text_w
            .max(quote_w)
            .max(sender_w)
            .max(marks_w)
            .max(ts_min_w)
            .min(max_text_width)
            .ceil()
            + 4.0
    })
    .max(anti_recall_min_w)
    .max(if is_photo_card { 0.0 } else { quote_w })
    .min(max_text_width);

    let h_margin = if is_frameless_photo {
        0.0_f32
    } else if has_sticker {
        2.0_f32
    } else {
        text_pad_h
    };
    let v_margin = if is_frameless_photo {
        0.0_f32
    } else if has_sticker {
        2.0_f32
    } else if is_call_card {
        text_pad_v.max(10.0)
    } else {
        text_pad_v
    };
    let content_width = content_width.min((ui.available_width() - h_margin * 2.0 - 16.0).max(120.0));
    let total_bubble_w = content_width + h_margin * 2.0 + 2.0;

    if msg.is_outgoing {
        let out_resp = ui.vertical(|ui| {
            let row_resp = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let left_pad = (ui.available_width() - total_bubble_w - 14.0).max(0.0);
                if left_pad > 0.0 {
                    ui.add_space(left_pad);
                }
                let fill = if has_sticker || is_frameless_photo {
                    Color32::TRANSPARENT
                } else if call_card_opt.is_some() {
                    pal.bg_elevated
                } else {
                    pal.bubble_out_bg
                };
                let stroke = if has_sticker || is_frameless_photo {
                    Stroke::NONE
                } else if is_anti_recalled_msg {
                    Stroke::new(1.2_f32, pal.warning)
                } else if call_card_opt.is_some() {
                    Stroke::new(1.0_f32, pal.border)
                } else {
                    Stroke::NONE
                };
                let rounding = bubble_cluster_rounding(true, prev_same_sender);
                // Solid accent bubble: everything painted inside it uses a re-based palette.
                let on_out_pal = (fill == pal.bubble_out_bg).then(|| pal.on_outgoing_bubble());

                let mut card_action = None;
                let mut quote_action = None;
                let mut reaction_action = None;
                let fr = egui::Frame::new()
                    .fill(fill)
                    .stroke(stroke)
                    .corner_radius(rounding)
                    .shadow(if fill == Color32::TRANSPARENT {
                        egui::epaint::Shadow::NONE
                    } else {
                        pal.bubble_shadow(true)
                    })
                    .inner_margin(Margin::from(Vec2::new(h_margin, v_margin)))
                    .stroke_inside()
                    .show(ui, |ui| {
                        let pal = on_out_pal.as_ref().unwrap_or(pal);
                        ui.spacing_mut().item_spacing = ui.ctx().global_style().spacing.item_spacing;
                        ui.set_min_width(content_width);
                        ui.set_max_width(content_width);
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            let body_gap = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, HEADER_GAP);
                            quote_action = render_quote_block_with_media(
                                ui,
                                msg,
                                pal,
                                true,
                                content_width,
                                quoted_target,
                                (Some(sticker_textures), Some(loading_stickers), Some(failed_stickers)),
                            );
                            ui.spacing_mut().item_spacing.y = body_gap;
                            let time_note = ((show_timestamp || is_pending_or_failed)
                                && !is_call_card
                                && !has_sticker
                                && !is_frameless_photo)
                                .then(|| {
                                let (status_str, status_col) =
                                    outgoing_status(msg, is_latest_outgoing, pal);
                                // Nhãn "(đã sửa)": tooltip liệt kê bản cũ; click handled
                                // qua menu "Xem lịch sử sửa" (BubbleAction::ShowEditHistory).
                                let hover = if msg.edited {
                                    "Tin này đã được sửa (thu hồi + gửi lại). Mở menu chuột phải → Xem lịch sử sửa."
                                } else {
                                    ""
                                };
                                let opacity = if is_latest_outgoing { read_receipt_opacity(ui, msg) } else { 1.0 };
                                TimeNote::new(status_str, status_col, hover).with_opacity(opacity)
                            });
                            if let Some(card) = &call_card_opt {
                                card_action = render_call_card_widget(ui, card, &msg.time, pal, content_width);
                            } else if !render_sticker_widget(
                                ui,
                                msg,
                                sticker_textures,
                                loading_stickers,
                                failed_stickers,
                            ) {
                                let body_opts = MessageBodyOpts {
                                    thread_name,
                                    pal,
                                    outgoing: true,
                                    max_text_width: content_width,
                                    preview,
                                    preview_page,
                                    preview_loading,
                                    preview_error,
                                    saved_path,
                                    time_note: time_note.as_ref(),
                                    photo_bleed,
                                    md,
                                };
                                let mut body_media = MessageBodyMedia {
                                    sticker_textures,
                                    loading_stickers,
                                    failed_stickers,
                                    emoji_textures,
                                    album,
                                };
                                card_action = render_message_body(
                                    ui,
                                    msg,
                                    &body_opts,
                                    &mut body_media,
                                    map_cache,
                                );
                            }
                            render_translation(ui, msg, pal);
                            if edge_reactions.is_none() {
                                reaction_action = render_reactions(ui, msg, pal, emoji_textures);
                            }
                            if time_note.as_ref().is_some_and(|n| !n.placed.get()) {
                                ui.add_space(if has_interactive_card { 8.0 } else { 3.5 });
                                if let Some(note) = &time_note {
                                    note.show(ui, TextRole::Label);
                                }
                            }
                            if crate::outgoing::can_retry(msg) {
                                if let Some(act) = render_unsent_actions(ui, pal) {
                                    reaction_action = Some(act);
                                }
                            }
                            if !vanished {
                                if let Some(badge) = vanish_badge_label(vanish_remain) {
                                    if show_timestamp && !has_sticker && !is_frameless_photo {
                                        ui.add_space(1.0);
                                    }
                                    ui.label(
                                        RichText::new(badge).role(TextRole::Caption).color(pal.text_muted).italics(),
                                    );
                                }
                            }
                            if edge_reactions.is_some() {
                                ui.add_space(EDGE_REACTION_CLEARANCE);
                            }
                        });
                    });
                if let Some(strip) = &edge_reactions {
                    let act = strip.show_on_edge(ui, fr.response.rect, msg, pal, emoji_textures);
                    reaction_action = act.or(reaction_action);
                }
                fr.response
                    .clone()
                    .named(&bubble_a11y_label(msg, is_group, thread_name, is_latest_outgoing));
                if crate::outgoing::is_unconfirmed(msg) {
                    return reaction_action.or(quote_action);
                }
                if check_bubble_double_click_reply(
                    ui,
                    fr.response.rect,
                    has_interactive_card,
                    vanished,
                ) {
                    return Some(BubbleAction::Reply);
                }
                let hover_action = if !vanished && album.len() < 2 {
                    render_hover_reaction_bar(
                        ui,
                        fr.response.rect,
                        msg,
                        idx,
                        true,
                        pal,
                        emoji_textures,
                    )
                } else {
                    None
                };
                reaction_action
                    .or(quote_action)
                    .or(card_action)
                    .or(hover_action)
                    // Album tiles open their own menus; a row-wide one would target photo 1.
                    .or_else(|| if album.len() >= 2 { None } else {
                        bubble_context_menu(
                            ui,
                            &fr.response,
                            msg,
                            (idx, "Bạn"),
                            pal,
                            emoji_textures,
                            pending_translate,
                        )
                    })
            });

            row_resp.inner
        });
        out_resp.inner
    } else {
        ui.horizontal_top(|ui| {
            let display_sender = if sender_is_name {
                &msg.sender
            } else {
                thread_name
            };
            let sender_accent = avatar_color_for(display_sender, false);

            // Sender Avatar (only on first message of a consecutive group)
            if !prev_same_sender {
                let (av_rect, _) = ui.allocate_exact_size(Vec2::new(30.0, 30.0), Sense::hover());
                paint_user_avatar(
                    ui.painter(),
                    (av_rect.center(), 15.0),
                    display_sender,
                    false,
                    sender_avatar,
                    sticker_textures,
                    loading_stickers,
                );
            } else {
                let _ = ui.allocate_exact_size(Vec2::new(30.0, 1.0), Sense::hover());
            }

            let fill = if has_sticker || is_frameless_photo {
                Color32::TRANSPARENT
            } else if call_card_opt.is_some() {
                pal.bg_elevated
            } else {
                pal.bubble_in_bg
            };
            let stroke = if has_sticker || is_frameless_photo {
                Stroke::NONE
            } else if is_anti_recalled_msg {
                Stroke::new(1.2_f32, pal.warning)
            } else if call_card_opt.is_some() {
                Stroke::new(1.0_f32, pal.border)
            } else if pal.bubble_in_border != pal.bubble_in_bg {
                Stroke::new(1.0_f32, pal.bubble_in_border)
            } else {
                Stroke::NONE
            };
            let rounding = bubble_cluster_rounding(false, prev_same_sender);

            ui.vertical(|ui| {
                ui.set_max_width(total_bubble_w);
                let mut card_action = None;
                let mut quote_action = None;
                let mut sender_action = None;
                let mut reaction_action = None;
                let fr = egui::Frame::new()
                    .fill(fill)
                    .stroke(stroke)
                    .corner_radius(rounding)
                    .shadow(if fill == Color32::TRANSPARENT {
                        egui::epaint::Shadow::NONE
                    } else {
                        pal.bubble_shadow(false)
                    })
                    .inner_margin(Margin::from(Vec2::new(h_margin, v_margin)))
                    .stroke_inside()
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = ui.ctx().global_style().spacing.item_spacing;
                        ui.set_min_width(content_width);
                        ui.set_max_width(content_width);
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            let body_gap = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, HEADER_GAP);
                            if show_group_sender {
                                let sender_resp = ui
                                    .add(
                                        egui::Label::new(
                                            RichText::new(truncate_chars(display_sender, 22))
                                                .color(sender_accent)
                                                .role(TextRole::Label)
                                                .strong(),
                                        )
                                        .selectable(false)
                                        .sense(Sense::click()),
                                    )
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .on_hover_text_named(format!("Xem thông tin {display_sender}"));
                                if sender_resp.clicked() {
                                    sender_action = Some(BubbleAction::OpenMentionProfile {
                                        name: display_sender.to_string(),
                                        uid: crate::chat::sidebar_sender_id(msg),
                                    });
                                }
                                if is_frameless_photo {
                                    ui.add_space(4.0);
                                }
                            }
                            quote_action = render_quote_block_with_media(
                                ui,
                                msg,
                                pal,
                                false,
                                content_width,
                                quoted_target,
                                (Some(sticker_textures), Some(loading_stickers), Some(failed_stickers)),
                            );
                            ui.spacing_mut().item_spacing.y = body_gap;
                            let time_note = (show_timestamp && !is_call_card && !has_sticker && !is_frameless_photo).then(|| {
                                let text = with_edited_mark(msg, msg.time.clone());
                                TimeNote::new(text, pal.bubble_in_meta, "")
                            });
                            if let Some(card) = &call_card_opt {
                                card_action = render_call_card_widget(ui, card, &msg.time, pal, content_width);
                            } else if !render_sticker_widget(
                                ui,
                                msg,
                                sticker_textures,
                                loading_stickers,
                                failed_stickers,
                            ) {
                                let body_opts = MessageBodyOpts {
                                    thread_name,
                                    pal,
                                    outgoing: false,
                                    max_text_width: content_width,
                                    preview,
                                    preview_page,
                                    preview_loading,
                                    preview_error,
                                    saved_path,
                                    time_note: time_note.as_ref(),
                                    photo_bleed,
                                    md,
                                };
                                let mut body_media = MessageBodyMedia {
                                    sticker_textures,
                                    loading_stickers,
                                    failed_stickers,
                                    emoji_textures,
                                    album,
                                };
                                card_action = render_message_body(
                                    ui,
                                    msg,
                                    &body_opts,
                                    &mut body_media,
                                    map_cache,
                                );
                            }
                            render_translation(ui, msg, pal);
                            if edge_reactions.is_none() {
                                reaction_action = render_reactions(ui, msg, pal, emoji_textures);
                            }
                            if let Some(note) = time_note.as_ref().filter(|n| !n.placed.get()) {
                                ui.add_space(if has_interactive_card { 8.0 } else { 3.5 });
                                note.show(ui, TextRole::Caption);
                            }
                            if !vanished {
                                if let Some(badge) = vanish_badge_label(vanish_remain) {
                                    if show_timestamp && !has_sticker && !is_frameless_photo {
                                        ui.add_space(1.0);
                                    }
                                    ui.label(
                                        RichText::new(badge).role(TextRole::Caption).color(pal.bubble_in_meta).italics(),
                                    );
                                }
                            }
                            if edge_reactions.is_some() {
                                ui.add_space(EDGE_REACTION_CLEARANCE);
                            }
                        });
                    });
                if let Some(strip) = &edge_reactions {
                    let act = strip.show_on_edge(ui, fr.response.rect, msg, pal, emoji_textures);
                    reaction_action = act.or(reaction_action);
                }
                fr.response
                    .clone()
                    .named(&bubble_a11y_label(msg, is_group, thread_name, is_latest_outgoing));
                if check_bubble_double_click_reply(
                    ui,
                    fr.response.rect,
                    has_interactive_card,
                    vanished,
                ) {
                    return Some(BubbleAction::Reply);
                }
                let hover_action = if !vanished && album.len() < 2 {
                    render_hover_reaction_bar(
                        ui,
                        fr.response.rect,
                        msg,
                        idx,
                        false,
                        pal,
                        emoji_textures,
                    )
                } else {
                    None
                };
                reaction_action
                    .or(quote_action)
                    .or(sender_action)
                    .or(card_action)
                    .or(hover_action)
                    // Album tiles open their own menus; a row-wide one would target photo 1.
                    .or_else(|| if album.len() >= 2 { None } else {
                        bubble_context_menu(
                            ui,
                            &fr.response,
                            msg,
                            (idx, display_sender),
                            pal,
                            emoji_textures,
                            pending_translate,
                        )
                    })
            })
            .inner
        })
        .inner
    }
}

#[derive(Clone, PartialEq)]
pub(super) enum BubbleAction {
    Reply,
    /// Send a failed message again.
    ResendUnsent,
    /// Drop a failed message from the conversation.
    DiscardUnsent,
    JumpToQuoted(String),
    Forward,
    /// Open the "who reacted" dialog for this message.
    ShowReactions,
    React(&'static str),
    TogglePin,
    ToggleStar,
    ScheduleReminder,
    AddToNote,
    /// Quote the message as a Zalo block at the end of the note open in the editor.
    QuoteToNote,
    CreateTask(crate::personal_tasks::TaskKind),
    /// Mở editor sửa tin (chỉ text của mình, trong 15 phút).
    EditMessage,
    /// Mở modal lịch sử các bản cũ của tin đã sửa.
    ShowEditHistory,
    /// WaveA1: nhắc về tin này (modal chọn giờ). Xử lý ở workspace.
    RemindMessage,
    /// Put the file on Google Drive now.
    UploadToDrive,
    /// The button of a file card's Drive line.
    DriveFile(super::drive_files::FileLineAction),
    /// Bring the file back from Drive to stay on this machine.
    FetchAndKeep,
    /// "Luôn giữ trên máy", or its end.
    KeepOnMachine(bool),
    DeleteForMe,
    /// Turn on multi-select with this message picked.
    StartMultiSelect,
    RecallForEveryone,
    CallAgain {
        is_video: bool,
    },
    OpenImagePopup {
        tex_key: String,
        full_url: String,
        title: String,
        sender: String,
        time: String,
    },
    OpenMapPopup {
        lat: f64,
        lon: f64,
        title: Option<String>,
        address: Option<String>,
        sender: String,
        time: String,
    },
    OpenVideoPlayer {
        url: String,
        title: String,
        sender: String,
        time: String,
        thumb_key: Option<String>,
    },
    DownloadFile {
        url: String,
        file_name: String,
    },
    /// Open a document that is on Google Drive in its own program.
    OpenStoredFile {
        url: String,
        file_name: String,
        msg_id: String,
    },
    /// Ask where to save the file, download it there, then show it in the file manager.
    SaveFileAs {
        url: String,
        file_name: String,
    },
    /// Put the picture on the OS clipboard.
    CopyImage {
        url: String,
        fallback_url: Option<String>,
    },
    /// Show the saved copy of an attachment in the file manager (download it first if needed).
    RevealFile {
        url: String,
        file_name: String,
        /// Photos and videos are saved through `SaveMedia`, other files through `SaveFileAs`.
        is_media: bool,
    },
    /// Save a photo or video into the OS user's Downloads folder.
    SaveMedia {
        url: String,
        file_name: String,
    },
    PrintImage {
        url: String,
        fallback_url: Option<String>,
        title: String,
    },
    RetryMediaFetch {
        key: String,
        url: String,
    },
    /// `uid` is known for a sender's name; a tag in the text only has its name.
    OpenMentionProfile {
        name: String,
        uid: Option<String>,
    },
    /// An action picked on one photo of an album row; `idx` is that photo's message index.
    AlbumMember {
        idx: usize,
        action: Box<BubbleAction>,
    },
    /// Tải + trích text xem trước tài liệu trong app (chỉ khi bấm, không tự fetch).
    FetchDocPreview {
        url: String,
        file_name: String,
        msg_id: String,
    },
    /// Mở popup xem đầy đủ text đã trích (session-only).
    OpenDocViewer {
        msg_id: String,
        file_name: String,
    },
    PlayVoice {
        url: String,
        file_name: String,
        msg_id: String,
    },
    Translate,
    TranslateFrom(&'static str),
}

/// Borderless context-menu row: icon column + label, rounded hover fill only.
fn menu_item(ui: &mut egui::Ui, icon: &str, label: &str, text_color: Color32) -> egui::Response {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
    if ui.is_rect_visible(rect) {
        if resp.hovered() {
            ui.painter().rect_filled(
                rect,
                CornerRadius::same(6),
                ui.visuals().widgets.hovered.weak_bg_fill,
            );
        }
        menu_item_paint(ui, rect, icon, label, text_color);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn menu_item_paint(ui: &egui::Ui, rect: Rect, icon: &str, label: &str, text_color: Color32) {
    let painter = ui.painter();
    let font = role_font(TextRole::Body);
    painter.text(
        Pos2::new(rect.left() + 18.0, rect.center().y),
        egui::Align2::CENTER_CENTER,
        icon,
        font.clone(),
        text_color,
    );
    painter.text(
        Pos2::new(rect.left() + 36.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        font,
        text_color,
    );
}

/// Text-only flyout row (no icon column).
fn menu_text_item(ui: &mut egui::Ui, label: &str, text_color: Color32) -> egui::Response {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
    if ui.is_rect_visible(rect) {
        if resp.hovered() {
            ui.painter().rect_filled(
                rect,
                CornerRadius::same(6),
                ui.visuals().widgets.hovered.weak_bg_fill,
            );
        }
        ui.painter().text(
            Pos2::new(rect.left() + 10.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            role_font(TextRole::Body),
            text_color,
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

const BUBBLE_CTX_MENU_KEY: &str = "active_bubble_context_menu";
/// Temp flag set while multi-select mode is on; bubbles then open no context menu.
pub(super) const MULTI_SELECT_ACTIVE_KEY: &str = "chat_multi_select_active";
const BUBBLE_CTX_OPEN_TIME_KEY: &str = "bubble_context_menu_open_time";
const BUBBLE_TRANSLATE_SUB_KEY: &str = "bubble_translate_submenu";
const BUBBLE_FLYOUT_RECT_KEY: &str = "bubble_translate_flyout_rect";

#[derive(Debug, Clone, Copy, PartialEq)]
struct ContextMenuMetrics {
    inner_w: f32,
    outer_w: f32,
    outer_h: f32,
    rows: MenuRows,
}

/// Compute context menu dimensions from rendered rows alone so hover flyouts never shift size.
fn compute_context_menu_metrics(
    msg: &ChatMessage,
    now_ms: i64,
    note_open: bool,
) -> ContextMenuMetrics {
    let has_reactions = !msg.reaction_summaries.is_empty() || !msg.reactions.is_empty();
    let inner_w = if has_reactions { 220.0_f32 } else { 196.0_f32 };
    let rows = context_menu_rows(msg, now_ms, note_open);
    ContextMenuMetrics {
        inner_w,
        outer_w: inner_w + 22.0,
        outer_h: rows.outer_height(),
        rows,
    }
}

/// Count the rows `bubble_context_menu` draws in each group; keep both in step.
fn context_menu_rows(msg: &ChatMessage, now_ms: i64, note_open: bool) -> MenuRows {
    let vanished = msg.text.trim() == crate::chat::VANISH_EXPIRED_TEXT;
    let has_reactions = !msg.reaction_summaries.is_empty() || !msg.reactions.is_empty();
    // Pin and save; multi-select and delete.
    let mut rows = MenuRows { keep: 2, manage: 2, ..MenuRows::default() };
    if crate::chat::can_edit_message(msg, now_ms) && crate::outgoing::can_edit(msg) {
        rows.quick += 1;
    }
    if msg.is_outgoing && msg.edited {
        rows.manage += 1;
    }
    if vanished {
        return rows;
    }
    rows.quick += 3 + usize::from(has_reactions) + usize::from(!msg.text.trim().is_empty());
    if msg.resolved_location().is_some() {
        rows.content += 3;
    }
    if is_zalo_photo_message(msg) && photo_primary_url(msg).is_some() {
        rows.content += 3;
    }
    if is_zalo_file_or_video_message(msg) && attachment_download_target(msg).is_some() {
        let kind = classify_attachment(msg);
        if msg.link_url.as_deref().is_some_and(|url| !url.is_empty())
            && matches!(kind, Some(AttachmentKind::Voice | AttachmentKind::Audio))
        {
            rows.content += 1;
        }
        if matches!(kind, Some(AttachmentKind::Image)) {
            rows.content += 1;
        }
        rows.content += 2;
    }
    rows.keep += 1;
    rows.create += 1;
    if !crate::note_message::unavailable(msg) {
        rows.create += 3 + usize::from(note_open);
    }
    if msg.is_outgoing
        && msg.text.trim() != "[Tin nhắn đã thu hồi]"
        && !msg.text.starts_with("[Đã thu hồi]")
    {
        rows.manage += 1;
    }
    rows
}

/// Clamp the context menu position within `screen` using its full outer width and height.
fn clamp_context_menu_pos(menu_pos: Pos2, screen: Rect, outer_w: f32, outer_h: f32) -> Pos2 {
    let min_x = screen.left() + 8.0;
    let max_x = (screen.right() - outer_w - 8.0).max(min_x);
    let min_y = screen.top() + 8.0;
    let max_y = (screen.bottom() - outer_h - 8.0).max(min_y);
    Pos2::new(menu_pos.x.clamp(min_x, max_x), menu_pos.y.clamp(min_y, max_y))
}

/// Compute screen-clamped position for the translate language flyout beside `outer_menu_rect`.
fn translate_flyout_pos(
    outer_menu_rect: Rect,
    row: Rect,
    screen: Rect,
    fly_w: f32,
    fly_h: f32,
) -> Pos2 {
    let fly_outer_w = fly_w + 14.0;
    let right_x = outer_menu_rect.right() + 4.0;
    let x = if right_x + fly_outer_w + 8.0 <= screen.right() {
        right_x
    } else {
        (outer_menu_rect.left() - 4.0 - fly_outer_w).max(screen.left() + 8.0)
    };
    let min_y = screen.top() + 8.0;
    let max_y = (screen.bottom() - fly_h - 8.0).max(min_y);
    let y = (row.top() - 6.0).clamp(min_y, max_y);
    Pos2::new(x, y)
}

/// True while `pos` travels horizontally or diagonally across the margin and gap toward `flyout`.
fn translate_corridor_contains(
    outer_menu_rect: Rect,
    row: Rect,
    flyout: Rect,
    pos: Pos2,
) -> bool {
    let full_y_min = row.top().min(flyout.top()) - 4.0;
    let full_y_max = row.bottom().max(flyout.bottom()) + 4.0;
    let pad_y_max = (row.bottom() + 20.0).min(full_y_max);
    if flyout.center().x >= outer_menu_rect.center().x {
        let in_gap = pos.x >= outer_menu_rect.right() - 1.0
            && pos.x <= flyout.left() + 1.0
            && pos.y >= full_y_min
            && pos.y <= full_y_max;
        let in_pad = pos.x >= row.right() - 1.0
            && pos.x <= outer_menu_rect.right()
            && pos.y >= full_y_min
            && pos.y <= pad_y_max;
        in_gap || in_pad
    } else {
        let in_gap = pos.x >= flyout.right() - 1.0
            && pos.x <= outer_menu_rect.left() + 1.0
            && pos.y >= full_y_min
            && pos.y <= full_y_max;
        let in_pad = pos.x >= outer_menu_rect.left()
            && pos.x <= row.left() + 1.0
            && pos.y >= full_y_min
            && pos.y <= pad_y_max;
        in_gap || in_pad
    }
}

/// Decide whether the translate submenu stays open across row hover, corridor travel, and flyout hover.
fn should_keep_translate_flyout_open(
    sub_open: bool,
    translate_hovered: bool,
    pointer_pos: Option<Pos2>,
    outer_menu_rect: Rect,
    translate_row: Option<Rect>,
    flyout_rect: Option<Rect>,
) -> bool {
    let Some(row) = translate_row else {
        return false;
    };
    if translate_hovered {
        return true;
    }
    if !sub_open {
        return false;
    }
    let Some(pos) = pointer_pos else {
        return true;
    };
    let in_row_band = pos.y >= row.top()
        && pos.y <= row.bottom()
        && pos.x >= outer_menu_rect.left()
        && pos.x <= outer_menu_rect.right();
    if in_row_band {
        return true;
    }
    if let Some(fr) = flyout_rect {
        if fr.expand(4.0).contains(pos) || translate_corridor_contains(outer_menu_rect, row, fr, pos)
        {
            return true;
        }
    }
    false
}

/// Dismiss the context menu when a pointer press/click lands outside both menu frame and open flyout.
fn should_dismiss_context_menu_on_pointer(
    now_time: f64,
    open_time: f64,
    pointer_pressed_or_clicked: bool,
    pointer_pos: Option<Pos2>,
    outer_menu_rect: Rect,
    flyout_rect: Option<Rect>,
    sub_open: bool,
) -> bool {
    if !pointer_pressed_or_clicked || now_time <= open_time + 0.05 {
        return false;
    }
    let Some(pos) = pointer_pos else {
        return false;
    };
    let in_main = outer_menu_rect.expand(2.0).contains(pos);
    let in_flyout = sub_open && flyout_rect.is_some_and(|r| r.expand(2.0).contains(pos));
    !in_main && !in_flyout
}

/// Open the bubble context menu from either right-click or the hover bar `...` button with synced keys.
fn open_bubble_context_menu(
    ctx: &egui::Context,
    msg_key: String,
    anchor_pos: Pos2,
    idx: usize,
    open_time: f64,
) {
    let hover_id = Id::unique("active_hover_reaction_bubble");
    ctx.data_mut(|d| {
        d.insert_temp(Id::unique(BUBBLE_CTX_MENU_KEY), (msg_key, anchor_pos, idx));
        d.insert_temp(Id::unique(BUBBLE_CTX_OPEN_TIME_KEY), open_time);
        d.remove::<String>(hover_id);
        d.remove::<(String, Rect, u64)>(hover_id.with("state"));
        d.remove::<bool>(Id::unique(BUBBLE_TRANSLATE_SUB_KEY));
        d.remove::<Rect>(Id::unique(BUBBLE_FLYOUT_RECT_KEY));
    });
    ctx.request_repaint();
}

pub(super) fn bubble_context_menu(
    ui: &mut egui::Ui,
    bubble: &egui::Response,
    msg: &ChatMessage,
    (idx, _display_sender): (usize, &str),
    pal: &ThemePalette,
    emoji_textures: &HashMap<String, TextureHandle>,
    pending_translate: bool,
) -> Option<BubbleAction> {
    let ctx_menu_key = Id::unique(BUBBLE_CTX_MENU_KEY);
    let open_time_key = Id::unique(BUBBLE_CTX_OPEN_TIME_KEY);
    let translate_sub_key = Id::unique(BUBBLE_TRANSLATE_SUB_KEY);
    let flyout_rect_key = Id::unique(BUBBLE_FLYOUT_RECT_KEY);
    let this_key = format!("{}_{}", msg.id, msg.ts);

    let (pointer_pos, secondary_clicked, current_time) = ui.ctx().input(|i| {
        (
            i.pointer.hover_pos().or(i.pointer.interact_pos()),
            i.pointer.button_clicked(egui::PointerButton::Secondary)
                || (i.pointer.button_clicked(egui::PointerButton::Primary)
                    && (i.modifiers.ctrl || i.modifiers.command)),
            i.time,
        )
    });
    let in_bubble = pointer_pos.is_some_and(|p| bubble.rect.contains(p));

    let selecting = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(Id::unique(MULTI_SELECT_ACTIVE_KEY)))
        .unwrap_or(false);
    if in_bubble && secondary_clicked && !selecting {
        let click_pos = pointer_pos.unwrap_or(bubble.rect.left_top());
        open_bubble_context_menu(ui.ctx(), this_key.clone(), click_pos, idx, current_time);
    }

    let active_menu: Option<(String, Pos2, usize)> = ui.ctx().data(|d| d.get_temp(ctx_menu_key));
    let (_, menu_pos, _) = active_menu.filter(|(k, _, _)| k == &this_key)?;
    let mut action = None;
    let mut close_menu = false;

    let has_reactions = !msg.reaction_summaries.is_empty() || !msg.reactions.is_empty();
    let now_ms = crate::login::unix_now() * 1000;
    let note_open = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(Id::unique(super::personal_notes::NOTE_OPEN_FLAG)))
        .unwrap_or(false);
    let can_upload = msg.text.trim() != crate::chat::VANISH_EXPIRED_TEXT
        && crate::gui::drive_files::is_uploadable(ui.ctx(), &msg.id);
    let mut metrics = compute_context_menu_metrics(msg, now_ms, note_open);
    let kept = crate::gui::drive_files::kept_here(ui.ctx(), &msg.id);
    let fetch_and_keep = kept.is_none() && crate::gui::drive_files::is_on_drive(ui.ctx(), &msg.id);
    metrics.rows.content += usize::from(can_upload) + usize::from(kept.is_some() || fetch_and_keep);
    metrics.outer_h = metrics.rows.outer_height();
    let rows = metrics.rows;
    let screen = ui.ctx().content_rect();
    let menu_w = metrics.inner_w;
    let pos = clamp_context_menu_pos(menu_pos, screen, metrics.outer_w, metrics.outer_h);
    let open_time: f64 = ui.ctx().data(|d| d.get_temp(open_time_key)).unwrap_or(0.0);
    let (age, scale) = (current_time - open_time, super::theme::animation_scale(ui));
    if crate::chat_motion::menu_moving(REACTION_LIST.len(), age, scale) {
        ui.ctx().request_repaint();
    }

    let mut translate_row: Option<Rect> = None;
    let mut translate_hovered = false;
    let area_resp = egui::Area::new(Id::unique(("active_ctx_menu_area", idx, msg.ts, &msg.id)))
        .order(egui::Order::Foreground)
        .fixed_pos(pos + Vec2::new(0.0, crate::chat_motion::menu_slide(age, scale)))
        .show(ui.ctx(), |ui| {
            let frame_resp = egui::Frame::new()
                .fill(pal.bg_popover)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .corner_radius(CornerRadius::same(8))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 4],
                    blur: 16,
                    spread: 0,
                    color: Color32::from_black_alpha(if pal.is_dark { 130 } else { 45 }),
                })
                .inner_margin(Margin::symmetric(10, 10))
                .stroke_inside()
                .show(ui, |ui| {
                    ui.set_width(menu_w);
                    ui.spacing_mut().item_spacing = Vec2::new(0.0, 1.0);
                    // No outlines on anything inside the menu; hover shows a soft fill.
                    {
                        let w = &mut ui.visuals_mut().widgets;
                        w.inactive.bg_stroke = Stroke::NONE;
                        w.inactive.weak_bg_fill = Color32::TRANSPARENT;
                        w.hovered.bg_stroke = Stroke::NONE;
                        w.active.bg_stroke = Stroke::NONE;
                    }

                    // Tin đã biến mất: vô hiệu mọi thao tác media/link (chỉ cho xoá).
                    let vanished =
                        msg.text.trim() == crate::chat::VANISH_EXPIRED_TEXT;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 0.0);
                        for (i, &(code, key, tooltip)) in REACTION_LIST.iter().enumerate() {
                            let entering = crate::chat_motion::reaction_motion(i, age, scale);
                            let (full_opacity, first_shape) = (ui.opacity(), super::chat_culling::next_shape(ui));
                            ui.multiply_opacity(entering.opacity);
                            let btn_resp = if let Some(tex) = emoji_textures.get(key) {
                                let img =
                                    egui::Image::new(tex).fit_to_exact_size(Vec2::splat(18.0));
                                ui.add(egui::Button::image(img).corner_radius(CornerRadius::same(4)))
                            } else {
                                ui.add(
                                    egui::Button::new(RichText::new(code).role(TextRole::Title))
                                        .fill(Color32::TRANSPARENT)
                                        .corner_radius(CornerRadius::same(4)),
                                )
                            };
                            ui.set_opacity(full_opacity);
                            super::chat_culling::shift_shapes(ui, first_shape, entering.rise, ui.clip_rect());
                            let clicked = btn_resp.clicked();
                            btn_resp.on_hover_text_named(tooltip);
                            if clicked {
                                action = Some(BubbleAction::React(code));
                                close_menu = true;
                            }
                        }
                        if has_reactions {
                            let clear_resp = ui.add(
                                egui::Button::new(
                                    RichText::new(lucide::X).icon_size(13.0).color(pal.text_muted),
                                )
                                .fill(Color32::TRANSPARENT)
                                .min_size(Vec2::splat(20.0))
                                .corner_radius(CornerRadius::same(4)),
                            )
                            .widen_hit(ui);
                            let clear_clicked = clear_resp.clicked();
                            clear_resp.on_hover_text_named("Bỏ thả cảm xúc");
                            if clear_clicked {
                                action = Some(BubbleAction::React(
                                    crate::chat::CLEAR_REACTION_CODE,
                                ));
                                close_menu = true;
                            }
                        }
                    });
                    if rows.divider_before(MenuGroup::Quick) {
                        ui.separator();
                    }
                    if has_reactions
                        && !vanished
                        && menu_item(ui, lucide::X, "Bỏ thả cảm xúc", pal.danger_text).clicked()
                    {
                        action = Some(BubbleAction::React(crate::chat::CLEAR_REACTION_CODE));
                        close_menu = true;
                    }
                    if !vanished
                        && menu_item(ui, lucide::QUOTE, "Trả lời", pal.text_primary).clicked()
                    {
                        action = Some(BubbleAction::Reply);
                        close_menu = true;
                    }

                    if !vanished
                        && menu_item(ui, lucide::FORWARD, "Chia sẻ", pal.text_primary).clicked()
                    {
                        action = Some(BubbleAction::Forward);
                        close_menu = true;
                    }

                    // Photos copy the image itself, so the label says so.
                    let copy_label = if message_copy_image_target(msg).is_some() {
                        "Sao chép ảnh"
                    } else {
                        "Sao chép tin nhắn"
                    };
                    if !vanished
                        && menu_item(ui, lucide::COPY, copy_label, pal.text_primary)
                            .clicked()
                    {
                        if let Some((url, fallback_url)) = message_copy_image_target(msg) {
                            action = Some(BubbleAction::CopyImage { url, fallback_url });
                        } else {
                            ui.ctx().copy_text(msg.text.clone());
                        }
                        close_menu = true;
                    }
                    // Editing is recall plus resend: the other side sees a recall and a new message.
                    if crate::chat::can_edit_message(msg, now_ms)
                        && crate::outgoing::can_edit(msg)
                        && menu_item(ui, lucide::SLIDERS, "Sửa", pal.text_primary).clicked()
                    {
                        action = Some(BubbleAction::EditMessage);
                        close_menu = true;
                    }
                    // Click translates with auto-detect; hover picks the source language.
                    if !vanished && !msg.text.trim().is_empty() {
                        if msg.translation.is_some() {
                            if menu_item(ui, lucide::GLOBE, "Ẩn bản dịch", pal.text_primary)
                                .clicked()
                            {
                                action = Some(BubbleAction::Translate);
                                close_menu = true;
                            }
                        } else if pending_translate {
                            ui.add_enabled_ui(false, |ui| {
                                menu_item(ui, lucide::GLOBE, "Đang dịch…", pal.text_muted);
                            });
                        } else {
                            let sub_open: bool = ui
                                .ctx()
                                .data(|d| d.get_temp(translate_sub_key).unwrap_or(false));
                            let resp = menu_item(ui, lucide::GLOBE, "Dịch tin nhắn", pal.text_primary);
                            if sub_open && !resp.hovered() {
                                // Keep the row highlighted while its flyout is open.
                                ui.painter().rect_filled(
                                    resp.rect,
                                    CornerRadius::same(6),
                                    ui.visuals().widgets.hovered.weak_bg_fill,
                                );
                                menu_item_paint(ui, resp.rect, lucide::GLOBE, "Dịch tin nhắn", pal.text_primary);
                            }
                            ui.painter().text(
                                Pos2::new(resp.rect.right() - 12.0, resp.rect.center().y),
                                egui::Align2::CENTER_CENTER,
                                lucide::CHEVRON_RIGHT,
                                icon_font(12.0),
                                pal.text_muted,
                            );
                            if resp.clicked() {
                                action = Some(BubbleAction::TranslateFrom("auto"));
                                close_menu = true;
                            }
                            // Hover opens the source-language flyout beside the menu.
                            if resp.hovered() {
                                translate_hovered = true;
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(translate_sub_key, true);
                                });
                            }
                            translate_row = Some(resp.rect);
                        }
                    }

                    if rows.divider_before(MenuGroup::Content) {
                        ui.separator();
                    }
                    if !vanished {
                        if let Some(loc) = msg.resolved_location() {
                            if menu_item(ui, lucide::GLOBE, "Xem bản đồ phóng to", pal.text_primary)
                                .clicked()
                            {
                                action = Some(BubbleAction::OpenMapPopup {
                                    lat: loc.lat,
                                    lon: loc.lon,
                                    title: loc.label.clone(),
                                    address: loc.address.clone(),
                                    sender: if msg.is_outgoing {
                                        "Tôi".to_string()
                                    } else {
                                        _display_sender.to_string()
                                    },
                                    time: msg.time.clone(),
                                });
                                close_menu = true;
                            }
                            if menu_item(
                                ui,
                                lucide::EXTERNAL_LINK,
                                "Mở trên Google Maps",
                                pal.text_primary,
                            )
                            .clicked()
                            {
                                let _ = open_external_url(&crate::location::google_maps_url(
                                    loc.lat, loc.lon,
                                ));
                                close_menu = true;
                            }
                            if menu_item(ui, lucide::COPY, "Sao chép tọa độ", pal.text_primary)
                                .clicked()
                            {
                                ui.ctx()
                                    .copy_text(crate::location::format_coords(loc.lat, loc.lon));
                                close_menu = true;
                            }
                        }
                    }
                    if !vanished && is_zalo_photo_message(msg) {
                        if let Some(thumb_url) = photo_primary_url(msg) {
                            let photo_title = msg
                                .link_title
                                .clone()
                                .filter(|t| {
                                    !t.is_empty()
                                        && !t.starts_with("http://")
                                        && !t.starts_with("https://")
                                })
                                .unwrap_or_else(|| "Hình ảnh".to_string());
                            if menu_item(ui, lucide::EYE, "Xem ảnh phóng to", pal.text_primary)
                                .clicked()
                            {
                                action = Some(BubbleAction::OpenImagePopup {
                                    tex_key: crate::gui::thumb_cache_key(thumb_url),
                                    full_url: photo_open_target(msg, thumb_url),
                                    title: photo_title.clone(),
                                    sender: if msg.is_outgoing {
                                        "Bạn".to_string()
                                    } else {
                                        msg.sender.clone()
                                    },
                                    time: msg.time.clone(),
                                });
                                close_menu = true;
                            }
                            if menu_item(ui, lucide::DOWNLOAD, "Tải ảnh về máy", pal.text_primary)
                                .clicked()
                            {
                                action = Some(BubbleAction::SaveMedia {
                                    url: photo_open_target(msg, thumb_url),
                                    file_name: msg.link_title.clone().unwrap_or_default(),
                                });
                                close_menu = true;
                            }
                            if menu_item(ui, lucide::PRINTER, "In ảnh…", pal.text_primary)
                                .clicked()
                            {
                                action = Some(BubbleAction::PrintImage {
                                    url: photo_open_target(msg, thumb_url),
                                    fallback_url: Some(thumb_url.to_string()),
                                    title: photo_title,
                                });
                                close_menu = true;
                            }
                        }
                    }

                    // File, video and voice actions.
                    if !vanished && is_zalo_file_or_video_message(msg) {
                        if let Some(url) = attachment_download_target(msg) {
                            let resolved_name = crate::chat::resolve_attachment_file_name(
                                msg.link_title.as_deref(),
                                msg.text.trim(),
                                msg.link_url.as_deref().unwrap_or_default(),
                            );
                            let label = if resolved_name.chars().count() > 18 {
                                format!("Lưu \"{}…\"", truncate_chars(&resolved_name, 16))
                            } else {
                                format!("Lưu \"{resolved_name}\"")
                            };
                            if let Some(remote_url) = msg.link_url.as_deref().filter(|u| !u.is_empty()) {
                                if matches!(
                                    classify_attachment(msg),
                                    Some(AttachmentKind::Voice | AttachmentKind::Audio)
                                ) && menu_item(ui, lucide::MIC, "Nghe tin nhắn thoại", pal.text_primary)
                                    .clicked()
                                {
                                    action = Some(BubbleAction::PlayVoice {
                                        url: msg
                                            .voice_playback_url()
                                            .unwrap_or_else(|| remote_url.to_string()),
                                        file_name: resolved_name.clone(),
                                        msg_id: msg.id.clone(),
                                    });
                                    close_menu = true;
                                }
                            }
                            // Photos and videos go to the OS Downloads folder; other files keep
                            // the configurable per-account download folder.
                            let att_kind = classify_attachment(msg);
                            let is_media = matches!(
                                att_kind,
                                Some(AttachmentKind::Image | AttachmentKind::Video)
                            );
                            if matches!(att_kind, Some(AttachmentKind::Image))
                                && menu_item(ui, lucide::PRINTER, "In ảnh…", pal.text_primary)
                                    .clicked()
                            {
                                action = Some(BubbleAction::PrintImage {
                                    url: url.to_string(),
                                    fallback_url: msg.link_thumb.clone(),
                                    title: resolved_name.clone(),
                                });
                                close_menu = true;
                            }
                            if menu_item(ui, lucide::FOLDER_OPEN, "Mở thư mục", pal.text_primary)
                                .clicked()
                            {
                                action = Some(BubbleAction::RevealFile {
                                    url: url.to_string(),
                                    file_name: resolved_name.clone(),
                                    is_media,
                                });
                                close_menu = true;
                            }
                            if is_media {
                                if menu_item(ui, lucide::DOWNLOAD, "Tải về máy", pal.text_primary)
                                    .clicked()
                                {
                                    action = Some(BubbleAction::SaveMedia {
                                        url: url.to_string(),
                                        file_name: resolved_name,
                                    });
                                    close_menu = true;
                                }
                            } else if menu_item(ui, lucide::PAPERCLIP, &label, pal.text_primary)
                                .clicked()
                            {
                                action = Some(BubbleAction::SaveFileAs {
                                    url: url.to_string(),
                                    file_name: resolved_name,
                                });
                                close_menu = true;
                            }
                        }
                    }

                    if can_upload
                        && menu_item(ui, lucide::CLOUD, "Tải lên Drive ngay", pal.text_primary).clicked()
                    {
                        action = Some(BubbleAction::UploadToDrive);
                        close_menu = true;
                    }
                    if fetch_and_keep
                        && menu_item(ui, lucide::HARD_DRIVE, "Tải về và luôn giữ trên máy", pal.text_primary).clicked()
                    {
                        action = Some(BubbleAction::FetchAndKeep);
                        close_menu = true;
                    }
                    if let Some(kept) = kept {
                        let label = if kept { "Bỏ luôn giữ trên máy" } else { "Luôn giữ trên máy" };
                        if menu_item(ui, lucide::HARD_DRIVE, label, pal.text_primary).clicked() {
                            action = Some(BubbleAction::KeepOnMachine(!kept));
                            close_menu = true;
                        }
                    }

                    if rows.divider_before(MenuGroup::Keep) {
                        ui.separator();
                    }
                    let pin_label = if msg.is_pinned {
                        "Bỏ ghim tin nhắn"
                    } else {
                        "Ghim tin nhắn"
                    };
                    if menu_item(ui, lucide::PIN, pin_label, pal.text_primary).clicked() {
                        action = Some(BubbleAction::TogglePin);
                        close_menu = true;
                    }

                    let star_label = if msg.is_starred {
                        "Bỏ lưu tin nhắn"
                    } else {
                        "Lưu tin nhắn"
                    };
                    if menu_item(ui, lucide::STAR, star_label, pal.text_primary).clicked() {
                        action = Some(BubbleAction::ToggleStar);
                        close_menu = true;
                    }

                    if !vanished
                        && menu_item(ui, lucide::BELL, "Nhắc tôi về tin này", pal.text_primary)
                            .clicked()
                    {
                        action = Some(BubbleAction::RemindMessage);
                        close_menu = true;
                    }

                    if rows.divider_before(MenuGroup::Create) {
                        ui.separator();
                    }
                    if !vanished && !crate::note_message::unavailable(msg)
                        && menu_item(ui, lucide::FILE_TEXT, "Thêm vào ghi chú", pal.text_primary).clicked()
                    {
                        action = Some(BubbleAction::AddToNote);
                        close_menu = true;
                    }

                    if note_open && !vanished && !crate::note_message::unavailable(msg)
                        && menu_item(ui, lucide::MESSAGE_SQUARE, "Trích vào ghi chú đang mở", pal.text_primary).clicked()
                    {
                        action = Some(BubbleAction::QuoteToNote);
                        close_menu = true;
                    }

                    if !vanished && !crate::note_message::unavailable(msg) {
                        for (kind, icon, label) in [
                            (crate::personal_tasks::TaskKind::Work, lucide::SQUARE_CHECK, "Tạo công việc"),
                            (crate::personal_tasks::TaskKind::Appointment, lucide::CALENDAR, "Tạo lịch hẹn"),
                        ] {
                            if menu_item(ui, icon, label, pal.text_primary).clicked() {
                                action = Some(BubbleAction::CreateTask(kind));
                                close_menu = true;
                            }
                        }
                    }

                    // Sends a message to this chat later, unlike the private reminder above.
                    if !vanished
                        && menu_item(ui, lucide::CLOCK, "Hẹn giờ gửi tin nhắc…", pal.text_primary)
                            .clicked()
                    {
                        action = Some(BubbleAction::ScheduleReminder);
                        close_menu = true;
                    }

                    if rows.divider_before(MenuGroup::Manage) {
                        ui.separator();
                    }
                    if menu_item(ui, lucide::LIST_CHECKS, "Chọn nhiều tin nhắn", pal.text_primary)
                        .clicked()
                    {
                        action = Some(BubbleAction::StartMultiSelect);
                        close_menu = true;
                    }
                    if msg.is_outgoing
                        && msg.edited
                        && menu_item(
                            ui,
                            lucide::HISTORY,
                            "Xem lịch sử sửa",
                            pal.text_primary,
                        )
                        .clicked()
                    {
                        action = Some(BubbleAction::ShowEditHistory);
                        close_menu = true;
                    }
                    if !vanished
                        && msg.is_outgoing
                        && msg.text.trim() != "[Tin nhắn đã thu hồi]"
                        && !msg.text.starts_with("[Đã thu hồi]")
                        && menu_item(ui, lucide::BAN, "Thu hồi", pal.warning)
                            .clicked()
                        {
                            action = Some(BubbleAction::RecallForEveryone);
                            close_menu = true;
                        }

                    if menu_item(
                        ui,
                        lucide::TRASH_2,
                        "Xóa chỉ ở phía tôi",
                        pal.danger_text,
                    )
                    .clicked()
                    {
                        action = Some(BubbleAction::DeleteForMe);
                        close_menu = true;
                    }
                });
            frame_resp.response.rect
        });
    let outer_menu_rect = area_resp.inner;

    let (hover_pos, interact_pos, pointer_pressed_or_clicked, esc_pressed, now_time) =
        ui.ctx().input(|i| {
            (
                i.pointer.hover_pos(),
                i.pointer.interact_pos(),
                i.pointer.any_pressed() || i.pointer.any_click(),
                i.key_pressed(egui::Key::Escape),
                i.time,
            )
        });
    let (prev_sub_open, prev_flyout_rect): (bool, Option<Rect>) = ui.ctx().data(|d| {
        (
            d.get_temp(translate_sub_key).unwrap_or(false),
            d.get_temp(flyout_rect_key),
        )
    });

    let next_sub_open = if close_menu {
        false
    } else {
        should_keep_translate_flyout_open(
            prev_sub_open,
            translate_hovered,
            hover_pos,
            outer_menu_rect,
            translate_row,
            prev_flyout_rect,
        )
    };
    if next_sub_open != prev_sub_open {
        ui.ctx().data_mut(|d| {
            if next_sub_open {
                d.insert_temp(translate_sub_key, true);
            } else {
                d.remove::<bool>(translate_sub_key);
            }
        });
        ui.ctx().request_repaint();
    }

    let mut current_flyout_rect: Option<Rect> = None;
    match (next_sub_open && !close_menu, translate_row) {
        (true, Some(row)) => {
            const FLY_W: f32 = 150.0;
            const FLY_H: f32 = 314.0;
            let fly_pos = translate_flyout_pos(outer_menu_rect, row, screen, FLY_W, FLY_H);
            let shown = egui::Area::new(Id::unique(("bubble_translate_flyout", idx, msg.ts, &msg.id)))
                .order(egui::Order::Foreground)
                .fixed_pos(fly_pos)
                .show(ui.ctx(), |ui| {
                    egui::Frame::new()
                        .fill(pal.bg_popover)
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .corner_radius(CornerRadius::same(8))
                        .shadow(egui::epaint::Shadow {
                            offset: [0, 4],
                            blur: 16,
                            spread: 0,
                            color: Color32::from_black_alpha(if pal.is_dark { 130 } else { 45 }),
                        })
                        .inner_margin(Margin::same(6))
                        .stroke_inside()
                        .show(ui, |ui| {
                            ui.set_width(FLY_W);
                            ui.spacing_mut().item_spacing = Vec2::new(0.0, 1.0);
                            ui.label(
                                RichText::new("Dịch từ ngôn ngữ")
                                    .role(TextRole::Caption)
                                    .color(pal.text_muted),
                            );
                            for (code, label) in [
                                ("auto", "Tự động nhận diện"),
                                ("en", "Tiếng Anh"),
                                ("zh", "Tiếng Trung"),
                                ("ja", "Tiếng Nhật"),
                                ("ko", "Tiếng Hàn"),
                                ("fr", "Tiếng Pháp"),
                                ("es", "Tây Ban Nha"),
                                ("de", "Tiếng Đức"),
                                ("ru", "Tiếng Nga"),
                            ] {
                                if menu_text_item(ui, label, pal.text_primary).clicked() {
                                    action = Some(BubbleAction::TranslateFrom(code));
                                    close_menu = true;
                                }
                            }
                        });
                });
            let r = shown.response.rect;
            current_flyout_rect = Some(r);
            ui.ctx().data_mut(|d| d.insert_temp(flyout_rect_key, r));
        }
        _ => {
            ui.ctx().data_mut(|d| d.remove::<Rect>(flyout_rect_key));
        }
    }

    if !close_menu {
        let dismiss_pos = interact_pos.or(hover_pos);
        if esc_pressed
            || should_dismiss_context_menu_on_pointer(
                now_time,
                open_time,
                pointer_pressed_or_clicked,
                dismiss_pos,
                outer_menu_rect,
                current_flyout_rect,
                next_sub_open,
            )
        {
            close_menu = true;
        }
    }

    if close_menu {
        ui.ctx().data_mut(|d| {
            d.remove::<Rect>(flyout_rect_key);
            d.remove::<(String, Pos2, usize)>(ctx_menu_key);
            d.remove::<bool>(translate_sub_key);
            d.remove::<f64>(open_time_key);
        });
        ui.ctx().request_repaint();
    }

    action
}

pub(super) struct ResolvedQuoteView {
    pub(super) text: String,
    pub(super) thumb_url: Option<String>,
    pub(super) thumb_fallback_url: Option<String>,
    pub(super) sticker_key_url: Option<(String, String)>,
    pub(super) is_video: bool,
    pub(super) is_media_quote: bool,
}

fn quote_active_thumb_key(
    qv: &ResolvedQuoteView,
    failed_stickers: &HashMap<String, (u8, std::time::Instant)>,
) -> Option<(String, String)> {
    if let Some(ref primary) = qv.thumb_url {
        let pkey = crate::gui::thumb_cache_key(primary);
        if crate::gui::is_sticker_fetch_exhausted(failed_stickers, &pkey) {
            if let Some(ref fallback) = qv.thumb_fallback_url {
                return Some((
                    crate::gui::thumb_cache_key(fallback),
                    fallback.clone(),
                ));
            }
        }
        return Some((pkey, primary.clone()));
    }
    qv.sticker_key_url.clone()
}

/// Resolve display text and optional thumbnail URL for a quoted message block.
pub(super) fn resolve_quote_view(
    msg: &ChatMessage,
    quoted_target: Option<&ChatMessage>,
) -> Option<ResolvedQuoteView> {
    let wire_q = msg
        .wire_ref
        .fields
        .get("quote")
        .or_else(|| msg.history_source.as_ref().and_then(|v| v.pointer("/meta/quote")));
    let wire_parsed = wire_q.map(crate::chat::extract_quote_reply_fields);
    let wire_thumb = wire_q.and_then(crate::chat::extract_quote_thumb_url);

    let mut text = msg
        .reply_to_text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|t| {
            if !crate::chat::is_missing_or_raw_quote_text(Some(t)) {
                Some(t.to_string())
            } else if let Some((_, _, Some(wt))) = &wire_parsed {
                Some(wt.clone())
            } else {
                crate::chat::normalize_quote_raw_msg(t)
            }
        });

    if text.is_none() {
        text = wire_parsed.and_then(|(_, _, wt)| wt);
    }
    if text.is_none() {
        if let Some(target) = quoted_target {
            let preview = crate::chat::quote_preview_text(target);
            if !preview.trim().is_empty() {
                text = Some(preview);
            }
        }
    }

    // The quote strip is a single-line preview, so line breaks collapse to spaces here.
    let final_text = sanitize_message_markers(text.as_deref()?)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let is_recalled_quote = matches!(
        final_text.trim(),
        "[Tin nhắn đã thu hồi]" | "[Tin nhắn đã bị xóa]" | "[Tin nhắn đã tự xóa]"
    );
    let is_video = !is_recalled_quote
        && (wire_thumb.as_ref().is_some_and(|(_, v)| *v)
            || quoted_target.is_some_and(|t| {
                classify_attachment(t) == Some(AttachmentKind::Video)
                    || t.kind == crate::message_model::MessageKind::Video
            }));
    let image_target = quoted_target.filter(|target| {
        target.backup_media_ref.is_none()
            || matches!(
                classify_attachment(target),
                None | Some(AttachmentKind::Image | AttachmentKind::Video)
            )
    });
    let thumb_url = if is_recalled_quote {
        None
    } else {
        wire_thumb
            .map(|(u, _)| u)
            .or_else(|| {
                msg.reply_to_thumb
                    .as_deref()
                    .filter(|u| !u.is_empty())
                    .map(str::to_string)
            })
            .or_else(|| {
                image_target.and_then(|target| {
                    photo_primary_url(target)
                        .map(str::to_string)
                        .or_else(|| target.link_thumb.clone().filter(|u| !u.is_empty()))
                })
            })
    };
    let thumb_fallback_url = if is_recalled_quote {
        None
    } else {
        image_target
            .and_then(|t| t.link_url.as_deref())
            .filter(|u| {
                !u.is_empty()
                    && Some(*u) != thumb_url.as_deref()
                    && (crate::chat::is_zalo_photo_cdn_url(u)
                        || crate::chat::is_safe_external_image_url(u))
            })
            .map(str::to_string)
    };
    let sticker_key_url = if !is_recalled_quote && thumb_url.is_none() {
        quoted_target.and_then(|t| {
            let (sid, cid) = is_sticker_message(t)?;
            let url = t.sticker_image_url()?;
            Some((format!("stk_{cid}_{sid}"), url))
        })
    } else {
        None
    };
    let is_media_quote = !is_recalled_quote
        && (thumb_url.is_some()
            || sticker_key_url.is_some()
            || is_video
            || final_text.starts_with("[Hình ảnh]")
            || final_text.starts_with("[Ảnh]")
            || final_text.starts_with("[Video]")
            || final_text.starts_with("[Nhãn dán]"));

    Some(ResolvedQuoteView {
        text: final_text,
        thumb_url,
        thumb_fallback_url,
        sticker_key_url,
        is_video,
        is_media_quote,
    })
}

type QuoteMedia<'a> = (Option<&'a HashMap<String, TextureHandle>>, Option<&'a mut HashSet<String>>, Option<&'a HashMap<String, (u8, std::time::Instant)>>);

/// Quoted-message block with optional thumbnail fetching and `ResourceLru` protection.
pub(super) fn render_quote_block_with_media(
    ui: &mut egui::Ui,
    msg: &ChatMessage,
    pal: &ThemePalette,
    outgoing: bool,
    max_w: f32,
    quoted_target: Option<&ChatMessage>,
    (sticker_textures, loading_stickers, failed_stickers): QuoteMedia<'_>,
) -> Option<BubbleAction> {
    let qv = resolve_quote_view(msg, quoted_target)?;
    let (_text_col, meta_col) = if outgoing {
        (pal.bubble_out_text, pal.bubble_out_meta)
    } else {
        (pal.bubble_in_text, pal.bubble_in_meta)
    };
    let bar_col = pal.primary_hover;
    let bg_col = if outgoing && pal.is_dark {
        Color32::from_black_alpha(42)
    } else if outgoing {
        Color32::from_white_alpha(150)
    } else if pal.is_dark {
        Color32::from_black_alpha(42)
    } else {
        pal.bg_selected
    };

    let empty_failed = HashMap::new();
    let failed_ref = failed_stickers.unwrap_or(&empty_failed);
    let mut thumb_tex: Option<TextureHandle> = None;
    if let (Some((tkey, url)), Some(textures)) = (quote_active_thumb_key(&qv, failed_ref), sticker_textures) {
        if let Some(loading) = loading_stickers {
            crate::gui::queue_sticker_fetch(
                textures,
                loading,
                failed_ref,
                tkey.clone(),
                url,
            );
        }
        if let Some(tex) = textures.get(&tkey) {
            crate::gui::mark_texture_used(&tkey);
            let [tw, th] = tex.resolution();
            if tw > 2 && th > 2 {
                thumb_tex = Some(tex.clone());
            }
        }
    }

    let thumb_reserved = if thumb_tex.is_some() || qv.is_media_quote {
        42.0_f32
    } else {
        0.0_f32
    };
    let inner_col_w = (max_w - 28.0 - thumb_reserved).max(60.0);
    let frame = egui::Frame::new()
        .fill(bg_col)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(3.0, 28.0), Sense::hover());
                ui.painter()
                    .rect_filled(bar_rect, CornerRadius::same(2), bar_col);
                if let Some(ref tex) = thumb_tex {
                    let thumb_img = egui::Image::new(tex)
                        .fit_to_exact_size(Vec2::splat(36.0))
                        .maintain_aspect_ratio(false)
                        .corner_radius(CornerRadius::same(5))
                        .sense(Sense::hover());
                    let img_resp = ui.add(thumb_img);
                    if qv.is_video {
                        ui.painter().circle_filled(
                            img_resp.rect.center(),
                            8.0,
                            Color32::from_black_alpha(145),
                        );
                        let c = img_resp.rect.center();
                        ui.painter().add(egui::Shape::convex_polygon(
                            vec![
                                Pos2::new(c.x - 2.5, c.y - 4.0),
                                Pos2::new(c.x - 2.5, c.y + 4.0),
                                Pos2::new(c.x + 4.0, c.y),
                            ],
                            Color32::WHITE,
                            Stroke::NONE,
                        ));
                    }
                } else if qv.is_media_quote {
                    let (box_r, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                    ui.painter().rect_filled(box_r, CornerRadius::same(5), pal.bg_hover);
                    ui.painter().rect_stroke(
                        box_r,
                        CornerRadius::same(5),
                        Stroke::new(1.0_f32, pal.border),
                        egui::StrokeKind::Inside,
                    );
                    let ic = if qv.is_video {
                        lucide::FILM
                    } else if qv.sticker_key_url.is_some() || qv.text.starts_with("[Nhãn dán]") {
                        lucide::SMILE
                    } else {
                        lucide::IMAGE
                    };
                    draw_lucide_icon(
                        ui.painter(),
                        box_r.center(),
                        ic,
                        16.0,
                        pal.text_secondary,
                    );
                }
                ui.vertical(|ui| {
                    ui.set_width(inner_col_w);
                    let who = msg
                        .reply_to_sender
                        .as_deref()
                        .filter(|sn| !sn.is_empty() && !sn.chars().all(|c| c.is_ascii_digit()))
                        .unwrap_or("Tin nhắn trích dẫn");
                    ui.label(RichText::new(who).color(bar_col).role(TextRole::Label).strong());
                    ui.add(
                        egui::Label::new(
                            RichText::new(truncate_chars(&qv.text, 84))
                                .color(meta_col)
                                .role(TextRole::Label),
                        )
                        .wrap(),
                    );
                });
            });
        });
    let reference = crate::message_navigation::message_reply_reference(msg);
    let response = ui.interact(
        frame.response.rect,
        frame.response.id.with("quote_jump"),
        Sense::click(),
    );
    let clicked = response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text_named("Đi tới tin nhắn gốc đã tải")
        .clicked();
    ui.add_space(2.0);
    clicked.then(|| BubbleAction::JumpToQuoted(reference.unwrap_or_default()))
}

pub(super) fn render_hover_reaction_bar(
    ui: &mut egui::Ui,
    bubble_rect: Rect,
    msg: &ChatMessage,
    idx: usize,
    outgoing: bool,
    pal: &ThemePalette,
    emoji_textures: &HashMap<String, TextureHandle>,
) -> Option<BubbleAction> {
    let hover_id = Id::unique("active_hover_reaction_bubble");
    let hover_state_id = hover_id.with("state");
    let picker_id = hover_id.with("picker");
    let modal_open = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(Id::unique("chat_overlay_modal_open")))
        .unwrap_or(false);
    // Suppress hover bar if any context menu is open
    let ctx_menu_open: bool = ui.ctx().data(|d| {
        d.get_temp::<(String, Pos2, usize)>(Id::unique("active_bubble_context_menu"))
            .is_some()
    });
    if ctx_menu_open || modal_open || egui::Popup::is_any_open(ui.ctx()) {
        ui.ctx().data_mut(|d| {
            d.remove::<String>(hover_id);
            d.remove::<(String, Rect, u64)>(hover_state_id);
            d.remove::<(String, bool)>(picker_id);
        });
        return None;
    }

    let bar_w = 119.0_f32;
    let bar_h = 28.0_f32;

    let bounds = ui.clip_rect().intersect(ui.ctx().content_rect());
    let clip_right = bounds.right();
    let clip_left = bounds.left();
    let lo = clip_left + 8.0;
    let hi = (clip_right - bar_w - 8.0).max(lo);
    let side_gap = 6.0_f32;
    let fits_left = outgoing && bubble_rect.left() - side_gap - bar_w >= lo;
    let fits_right = !outgoing && bubble_rect.right() + side_gap + bar_w <= clip_right - 8.0;

    let (x, y) = if fits_left {
        (
            bubble_rect.left() - side_gap - bar_w,
            (bubble_rect.center().y - bar_h * 0.5).clamp(
                bounds.top() + 4.0,
                (bounds.bottom() - bar_h - 4.0).max(bounds.top() + 4.0),
            ),
        )
    } else if fits_right {
        (
            bubble_rect.right() + side_gap,
            (bubble_rect.center().y - bar_h * 0.5).clamp(
                bounds.top() + 4.0,
                (bounds.bottom() - bar_h - 4.0).max(bounds.top() + 4.0),
            ),
        )
    } else {
        let fx = (bubble_rect.right() - bar_w).clamp(lo, hi);
        let top = bounds.top() + 4.0;
        let bottom = (bounds.bottom() - bar_h - 4.0).max(top);
        let fy = if bubble_rect.top() >= bar_h + 6.0 {
            (bubble_rect.top() - bar_h - 4.0).clamp(top, bottom)
        } else {
            (bubble_rect.top() + 6.0).clamp(top, bottom)
        };
        (fx, fy)
    };

    let bar_rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(bar_w, bar_h));
    // The unified hover zone covers both the message bubble and the floating bar + 10px buffer
    let hover_zone = bubble_rect.union(bar_rect).expand2(Vec2::new(10.0, 10.0));

    let msg_key = format!("{}_{}", msg.id, msg.ts);
    let picker_open: Option<bool> = ui
        .ctx()
        .data(|d| d.get_temp::<(String, bool)>(picker_id))
        .and_then(|(key, expanded)| (key == msg_key).then_some(expanded));
    let picker = picker_open.map(|expanded| ReactionPicker::place(bar_rect, bounds, expanded));
    let picker_layer_id = egui::LayerId::new(egui::Order::Foreground, Id::unique(REACTION_PICKER_AREA));
    let bar_area_id = Id::unique(("hover_reaction_bar", idx, msg.ts, &msg.id));
    let bar_layer_id = egui::LayerId::new(egui::Order::Foreground, bar_area_id);

    let pointer_pos = ui
        .ctx()
        .input(|i| i.pointer.hover_pos().or(i.pointer.interact_pos()));
    let top_layer = pointer_pos.and_then(|p| ui.ctx().layer_id_at(p));
    let pointer_hits_chat = top_layer.is_none_or(|l| l == ui.layer_id());
    let pointer_hits_chat_or_bar =
        top_layer.is_none_or(|l| l == ui.layer_id() || l == bar_layer_id);
    let in_picker = picker.as_ref().is_some_and(|picker| {
        pointer_pos.is_some_and(|p| picker.rect.expand(REACTION_PICKER_SLACK).contains(p))
            && (pointer_hits_chat_or_bar || top_layer == Some(picker_layer_id))
    });
    let in_hover_zone = in_picker
        || (pointer_hits_chat_or_bar && pointer_pos.is_some_and(|p| hover_zone.contains(p)));
    let in_bubble = pointer_hits_chat
        && pointer_pos.is_some_and(|p| bubble_rect.expand2(Vec2::new(4.0, 4.0)).contains(p));

    // Active hover state: (message key, bar rect, frame it was last shown). The bar floats over the
    // previous message, so without the rect a neighbour's bubble under the bar stole the hover and
    // the bar vanished as soon as the pointer reached it.
    let frame_now = ui.ctx().cumulative_pass_nr();
    let active_state: Option<(String, Rect, u64)> = ui.ctx().data(|d| d.get_temp(hover_state_id));
    let active_key: Option<String> = ui.ctx().data(|d| d.get_temp(hover_id));

    let pointer_on_other_bar = match (&active_state, pointer_pos) {
        (Some((key, rect, seen)), Some(p)) => {
            key != &msg_key
                && frame_now.saturating_sub(*seen) <= 2
                && rect.expand2(Vec2::new(10.0, 10.0)).contains(p)
        }
        _ => false,
    };

    let should_show = if active_key.as_deref() == Some(&msg_key) {
        if in_hover_zone {
            true
        } else {
            ui.ctx().data_mut(|d| {
                d.remove::<String>(hover_id);
                d.remove::<(String, Rect, u64)>(hover_state_id);
                d.remove::<(String, bool)>(picker_id);
            });
            false
        }
    } else if in_bubble && !pointer_on_other_bar {
        ui.ctx()
            .data_mut(|d| d.insert_temp(hover_id, msg_key.clone()));
        true
    } else {
        false
    };

    if !should_show {
        return None;
    }
    let active_rect = picker.as_ref().map_or(bar_rect, |picker| bar_rect.union(picker.rect));
    ui.ctx()
        .data_mut(|d| d.insert_temp(hover_state_id, (msg_key.clone(), active_rect, frame_now)));

    let mut action = None;
    let mut on_heart = false;

    egui::Area::new(bar_area_id)
        .order(egui::Order::Foreground)
        .movable(false)
        .default_pos(Pos2::new(x, y))
        .default_size(Vec2::new(bar_w, bar_h))
        .fixed_pos(Pos2::new(x, y))
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(pal.bg_popover)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .corner_radius(CornerRadius::same(8))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 2],
                    blur: 8,
                    spread: 0,
                    color: Color32::from_black_alpha(if pal.is_dark { 100 } else { 28 }),
                })
                .inner_margin(Margin::symmetric(5, 2))
                .stroke_inside()
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(3.0, 0.0);

                        let (h_rect, h_resp) =
                            ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                        on_heart = h_resp.hovered();
                        if on_heart || picker_open.is_some() {
                            ui.painter().rect_filled(h_rect, CornerRadius::same(6), pal.bg_hover);
                        }
                        if let Some(tex) = emoji_textures.get("heart") {
                            let icon = Rect::from_center_size(
                                h_rect.center(),
                                Vec2::splat(if h_resp.hovered() { 16.0 } else { 14.0 }),
                            );
                            ui.painter().image(
                                tex.id(),
                                icon,
                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        } else {
                            ui.painter().text(
                                h_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "❤",
                                icon_font(13.0),
                                pal.danger,
                            );
                        }
                        if h_resp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .named("Thả tim")
                            .clicked()
                        {
                            action = Some(BubbleAction::React("❤️"));
                        }

                        let (r_rect, r_resp) =
                            ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                        if r_resp.hovered() {
                            ui.painter().rect_filled(r_rect, CornerRadius::same(6), pal.bg_hover);
                        }
                        ui.painter().text(
                            r_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            lucide::QUOTE,
                            icon_font(13.5),
                            if r_resp.hovered() { pal.text_primary } else { pal.text_secondary },
                        );
                        if r_resp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text_named("Trả lời")
                            .clicked()
                        {
                            action = Some(BubbleAction::Reply);
                        }

                        let (f_rect, f_resp) =
                            ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                        if f_resp.hovered() {
                            ui.painter().rect_filled(f_rect, CornerRadius::same(6), pal.bg_hover);
                        }
                        ui.painter().text(
                            f_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            lucide::FORWARD,
                            icon_font(13.5),
                            if f_resp.hovered() { pal.text_primary } else { pal.text_secondary },
                        );
                        if f_resp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text_named("Chia sẻ")
                            .clicked()
                        {
                            action = Some(BubbleAction::Forward);
                        }

                        // 3. More Options (`...` -> crisp vector dots, opens full message menu)
                        let (m_rect, m_resp) =
                            ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                        if m_resp.hovered() {
                            ui.painter().rect_filled(m_rect, CornerRadius::same(6), pal.bg_hover);
                        }
                        let dot_col = if m_resp.hovered() {
                            pal.text_primary
                        } else {
                            pal.text_secondary
                        };
                        let mc = m_rect.center();
                        for dx in [-4.2_f32, 0.0, 4.2] {
                            ui.painter()
                                .circle_filled(Pos2::new(mc.x + dx, mc.y), 1.4, dot_col);
                        }
                        let menu_anchor = m_rect.left_bottom();
                        if m_resp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text_named("Thêm tùy chọn")
                            .clicked()
                        {
                            let current_time = ui.ctx().input(|i| i.time);
                            open_bubble_context_menu(
                                ui.ctx(),
                                msg_key.clone(),
                                menu_anchor,
                                idx,
                                current_time,
                            );
                        }
                    });
                });
        });

    let mut next_picker = (on_heart || in_picker).then(|| picker_open.unwrap_or(false));
    if let Some(picker) = &picker {
        match picker.show(ui.ctx(), pal, emoji_textures) {
            Some(PickerClick::React(emoji)) => action = Some(BubbleAction::React(emoji)),
            Some(PickerClick::ToggleMore) => next_picker = picker_open.map(|expanded| !expanded),
            None => {}
        }
    }
    if action.is_some() {
        next_picker = None;
        ui.ctx().data_mut(|d| d.remove::<String>(hover_id));
        ui.ctx().request_repaint();
    }
    if next_picker != picker_open {
        ui.ctx().data_mut(|d| match next_picker {
            Some(expanded) => {
                d.insert_temp(picker_id, (msg_key, expanded));
            }
            None => {
                d.remove::<(String, bool)>(picker_id);
            }
        });
        ui.ctx().request_repaint();
    }

    action
}

const REACTION_PICKER_AREA: &str = "hover_reaction_picker";
/// The pointer may stray this far outside the picker before it closes.
const REACTION_PICKER_SLACK: f32 = 8.0;
const PICKER_CELL: f32 = 36.0;
const PICKER_CELL_GAP: f32 = 2.0;
const PICKER_PAD: Vec2 = Vec2::new(6.0, 4.0);
const PICKER_MORE_COLUMNS: usize = 9;
const PICKER_MORE_CELL_H: f32 = 30.0;
/// Space with the divider between the quick row and the further reactions.
const PICKER_DIVIDER: f32 = 9.0;

enum PickerClick {
    React(&'static str),
    ToggleMore,
}

/// Reactions offered while the pointer rests on the heart: the quick row, plus more after "+".
struct ReactionPicker {
    rect: Rect,
    quick_top: f32,
    more_top: f32,
    expanded: bool,
}

impl ReactionPicker {
    /// The quick row always touches the bar and the rest opens away from it, so "+" stays under
    /// the pointer. The side is picked for the expanded height so it never flips.
    fn place(bar: Rect, bounds: Rect, expanded: bool) -> Self {
        let columns = REACTION_LIST.len() as f32 + 1.0;
        let width = columns * PICKER_CELL + (columns - 1.0) * PICKER_CELL_GAP + PICKER_PAD.x * 2.0;
        let quick_h = PICKER_CELL + PICKER_PAD.y * 2.0;
        let rows = MORE_REACTIONS.len().div_ceil(PICKER_MORE_COLUMNS) as f32;
        let more_h = PICKER_DIVIDER + rows * PICKER_MORE_CELL_H;
        let height = quick_h + if expanded { more_h } else { 0.0 };
        let gap = 4.0;
        let room_above = bar.top() - bounds.top();
        let room_below = bounds.bottom() - bar.bottom();
        let above = room_above >= quick_h + more_h + gap || room_above >= room_below;
        let left = (bar.left() - 8.0).min(bounds.right() - 8.0 - width).max(bounds.left() + 8.0);
        let top = if above { bar.top() - gap - height } else { bar.bottom() + gap };
        let rect = Rect::from_min_size(Pos2::new(left, top), Vec2::new(width, height));
        let (quick_top, more_top) = if above {
            (rect.bottom() - PICKER_PAD.y - PICKER_CELL, rect.top() + PICKER_PAD.y)
        } else {
            let quick = rect.top() + PICKER_PAD.y;
            (quick, quick + PICKER_CELL + PICKER_DIVIDER)
        };
        Self { rect, quick_top, more_top, expanded }
    }

    fn quick_cell(&self, column: usize) -> Rect {
        let x = self.rect.left() + PICKER_PAD.x + column as f32 * (PICKER_CELL + PICKER_CELL_GAP);
        Rect::from_min_size(Pos2::new(x, self.quick_top), Vec2::splat(PICKER_CELL))
    }

    fn more_cell(&self, i: usize) -> Rect {
        let size = Vec2::new(
            (self.rect.width() - PICKER_PAD.x * 2.0) / PICKER_MORE_COLUMNS as f32,
            PICKER_MORE_CELL_H,
        );
        let (row, column) = (i / PICKER_MORE_COLUMNS, i % PICKER_MORE_COLUMNS);
        let min = Pos2::new(self.rect.left() + PICKER_PAD.x, self.more_top)
            + Vec2::new(column as f32 * size.x, row as f32 * size.y);
        Rect::from_min_size(min, size)
    }

    fn show(
        &self,
        ctx: &egui::Context,
        pal: &ThemePalette,
        emoji_textures: &HashMap<String, TextureHandle>,
    ) -> Option<PickerClick> {
        let mut click = None;
        egui::Area::new(Id::unique(REACTION_PICKER_AREA))
            .order(egui::Order::Foreground)
            .movable(false)
            .constrain(false)
            .fixed_pos(self.rect.min)
            .default_size(self.rect.size())
            .show(ctx, |ui| {
                ui.allocate_rect(self.rect, Sense::click());
                let round = CornerRadius::from(if self.expanded { 16.0 } else { 22.0 });
                let shadow = egui::epaint::Shadow {
                    offset: [0, 3],
                    blur: 12,
                    spread: 0,
                    color: Color32::from_black_alpha(if pal.is_dark { 110 } else { 36 }),
                };
                ui.painter().add(shadow.as_shape(self.rect, round));
                ui.painter().rect(self.rect, round, pal.bg_popover, Stroke::new(1.0_f32, pal.border), egui::StrokeKind::Inside);

                let cell = |ui: &mut egui::Ui, rect: Rect, name: &str| {
                    let resp = ui
                        .interact(rect, ui.scope_id().with(name), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text_named(name);
                    if resp.hovered() {
                        let round = CornerRadius::from(rect.height() * 0.5);
                        ui.painter().rect_filled(rect, round, pal.bg_hover);
                    }
                    resp
                };
                for (i, (emoji, key, name)) in REACTION_LIST.into_iter().enumerate() {
                    let rect = self.quick_cell(i);
                    let resp = cell(ui, rect, name);
                    let side = if resp.hovered() { 31.0 } else { 26.0 };
                    if let Some(tex) = emoji_textures.get(key) {
                        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                        let icon = Rect::from_center_size(rect.center(), Vec2::splat(side));
                        ui.painter().image(tex.id(), icon, uv, Color32::WHITE);
                    } else {
                        paint_picker_emoji(ui, rect, emoji, pal);
                    }
                    if resp.clicked() {
                        click = Some(PickerClick::React(emoji));
                    }
                }
                let plus = self.quick_cell(REACTION_LIST.len());
                let more_name = if self.expanded { "Thu gọn" } else { "Thêm cảm xúc" };
                let resp = cell(ui, plus, more_name);
                ui.painter().circle_filled(plus.center(), 12.0, pal.bg_hover);
                let icon = if self.expanded { lucide::MINUS } else { lucide::PLUS };
                draw_lucide_icon(ui.painter(), plus.center(), icon, 14.0, pal.text_secondary);
                if resp.clicked() {
                    click = Some(PickerClick::ToggleMore);
                }
                if !self.expanded {
                    return;
                }
                let line_y = self.quick_top.max(self.more_top) - PICKER_DIVIDER * 0.5;
                let line_x = self.rect.shrink(PICKER_PAD.x).x_range();
                ui.painter().hline(line_x, line_y, Stroke::new(1.0_f32, pal.border));
                for (i, (emoji, name)) in MORE_REACTIONS.into_iter().enumerate() {
                    let rect = self.more_cell(i);
                    let resp = cell(ui, rect, name);
                    paint_picker_emoji(ui, rect, emoji, pal);
                    if resp.clicked() {
                        click = Some(PickerClick::React(emoji));
                    }
                }
            });
        click
    }
}

fn paint_picker_emoji(ui: &egui::Ui, rect: Rect, emoji: &str, pal: &ThemePalette) {
    let font = role_font(TextRole::Heading);
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, emoji, font, pal.text_primary);
}

/// Vẽ bản dịch dưới tin gốc: đường kẻ + text nghiêng màu muted.
pub(super) fn render_translation(ui: &mut egui::Ui, msg: &ChatMessage, pal: &ThemePalette) {
    let Some(tr) = msg.translation.as_deref().filter(|t| !t.trim().is_empty()) else {
        return;
    };
    ui.add_space(4.0);
    ui.separator();
    ui.label(
        RichText::new(format!("{} {tr}", lucide::GLOBE))
            .role(TextRole::Label)
            .color(pal.text_muted)
            .italics(),
    );
}

pub(super) fn render_reactions(
    ui: &mut egui::Ui,
    msg: &ChatMessage,
    pal: &ThemePalette,
    emoji_textures: &HashMap<String, TextureHandle>,
) -> Option<BubbleAction> {
    let strip = ReactionStrip::measure(ui, msg, emoji_textures)?;
    ui.add_space(3.0);
    let (rect, _) = ui.allocate_exact_size(strip.size, Sense::hover());
    strip.paint(ui, rect.min, msg, pal, emoji_textures)
}

/// Gap between the sender name, the quote and the message body.
const HEADER_GAP: f32 = 2.0;
/// How far a reaction strip hangs below its bubble.
const EDGE_REACTION_OVERHANG: f32 = 11.0;
/// Extra bottom room inside the bubble so the strip never covers the time.
const EDGE_REACTION_CLEARANCE: f32 = 4.0;
const REACTION_PILL_H: f32 = 20.0;
const REACTION_ICON: f32 = 15.0;
const REACTION_PAD_X: f32 = 7.0;
const REACTION_GAP: f32 = 2.0;
const STAR_PILL_W: f32 = 22.0;

/// The star badge and one pill with up to 3 icons and the total, measured before drawing.
struct ReactionStrip {
    /// Most used first.
    items: Vec<(String, u64)>,
    total: u64,
    icon_widths: Vec<f32>,
    size: Vec2,
}

impl ReactionStrip {
    fn measure(
        ui: &egui::Ui,
        msg: &ChatMessage,
        emoji_textures: &HashMap<String, TextureHandle>,
    ) -> Option<Self> {
        let mut items: Vec<(String, u64)> = Vec::new();
        let mut add = |emoji: &str, count: u64| match items.iter_mut().find(|(e, _)| e == emoji) {
            Some((_, n)) => *n = n.saturating_add(count),
            None if count > 0 => items.push((emoji.to_string(), count)),
            None => {}
        };
        if msg.reaction_summaries.is_empty() {
            msg.reactions.iter().for_each(|r| add(r, 1));
        } else {
            msg.reaction_summaries.iter().for_each(|s| add(s.display_emoji(), s.count));
        }
        items.sort_by_key(|a| std::cmp::Reverse(a.1));
        let total: u64 = items.iter().map(|(_, c)| *c).sum();
        if total == 0 && !msg.is_starred {
            return None;
        }
        let text_w = |text: &str| {
            let font = role_font(TextRole::Label);
            ui.fonts_mut(|f| f.layout_no_wrap(text.to_string(), font, Color32::WHITE)).size().x.ceil()
        };
        let icon_widths: Vec<f32> = items
            .iter()
            .take(3)
            .map(|(emoji, _)| {
                if emoji_textures.contains_key(emoji_to_tex_key(emoji)) {
                    REACTION_ICON
                } else {
                    text_w(emoji)
                }
            })
            .collect();
        let mut width = 0.0;
        if msg.is_starred {
            width += STAR_PILL_W;
        }
        if total > 0 {
            if msg.is_starred {
                width += REACTION_GAP * 2.0;
            }
            width += REACTION_PAD_X * 2.0
                + icon_widths.iter().map(|w| w + REACTION_GAP).sum::<f32>()
                + REACTION_GAP
                + text_w(&total.to_string());
        }
        Some(Self { items, total, icon_widths, size: Vec2::new(width, REACTION_PILL_H) })
    }

    /// Draw the strip across the bubble's bottom edge, near its right corner, and grow the row
    /// so the next message stays clear of it.
    fn show_on_edge(
        &self,
        ui: &mut egui::Ui,
        bubble: Rect,
        msg: &ChatMessage,
        pal: &ThemePalette,
        emoji_textures: &HashMap<String, TextureHandle>,
    ) -> Option<BubbleAction> {
        let min = Pos2::new(
            (bubble.right() - 10.0 - self.size.x).max(bubble.left()),
            bubble.bottom() + EDGE_REACTION_OVERHANG - self.size.y,
        );
        ui.expand_to_include_rect(Rect::from_min_size(min, self.size));
        self.paint(ui, min, msg, pal, emoji_textures)
    }

    fn paint(
        &self,
        ui: &mut egui::Ui,
        min: Pos2,
        msg: &ChatMessage,
        pal: &ThemePalette,
        emoji_textures: &HashMap<String, TextureHandle>,
    ) -> Option<BubbleAction> {
        let round = CornerRadius::from(REACTION_PILL_H * 0.5);
        let mut x = min.x;
        if msg.is_starred {
            let rect = Rect::from_min_size(min, Vec2::new(STAR_PILL_W, REACTION_PILL_H));
            ui.painter().rect(rect, round, pal.bg_elevated, Stroke::new(1.0_f32, pal.reaction_star), egui::StrokeKind::Inside);
            draw_lucide_icon(ui.painter(), rect.center(), lucide::STAR, 11.0, pal.reaction_star);
            ui.interact(rect, Id::unique(("react_star", &msg.id, msg.ts)), Sense::hover())
                .on_hover_text_named("Tin nhắn đã đánh dấu");
            x = rect.right() + REACTION_GAP * 2.0;
        }
        if self.total == 0 {
            return None;
        }
        let pill = Rect::from_min_max(Pos2::new(x, min.y), min + self.size);
        ui.painter().rect(pill, round, pal.bg_elevated, Stroke::new(1.0_f32, pal.border), egui::StrokeKind::Inside);
        let mid = pill.center().y;
        let mut x = pill.left() + REACTION_PAD_X;
        for ((emoji, _), width) in self.items.iter().zip(&self.icon_widths) {
            if let Some(tex) = emoji_textures.get(emoji_to_tex_key(emoji)) {
                let icon = Rect::from_center_size(
                    Pos2::new(x + width * 0.5, mid),
                    Vec2::splat(REACTION_ICON),
                );
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                ui.painter().image(tex.id(), icon, uv, Color32::WHITE);
            } else {
                ui.painter().text(
                    Pos2::new(x, mid),
                    egui::Align2::LEFT_CENTER,
                    emoji,
                    role_font(TextRole::Label),
                    pal.text_primary,
                );
            }
            x += width + REACTION_GAP;
        }
        ui.painter().text(
            Pos2::new(x + REACTION_GAP, mid),
            egui::Align2::LEFT_CENTER,
            self.total.to_string(),
            role_font(TextRole::Label),
            pal.text_primary,
        );
        let resp = ui
            .interact(pill, Id::unique(("react_pill", &msg.id, msg.ts)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .named(&format!("{} lượt thả cảm xúc", self.total));
        let action = if resp.clicked() {
            Some(BubbleAction::ShowReactions)
        } else if resp.secondary_clicked() {
            Some(BubbleAction::React(crate::chat::CLEAR_REACTION_CODE))
        } else {
            None
        };
        resp.on_hover_ui(|ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(3.0, 0.0);
                for (i, (emoji, count)) in self.items.iter().enumerate() {
                    if i > 0 {
                        ui.add_space(7.0);
                    }
                    match emoji_textures.get(emoji_to_tex_key(emoji)) {
                        Some(tex) => {
                            ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::splat(18.0)));
                        }
                        None => {
                            ui.label(RichText::new(emoji).role(TextRole::Body));
                        }
                    }
                    ui.label(RichText::new(count.to_string()).role(TextRole::Label).strong());
                }
            });
        });
        action
    }
}

#[cfg(test)]
mod sanitize_marker_tests {
    use super::sanitize_message_markers;

    #[test]
    fn keeps_line_breaks_and_blank_lines() {
        let pasted = "Dòng 1\nDòng 2\n\nĐoạn mới\r\n  thụt lề";
        assert_eq!(sanitize_message_markers(pasted), "Dòng 1\nDòng 2\n\nĐoạn mới\r\n  thụt lề");
    }

    #[test]
    fn rewrites_markers_without_touching_separators() {
        let raw = "  [Hình ảnh]\nxem #ami_01ab nhé\n[^12^]\t[Tập tin]  ";
        assert_eq!(
            sanitize_message_markers(raw),
            "Hình ảnh\nxem Nhãn dán nhé\nNhãn dán\tTập tin"
        );
    }
}

#[cfg(test)]
mod preview_tests {
    use super::*;

    #[test]
    fn doc_preview_card_shows_limit_error_and_opens_next_document() {
        let ctx = egui::Context::default();
        let palette = ThemePalette::dark();
        let msg = ChatMessage {
            id: "preview-message".to_string(),
            ..Default::default()
        };

        let render = |events, preview, error| {
            let mut action = None;
            let mut output = ctx.run_pass(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    ctx.root_ui(|root| egui::CentralPanel::default().show(root, |ui| {
                        action = render_doc_card(
                            ui,
                            &msg,
                            AttachmentKind::Word,
                            "example.docx",
                            Color32::WHITE,
                            &palette,
                            DocumentPreview {
                                preview,
                                preview_page: None,
                                preview_loading: false,
                                preview_error: error,
                                saved_path: None,
                                time_note: None,
                            },
                        );
                    }));
                },
            );
            output.textures_delta.clear();
            (output, action)
        };
        let find_text = |output: &egui::FullOutput, text: &str| {
            output.shapes.iter().find_map(|clip| match &clip.shape {
                egui::Shape::Text(shape) if shape.galley.text() == text => {
                    Some(shape.pos + shape.galley.rect.center().to_vec2())
                }
                _ => None,
            })
        };

        let (failed, _) = render(vec![], None, Some("File quá lớn để xem trước"));
        assert!(find_text(&failed, "Lỗi: File quá lớn để xem trước").is_some());

        let (ready, _) = render(vec![], Some("Hello"), None);
        assert!(find_text(&ready, "Hello").is_some());
        let button = find_text(&ready, "Xem đầy đủ").unwrap();
        let click = |pressed| egui::Event::PointerButton {
            pos: button,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let (_, action) = render(
            vec![egui::Event::PointerMoved(button), click(true), click(false)],
            Some("Hello"),
            None,
        );
        assert!(matches!(
            action,
            Some(BubbleAction::OpenDocViewer { msg_id, file_name })
                if msg_id == "preview-message" && file_name == "example.docx"
        ));
    }

    /// Draw a whole bubble for `msg`, returning its texts with their centres and the action.
    fn draw_bubble(
        ctx: &egui::Context,
        msg: &ChatMessage,
        width: f32,
        saved_path: Option<&std::path::Path>,
        events: Vec<egui::Event>,
    ) -> (egui::FullOutput, Vec<(String, Pos2)>, Option<BubbleAction>) {
        let pal = ThemePalette::light();
        let (textures, failed) = (HashMap::new(), HashMap::new());
        let (mut loading, mut loading_maps, mut failed_maps) = Default::default();
        let mut action = None;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 200.0))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_pass(input, |ctx| {
            ctx.root_ui(|root| egui::CentralPanel::default().show(root, |ui| {
                action = render_chat_bubble(
                    ui,
                    ChatBubble {
                        msg,
                        prev_same_sender: false,
                        next_same_sender: false,
                        is_latest_outgoing: msg.is_outgoing,
                        is_group: false,
                        thread_name: "Lan",
                        sender_avatar: None,
                        pal: &pal,
                        sticker_textures: &textures,
                        loading_stickers: &mut loading,
                        failed_stickers: &failed,
                        map_cache: &mut MapCacheState {
                            textures: &textures,
                            loading: &mut loading_maps,
                            failed: &mut failed_maps,
                        },
                        emoji_textures: &textures,
                        idx: 0,
                        album: &[],
                        quoted_target: None,
                        vanish_remain: None,
                        pending_translate: false,
                        preview: None,
                        preview_page: None,
                        preview_loading: false,
                        preview_error: None,
                        saved_path,
                        md: MdOptions { enabled: true, zalo_bold: true },
                    },
                );
            }));
        });
        output.textures_delta.clear();
        let texts = output
            .shapes
            .iter()
            .filter_map(|clip| match &clip.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.text().to_string(), t.pos + t.galley.rect.center().to_vec2()))
                }
                _ => None,
            })
            .collect();
        (output, texts, action)
    }

    fn word_message(is_outgoing: bool) -> ChatMessage {
        ChatMessage {
            id: "word-1".to_string(),
            text: "[Tập tin] PLHĐ 02_1800_VCLASS.docx".to_string(),
            kind: crate::message_model::MessageKind::File,
            link_url: Some("https://cdn.example.com/plhd.docx".to_string()),
            link_title: Some("PLHĐ 02_1800_VCLASS.docx".to_string()),
            link_src: Some("Tập tin Zalo".to_string()),
            time: "14:03".to_string(),
            is_outgoing,
            ..Default::default()
        }
    }

    fn centre_of(texts: &[(String, Pos2)], suffix: &str) -> Pos2 {
        let found: Vec<Pos2> =
            texts.iter().filter(|(t, _)| t.ends_with(suffix)).map(|(_, p)| *p).collect();
        assert_eq!(found.len(), 1, "{suffix:?} drawn once, got {texts:?}");
        found[0]
    }

    fn text_message(text: &str, is_outgoing: bool, reactions: &[&str]) -> ChatMessage {
        ChatMessage {
            id: "text-1".to_string(),
            text: text.to_string(),
            time: "16:30".to_string(),
            is_outgoing,
            reactions: reactions.iter().map(|r| r.to_string()).collect(),
            ..Default::default()
        }
    }

    fn text_rect(output: &egui::FullOutput, wanted: &str) -> Rect {
        let found: Vec<Rect> = output
            .shapes
            .iter()
            .filter_map(|clip| match &clip.shape {
                egui::Shape::Text(t) if t.galley.text() == wanted => {
                    Some(t.galley.rect.translate(t.pos.to_vec2()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(found.len(), 1, "{wanted:?} drawn once");
        found[0]
    }

    #[test]
    fn time_shares_the_last_text_row_when_it_fits() {
        let ctx = egui::Context::default();
        crate::gui::theme::build_fonts(&ctx, "", false);
        for outgoing in [false, true] {
            let time = if outgoing { "16:30 · Đã nhận" } else { "16:30" };
            for text in ["ok", "chạy reactive nhé", "Dòng một\nDòng hai"] {
                let msg = text_message(text, outgoing, &[]);
                let _ = draw_bubble(&ctx, &msg, 700.0, None, vec![]);
                let (output, _, _) = draw_bubble(&ctx, &msg, 700.0, None, vec![]);
                let last = text_rect(&output, text.lines().last().unwrap());
                let note = text_rect(&output, time);
                assert!((last.center().y - note.center().y).abs() < 4.0, "{text:?}: {last:?} {note:?}");
                assert!(note.left() >= last.right(), "{text:?}: {last:?} {note:?}");
            }
        }
    }

    #[test]
    fn time_moves_below_a_full_last_row() {
        let ctx = egui::Context::default();
        crate::gui::theme::build_fonts(&ctx, "", false);
        let mut below = 0;
        for words in 8..40 {
            let text = vec!["chạy"; words].join(" ");
            let msg = text_message(&text, false, &[]);
            let _ = draw_bubble(&ctx, &msg, 420.0, None, vec![]);
            let (output, _, _) = draw_bubble(&ctx, &msg, 420.0, None, vec![]);
            let note = text_rect(&output, "16:30");
            let body = output.shapes.iter().find_map(|clip| match &clip.shape {
                egui::Shape::Text(t) if t.galley.text() == text => Some(t),
                _ => None,
            });
            let body = body.expect("body drawn");
            let row = body.galley.rows.last().unwrap().rect().translate(body.pos.to_vec2());
            assert!(!row.shrink(1.0).intersects(note), "{words} words: {row:?} {note:?}");
            below += usize::from(note.top() >= row.bottom() - 1.0);
        }
        assert!(below > 0, "some last rows leave no room for the time");
    }

    #[test]
    fn reactions_sit_on_the_bubble_edge_clear_of_the_time() {
        let ctx = egui::Context::default();
        crate::gui::theme::build_fonts(&ctx, "", false);
        for outgoing in [false, true] {
            let time = if outgoing { "16:30 · Đã nhận" } else { "16:30" };
            let msg = text_message("chạy reactive nhé", outgoing, &["❤️", "👌"]);
            let _ = draw_bubble(&ctx, &msg, 700.0, None, vec![]);
            let (output, _, _) = draw_bubble(&ctx, &msg, 700.0, None, vec![]);
            let (note, total) = (text_rect(&output, time), text_rect(&output, "2"));
            assert!(total.top() >= note.bottom(), "{note:?} {total:?}");
            assert!(total.center().y - note.center().y < 28.0, "{note:?} {total:?}");
            let click = |pressed| egui::Event::PointerButton {
                pos: total.center(),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let events = vec![egui::Event::PointerMoved(total.center()), click(true), click(false)];
            let (_, _, action) = draw_bubble(&ctx, &msg, 700.0, None, events);
            assert!(matches!(action, Some(BubbleAction::ShowReactions)));
        }
    }

    #[test]
    fn hovering_the_heart_opens_a_picker_that_sends_the_chosen_reaction() {
        let ctx = egui::Context::default();
        crate::gui::theme::build_fonts(&ctx, "", false);
        let msg = text_message("chạy reactive nhé", false, &[]);
        let frame = |events| draw_bubble(&ctx, &msg, 700.0, None, events);
        let move_to = |pos| {
            for _ in 0..3 {
                frame(vec![egui::Event::PointerMoved(pos)]);
            }
            frame(vec![])
        };
        let click = |pos| {
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(vec![egui::Event::PointerMoved(pos), button(true), button(false)]).2
        };
        frame(vec![]);
        let (output, _, _) = frame(vec![]);
        let (output, texts, _) = move_to(text_rect(&output, "chạy reactive nhé").center());
        assert!(!texts.iter().any(|(t, _)| t == "👍"), "closed until the heart is hovered");

        let (output, texts, _) = move_to(text_rect(&output, "❤").center());
        assert!(texts.iter().any(|(t, _)| t == "👍"), "{texts:?}");
        assert!(!texts.iter().any(|(t, _)| t == "👌"), "{texts:?}");
        let plus = text_rect(&output, lucide::PLUS).center();
        let (_, texts, _) = move_to(plus);
        assert!(texts.iter().any(|(t, _)| t == "👍"), "stays open under the pointer");
        assert!(click(plus).is_none());
        let (output, texts, _) = move_to(plus);
        for (emoji, _) in MORE_REACTIONS {
            assert!(texts.iter().any(|(t, _)| t == emoji), "{emoji} missing");
        }
        let ok = text_rect(&output, "👌").center();
        move_to(ok);
        assert!(matches!(click(ok), Some(BubbleAction::React("👌"))));

        let (_, texts, _) = move_to(Pos2::new(690.0, 195.0));
        assert!(!texts.iter().any(|(t, _)| t == "👍"), "closed after choosing");
    }

    #[test]
    fn picker_stays_on_screen_and_keeps_its_plus_button_in_place() {
        let bounds = Rect::from_min_size(Pos2::ZERO, Vec2::new(420.0, 400.0));
        for y in [10.0, 100.0, 190.0, 300.0, 360.0] {
            for x in [8.0, 150.0, 290.0] {
                let bar = Rect::from_min_size(Pos2::new(x, y), Vec2::new(119.0, 28.0));
                let [closed, open] = [false, true].map(|e| ReactionPicker::place(bar, bounds, e));
                assert!(bounds.contains_rect(open.rect), "{bar:?} {:?}", open.rect);
                assert!(!open.rect.intersects(bar));
                assert_eq!(closed.quick_cell(6), open.quick_cell(6));
                assert!(open.rect.contains_rect(open.more_cell(MORE_REACTIONS.len() - 1)));
            }
        }
    }

    #[test]
    fn file_card_keeps_four_buttons_and_time_on_their_rows() {
        let ctx = egui::Context::default();
        ThemePalette::light().apply_to_ctx_with_anim(&ctx, false, 1.0);
        crate::gui::theme::build_fonts(&ctx, "", false);
        for outgoing in [false, true] {
            let msg = word_message(outgoing);
            let _ = draw_bubble(&ctx, &msg, 700.0, None, vec![]);
            let (_, texts, _) = draw_bubble(&ctx, &msg, 700.0, None, vec![]);
            let row = [" Mở", "Lưu về máy", "Xem trước", "Mở thư mục"].map(|b| centre_of(&texts, b));
            for pair in row.windows(2) {
                assert!((pair[0].y - pair[1].y).abs() < 1.0, "one button row: {texts:?}");
                assert!(pair[0].x < pair[1].x, "button order: {texts:?}");
            }
            let time = if outgoing { "14:03 · Đã nhận" } else { "14:03" };
            let kind = centre_of(&texts, "Tài liệu Word · DOCX");
            assert!((centre_of(&texts, time).y - kind.y).abs() < 2.0, "time beside the type: {texts:?}");
        }
    }

    #[test]
    fn file_card_buttons_ask_where_to_save_and_reveal() {
        let ctx = egui::Context::default();
        crate::gui::theme::build_fonts(&ctx, "", false);
        let msg = word_message(false);
        let saved = std::path::Path::new("D:/Hợp đồng/PLHĐ.docx");
        let _ = draw_bubble(&ctx, &msg, 700.0, Some(saved), vec![]);
        let (_, texts, _) = draw_bubble(&ctx, &msg, 700.0, Some(saved), vec![]);
        centre_of(&texts, "Đã lưu · D:/Hợp đồng");
        let click = |label: &str| {
            let pos = centre_of(&texts, label);
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let events = vec![egui::Event::PointerMoved(pos), button(true), button(false)];
            draw_bubble(&ctx, &msg, 700.0, Some(saved), events).2
        };
        assert!(matches!(
            click("Lưu về máy"),
            Some(BubbleAction::SaveFileAs { url, file_name })
                if url.ends_with("plhd.docx") && file_name == "PLHĐ 02_1800_VCLASS.docx"
        ));
        assert!(matches!(
            click("Mở thư mục"),
            Some(BubbleAction::RevealFile { is_media: false, .. })
        ));
    }

    #[test]
    fn clipboard_paste_gate_deduplicates_win32_edge_then_egui_paste() {
        let mut gate = ClipboardPasteGate::default();
        assert!(gate.poll(true, 10.000, false, Some(true)));
        assert!(!gate.poll(true, 10.016, true, Some(true)));
        assert!(!gate.poll(true, 10.032, true, Some(false)));
    }

    #[test]
    fn clipboard_paste_gate_deduplicates_egui_paste_then_win32_edge() {
        let mut gate = ClipboardPasteGate::default();
        assert!(gate.poll(true, 20.000, true, Some(false)));
        assert!(!gate.poll(true, 20.016, false, Some(true)));
        assert!(!gate.poll(true, 20.050, false, Some(true)));
    }

    #[test]
    fn clipboard_paste_gate_allows_second_deliberate_paste_after_window() {
        let mut gate = ClipboardPasteGate::default();
        assert!(gate.poll(true, 30.000, false, Some(true)));
        assert!(!gate.poll(true, 30.016, true, Some(true)));
        assert!(!gate.poll(true, 30.100, false, Some(false)));
        assert!(gate.poll(true, 30.300, false, Some(true)));
    }

    #[test]
    fn clipboard_paste_gate_resets_win32_edge_when_unfocused() {
        let mut gate = ClipboardPasteGate::default();
        assert!(gate.poll(true, 40.000, false, Some(true)));
        assert!(!gate.poll(false, 40.100, false, None));
        assert!(gate.poll(true, 40.400, false, Some(true)));
    }

    #[test]
    fn clipboard_paste_ignores_key_repeat_events() {
        let ctx = egui::Context::default();
        let ctrl_v = |repeat| egui::Event::Key {
            key: Key::V,
            physical_key: Some(Key::V),
            pressed: true,
            repeat,
            modifiers: egui::Modifiers {
                ctrl: true,
                ..Default::default()
            },
        };
        let mut first = false;
        ctx.run_pass(
            egui::RawInput {
                focused: true,
                time: Some(50.0),
                events: vec![ctrl_v(false)],
                ..Default::default()
            },
            |ctx| {
                first = ctx.input(egui_paste_event_triggered);
            },
        )
            .drop_without_applying_deltas();
        assert!(first, "initial Ctrl+V press must trigger");

        let mut repeated = true;
        ctx.run_pass(
            egui::RawInput {
                focused: true,
                time: Some(50.4),
                events: vec![ctrl_v(true)],
                ..Default::default()
            },
            |ctx| {
                repeated = ctx.input(egui_paste_event_triggered);
            },
        )
            .drop_without_applying_deltas();
        assert!(!repeated, "OS key-repeat Ctrl+V must not re-trigger paste");
    }

    #[test]
    fn clipboard_paste_triggers_on_macos_cmd_v() {
        let ctx = egui::Context::default();
        let cmd_v = egui::Event::Key {
            key: Key::V,
            physical_key: Some(Key::V),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                command: true,
                mac_cmd: true,
                ctrl: false,
                ..Default::default()
            },
        };
        let mut triggered = false;
        ctx.run_pass(
            egui::RawInput {
                focused: true,
                time: Some(60.0),
                events: vec![cmd_v],
                ..Default::default()
            },
            |ctx| {
                triggered = ctx.input(egui_paste_event_triggered);
            },
        )
            .drop_without_applying_deltas();
        assert!(triggered, "macOS Cmd+V press must trigger clipboard paste");
    }

    #[test]
    fn classify_and_preview_doc_handles_size_suffixed_outgoing_titles() {
        let pdf_msg = ChatMessage {
            id: "pdf-1".to_string(),
            text: "[Tập tin] Flight Booking CTA Preference Test Report.pdf".to_string(),
            kind: crate::message_model::MessageKind::File,
            link_url: Some("https://cdn.example.com/flight.pdf".to_string()),
            link_title: Some("Flight Booking CTA Preference Test Report.pdf (183.1 KB)".to_string()),
            link_src: Some("Tập tin Zalo".to_string()),
            ..Default::default()
        };
        assert!(matches!(classify_attachment(&pdf_msg), Some(AttachmentKind::Pdf)));

        let ppt_msg = ChatMessage {
            id: "ppt-1".to_string(),
            text: "[Tập tin] 4B-Trees2.ppt".to_string(),
            kind: crate::message_model::MessageKind::File,
            link_url: Some("https://cdn.example.com/trees.ppt".to_string()),
            link_title: Some("4B-Trees2.ppt (1.4 MB)".to_string()),
            link_src: Some("Tập tin Zalo".to_string()),
            ..Default::default()
        };
        assert!(matches!(classify_attachment(&ppt_msg), Some(AttachmentKind::PowerPoint)));

        assert!(previewable_ext("Flight Booking CTA Preference Test Report.pdf"));
        assert!(previewable_ext("Flight Booking CTA Preference Test Report.pdf (183.1 KB)"));
        assert!(previewable_ext("4B-Trees2.ppt"));
        assert!(previewable_ext("4B-Trees2.ppt (1.4 MB)"));
        assert!(!previewable_ext("pdf"));

        let resolved_ppt = crate::chat::resolve_attachment_file_name(
            ppt_msg.link_title.as_deref(),
            &ppt_msg.text,
            ppt_msg.link_url.as_deref().unwrap_or_default(),
        );
        assert_eq!(resolved_ppt, "4B-Trees2.ppt");

        let ctx = egui::Context::default();
        let palette = ThemePalette::dark();
        let mut output = ctx.run_pass(egui::RawInput::default(), |ctx| {
            ctx.root_ui(|root| egui::CentralPanel::default().show(root, |ui| {
                let _ = render_doc_card(
                    ui,
                    &ppt_msg,
                    classify_attachment(&ppt_msg).expect("classified ppt"),
                    &resolved_ppt,
                    Color32::WHITE,
                    &palette,
                    DocumentPreview {
                        preview: None,
                        preview_page: None,
                        preview_loading: false,
                        preview_error: None,
                        saved_path: None,
                        time_note: None,
                    },
                );
            }));
        });
        output.textures_delta.clear();
        let texts: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|clip| match &clip.shape {
                egui::Shape::Text(shape) => Some(shape.galley.text().to_string()),
                _ => None,
            })
            .collect();
        assert!(
            texts.iter().any(|t| t == "Bài thuyết trình PPT"),
            "expected PowerPoint subtitle, got {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t.ends_with("Xem trước")),
            "expected Xem trước button, got {texts:?}"
        );
        assert!(
            !texts.iter().any(|t| t.contains("4 MB)")),
            "must not leak truncated size as extension, got {texts:?}"
        );
    }
}

/// macOS-style cluster corners: 18px everywhere, with a tight 6px corner on the sender's
/// side at the bubble foot, and at the head too when the bubble continues a cluster.
pub fn bubble_cluster_rounding(outgoing: bool, continues_cluster: bool) -> CornerRadius {
    const R: u8 = 18;
    const TIGHT: u8 = 6;
    let head = if continues_cluster { TIGHT } else { R };
    if outgoing {
        CornerRadius { nw: R, ne: head, sw: R, se: TIGHT }
    } else {
        CornerRadius { nw: head, ne: R, sw: TIGHT, se: R }
    }
}
