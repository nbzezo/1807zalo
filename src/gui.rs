//! Complete native desktop GUI powered by `eframe` and `egui`.
//!
//! Designed with the UI/UX Pro Max Minimalism & Swiss Style system:
//! - Zero-idle-CPU reactive architecture (event-driven repaint, zero per-frame Thread cloning)
//! - Custom vector icons rendered via `egui::Painter` (zero texture/SVG bloat)
//! - High-contrast Light & Dark semantic color tokens (`#0068FF` / `#2563EB` primary, `#059669` online accent)
//! - Filterable conversation sidebar (`Tất cả`, `Cá nhân`, `Nhóm`), avatar badges, and grouped chat bubbles
//! - Built-in Zalo Sticker rendering & picker (`[Nhãn dán]`)

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

use eframe::egui::{
    self, Align, Color32, CursorIcon, FontId, Id, Key, Layout, Margin, Pos2, Rect, RichText,
    CornerRadius, Sense, Stroke, TextureHandle, TextureOptions, Vec2,
};

use crate::chat::{ChatMessage, Thread};
use crate::logger::{self, FindingLevel, LogEntry, ScanFinding};
use crate::qr::QrLogin;
use crate::session::Session;

pub mod a11y;
pub mod a11y_widgets;
pub mod appearance;
pub mod chat_culling;
pub mod cloud_library;
pub mod connection_banner;
pub mod focus;
pub mod navigation;
pub mod overlay;
pub mod popup_state;
pub mod responsive;
pub mod settings_search;
pub mod toast;
pub mod tokens;
pub mod type_scale;
mod app_lock_ui;
mod backup_page;
mod drive_files;
mod drive_storage;
pub(crate) mod attachments;
mod color_emoji;
pub(crate) mod messages;
mod account_state;
mod modals;
mod poll_card;
mod reactions_dialog;
mod group_invite;
mod stickers;
mod theme;
#[cfg(target_os = "linux")]
mod tray;
#[cfg(windows)]
mod windows_tray;
pub(crate) mod worker;
pub(crate) mod workspace;
mod mention_draft;
mod thread_visibility;
mod feed_lifecycle;
mod shared_labels;
mod personal_notes;
mod note_block_editor;
mod note_stickies;
mod personal_tasks;
mod phone_book;
mod release_updates;
mod note_board;
mod history_jump;
mod in_chat_db_search;
mod controls;
mod corner_popup;
pub mod date_pick;
pub mod task_quick_add;
pub mod task_board;

pub use workspace::{animated_left_nav_width, left_nav_width, sanitize_sidebar_preview_text};
pub use appearance::{ConversationDensity, DEFAULT_FONT_CHOICE};
pub use messages::{
    clicked_mention_uid, bubble_cluster_rounding, code_copy_label, CODE_COPIED_FEEDBACK_SECS, CODE_COPIED_LABEL,
    CODE_COPY_LABEL, CODE_COPY_TOOLTIP,
};
pub use theme::{export_theme_template, palette_text_contrasts};
pub use messages::{
    classify_oa_banner_state, compute_oa_banner_size, compute_oa_card_width,
    compute_video_thumb_size, cover_uv_for, extract_oa_card_view, image_file_preview_size,
    media_source_size, normalize_oa_card_copy, oa_card_has_banner, parse_inline_md_runs,
    parse_inline_md_runs_for_message, photo_display_size, photo_frame_size,
    resolve_oa_card_header, resolve_oa_card_primary_url, sharper_photo_url, InlineMdRun, OaBannerState,
};
use messages::*;
use poll_card::*;
use stickers::*;
use theme::*;
use tokens::fixed;
use type_scale::TextRole;
use navigation::Page;
use overlay::Overlay;
use popup_state::IncomingPopupState;
use toast::{prepare_toast_payload, ToastKind};
pub use crate::media::run_bounded_pipe_command;
pub use modals::{
    call_bottom_panel_height, clamp_progress_fraction, compute_call_incoming_columns,
    compute_call_top_bar_layout, image_viewer_fetch_exhausted, toast_has_leading_icon,
};
pub use theme::{clickable_row_with_bg, emoji_to_tex_key, load_app_icon, lucide, MORE_REACTIONS, REACTION_LIST};
pub use worker::WorkerCmd;
#[cfg(windows)]
pub use worker::{
    flush_app_settings_with, save_app_settings_with, start_settings_writer_with,
    write_app_settings, SettingsRequest,
};
use worker::*;

fn merge_sent_message(thread: &mut Thread, message: ChatMessage) {
    crate::chat::merge_sent_message(thread, message);
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct WinRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl WinRect {
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    fn width(self) -> i32 {
        self.right.saturating_sub(self.left)
    }

    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    fn height(self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }
}

#[cfg(target_os = "windows")]
#[derive(Clone, Copy, Debug)]
struct WinResizeDrag {
    dir: egui::ResizeDirection,
    start_cursor_x: i32,
    start_cursor_y: i32,
    start_rect: WinRect,
    last_rect: WinRect,
}

/// Computes the target Win32 window rectangle during an 8-direction border drag,
/// clamping width and height to `(min_w, min_h)` without flipping opposite edges.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn compute_resized_rect(
    start: WinRect,
    dir: egui::ResizeDirection,
    dx: i32,
    dy: i32,
    min_w: i32,
    min_h: i32,
) -> WinRect {
    let min_w = min_w.max(1);
    let min_h = min_h.max(1);
    let mut r = start;

    match dir {
        egui::ResizeDirection::West
        | egui::ResizeDirection::NorthWest
        | egui::ResizeDirection::SouthWest => {
            let max_left = r.right.saturating_sub(min_w);
            r.left = start.left.saturating_add(dx).min(max_left);
        }
        egui::ResizeDirection::East
        | egui::ResizeDirection::NorthEast
        | egui::ResizeDirection::SouthEast => {
            let min_right = r.left.saturating_add(min_w);
            r.right = start.right.saturating_add(dx).max(min_right);
        }
        egui::ResizeDirection::North | egui::ResizeDirection::South => {}
    }

    match dir {
        egui::ResizeDirection::North
        | egui::ResizeDirection::NorthWest
        | egui::ResizeDirection::NorthEast => {
            let max_top = r.bottom.saturating_sub(min_h);
            r.top = start.top.saturating_add(dy).min(max_top);
        }
        egui::ResizeDirection::South
        | egui::ResizeDirection::SouthWest
        | egui::ResizeDirection::SouthEast => {
            let min_bottom = r.top.saturating_add(min_h);
            r.bottom = start.bottom.saturating_add(dy).max(min_bottom);
        }
        egui::ResizeDirection::West | egui::ResizeDirection::East => {}
    }

    r
}

#[cfg(target_os = "windows")]
mod win32_frameless {
    use super::WinRect;
    use std::sync::{Mutex, OnceLock};

    const GWL_STYLE: i32 = -16;
    const GWL_EXSTYLE: i32 = -20;
    const GWLP_WNDPROC: i32 = -4;

    const WM_STYLECHANGING: u32 = 0x007C;
    const WM_NCDESTROY: u32 = 0x0082;

    // winit 0.30 keeps WS_CAPTION | WS_THICKFRAME and WS_EX_WINDOWEDGE even for undecorated
    // windows. Intel/hybrid WGL drivers use AdjustWindowRectEx on those bits and shift rendering,
    /// leaving an unrendered black border on the top/left edges.
    const WS_BORDER: u32 = 0x0080_0000;
    const WS_DLGFRAME: u32 = 0x0040_0000;
    const WS_CAPTION: u32 = WS_BORDER | WS_DLGFRAME;
    const WS_THICKFRAME: u32 = 0x0004_0000;
    const STRIP_STYLE_MASK: u32 = WS_CAPTION | WS_THICKFRAME;

    const WS_EX_DLGMODALFRAME: u32 = 0x0000_0001;
    const WS_EX_WINDOWEDGE: u32 = 0x0000_0100;
    const WS_EX_CLIENTEDGE: u32 = 0x0000_0200;
    const STRIP_EX_STYLE_MASK: u32 = WS_EX_DLGMODALFRAME | WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE;

    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_FRAMECHANGED: u32 = 0x0020;

    const GW_OWNER: u32 = 4;
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    const SPI_GETWORKAREA: u32 = 0x0030;

    static ORIG_WNDPROCS: OnceLock<Mutex<Vec<(usize, usize)>>> = OnceLock::new();

    #[repr(C)]
    struct StyleStruct {
        style_old: u32,
        style_new: u32,
    }

    #[repr(C)]
    struct RawPoint {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct MonitorInfo {
        cb_size: u32,
        rc_monitor: WinRect,
        rc_work: WinRect,
        dw_flags: u32,
    }

    struct EnumSearchState {
        visible_match: usize,
        any_match: usize,
    }

    struct EnumTitleState<'a> {
        target_title: &'a str,
        matched: usize,
    }

    #[link(name = "opengl32")]
    extern "system" {
        fn wglGetCurrentDC() -> usize;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadId() -> u32;
    }

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: usize,
            dw_attribute: u32,
            pv_attribute: *const u32,
            cb_attribute: u32,
        ) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn WindowFromDC(hdc: usize) -> usize;
        fn GetActiveWindow() -> usize;
        fn EnumThreadWindows(
            dw_thread_id: u32,
            lpfn: unsafe extern "system" fn(usize, isize) -> i32,
            l_param: isize,
        ) -> i32;
        fn GetWindow(hwnd: usize, u_cmd: u32) -> usize;
        fn GetWindowTextW(hwnd: usize, lp_string: *mut u16, n_max_count: i32) -> i32;
        fn IsWindow(hwnd: usize) -> i32;
        fn IsWindowVisible(hwnd: usize) -> i32;
        fn GetWindowLongW(hwnd: usize, n_index: i32) -> i32;
        fn SetWindowLongW(hwnd: usize, n_index: i32, dw_new_long: i32) -> i32;
        #[cfg(target_pointer_width = "64")]
        fn SetWindowLongPtrW(hwnd: usize, n_index: i32, dw_new_long: isize) -> isize;
        fn CallWindowProcW(
            lp_prev_wnd_func: usize,
            hwnd: usize,
            msg: u32,
            w_param: usize,
            l_param: isize,
        ) -> isize;
        fn SetWindowPos(
            hwnd: usize,
            hwnd_insert_after: usize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            u_flags: u32,
        ) -> i32;
        fn GetWindowRect(hwnd: usize, lp_rect: *mut WinRect) -> i32;
        fn GetCursorPos(lp_point: *mut RawPoint) -> i32;
        fn MonitorFromWindow(hwnd: usize, dw_flags: u32) -> usize;
        fn GetMonitorInfoW(h_monitor: usize, lpmi: *mut MonitorInfo) -> i32;
        fn SystemParametersInfoW(
            ui_action: u32,
            ui_param: u32,
            pv_param: *mut WinRect,
            f_win_ini: u32,
        ) -> i32;
    }

    #[inline]
    fn strip_style_bits(style: u32) -> u32 {
        style & !STRIP_STYLE_MASK
    }

    #[inline]
    fn strip_ex_style_bits(ex_style: u32) -> u32 {
        ex_style & !STRIP_EX_STYLE_MASK
    }

    unsafe fn set_window_long_ptr(hwnd: usize, index: i32, new_val: isize) -> isize {
        #[cfg(target_pointer_width = "64")]
        // SAFETY: Caller passes a valid Win32 `HWND` and pointer-sized index/value on 64-bit Windows.
        unsafe {
            SetWindowLongPtrW(hwnd, index, new_val)
        }
        #[cfg(not(target_pointer_width = "64"))]
        // SAFETY: On 32-bit Windows `SetWindowLongW` accepts pointer-width values.
        unsafe {
            SetWindowLongW(hwnd, index, new_val as i32) as isize
        }
    }

    fn wndproc_map() -> &'static Mutex<Vec<(usize, usize)>> {
        ORIG_WNDPROCS.get_or_init(|| Mutex::new(Vec::new()))
    }

    fn lookup_orig_wndproc(hwnd: usize) -> usize {
        let guard = wndproc_map().lock().unwrap_or_else(|e| e.into_inner());
        guard
            .iter()
            .find(|&&(h, _)| h == hwnd)
            .map_or(0, |&(_, proc_ptr)| proc_ptr)
    }

    fn store_orig_wndproc(hwnd: usize, orig: usize) {
        let mut guard = wndproc_map().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.iter_mut().find(|entry| entry.0 == hwnd) {
            entry.1 = orig;
        } else {
            guard.push((hwnd, orig));
        }
    }

    fn remove_orig_wndproc(hwnd: usize) -> usize {
        let mut guard = wndproc_map().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(idx) = guard.iter().position(|&(h, _)| h == hwnd) {
            guard.swap_remove(idx).1
        } else {
            0
        }
    }

    /// Intercepts `WM_STYLECHANGING` synchronously before Win32 commits `SetWindowLongW` changes,
    /// preventing `winit` (`set_visible`, maximize/restore, DPI updates) from re-enabling borders.
    unsafe extern "system" fn frameless_subclass_wndproc(
        hwnd: usize,
        msg: u32,
        w_param: usize,
        l_param: isize,
    ) -> isize {
        if msg == WM_STYLECHANGING && l_param != 0 {
            // Win32 places `GWL_STYLE` (-16) / `GWL_EXSTYLE` (-20) in the low 32 bits of `w_param`.
            let style_kind = w_param as i32;
            // SAFETY: For `WM_STYLECHANGING` with non-null `l_param`, Win32 guarantees `l_param`
            // points to a live mutable `STYLESTRUCT` for the duration of the message.
            let style_struct = unsafe { &mut *(l_param as *mut StyleStruct) };
            if style_kind == GWL_STYLE {
                style_struct.style_new = strip_style_bits(style_struct.style_new);
            } else if style_kind == GWL_EXSTYLE {
                style_struct.style_new = strip_ex_style_bits(style_struct.style_new);
            }
        }

        let orig = if msg == WM_NCDESTROY {
            let removed = remove_orig_wndproc(hwnd);
            if removed != 0 {
                // SAFETY: Restoring original `WndProc` on `WM_NCDESTROY` detaches subclass cleanly.
                let _ = unsafe { set_window_long_ptr(hwnd, GWLP_WNDPROC, removed as isize) };
            }
            removed
        } else {
            lookup_orig_wndproc(hwnd)
        };

        if orig != 0 {
            // SAFETY: `orig` is the valid previous `WndProc` saved when this subclass was installed.
            unsafe { CallWindowProcW(orig, hwnd, msg, w_param, l_param) }
        } else {
            0
        }
    }

    unsafe extern "system" fn enum_thread_window_cb(hwnd: usize, l_param: isize) -> i32 {
        // SAFETY: `l_param` points to stack-allocated `EnumSearchState` owned by `find_window_hwnd`.
        let state = unsafe { &mut *(l_param as *mut EnumSearchState) };
        // SAFETY: Win32 passes a valid thread `HWND` into `EnumThreadWindows` callback.
        let is_top_level = unsafe { GetWindow(hwnd, GW_OWNER) } == 0;
        if !is_top_level {
            return 1;
        }
        let Some(rect) = get_window_rect(hwnd) else {
            return 1;
        };
        // Skip winit/IME helper windows and the corner popup so only the main window matches.
        if rect.width() < 400 || rect.height() < 300 {
            return 1;
        }
        // SAFETY: `hwnd` was enumerated by Win32 and verified non-null above.
        if unsafe { IsWindowVisible(hwnd) } != 0 {
            state.visible_match = hwnd;
            return 0;
        }
        if state.any_match == 0 {
            state.any_match = hwnd;
        }
        1
    }

    unsafe extern "system" fn enum_title_window_cb(hwnd: usize, l_param: isize) -> i32 {
        // SAFETY: `l_param` points to stack-allocated `EnumTitleState` owned by caller.
        let state = unsafe { &mut *(l_param as *mut EnumTitleState<'_>) };
        let mut buf = [0u16; 128];
        // SAFETY: `hwnd` comes from `EnumThreadWindows` and `buf` is a 128-unit stack buffer.
        let len = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if len > 0 {
            let title = String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]);
            if title == state.target_title {
                state.matched = hwnd;
                return 0;
            }
        }
        1
    }

    /// Validate the GUI thread's named window before querying its Win32 visibility.
    pub(super) fn popup_window_visible(title: &str) -> bool {
        let hwnd = find_thread_window_by_title(title);
        get_window_rect(hwnd).is_some_and(|r| r.width() > 0 && r.height() > 0)
            && unsafe { IsWindowVisible(hwnd) != 0 }
    }

    fn find_thread_window_by_title(title: &str) -> usize {
        let mut state = EnumTitleState {
            target_title: title,
            matched: 0,
        };
        // SAFETY: `state` outlives the synchronous `EnumThreadWindows` call on this thread.
        unsafe {
            let tid = GetCurrentThreadId();
            let _ = EnumThreadWindows(
                tid,
                enum_title_window_cb,
                (&mut state as *mut EnumTitleState<'_>) as isize,
            );
        }
        state.matched
    }

    pub(super) fn is_valid_window(hwnd: usize) -> bool {
        if hwnd == 0 {
            return false;
        }
        // SAFETY: `IsWindow` safely validates arbitrary handle integers without dereferencing.
        unsafe { IsWindow(hwnd) != 0 }
    }

    pub(super) fn find_window_hwnd() -> usize {
        // SAFETY: `wglGetCurrentDC` and `WindowFromDC` operate on thread-local GL state.
        let dc_hwnd = unsafe {
            let hdc = wglGetCurrentDC();
            if hdc == 0 {
                0
            } else {
                WindowFromDC(hdc)
            }
        };
        if dc_hwnd != 0
            && get_window_rect(dc_hwnd).is_some_and(|r| r.width() >= 400 && r.height() >= 300)
        {
            return dc_hwnd;
        }

        // Prefer exact main window title lookup before falling back to active/size heuristics.
        let by_title = find_thread_window_by_title("1807zalo");
        if by_title != 0 {
            return by_title;
        }

        // SAFETY: `GetActiveWindow` returns the calling thread's active window or zero.
        let active = unsafe { GetActiveWindow() };
        if active != 0 {
            // SAFETY: `active` is non-zero and owned by the calling thread.
            let is_top_level = unsafe { GetWindow(active, GW_OWNER) } == 0;
            if is_top_level
                && get_window_rect(active).is_some_and(|r| r.width() >= 400 && r.height() >= 300)
            {
                return active;
            }
        }

        let mut state = EnumSearchState {
            visible_match: 0,
            any_match: 0,
        };
        // SAFETY: `state` outlives the synchronous `EnumThreadWindows` call on this thread.
        unsafe {
            let tid = GetCurrentThreadId();
            let _ = EnumThreadWindows(
                tid,
                enum_thread_window_cb,
                (&mut state as *mut EnumSearchState) as isize,
            );
        }
        if state.visible_match != 0 {
            state.visible_match
        } else {
            state.any_match
        }
    }

    /// Strips any pre-existing caption/thickframe bits and issues `SWP_FRAMECHANGED` so Win32 and
    /// WGL immediately reset the drawable origin to `(0, 0)`.
    pub(super) fn sync_frameless_style(hwnd: usize) -> bool {
        if !is_valid_window(hwnd) {
            return false;
        }
        // SAFETY: `hwnd` was just verified by `IsWindow` on the GUI thread.
        unsafe {
            let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
            let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if (style & STRIP_STYLE_MASK) == 0 && (ex_style & STRIP_EX_STYLE_MASK) == 0 {
                return false;
            }
            let new_style = strip_style_bits(style) as i32;
            let new_ex_style = strip_ex_style_bits(ex_style) as i32;
            let _ = SetWindowLongW(hwnd, GWL_STYLE, new_style);
            let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, new_ex_style);
            let _ = SetWindowPos(
                hwnd,
                0,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            true
        }
    }

    /// Attaches the `WM_STYLECHANGING` filter once per `HWND` and strips initial border bits.
    /// Returns `(newly_subclassed, style_changed)`.
    pub(super) fn install_frameless_subclass(hwnd: usize) -> (bool, bool) {
        if !is_valid_window(hwnd) {
            return (false, false);
        }
        let mut newly_subclassed = false;
        if lookup_orig_wndproc(hwnd) == 0 {
            let sub_ptr = frameless_subclass_wndproc as *const () as usize;
            // SAFETY: `hwnd` is a valid Win32 window created on this GUI thread.
            let prev =
                unsafe { set_window_long_ptr(hwnd, GWLP_WNDPROC, sub_ptr as isize) } as usize;
            if prev != 0 && prev != sub_ptr {
                store_orig_wndproc(hwnd, prev);
                newly_subclassed = true;
            }
        }
        let style_changed = sync_frameless_style(hwnd);
        (newly_subclassed, style_changed)
    }

    /// Protects secondary frameless viewports (such as the corner notification popup) identified by
    /// their exact title on the GUI thread, returning `true` when style/subclass was just applied.
    pub(super) fn sync_frameless_window_by_title(title: &str, rounded_corners: bool) -> bool {
        let matched = find_thread_window_by_title(title);
        if matched == 0 {
            return false;
        }
        let (newly_subclassed, style_changed) = install_frameless_subclass(matched);
        if rounded_corners && (newly_subclassed || style_changed) {
            /// Enable hardware-clipped rounded corners on Windows 11; Windows 10 ignores safely.
            const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
            const DWMWCP_ROUND: u32 = 2;
            let pref = DWMWCP_ROUND;
            // SAFETY: `matched` is a valid HWND and `pref` is a stack 4-byte DWORD.
            let _ = unsafe {
                DwmSetWindowAttribute(
                    matched,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    &pref,
                    std::mem::size_of::<u32>() as u32,
                )
            };
        }
        newly_subclassed || style_changed
    }

    pub(super) fn get_window_rect(hwnd: usize) -> Option<WinRect> {
        if !is_valid_window(hwnd) {
            return None;
        }
        let mut raw = WinRect::default();
        // SAFETY: `hwnd` is a valid Win32 window and `raw` is a properly aligned output struct.
        let ok = unsafe { GetWindowRect(hwnd, &mut raw) != 0 };
        ok.then_some(raw)
    }

    pub(super) fn set_window_rect(hwnd: usize, rect: WinRect, frame_changed: bool) {
        if !is_valid_window(hwnd) {
            return;
        }
        let mut flags = SWP_NOZORDER | SWP_NOACTIVATE;
        if frame_changed {
            flags |= SWP_FRAMECHANGED;
        }
        // SAFETY: `hwnd` was verified by `IsWindow` and width/height are clamped positive.
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                0,
                rect.left,
                rect.top,
                rect.width().max(1),
                rect.height().max(1),
                flags,
            );
        }
    }

    pub(super) fn get_cursor_pos() -> Option<(i32, i32)> {
        let mut pt = RawPoint { x: 0, y: 0 };
        // SAFETY: `pt` is a stack-allocated Win32 `POINT` initialized to zero.
        let ok = unsafe { GetCursorPos(&mut pt) != 0 };
        ok.then_some((pt.x, pt.y))
    }

    pub(super) fn get_monitor_work_area(hwnd: usize) -> Option<WinRect> {
        if !is_valid_window(hwnd) {
            return None;
        }
        // SAFETY: `MonitorFromWindow` accepts valid `HWND` and `MonitorInfo` sets `cb_size` first.
        unsafe {
            let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            if mon == 0 {
                return None;
            }
            let mut info = MonitorInfo {
                cb_size: std::mem::size_of::<MonitorInfo>() as u32,
                rc_monitor: WinRect::default(),
                rc_work: WinRect::default(),
                dw_flags: 0,
            };
            if GetMonitorInfoW(mon, &mut info) == 0 {
                return None;
            }
            (info.rc_work.width() > 0 && info.rc_work.height() > 0).then_some(info.rc_work)
        }
    }

    pub(super) fn active_window_work_area() -> Option<WinRect> {
        // SAFETY: `GetActiveWindow` returns the thread's active `HWND` or zero.
        let active = unsafe { GetActiveWindow() };
        if let Some(work) = get_monitor_work_area(active) {
            return Some(work);
        }
        let hwnd = find_window_hwnd();
        if let Some(work) = get_monitor_work_area(hwnd) {
            return Some(work);
        }
        let mut primary_work = WinRect::default();
        // SAFETY: `primary_work` is a stack-allocated `RECT` passed to `SPI_GETWORKAREA`.
        let ok = unsafe {
            SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut primary_work as *mut WinRect, 0) != 0
        };
        (ok && primary_work.width() > 0 && primary_work.height() > 0).then_some(primary_work)
    }
}

/// Display name for a reaction sender inside a thread: group member name when
/// resolved, the sender id as-is when numeric/unknown, thread name otherwise.
fn resolve_reactor_name(thread: &Thread, sender_id: &str) -> String {
    if sender_id.trim().is_empty() {
        return thread.name.clone();
    }
    if let Some(member) = thread
        .presentation
        .members
        .iter()
        .find(|m| m.id == sender_id && !m.name.trim().is_empty())
    {
        return member.name.clone();
    }
    // 1-1 threads carry the peer name on the thread itself.
    if !thread.is_group && !thread.name.trim().is_empty() {
        return thread.name.clone();
    }
    sender_id.to_string()
}
/// Find the message a reaction targets: ID match first (`message_id`, then
/// `client_message_id`), timestamp only as fallback (#1745). Timestamp-first
/// could attribute a reaction to an outgoing message in an earlier thread
/// when two threads share a timestamp.
fn find_reaction_target<'a>(
    messages: &'a [ChatMessage],
    ev: &crate::reactions::ReactionEvent,
) -> Option<&'a ChatMessage> {
    if !ev.message_id.is_empty() {
        if let Some(m) = messages.iter().find(|m| m.id == ev.message_id) {
            return Some(m);
        }
    }
    if !ev.client_message_id.is_empty() {
        if let Some(m) = messages
            .iter()
            .find(|m| m.client_message_id == ev.client_message_id)
        {
            return Some(m);
        }
    }
    if ev.ts > 0 {
        return messages.iter().find(|m| m.ts == ev.ts);
    }
    None
}
/// One backup request and its cancellation state shared with the worker.
pub struct BackupOperation {
    account_id: String,
    cancelled: std::sync::atomic::AtomicBool,
}

impl BackupOperation {
    fn cancel(&self) {
        self.cancelled.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// What a finished encrypted backup task produced.
pub enum LocalBackupDone {
    /// The user closed the file dialog.
    Dismissed,
    Created(crate::local_backup::BackupSummary),
    Staged(crate::local_backup::RestoreSummary),
    DriveConnected,
    DriveDisconnected { revoked: bool },
    Listed(Vec<crate::auto_backup::BackupCopy>),
    FolderPicked(std::path::PathBuf),
    FilePicked(std::path::PathBuf),
    /// A scheduled run that nobody is waiting for failed; `first` when the one before it did not.
    AutoFailed { error: String, first: bool },
}

/// Identifies the account and cache generation for a restored-media request.
pub struct BackupMediaScope {
    account_id: String,
    generation: u64,
    retired: std::sync::atomic::AtomicBool,
}

impl BackupMediaScope {
    fn is_current(&self) -> bool {
        !self.retired.load(std::sync::atomic::Ordering::SeqCst)
            && self.account_id == crate::account_manager::active_uin()
    }
}

struct PendingTextureUpload {
    image: egui::ColorImage,
    backup: Option<(std::sync::Arc<BackupMediaScope>, tokio::sync::OwnedSemaphorePermit)>,
}

/// Classifies a restored image fetch for the UI's existing retry policy.
pub enum BackupImageError {
    Stale,
    Transient,
    Permanent,
}

/// Request token tying an in-flight local SQLite page load to the selected account, conversation, and epoch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalHistoryRequest {
    account: String,
    thread_id: String,
    epoch: u64,
    sequence: u64,
}

impl LocalHistoryRequest {
    pub fn new(account: &str, thread_id: &str, epoch: u64, sequence: u64) -> Self {
        Self {
            account: account.into(),
            thread_id: thread_id.into(),
            epoch,
            sequence,
        }
    }

    pub fn is_current(
        &self,
        pending: Option<&Self>,
        account: &str,
        thread_id: &str,
        epoch: u64,
    ) -> bool {
        pending == Some(self) && self.targets(account, thread_id, epoch)
    }

    pub(super) fn targets(&self, account: &str, thread_id: &str, epoch: u64) -> bool {
        self.account == account && self.thread_id == thread_id && self.epoch == epoch
    }

    pub(super) fn account(&self) -> &str {
        &self.account
    }

    pub(super) fn thread_id(&self) -> &str {
        &self.thread_id
    }

    pub(super) fn epoch(&self) -> u64 {
        self.epoch
    }
}

/// Select the most recent non-hidden conversation when startup loads sidebar summaries without message bodies.
pub fn startup_selected_thread_index(threads: &[Thread], hidden: &HashSet<String>) -> Option<usize> {
    let newest = |thread: &Thread| {
        crate::clock::normalize_ts_ms(
            thread
                .messages
                .last()
                .map_or(thread.presentation.last_message_ts, |m| m.ts),
        )
    };
    threads
        .iter()
        .enumerate()
        .filter(|(_, thread)| !thread.presentation.hidden && !hidden.contains(&thread.id))
        .max_by_key(|(_, thread)| newest(thread))
        .or_else(|| threads.iter().enumerate().max_by_key(|(_, thread)| newest(thread)))
        .map(|(index, _)| index)
}

/// A history clear or left group whose local delete runs; a failed history clear puts
/// `messages` and `preview` back.
struct PendingClear {
    thread_id: String,
    kind: crate::persist_queue::ClearKind,
    messages: Vec<ChatMessage>,
    preview: String,
}

/// A conversation taken out of the list while its local delete runs; put back, with what was
/// being composed for it, if the delete fails.
struct PendingThreadDelete {
    thread: Thread,
    pos: usize,
    name: String,
    is_group: bool,
    last_cli_msg_id: String,
    /// Unsent text and reply reference of the conversation (composer or stored draft).
    draft_text: Option<String>,
    draft_reply: Option<String>,
    had_draft: bool,
    /// Files waiting to be sent when it was the open conversation.
    attachments: Vec<attachments::PendingAttachment>,
    /// Conversation opened in its place, when it was the open one.
    replacement: Option<String>,
    /// List order when it was removed, to put it back in the same place.
    order_before: Vec<String>,
    /// Composer text and reply the replacement opened with, to tell them from later edits.
    replacement_composer: (String, Option<String>),
}

/// Unwrap a [`GuiEvent::ForLoginAttempt`] whose attempt is still current; `None` drops an
/// event of a replaced attempt before it can change any state. Other events pass through.
pub fn accept_login_attempt_event(
    attempts: &crate::login_attempt::LoginAttempts,
    event: GuiEvent,
) -> Option<GuiEvent> {
    match event {
        GuiEvent::ForLoginAttempt { attempt, event } => {
            let is_success = matches!(*event, GuiEvent::LoginSuccess { .. });
            crate::login_attempt::consume_tagged(attempts, attempt, *event, is_success)
        }
        other => Some(other),
    }
}

pub enum GuiEvent {
    /// Local delete of a conversation finished (`op_id` matches the GUI's pending delete).
    /// A history clear or a left group's local delete finished.
    LocalThreadCleared {
        origin: crate::account_manager::AccountStamp,
        op_id: u64,
        kind: crate::persist_queue::ClearKind,
        /// The Vietnamese reason it failed.
        result: Result<(), String>,
        /// Delete marks written (empty on failure).
        tombstone: crate::tombstone::TombstoneRecord,
    },
    LocalThreadDeleted {
        origin: crate::account_manager::AccountStamp,
        op_id: u64,
        /// Scheduled messages cancelled, or the Vietnamese reason it failed.
        result: Result<usize, String>,
        /// Delete marks written (empty on failure).
        tombstone: crate::tombstone::TombstoneRecord,
    },
    /// The server did not confirm deleting a conversation that is already gone locally.
    ThreadServerDeleteFailed {
        origin: crate::account_manager::AccountStamp,
        op_id: u64,
        thread_id: String,
    },
    /// Result of a Settings folder/file picker run on a background thread.
    SettingsPathPicked {
        uin: String,
        epoch: u64,
        purpose: PickPurpose,
        pick: FolderPick,
    },
    /// Terminal result of a Settings history import run off the UI thread.
    HistoryImportFinished {
        uin: String,
        epoch: u64,
        result: Result<crate::history_import::HistoryImportOutcome, String>,
    },
    /// Terminal response for a Settings authorization action.
    NotificationAuthorization {
        request_id: u64,
        result: Result<
            crate::native_notifications::AuthorizationStatus,
            crate::native_notifications::NotificationError,
        >,
    },
    /// Result of a user-initiated backup file selection.
    BackupFileSelected {
        operation: std::sync::Arc<BackupOperation>,
        path: Option<std::path::PathBuf>,
    },
    /// Result of temporary local backup-key recovery.
    BackupKeyRecovered {
        operation: std::sync::Arc<BackupOperation>,
        result: Result<zeroize::Zeroizing<String>, String>,
    },
    /// Non-sensitive phase update from the importer.
    BackupProgress {
        operation: std::sync::Arc<BackupOperation>,
        phase: String,
    },
    /// Phase update of an encrypted backup or restore.
    /// The scheduled backup of this account should run now; ignored while another task runs, as the
    /// timer asks again a few minutes later.
    AutoBackupDue(String),
    /// News about chat files on Google Drive of account `uin`.
    DriveFiles {
        uin: String,
        event: drive_files::DriveFilesEvent,
    },
    /// The account that just signed in has no history on this machine.
    OfferRestore { uin: String },
    LocalBackupProgress {
        operation: std::sync::Arc<BackupOperation>,
        phase: String,
    },
    /// Terminal response of an encrypted backup or restore.
    LocalBackupFinished {
        operation: std::sync::Arc<BackupOperation>,
        result: Result<LocalBackupDone, String>,
    },
    /// Terminal response for the local backup import.
    BackupImportFinished {
        operation: std::sync::Arc<BackupOperation>,
        result: Result<(crate::backup::BackupImportSummary, Vec<Thread>, bool), String>,
    },
    QrReady {
        qr_login: QrLogin,
        qr_image: egui::ColorImage,
    },
    QrScanned {
        name: String,
    },
    QrFailed(String),
    /// A login progress, failure or success event of one attempt; dropped when consumed if
    /// that attempt was replaced meanwhile (see [`accept_login_attempt_event`]).
    ForLoginAttempt {
        attempt: crate::login_attempt::LoginTicket,
        event: Box<GuiEvent>,
    },
    LoginSuccess {
        name: String,
        uin: String,
        avatar: Option<String>,
    },
    LoginFailed(crate::login_error::LoginFailure),
    FriendsLoaded {
        account: String,
        epoch: u64,
        ids: HashSet<String>,
    },
    ThreadsUpdated {
        account: String,
        epoch: u64,
        threads: Vec<Thread>,
    },
    /// Account- and epoch-scoped thread update emitted by Phone Sync V1/V2 importers.
    SyncThreadsUpdated {
        account: String,
        epoch: u64,
        threads: Vec<Thread>,
    },
    StartupThreadsLoaded {
        account: String,
        epoch: u64,
        threads: Vec<Thread>,
    },
    LocalHistoryLoaded {
        request: LocalHistoryRequest,
        thread: Option<Thread>,
    },
    /// Stored block around a message that was not in RAM (wave 4c.2).
    AroundMessageLoaded {
        request: crate::history_jump::JumpRequest,
        outcome: crate::history_jump::JumpOutcome,
    },
    /// A batch received directly from a live message transport.
    LiveThreadsUpdated {
        account: String,
        epoch: u64,
        threads: Vec<Thread>,
    },
    /// Hydrated historical messages loaded from SQLite/cloud; merged for display without firing live triggers.
    HistoryThreadsLoaded {
        threads: Vec<Thread>,
        account_uin: String,
        epoch: u64,
        /// From a "Tải thêm" click: draw the rows it adds above the open chat's window.
        user_initiated: bool,
        /// Trim the thread below this (`history_sync::history_window_edge`); `None` keeps all.
        window_edge_ts: Option<i64>,
    },
    /// The Windows settings worker completed the queued write.
    #[cfg(windows)]
    SettingsSaveFailed,
    /// The Windows settings worker finished processing queued writes before exit.
    #[cfg(windows)]
    SettingsFlushed,
    MessageSent {
        origin: crate::account_manager::AccountStamp,
        client_message_id: String,
        thread_id: String,
        text: String,
        msg_id: String,
        mentions: Vec<crate::outgoing_mentions::OutgoingMention>,
    },
    StickerSent {
        origin: crate::account_manager::AccountStamp,
        client_message_id: String,
        thread_id: String,
        msg_id: String,
        sticker_id: u64,
        cate_id: u64,
        sticker_type: u32,
    },
    AttachmentSent {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        msg: ChatMessage,
    },
    /// Files resolved by a picker, paste or drop, ready to join the composer queue.
    AttachmentsPrepared {
        origin: crate::account_manager::AccountStamp,
        batch: attachments::PreparedBatch,
    },
    NoteHistory {
        request: crate::note_history::HistoryRequest,
        result: Result<crate::note_history::HistoryReply, String>,
    },
    PersonalTask {
        request: crate::task_work::TaskRequest,
        result: Result<crate::task_work::TaskReply, String>,
    },
    NoteReminderTick {
        account: String,
        epoch: u64,
    },
    NoteReminder {
        request: crate::note_reminder_work::ReminderRequest,
        job: crate::note_reminder_work::ReminderJob,
        result: Result<crate::note_reminder_work::ReminderReply, String>,
    },
    NoteFileResolved {
        task: bool,
        permit: crate::note_image_work::ImagePermit,
        account: String,
        nonce: u64,
        relative: String,
        result: Result<std::path::PathBuf, String>,
    },
    NoteImageLoaded {
        task: bool,
        permit: crate::note_image_work::ImagePermit,
        account: String,
        nonce: u64,
        relative: String,
        image: Option<egui::ColorImage>,
    },
    NotePreviewsLoaded {
        task: bool,
        permit: crate::note_image_work::ImagePermit,
        account: String,
        nonce: u64,
        images: Vec<(String, egui::ColorImage)>,
        failed: bool,
    },
    NoteAttachmentsPicked {
        task: bool,
        account: String,
        nonce: u64,
        items: Vec<(crate::personal_notes::NoteAttachment, Option<egui::ColorImage>)>,
        errors: Vec<String>,
    },
    StickerImageReady {
        key: String,
        image: egui::ColorImage,
    },
    StickerImageFailed {
        key: String,
        permanent: bool,
    },
    /// A restored image and the permit covering its decoded pixels until the UI consumes them.
    BackupImageFetched {
        scope: std::sync::Arc<BackupMediaScope>,
        key: String,
        result: Result<(egui::ColorImage, tokio::sync::OwnedSemaphorePermit), BackupImageError>,
    },
    ZInstantCardLoaded {
        msg_id: String,
        card: crate::chat::OaRichCard,
    },
    /// Stitched map preview image is ready for GPU texture upload.
    MapImageReady {
        key: String,
        image: egui::ColorImage,
    },
    /// Map preview fetch or decode failed; UI should transition out of loading state.
    MapImageFailed {
        key: String,
        error: String,
    },
    StickerStoreLoaded(Vec<crate::chat::StickerPackInfo>),
    StickerPackItemsLoaded {
        cate_id: u64,
        name: String,
        items: Vec<crate::chat::StickerItem>,
    },
    StickerSearchResults {
        keyword: String,
        items: Vec<crate::chat::StickerItem>,
    },
    StickerSuggestKeywordsLoaded(Vec<String>),
    ComposerStickerSuggestions {
        keyword: String,
        items: Vec<crate::chat::StickerItem>,
    },
    LinkPreviewReady {
        origin: crate::account_manager::AccountStamp,
        meta: crate::chat::LinkMetadata,
    },
    MessageTranslated {
        thread_id: String,
        msg_id: String,
        text: String,
        /// Generation lúc request được gửi; stale completion bị bỏ qua.
        generation: u64,
    },
    GroupMembersLoaded {
        group_id: String,
        members: Vec<crate::chat::SidebarMember>,
    },
    PhoneLookupSuccess(crate::chat::PhoneLookupResult),
    PhoneLookupFailed(String),
    FriendStatusChecked {
        origin: crate::account_manager::AccountStamp,
        user_id: String,
        status: crate::chat::FriendshipStatus,
        online: Option<(bool, String)>,
        is_oa: bool,
    },
    QuoteSent {
        origin: crate::account_manager::AccountStamp,
        client_message_id: String,
        thread_id: String,
        text: String,
        msg_id: String,
        quoted: ChatMessage,
    },
    Reacted {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        msg_id: String,
        ts: i64,
        reaction: String,
    },
    ReactionEventsReceived(Vec<crate::reactions::ReactionEvent>),
    MessageDeleted {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        msg_id: String,
        ts: i64,
    },
    MessageRecalled {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        msg_id: String,
        ts: i64,
    },
    /// Sửa tin xong (WaveA3): tin cũ đã recall + tin mới đã gửi.
    /// GUI: thay text cũ = text mới, gắn `edited`, lưu bản cũ vào SQLite.
    MessageEdited {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        old_msg_id: String,
        old_text: String,
        new_text: String,
        new_msg_id: String,
        new_ts: i64,
        mentions: Vec<crate::outgoing_mentions::OutgoingMention>,
    },
    /// An edit stopped at `stage`; `new_text` must be given back to the user.
    EditFailed {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        old_msg_id: String,
        new_text: String,
        mentions: Vec<crate::outgoing_mentions::OutgoingMention>,
        stage: crate::message_edit::EditFailStage,
        reason: String,
    },
    /// Tin nhắn tự xoá đã hết hạn (worker sweep 2s) — apply text biến mất vào GUI.
    VanishExpired {
        thread_id: String,
        expired_ids: Vec<String>,
    },
    /// Worker đã persist vanish xong — apply `VanishSetting` vào thread RAM.
    VanishSettingChanged {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        duration_sec: i64,
        started_at_sec: i64,
    },
    ForwardFinished {
        origin: crate::account_manager::AccountStamp,
        target_name: String,
        error: Option<String>,
    },
    ScreenshotCaptured {
        origin: crate::account_manager::AccountStamp,
        path: std::path::PathBuf,
        width: u32,
        height: u32,
        image: egui::ColorImage,
    },
    /// Typing indicators received by the `origin` activation; dropped for any other.
    TypingEventsReceived {
        origin: crate::account_manager::AccountStamp,
        events: Vec<crate::chat::TypingEvent>,
    },
    /// Seen receipts received by the `origin` activation; dropped for any other, since a thread
    /// id (the peer UID) is shared between accounts.
    SeenEventsReceived {
        origin: crate::account_manager::AccountStamp,
        events: Vec<crate::chat::SeenEvent>,
    },
    SendFailed {
        origin: crate::account_manager::AccountStamp,
        /// Client ID of the send, empty when it has no local echo.
        client_message_id: String,
        delivery: crate::message_model::DeliveryState,
        thread_id: String,
        text: String,
        error: String,
    },
    /// The store writer's answer to restoring an unsent text as its thread's draft (E5).
    OutboxDraftRecovered {
        origin: crate::account_manager::AccountStamp,
        client_id: String,
        thread_id: String,
        text: String,
        result: Result<crate::outbox::Recovery, String>,
    },
    SessionExpired {
        origin: crate::account_manager::AccountStamp,
        reason: String,
    },
    /// The active account's profile was refreshed from the server; not a login.
    SessionRefreshed {
        origin: crate::account_manager::AccountStamp,
        name: String,
        uin: String,
        avatar: Option<String>,
    },
    /// The server could not be reached: the session is intact, show it and retry (#21).
    SessionUnreachable { origin: crate::account_manager::AccountStamp, reason: String },
    /// `zalo_history.db` + `threads_cache.json` were removed on request (#21).
    LocalDataWiped,
    /// The worker refused to wipe local data (queued writes did not finish); nothing was deleted.
    LocalDataWipeFailed(String),
    CallStateChanged(String),
    /// A call-history line (dialled, missed, declined, ended) for `thread_id`, owned by `origin`.
    CallNotice {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        text: String,
        msg_id: String,
    },
    IncomingCall {
        origin: crate::account_manager::AccountStamp,
        call_id: i64,
        caller_id: String,
        caller_name: String,
        is_video: bool,
        is_group: bool,
    },
    CallRejected {
        code: i64,
        reason: String,
    },
    StatusUpdate(String),
    /// Progress of a send, shown only to the activation that started it.
    SendProgress {
        origin: crate::account_manager::AccountStamp,
        text: String,
    },
    RefreshFinished {
        origin: crate::account_manager::AccountStamp,
        threads: usize,
        messages: usize,
        errors: Vec<String>,
        manual: bool,
    },
    ScheduledListUpdated {
        origin: crate::account_manager::AccountStamp,
    },
    SyncFinished {
        added: usize,
        errors: Vec<String>,
        cancelled: bool,
    },
    UpdateCheckFinished {
        result: Result<UpdateCheckResult, String>,
        silent: bool,
    },
    /// Progress of the background download (see [`crate::update_flow`]).
    UpdateStageProgress {
        version: String,
        done: u64,
        total: u64,
    },
    UpdateStaged {
        version: String,
        result: Result<crate::update_flow::StagedUpdate, String>,
    },
    /// The staged package did not restart the app: its installer was opened, or it failed.
    UpdateInstallEnded {
        result: Result<(), String>,
    },
    UpdateDownloadStatus {
        downloading: bool,
        message: String,
    },
    UpdateDownloadProgress {
        downloaded: u64,
        total: u64,
    },
    UpdateAppliedAndRestarting {
        version: String,
        /// Executable the update replaced, started once this process ends.
        program: std::path::PathBuf,
    },
    SocialProfileLoaded(feed_lifecycle::FeedPermit, Result<crate::feed::SocialUserProfile, String>),
    SocialAvatarsLoaded(feed_lifecycle::FeedPermit, Result<Vec<crate::feed::FeedMedia>, String>),
    SocialTimelineLoaded(
        feed_lifecycle::FeedPermit,
        Result<
            (
                Vec<crate::feed::SocialUserProfile>,
                Vec<crate::feed::FeedItem>,
            ),
            String,
        >,
    ),
    MuteSnapshotSynced {
        account: String,
        epoch: u64,
        mute_map: HashMap<String, i64>,
    },
    /// Current server names of groups (group list or a group control event).
    GroupNamesSynced {
        account: String,
        epoch: u64,
        /// `(bare group id, name)`, without placeholders.
        names: Vec<(String, String)>,
    },
    PinnedSnapshotSynced {
        account: String,
        epoch: u64,
        pinned_ids: Vec<String>,
    },
    MuteEventsReceived {
        account: String,
        epoch: u64,
        events: Vec<crate::chat::MuteControlEvent>,
    },
    /// Server-synced `archived_chat_status` setting for the active account.
    ArchivedChatStatusSynced {
        uin: String,
        activation_gen: u64,
        enabled: bool,
    },
    /// Completion event for toggling `split_priority_inbox` (`archivedChatStatus`).
    ArchivedChatStatusUpdated {
        uin: String,
        activation_gen: u64,
        enabled: bool,
        previous: bool,
        op_seq: u64,
        error: Option<String>,
    },
    /// Server-synced archived conversation list snapshot (`/api/archivedchat/list`).
    ArchivedChatListSynced {
        uin: String,
        activation_gen: u64,
        items: Option<Vec<crate::chat::ArchivedChatItem>>,
        version: i64,
    },
    /// Completion event for moving a conversation between "Ưu tiên" and "Khác".
    ArchivedThreadUpdated {
        uin: String,
        activation_gen: u64,
        thread_id: String,
        is_group: bool,
        archived: bool,
        previous_archived: bool,
        op_seq: u64,
        version: i64,
        synced_snapshot: Option<(Vec<crate::chat::ArchivedChatItem>, i64)>,
        error: Option<String>,
    },
    PhoneSyncProgress {
        uin: String,
        progress: f32,
        status: String,
    },
    PhoneSyncFinished {
        uin: String,
        threads: Vec<Thread>,
        protocol: crate::history_sync::PhoneSyncProtocol,
        added: usize,
        phone_added: usize,
        cloud_added: usize,
        active_threads: usize,
        conversations_discovered: usize,
        cancelled: bool,
        failure_reason: Option<crate::sync_state::SyncFailureReason>,
        error: Option<String>,
        /// Why the phone (Sync V2) step could not start, captured by the worker for this run.
        phone_error: Option<String>,
        warnings: Vec<String>,
    },
    /// Result of pinning/unpinning a single chat message through the group-board API.
    MessagePinResult {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        msg_id: String,
        pin: bool,
        topic_id: String,
        error: Option<String>,
        /// Number of the board call this answers (see [`crate::pin_pending::PinTracker`]).
        seq: u64,
    },
    /// Detail of one group poll, or why it could not be read.
    PollDetailLoaded {
        origin: crate::account_manager::AccountStamp,
        poll_id: String,
        result: Result<crate::poll::PollDetail, String>,
    },
    /// Outcome of `WorkerCmd::VotePoll`: the reply's options, or the error.
    PollVoted {
        origin: crate::account_manager::AccountStamp,
        poll_id: String,
        result: Result<Vec<crate::poll::PollOption>, String>,
    },
    /// Server-side pinned board items for one conversation.
    BoardPinsUpdated {
        thread_id: String,
        topics: Vec<crate::chat::BoardTopic>,
        error: Option<String>,
    },
    ProxyUpdated(Result<Option<String>, String>),
    /// A restored backup file was saved; `result` is `(file_name, full_path)`.
    FileDownloaded {
        url: String,
        result: Result<(String, String), String>,
    },
    /// The "save as" dialog for the attachment at `url` closed.
    SaveTargetPicked {
        origin: crate::account_manager::AccountStamp,
        url: String,
        pick: FolderPick,
        /// The picked path already existed (the dialog asked before replacing it).
        replace: bool,
    },
    /// Answer to `WorkerCmd::CopyImageToClipboard`.
    ImageCopied(Result<(), String>),
    /// An attachment download for account `origin` started; `id` cancels it with
    /// `WorkerCmd::CancelDownload`.
    DownloadStarted {
        id: u64,
        origin: crate::account_manager::AccountStamp,
        file_name: String,
        /// Attachment URL, so the saved path can be remembered for "Mở thư mục".
        url: String,
    },
    /// Bytes received so far of download `id`; `total` when the server sent a length.
    DownloadProgress {
        id: u64,
        origin: crate::account_manager::AccountStamp,
        received: u64,
        total: Option<u64>,
    },
    /// Download `id` ended: `result` is `(file_name, full_path)` or the error, `None` when the
    /// task was dropped before it finished.
    DownloadFinished {
        id: u64,
        origin: crate::account_manager::AccountStamp,
        result: Option<Result<(String, String), String>>,
    },
    /// Answer to `WorkerCmd::SaveMedia`; `result` is `(file_name, full_path)`.
    MediaSaved {
        url: String,
        result: Result<(String, String), String>,
    },
    /// Decoded preview texture + original image payload + OS printer list for print dialog.
    PrintImageReady {
        request_id: u64,
        printers: Vec<crate::image_print::PrinterInfo>,
        image_bytes: std::sync::Arc<Vec<u8>>,
        image_dims: (u32, u32),
        preview: egui::ColorImage,
    },
    /// Failed to fetch/decode image for printing; still surfaces detected OS printers.
    PrintImageFailed {
        request_id: u64,
        printers: Vec<crate::image_print::PrinterInfo>,
        error: String,
    },
    /// Completion of `WorkerCmd::ExecuteImagePrint`.
    ImagePrintFinished {
        request_id: u64,
        result: Result<String, String>,
    },
    /// Completion of `WorkerCmd::ExportPrintPagePng`; `result` is `(file_name, full_path)`.
    PrintPageExported {
        request_id: u64,
        result: Result<(String, String), String>,
    },
    /// Worker đã tải + trích text xem trước tài liệu (session-only).
    DocPreviewReady {
        msg_id: String,
        text: String,
        thumb: Option<egui::ColorImage>,
        pages_png: Vec<Box<[u8]>>,
    },
    /// Worker báo lỗi xem trước tài liệu (quá lớn / định dạng cũ / lỗi mạng).
    DocPreviewFailed {
        msg_id: String,
        err: String,
    },
    LoggedOut,
    HistoryReachedStart {
        thread_id: String,
        account_uin: String,
    },
    /// Every stored message of a 1-1 thread was delivered; nothing older is on this machine.
    HistoryLocalEnd {
        thread_id: String,
        account_uin: String,
    },
    /// Worker finished a `LoadGroupHistory` request; `completed` is false on retryable error/drop.
    HistoryLoadFinished {
        thread_id: String,
        account_uin: String,
        completed: bool,
    },
    /// Account-scoped status bar update emitted by history loading tasks.
    HistoryStatusUpdate {
        text: String,
        account_uin: String,
    },
    /// An account that is signed in but not shown received new messages.
    BackgroundAccountActivity(crate::background_accounts::BackgroundActivity),
    AccountSwitched {
        uin: String,
        epoch: u64,
        name: String,
        avatar: Option<String>,
        send2me_id: String,
        threads: Vec<Thread>,
        /// The switch this answers, from [`crate::account_bind::raise_switch`].
        seq: u64,
    },
    /// The switch did not happen; `current` is the activation the worker still holds.
    AccountSwitchFailed {
        message: String,
        current: crate::account_manager::AccountStamp,
    },
    /// Worker thread đã nạp xong note + watch của 1 nhóm (DB off UI thread).
    /// `note: None` = DB lỗi → disable editor, hiện retry.
    GroupNoteLoaded {
        thread_id: String,
        uin: String,
        note: Option<String>,
        watch: Vec<String>,
        error: Option<String>,
    },
    /// Kết quả auto-save note (debounce) từ worker thread.
    GroupNoteSaved {
        thread_id: String,
        saved_at_label: String,
        error: Option<String>,
    },
    /// Background read of a group's "LLM may read images/files" flag finished.
    PrivacyFlagLoaded {
        stamp: crate::account_manager::AccountStamp,
        thread_id: String,
        seq: u64,
        result: Result<bool, String>,
    },
    /// Background write of a group's "LLM may read images/files" flag finished.
    PrivacyFlagSaved {
        stamp: crate::account_manager::AccountStamp,
        thread_id: String,
        seq: u64,
        result: Result<(), String>,
    },
    /// Worker thread đã tính xong stats nhóm (DB + RAM snapshot).
    GroupStatsReady {
        thread_id: String,
        uin: String,
        stats: crate::group_stats::GroupStats,
    },
    /// 1..n reminder tới giờ (worker tick claim) → toast + click nhảy tới tin (WaveA1).
    /// Message reminders of `origin` claimed for display; acknowledged once shown.
    ReminderDue {
        origin: crate::account_manager::AccountStamp,
        items: Vec<crate::store::ReminderItem>,
    },
    /// Danh sách reminder thay đổi (thêm/xoá) → refresh modal (WaveA1).

    ReminderListUpdated,
    /// Script per-thread chạy xong → toast output (worker tick / on_message / chạy thử).
    ScriptToast { thread_id: String, message: String },
    /// Kết quả rời nhóm gửi từ worker thread
    GroupLeft {
        uin: String,
        activation_gen: u64,
        group_id: String,
        success: bool,
        error: Option<String>,
    },
    /// Result of adding people to a group.
    GroupInviteDone {
        uin: String,
        activation_gen: u64,
        group_id: String,
        result: Result<crate::group_invite::InviteOutcome, String>,
    },
    /// Log script của thread đang mở thay đổi → drawer Scripts refresh.
    ScriptLogsUpdated { thread_id: String },
    /// Kết quả tóm tắt nhóm chạy off-UI-thread (`INV-3`).
    GroupSummaryReady { message: String },
    /// Danh sách script của thread đã nạp từ SQLite off-UI-thread (`INV-3`).
    ThreadScriptsLoaded {
        thread_id: String,
        scripts: Vec<crate::thread_script::ThreadScript>,
        logs: Vec<crate::thread_script::ScriptLog>,
    },
    /// Kết quả lưu / xoá / bật-tắt script trong SQLite off-UI-thread (`INV-3`).
    ThreadScriptSaved {
        thread_id: String,
        close_editor: bool,
        ok: bool,
        toast: Option<String>,
        logs: Option<Vec<crate::thread_script::ScriptLog>>,
    },
    /// Kết quả chạy thử script Rhai off-UI-thread (`INV-3`).
    /// SQLite results of a thread-list message search.
    /// One batch of the in-chat search over stored history (wave 4c.3); `None` on failure.
    InChatDbSearchDone {
        request: crate::in_chat_db_search::DbSearchRequest,
        batch: Option<crate::in_chat_db_search::ScanBatch>,
    },
    MessageSearchDone {
        uin: String,
        query: String,
        /// `Err` when SQLite could not be read.
        hits: Result<Vec<crate::message_search::DbHit>, String>,
    },
    /// A display read queued by `request_store_read`, back from the store writer.
    StoreReadDone {
        origin: crate::account_manager::AccountStamp,
        kind: crate::store_reads::StoreReadKind,
        result: Result<crate::store_reads::StoreRead, String>,
    },
    /// A write queued by `request_store_write`, back from the store writer.
    StoreWriteDone {
        origin: crate::account_manager::AccountStamp,
        kind: crate::store_writes::StoreWriteKind,
        result: Result<crate::store_writes::StoreWritten, String>,
    },
    /// A read or folder change of the Cloud library, back from the store writer.
    CloudLibrary {
        origin: crate::account_manager::AccountStamp,
        event: cloud_library::CloudLibraryEvent,
    },
    /// The imported address book was read, or an import ended.
    PhoneBook {
        origin: crate::account_manager::AccountStamp,
        event: crate::contact_book::PhoneBookEvent,
    },
    /// A personal-note write queued by `queue_note_job`, back from the store writer.
    NoteJobDone {
        origin: crate::account_manager::AccountStamp,
        done: crate::note_jobs::NoteJobDone,
    },
    /// Saved-account list read off the UI thread for [`crate::saved_accounts_cache`].
    SavedAccountsLoaded {
        ticket: crate::saved_accounts_cache::LoadTicket,
        list: Vec<crate::account_manager::AccountProfile>,
    },
    /// New messages of threads that have a message script, found by the store writer.
    MessageScriptsDue {
        epoch: u64,
        uin: String,
        pending: Vec<(String, Vec<ChatMessage>)>,
    },
    ThreadScriptRunResult {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        output: String,
        outbox: Vec<crate::thread_script::OutboxMsg>,
        toasts: Vec<String>,
        is_group: bool,
        logs: Vec<crate::thread_script::ScriptLog>,
    },
    /// Worker detected an OS sleep/hibernate wall-clock jump exceeding the threshold.
    SystemWakeDetected { jump_secs: i64 },
    /// Periodic 5-second watchdog heartbeat emitted only when idle auto-lock is active.
    LockWatchdogTick,
    /// Worker completed credential wipe and session teardown after forgot-passcode sign-out.
    ForgotLockSignedOut,
}

/// Returns `(has_error, has_warning)` from the latest completed phone sync report.
pub fn sync_report_has_issue(report: Option<&crate::history_sync::PhoneSyncReport>) -> (bool, bool) {
    match report {
        Some(rep) if rep.failure_reason.is_some() || rep.error.is_some() => (true, false),
        Some(rep) if !rep.warnings.is_empty() => (false, true),
        _ => (false, false),
    }
}

/// Builds a concise, live hover tooltip for the sidebar Sync Center button.
pub fn sync_sidebar_tooltip(
    phone_busy: bool,
    history_busy: bool,
    phone_progress: f32,
    phone_status: &str,
    snapshot: Option<&crate::sync_state::SyncProgressSnapshot>,
    report: Option<&crate::history_sync::PhoneSyncReport>,
) -> String {
    if phone_busy {
        let safe_prog = clamp_progress_fraction(phone_progress);
        let pct = (safe_prog * 100.0).round() as u32;
        if let Some(snap) = snapshot {
            let batches = match snap.total_batches {
                Some(total) if total > 0 => format!("Gói {}/{}", snap.received_batches, total),
                _ if snap.received_batches > 0 => format!("{} gói", snap.received_batches),
                _ => "Đang chờ gói".to_string(),
            };
            let state = match &snap.step {
                crate::sync_state::SyncSessionStep::WaitingConfirm => {
                    "Đang chờ xác nhận trên điện thoại"
                }
                crate::sync_state::SyncSessionStep::Preparing => {
                    "Điện thoại đang chuẩn bị dữ liệu"
                }
                crate::sync_state::SyncSessionStep::ReceivingBackup => "Đang nhận dữ liệu",
                crate::sync_state::SyncSessionStep::Fulfilled => "Đang lưu vào cơ sở dữ liệu",
                crate::sync_state::SyncSessionStep::FallbackV1 => "Đang dùng Sync V1 dự phòng",
                _ => "Đang đồng bộ từ điện thoại",
            };
            if snap.imported_messages > 0 {
                return format!(
                    "Trung tâm đồng bộ · {pct}% · {state} ({batches} · +{} tin)",
                    snap.imported_messages
                );
            }
            return format!("Trung tâm đồng bộ · {pct}% · {state} ({batches})");
        }
        if !phone_status.trim().is_empty() {
            return format!("Trung tâm đồng bộ · {pct}% · {}", phone_status.trim());
        }
        return format!("Trung tâm đồng bộ · Đang đồng bộ điện thoại ({pct}%)");
    }
    if history_busy {
        return "Trung tâm đồng bộ · Đang đồng bộ lịch sử Nhóm & Cloud…".to_string();
    }
    let (has_err, has_warn) = sync_report_has_issue(report);
    if !phone_status.trim().is_empty() {
        let prefix = if has_err {
            "Đồng bộ gần nhất gặp lỗi"
        } else if has_warn {
            "Đồng bộ gần nhất có cảnh báo"
        } else {
            "Trung tâm đồng bộ"
        };
        return format!("{prefix} · {} (Bấm để mở)", phone_status.trim());
    }
    "Trung tâm đồng bộ (Điện thoại, Nhóm & Cloud)".to_string()
}

/// Maps a typed [`crate::sync_state::SyncFailureReason`] to a concise Vietnamese diagnostic string.
pub fn sync_failure_reason_label(reason: &crate::sync_state::SyncFailureReason) -> String {
    use crate::sync_state::SyncFailureReason;
    match reason {
        SyncFailureReason::ConnectTimeout => {
            "Hết thời gian chờ điện thoại kết nối và xác nhận yêu cầu đồng bộ.".to_string()
        }
        SyncFailureReason::BatchTimeout => {
            "Hết thời gian chờ điện thoại gửi gói dữ liệu đồng bộ.".to_string()
        }
        SyncFailureReason::WakeupTimeout => {
            "Hết thời gian chờ điện thoại thức dậy và tiếp tục đồng bộ.".to_string()
        }
        SyncFailureReason::SessionRecordTimeout => {
            "Hết thời gian chờ khóa phiên giải mã từ điện thoại.".to_string()
        }
        SyncFailureReason::UserRejected => {
            "Điện thoại đã từ chối yêu cầu đồng bộ.".to_string()
        }
        SyncFailureReason::UserCancelled => {
            "Người dùng đã hủy yêu cầu đồng bộ.".to_string()
        }
        SyncFailureReason::MobileBusy => {
            "Điện thoại đang bận đồng bộ hoặc khôi phục dữ liệu.".to_string()
        }
        SyncFailureReason::MobileLowStorage => {
            "Điện thoại không đủ dung lượng trống để chuẩn bị dữ liệu đồng bộ.".to_string()
        }
        SyncFailureReason::MobileLogout => {
            "Zalo trên điện thoại đã đăng xuất.".to_string()
        }
        SyncFailureReason::SocketClosed => {
            "Kết nối WebSocket bị ngắt trong quá trình đồng bộ.".to_string()
        }
        SyncFailureReason::ProtocolError(code) => {
            format!("Lỗi giao thức đồng bộ từ máy chủ Zalo (mã {code}).")
        }
        SyncFailureReason::CryptoError => {
            "Lỗi giải mã hoặc xác thực gói dữ liệu đồng bộ.".to_string()
        }
    }
}

/// Formats an accurate Vietnamese completion summary for a finished phone sync run.
pub fn phone_sync_completion_message(
    report: &crate::history_sync::PhoneSyncReport,
    cancelled: bool,
    phone_error: Option<&str>,
) -> String {
    use crate::history_sync::PhoneSyncProtocol;
    use crate::sync_state::SyncFailureReason;

    let discover_note = if report.conversations_discovered > 0 {
        format!(", phát hiện {} hội thoại", report.conversations_discovered)
    } else {
        String::new()
    };
    let warning_note = report
        .warnings
        .first()
        .map(|first| {
            format!(
                " · {} cảnh báo (vd. {})",
                report.warnings.len(),
                crate::history_sync::sanitize_sync_warning(first)
            )
        })
        .unwrap_or_default();

    if cancelled || matches!(report.failure_reason, Some(SyncFailureReason::UserCancelled)) {
        if report.phone_added > 0 || report.cloud_added > 0 || report.added > 0 {
            let mut parts = Vec::new();
            if report.phone_added > 0 {
                parts.push(format!("{} tin từ điện thoại", report.phone_added));
            }
            if report.cloud_added > 0 {
                parts.push(format!("{} tin từ Cloud/Nhóm", report.cloud_added));
            }
            if parts.is_empty() {
                parts.push(format!("{} tin mới", report.added));
            }
            return format!(
                "Đã dừng đồng bộ (đã lưu {}; {} hội thoại{discover_note}).{warning_note}",
                parts.join(" và "),
                report.active_threads
            );
        }
        return "Đã hủy đồng bộ tin nhắn từ điện thoại.".to_string();
    }

    if let Some(reason) = report.failure_reason.as_ref() {
        let reason_text = sync_failure_reason_label(reason);
        if report.phone_added > 0 || report.cloud_added > 0 || report.added > 0 {
            let mut parts = Vec::new();
            if report.phone_added > 0 {
                parts.push(format!("{} tin từ điện thoại", report.phone_added));
            }
            if report.cloud_added > 0 {
                parts.push(format!("{} tin từ Cloud/Nhóm", report.cloud_added));
            }
            if parts.is_empty() {
                parts.push(format!("{} tin mới", report.added));
            }
            return format!(
                "⚠️ Đồng bộ chưa hoàn tất ({reason_text}) Đã lưu {} ({} hội thoại{discover_note}).{warning_note}",
                parts.join(" và "),
                report.active_threads
            );
        }
        return format!("⚠️ Đồng bộ điện thoại không thành công: {reason_text}{warning_note}");
    }

    match report.protocol {
        PhoneSyncProtocol::V2 | PhoneSyncProtocol::V1 => {
            let proto_label = match report.protocol {
                PhoneSyncProtocol::V2 => "Sync V2",
                PhoneSyncProtocol::V1 => "Sync V1",
                PhoneSyncProtocol::CloudOnly => "Cloud/Nhóm",
            };
            let prefix = if !report.warnings.is_empty() {
                "Đồng bộ chưa đầy đủ"
            } else {
                "Đã hoàn tất đồng bộ"
            };
            if report.phone_added > 0 {
                if report.cloud_added > 0 {
                    format!(
                        "{prefix} ({proto_label}): {} tin mới từ điện thoại và {} tin từ Cloud/Nhóm ({} hội thoại{discover_note}).{warning_note}",
                        report.phone_added, report.cloud_added, report.active_threads
                    )
                } else {
                    format!(
                        "{prefix} ({proto_label}): {} tin mới từ điện thoại ({} hội thoại{discover_note}).{warning_note}",
                        report.phone_added, report.active_threads
                    )
                }
            } else if report.cloud_added > 0 {
                format!(
                    "{prefix} ({proto_label}): điện thoại đã xác nhận, không có tin mới (đã cập nhật mới nhất) · {} tin mới từ Cloud/Nhóm ({} hội thoại{discover_note}).{warning_note}",
                    report.cloud_added, report.active_threads
                )
            } else {
                format!(
                    "{prefix} ({proto_label}): điện thoại đã xác nhận, không có tin nhắn mới (dữ liệu đã cập nhật mới nhất, {} hội thoại{discover_note}).{warning_note}",
                    report.active_threads
                )
            }
        }
        PhoneSyncProtocol::CloudOnly => {
            let err_detail = report.error.as_deref().or(phone_error);
            let cloud_count = report.cloud_added.max(report.added);
            if let Some(err) = err_detail {
                if cloud_count > 0 {
                    let prefix = if !report.warnings.is_empty() {
                        "Đồng bộ chưa đầy đủ"
                    } else {
                        "Đã hoàn tất Cloud/Nhóm"
                    };
                    format!(
                        "{prefix}: {cloud_count} tin mới từ Cloud/Nhóm ({} hội thoại{discover_note}). Không đồng bộ được từ điện thoại: {err}{warning_note}",
                        report.active_threads
                    )
                } else {
                    format!("⚠️ Đồng bộ thất bại: {err}{warning_note}")
                }
            } else {
                let prefix = if !report.warnings.is_empty() {
                    "Đồng bộ chưa đầy đủ"
                } else {
                    "Đã hoàn tất"
                };
                format!(
                    "{prefix} đồng bộ Cloud/Nhóm: {cloud_count} tin mới ({} hội thoại{discover_note}).{warning_note}",
                    report.active_threads
                )
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_title: String,
    pub release_notes: String,
    pub html_url: String,
    pub download_url: Option<String>,
    pub asset_name: Option<String>,
    pub asset_size: u64,
    pub expected_sha256: Option<String>,
    pub published_at: String,
}

/// Compare semantic versions (`"v0.0.2"` > `"0.0.1"`).
pub(crate) fn default_quick_reply_items() -> Vec<String> {
    vec![
        "Anh/em đang bận chút, lát gọi lại nhé!".into(),
        "Đang trong cuộc họp, nhắn tin giúp mình nhé.".into(),
        "Hiện không tiện nghe máy, có việc gì gấp không ạ?".into(),
        "Đang ngoài đường ồn quá, lát về mình gọi lại nha.".into(),
    ]
}

/// Compare semantic versions (`"v0.0.2"` > `"0.0.1"`).
pub fn is_newer_semver(remote: &str, current: &str) -> bool {
    crate::updater::is_newer_semver(remote, current)
}

/// Query GitHub Releases API (`/repos/nbzezo/1807zalo/releases/latest`) for updates.
pub async fn check_github_release_cli() -> Result<UpdateCheckResult, String> {
    worker::fetch_github_latest_release(AppSettings::read_receive_beta_from_disk()).await
}

#[derive(Debug, Clone)]
struct ActiveCallOverlay {
    partner_id: String,
    partner_name: String,
    is_video: bool,
    is_group: bool,
    state_label: String,
    started_at: std::time::Instant,
    mic_muted: bool,
    cam_enabled: bool,
    is_incoming_ringing: bool,
    error_code: Option<i64>,
    error_reason: Option<String>,
    speaker_view: bool,
    pinned_tile_idx: usize,
    call_page: usize,
    members_popover_open: bool,
    invite_search_query: String,
    quick_reply_popover_open: bool,
}

impl ActiveCallOverlay {
    /// Creates an active call overlay state with consistent defaults across call entry points.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        partner_id: String,
        partner_name: String,
        is_video: bool,
        is_group: bool,
        state_label: String,
        cam_enabled: bool,
        is_incoming_ringing: bool,
    ) -> Self {
        Self {
            partner_id,
            partner_name,
            is_video,
            is_group,
            state_label,
            started_at: std::time::Instant::now(),
            mic_muted: false,
            cam_enabled,
            is_incoming_ringing,
            error_code: None,
            error_reason: None,
            speaker_view: false,
            pinned_tile_idx: 0,
            call_page: 0,
            members_popover_open: false,
            invite_search_query: String::new(),
            quick_reply_popover_open: false,
        }
    }
}

#[derive(Debug, Clone)]
struct ImageViewerModal {
    tex_key: String,
    hd_tex_key: Option<String>,
    full_url: String,
    title: String,
    sender: String,
    time: String,
    zoom: f32,
    pan: Vec2,
    /// Every photo of the open conversation, oldest first, for prev/next browsing.
    /// Filled lazily by the viewer on its first frame (empty = not built yet).
    gallery: Vec<GalleryPhoto>,
    /// Position of the shown photo in `gallery`.
    gallery_index: usize,
}

struct ImagePrintModal {
    request_id: u64,
    needs_focus: bool,
    url: String,
    fallback_url: Option<String>,
    title: String,
    loading: bool,
    printing: bool,
    exporting: bool,
    show_margin_guide: bool,
    show_advanced: bool,
    error: Option<String>,
    printers: Vec<crate::image_print::PrinterInfo>,
    options: crate::image_print::PrintOptions,
    image_bytes: Option<std::sync::Arc<Vec<u8>>>,
    image_dims: Option<(u32, u32)>,
    preview_source: Option<std::sync::Arc<egui::ColorImage>>,
    preview_key: Option<(u8, bool, bool, crate::image_print::PrintColorMode)>,
    preview_tex: Option<TextureHandle>,
}

/// One photo the image viewer can step to.
#[derive(Debug, Clone)]
struct GalleryPhoto {
    tex_key: String,
    thumb_url: String,
    full_url: String,
    title: String,
    sender: String,
    time: String,
}

#[derive(Debug, Clone)]
struct MapViewerModal {
    /// Target pin latitude.
    lat: f64,
    /// Target pin longitude.
    lon: f64,
    /// Current viewport center latitude (changes when panning).
    center_lat: f64,
    /// Current viewport center longitude (changes when panning).
    center_lon: f64,
    /// Current Slippy Map zoom level (`3..=18`).
    zoom: u8,
    /// Visual drag offset while panning before releasing the pointer.
    drag_offset: Vec2,
    title: Option<String>,
    address: Option<String>,
    sender: String,
    time: String,
}

#[derive(Debug, Clone)]
pub(crate) struct VideoPlayerModal {
    pub url: String,
    pub title: String,
    pub sender: String,
    pub time: String,
    pub thumb_key: Option<String>,
    pub is_downloaded: bool,
    pub is_downloading: bool,
    pub play_on_download: bool,
    pub cached_path: Option<std::path::PathBuf>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FeedModalTab {
    Profile,
    Avatars,
    Packet50001,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContactsSubTab {
    Friends,
    Groups,
    FriendRequests,
    GroupInvites,
    PhoneBook,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    General,
    Account,
    Privacy,
    Sync,
    Backup,
    DataStorage,
    Appearance,
    Notifications,
    Messages,
    Utilities,
    Update,
}
fn settings_default_true() -> bool {
    true
}

/// Rule lọc của 1 Chat Folder (WaveA3, Telegram-style).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct ChatFolder {
    /// Tên hiển thị (duy nhất, trim).
    pub name: String,
    /// Legacy label names, read only during account migration.
    pub labels: Vec<String>,
    /// Chỉ thread 1-1 (cá nhân).
    pub only_direct: bool,
    /// Chỉ nhóm.
    pub only_groups: bool,
    /// Chỉ thread có tin chưa đọc.
    pub only_unread: bool,
    /// Gán tay theo thread id (chuột phải → thêm/bỏ).
    pub thread_ids: Vec<String>,
}


/// Tin đang sửa (WaveA3): editor mở với text cũ; Enter = recall cũ + gửi mới.
#[derive(Debug, Clone)]
pub(crate) struct EditingMessage {
    pub thread_id: String,
    pub is_group: bool,
    pub msg_id: String,
    pub msg_ts: i64,
    pub old_text: String,
    pub draft: String,
    /// Tags of `draft`, put back with it.
    pub draft_tags: Vec<mention_draft::Tag>,
}
/// Display mode for the floating notification bubble near the system tray.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TrayBubbleMode {
    /// Rich corner chat bubble with sender name, message preview, and quick reply.
    #[default]
    Full,
    /// Compact single-line count notice ("Có n tin nhắn mới") without message content.
    Simple,
    /// Disable the tray notification bubble completely so it never overlaps other windows.
    Off,
}

impl TrayBubbleMode {
    /// Vietnamese option title shown in the Notifications settings panel.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Full => "Bong bóng chat đầy đủ",
            Self::Simple => "Thông báo đơn giản (Có n tin nhắn mới)",
            Self::Off => "Tắt bong bóng ở khay hệ thống",
        }
    }

    /// Vietnamese description explaining how the mode behaves.
    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::Full => {
                "Hiển thị bong bóng xem trước người gửi, nội dung tin nhắn và trả lời nhanh"
            }
            Self::Simple => {
                "Chỉ hiển thị thông báo gọn nhẹ dạng \"Có n tin nhắn mới\", ẩn nội dung tin nhắn"
            }
            Self::Off => {
                "Không hiển thị bong bóng nổi ở khay hệ thống để tránh đè lên các màn hình khác"
            }
        }
    }
}

/// Format the simple count-only tray notification text ("Có n tin nhắn mới").
pub(crate) fn format_simple_tray_notification(unread_total: usize) -> String {
    let count = unread_total.max(1);
    format!("Có {count} tin nhắn mới")
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct AppSettings {
    show_all_contacts: bool,
    /// "Ưu tiên tên danh bạ": show the imported name first instead of the Zalo name.
    prefer_phone_book_names: bool,
    language: String,
    close_to_tray: bool,
    remember_login: bool,
    download_dir: String,
    /// Folder last picked in the "save as" dialog of a received file.
    last_save_dir: String,
    #[serde(default)]
    pub(crate) storage_root: String,
    /// Mã ngôn ngữ đích cho dịch tin nhắn (vi/en/zh/ja/ko...). Mặc định vi.
    translate_target: String,
    show_birthday: String,
    show_online_status: bool,
    show_seen_status: bool,
    allow_message_from: String,
    block_typing: bool,
    block_delivered: bool,
    block_seen: bool,
    allow_call_from: String,
    allow_search_by_phone: bool,
    friend_src_qr: bool,
    friend_src_group: bool,
    friend_src_card: bool,
    pub(crate) theme_mode: String, // "light" | "dark" | "system"
    pub(crate) use_avatar_as_wallpaper: bool,
    pub(crate) font_family: String,
    /// One-time move of the old bundled-font default to the system font (see `appearance`).
    #[serde(default)]
    pub(crate) font_default_migrated: bool,
    #[serde(default)]
    pub(crate) conversation_density: ConversationDensity,
    pub(crate) font_scale: f32,
    #[serde(default = "default_scroll_speed")]
    pub(crate) scroll_speed: f32,
    #[serde(default = "default_trackpad_scroll_speed")]
    pub(crate) trackpad_scroll_speed: f32,
    #[serde(default = "settings_default_true")]
    pub(crate) animations_enabled: bool,
    #[serde(default = "settings_default_animation_speed")]
    pub(crate) animation_speed: f32,
    pub(crate) custom_primary_color: Option<String>,
    pub(crate) custom_accent_color: Option<String>,
    pub(crate) custom_bubble_out_bg: Option<String>,
    pub(crate) custom_bubble_in_bg: Option<String>,
    enable_notifications: bool,
    play_notification_sound: bool,
    /// Load link previews from sites outside Zalo without a click.
    #[serde(default = "settings_default_true")]
    auto_load_external_previews: bool,
    #[serde(default)]
    pub(crate) tray_bubble_mode: TrayBubbleMode,
    quick_messages_enabled: bool,
    quick_reply_enabled: bool,
    quick_reply_items: Vec<String>,
    #[serde(skip)]
    quick_reply_draft: String,
    hidden_chat_pin_enabled: bool,
    #[serde(default)]
    pub(super) hidden_chat_pin_salt: String,
    #[serde(default)]
    pub(super) hidden_chat_pin_hash: String,
    split_priority_inbox: bool,
    #[serde(default)]
    split_priority_inbox_by_uin: HashMap<String, bool>,
    #[serde(default)]
    feed_enabled_by_uin: HashMap<String, bool>,
    excel_paste_mode: String, // "image" | "text" | "ask"
    #[serde(default = "settings_default_true")]
    render_markdown: bool,
    /// Draw only chat rows near the viewport (wave 4b); off draws every row of the window.
    #[serde(default = "settings_default_true")]
    pub(crate) cull_chat_rows: bool,
    #[serde(default = "settings_default_true")]
    zalo_single_star_bold: bool,
    double_click_to_reply: bool,
    show_typing_indicator: bool,
    send_message_key: String, // "enter" | "cmd_enter"
    suggest_stickers_while_typing: bool,
    suggest_mentions: bool,
    enable_gif_search: bool,
    enable_sticker_keyword_search: bool,
    selected_mic_device: String,
    selected_camera_device: String,
    mic_gain_percent: u32,
    /// Remove the speaker's echo from the microphone during calls.
    #[serde(default)]
    echo_cancellation: bool,
    /// Record every call to an MP3 file under the account's media folder.
    #[serde(default)]
    auto_record_calls: bool,
    // 8. Quản lý hội thoại (Context menu: Ghim, Phân loại, Tắt thông báo, Ẩn)
    pinned_threads: Vec<String>,
    muted_threads: HashMap<String, i64>,
    hidden_threads: HashSet<String>,
    /// Nhãn phân loại thread (WaveA3 gán tay chuột phải). Sibling đang dùng nhưng thiếu khai báo.
    #[serde(default)]
    thread_labels: HashMap<String, String>,
    #[serde(default)]
    chat_folders: Vec<ChatFolder>,
    /// Folder đang active ("" = Tất cả). Lưu cùng settings.
    #[serde(default)]
    active_chat_folder: String,
    #[serde(default)]
    pinned_threads_by_uin: HashMap<String, Vec<String>>,
    #[serde(default)]
    muted_threads_by_uin: HashMap<String, HashMap<String, i64>>,
    #[serde(default)]
    hidden_threads_by_uin: HashMap<String, HashSet<String>>,
    #[serde(default)]
    thread_labels_by_uin: HashMap<String, HashMap<String, String>>,
    #[serde(default)]
    chat_folders_by_uin: HashMap<String, Vec<ChatFolder>>,
    #[serde(default)]
    active_chat_folder_by_uin: HashMap<String, String>,
    auto_check_updates: bool,
    #[serde(default)]
    receive_beta_updates: bool,
    /// "Tự động cập nhật": download a new version in the background before asking.
    #[serde(default = "settings_default_true")]
    auto_download_updates: bool,
    skipped_update_version: String,
    #[serde(default)]
    release_notes_cache: Vec<crate::release_notes::CachedRelease>,
    /// Column widths of the task table per account, by `TaskColumn::index`; an account with
    /// none keeps the defaults.
    pub(crate) task_column_widths_by_uin: HashMap<String, Vec<u16>>,
    #[serde(default)]
    viewed_release_versions: HashSet<String>,
    proxy_url: String,
    multi_profile_name: String,
    /// LLM endpoint (OpenAI-compatible). Trống = resolve từ opencode.json / Ollama local.
    #[serde(default)]
    llm_base_url: String,
    #[serde(default)]
    llm_api_key: String,
    #[serde(default)]
    llm_model: String,
    #[serde(default)]
    pub(crate) print_options: crate::image_print::PrintOptions,
    info_drawer_open: bool,
    /// The Cloud conversation shows as folders ("Kho") instead of messages.
    cloud_library_view: bool,
    /// User collapsed the labeled source list into the icon rail (wide windows only).
    nav_collapsed: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        let default_dl = std::env::var("USERPROFILE")
            .ok()
            .map(|p| format!(r"{p}\Downloads\Zalo Received Files"))
            .or_else(|| {
                std::env::var("HOME")
                    .ok()
                    .map(|h| format!("{h}/Downloads/Zalo Received Files"))
            })
            .unwrap_or_else(|| "Downloads/Zalo Received Files".into());
        Self {
            show_all_contacts: false,
            prefer_phone_book_names: false,
            language: "Tiếng Việt".into(),
            close_to_tray: true,
            remember_login: true,
            download_dir: default_dl,
            last_save_dir: String::new(),
            storage_root: String::new(),
            translate_target: "vi".into(),
            show_birthday: "Không hiện".into(),
            show_online_status: true,
            show_seen_status: true,
            block_typing: false,
            block_delivered: false,
            block_seen: false,
            allow_message_from: "Tất cả mọi người".into(),
            allow_call_from: "Bạn bè và người lạ từng liên hệ".into(),
            allow_search_by_phone: true,
            friend_src_qr: true,
            friend_src_group: true,
            friend_src_card: true,
            theme_mode: "dark".into(),
            use_avatar_as_wallpaper: false,
            font_family: DEFAULT_FONT_CHOICE.into(),
            font_default_migrated: true,
            conversation_density: ConversationDensity::Standard,
            font_scale: 1.0,
            scroll_speed: default_scroll_speed(),
            trackpad_scroll_speed: default_trackpad_scroll_speed(),
            animations_enabled: true,
            animation_speed: 1.0,
            custom_primary_color: None,
            custom_accent_color: None,
            custom_bubble_out_bg: None,
            custom_bubble_in_bg: None,
            enable_notifications: true,
            play_notification_sound: true,
            auto_load_external_previews: true,
            tray_bubble_mode: TrayBubbleMode::Full,
            quick_messages_enabled: true,
            quick_reply_enabled: true,
            quick_reply_items: default_quick_reply_items(),
            quick_reply_draft: String::new(),
            hidden_chat_pin_enabled: false,
            hidden_chat_pin_salt: String::new(),
            hidden_chat_pin_hash: String::new(),
            split_priority_inbox: false,
            split_priority_inbox_by_uin: HashMap::new(),
            feed_enabled_by_uin: HashMap::new(),
            excel_paste_mode: "ask".into(),
            render_markdown: true,
            cull_chat_rows: true,
            zalo_single_star_bold: true,
            double_click_to_reply: true,
            show_typing_indicator: true,
            send_message_key: "enter".into(),
            suggest_stickers_while_typing: true,
            suggest_mentions: true,
            enable_gif_search: true,
            enable_sticker_keyword_search: true,
            selected_mic_device: String::new(),
            selected_camera_device: String::new(),
            mic_gain_percent: 100,
            echo_cancellation: false,
            auto_record_calls: false,
            pinned_threads: Vec::new(),
            muted_threads: HashMap::new(),
            hidden_threads: HashSet::new(),
            thread_labels: HashMap::new(),
            chat_folders: Vec::new(),
            active_chat_folder: String::new(),
            pinned_threads_by_uin: HashMap::new(),
            muted_threads_by_uin: HashMap::new(),
            hidden_threads_by_uin: HashMap::new(),
            thread_labels_by_uin: HashMap::new(),
            chat_folders_by_uin: HashMap::new(),
            active_chat_folder_by_uin: HashMap::new(),
            auto_check_updates: true,
            receive_beta_updates: false,
            auto_download_updates: true,
            skipped_update_version: String::new(),
            release_notes_cache: Vec::new(),
            task_column_widths_by_uin: HashMap::new(),
            viewed_release_versions: HashSet::new(),
            proxy_url: String::new(),
            multi_profile_name: "acc2".into(),
            llm_base_url: String::new(),
            llm_api_key: String::new(),
            llm_model: String::new(),
            print_options: crate::image_print::PrintOptions::default(),
            info_drawer_open: false,
            cloud_library_view: false,
            nav_collapsed: false,
        }
    }
}

impl AppSettings {
    pub(crate) fn normalized_font_scale(&self) -> f32 {
        if self.font_scale.is_nan() || self.font_scale.is_infinite() || self.font_scale <= 0.0 {
            1.0
        } else {
            self.font_scale.clamp(0.5, 3.0)
        }
    }

    pub(crate) fn normalized_animation_speed(&self) -> f32 {
        if !self.animation_speed.is_finite() || self.animation_speed <= 0.0 {
            1.0
        } else {
            self.animation_speed.clamp(0.5, 2.0)
        }
    }

    pub(crate) fn scroll_speeds(&self) -> crate::scroll_input::ScrollSpeeds {
        use crate::scroll_input::normalized_speed;
        crate::scroll_input::ScrollSpeeds {
            wheel: normalized_speed(self.scroll_speed, default_scroll_speed()),
            trackpad: normalized_speed(self.trackpad_scroll_speed, default_trackpad_scroll_speed()),
        }
    }

    pub(super) fn has_hidden_chat_pin(&self) -> bool {
        crate::app_lock::hidden_chat_requires_pin(
            self.hidden_chat_pin_enabled,
            &self.hidden_chat_pin_salt,
            &self.hidden_chat_pin_hash,
        )
    }

    pub(crate) fn normalize_muted_threads_at(&mut self, now_unix: i64) {
        crate::unread::normalize_muted_threads(&mut self.muted_threads, now_unix);
    }

    /// Read settings written by any version. A value this version does not know, as in settings
    /// restored from a newer app, falls back to its default alone instead of losing the rest.
    fn parse(raw: &str) -> serde_json::Result<Self> {
        let error = match serde_json::from_str(raw) {
            Ok(settings) => return Ok(settings),
            Err(error) => error,
        };
        let Ok(saved) = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(raw) else {
            return Err(error);
        };
        let mut known = serde_json::Map::new();
        for (key, value) in saved {
            let one = serde_json::Map::from_iter([(key.clone(), value.clone())]);
            if serde_json::from_value::<Self>(one.into()).is_ok() {
                known.insert(key, value);
            }
        }
        serde_json::from_value(known.into())
    }

    fn load() -> Self {
        let raw = std::fs::read_to_string("app_settings.json").ok();
        let first_run = raw.is_none();
        let mut settings = raw
            .and_then(|s| Self::parse(&s).ok())
            .unwrap_or_default();
        if first_run {
            settings.animations_enabled = crate::system_motion::default_animations_enabled(
                crate::system_motion::os_reduce_motion(),
            );
        }
        settings.pinned_threads =
            crate::chat::sanitize_pinned_thread_ids(&settings.pinned_threads);
        settings.normalize_muted_threads_at(crate::login::unix_now());
        let (font_family, migrated) = appearance::migrate_font_choice(
            &settings.font_family,
            settings.font_default_migrated,
        );
        settings.font_family = font_family;
        settings.font_default_migrated = migrated;
        crate::storage_manager::set_storage_root(&settings.storage_root);
        crate::external_media::set_auto_load_external(settings.auto_load_external_previews);
        if let Ok(Some(release)) = crate::release_notes::load_installed(std::path::Path::new("."), env!("CARGO_PKG_VERSION")) {
            settings.release_notes_cache.retain(|cached| cached.version != release.version);
            settings.release_notes_cache.push(release);
        }
        settings
    }
    fn read_receive_beta_from_disk() -> bool {
        std::fs::read_to_string("app_settings.json")
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .and_then(|v| v.get("receive_beta_updates").and_then(|b| b.as_bool()))
            .unwrap_or(false)
    }


    pub(crate) fn save_account_preferences(&mut self, uin: &str) {
        if !crate::account_manager::is_safe_uin(uin) {
            return;
        }
        let uin_key = uin.to_owned();
        self.pinned_threads = crate::chat::sanitize_pinned_thread_ids(&self.pinned_threads);
        self.pinned_threads_by_uin
            .insert(uin_key.clone(), self.pinned_threads.clone());
        self.muted_threads_by_uin
            .insert(uin_key.clone(), self.muted_threads.clone());
        self.hidden_threads_by_uin
            .insert(uin_key.clone(), self.hidden_threads.clone());
        self.thread_labels_by_uin
            .insert(uin_key.clone(), self.thread_labels.clone());
        self.chat_folders_by_uin
            .insert(uin_key.clone(), self.chat_folders.clone());
        self.active_chat_folder_by_uin
            .insert(uin_key, self.active_chat_folder.clone());
    }

    pub(crate) fn switch_account_preferences(
        &mut self,
        prev_uin: Option<&str>,
        next_uin: &str,
        now_unix: i64,
    ) {
        if let Some(prev) = prev_uin.filter(|u| crate::account_manager::is_safe_uin(u) && *u != next_uin) {
            self.save_account_preferences(prev);
        }
        if crate::account_manager::is_safe_uin(next_uin) {
            let has_saved = self.pinned_threads_by_uin.contains_key(next_uin)
                || self.muted_threads_by_uin.contains_key(next_uin)
                || self.hidden_threads_by_uin.contains_key(next_uin)
                || self.thread_labels_by_uin.contains_key(next_uin)
                || self.chat_folders_by_uin.contains_key(next_uin)
                || self.active_chat_folder_by_uin.contains_key(next_uin);
            let all_maps_empty = self.pinned_threads_by_uin.is_empty()
                && self.muted_threads_by_uin.is_empty()
                && self.hidden_threads_by_uin.is_empty()
                && self.thread_labels_by_uin.is_empty()
                && self.chat_folders_by_uin.is_empty()
                && self.active_chat_folder_by_uin.is_empty();
            if has_saved {
                self.pinned_threads = self
                    .pinned_threads_by_uin
                    .get(next_uin)
                    .cloned()
                    .unwrap_or_default();
                self.muted_threads = self
                    .muted_threads_by_uin
                    .get(next_uin)
                    .cloned()
                    .unwrap_or_default();
                self.hidden_threads = self
                    .hidden_threads_by_uin
                    .get(next_uin)
                    .cloned()
                    .unwrap_or_default();
                self.thread_labels = self
                    .thread_labels_by_uin
                    .get(next_uin)
                    .cloned()
                    .unwrap_or_default();
                self.chat_folders = self
                    .chat_folders_by_uin
                    .get(next_uin)
                    .cloned()
                    .unwrap_or_default();
                self.active_chat_folder = self
                    .active_chat_folder_by_uin
                    .get(next_uin)
                    .cloned()
                    .unwrap_or_default();
            } else if prev_uin.is_none() && all_maps_empty {
                self.save_account_preferences(next_uin);
            } else {
                self.pinned_threads.clear();
                self.muted_threads.clear();
                self.hidden_threads.clear();
                self.thread_labels.clear();
                self.chat_folders.clear();
                self.active_chat_folder.clear();
                self.save_account_preferences(next_uin);
            }
        } else {
            self.pinned_threads.clear();
            self.muted_threads.clear();
            self.hidden_threads.clear();
            self.thread_labels.clear();
            self.chat_folders.clear();
            self.active_chat_folder.clear();
        }
        self.pinned_threads = crate::chat::sanitize_pinned_thread_ids(&self.pinned_threads);
        self.normalize_muted_threads_at(now_unix);
    }

    fn save(&self) {
        let mut to_save = self.clone();
        let active_uin = crate::account_manager::active_uin();
        if crate::account_manager::is_safe_uin(&active_uin) {
            to_save.save_account_preferences(&active_uin);
        }
        to_save.save_global();
    }

    fn save_global(&self) {
        if let Ok(json) = serde_json::to_string_pretty(self) {
            #[cfg(windows)]
            worker::save_app_settings(json);
            #[cfg(not(windows))]
            let _ = crate::data_dir::write_private_atomic(std::path::Path::new("app_settings.json"), json.as_bytes());
        }
    }
}

/// Apply an account preference switch on serialized `AppSettings` JSON and return the updated JSON.
pub fn switch_account_settings_json(
    settings_json: &str,
    prev_uin: Option<&str>,
    next_uin: &str,
    now_unix: i64,
) -> serde_json::Result<String> {
    let mut settings = AppSettings::parse(settings_json)?;
    settings.switch_account_preferences(prev_uin, next_uin, now_unix);
    serde_json::to_string(&settings)
}

/// A loaded-message jump stays bound to its conversation and exact reference.
struct QuoteJump {
    thread_id: String,
    reference: String,
    highlight_until: std::time::Instant,
    /// Length of the highlight in seconds.
    highlight_secs: f32,
    scroll_pending: bool,
}

impl QuoteJump {
    /// Scroll to `reference` in `thread_id` and highlight it for `secs` seconds.
    fn new(thread_id: &str, reference: String, secs: u64) -> Self {
        Self {
            thread_id: thread_id.to_string(),
            reference,
            highlight_until: crate::history_jump::highlight_deadline(secs),
            highlight_secs: secs as f32,
            scroll_pending: true,
        }
    }

    fn target_index(&self, thread_id: &str, messages: &[ChatMessage]) -> Option<usize> {
        if self.thread_id != thread_id || std::time::Instant::now() >= self.highlight_until {
            return None;
        }
        crate::message_navigation::unique_reference_index(messages, &self.reference)
    }

    /// Strength of the highlight now, and in how many seconds it changes next.
    fn highlight(&self, motion: crate::chat_motion::Motion) -> (f32, f32) {
        use crate::chat_motion::{HIGHLIGHT_IN_SECS, HIGHLIGHT_OUT_SECS, highlight_strength};
        let left = crate::history_jump::seconds_left(self.highlight_until);
        let fade_out = motion.secs(HIGHLIGHT_OUT_SECS);
        let strength = highlight_strength(left, self.highlight_secs, motion.secs(HIGHLIGHT_IN_SECS), fade_out);
        (strength, if strength < 1.0 { 0.0 } else { left - fade_out })
    }
}

/// Bubbles rendered per step in the chat view; "Tải thêm tin nhắn cũ" adds another step.
const CHAT_RENDER_STEP: usize = 150;

/// Events that merge message data into `threads`; their handling is timed as `merge`.
/// Fold the live batch `next` into `into` when both are raw `LiveThreadsUpdated` of the same
/// account turn and every conversation of `next` is already listed under its exact id
/// (`listed`), and return `None`. Otherwise `next` is handed back unchanged.
///
/// The id rule keeps a folded pass equal to handling the batches one by one: a batch with a new
/// or aliased conversation would reach the alias and new-thread branches of the merge, whose
/// outcome depends on the ids of the whole batch (`update_ids`), so it is never folded.
pub fn fold_live_batch(
    into: &mut GuiEvent,
    next: GuiEvent,
    listed: impl Fn(&str) -> bool,
) -> Option<GuiEvent> {
    let GuiEvent::LiveThreadsUpdated {
        account,
        epoch,
        threads,
    } = into
    else {
        return Some(next);
    };
    if !live_batch_is_listed(threads, &listed) {
        return Some(next);
    }
    match next {
        GuiEvent::LiveThreadsUpdated {
            account: next_account,
            epoch: next_epoch,
            threads: more,
        } if next_account == *account
            && next_epoch == *epoch
            && live_batch_is_listed(&more, &listed) =>
        {
            threads.extend(more);
            None
        }
        other => Some(other),
    }
}

fn live_batch_is_listed(threads: &[Thread], listed: &impl Fn(&str) -> bool) -> bool {
    threads
        .iter()
        .all(|t| !t.id.is_empty() && t.id != "0" && listed(&t.id))
}

fn is_thread_merge_event(event: &GuiEvent) -> bool {
    matches!(
        event,
        GuiEvent::ThreadsUpdated { .. }
            | GuiEvent::LiveThreadsUpdated { .. }
            | GuiEvent::HistoryThreadsLoaded { .. }
            | GuiEvent::StartupThreadsLoaded { .. }
            | GuiEvent::SyncThreadsUpdated { .. }
            | GuiEvent::LocalHistoryLoaded { .. }
            | GuiEvent::AroundMessageLoaded { .. }
    )
}

/// The key of a draft recovery: the send's client id, or the thread for a send without one.
fn recovery_key(client_id: &str, thread_id: &str) -> String {
    if client_id.is_empty() {
        format!("~{thread_id}")
    } else {
        client_id.to_owned()
    }
}

/// Events that change loaded messages; each bumps the open conversation's data version.
fn changes_message_data(event: &GuiEvent) -> bool {
    is_thread_merge_event(event)
        || matches!(
            event,
            GuiEvent::MessageSent { .. }
                | GuiEvent::AttachmentSent { .. }
                | GuiEvent::StickerSent { .. }
                | GuiEvent::QuoteSent { .. }
                | GuiEvent::SendFailed { .. }
                | GuiEvent::MessageDeleted { .. }
                | GuiEvent::MessageRecalled { .. }
                | GuiEvent::MessageEdited { .. }
                | GuiEvent::EditFailed { stage: crate::message_edit::EditFailStage::ResendFailed, .. }
                | GuiEvent::MessageTranslated { .. }
                | GuiEvent::MessagePinResult { .. }
                | GuiEvent::Reacted { .. }
                | GuiEvent::ReactionEventsReceived(..)
                | GuiEvent::VanishExpired { .. }
                | GuiEvent::BackupImportFinished { .. }
                | GuiEvent::HistoryImportFinished { .. }
                | GuiEvent::LocalDataWiped
                | GuiEvent::AccountSwitched { .. }
        )
}

/// Account and epoch of a thread batch that an account switch holds (see [`crate::switch_hold`]).
fn held_batch_owner(event: &GuiEvent) -> Option<(&str, u64)> {
    match event {
        GuiEvent::StartupThreadsLoaded { account, epoch, .. }
        | GuiEvent::SyncThreadsUpdated { account, epoch, .. }
        | GuiEvent::ThreadsUpdated { account, epoch, .. }
        | GuiEvent::LiveThreadsUpdated { account, epoch, .. } => Some((account.as_str(), *epoch)),
        GuiEvent::HistoryThreadsLoaded { account_uin, epoch, .. } => Some((account_uin.as_str(), *epoch)),
        _ => None,
    }
}

/// Worker → GUI channel that wakes the UI on every send. The GUI no longer repaints on a
/// 1.2 s timer, so an event sent without a repaint would sit unseen until the next mouse move.
/// An attachment download the GUI shows a progress notice for.
pub(crate) struct ActiveDownload {
    pub(crate) origin: crate::account_manager::AccountStamp,
    pub(crate) file_name: String,
    pub(crate) url: String,
    pub(crate) received: u64,
    pub(crate) total: Option<u64>,
}

#[derive(Clone)]
pub struct GuiTx {
    tx: Sender<GuiEvent>,
    ctx: egui::Context,
}

impl GuiTx {
    pub fn new(tx: Sender<GuiEvent>, ctx: egui::Context) -> Self {
        Self { tx, ctx }
    }

    /// Same contract as `Sender::send` (callers already `let _ =` it), plus the wake-up.
    #[allow(clippy::result_large_err)]
    pub fn send(&self, ev: GuiEvent) -> Result<(), std::sync::mpsc::SendError<GuiEvent>> {
        crate::ui_perf::mark_event_sent();
        let res = self.tx.send(ev);
        self.ctx.request_repaint();
        res
    }
}

/// Message search hits: (thread id, thread name, message text, time, is group).
/// One message listed under "TIN NHẮN TÌM THẤY".
#[derive(Clone, Debug)]
pub(crate) struct MsgHit {
    pub(crate) thread_id: String,
    /// Empty when the message has no id yet; a click then falls back to the in-chat search.
    pub(crate) msg_id: String,
    pub(crate) thread_name: String,
    pub(crate) text: String,
    pub(crate) time: String,
    pub(crate) is_group: bool,
}

pub(crate) type MsgHits = Vec<MsgHit>;

/// Active passcode management workflow inside the Settings -> Security panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum AppLockSettingsAction {
    #[default]
    Idle,
    Enabling,
    Changing,
    Disabling,
}

/// Ephemeral UI state for the passcode lock screen, activity tracking, and settings drafts.
pub(super) struct AppLockUiState {
    pub(super) unlock_input: String,
    pub(super) unlock_error: Option<String>,
    pub(super) focus_requested: bool,
    pub(super) confirm_forgot_open: bool,
    pub(super) corrupted_config: bool,
    pub(super) settings_action: AppLockSettingsAction,
    pub(super) draft_mode: crate::app_lock::PasscodeMode,
    pub(super) draft_current: String,
    pub(super) draft_new: String,
    pub(super) draft_confirm: String,
    pub(super) settings_error: Option<String>,
    pub(super) last_activity_ui_time: f64,
    pub(super) last_frame_wall_unix: i64,
    pub(super) last_frame_ui_time: f64,
}

impl Default for AppLockUiState {
    fn default() -> Self {
        Self {
            unlock_input: String::new(),
            unlock_error: None,
            focus_requested: false,
            confirm_forgot_open: false,
            corrupted_config: false,
            settings_action: AppLockSettingsAction::Idle,
            draft_mode: crate::app_lock::PasscodeMode::Pin4,
            draft_current: String::new(),
            draft_new: String::new(),
            draft_confirm: String::new(),
            settings_error: None,
            last_activity_ui_time: 0.0,
            last_frame_wall_unix: crate::login::unix_now(),
            last_frame_ui_time: 0.0,
        }
    }
}

impl AppLockUiState {
    /// Reset Settings -> Privacy passcode form drafts and inline validation error.
    pub(super) fn reset_settings_drafts(&mut self) {
        self.settings_action = AppLockSettingsAction::Idle;
        self.draft_current.clear();
        self.draft_new.clear();
        self.draft_confirm.clear();
        self.settings_error = None;
    }

    /// Scrub ephemeral unlock inputs, forgot-passcode confirmation, and plaintext settings drafts on lock.
    pub(super) fn clear_sensitive_on_lock(&mut self) {
        self.unlock_input.clear();
        self.unlock_error = None;
        self.confirm_forgot_open = false;
        self.focus_requested = true;
        self.reset_settings_drafts();
    }
}

/// Compute effective window focus, always treating a locked window as unfocused.
fn combine_effective_focus(os_focused: bool, app_locked: bool) -> bool {
    os_focused && !app_locked
}

/// Decide whether a lock trigger may lock the app given persisted config, lock state, and credentials.
fn should_trigger_lock_with_creds(
    cfg: &crate::app_lock::AppLockConfig,
    app_locked: bool,
    has_creds: bool,
) -> bool {
    !app_locked && cfg.enabled && has_creds
}

/// Refresh `last_activity_ui_time` when user input is observed in the current frame.
fn record_activity_if_input(last_activity_ui_time: &mut f64, now_ui: f64, has_user_input: bool) {
    if has_user_input {
        *last_activity_ui_time = now_ui;
    }
}

/// Format sender title and truncated 96-char preview for an incoming chat alert.
fn format_incoming_notification_text(
    thread_name: &str,
    is_group: bool,
    sender_raw: &str,
    text_raw: &str,
) -> (String, String) {
    let sender_label = if is_group && !sender_raw.is_empty() {
        format!("{sender_raw} · {thread_name}")
    } else {
        thread_name.to_string()
    };
    let preview_raw = text_raw.trim();
    let preview_short = if preview_raw.chars().count() > 96 {
        let s: String = preview_raw.chars().take(96).collect();
        format!("{s}…")
    } else if preview_raw.is_empty() {
        "[ Đính kèm / Nhãn dán ]".to_string()
    } else {
        preview_raw.to_string()
    };
    (sender_label, preview_short)
}

/// Apply lock-screen notification masking to `(title, body, avatar_url)` when active.
fn mask_chat_notification_payload(
    should_mask: bool,
    title: &str,
    body: &str,
    avt_url: Option<String>,
    unread_count: usize,
) -> (String, String, Option<String>) {
    let (masked_title, masked_body) = crate::app_lock::mask_notification_content(
        should_mask,
        should_mask,
        title,
        body,
        unread_count,
    );
    let masked_avt = if should_mask { None } else { avt_url };
    (masked_title, masked_body, masked_avt)
}

/// Format `status_msg` for an incoming VoIP call, hiding caller identity while locked.
fn incoming_call_status_text(app_locked: bool, resolved_name: &str, is_video: bool) -> String {
    if app_locked {
        "📲 Cuộc gọi đến — mở khoá để xem & trả lời".to_string()
    } else {
        format!(
            "📲 Cuộc gọi {} đến từ {resolved_name}…",
            if is_video { "video" } else { "thoại" }
        )
    }
}

/// Decide whether the signed-in display name may appear in the custom title bar.
fn title_bar_shows_user_name(
    compact_title_bar: bool,
    is_logged_in: bool,
    app_locked: bool,
    user_name: &str,
) -> bool {
    !compact_title_bar && is_logged_in && !app_locked && !user_name.is_empty()
}

/// Decide whether the "Xem lịch sử đã lưu" button may appear in the custom title bar.
fn title_bar_shows_saved_history_btn(
    app_locked: bool,
    is_logged_in: bool,
    has_threads: bool,
) -> bool {
    !app_locked && !is_logged_in && has_threads
}

/// Decide whether the update status pill may appear in the custom title bar.
fn title_bar_shows_update_pill(
    app_locked: bool,
    has_update: bool,
    compact_title_bar: bool,
) -> bool {
    !app_locked && has_update && !compact_title_bar
}

/// Decide whether the Quick-Lock button appears in the custom title bar.
fn title_bar_shows_lock_button(
    app_locked: bool,
    has_session_or_saved_creds: bool,
    _enabled: bool,
) -> bool {
    !app_locked && has_session_or_saved_creds
}

/// Return whether standard floating toast overlays may render (suppressed while locked).
pub(super) fn toast_overlay_allows_standard_toast(app_locked: bool) -> bool {
    !app_locked
}


/// Button attached to a toast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ToastAction {
    /// "Thử lại" on an error toast.
    Retry(RetryAction),
    /// "Hoàn tác".
    Undo(UndoAction),
    /// "Mở thư mục": reveal this saved file.
    Reveal(String),
}

impl ToastAction {
    /// Undo and reveal buttons lengthen an info toast's lifetime to 6 s (as before the queue).
    fn extends_lifetime(&self) -> bool {
        !matches!(self, Self::Retry(_))
    }
}

/// Action behind a toast's "Hoàn tác" button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UndoAction {
    /// Remove a task that a quick add just created.
    DeleteTask { account: String, id: i64, revision: i64 },
    /// Put a note back as it was before a card action (archive, trash) moved it.
    RevertNote { before: Box<crate::personal_notes::PersonalNote>, after_revision: i64 },
}

/// Action an error toast can retry (PR-8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RetryAction {
    /// Write the settings file again (the async settings writer only exists on Windows).
    #[cfg(windows)]
    SaveSettings,
    /// Ask the worker to save a photo/video/file again.
    SaveMedia { url: String, file_name: String },
    /// Store the open note draft again after an autosave failed.
    NoteDraft,
}

/// Return true only when an active call overlay represents a live call (not a closed error dialog).
fn is_live_active_call(call: Option<&ActiveCallOverlay>) -> bool {
    call.is_some_and(|c| c.error_reason.is_none())
}

/// Build OS reaction notification `(title, body)` payloads, collapsing into one masked banner
/// when lock-screen notification hiding is active.
#[cfg(not(target_os = "windows"))]
fn reaction_os_notify_payloads(
    mask_notifications: bool,
    masked_reactions: &[(String, String, Option<String>, bool, String)],
) -> Vec<(String, String)> {
    if masked_reactions.is_empty() {
        return Vec::new();
    }
    if mask_notifications {
        vec![crate::app_lock::mask_notification_content(
            true,
            true,
            "",
            "",
            masked_reactions.len(),
        )]
    } else {
        masked_reactions
            .iter()
            .map(|(_, title, _, _, body)| (title.clone(), body.clone()))
            .collect()
    }
}

/// Right-side top-edge width reserved for title-bar control buttons in frameless resize hit-testing.
/// Window buttons sit on the left as macOS traffic lights on macOS (or when
/// `CTDOZLITE_WINDOW_CONTROLS=mac`), and on the right Windows-style elsewhere
/// (`CTDOZLITE_WINDOW_CONTROLS=win` forces that on macOS).
pub(crate) fn window_controls_on_left() -> bool {
    window_controls_on_left_for(
        cfg!(target_os = "macos"),
        std::env::var("CTDOZLITE_WINDOW_CONTROLS").ok().as_deref(),
    )
}

pub fn window_controls_on_left_for(is_macos: bool, override_val: Option<&str>) -> bool {
    match override_val.map(|v| v.trim().to_ascii_lowercase()) {
        Some(v) if v == "mac" => true,
        Some(v) if v == "win" => false,
        _ => is_macos,
    }
}

/// Close / minimize / zoom circles (12px, 20px apart); glyphs appear while the pointer is
/// over the group, as on macOS. Returns the group rect and which button was clicked.
fn paint_traffic_lights(ui: &mut egui::Ui, close_hides: bool) -> (Rect, [bool; 3]) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(56.0, 32.0), Sense::hover());
    let group_hover = ui.rect_contains_pointer(rect);
    let specs: [(Color32, &str); 3] = [
        (
            rgb(fixed::WINDOW_CLOSE_MAC),
            if close_hides { "Ẩn cửa sổ" } else { "Đóng ứng dụng" },
        ),
        (rgb(fixed::WINDOW_MINIMIZE_MAC), "Thu nhỏ"),
        (rgb(fixed::WINDOW_ZOOM_MAC), "Phóng to / Khôi phục"),
    ];
    let glyph = Color32::from_black_alpha(150);
    let mut clicked = [false; 3];
    for (i, (fill, tip)) in specs.iter().enumerate() {
        let c = Pos2::new(rect.left() + 8.0 + i as f32 * 20.0, rect.center().y);
        let hit = Rect::from_center_size(c, Vec2::splat(18.0));
        let resp = ui.interact(hit, Id::unique(("title_traffic_light", i)), Sense::click());
        ui.painter().circle_filled(c, 6.0, *fill);
        ui.painter()
            .circle_stroke(c, 6.0, Stroke::new(0.6_f32, Color32::from_black_alpha(40)));
        if group_hover {
            let st = Stroke::new(1.2_f32, glyph);
            let d = 2.6_f32;
            match i {
                0 => {
                    ui.painter().line_segment([c + Vec2::new(-d, -d), c + Vec2::new(d, d)], st);
                    ui.painter().line_segment([c + Vec2::new(d, -d), c + Vec2::new(-d, d)], st);
                }
                1 => {
                    ui.painter().line_segment([c + Vec2::new(-d - 0.6, 0.0), c + Vec2::new(d + 0.6, 0.0)], st);
                }
                _ => {
                    ui.painter().line_segment([c + Vec2::new(-d - 0.6, 0.0), c + Vec2::new(d + 0.6, 0.0)], st);
                    ui.painter().line_segment([c + Vec2::new(0.0, -d - 0.6), c + Vec2::new(0.0, d + 0.6)], st);
                }
            }
        }
        clicked[i] = resp.on_hover_text_named(*tip).clicked();
    }
    (rect, clicked)
}

fn title_bar_controls_reserve_width(shows_lock_btn: bool) -> f32 {
    if shows_lock_btn {
        216.0
    } else {
        180.0
    }
}

#[derive(Clone, Debug)]
pub(super) struct MentionProfileSheet {
    pub uid: String,
    pub name: String,
    pub avatar: Option<String>,
    pub role_label: String,
    pub role_kind: String,
    pub is_group_context: bool,
}

pub struct ZaloGuiApp {
    dark_mode: bool,
    theme_dirty: bool,
    cached_palette: ThemePalette,

    is_logged_in: bool,
    user_name: String,
    user_uin: String,
    active_account_epoch: u64,
    settings_pick_in_flight: bool,
    /// A Settings history import is running on its own thread (one at a time).
    history_import_in_flight: bool,
    account_switch_in_flight: bool,
    user_avatar: Option<String>,
    /// UIN tài khoản đang dùng trước khi bấm "Thêm tài khoản mới" (#103):
    /// login screen hiện nút quay lại, Hủy → SwitchAccount về uin này.
    pub(crate) pending_add_account_uin: Option<String>,
    /// New incoming messages per inactive account, shown as badges in the account menu.
    pub(crate) background_unread: HashMap<String, usize>,
    /// Draft recoveries of unsent texts: waiting for the store writer, or done in this run.
    outbox_recovery: crate::outbox::RecoveryBook,
    /// Saved accounts listed in the account menu; refreshed when the menu opens so the
    /// directory scan stays off the per-frame path.
    pub(crate) account_menu_accounts: Vec<crate::account_manager::AccountProfile>,
    /// Cached flag indicating saved session credentials exist on disk, avoiding per-frame scans.
    has_saved_credentials_cached: bool,

    login_tab: LoginTab,
    phone_input: String,
    password_input: String,
    login_in_progress: bool,
    login_status_msg: String,
    /// Last classified password-login failure; its copy button shows only while
    /// `login_status_msg` still holds its message.
    login_failure: Option<crate::login_error::LoginFailure>,

    qr_texture: Option<TextureHandle>,
    /// Engine call id of the incoming call on screen; answers name it so they never reach another call.
    ringing_call_id: Option<i64>,
    /// An incoming call of the account being switched to, delivered after `AccountSwitched`.
    deferred_incoming_call: Option<GuiEvent>,
    /// A reconcile switch after a failed switch was already tried; a second failure signs out.
    switch_reconcile_tried: bool,
    qr_blurred_texture: Option<TextureHandle>,
    qr_state: QrVisualState,
    qr_scanned_name: String,
    qr_expires_at_ui_time: Option<f64>,
    qr_timeout_secs: u64,
    qr_status: String,

    notes_ui: personal_notes::NotesUi,
    tasks_ui: personal_tasks::TasksUi,
    thread_filter: ThreadFilter,
    status_msg: String,

    forward_tab: u8,
    filter_starred_only: bool,
    pub(crate) send_hd_original: bool,
    active_call: Option<ActiveCallOverlay>,
    next_print_request_id: u64,
    map_viewer: Option<MapViewerModal>,

    info_drawer_open: bool,
    /// Ctrl+K quick switcher state (PR-7).
    quick_switch_open: bool,
    quick_switch_query: String,
    quick_switch_selected: usize,
    /// ↑, ↓, Enter, Esc taken for the quick switcher before the workspace sees them.
    quick_switch_keys: [bool; 4],
    /// Ctrl+/ cheat sheet visibility.
    shortcut_sheet_open: bool,
    /// Pending Alt(+Shift)+↑/↓ step: direction and whether only unread threads count.
    pending_thread_step: Option<(navigation::Direction, bool)>,
    /// Scroll the selected conversation row into view on the next sidebar pass.
    scroll_to_selected_thread: bool,
    /// Placement mode of the Info Drawer in the previous frame (`Some(true)` = overlay).
    drawer_overlay_last: Option<bool>,
    sidebar_collapsed: bool,
    last_sidebar_rail: bool,
    /// LLM connection test result (transient, not persisted).
    llm_test_result: Option<String>,
    llm_test_pending: bool,
    profile_menu_open: bool,
    sync_popover_open: bool,
    sync_btn_rect: Option<Rect>,
    toasts: toast::ToastQueue<ToastAction>,
    /// egui input clock (`InputState::time`) at the start of the current frame; dates toasts
    /// raised from code that has no `egui::Context` at hand.
    ui_clock_secs: f64,
    scroll_input: crate::scroll_input::ScrollInput,
    /// The window was closed while hidden, when only `logic` ran.
    close_requested_while_hidden: bool,
    hidden_pass_asked: bool,
    phone_modal_input: String,
    in_chat_search_focus_pending: bool,
    /// Picker chọn thời gian tin nhắn tự xoá ở thread header (local-only).
    vanish_picker_open: bool,
    // Sticker picker & image cache state
    sticker_picker_open: bool,
    sticker_tab: StickerTab,
    sticker_picker_expanded: bool,
    sticker_emoji_category: usize,
    sticker_dock_scroll_delta: f32,
    sticker_picker_last_rect: Option<Rect>,
    sticker_textures: HashMap<String, TextureHandle>,
    texture_lru: crate::media_resources::ResourceLru,
    last_frame_textures: HashSet<String>,
    loading_stickers: HashSet<String>,
    /// Tracks sticker/avatar/thumb URLs that failed to download: `(attempts, last_failed_at)`.
    failed_stickers: HashMap<String, (u8, std::time::Instant)>,
    map_textures: HashMap<String, TextureHandle>,
    loading_maps: HashSet<String>,
    failed_maps: HashMap<String, String>,
    /// Decoded non-call textures queued for bounded per-frame GPU upload.
    pending_texture_uploads: VecDeque<(String, PendingTextureUpload)>,
    emoji_textures: HashMap<String, TextureHandle>,
    app_logo_texture: Option<TextureHandle>,
    app_logo_small_texture: Option<TextureHandle>,
    sticker_store_packs: Vec<crate::chat::StickerPackInfo>,
    sticker_store_loading: bool,
    sticker_store_attempted: bool,
    sticker_store_filter: String,
    sticker_pack_items: HashMap<u64, Vec<crate::chat::StickerItem>>,
    loading_sticker_packs: HashSet<u64>,
    failed_sticker_packs: HashSet<u64>,
    pinned_sticker_packs: Vec<(u64, String)>,
    sticker_search_query: String,
    sticker_search_results: Vec<crate::chat::StickerItem>,
    sticker_search_loading: bool,
    last_sticker_search_dispatched: String,
    last_sticker_search_edit_at: std::time::Instant,
    sticker_suggest_keywords: HashSet<String>,
    composer_sticker_cache: HashMap<String, Vec<crate::chat::StickerItem>>,
    composer_sticker_loading: HashSet<String>,
    dismissed_sticker_suggest_for: String,
    last_composer_text: String,
    last_composer_edit_at: std::time::Instant,
    composer_focus_pending: bool,
    link_metadata_cache: HashMap<String, crate::chat::LinkMetadata>,
    /// Tin đang chờ dịch (translate_request_key) → disable menu Dịch.
    translate_pending: HashSet<String>,
    /// Generation mới nhất của mỗi request dịch → bỏ stale completion.
    translate_generation: HashMap<String, u64>,
    dismissed_link_preview_for: String,
    group_member_search: String,
    /// Display state of each group's "LLM may read images/files" toggle (T9).
    privacy_flags: crate::privacy_flag::PrivacyFlags,
    /// A local-data wipe was requested and has not finished; privacy writes wait for it.
    local_wipe_pending: bool,
    next_thread_delete_op: u64,
    next_clear_op: u64,
    /// Delete marks of the active account (`(uin, epoch)` they were loaded for), mirroring the
    /// SQLite triggers so deleted messages never come back into RAM.
    tombstones: (Option<(String, u64)>, crate::tombstone::Tombstones),
    /// Board pin calls in flight, one per message.
    pin_tracker: crate::pin_pending::PinTracker,
    /// Xem trước tài liệu (session-only): msg_id → text đã trích.
    doc_previews: crate::mem_compact::CompressedTextCache,
    memory_compact_ticks: u32,
    doc_preview_blobs: crate::mem_compact::BoundedCache<String, Vec<Box<[u8]>>>,
    doc_preview_thumbs: crate::mem_compact::BoundedCache<String, (TextureHandle, usize)>,
    /// Media URLs being saved to Downloads, so repeated clicks do not save duplicates.
    saving_media: HashSet<String>,
    /// Attachment downloads in flight, by worker id.
    active_downloads: std::collections::BTreeMap<u64, ActiveDownload>,
    /// Where received attachments were saved this session ("Mở thư mục").
    pub(crate) downloaded_files: crate::downloaded_files::DownloadedFiles,
    /// A "save as" dialog is showing, so another click does not open a second one.
    save_dialog_open: bool,
    allow_quit: bool,
    /// Start the app again once this process ends, to finish a staged restore or an update.
    relaunch_on_exit: bool,
    /// Executable an update installed over the running one. `current_exe` can no longer name it.
    updated_program: Option<std::path::PathBuf>,
    #[cfg(windows)]
    windows_tray: Option<windows_tray::Tray>,
    #[cfg(windows)]
    windows_quit_deadline_secs: Option<f64>,
    #[cfg(windows)]
    windows_quit_ready: bool,
    /// Sign-in entry as Windows reports it, read once each time the settings dialog opens.
    #[cfg(windows)]
    autostart_enabled: Option<bool>,
    settings_modal_open: bool,
    backup_file: Option<std::path::PathBuf>,
    backup_key: zeroize::Zeroizing<String>,
    backup_operation: Option<std::sync::Arc<BackupOperation>>,
    backup_status: String,
    local_backup: backup_page::BackupPage,
    drive_files: drive_files::DriveFiles,
    settings_tab: SettingsTab,
    /// Text of the "Tìm trong Cài đặt…" box in the settings sidebar.
    settings_search_query: String,
    /// Coalesces settings writes made from the settings tabs (P9b, U9).
    settings_save_debounce: settings_search::SaveDebouncer,
    storage_media_expanded: bool,
    notification_authorization: crate::native_notifications::AuthorizationState,
    settings: AppSettings,
    update_checking: bool,
    update_downloading: bool,
    update_progress: Option<(u64, u64)>,
    update_status: String,
    update_info: Option<UpdateCheckResult>,
    update_modal_open: bool,
    update_banner_dismissed: bool,
    update_notices: crate::release_notes::UpdateNotices,
    update_modal_deferred: bool,
    update_flow: crate::update_flow::UpdateFlow,
    current_release_open: bool,
    dev_mode: bool,
    dev_panel_open: bool,
    dev_tab: DevTab,
    selected_log: Option<LogEntry>,
    scanner_findings: Vec<ScanFinding>,
    feed_permit: Option<feed_lifecycle::FeedPermit>,
    /// Page next to the navigation rail. `Cloud` is the chat entered through "Cloud của tôi";
    /// selecting the Cloud thread from the message list keeps "Tất cả tin nhắn" active.
    page: navigation::Page,
    /// Open main-window overlays in opening order; the newest owns Esc (P9c).
    overlays: overlay::OverlayStack,
    /// Narrow windows: the Nhật ký friend list is open full-width instead of the timeline.
    feed_sidebar_open: bool,
    /// Narrow windows: the Danh bạ menu is open full-width instead of the list.
    contacts_sidebar_open: bool,
    feed_modal_tab: FeedModalTab,
    feed_target_uid: String,
    feed_loading_profile: bool,
    feed_profile: Option<crate::feed::SocialUserProfile>,
    feed_profile_error: Option<String>,
    feed_loading_avatars: bool,
    feed_avatars: Vec<crate::feed::FeedMedia>,
    feed_avatars_error: Option<String>,
    feed_loading_timeline: bool,
    feed_items: Vec<crate::feed::FeedItem>,
    feed_friend_profiles: Vec<crate::feed::SocialUserProfile>,
    feed_search_query: String,
    feed_pkt_owner_id: String,
    feed_pkt_viewer_id: String,
    feed_pkt_tab: u32,
    feed_pkt_page: u32,
    feed_pkt_count: u32,
    contacts_sub_tab: ContactsSubTab,
    contacts_search_query: String,
    schedule_custom_input: String,
    phone_sync_progress: f32,
    phone_sync_status: String,
    phone_sync_last_report: Option<crate::history_sync::PhoneSyncReport>,
    /// Hộp "Đã lưu" toàn cục (WaveA2): modal + cache + draft ghi chú/hạn.
    pub(crate) saved_modal_open: bool,
    /// Modal quản lý reminder + cache list (WaveA1).
    reminder_modal_open: bool,
    /// Modal quản lý Chat Folders (WaveA3).
    pub(crate) folder_modal_open: bool,
    last_synced_icon_unread: Option<usize>,
    /// System-tray icon with an unread dot; `None` when the tray thread could not start.
    #[cfg(target_os = "linux")]
    tray: Option<tray::TrayHandle>,
    event_rx: Receiver<GuiEvent>,
    event_tx: Sender<GuiEvent>,
    /// Wakes the UI when a store read queued off the UI thread replies.
    repaint_ctx: egui::Context,
    /// (thread id, number of newest bubbles rendered) — see `CHAT_RENDER_STEP`.
    chat_render_window: (String, usize),
    /// Row layout and reading position of the culled chat list.
    chat_cull: chat_culling::ChatCullView,
    local_history_sequence: u64,
    /// In-memory draft changes, so a draft read queued before one cannot undo it. Lives outside
    /// the per-account state, so its marks keep growing across resets.
    draft_change_log: crate::thread_draft::DraftChangeLog,
    /// Jumps to stored messages that are not in RAM (wave 4c.2), and the way back.
    history_jump: crate::history_jump::JumpState,
    /// Twemoji textures painted over emoji glyphs at the end of each frame.
    color_emoji: color_emoji::ColorEmoji,
    ime_active: bool,
    ime_just_committed: bool,
    ime_is_cjk: bool,
    force_scroll_to_bottom: bool,
    frame_log: crate::ui_perf::FrameLog,
    /// Event pulled from `event_rx` but not handled yet: the frame's event budget ran out, or it
    /// ended a run of folded live batches. Handled before anything else in `event_rx`.
    deferred_event: Option<GuiEvent>,
    /// Saved-account list of the login screen and the Settings account tab, loaded off the UI
    /// thread (`list_saved_accounts` decrypts every session file).
    saved_accounts: crate::saved_accounts_cache::SavedAccountsCache<crate::account_manager::AccountProfile>,
    /// Data version of the open conversation; keys the caches below.
    chat_data_version: crate::thread_version::ThreadVersion,
    /// In-chat search / starred filter result, shared by the list and the result count.
    in_chat_filter: crate::in_chat_filter::FilterCache,
    /// Quoted-message lookup for the open conversation (bubble and jump).
    quote_index: crate::quote_index::QuoteIndex,
    /// Group sender avatars and names for the open group.
    member_lookup: crate::member_lookup::MemberLookup,
    /// Frames with an active filter, for the debug re-check every 120 of them.
    filter_check_frames: u32,
    /// In-chat search over the open conversation's stored history (wave 4c.3).
    in_chat_db_search: crate::in_chat_db_search::InChatDbSearch,
    /// What was last queued for each message, so batches carry only changed messages (P2).
    persist_ledger: crate::persist_queue::PersistLedger,
    #[cfg(target_os = "windows")]
    win_hwnd: usize,
    #[cfg(target_os = "windows")]
    win_maximized: bool,
    #[cfg(target_os = "windows")]
    win_restore_rect: Option<WinRect>,
    #[cfg(target_os = "windows")]
    win_resize_drag: Option<WinResizeDrag>,
    /// Persisted application lock configuration loaded from `app_lock.json`.
    pub(super) app_lock_config: crate::app_lock::AppLockConfig,
    /// Whether the lock screen gate currently hides workspace and login content.
    pub(super) app_locked: bool,
    /// Ephemeral UI state for passcode entry, activity tracking, and settings drafts.
    pub(super) app_lock_ui: AppLockUiState,
    /// Per-account archived ("Khác") membership, version, and optimistic rollback baselines.
    pub(super) archived_state: crate::chat::ArchivedMembershipState,
    /// Monotonic local revision bumped on every archived-set mutation to bust sidebar cache.
    pub(super) archived_ui_rev: u64,
    /// Optimistic toggle state for `split_priority_inbox` with separate server-confirmed baseline.
    pub(super) split_priority_state: crate::chat::SplitPriorityOptimisticState,
    /// Account-scoped state, reset group by group in `reset_account_scoped_state`.
    acct: account_state::AccountState,
}

#[derive(Clone, Debug)]
pub(super) enum HiddenPinAction {
    Setup,
    Change,
    Disable,
    ResetAll,
    UnlockThread {
        idx: usize,
        thread_id: String,
        is_group: bool,
    },
    UnhideThread {
        thread_id: String,
        is_group: bool,
    },
}

#[derive(Clone, Debug)]
pub(super) struct HiddenPinModalState {
    pub(super) action: HiddenPinAction,
    pub(super) current_pin: String,
    pub(super) new_pin: String,
    pub(super) confirm_pin: String,
    pub(super) error: Option<String>,
    pub(super) focus_pending: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum LoginTab {
    QrCode,
    Password,
}

#[derive(Debug, PartialEq, Eq)]
enum DevTab {
    Logs,
    Scanner,
    CryptoState,
}

/// Every user-visible string in `threads` (names + message bodies), for font coverage checks.
fn thread_texts(threads: &[Thread]) -> impl Iterator<Item = &str> {
    threads.iter().flat_map(|t| {
        std::iter::once(t.name.as_str()).chain(t.messages.iter().map(|m| m.text.as_str()))
    })
}

impl ZaloGuiApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        mut session: Session,
        dev_mode: bool,
        initial_threads: Vec<Thread>,
    ) -> Self {
        let mut loaded_settings = AppSettings::load();
        setup_custom_fonts_with_choice(&cc.egui_ctx, &loaded_settings.font_family);
        let safe_scale = loaded_settings.normalized_font_scale();
        cc.egui_ctx.set_zoom_factor(safe_scale);
        if session.proxy_url.is_none() && !loaded_settings.proxy_url.trim().is_empty() {
            let _ = session.restore_proxy(&loaded_settings.proxy_url);
        } else if let Some(ref p) = session.proxy_url {
            if loaded_settings.proxy_url.trim().is_empty() {
                loaded_settings.proxy_url = p.clone();
            }
        }
        crate::media::set_selected_mic_device(&loaded_settings.selected_mic_device);
        crate::media::set_selected_camera_device(&loaded_settings.selected_camera_device);
        crate::media::set_mic_gain_percent(loaded_settings.mic_gain_percent);
        crate::echo_cancel::set_enabled(loaded_settings.echo_cancellation);
        crate::call_recording::set_auto_record(loaded_settings.auto_record_calls);
        crate::session::set_privacy_blocker(
            loaded_settings.block_typing,
            loaded_settings.block_delivered,
            loaded_settings.block_seen,
        );
        let dark_mode = resolve_dark_mode(&loaded_settings.theme_mode, &cc.egui_ctx);
        let mut initial_palette = ThemePalette::load_with_custom_override(dark_mode);
        initial_palette.apply_custom_colors(
            loaded_settings.custom_primary_color.as_deref(),
            loaded_settings.custom_accent_color.as_deref(),
            loaded_settings.custom_bubble_out_bg.as_deref(),
            loaded_settings.custom_bubble_in_bg.as_deref(),
        );
        initial_palette.apply_to_ctx_with_anim(
            &cc.egui_ctx,
            loaded_settings.animations_enabled,
            loaded_settings.normalized_animation_speed(),
        );

        let (tx, rx) = channel();

        // A session the server already refused is not "logged in": jump straight to the
        // login prompt instead of re-testing it (#21).
        let is_logged_in = session.login.is_some() && !session.is_expired_marked();
        let (user_name, user_uin, user_avatar) = session
            .login
            .as_ref()
            .map(|l| {
                (
                    l.display_name.clone(),
                    l.uin.clone(),
                    if l.avatar.is_empty() {
                        None
                    } else {
                        Some(l.avatar.clone())
                    },
                )
            })
            .unwrap_or_default();

        // Media written from the first frame on must land in this account's cache.
        crate::account_manager::set_active_uin(&user_uin);
        let active_account_epoch = crate::account_manager::account_epoch();
        loaded_settings.split_priority_inbox = crate::chat::resolve_split_priority_inbox_for_uin(
            is_logged_in.then_some(user_uin.as_str()),
            &loaded_settings.split_priority_inbox_by_uin,
        );
        let now_ts = crate::login::unix_now();
        loaded_settings.switch_account_preferences(None, &user_uin, now_ts);
        set_backup_media_scope(&user_uin);

        let mut send2me_id = String::new();
        let mut threads = initial_threads;
        if let Some(li) = session.login.as_ref() {
            send2me_id = li.send2me_id.clone();
            if !li.send2me_id.is_empty() {
                for t in threads.iter_mut() {
                    if !t.is_group && t.name.contains("Cloud của tôi") {
                        t.id = li.send2me_id.clone();
                    }
                }
            }
        }
        let friend_ids: HashSet<String> = threads
            .iter()
            .filter(|t| !t.is_group && t.presentation.is_friend == Some(true))
            .map(|t| t.id.clone())
            .collect();
        crate::unread::reconcile_muted_threads_with_threads(
            &mut loaded_settings.muted_threads,
            &threads,
            now_ts,
        );
        crate::chat::apply_pinned_threads(&mut threads, &loaded_settings.pinned_threads);
        for t in threads.iter_mut() {
            crate::unread::apply_muted_settings_to_thread(
                &loaded_settings.muted_threads,
                t,
                now_ts,
            );
        }
        crate::chat::deduplicate_threads(&mut threads, None);
        if let Ok(mut watch) = VANISH_THREADS.lock() {
            *watch = (
                user_uin.clone(),
                active_account_epoch,
                threads
                    .iter()
                    .filter(|t| t.vanish.as_ref().is_some_and(|v| v.enabled()))
                    .map(|t| t.id.clone())
                    .collect(),
            );
        }
        let selected_thread_index =
            startup_selected_thread_index(&threads, &loaded_settings.hidden_threads).unwrap_or(0);
        let startup_sched_db = crate::store::db_path_for_account(&user_uin);
        let cfg_res = crate::app_lock::AppLockConfig::load_default();
        let has_creds = crate::account_manager::has_any_saved_credentials();
        let (start_locked, corrupted) =
            crate::app_lock::should_lock_on_startup(&cfg_res, has_creds);
        let app_lock_config = cfg_res.ok().flatten().unwrap_or_default();
        worker::set_idle_lock_timeout_secs(if app_lock_config.enabled {
            app_lock_config.idle_timeout_secs
        } else {
            0
        });

        let app = Self {
            dark_mode,
            theme_dirty: false,
            cached_palette: initial_palette,
            is_logged_in,
            user_name,
            user_uin,
            active_account_epoch,
            settings_pick_in_flight: false,
            history_import_in_flight: false,
            account_switch_in_flight: false,
            user_avatar,
            pending_add_account_uin: None,
            background_unread: HashMap::new(),
            outbox_recovery: crate::outbox::RecoveryBook::default(),
            account_menu_accounts: Vec::new(),
            has_saved_credentials_cached: has_creds,
            login_tab: LoginTab::QrCode,
            phone_input: String::new(),
            password_input: String::new(),
            login_in_progress: false,
            login_status_msg: String::new(),
            login_failure: None,
            switch_reconcile_tried: false,
            ringing_call_id: None,
            deferred_incoming_call: None,
            qr_texture: None,
            qr_blurred_texture: None,
            qr_state: QrVisualState::Loading,
            qr_scanned_name: String::new(),
            qr_expires_at_ui_time: None,
            qr_timeout_secs: 180,
            qr_status: "Đang tạo mã QR đăng nhập…".into(),
            notes_ui: personal_notes::NotesUi::default(),
            tasks_ui: personal_tasks::TasksUi::default(),
            thread_filter: ThreadFilter::All,
            forward_tab: 0,
            filter_starred_only: false,
            send_hd_original: true,
            active_call: None,
            next_print_request_id: 0,
            map_viewer: None,
            status_msg: "Trực tuyến · Sẵn sàng".into(),
            info_drawer_open: loaded_settings.info_drawer_open,
            quick_switch_open: false,
            quick_switch_query: String::new(),
            quick_switch_selected: 0,
            quick_switch_keys: [false; 4],
            shortcut_sheet_open: false,
            pending_thread_step: None,
            scroll_to_selected_thread: false,
            drawer_overlay_last: None,
            sidebar_collapsed: false,
            last_sidebar_rail: false,
            llm_test_result: None,
            llm_test_pending: false,
            profile_menu_open: false,
            sync_popover_open: false,
            sync_btn_rect: None,
            toasts: Default::default(),
            ui_clock_secs: 0.0,
            scroll_input: crate::scroll_input::ScrollInput::default(),
            close_requested_while_hidden: false,
            hidden_pass_asked: false,
            phone_modal_input: String::new(),
            in_chat_search_focus_pending: false,
            vanish_picker_open: false,
            sticker_picker_open: false,
            sticker_tab: StickerTab::Popular,
            sticker_picker_expanded: false,
            sticker_emoji_category: 0,
            sticker_dock_scroll_delta: 0.0,
            sticker_picker_last_rect: None,
            sticker_textures: HashMap::new(),
            texture_lru: crate::media_resources::ResourceLru::new(24 * 1024 * 1024),
            last_frame_textures: HashSet::new(),
            loading_stickers: HashSet::new(),
            failed_stickers: HashMap::new(),
            map_textures: HashMap::new(),
            loading_maps: HashSet::new(),
            failed_maps: HashMap::new(),
            pending_texture_uploads: VecDeque::new(),
            emoji_textures: load_default_emoji_textures(&cc.egui_ctx),
            app_logo_texture: load_app_logo_texture(&cc.egui_ctx),
            app_logo_small_texture: theme::load_app_logo_small_texture(&cc.egui_ctx),
            sticker_store_packs: Vec::new(),
            sticker_store_loading: false,
            sticker_store_attempted: false,
            sticker_store_filter: String::new(),
            sticker_pack_items: FEATURED_PACK_TABS
                .iter()
                .filter_map(|&(cid, _)| builtin_pack_stickers(cid).map(|items| (cid, items)))
                .collect(),
            loading_sticker_packs: HashSet::new(),
            failed_sticker_packs: HashSet::new(),
            pinned_sticker_packs: FEATURED_PACK_TABS
                .iter()
                .map(|&(cid, title)| (cid, title.to_string()))
                .collect(),
            sticker_search_query: String::new(),
            sticker_search_results: Vec::new(),
            sticker_search_loading: false,
            last_sticker_search_dispatched: String::new(),
            last_sticker_search_edit_at: std::time::Instant::now(),
            sticker_suggest_keywords: HashSet::new(),
            composer_sticker_cache: HashMap::new(),
            composer_sticker_loading: HashSet::new(),
            dismissed_sticker_suggest_for: String::new(),
            last_composer_text: String::new(),
            last_composer_edit_at: std::time::Instant::now(),
            composer_focus_pending: false,
            link_metadata_cache: HashMap::new(),
            translate_pending: HashSet::new(),
            translate_generation: HashMap::new(),
            dismissed_link_preview_for: String::new(),
            group_member_search: String::new(),
            privacy_flags: crate::privacy_flag::PrivacyFlags::default(),
            local_wipe_pending: false,
            next_thread_delete_op: 0,
            next_clear_op: 0,
            tombstones: (None, crate::tombstone::Tombstones::default()),
            pin_tracker: crate::pin_pending::PinTracker::default(),
            doc_previews: crate::mem_compact::CompressedTextCache::new(32, 1024 * 1024),
            memory_compact_ticks: 0,
            doc_preview_blobs: crate::mem_compact::BoundedCache::new(4, 4 * 1024 * 1024),
            doc_preview_thumbs: crate::mem_compact::BoundedCache::new(6, 3 * 1024 * 1024),
            saving_media: HashSet::new(),
            active_downloads: std::collections::BTreeMap::new(),
            downloaded_files: crate::downloaded_files::DownloadedFiles::default(),
            save_dialog_open: false,
            allow_quit: false,
            #[cfg(windows)]
            windows_tray: None,
            #[cfg(windows)]
            windows_quit_deadline_secs: None,
            #[cfg(windows)]
            windows_quit_ready: false,
            #[cfg(windows)]
            autostart_enabled: None,
            settings_modal_open: false,
            backup_file: None,
            backup_key: zeroize::Zeroizing::new(String::new()),
            backup_operation: None,
            backup_status: String::new(),
            local_backup: backup_page::BackupPage::default(),
            drive_files: Default::default(),
            relaunch_on_exit: false,
            updated_program: None,
            settings_tab: SettingsTab::General,
            settings_search_query: String::new(),
            settings_save_debounce: Default::default(),
            storage_media_expanded: false,
            notification_authorization: Default::default(),
            settings: loaded_settings,
            update_checking: false,
            update_downloading: false,
            update_progress: None,
            update_status: String::new(),
            update_info: None,
            update_modal_open: false,
            update_banner_dismissed: true,
            update_notices: crate::release_notes::UpdateNotices::default(),
            update_modal_deferred: false,
            update_flow: Default::default(),
            current_release_open: false,
            dev_mode,
            dev_panel_open: false,
            dev_tab: DevTab::Logs,
            selected_log: None,
            scanner_findings: Vec::new(),
            feed_permit: None,
            page: navigation::Page::Messages,
            overlays: overlay::OverlayStack::default(),
            feed_sidebar_open: false,
            contacts_sidebar_open: false,
            feed_modal_tab: FeedModalTab::Profile,
            feed_target_uid: String::new(),
            feed_loading_profile: false,
            feed_profile: None,
            feed_profile_error: None,
            feed_loading_avatars: false,
            feed_avatars: Vec::new(),
            feed_avatars_error: None,
            feed_loading_timeline: false,
            feed_items: Vec::new(),
            feed_friend_profiles: Vec::new(),
            feed_search_query: String::new(),
            feed_pkt_owner_id: String::new(),
            feed_pkt_viewer_id: String::new(),
            feed_pkt_tab: 0,
            feed_pkt_page: 1,
            feed_pkt_count: 20,
            contacts_sub_tab: ContactsSubTab::Friends,
            contacts_search_query: String::new(),
            schedule_custom_input: String::new(),
            phone_sync_progress: 0.0,
            phone_sync_status: String::new(),
            phone_sync_last_report: None,
            saved_modal_open: false,
            reminder_modal_open: false,
            folder_modal_open: false,
            last_synced_icon_unread: None,
            #[cfg(target_os = "linux")]
            tray: tray::spawn(cc.egui_ctx.clone()),
            event_rx: rx,
            event_tx: tx.clone(),
            repaint_ctx: cc.egui_ctx.clone(),
            chat_render_window: (String::new(), CHAT_RENDER_STEP),
            chat_cull: chat_culling::ChatCullView::default(),
            local_history_sequence: 0,
            draft_change_log: Default::default(),
            history_jump: crate::history_jump::JumpState::default(),
            color_emoji: Default::default(),
            ime_active: false,
            ime_just_committed: false,
            ime_is_cjk: false,
            force_scroll_to_bottom: false,
            frame_log: crate::ui_perf::FrameLog::default(),
            deferred_event: None,
            saved_accounts: crate::saved_accounts_cache::SavedAccountsCache::default(),
            chat_data_version: crate::thread_version::ThreadVersion::default(),
            in_chat_filter: crate::in_chat_filter::FilterCache::default(),
            quote_index: crate::quote_index::QuoteIndex::default(),
            member_lookup: crate::member_lookup::MemberLookup::default(),
            filter_check_frames: 0,
            in_chat_db_search: crate::in_chat_db_search::InChatDbSearch::default(),
            persist_ledger: crate::persist_queue::PersistLedger::default(),
            #[cfg(target_os = "windows")]
            win_hwnd: {
                let hwnd = win32_frameless::find_window_hwnd();
                let _ = win32_frameless::install_frameless_subclass(hwnd);
                hwnd
            },
            #[cfg(target_os = "windows")]
            win_maximized: false,
            #[cfg(target_os = "windows")]
            win_restore_rect: None,
            #[cfg(target_os = "windows")]
            win_resize_drag: None,
            app_lock_config,
            app_locked: start_locked,
            app_lock_ui: AppLockUiState {
                focus_requested: start_locked,
                corrupted_config: corrupted,
                ..Default::default()
            },
            archived_state: crate::chat::ArchivedMembershipState::default(),
            archived_ui_rev: 0,
            split_priority_state: crate::chat::SplitPriorityOptimisticState::default(),
            acct: account_state::AccountState {
                thread_data: account_state::ThreadDataState {
                    threads,
                    selected_thread_index,
                    ..Default::default()
                },
                profile: account_state::AccountProfileState {
                    friend_ids,
                    send2me_id,
                    ..Default::default()
                },
                saved: account_state::SavedScheduledState {
                    scheduled_items: crate::scheduler::list_pending_scheduled(&startup_sched_db, None)
                        .unwrap_or_default(),
                    ..Default::default()
                },
                ..Default::default()
            },
        };
        let mut app = app;
        if let Some(notice) = crate::local_backup::take_startup_notice() {
            app.show_toast(notice);
        }
        if session.proxy_blocked() {
            app.show_toast_kind(format!("⚠️ Lỗi cấu hình Proxy: {}", crate::session::PROXY_BLOCKED_NOTICE), toast::ToastKind::Warning);
        }
        let _ = app.reload_custom_sticker_packs();

        // Clean up any leftover `.old` executable from a previous in-place self-update
        if let Ok(exe_path) = std::env::current_exe() {
            let old_path = exe_path.with_extension("exe.old");
            let _ = std::fs::remove_file(&old_path);
            let old_unix = exe_path.with_extension("old");
            let _ = std::fs::remove_file(&old_unix);
        }

        app.publish_known_threads();
        let gui_tx = GuiTx {
            tx,
            ctx: cc.egui_ctx.clone(),
        };
        #[cfg(windows)]
        worker::start_settings_writer(&gui_tx);
        worker::set_receive_beta_updates(app.settings.receive_beta_updates);
        spawn_session_worker(session, gui_tx, cc.egui_ctx.clone());
        ensure_cjk_font(&cc.egui_ctx, thread_texts(&app.acct.thread_data.threads));

        if let Some(wtx) = WORKER_TX.get() {
            if is_logged_in {
                let _ = wtx.send(WorkerCmd::ReconcileOutbox { origin: app.stamp() });
                let _ = wtx.send(WorkerCmd::RefreshThreads);
            } else {
                crate::login_attempt::ATTEMPTS.invalidate_discarding_installed();
                let _ = wtx.send(WorkerCmd::RequestQr);
            }
            let _ = wtx.send(WorkerCmd::CheckForUpdates { silent: true });
        }
        app
    }
}

/// Apply an authoritative server mute snapshot to `muted_threads` and all open threads,
/// matching group and DM ID prefixes consistently.
pub(crate) fn apply_mute_snapshot_to_state(
    muted_threads: &mut HashMap<String, i64>,
    threads: &mut [Thread],
    mut mute_map: HashMap<String, i64>,
    now_ts: i64,
) {
    crate::unread::normalize_muted_threads(&mut mute_map, now_ts);
    *muted_threads = mute_map;
    for t in threads {
        if let Some(until) =
            crate::unread::active_mute_until(muted_threads, &t.id, t.is_group, now_ts)
        {
            t.presentation.muted = true;
            t.unread.muted = true;
            t.unread.muted_until = (until > 0).then_some(until);
        } else {
            t.presentation.muted = false;
            t.unread.muted = false;
            t.unread.muted_until = None;
        }
        t.unread.settings_fresh = true;
        t.unread.fresh = true;
    }
}

/// Apply real-time mute/unmute control events to `muted_threads` and matching threads.
pub(crate) fn apply_mute_events_to_state(
    muted_threads: &mut HashMap<String, i64>,
    threads: &mut [Thread],
    events: Vec<crate::chat::MuteControlEvent>,
) -> bool {
    let mut changed = false;
    for ev in events {
        if ev.muted {
            let until_val = ev
                .settings_until
                .unwrap_or_else(|| ev.muted_until.unwrap_or(-1));
            crate::unread::set_muted_thread(muted_threads, &ev.thread_id, ev.is_group, until_val);
        } else {
            crate::unread::clear_muted_thread(muted_threads, &ev.thread_id, ev.is_group);
        }
        for t in threads.iter_mut().filter(|t| {
            t.is_group == ev.is_group
                && crate::unread::mute_key_matches(&ev.thread_id, &t.id, t.is_group)
        }) {
            t.presentation.muted = ev.muted;
            t.unread.muted = ev.muted;
            t.unread.muted_until = ev.muted_until;
            t.unread.settings_fresh = true;
            t.unread.fresh = true;
        }
        changed = true;
    }
    changed
}

/// Maximum retries after an initial sticker/image download failure (1 initial + 2 retries = 3 attempts).
const MAX_STICKER_FETCH_ATTEMPTS: u8 = 3;
/// Cooldown window before retrying a failed sticker/image download.
const STICKER_RETRY_COOLDOWN: Duration = Duration::from_secs(30);

/// Returns `true` when `key` has not exceeded retry limits and its cooldown elapsed.
pub(crate) fn can_attempt_sticker_fetch(
    failures: &HashMap<String, (u8, std::time::Instant)>,
    key: &str,
    now: std::time::Instant,
) -> bool {
    match failures.get(key) {
        None => true,
        Some(&(attempts, last_fail)) => {
            attempts < MAX_STICKER_FETCH_ATTEMPTS
                && now.saturating_duration_since(last_fail) >= STICKER_RETRY_COOLDOWN
        }
    }
}

/// Canonical cache key for photo/link thumbnails so `.jxl` and `.jpg` variants share one texture and cache file.
pub fn thumb_cache_key(url: &str) -> String {
    let canonical = crate::store::jxl_to_jpg_url(url);
    media_texture_key("thumb_", &canonical)
}

/// Canonical cache key for full-resolution image viewer textures so `.jxl` and `.jpg` share one cache entry.
pub fn hd_cache_key(url: &str) -> String {
    let canonical = crate::store::jxl_to_jpg_url(url);
    media_texture_key("hd_", &canonical)
}

fn media_texture_key(prefix: &str, url: &str) -> String {
    let hash = crate::crypto::md5_hex(url);
    if url.starts_with("backup-media:") {
        BACKUP_MEDIA_SCOPE.with(|scope| format!("{prefix}backup_{}_{hash}", scope.borrow().generation))
    } else {
        format!("{prefix}{hash}")
    }
}

fn retire_backup_media_scope() {
    backup_media_scope()
        .retired
        .store(true, std::sync::atomic::Ordering::SeqCst);
}

fn backup_media_scope() -> std::sync::Arc<BackupMediaScope> {
    BACKUP_MEDIA_SCOPE.with(|scope| scope.borrow().clone())
}

fn set_backup_media_scope(account_id: &str) {
    retire_backup_media_scope();
    BACKUP_MEDIA_SCOPE.with(|scope| {
        let generation = scope.borrow().generation.wrapping_add(1);
        scope.replace(std::sync::Arc::new(BackupMediaScope {
            account_id: account_id.to_owned(),
            generation,
            retired: Default::default(),
        }));
    });
}

/// Returns `true` when `key` has reached `MAX_STICKER_FETCH_ATTEMPTS`.
pub(crate) fn is_sticker_fetch_exhausted(
    failures: &HashMap<String, (u8, std::time::Instant)>,
    key: &str,
) -> bool {
    failures
        .get(key)
        .is_some_and(|&(attempts, _)| attempts >= MAX_STICKER_FETCH_ATTEMPTS)
}

/// Records a sticker/image fetch failure with timestamp and capped attempt count.
pub(crate) fn record_sticker_fetch_failure(
    failures: &mut HashMap<String, (u8, std::time::Instant)>,
    key: &str,
    now: std::time::Instant,
) {
    let entry = failures.entry(key.to_string()).or_insert((0, now));
    entry.0 = entry.0.saturating_add(1);
    entry.1 = now;
}

/// Maximum decoded non-call textures uploaded per frame so bulk arrivals never hitch the UI thread.
pub(crate) const MAX_TEXTURE_UPLOADS_PER_FRAME: usize = 12;

/// Returns `true` when `key` belongs to live call video/audio-overlay frames uploaded immediately.
pub(crate) fn is_call_texture_key(key: &str) -> bool {
    key.starts_with("call_")
}

/// Handles a failed download, marking `permanent` failures exhausted immediately.
pub(crate) fn handle_sticker_fetch_failure_ex(
    loading: &mut HashSet<String>,
    failures: &mut HashMap<String, (u8, std::time::Instant)>,
    key: &str,
    now: std::time::Instant,
    permanent: bool,
) -> bool {
    if is_call_texture_key(key) {
        loading.remove(key);
        return key.starts_with("call_remote_video");
    }
    if permanent {
        failures.insert(key.to_string(), (MAX_STICKER_FETCH_ATTEMPTS, now));
        return false;
    }
    record_sticker_fetch_failure(failures, key, now);
    false
}

/// Releases cooled non-call failed keys from `loading` when retries remain, leaving exhausted keys blocked.
pub(crate) fn release_cooled_failed_stickers_with_elapsed<F>(
    loading: &mut HashSet<String>,
    failures: &HashMap<String, (u8, std::time::Instant)>,
    mut elapsed_fn: F,
) where
    F: FnMut(std::time::Instant) -> Duration,
{
    loading.retain(|key| match failures.get(key.as_str()) {
        None => true,
        Some(&(attempts, last_fail)) => {
            attempts >= MAX_STICKER_FETCH_ATTEMPTS || elapsed_fn(last_fail) < STICKER_RETRY_COOLDOWN
        }
    });
}

const MAX_PENDING_TEXTURE_UPLOADS: usize = 32;

/// Enqueues a decoded texture upload, replacing any stale queued payload for the same `key`,
/// and evicting the oldest queued payload if the queue exceeds [`MAX_PENDING_TEXTURE_UPLOADS`].
pub(crate) fn push_pending_texture_upload<T>(
    queue: &mut VecDeque<(String, T)>,
    key: String,
    payload: T,
) -> Option<String> {
    if let Some((_, existing)) = queue.iter_mut().find(|(k, _)| k == &key) {
        *existing = payload;
        return None;
    }
    let evicted = if queue.len() >= MAX_PENDING_TEXTURE_UPLOADS {
        queue.pop_front().map(|(k, _)| k)
    } else {
        None
    };
    queue.push_back((key, payload));
    evicted
}

/// Drains at most `limit` queued uploads and returns whether additional items remain queued.
pub(crate) fn take_pending_upload_batch<T>(
    queue: &mut VecDeque<(String, T)>,
    limit: usize,
) -> (Vec<(String, T)>, bool) {
    let take_n = queue.len().min(limit);
    let mut batch = Vec::with_capacity(take_n);
    for _ in 0..take_n {
        if let Some(item) = queue.pop_front() {
            batch.push(item);
        }
    }
    (batch, !queue.is_empty())
}

/// Stores an uploaded texture in the cache, protected from LRU eviction until its first paint.
pub(super) fn install_uploaded_texture<T>(
    textures: &mut HashMap<String, T>,
    texture_lru: &mut crate::media_resources::ResourceLru,
    last_frame_textures: &mut HashSet<String>,
    loading_stickers: &mut HashSet<String>,
    (key, tex, bytes): (String, T, u64),
    protect_call_frame: bool,
) {
    loading_stickers.remove(&key);
    insert_texture_with_lru(
        textures,
        texture_lru,
        last_frame_textures,
        key,
        tex,
        bytes,
        protect_call_frame,
    );
}

thread_local! {
    static FRAME_TOUCHED_TEXTURES: std::cell::RefCell<HashSet<String>> =
        std::cell::RefCell::new(HashSet::new());
    static BACKUP_MEDIA_SCOPE: std::cell::RefCell<std::sync::Arc<BackupMediaScope>> =
        std::cell::RefCell::new(std::sync::Arc::new(BackupMediaScope {
            account_id: String::new(),
            generation: 0,
            retired: Default::default(),
        }));
}

pub(crate) fn mark_texture_used(key: &str) {
    FRAME_TOUCHED_TEXTURES.with(|cell| {
        if let Ok(mut set) = cell.try_borrow_mut() {
            set.insert(key.to_owned());
        }
    });
}

fn drain_frame_touched_textures() -> HashSet<String> {
    FRAME_TOUCHED_TEXTURES.with(|cell| {
        cell.try_borrow_mut()
            .map(|mut set| std::mem::take(&mut *set))
            .unwrap_or_default()
    })
}

pub(super) const CALL_REMOTE_VIDEO_KEYS: [&str; 6] = [
    "call_remote_video",
    "call_remote_video_1",
    "call_remote_video_2",
    "call_remote_video_3",
    "call_remote_video_4",
    "call_remote_video_5",
];

/// Inserts or replaces a texture in both `textures` and `texture_lru`, protected until its first
/// paint (see [`crate::media_resources::ResourceLru::insert_until_painted`]); active call video
/// frames are also marked used so `render_call_overlay` keeps them across frames.
pub(super) fn insert_texture_with_lru<T>(
    textures: &mut HashMap<String, T>,
    texture_lru: &mut crate::media_resources::ResourceLru,
    last_frame_textures: &mut HashSet<String>,
    key: String,
    tex: T,
    bytes: u64,
    protect_call_frame: bool,
) {
    textures.insert(key.clone(), tex);
    if protect_call_frame && key.starts_with("call_") {
        mark_texture_used(&key);
    }
    for evicted_key in texture_lru.insert_until_painted(key, bytes, last_frame_textures) {
        textures.remove(&evicted_key);
    }
}

/// Removes a cached texture from `textures`, `texture_lru`, and `last_frame_textures`.
pub(super) fn remove_cached_texture<T>(
    textures: &mut HashMap<String, T>,
    texture_lru: &mut crate::media_resources::ResourceLru,
    last_frame_textures: &mut HashSet<String>,
    key: &str,
) {
    textures.remove(key);
    texture_lru.remove(key);
    last_frame_textures.remove(key);
}

/// Clears remote call video textures (and local preview when `include_local` is true) from
/// both `textures` and `texture_lru` so stale frame byte counts do not leak across calls.
pub(super) fn clear_call_video_textures<T>(
    textures: &mut HashMap<String, T>,
    texture_lru: &mut crate::media_resources::ResourceLru,
    last_frame_textures: &mut HashSet<String>,
    include_local: bool,
) {
    for key in CALL_REMOTE_VIDEO_KEYS {
        remove_cached_texture(textures, texture_lru, last_frame_textures, key);
    }
    if include_local {
        remove_cached_texture(textures, texture_lru, last_frame_textures, "call_local_video");
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CameraReadiness {
    Ready,
    MissingFfmpeg,
    NoCameraDevice,
}

/// Evaluates whether local camera capture is ready given FFmpeg availability and camera list.
pub(super) fn evaluate_camera_readiness(ffmpeg_ok: bool, cams: &[String]) -> CameraReadiness {
    if !ffmpeg_ok {
        CameraReadiness::MissingFfmpeg
    } else if cams.is_empty() {
        CameraReadiness::NoCameraDevice
    } else {
        CameraReadiness::Ready
    }
}

/// Computes the next `cam_enabled` state on camera toggle and returns the failure reason when
/// enabling is blocked locally so callers skip redundant `SetCallMediaState(false)` signaling.
pub(super) fn next_camera_toggle_state(
    current_enabled: bool,
    readiness: CameraReadiness,
) -> (bool, Option<CameraReadiness>) {
    if current_enabled {
        (false, None)
    } else if readiness == CameraReadiness::Ready {
        (true, None)
    } else {
        (false, Some(readiness))
    }
}

/// Computes initial `cam_enabled` for an incoming call without blocking the UI event loop.
pub(super) fn incoming_initial_cam_enabled(
    is_video: bool,
    ffmpeg_ok: bool,
    cams: &[String],
    scanning: bool,
) -> bool {
    is_video && ffmpeg_ok && (scanning || !cams.is_empty())
}

/// Formats the call toolbar camera label without masking an empty camera list as an active default.
pub(super) fn format_call_camera_label<'a>(
    selected_camera: &'a str,
    cams: &'a [String],
    scanning: bool,
) -> &'a str {
    if !selected_camera.is_empty() {
        selected_camera
    } else if let Some(first) = cams.first() {
        first.as_str()
    } else if scanning {
        "Đang quét…"
    } else {
        "Không có camera"
    }
}

fn enqueue_fetch_cmd(
    loading_stickers: &mut HashSet<String>,
    failed_stickers: &HashMap<String, (u8, std::time::Instant)>,
    key: String,
    cmd: WorkerCmd,
) {
    if loading_stickers.contains(&key)
        || !can_attempt_sticker_fetch(failed_stickers, &key, std::time::Instant::now())
    {
        return;
    }
    if WORKER_TX.get().is_some_and(|tx| tx.send(cmd).is_ok()) {
        loading_stickers.insert(key);
    }
}

/// Queues a worker download for a sticker/avatar/thumbnail without borrowing the full `ZaloGuiApp`.
pub(crate) fn queue_sticker_fetch(
    sticker_textures: &HashMap<String, TextureHandle>,
    loading_stickers: &mut HashSet<String>,
    failed_stickers: &HashMap<String, (u8, std::time::Instant)>,
    key: String,
    url: String,
) {
    if sticker_textures.contains_key(&key) {
        mark_texture_used(&key);
        return;
    }
    if url.is_empty() {
        return;
    }
    let cmd = if let Some(media_id) = url.strip_prefix("backup-media:") {
        let scope = backup_media_scope();
        if !scope.is_current() || scope.account_id.is_empty() {
            return;
        }
        WorkerCmd::FetchBackupImage {
            scope,
            key: key.clone(),
            media_id: media_id.to_owned(),
        }
    } else {
        WorkerCmd::FetchStickerImage { scope: backup_media_scope(), key: key.clone(), url }
    };
    enqueue_fetch_cmd(loading_stickers, failed_stickers, key, cmd);
}

/// Queues background hydration of a ZInstant PC HTML OA card without borrowing `ZaloGuiApp`.
pub(crate) fn queue_zinstant_fetch(
    loading_stickers: &mut HashSet<String>,
    failed_stickers: &HashMap<String, (u8, std::time::Instant)>,
    msg_id: String,
    url: String,
    base_card: crate::chat::OaRichCard,
) {
    if msg_id.is_empty() || url.is_empty() {
        return;
    }
    let key = format!("zinst_{msg_id}");
    enqueue_fetch_cmd(
        loading_stickers,
        failed_stickers,
        key,
        WorkerCmd::FetchZInstantCard {
            msg_id,
            url,
            base_card,
        },
    );
}

/// Emit a masked or unmasked corner popup and OS banner without borrowing `self.acct.thread_data.threads`.
#[allow(clippy::too_many_arguments)]
fn push_thread_chat_notification(
    thread: &Thread,
    sender_raw: &str,
    text_raw: &str,
    unread_count: usize,
    should_mask: bool,
    tray_bubble_mode: TrayBubbleMode,
    sticker_textures: &HashMap<String, TextureHandle>,
    loading_stickers: &mut HashSet<String>,
    failed_stickers: &HashMap<String, (u8, std::time::Instant)>,
    incoming_popup: &mut Option<IncomingPopupState>,
    chat_banners: &mut Vec<(String, String)>,
) {
    match tray_bubble_mode {
        TrayBubbleMode::Off => {
            *incoming_popup = None;
        }
        TrayBubbleMode::Simple => {
            let simple_body = format_simple_tray_notification(unread_count);
            *incoming_popup = Some(IncomingPopupState::new(
                thread.id.clone(),
                "1807zalo".to_string(),
                simple_body.clone(),
                None,
                thread.is_group,
                unread_count,
            ));
            chat_banners.push(("1807zalo".to_string(), simple_body));
        }
        TrayBubbleMode::Full => {
            let (sender_label, preview_short) = format_incoming_notification_text(
                &thread.name,
                thread.is_group,
                sender_raw,
                text_raw,
            );
            let raw_avt = thread.avatar.clone().filter(|u| !u.trim().is_empty());
            let (title, body, avt_url) = mask_chat_notification_payload(
                should_mask,
                &sender_label,
                &preview_short,
                raw_avt,
                unread_count,
            );
            if let Some(ref url) = avt_url {
                let tex_key = thumb_cache_key(url);
                queue_sticker_fetch(
                    sticker_textures,
                    loading_stickers,
                    failed_stickers,
                    tex_key,
                    url.clone(),
                );
            }
            let (popup_title, popup_text) = if should_mask {
                (title.clone(), body.clone())
            } else if text_raw.trim().is_empty() {
                (thread.name.clone(), preview_short)
            } else {
                (thread.name.clone(), text_raw.to_string())
            };
            let mut popup = IncomingPopupState::new(
                thread.id.clone(),
                popup_title,
                popup_text,
                avt_url,
                thread.is_group,
                unread_count,
            );
            popup.private = should_mask;
            if thread.is_group && !should_mask {
                popup.sender = sender_raw.trim().to_string();
            }
            popup_state::deliver(incoming_popup, popup);
            chat_banners.push((title, body));
        }
    }
}

/// What `handle_events` does after one event.
enum EventFlow {
    /// Take the next event.
    Next,
    /// Stop draining for this frame; the frame counters are still recorded (Windows quit flush).
    #[cfg(windows)]
    Stop,
    /// Leave `handle_events` at once, without recording the frame counters.
    Exit,
}

/// How a thread batch event was delivered, read before the event is consumed.
#[derive(Clone, Copy)]
struct ThreadDelivery {
    startup_summaries: bool,
    live_delivery: bool,
    is_history_delivery: bool,
    history_user_initiated: bool,
    history_window_edge: Option<i64>,
}

impl ZaloGuiApp {
    /// Checks FFmpeg availability and discovered camera devices, displaying a distinct toast
    /// when FFmpeg is absent versus when no local camera device is detected.
    pub(super) fn probe_local_camera_readiness(&mut self, call_start: bool) -> CameraReadiness {
        let ff_ok = crate::media::is_ffmpeg_available();
        if !ff_ok {
            let msg = if call_start {
                "⚠️ Không tìm thấy ffmpeg để bật Camera (cài bằng: winget install Gyan.FFmpeg hoặc đặt FFMPEG_PATH)"
            } else {
                "⚠️ Cần cài đặt ffmpeg để bật Camera (winget install Gyan.FFmpeg hoặc đặt FFMPEG_PATH)"
            };
            self.show_toast(msg);
            return CameraReadiness::MissingFfmpeg;
        }
        let (_, cams) = crate::media::list_media_devices(false);
        let readiness = evaluate_camera_readiness(true, &cams);
        if readiness == CameraReadiness::NoCameraDevice {
            let _ = crate::media::list_media_devices_nonblocking(true);
            let msg = if call_start {
                "⚠️ Không phát hiện thiết bị Camera trên máy — đang gọi không hình"
            } else {
                "⚠️ Không tìm thấy thiết bị Camera nào trên máy (kiểm tra kết nối hoặc bấm Quét lại)"
            };
            self.show_toast(msg);
        }
        readiness
    }

    /// Initializes the call overlay and dispatches `WorkerCmd::StartCall` with consistent
    /// camera readiness checks across header buttons and call-again bubble actions.
    pub(super) fn start_outgoing_call(
        &mut self,
        partner_id: String,
        partner_name: String,
        is_video: bool,
        is_group: bool,
        state_label: String,
    ) {
        if self.send_gate_closed() {
            return;
        }
        let can_cam = if is_video {
            self.probe_local_camera_readiness(true) == CameraReadiness::Ready
        } else {
            false
        };
        self.active_call = Some(ActiveCallOverlay::new(
            partner_id.clone(),
            partner_name.clone(),
            is_video,
            is_group,
            state_label,
            can_cam,
            false,
        ));
        if let Some(tx) = WORKER_TX.get() {
            let _ = tx.send(WorkerCmd::StartCall {
                origin: crate::account_manager::AccountStamp::new(self.user_uin.clone(), self.active_account_epoch),
                partner_id,
                partner_name,
                partner_avatar: None,
                is_video,
                is_group,
            });
        }
    }

    /// Opens the direct image print modal and starts loading the full-resolution photo off-thread.
    pub(super) fn open_image_print_modal(
        &mut self,
        url: String,
        fallback_url: Option<String>,
        title: String,
    ) {
        self.next_print_request_id = self.next_print_request_id.wrapping_add(1).max(1);
        let request_id = self.next_print_request_id;
        let clean_title = if title.trim().is_empty() {
            "Hình ảnh".to_string()
        } else {
            title.trim().to_string()
        };
        let mut options = self.settings.print_options.clone();
        options.reset_per_photo_transforms();
        options.copies = options.clamped_copies();
        options.scale_percent = options.clamped_scale_percent();
        self.acct.dialogs.image_print_modal = Some(ImagePrintModal {
            request_id,
            needs_focus: true,
            url: url.clone(),
            fallback_url: fallback_url.clone(),
            title: clean_title,
            loading: true,
            printing: false,
            exporting: false,
            show_margin_guide: false,
            show_advanced: false,
            error: None,
            printers: Vec::new(),
            options,
            image_bytes: None,
            image_dims: None,
            preview_source: None,
            preview_key: None,
            preview_tex: None,
        });

        let dispatched = WORKER_TX.get().is_some_and(|tx| {
            tx.send(WorkerCmd::LoadPrintPreview {
                request_id,
                url,
                fallback_url,
                backup_scope: backup_media_scope(),
            })
            .is_ok()
        });
        if !dispatched {
            if let Some(modal) = self.acct.dialogs.image_print_modal.as_mut() {
                modal.loading = false;
                modal.error = Some("Không thể khởi động tác vụ nạp ảnh để in".to_string());
            }
        }
    }

    /// Ask the worker to save a photo/video into the configured download directory, ignoring
    /// repeat clicks while the same URL is still being saved.
    pub(super) fn save_media(&mut self, url: String, file_name: String) {
        self.save_media_with_cache(url, file_name, None);
    }

    /// Ask the worker to save a photo/video into the configured download directory, reusing
    /// `cached_path` when available so playback caches are copied off the UI thread.
    pub(super) fn save_media_with_cache(
        &mut self,
        url: String,
        file_name: String,
        cached_path: Option<std::path::PathBuf>,
    ) {
        let track_key = if url.is_empty() {
            cached_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        } else {
            url.clone()
        };
        if !track_key.is_empty() && self.saving_media.contains(&track_key) {
            self.show_toast("Đang tải, vui lòng chờ…");
            return;
        }
        let retry = (!url.is_empty() && cached_path.is_none()).then(|| RetryAction::SaveMedia {
            url: url.clone(),
            file_name: file_name.clone(),
        });
        if WORKER_TX.get().is_some_and(|tx| {
            tx.send(WorkerCmd::SaveMedia {
                url: track_key.clone(),
                file_name,
                download_dir: self.settings.download_dir.clone(),
                cached_path,
                backup_scope: backup_media_scope(),
            })
            .is_ok()
        }) {
            if !track_key.is_empty() {
                self.saving_media.insert(track_key);
            }
            self.show_toast("Đang lưu tập tin về máy…");
        } else {
            self.show_error_toast("Không thể khởi động tác vụ lưu tập tin", retry);
        }
    }

    /// Queues a worker download for a sticker/avatar/thumbnail once retry backoff allows it.
    pub(super) fn request_sticker_image(&mut self, key: String, url: String) {
        queue_sticker_fetch(
            &self.sticker_textures,
            &mut self.loading_stickers,
            &self.failed_stickers,
            key,
            url,
        );
    }

    pub(super) fn refresh_cached_palette(&mut self) {
        let mut pal = ThemePalette::load_with_custom_override(self.dark_mode);
        pal.apply_custom_colors(
            self.settings.custom_primary_color.as_deref(),
            self.settings.custom_accent_color.as_deref(),
            self.settings.custom_bubble_out_bg.as_deref(),
            self.settings.custom_bubble_in_bg.as_deref(),
        );
        self.cached_palette = pal;
    }

    fn palette(&self) -> ThemePalette {
        self.cached_palette
    }

    pub(super) fn anim_value(&self, ctx: &egui::Context, id: egui::Id, target: f32, base_secs: f32) -> f32 {
        crate::gui::theme::animate_value_scaled(
            ctx,
            id,
            target,
            base_secs,
            self.settings.animations_enabled,
            self.settings.normalized_animation_speed(),
        )
    }

    pub(super) fn anim_bool(&self, ctx: &egui::Context, id: egui::Id, value: bool, base_secs: f32) -> f32 {
        crate::gui::theme::animate_bool_scaled(
            ctx,
            id,
            value,
            base_secs,
            self.settings.animations_enabled,
            self.settings.normalized_animation_speed(),
        )
    }

    pub(super) fn reload_custom_sticker_packs(&mut self) -> usize {
        let packs = load_custom_sticker_packs();
        let count = packs.len();
        for p in packs {
            if !self
                .pinned_sticker_packs
                .iter()
                .any(|(cid, _)| *cid == p.cate_id)
            {
                self.pinned_sticker_packs.push((p.cate_id, p.name.clone()));
            }
            if let Some(items) = builtin_pack_stickers(p.cate_id) {
                self.sticker_pack_items.insert(p.cate_id, items);
            }
        }
        count
    }

    pub(super) fn refresh_scheduled_items(&mut self) {
        self.request_store_read(crate::store_reads::StoreReadKind::Scheduled { announce_sent: false });
    }

    /// Queue a display read on the store writer; the result comes back as
    /// [`GuiEvent::StoreReadDone`] stamped with the current account turn.
    fn request_store_read(&self, kind: crate::store_reads::StoreReadKind) {
        if !crate::account_manager::is_safe_uin(&self.user_uin) {
            return;
        }
        let origin = self.stamp();
        let db = crate::store::db_path_for_account(&origin.uin);
        let account = origin.uin.clone();
        let tx = self.event_tx.clone();
        let ctx = self.repaint_ctx.clone();
        let job_kind = kind.clone();
        crate::store_jobs::shared().submit_with_reply(
            db,
            "gui::store_read",
            move |st| crate::store_reads::run(job_kind, st, &account),
            move |result| {
                let event = GuiEvent::StoreReadDone {
                    origin,
                    kind,
                    result: result.map_err(|e| e.to_string()),
                };
                if tx.send(event).is_err() {
                    crate::logger::log_error("gui::store_read", "GUI event channel closed");
                }
                ctx.request_repaint();
            },
        );
    }

    /// Queue a write on the store writer. It lands in the database of the account that asked;
    /// the outcome comes back as [`GuiEvent::StoreWriteDone`] stamped with this account turn.
    /// Returns `false` (nothing queued) when the account id is not safe to use as a path.
    fn request_store_write(&self, kind: crate::store_writes::StoreWriteKind) -> bool {
        if !crate::account_manager::is_safe_uin(&self.user_uin) {
            return false;
        }
        let origin = self.stamp();
        let db = crate::store::db_path_for_account(&origin.uin);
        let tx = self.event_tx.clone();
        let ctx = self.repaint_ctx.clone();
        let job_kind = kind.clone();
        crate::store_jobs::shared().submit_with_reply(
            db,
            "gui::store_write",
            move |st| crate::store_writes::run(&job_kind, st),
            move |result| {
                let event = GuiEvent::StoreWriteDone { origin, kind, result: result.map_err(|e| e.to_string()) };
                if tx.send(event).is_err() {
                    crate::logger::log_error("gui::store_write", "GUI event channel closed");
                }
                ctx.request_repaint();
            },
        );
        true
    }

    /// [`Self::request_store_write`] for a schedule or reminder button: one at a time per
    /// account. Returns `false` (and says so) while the previous one is not back.
    fn queue_dialog_write(&mut self, kind: crate::store_writes::StoreWriteKind) -> bool {
        if self.dialog_write_busy() {
            return false;
        }
        let queued = self.request_store_write(kind);
        if queued {
            self.acct.dialogs.store_writes_in_flight += 1;
        }
        queued
    }

    /// Whether a schedule or reminder write is still on its way; shows a toast if so.
    fn dialog_write_busy(&mut self) -> bool {
        let busy = self.acct.dialogs.store_writes_in_flight > 0;
        if busy {
            self.show_toast_kind("Đang lưu thao tác trước. Hãy thử lại sau giây lát.", toast::ToastKind::Warning);
        }
        busy
    }

    /// Apply a [`GuiEvent::StoreWriteDone`]: the toasts and dialog changes the old synchronous
    /// writes showed. Lists are re-read after every schedule write, failed or not.
    fn apply_store_write(
        &mut self,
        origin: &crate::account_manager::AccountStamp,
        kind: crate::store_writes::StoreWriteKind,
        result: Result<crate::store_writes::StoreWritten, String>,
    ) {
        use crate::store_writes::{StoreWriteKind, StoreWritten};
        if !crate::store_reads::applies(origin, &self.user_uin, self.active_account_epoch) {
            return;
        }
        if !matches!(kind, StoreWriteKind::GroupNote { .. }) {
            self.acct.dialogs.store_writes_in_flight = self.acct.dialogs.store_writes_in_flight.saturating_sub(1);
        }
        match (kind, result) {
            (StoreWriteKind::ScheduleAdd { thread_name, deliver_at, text, .. }, Ok(_)) => {
                if crate::store_writes::schedule_save_clears_composer(&text, &self.acct.composer.input_message) {
                    self.acct.composer.input_message.clear();
                }
                self.refresh_scheduled_items();
                self.show_toast(format!(
                    "✅ Đã hẹn giờ gửi tới {thread_name} lúc {}",
                    crate::scheduler::format_schedule_time(deliver_at)
                ));
            }
            (StoreWriteKind::ScheduleAdd { .. }, Err(e)) => {
                self.show_error_toast(format!("⚠️ Lỗi đặt lịch hẹn giờ: {e}"), None);
            }
            (StoreWriteKind::ScheduleUpdate { deliver_at, text, .. }, Ok(StoreWritten::ScheduleUpdated(true))) => {
                if crate::store_writes::schedule_save_clears_composer(&text, &self.acct.composer.input_message) {
                    self.acct.composer.input_message.clear();
                }
                self.refresh_scheduled_items();
                self.show_toast(format!(
                    "✅ Đã cập nhật lịch gửi lúc {}",
                    crate::scheduler::format_schedule_time(deliver_at)
                ));
            }
            (StoreWriteKind::ScheduleUpdate { .. }, Ok(_)) => {
                self.refresh_scheduled_items();
                self.show_toast_kind(
                    "⚠️ Không thể cập nhật: tin nhắn đang gửi hoặc không còn trong hàng đợi.",
                    toast::ToastKind::Warning,
                );
            }
            (StoreWriteKind::ScheduleUpdate { .. }, Err(e)) => {
                self.show_error_toast(format!("⚠️ Lỗi cập nhật lịch hẹn: {e}"), None);
            }
            (StoreWriteKind::ScheduleCancel { .. }, result) => {
                match result {
                    Ok(StoreWritten::ScheduleCancelled(true)) => self.show_toast("Đã hủy tin nhắn hẹn giờ"),
                    Ok(_) => self.show_toast("Không tìm thấy tin nhắn có thể hủy"),
                    Err(error) => self.show_toast(error),
                }
                self.refresh_scheduled_items();
            }
            (StoreWriteKind::ReminderAdd { thread_id, msg_id, due_at, now_sec, .. }, Ok(_)) => {
                let picked = self.acct.dialogs.remind_pick_msg.as_ref().map(|(t, m, _)| (t.as_str(), m.as_str()));
                if crate::store_writes::reminder_save_closes_picker(&thread_id, &msg_id, picked) {
                    self.acct.dialogs.remind_pick_msg = None;
                    self.acct.dialogs.remind_custom_open = false;
                    self.acct.dialogs.remind_custom_input.clear();
                }
                self.refresh_draft_reminder_cache();
                self.show_toast(format!(
                    "⏰ Sẽ nhắc lại lúc {}",
                    crate::scheduler::format_reminder_time(due_at, now_sec)
                ));
            }
            (StoreWriteKind::ReminderAdd { .. }, Err(e)) => {
                self.show_toast_kind(format!("⚠️ {e}"), toast::ToastKind::Warning);
            }
            (StoreWriteKind::GroupNote { thread_id, text, .. }, Ok(_)) => {
                let current = self.acct.workspace.group_note_drafts.get(&thread_id).map(String::as_str);
                if crate::store_writes::group_note_save_settles(&text, current) {
                    let saved_at = crate::clock::message_time(chrono::Local::now().timestamp_millis());
                    self.acct.workspace.group_note_saved_label.insert(thread_id.clone(), format!("Đã lưu {saved_at}"));
                    self.acct.workspace.group_note_edited_at.remove(&thread_id);
                }
            }
            (StoreWriteKind::GroupNote { .. }, Err(_)) => {
                crate::logger::log_error("gui::group_note", "group note flush failed; kept pending");
            }
        }
    }

    /// Apply a [`GuiEvent::StoreReadDone`]. A failed read keeps the old behaviour of each list:
    /// scheduled and saved lists empty, label counts unchanged, no due toast, no edit history.
    fn apply_store_read(
        &mut self,
        origin: &crate::account_manager::AccountStamp,
        kind: crate::store_reads::StoreReadKind,
        result: Result<crate::store_reads::StoreRead, String>,
    ) {
        use crate::store_reads::{StoreRead, StoreReadKind};
        if !crate::store_reads::applies(origin, &self.user_uin, self.active_account_epoch) {
            return;
        }
        let announce_kind = kind.clone();
        match (kind, result) {
            (_, Ok(StoreRead::Scheduled(rows))) => {
                let announce = crate::store_reads::announces_auto_send(&announce_kind, self.acct.saved.scheduled_items.len(), rows.len());
                self.acct.saved.scheduled_items = rows;
                if announce {
                    if self.settings.enable_notifications && self.settings.play_notification_sound {
                        crate::media::play_notification_chime();
                    }
                    self.show_toast("⏰ Đã gửi tự động tin nhắn hẹn giờ / nhắc hẹn");
                }
            }
            (_, Ok(StoreRead::Saved(rows))) => self.acct.saved.saved_items = rows,
            (_, Ok(StoreRead::DueSaved(due))) => {
                for s in due {
                    self.show_toast(format!("⏰ Đã lưu tới hạn ({}): {}", crate::scheduler::format_schedule_time(s.due_at), crate::saved_view::view(&s).body.chars().take(60).collect::<String>()));
                }
            }
            (_, Ok(StoreRead::LabelUsage(usage))) => {
                self.apply_label_usage(&origin.uin, usage);
            }
            (_, Ok(StoreRead::EditHistory { msg_id, rows })) => {
                self.acct.thread_data.edit_history_cache.insert(msg_id, rows);
            }
            (_, Ok(StoreRead::DraftsReminders { change_mark, drafts, reminders })) => {
                crate::thread_draft::apply_loaded_drafts(
                    &mut crate::thread_draft::DraftMaps {
                        text: &mut self.acct.drafts.draft_map,
                        reply: &mut self.acct.drafts.draft_reply_map,
                        threads: &mut self.acct.drafts.draft_threads,
                    },
                    drafts,
                    &self.draft_change_log,
                    change_mark,
                );
                self.acct.saved.reminder_items = reminders;
            }
            (_, Ok(StoreRead::GroupWatch { thread_id, added, keywords })) => {
                if added.is_some_and(|kw| crate::store_reads::watch_list_lacks(&keywords, &kw)) {
                    self.show_toast_kind("Từ khóa đã có hoặc lưu thất bại", toast::ToastKind::Warning);
                }
                self.acct.workspace.group_watch_cache.insert(thread_id, keywords);
            }
            (StoreReadKind::GroupWatch { added, .. }, Err(_)) => {
                if added.is_some() {
                    self.show_toast_kind("Từ khóa đã có hoặc lưu thất bại", toast::ToastKind::Warning);
                }
            }
            (_, Ok(StoreRead::DeleteThreadConfirm { thread_id, thread_name, is_group, last_msg_id, scheduled })) => {
                self.acct.dialogs.pending_delete_thread = Some((thread_id, thread_name, is_group, last_msg_id, Some(scheduled)));
            }
            (StoreReadKind::DeleteThreadConfirm { thread_id, thread_name, is_group, last_msg_id }, Err(_)) => {
                self.acct.dialogs.pending_delete_thread = Some((thread_id, thread_name, is_group, last_msg_id, None));
            }
            (StoreReadKind::DraftsReminders { .. }, Err(_)) => {
                self.acct.drafts.draft_threads.clear();
                self.acct.saved.reminder_items.clear();
            }
            (StoreReadKind::EditHistory { msg_id }, Err(_)) => {
                self.acct.thread_data.edit_history_cache.insert(msg_id, Vec::new());
            }
            (StoreReadKind::Scheduled { .. }, Err(_)) => self.acct.saved.scheduled_items.clear(),
            (StoreReadKind::Saved, Err(_)) => self.acct.saved.saved_items.clear(),
            (StoreReadKind::DueSaved { .. } | StoreReadKind::LabelUsage, Err(_)) => {}
        }
    }
    /// Drop what the GUI still holds for a conversation whose local data was just deleted
    /// (scheduled, saved, draft and reminder lists, label links, script caches). A script editor
    /// opened for that conversation is closed, so its script can never be run in another one;
    /// an editor for any other conversation keeps its unsaved text.
    fn forget_deleted_thread_data(&mut self, thread_id: &str) {
        self.refresh_scheduled_items();
        self.refresh_saved_items();
        self.draft_change_log.note_change(thread_id);
        self.refresh_draft_reminder_cache();
        self.acct.drafts.draft_map.remove(thread_id);
        self.acct.drafts.draft_reply_map.remove(thread_id);
        self.acct.saved.reminder_due_pending.retain(|r| r.thread_id != thread_id);
        self.acct.profile.shared_labels.threads.remove(thread_id);
        self.refresh_label_usage();
        self.acct.thread_data.thread_list_cache = None;
        self.acct.workspace.script_list_cache.remove(thread_id);
        self.acct.workspace.script_logs_cache.remove(thread_id);
        self.acct.workspace.script_panels.forget(thread_id);
        if self.acct.workspace.script_editor_thread == thread_id {
            self.acct.workspace.script_tab = 0;
            self.acct.workspace.script_editing_id = None;
            self.acct.workspace.script_editor_thread.clear();
            self.acct.workspace.script_name_draft.clear();
            self.acct.workspace.script_trigger_draft = "manual".to_string();
            self.acct.workspace.script_arg_draft.clear();
            self.acct.workspace.script_code_draft.clear();
            self.acct.workspace.script_output.clear();
        }
        self.acct.workspace.group_note_drafts.remove(thread_id);
        self.acct.workspace.group_note_loaded.remove(thread_id);
        self.acct.workspace.group_note_edited_at.remove(thread_id);
        self.acct.workspace.group_note_save_retry_at.remove(thread_id);
        self.acct.workspace.group_note_saved_label.remove(thread_id);
        self.acct.workspace.group_note_loading.remove(thread_id);
        self.acct.workspace.group_note_load_error.remove(thread_id);
        self.acct.workspace.group_watch_cache.remove(thread_id);
        if self.acct.dialogs.remind_pick_msg.as_ref().is_some_and(|(tid, _, _)| tid == thread_id) {
            self.acct.dialogs.remind_pick_msg = None;
            self.acct.dialogs.remind_custom_open = false;
            self.acct.dialogs.remind_custom_input.clear();
        }
    }
    /// Tải lại hộp Đã lưu từ DB acc hiện tại (WaveA2).
    pub(super) fn refresh_saved_items(&mut self) {
        self.request_store_read(crate::store_reads::StoreReadKind::Saved);
    }

    /// Toast các tin đã lưu tới hạn (WaveA2). Gọi mỗi lần mở hộp Đã lưu / tick 2s.
    /// `due_at` nối scheduler: dùng format_schedule_time + toast, không gửi tin.
    pub(super) fn toast_due_saved(&mut self) {
        let now_sec = chrono::Local::now().timestamp();
        self.request_store_read(crate::store_reads::StoreReadKind::DueSaved { now_sec });
    }
    /// Write a draft row in the background (blank text and reply deletes it).
    /// Give the text of a failed edit back to the user without losing anything already typed.
    fn recover_failed_edit(
        &mut self,
        thread_id: String,
        old_msg_id: &str,
        new_text: &str,
        mentions: &[crate::outgoing_mentions::OutgoingMention],
        stage: crate::message_edit::EditFailStage,
    ) {
        use crate::message_edit::{append, recover, Place, Recovery};
        let (saved_draft, saved_reply) =
            crate::thread_draft::load(&self.acct.drafts.draft_map, &self.acct.drafts.draft_reply_map, &thread_id);
        let place = if self.selected_thread_id() != thread_id {
            Place::Other { draft: &saved_draft }
        } else if let Some(em) = &self.acct.composer.editing_message {
            Place::ActiveEditingOther { stash: &em.draft }
        } else {
            Place::Active { composer: &self.acct.composer.input_message }
        };
        let returned_tags = |text: &str| -> Vec<mention_draft::Tag> {
            let Some(before) = text.strip_suffix(new_text) else {
                return Vec::new();
            };
            let at = before.chars().count();
            crate::outgoing_mentions::draft_tags(new_text, mentions)
                .into_iter()
                .map(|(range, uid)| (range.start + at..range.end + at, uid))
                .collect()
        };
        match recover(stage, place, new_text) {
            Recovery::ReEnterEdit { composer, stash } => {
                let original = self.acct.thread_data.threads.iter().find(|t| t.id == thread_id).and_then(|t| {
                    t.messages.iter().find(|m| m.id == old_msg_id).map(|m| (t.is_group, m.clone()))
                });
                if let Some((is_group, m)) = original {
                    let marks = &mut self.acct.composer.confirmed_mentions;
                    marks.sync(&self.user_uin, &thread_id, &stash);
                    let draft_tags = marks.snapshot();
                    marks.restore(&composer, returned_tags(&composer));
                    self.acct.composer.input_message = composer;
                    self.acct.composer.editing_message = Some(EditingMessage {
                        thread_id,
                        is_group,
                        msg_id: m.id,
                        msg_ts: m.ts,
                        old_text: m.text,
                        draft: stash,
                        draft_tags,
                    });
                } else {
                    self.acct.composer.input_message = append(&stash, &composer);
                }
                self.composer_focus_pending = true;
            }
            Recovery::Composer(text) => {
                let marks = &mut self.acct.composer.confirmed_mentions;
                marks.sync(&self.user_uin, &thread_id, &self.acct.composer.input_message);
                let tags = marks.snapshot().into_iter().chain(returned_tags(&text)).collect();
                marks.restore(&text, tags);
                self.acct.composer.input_message = text;
                self.composer_focus_pending = true;
            }
            Recovery::EditStash(text) => {
                if let Some(em) = self.acct.composer.editing_message.as_mut() {
                    em.draft_tags.extend(returned_tags(&text));
                    em.draft = text;
                }
            }
            Recovery::ThreadDraft(text) => {
                let row = crate::thread_draft::save(
                    &mut crate::thread_draft::DraftMaps {
                        text: &mut self.acct.drafts.draft_map,
                        reply: &mut self.acct.drafts.draft_reply_map,
                        threads: &mut self.acct.drafts.draft_threads,
                    },
                    &thread_id,
                    &text,
                    saved_reply.as_deref().unwrap_or_default(),
                );
                self.persist_draft(row);
            }
        }
    }

    /// Give the text of a send that never showed an echo back to its own thread as its saved
    /// draft, without overwriting anything typed there. The draft write and the deletion of the
    /// send's outbox row are one transaction on the store writer, which also refuses when the
    /// thread already has a saved draft; the answer comes back as `OutboxDraftRecovered`.
    /// Returns false, and changes nothing, when the place the text would show is not empty
    /// (the open composer or edit stash, or the thread's loaded draft): the row then stays and
    /// the text is offered again later.
    fn recover_unsent_text(
        &mut self,
        ctx: &egui::Context,
        origin: crate::account_manager::AccountStamp,
        client_id: String,
        thread_id: &str,
        text: String,
    ) -> bool {
        let key = recovery_key(&client_id, thread_id);
        if self.outbox_recovery.was_restored(&key) {
            return true;
        }
        let target_empty = if self.selected_thread_id() != thread_id {
            let (saved, reply) = crate::thread_draft::load(&self.acct.drafts.draft_map, &self.acct.drafts.draft_reply_map, thread_id);
            saved.trim().is_empty() && reply.as_deref().is_none_or(|r| r.trim().is_empty())
        } else if let Some(em) = self.acct.composer.editing_message.as_ref() {
            em.draft.trim().is_empty()
        } else {
            self.acct.composer.input_message.trim().is_empty() && self.acct.composer.replying_to.is_none()
        };
        if !target_empty || self.local_wipe_pending {
            return false;
        }
        if !self.outbox_recovery.try_start(&key, thread_id) {
            return true;
        }
        let db = crate::store::db_path_for_account(&origin.uin);
        let (uin, tid, body) = (origin.uin.clone(), thread_id.to_owned(), text.clone());
        let (reply_tid, reply_cid) = (tid.clone(), key);
        let tx = self.event_tx.clone();
        let ctx = ctx.clone();
        let now = crate::login::unix_now();
        crate::store_jobs::shared().submit_with_reply(
            db,
            "gui::outbox_recover",
            move |st| st.recover_outbox_draft(&uin, &client_id, &tid, &body, now),
            move |result| {
                let event = GuiEvent::OutboxDraftRecovered {
                    origin,
                    client_id: reply_cid,
                    thread_id: reply_tid,
                    text,
                    result: result.map_err(|e| e.to_string()),
                };
                if tx.send(event).is_err() {
                    crate::logger::log_error("gui::outbox_recover", "GUI event channel closed");
                }
                ctx.request_repaint();
            },
        );
        true
    }

    /// Show a text just saved as the draft of `thread_id` where that draft lives in memory: the
    /// draft map, or the composer (edit stash) when the thread is open. Text typed meanwhile is
    /// kept and the recovered text is added after it.
    fn show_recovered_draft(&mut self, thread_id: &str, text: String) {
        let merge = |current: &mut String| *current = crate::thread_draft::merge_text(current, &text);
        if self.selected_thread_id() != thread_id {
            let (mut saved, reply) = crate::thread_draft::load(&self.acct.drafts.draft_map, &self.acct.drafts.draft_reply_map, thread_id);
            merge(&mut saved);
            let row = crate::thread_draft::save(
                &mut crate::thread_draft::DraftMaps {
                    text: &mut self.acct.drafts.draft_map,
                    reply: &mut self.acct.drafts.draft_reply_map,
                    threads: &mut self.acct.drafts.draft_threads,
                },
                thread_id,
                &saved,
                reply.as_deref().unwrap_or_default(),
            );
            self.persist_draft(row);
        } else {
            let shown = if let Some(em) = self.acct.composer.editing_message.as_mut() {
                merge(&mut em.draft);
                em.draft.clone()
            } else {
                merge(&mut self.acct.composer.input_message);
                self.acct.composer.input_message.clone()
            };
            let reply_ref = self.acct.composer.replying_to.as_ref().map(|m| m.id.clone()).unwrap_or_default();
            self.persist_draft(crate::thread_draft::PersistDraft {
                thread_id: thread_id.to_owned(),
                text: shown,
                reply_ref,
            });
        }
    }

    /// The failure of send `client_id` needs nothing more from its outbox row (the message is
    /// confirmed, or the user retried or discarded its failed echo): drop the row.
    fn ack_outbox(&self, uin: &str, client_id: String) {
        if client_id.is_empty() {
            return;
        }
        let db = crate::store::db_path_for_account(uin);
        let uin = uin.to_owned();
        crate::store_jobs::shared().submit(db, "gui::ack_outbox", move |st| {
            crate::outbox::acknowledge(&st.conn, &uin, &client_id).map(|_| ())
        });
    }

    /// [`Self::persist_draft`] for a thread whose unsent text is being restored: what the store
    /// writer saved for it is kept, and typed text is added after it.
    fn merge_persist_draft(&mut self, row: crate::thread_draft::PersistDraft) {
        self.draft_change_log.note_change(&row.thread_id);
        let db = crate::store::db_path_for_account(&self.user_uin);
        let now = crate::login::unix_now();
        crate::store_jobs::shared().submit(db, "gui::merge_draft", move |st| {
            st.merge_draft(&row.thread_id, &row.text, &row.reply_ref, now)
        });
    }

    fn persist_draft(&mut self, row: crate::thread_draft::PersistDraft) {
        self.draft_change_log.note_change(&row.thread_id);
        let db = crate::store::db_path_for_account(&self.user_uin);
        let now = crate::login::unix_now();
        crate::store_jobs::shared().submit(db, "gui::save_draft", move |st| {
            st.set_draft(&row.thread_id, &row.text, &row.reply_ref, now)
        });
    }

    /// Saved accounts for this frame from [`crate::saved_accounts_cache`]; starts a background
    /// reload when the cache asks for one.
    pub(crate) fn saved_accounts_for_frame(
        &mut self,
        ctx: &egui::Context,
    ) -> Vec<crate::account_manager::AccountProfile> {
        if let Some(ticket) = self.saved_accounts.request_now(&self.user_uin) {
            let uin = self.user_uin.clone();
            let tx = self.event_tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let list = crate::account_manager::list_saved_accounts(&uin);
                let _ = tx.send(GuiEvent::SavedAccountsLoaded { ticket, list });
                ctx.request_repaint();
            });
        }
        self.saved_accounts.list().to_vec()
    }

    /// Search messages in SQLite on a background thread; the result comes back as an event.
    pub(super) fn start_message_search(&self, ctx: &egui::Context, query: String) {
        let db = crate::store::db_path_for_account(&self.user_uin);
        let uin = self.user_uin.clone();
        let tx = self.event_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let parsed = crate::store::parse_search_query(&query);
            let hits = crate::store::MessageStore::open_no_migrate(&db)
                .and_then(|st| st.search_messages_advanced(&parsed, crate::message_search::MAX_HITS))
                .map(|rows| {
                    rows.into_iter()
                        .map(|sm| crate::message_search::DbHit {
                            thread_id: sm.thread_id,
                            msg_id: sm.msg_id,
                            text: sm.text,
                            ts: sm.ts,
                        })
                        .collect()
                })
                .map_err(|e| e.to_string());
            let _ = tx.send(GuiEvent::MessageSearchDone { uin, query, hits });
            ctx.request_repaint();
        });
    }

    /// Forget the draft of a thread (RAM now, SQLite in the background).
    fn clear_draft(&mut self, thread_id: &str) {
        self.draft_change_log.note_change(thread_id);
        self.acct.drafts.draft_map.remove(thread_id);
        self.acct.drafts.draft_reply_map.remove(thread_id);
        self.acct.drafts.draft_threads.remove(thread_id);
        let db = crate::store::db_path_for_account(&self.user_uin);
        let thread_id = thread_id.to_string();
        crate::store_jobs::shared()
            .submit(db, "gui::delete_draft", move |st| st.delete_draft(&thread_id));
    }

    /// [`Self::clear_draft`] for a thread whose unsent text is being restored: the stored draft
    /// is deleted only if it is the text just sent, so the restored draft written meanwhile by
    /// the store writer survives a send of other text.
    fn clear_sent_draft_during_recovery(&mut self, thread_id: &str, sent: &str) {
        self.draft_change_log.note_change(thread_id);
        self.acct.drafts.draft_map.remove(thread_id);
        self.acct.drafts.draft_reply_map.remove(thread_id);
        self.acct.drafts.draft_threads.remove(thread_id);
        let db = crate::store::db_path_for_account(&self.user_uin);
        let (thread_id, sent) = (thread_id.to_string(), sent.to_string());
        crate::store_jobs::shared().submit(db, "gui::delete_sent_draft", move |st| {
            st.delete_draft_if_text(&thread_id, &sent).map(|_| ())
        });
    }

    /// Forget the draft after a send that did not come from the composer, unless the user has
    /// typed something else in that thread meanwhile.
    fn clear_sent_draft(&mut self, thread_id: &str, sent: &str) {
        if self.acct.drafts.draft_map.get(thread_id).is_some_and(|draft| draft.trim() == sent.trim()) {
            self.clear_draft(thread_id);
        }
    }

    /// Show the message at once as "being sent", then hand it to the worker.
    /// True (and shows a hint) when a new send must be refused because an account switch is in
    /// flight. Call before draining input, deleting rows or creating echoes.
    pub(super) fn send_gate_closed(&mut self) -> bool {
        if crate::account_bind::send_allowed(self.account_switch_in_flight) {
            return false;
        }
        self.show_toast("Đang chuyển tài khoản…");
        true
    }

    pub(super) fn send_with_echo(
        &mut self,
        thread_id: &str,
        is_group: bool,
        text: String,
        quoted: Option<ChatMessage>,
        mentions: Vec<crate::outgoing_mentions::OutgoingMention>,
    ) {
        if self.send_gate_closed() {
            return;
        }
        let client_id = crate::chat::next_client_message_id();
        let key = client_id.to_string();
        let mut echo = crate::outgoing::sent_message(&key, "", text.clone(), quoted.as_ref());
        let tagged = crate::outgoing_mentions::wire_mentions(&text, &mentions);
        if is_group && !tagged.is_empty() {
            echo.wire_ref.fields.insert("mentions".into(), serde_json::Value::Array(tagged));
        }
        self.announce_message(thread_id, &echo, crate::chat_motion::Appear::Sent);
        if let Some(t) = self.acct.thread_data.threads.iter_mut().find(|t| t.id == thread_id) {
            crate::outgoing::insert_echo(t, echo);
        }
        self.force_scroll_to_bottom = true;
        if self.outbox_recovery.pending_for(thread_id) {
            self.clear_sent_draft_during_recovery(thread_id, &text);
        } else {
            self.clear_draft(thread_id);
        }
        let to_id = thread_id.to_string();
        let origin = self.stamp();
        let cmd = match quoted {
            Some(quoted) => WorkerCmd::SendQuote { origin, client_id, to_id, text, quoted, is_group, mentions },
            None => WorkerCmd::SendMessage { origin, client_id: Some(client_id), to_id, text, is_group, mentions },
        };
        let queued = WORKER_TX.get().is_some_and(|tx| tx.send(cmd).is_ok());
        if !queued {
            if let Some(t) = self.acct.thread_data.threads.iter_mut().find(|t| t.id == thread_id) {
                let failed = crate::message_model::DeliveryState::Failed;
                crate::outgoing::mark_unsent(t, &key, failed);
            }
        }
    }

    /// Lets `message` enter with motion if the open conversation is about to show it for the
    /// first time. Call it before the message is added.
    fn announce_message(&mut self, thread_id: &str, message: &ChatMessage, kind: crate::chat_motion::Appear) {
        let data = &self.acct.thread_data;
        let Some(open) = data.threads.get(data.selected_thread_index).filter(|t| t.id == thread_id) else {
            return;
        };
        if crate::chat_motion::is_new(&open.messages, message) {
            let key = crate::row_layout::stable_row_key(&message.client_message_id, &message.id);
            self.chat_cull.appear.announce(key, kind);
        }
    }

    /// The user's animation settings, for the motion of the chat list.
    pub(super) fn chat_motion(&self) -> crate::chat_motion::Motion {
        crate::chat_motion::Motion::new(
            self.settings.animations_enabled,
            self.settings.normalized_animation_speed(),
        )
    }

    /// Send a failed message again, as a new message at the end of the conversation.
    pub(super) fn resend_unsent(&mut self, thread_id: &str, msg_id: &str) {
        if self.send_gate_closed() {
            return;
        }
        let Some(t) = self.acct.thread_data.threads.iter_mut().find(|t| t.id == thread_id) else {
            return;
        };
        let reply_to = t.messages.iter().find(|m| m.id == msg_id).and_then(|m| m.reply_to_id.clone());
        let quoted = reply_to.as_ref().and_then(|id| t.messages.iter().find(|m| m.id == *id).cloned());
        if reply_to.is_some() && quoted.is_none() {
            self.show_toast("Chưa tải tin gốc để trả lời. Cuộn lên tải thêm tin cũ rồi gửi lại.");
            return;
        }
        let is_group = t.is_group;
        if let Some(unsent) = crate::outgoing::take_unsent(t, msg_id) {
            let uin = self.user_uin.clone();
            self.ack_outbox(&uin, unsent.client_message_id.clone());
            let mentions = crate::outgoing_mentions::of_message(&unsent);
            self.send_with_echo(thread_id, is_group, unsent.text, quoted, mentions);
        }
    }

    /// Restore the reply banner from a stored reply reference; forget it if the message is gone.
    fn apply_draft_reply(&mut self, thread_id: &str, reply_ref: Option<String>) {
        if let Some(ref_id) = reply_ref {
            let found = self
                .acct.thread_data.threads
                .iter()
                .find(|t| t.id == thread_id)
                .and_then(|t| t.messages.iter().find(|m| m.id == ref_id).cloned());
            self.acct.composer.replying_to = found;
            if self.acct.composer.replying_to.is_none() {
                self.acct.drafts.draft_reply_map.remove(thread_id);
            }
        } else {
            self.acct.composer.replying_to = None;
        }
        self.dismissed_sticker_suggest_for.clear();
        self.acct.composer.composer_sticker_selected = None;
        self.composer_focus_pending = false;
    }

    /// Background `LoadGroupHistory` for the selected thread unless one is already running.
    ///
    /// Called after `RefreshThreadsDone` delivers messages because a refresh can merge a stale
    /// `get-last-msgs` block into a thread already hydrated in this session, hiding stored rows.
    fn reload_selected_history(&mut self) {
        let Some(t) = self.acct.thread_data.threads.get(self.acct.thread_data.selected_thread_index) else {
            return;
        };
        if t.id.is_empty()
            || self.acct.thread_data.hydrating_threads.contains(&t.id)
            || self.acct.thread_data.history_reached_start.contains(&t.id)
        {
            return;
        }
        let Some(tx) = WORKER_TX.get() else {
            return;
        };
        let sent = tx.send(WorkerCmd::LoadGroupHistory {
            group_id: t.id.clone(),
            is_group: t.is_group,
            have: t.messages.len(),
            user_initiated: false,
        });
        if sent.is_ok() {
            self.acct.thread_data.hydrating_threads.insert(t.id.clone());
        }
    }

    /// Đổi thread có giữ nháp: lưu cũ → đổi index → nạp mới (WaveA1).
    pub(super) fn switch_thread_with_draft(&mut self, new_index: usize) {
        let Some(new_tid) = self.acct.thread_data.threads.get(new_index).map(|t| t.id.clone()) else {
            return;
        };
        let old_tid = self.selected_thread_id();
        self.leave_page(Page::Cloud);
        self.switch_to_thread_id(&old_tid, &new_tid);
    }

    /// Take `thread_id` out of the list for deleting, keeping the open conversation by id.
    /// Deleting the open one moves its unsent text, reply, files and recording out of the
    /// composer (kept in the pending delete, or cancelled for a recording) and opens its visible
    /// neighbour. `None` when the id is not in the list: nothing is removed.
    fn take_thread_for_delete(
        &mut self,
        thread_id: &str,
        name: String,
        is_group: bool,
        last_cli_msg_id: String,
    ) -> Option<PendingThreadDelete> {
        let visible: Vec<String> = self
            .acct.thread_data.thread_list_cache
            .as_ref()
            .map(|cache| {
                cache
                    .5
                    .iter()
                    .filter_map(|&i| self.acct.thread_data.threads.get(i).map(|t| t.id.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let visible: Vec<&str> = visible.iter().map(String::as_str).collect();
        let removal = crate::thread_delete::plan_removal(
            self.acct.thread_data.threads.iter().map(|t| t.id.as_str()),
            &visible,
            self.acct.thread_data.selected_thread_index,
            thread_id,
        )?;
        let order_before = {
            let ids: Vec<&str> = self.acct.thread_data.threads.iter().map(|t| t.id.as_str()).collect();
            let mut pending: Vec<(&u64, &PendingThreadDelete)> = self.acct.dialogs.pending_thread_deletes.iter().collect();
            pending.sort_by_key(|(op, _)| **op);
            let befores: Vec<Vec<&str>> = pending
                .iter()
                .map(|(_, p)| p.order_before.iter().map(String::as_str).collect())
                .collect();
            let pending: Vec<(&str, &[&str], usize)> = pending
                .iter()
                .zip(&befores)
                .map(|((_, p), before)| (p.thread.id.as_str(), before.as_slice(), p.pos))
                .collect();
            crate::thread_delete::order_with_pending(&ids, &pending)
        };
        let thread = self.acct.thread_data.threads.remove(removal.pos);
        self.acct.thread_data.thread_list_cache = None;
        self.draft_change_log.note_change(thread_id);
        let mut draft_text = self.acct.drafts.draft_map.remove(thread_id);
        let mut draft_reply = self.acct.drafts.draft_reply_map.remove(thread_id);
        let mut had_draft = self.acct.drafts.draft_threads.remove(thread_id);
        let mut attachments = Vec::new();
        let mut replacement = None;
        self.acct.thread_data.selected_thread_index = removal.selected;
        if removal.was_open {
            let composing = self
                .acct.composer.editing_message
                .take()
                .map(|em| em.draft)
                .unwrap_or_else(|| std::mem::take(&mut self.acct.composer.input_message));
            draft_text = (!composing.trim().is_empty()).then_some(composing);
            draft_reply = self.acct.composer.replying_to.take().map(|reply| reply.id);
            had_draft = draft_text.is_some();
            self.acct.composer.input_message.clear();
            attachments = std::mem::take(&mut self.acct.composer.pending_attachments);
            if let Some(recorder) = self.acct.composer.voice_recorder.take() {
                recorder.cancel();
            }
            replacement = self.acct.thread_data.threads.get(removal.selected).map(|t| t.id.clone());
            if let Some(next) = replacement.clone() {
                self.switch_to_thread_id("", &next);
            }
        }
        let replacement_composer = (
            self.acct.composer.input_message.clone(),
            self.acct.composer.replying_to.as_ref().map(|m| m.id.clone()),
        );
        Some(PendingThreadDelete {
            thread,
            pos: removal.pos,
            name,
            is_group,
            last_cli_msg_id,
            draft_text,
            draft_reply,
            had_draft,
            attachments,
            replacement,
            order_before,
            replacement_composer,
        })
    }

    /// Put back a conversation whose local delete failed, with its unsent text and reply. When
    /// it was open and the user has not moved since, it is reopened with its files; otherwise
    /// the open conversation stays open (by id). A copy already back in the list is not doubled.
    fn restore_deleted_thread(&mut self, pending: PendingThreadDelete) {
        let PendingThreadDelete {
            thread,
            pos,
            draft_text,
            draft_reply,
            had_draft,
            attachments,
            replacement,
            order_before,
            replacement_composer,
            ..
        } = pending;
        let tid = thread.id.clone();
        let open = self.selected_thread_id();
        if let Some(existing) = self.acct.thread_data.threads.iter_mut().find(|t| t.id == tid) {
            crate::thread_delete::fold_incoming(existing, thread);
        } else {
            let ids: Vec<&str> = self.acct.thread_data.threads.iter().map(|t| t.id.as_str()).collect();
            let before: Vec<&str> = order_before.iter().map(String::as_str).collect();
            let pos = crate::thread_delete::restore_position(&ids, &before, &tid, pos);
            self.acct.thread_data.threads.insert(pos, thread);
            self.acct.thread_data.thread_list_cache = None;
        }
        self.draft_change_log.note_change(&tid);
        if let Some(text) = draft_text {
            self.acct.drafts.draft_map.insert(tid.clone(), text);
        }
        if let Some(reply) = draft_reply {
            self.acct.drafts.draft_reply_map.insert(tid.clone(), reply);
        }
        if had_draft || self.acct.drafts.draft_map.contains_key(&tid) {
            self.acct.drafts.draft_threads.insert(tid.clone());
        }
        if let Some(index) = self.acct.thread_data.threads.iter().position(|t| !open.is_empty() && t.id == open) {
            self.acct.thread_data.selected_thread_index = index;
        }
        let reply_now = self.acct.composer.replying_to.as_ref().map(|m| m.id.clone());
        let as_opened = self.acct.composer.input_message == replacement_composer.0 && reply_now == replacement_composer.1;
        let emptied = open.is_empty() && self.acct.composer.input_message.trim().is_empty() && reply_now.is_none();
        let composer_untouched = (as_opened || emptied)
            && self.acct.composer.pending_attachments.is_empty()
            && self.acct.composer.editing_message.is_none()
            && self.acct.composer.voice_recorder.is_none();
        let user_stayed = open.is_empty() || replacement.as_deref() == Some(open.as_str());
        if user_stayed && composer_untouched {
            self.switch_to_thread_id(&open, &tid);
            self.acct.composer.pending_attachments = attachments;
        } else if !attachments.is_empty() {
            crate::logger::log_error("gui::delete_thread", "pending files dropped after a failed delete");
        }
        self.persist_threads_async();
    }

    /// Thread a send result applies to, the copy held by a running delete included (`true`);
    /// see [`crate::thread_delete::send_owner`].
    fn send_result_owner(&mut self, thread_id: &str, client_id: &str) -> Option<(&mut Thread, bool)> {
        crate::thread_delete::send_owner(
            &mut self.acct.thread_data.threads,
            self.acct.dialogs.pending_thread_deletes.values_mut().map(|p| &mut p.thread),
            thread_id,
            client_id,
        )
    }

    /// [`Self::clear_sent_draft`] for a conversation held by a running delete: its draft moved
    /// into the held copy, so a failed delete must not bring back text that was sent.
    fn clear_held_sent_draft(&mut self, thread_id: &str, sent: &str) {
        let mut cleared = false;
        for pending in self.acct.dialogs.pending_thread_deletes.values_mut().filter(|p| p.thread.id == thread_id) {
            if pending.draft_text.as_deref().is_some_and(|draft| draft.trim() == sent.trim()) {
                pending.draft_text = None;
                pending.draft_reply = None;
                pending.had_draft = false;
                cleared = true;
            }
        }
        if cleared {
            self.clear_draft(thread_id);
        }
    }

    /// Show `thread_id`'s Scripts panel: the panel shown before is kept under its conversation
    /// and this one's own state (or a fresh list view) comes back, so a draft, an editor or a
    /// result never shows, saves or runs in another conversation.
    pub(super) fn bind_script_panel(&mut self, thread_id: &str) {
        if self.acct.workspace.script_editor_thread == thread_id {
            return;
        }
        let shown = crate::script_panel::ScriptPanel {
            tab: std::mem::take(&mut self.acct.workspace.script_tab),
            editing_id: self.acct.workspace.script_editing_id.take(),
            name: std::mem::take(&mut self.acct.workspace.script_name_draft),
            trigger: std::mem::take(&mut self.acct.workspace.script_trigger_draft),
            arg: std::mem::take(&mut self.acct.workspace.script_arg_draft),
            code: std::mem::take(&mut self.acct.workspace.script_code_draft),
            output: std::mem::take(&mut self.acct.workspace.script_output),
        };
        let from = std::mem::replace(&mut self.acct.workspace.script_editor_thread, thread_id.to_string());
        let next = self.acct.workspace.script_panels.switch(&from, shown, thread_id);
        self.acct.workspace.script_tab = next.tab;
        self.acct.workspace.script_editing_id = next.editing_id;
        self.acct.workspace.script_name_draft = next.name;
        self.acct.workspace.script_trigger_draft = next.trigger;
        self.acct.workspace.script_arg_draft = next.arg;
        self.acct.workspace.script_code_draft = next.code;
        self.acct.workspace.script_output = next.output;
    }

    /// Hold back incoming copies of conversations whose delete is still running: their new
    /// messages are folded into the held copy, which comes back if the delete fails.
    ///
    /// Deleted messages (see [`crate::tombstone`]) are dropped first, so neither the list nor a
    /// held copy ever gets them back.
    fn without_pending_deletes(&mut self, mut threads: Vec<Thread>) -> Vec<Thread> {
        self.drop_tombstoned(&mut threads);
        if self.acct.dialogs.pending_thread_deletes.is_empty() {
            return threads;
        }
        let mut kept = Vec::with_capacity(threads.len());
        for thread in threads {
            match self.acct.dialogs.pending_thread_deletes.values_mut().find(|p| p.thread.id == thread.id) {
                Some(pending) => crate::thread_delete::fold_incoming(&mut pending.thread, thread),
                None => kept.push(thread),
            }
        }
        kept
    }

    /// Delete marks of the active account, loaded from its database once per activation.
    fn active_tombstones(&mut self) -> &crate::tombstone::Tombstones {
        let key = (self.user_uin.clone(), self.active_account_epoch);
        if self.tombstones.0.as_ref() != Some(&key) {
            let path = crate::store::db_path_for_account(&self.user_uin);
            let loaded = if self.user_uin.is_empty() || !std::path::Path::new(&path).exists() {
                crate::tombstone::Tombstones::default()
            } else {
                match crate::store::MessageStore::open_read_only(&path).and_then(|s| s.tombstones()) {
                    Ok(t) => t,
                    Err(e) => {
                        crate::logger::log_error("tombstones", &format!("load failed: {e}"));
                        crate::tombstone::Tombstones::default()
                    }
                }
            };
            self.tombstones = (Some(key), loaded);
        }
        &self.tombstones.1
    }

    /// Drop deleted messages (and closed conversations the list does not show) from a batch.
    fn drop_tombstoned(&mut self, threads: &mut Vec<Thread>) {
        if self.active_tombstones().is_empty() {
            return;
        }
        let shown: HashSet<String> = self.acct.thread_data.threads.iter().map(|t| t.id.clone()).collect();
        let dropped = self
            .active_tombstones()
            .filter_batch(threads, |id| shown.contains(id));
        if dropped > 0 {
            crate::logger::log_sync(&format!("tombstones: dropped {dropped} deleted messages from a batch"));
        }
    }

    /// Fold in the marks of a finished delete, then drop what they cover from the list.
    fn absorb_tombstone(&mut self, record: &crate::tombstone::TombstoneRecord) {
        if record.thread_ids.is_empty() && record.keys.is_empty() {
            return;
        }
        self.active_tombstones();
        self.tombstones.1.absorb(record);
        let marks = &self.tombstones.1;
        let mut changed = false;
        for t in self.acct.thread_data.threads.iter_mut().filter(|t| record.thread_ids.contains(&t.id)) {
            let before = t.messages.len();
            let id = t.id.clone();
            t.messages.retain(|m| marks.admits_message(&id, m));
            if t.messages.len() != before {
                crate::tombstone::rebuild_preview(t);
                crate::history_coverage::note_changed(&t.id);
                changed = true;
            }
        }
        if changed {
            self.chat_data_version.bump();
        }
    }

    /// Id of the selected thread, or an empty string when nothing is selected.
    pub(super) fn selected_thread_id(&self) -> String {
        self.acct.thread_data.threads
            .get(self.acct.thread_data.selected_thread_index)
            .map(|t| t.id.clone())
            .unwrap_or_default()
    }

    /// Switch threads by id: save the composer draft for `old_tid`, select `new_tid` at its current
    /// position and load its draft. Does nothing when `new_tid` is no longer in the list.
    ///
    /// Callers that insert into the thread list must capture `old_tid` before inserting, because the
    /// selected index no longer points at the old thread afterwards.
    pub(super) fn switch_to_thread_id(&mut self, old_tid: &str, new_tid: &str) {
        let editing_draft = if old_tid == new_tid {
            None
        } else {
            self.acct.composer.editing_message.as_ref().map(|em| em.draft.clone())
        };
        let reply_ref = self
            .acct.composer.replying_to
            .as_ref()
            .map(|m| m.id.clone())
            .unwrap_or_default();
        let plan = crate::thread_draft::plan_switch(
            crate::thread_draft::DraftMaps {
                text: &mut self.acct.drafts.draft_map,
                reply: &mut self.acct.drafts.draft_reply_map,
                threads: &mut self.acct.drafts.draft_threads,
            },
            self.acct.thread_data.threads.iter().map(|t| t.id.as_str()),
            old_tid,
            new_tid,
            &self.acct.composer.input_message,
            editing_draft,
            &reply_ref,
        );
        match plan {
            None => {}
            Some(crate::thread_draft::SwitchPlan::Same { index }) => {
                self.acct.thread_data.selected_thread_index = index;
                if self.acct.thread_data.local_history_failed {
                    self.acct.thread_data.local_history_request = None;
                }
            }
            Some(crate::thread_draft::SwitchPlan::Switch { index, composer, reply_ref, persist }) => {
                self.acct.thread_data.local_history_request = None;
                if let Some(em) = self.acct.composer.editing_message.take() {
                    self.acct.composer.confirmed_mentions.restore(&em.draft, em.draft_tags);
                }
                if let Some(row) = persist {
                    if self.outbox_recovery.pending_for(old_tid) {
                        self.merge_persist_draft(row);
                    } else {
                        self.persist_draft(row);
                    }
                }
                self.acct.thread_data.selected_thread_index = index;
                self.acct.composer.input_message = composer;
                self.apply_draft_reply(new_tid, reply_ref);
                self.filter_starred_only = false;
                self.force_scroll_to_bottom = true;
                self.chat_render_window = (new_tid.to_string(), CHAT_RENDER_STEP);
                self.compact_session_memory();
            }
        }
    }

    /// Keep long-running GUI heap usage flat by trimming inactive thread windows and capping caches.
    pub(crate) fn compact_session_memory(&mut self) {
        use std::sync::atomic::{AtomicBool, Ordering};
        static DISK_PRUNED_ONCE: AtomicBool = AtomicBool::new(false);
        if !DISK_PRUNED_ONCE.swap(true, Ordering::Relaxed) {
            std::thread::spawn(|| {
                let _ = crate::storage_manager::prune_cache_to_budget(
                    crate::storage_manager::DEFAULT_CACHE_DISK_BUDGET,
                );
            });
        }
        let active_tid = self
            .acct.thread_data.threads
            .get(self.acct.thread_data.selected_thread_index)
            .map(|thread| thread.id.clone());
        for thread_id in crate::mem_compact::trim_inactive_threads(
            &mut self.acct.thread_data.threads,
            active_tid.as_deref(),
            80,
        ) {
            self.acct.thread_data.history_reached_start.remove(&thread_id);
            self.acct.thread_data.history_local_end.remove(&thread_id);
        }
        crate::mem_compact::cap_hash_map(&mut self.link_metadata_cache, 192, None);
        crate::mem_compact::cap_hash_map(&mut self.composer_sticker_cache, 48, None);
        crate::mem_compact::cap_hash_map(&mut self.sticker_pack_items, 16, None);
        crate::mem_compact::cap_hash_map(&mut self.acct.thread_data.group_members_map, 48, active_tid.as_ref());
        crate::mem_compact::cap_hash_map(&mut self.acct.workspace.group_stats_cache, 24, active_tid.as_ref());
        crate::mem_compact::cap_hash_map(&mut self.acct.thread_data.edit_history_cache, 48, None);
        crate::mem_compact::cap_hash_map(&mut self.failed_stickers, 384, None);
        crate::mem_compact::cap_hash_map(&mut self.map_textures, 16, None);
        crate::mem_compact::cap_hash_map(&mut self.failed_maps, 96, None);
        crate::mem_compact::cap_hash_map(&mut self.acct.thread_data.polls, 96, None);
        crate::mem_compact::cap_hash_map(&mut self.acct.thread_data.user_online_map, 384, None);
        crate::mem_compact::cap_hash_map(&mut self.acct.workspace.doc_preview_errors, 96, None);
        if self.acct.dialogs.doc_viewer.is_none() {
            self.acct.workspace.doc_viewer_textures = None;
        }
        crate::mem_compact::cap_hash_set(&mut self.acct.thread_data.notified_msg_ids, 2048);
    }

    /// Give memory back to the OS. Only for a hidden or locked window.
    fn release_idle_memory(&mut self) {
        self.shrink_idle_textures(4 * 1024 * 1024);
        crate::zproto_host::release_compiled_cache();
        crate::mem_compact::trim_process_memory();
    }

    /// Evict unprotected cached textures down to `target_budget` bytes when idle or locked.
    pub(crate) fn shrink_idle_textures(&mut self, target_budget: u64) {
        let evicted = self
            .texture_lru
            .shrink_to_budget(target_budget, &self.last_frame_textures);
        for key in evicted {
            self.sticker_textures.remove(&key);
        }
        if self.sticker_textures.capacity() > 64
            && self.sticker_textures.capacity() > self.sticker_textures.len() * 4
        {
            self.sticker_textures.shrink_to_fit();
        }
    }

    pub(super) fn load_selected_local_history(&mut self) {
        if !self.is_logged_in {
            return;
        }
        let Some(thread) = self.acct.thread_data.threads.get(self.acct.thread_data.selected_thread_index) else {
            return;
        };
        let Some(worker) = WORKER_TX.get() else {
            return;
        };
        let epoch = crate::account_manager::account_epoch();
        if self
            .acct.thread_data.local_history_request
            .as_ref()
            .is_some_and(|r| r.targets(&self.user_uin, &thread.id, epoch))
        {
            return;
        }
        self.local_history_sequence = self.local_history_sequence.wrapping_add(1);
        let request = LocalHistoryRequest::new(
            &self.user_uin,
            &thread.id,
            epoch,
            self.local_history_sequence,
        );
        if worker.send(WorkerCmd::LoadLocalHistory(request.clone())).is_ok() {
            self.acct.thread_data.local_history_request = Some(request);
            self.acct.thread_data.local_history_failed = false;
        }
    }

    /// Tải lại badge nháp + list reminder từ DB acc hiện tại (WaveA1).
    pub(super) fn refresh_draft_reminder_cache(&mut self) {
        let change_mark = self.draft_change_log.mark();
        self.request_store_read(crate::store_reads::StoreReadKind::DraftsReminders { change_mark });
    }

    /// Nhảy tới tin của reminder (đổi thread giữ nháp + QuoteJump highlight) (WaveA1).
    pub(super) fn jump_to_reminder(&mut self, thread_id: &str, msg_id: &str) {
        let idx = match self.acct.thread_data.threads.iter().position(|t| t.id == thread_id) {
            Some(i) => i,
            None => {
                self.show_toast("Hội thoại của tin nhắc không còn trong danh sách");
                return;
            }
        };
        self.switch_thread_with_draft(idx);
        self.acct.saved.reminder_due_pending
            .retain(|r| !(r.thread_id == thread_id && r.msg_id == msg_id));
        self.open_message(thread_id, msg_id.to_string(), None, 5);
    }

    /// Take the current server names of groups into the list and the store. Groups with a local
    /// alias keep it (see [`crate::chat::apply_server_group_name`]).
    fn apply_group_names(&mut self, account: &str, names: Vec<(String, String)>) {
        if crate::chat::apply_server_group_names(&mut self.acct.thread_data.threads, &names) {
            self.acct.thread_data.thread_list_cache = None;
            self.publish_known_threads();
        }
        let db = crate::store::db_path_for_account(account);
        crate::store_jobs::shared().submit(db, "gui::group_names", move |st| {
            st.sync_group_names(&names).map(|_| ())
        });
    }

    /// Hand the worker's poll timer the thread ids/names it maps incoming messages onto.
    fn publish_known_threads(&self) {
        if let Ok(mut known) = KNOWN_THREADS.lock() {
            *known = (
                self.user_uin.clone(),
                self.active_account_epoch,
                self.acct.thread_data.threads
                    .iter()
                    .map(|t| (t.id.clone(), t.name.clone(), t.is_group))
                    .collect(),
            );
        }
    }
    /// Rebuild `VANISH_THREADS` from the current RAM threads (gui.rs:875).
    /// Called after account switch / hydrate / ThreadsUpdated replace, and to
    /// clear on logout / wipe. Keep in `gui.rs` (not worker) so GUI and sweep
    /// always agree on the watched set.
    fn refresh_vanish_watch(&self) {
        if let Ok(mut watch) = VANISH_THREADS.lock() {
            *watch = (
                self.user_uin.clone(),
                self.active_account_epoch,
                self.acct.thread_data.threads
                    .iter()
                    .filter(|t| t.vanish.as_ref().is_some_and(|v| v.enabled()))
                    .map(|t| t.id.clone())
                    .collect(),
            );
        }
    }

    /// Re-read the pinned board of the open thread, throttled.
    ///
    /// Parked for now: `friendboard/list` rejects the request shapes we can build (error 114), so
    /// polling only produced a toast on every thread switch. The read-back will come from the
    /// socket control events (`pin_message` / `unpin_topic`) instead.
    fn maybe_refresh_board_pins(&mut self) {}

    /// Persist the whole thread list. Use [`Self::persist_changed_threads`] when the changed
    /// threads are known.
    fn persist_threads_async(&mut self) {
        self.persist_planned(None);
    }

    /// Persist only the threads in `changed`.
    fn persist_changed_threads(&mut self, changed: &HashSet<String>) {
        self.persist_planned(Some(changed));
    }

    /// Queue the threads in `changed` (all when `None`) with only their messages that changed
    /// since the last queued batch; the ledger decides when a batch reconciles everything
    /// (first batch of an account turn, then every 200 batches or 10 minutes). The ledger
    /// remembers the batch only once the queue took it; otherwise its messages stay dirty.
    fn persist_planned(&mut self, changed: Option<&HashSet<String>>) {
        self.publish_known_threads();
        if self.account_switch_in_flight || !crate::account_manager::is_safe_uin(&self.user_uin) {
            return;
        }
        let Some((batch, update)) = self.persist_ledger.plan_now(
            &self.user_uin,
            self.active_account_epoch,
            &mut self.acct.thread_data.threads,
            changed,
        ) else {
            return;
        };
        if submit_persist_batch(batch) {
            self.persist_ledger.commit(update);
        }
    }

    fn persist_thread(&mut self, thread_id: String) {
        self.persist_changed_threads(&HashSet::from([thread_id]));
    }
    /// Chạy script on_message/on_keyword cho các tin mới (worker thread, không block UI).
    /// Chỉ script đúng thread + đúng trigger mới chạy; outbox drain qua WorkerCmd::SendMessage.
    fn run_message_scripts(
        db: &str,
        origin: &crate::account_manager::AccountStamp,
        thread_id: &str,
        snapshot: &[Thread],
        fresh: &[ChatMessage],
        tx: &std::sync::mpsc::Sender<GuiEvent>,
    ) {
        let store = match crate::store::MessageStore::open(db) {
            Ok(s) => s,
            Err(_) => return,
        };
        let scripts = store.list_thread_scripts(thread_id);
        if scripts.is_empty() {
            return;
        }
        for s in scripts.iter().filter(|s| s.enabled) {
            let kind = crate::thread_script::parse_trigger(&s.trigger, &s.trigger_arg);
            for m in fresh {
                if !crate::thread_script::trigger_fires_on_message(&kind, &m.text) {
                    continue;
                }
                let ev = crate::thread_script::ScriptEvent::message(&m.text, &m.sender);
                match crate::thread_script::run_script(db, snapshot, thread_id, s, &ev) {
                    Ok(out) => {
                        for o in out.outbox {
                            if !background_send_allowed(origin) {
                                break;
                            }
                            if let Some(wtx) = WORKER_TX.get() {
                                // Tái dùng SendMessage có sẵn; is_group suy từ snapshot.
                                let is_group = snapshot
                                    .iter()
                                    .find(|t| t.id == o.thread_id)
                                    .map(|t| t.is_group)
                                    .unwrap_or(false);
                                let _ = wtx.send(WorkerCmd::SendMessage {
                                    origin: origin.clone(),
                                    client_id: None,
                                    to_id: o.thread_id.clone(),
                                    text: o.text.clone(),
                                    is_group,
                                    mentions: Vec::new(),
                                });
                            }
                        }
                        for t in out.toasts {
                            let _ = tx.send(GuiEvent::ScriptToast {
                                thread_id: thread_id.to_string(),
                                message: t,
                            });
                        }
                        if !out.output.is_empty() {
                            let _ = tx.send(GuiEvent::ScriptToast {
                                thread_id: thread_id.to_string(),
                                message: format!("⚙️ {}: {}", s.name, out.output),
                            });
                        }
                        let _ = tx.send(GuiEvent::ScriptLogsUpdated {
                            thread_id: thread_id.to_string(),
                        });
                    }
                    Err(e) => {
                        crate::thread_script::persist_error_log(db, thread_id, &s.name, &e.to_string());
                        let _ = tx.send(GuiEvent::ScriptLogsUpdated {
                            thread_id: thread_id.to_string(),
                        });
                    }
                }
            }
        }
    }


    /// Lưu ngay mọi ghi chú nhóm đang treo debounce (không chờ đủ ~1s).
    /// Gọi khi đổi nhóm / nhận merge / đóng drawer, để không mất chữ đã gõ.
    /// Writes go through the store writer in the account that typed them, even when the
    /// account changes right after; the "pending" mark clears when the save comes back.
    fn flush_group_note_pending(&mut self) {
        if self.acct.workspace.group_note_edited_at.is_empty() {
            return;
        }
        let ids: Vec<String> = self.acct.workspace.group_note_edited_at.keys().cloned().collect();
        for tid in ids {
            let draft = self.acct.workspace.group_note_drafts.get(&tid).cloned().unwrap_or_default();
            self.request_store_write(crate::store_writes::StoreWriteKind::GroupNote {
                thread_id: tid,
                text: draft,
                updated_at: chrono::Local::now().timestamp(),
            });
        }
    }

    /// Activate the application lock screen and close transient modals, popovers, and viewers.
    pub(super) fn lock_now(&mut self, ctx: &egui::Context) {
        self.app_locked = true;
        self.acct.thread_data.incoming_popup = None;
        self.clear_toast();
        self.settings_modal_open = false;
        if matches!(self.page, Page::Contacts | Page::Feed) {
            self.page = Page::Messages;
        }
        self.saved_modal_open = false;
        self.profile_menu_open = false;
        self.sync_popover_open = false;
        self.sync_btn_rect = None;
        self.acct.dialogs.wipe_confirm_open = false;
        self.acct.dialogs.logout_confirm_open = false;
        self.acct.dialogs.phone_modal_open = false;
        self.acct.dialogs.schedule_modal_open = false;
        self.reminder_modal_open = false;
        self.acct.dialogs.remind_custom_open = false;
        self.folder_modal_open = false;
        self.update_modal_open = false;
        self.dev_panel_open = false;
        self.acct.dialogs.image_viewer = None;
        self.acct.dialogs.image_print_modal = None;
        self.map_viewer = None;
        self.acct.dialogs.video_player = None;
        self.acct.dialogs.doc_viewer = None;
        self.acct.workspace.doc_viewer_textures = None;
        self.acct.dialogs.forward_msg = None;
        self.acct.dialogs.forward_selected_ids.clear();
        self.acct.dialogs.forward_note.clear();
        self.acct.dialogs.reactions_dialog = None;
        self.acct.dialogs.pending_delete_thread = None;
        self.acct.dialogs.pending_leave_group = None;
        self.acct.dialogs.group_invite = None;
        self.acct.composer.editing_message = None;
        self.acct.dialogs.edit_history_open = None;
        self.acct.dialogs.remind_pick_msg = None;
        self.vanish_picker_open = false;
        self.sticker_picker_open = false;
        self.sticker_picker_last_rect = None;
        self.acct.dialogs.in_chat_search_open = false;
        self.acct.dialogs.unlocked_hidden_threads.clear();
        self.acct.dialogs.hidden_pin_modal = None;
        self.acct.dialogs.hidden_pin_search_cache = (String::new(), false);
        self.app_lock_ui.clear_sensitive_on_lock();
        self.compact_session_memory();
        self.release_idle_memory();
        ctx.request_repaint();
    }

    pub(super) fn is_thread_hidden(&self, tid: &str, presentation_hidden: bool) -> bool {
        self.settings.hidden_threads.contains(tid) || presentation_hidden
    }

    pub(super) fn is_thread_archived(&self, tid: &str, is_group: bool) -> bool {
        self.archived_state.is_archived(tid, is_group)
    }

    pub(super) fn begin_archived_thread_toggle(
        &mut self,
        tid: &str,
        is_group: bool,
        archive: bool,
    ) -> (bool, u64) {
        let res = self.archived_state.begin_toggle(tid, is_group, archive);
        self.archived_ui_rev = self.archived_ui_rev.wrapping_add(1);
        self.acct.thread_data.thread_list_cache = None;
        res
    }

    pub(super) fn restore_split_priority_inbox_for_uin(&mut self, uin: Option<&str>) {
        let effective = crate::chat::resolve_split_priority_inbox_for_uin(
            uin,
            &self.settings.split_priority_inbox_by_uin,
        );
        if self.settings.split_priority_inbox != effective {
            self.settings.split_priority_inbox = effective;
            if !effective && self.thread_filter == ThreadFilter::Other {
                self.thread_filter = ThreadFilter::All;
            }
            self.archived_ui_rev = self.archived_ui_rev.wrapping_add(1);
            self.acct.thread_data.thread_list_cache = None;
        }
    }

    pub(super) fn is_thread_stranger(&self, t: &Thread) -> bool {
        crate::chat::is_stranger_thread(t, &self.acct.profile.friend_ids, &self.acct.profile.send2me_id, &self.user_uin)
    }

    pub(super) fn reset_archived_chat_state(&mut self, next_uin: Option<&str>) {
        self.archived_state.reset();
        self.drive_inbox_known(false);
        self.split_priority_state.reset();
        self.settings.split_priority_inbox = crate::chat::resolve_split_priority_inbox_for_uin(
            next_uin,
            &self.settings.split_priority_inbox_by_uin,
        );
        self.archived_ui_rev = self.archived_ui_rev.wrapping_add(1);
        if self.thread_filter == ThreadFilter::Other {
            self.thread_filter = ThreadFilter::All;
        }
        self.acct.thread_data.thread_list_cache = None;
    }

    pub(super) fn on_split_priority_inbox_toggled(&mut self, enabled: bool, previous: bool) {
        if !enabled && self.thread_filter == ThreadFilter::Other {
            self.thread_filter = ThreadFilter::All;
        }
        if !self.user_uin.is_empty() {
            self.settings
                .split_priority_inbox_by_uin
                .insert(self.user_uin.clone(), enabled);
        }
        self.archived_ui_rev = self.archived_ui_rev.wrapping_add(1);
        self.acct.thread_data.thread_list_cache = None;
        self.settings.save();
        if self.is_logged_in && !self.user_uin.is_empty() {
            let (rollback_target, op_seq) = self.split_priority_state.begin_toggle(previous);
            if let Some(tx) = WORKER_TX.get() {
                let _ = tx.send(WorkerCmd::SetSplitPriorityInbox {
                    uin: self.user_uin.clone(),
                    activation_gen: crate::account_manager::account_epoch(),
                    enabled,
                    previous: rollback_target,
                    op_seq,
                });
            }
        }
    }

    pub(super) fn is_thread_hidden_locked(
        &self,
        tid: &str,
        presentation_hidden: bool,
    ) -> bool {
        self.settings.has_hidden_chat_pin()
            && self.is_thread_hidden(tid, presentation_hidden)
            && !self.acct.dialogs.unlocked_hidden_threads.contains(tid)
    }

    pub(super) fn open_hidden_pin_modal(&mut self, action: HiddenPinAction) {
        self.acct.dialogs.hidden_pin_modal = Some(HiddenPinModalState {
            action,
            current_pin: String::new(),
            new_pin: String::new(),
            confirm_pin: String::new(),
            error: None,
            focus_pending: true,
        });
    }

    pub(super) fn apply_hide_thread(&mut self, tid: String, is_group: bool, hide: bool) {
        if hide {
            self.settings.hidden_threads.insert(tid.clone());
            self.acct.dialogs.unlocked_hidden_threads.remove(&tid);
            if self.settings.has_hidden_chat_pin() {
                self.show_toast("🙈 Đã ẩn trò chuyện (nhập mã PIN vào ô Tìm kiếm để mở lại)");
            } else {
                self.show_toast("🙈 Đã ẩn trò chuyện (gõ tên vào ô Tìm kiếm để mở lại)");
            }
        } else {
            self.settings.hidden_threads.remove(&tid);
            self.acct.dialogs.unlocked_hidden_threads.remove(&tid);
            self.show_toast("Đã bỏ ẩn trò chuyện");
        }
        if let Some(th) = self.acct.thread_data.threads.iter_mut().find(|t| t.id == tid) {
            th.presentation.hidden = hide;
        }
        if hide {
            let cur_is_tid = self
                .acct.thread_data.threads
                .get(self.acct.thread_data.selected_thread_index)
                .is_some_and(|t| t.id == tid);
            if cur_is_tid {
                if let Some(next_idx) = self.acct.thread_data.threads.iter().position(|t| {
                    t.id != tid && !self.settings.hidden_threads.contains(&t.id) && !t.presentation.hidden
                }) {
                    self.switch_thread_with_draft(next_idx);
                }
            }
        }
        self.acct.thread_data.thread_list_cache = None;
        self.settings.save();
        self.persist_threads_async();
        if let Some(tx) = WORKER_TX.get() {
            let _ = tx.send(WorkerCmd::HideThread {
                origin: crate::account_manager::AccountStamp::new(self.user_uin.clone(), self.active_account_epoch),
                thread_id: tid,
                is_group,
                hide,
            });
        }
    }

    pub(super) fn check_search_query_matches_hidden_pin(&mut self, query: &str) -> bool {
        if !self.settings.has_hidden_chat_pin() {
            return false;
        }
        if query.len() != 4 || !query.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
        if self.acct.dialogs.hidden_pin_search_cache.0 != query {
            let matched = crate::app_lock::verify_hidden_pin_digest(
                query,
                &self.settings.hidden_chat_pin_salt,
                &self.settings.hidden_chat_pin_hash,
            );
            self.acct.dialogs.hidden_pin_search_cache = (query.to_string(), matched);
        }
        self.acct.dialogs.hidden_pin_search_cache.1
    }

    /// Evaluate in-memory lock preconditions before checking saved credentials on disk.
    fn try_trigger_lock(&mut self, ctx: &egui::Context) -> bool {
        if self.app_locked || !self.app_lock_config.enabled {
            return false;
        }
        let has_creds = crate::account_manager::has_any_saved_credentials();
        if should_trigger_lock_with_creds(&self.app_lock_config, self.app_locked, has_creds) {
            self.lock_now(ctx);
            true
        } else {
            false
        }
    }

    /// Return whether the window is effectively focused (always false while locked).
    pub(super) fn effective_window_focused(&self, ctx: &egui::Context) -> bool {
        combine_effective_focus(ctx.input(|i| i.focused), self.app_locked)
    }

    /// Return whether notification previews and toast text must be masked while locked.
    pub(super) fn should_mask_notifications(&self) -> bool {
        self.app_locked && self.app_lock_config.hide_notifications_when_locked
    }

    /// Return `(title, body, avatar_url)` masked according to `self.should_mask_notifications()`.
    fn mask_notification_payload(
        &self,
        title: &str,
        body: &str,
        avt_url: Option<String>,
        unread_count: usize,
    ) -> (String, String, Option<String>) {
        mask_chat_notification_payload(
            self.should_mask_notifications(),
            title,
            body,
            avt_url,
            unread_count,
        )
    }

    /// Mask a transient toast message when lock-screen notification hiding is active.
    fn mask_toast_if_locked(&self, fallback: &str, text: String) -> String {
        crate::app_lock::mask_toast_text(
            self.app_locked,
            self.app_lock_config.hide_notifications_when_locked,
            fallback,
            text,
        )
    }

    /// Clear the open map viewer modal and all cached map preview textures/states.
    pub(super) fn clear_map_cache_and_viewer(&mut self) {
        self.map_viewer = None;
        self.map_textures.clear();
        self.loading_maps.clear();
        self.failed_maps.clear();
    }

    fn start_backup_operation(
        &mut self,
        status: &str,
        command: impl FnOnce(std::sync::Arc<BackupOperation>) -> WorkerCmd,
    ) {
        let operation = std::sync::Arc::new(BackupOperation {
            account_id: self.user_uin.clone(),
            cancelled: Default::default(),
        });
        if WORKER_TX
            .get()
            .is_some_and(|tx| tx.send(command(operation.clone())).is_ok())
        {
            self.backup_operation = Some(operation);
            self.backup_status = status.into();
        } else {
            self.backup_status = "Không thể khởi động tác vụ sao lưu".into();
        }
    }

    fn matches_backup_operation(&self, operation: &std::sync::Arc<BackupOperation>) -> bool {
        self.is_logged_in
            && self.user_uin == operation.account_id
            && self.user_uin == crate::account_manager::active_uin()
            && self
                .backup_operation
                .as_ref()
                .is_some_and(|pending| std::sync::Arc::ptr_eq(pending, operation))
    }

    fn reset_backup_ui(&mut self) {
        if let Some(operation) = self.backup_operation.take() {
            operation.cancel();
        }
        self.backup_key = zeroize::Zeroizing::new(String::new());
        self.backup_file = None;
        self.backup_status.clear();
        self.local_backup = backup_page::BackupPage::default();
        self.reset_drive_files();
    }

    /// Reset UI session state shared across normal logout and forgot-passcode sign-out.
    /// Drop the open conversation's caches (filter, quotes, members) for an identity change.
    fn clear_chat_view_caches(&mut self) {
        self.chat_data_version.bump();
        self.in_chat_filter.clear();
        self.quote_index.clear();
        self.member_lookup.clear();
    }

    /// Send the batches held during a switch that did not happen back through the event queue;
    /// they still carry their account and epoch, so the usual checks apply again.
    fn replay_switch_held(&mut self) {
        let (held, dropped) = self.acct.thread_data.switch_held.take();
        if dropped > 0 {
            crate::logger::log_error("gui::account_switch", &format!("{dropped} held thread batches dropped for space"));
        }
        for event in held {
            if self.event_tx.send(event).is_err() {
                crate::logger::log_error("gui::account_switch", "could not replay a held thread batch");
                break;
            }
        }
    }

    fn reset_session_ui_after_logout(&mut self) {
        self.acct.thread_data.switch_held.clear();
        self.flush_personal_note();
        let prev_uin = self.user_uin.clone();
        self.reset_backup_ui();
        self.phone_sync_progress = 0.0;
        self.phone_sync_status.clear();
        self.phone_sync_last_report = None;
        set_backup_media_scope("");
        self.reset_account_scoped_state(crate::account_reset::ResetKind::SignedOut);
        self.is_logged_in = false;
        self.account_switch_in_flight = false;
        self.settings.switch_account_preferences(
            Some(&prev_uin),
            "",
            crate::login::unix_now(),
        );
        self.user_name.clear();
        self.user_uin.clear();
        self.user_avatar = None;
        crate::account_manager::set_active_uin("");
        crate::socket::revoke_active_owner();
        self.active_account_epoch = crate::account_manager::account_epoch();
        self.settings.save();
        self.background_unread.clear();
        if let Ok(mut watch) = VANISH_THREADS.lock() {
            *watch = (String::new(), 0, Vec::new());
        }
        self.reset_archived_chat_state(None);
        self.reset_qr_loading("Đang xin mã QR mới…");
        self.status_msg = "Đã đăng xuất".into();
        self.publish_known_threads();
    }

    /// The account activation the GUI currently shows.
    fn stamp(&self) -> crate::account_manager::AccountStamp {
        crate::account_manager::AccountStamp::new(self.user_uin.clone(), self.active_account_epoch)
    }

    /// Toast for a finished file download: the saved path, a plain note for a cancel, or the
    /// error.
    /// Remember where the attachment at `url` was saved; reveal it when the user asked for
    /// "Mở thư mục" before it was downloaded.
    fn note_saved_attachment(&mut self, url: &str, res: &Result<(String, String), String>) {
        match res {
            Ok((_, path)) => {
                self.downloaded_files.record(url, path.as_str());
                self.remember_saved_file(url, path);
                if self.downloaded_files.take_reveal(url) {
                    reveal_in_file_manager(path);
                }
            }
            Err(_) => self.downloaded_files.cancel_reveal(url),
        }
    }

    /// Ask the worker to put the picture at `url` (or `fallback_url`) on the OS clipboard.
    pub(super) fn copy_image_to_clipboard(&mut self, url: String, fallback_url: Option<String>) {
        self.show_toast("⏳ Đang sao chép ảnh…");
        if let Some(tx) = WORKER_TX.get() {
            let _ = tx.send(WorkerCmd::CopyImageToClipboard {
                url,
                fallback_url,
                backup_scope: backup_media_scope(),
            });
        }
    }

    /// Delete the messages picked in multi-select mode (for this account only) and end the mode.
    pub(super) fn delete_selected_messages(&mut self, thread_id: &str, is_group: bool) {
        let Some(selection) = self.acct.workspace.message_selection.take() else {
            return;
        };
        let msgs: Vec<ChatMessage> = self
            .acct.thread_data.threads
            .iter()
            .find(|t| t.id == thread_id)
            .map(|t| selection.picked(&t.messages).into_iter().cloned().collect())
            .unwrap_or_default();
        if msgs.is_empty() {
            return;
        }
        self.show_toast(format!("⏳ Đang xóa {} tin nhắn…", msgs.len()));
        if let Some(tx) = WORKER_TX.get() {
            let _ = tx.send(WorkerCmd::DeleteForMeBatch {
                origin: self.stamp(),
                to_id: thread_id.to_string(),
                is_group,
                msgs,
            });
        }
    }

    /// "Lưu về máy" on a file: ask where to save it, then download it there and show it in the
    /// file manager.
    pub(super) fn save_file_as(&mut self, ctx: &egui::Context, url: String, file_name: String) {
        if url.is_empty() {
            return;
        }
        if self.save_dialog_open {
            self.show_toast("Hộp thoại chọn nơi lưu đang mở");
            return;
        }
        let name = crate::chat::resolve_attachment_file_name(Some(&file_name), &file_name, &url);
        let last_dir = self.settings.last_save_dir.clone();
        let download_dir = self.settings.download_dir.clone();
        let origin = self.stamp();
        let tx = GuiTx::new(self.event_tx.clone(), ctx.clone());
        let spawned = std::thread::Builder::new().name("save-file-dialog".into()).spawn(move || {
            let fallback = crate::storage_manager::ensure_user_download_dir(&download_dir)
                .unwrap_or_else(|_| crate::account_manager::os_downloads_dir());
            let start =
                crate::downloaded_files::save_dialog_start_dir(&last_dir, &fallback, |p| p.is_dir());
            let pick = attachments::pick_save_path(&start, &name);
            let replace = matches!(&pick, FolderPick::Picked(path) if path.exists());
            let _ = tx.send(GuiEvent::SaveTargetPicked { origin, url, pick, replace });
        });
        match spawned {
            Ok(_) => self.save_dialog_open = true,
            Err(e) => {
                crate::logger::log_error("gui::save_file_as", &format!("thread spawn failed: {e}"));
                self.show_error_toast("Không mở được hộp thoại chọn nơi lưu", None);
            }
        }
    }

    /// Start the download picked in the "save as" dialog; a cancel downloads nothing.
    fn apply_save_target(&mut self, url: String, pick: FolderPick, replace: bool) {
        let path = match pick {
            FolderPick::Picked(path) => path,
            FolderPick::Cancelled => return,
            FolderPick::LaunchFailed(e) => {
                self.show_error_toast(e, None);
                return;
            }
        };
        let target = crate::downloaded_files::SaveTarget { path, replace };
        let dir = target.dir().display().to_string();
        if self.settings.last_save_dir != dir {
            self.settings.last_save_dir = dir;
            self.settings.save();
        }
        let file_name = target.file_name();
        self.show_toast(format!("⏳ Đang tải tập tin \"{file_name}\"…"));
        self.downloaded_files.reveal_when_done(&url);
        if let Some(tx) = WORKER_TX.get() {
            let _ = tx.send(WorkerCmd::DownloadFile {
                origin: self.stamp(),
                url,
                file_name,
                download_dir: self.settings.download_dir.clone(),
                target: Some(target),
                backup_scope: backup_media_scope(),
            });
        }
    }

    /// "Mở thư mục" on an attachment: reveal its saved copy. Without one, a photo or video is
    /// downloaded and then revealed; any other file asks where to save it first.
    pub(super) fn reveal_attachment(
        &mut self,
        ctx: &egui::Context,
        url: String,
        file_name: String,
        is_media: bool,
    ) {
        let dir = crate::storage_manager::resolve_user_download_dir_path(&self.settings.download_dir);
        let clean = crate::chat::resolve_attachment_file_name(Some(&file_name), &file_name, &url);
        let found = crate::downloaded_files::locate_saved_file(
            self.downloaded_files.path_for(&url),
            &dir,
            &clean,
            |p| p.is_file(),
        )
        .or_else(|| {
            let last = self.settings.last_save_dir.trim();
            if is_media || last.is_empty() {
                return None;
            }
            crate::downloaded_files::locate_saved_file(None, last.as_ref(), &clean, |p| p.is_file())
        });
        if let Some(path) = found {
            reveal_in_file_manager(&path.display().to_string());
            return;
        }
        self.downloaded_files.forget(&url);
        if !is_media {
            self.save_file_as(ctx, url, file_name);
            return;
        }
        self.downloaded_files.reveal_when_done(&url);
        self.show_toast(format!("⏳ Tập tin chưa có trên máy, đang tải \"{clean}\" rồi mở thư mục…"));
        self.save_media(url, file_name);
    }

    fn report_file_download(&mut self, res: Result<(String, String), String>) {
        match res {
            Ok((fname, path)) => {
                // The toast's "Mở thư mục" button reveals the file on demand (#102)
                // instead of popping the file manager up after every download.
                self.show_toast_with_reveal(format!("✅ Đã lưu tập tin \"{fname}\" tại {path}"), path);
            }
            Err(e) if e == crate::download::DownloadError::Cancelled.to_string() => self.show_toast(e),
            Err(e) => {
                let msg = format!("⚠️ Lỗi lưu tập tin: {e}");
                self.status_msg = msg.clone();
                self.show_error_toast(msg, None);
            }
        }
    }

    /// Read a group's privacy flag on the store writer; the result arrives as `PrivacyFlagLoaded`.
    ///
    /// Deferred while a local-data wipe is pending (opening the store could recreate the deleted
    /// database): the toggle stays loading and is read again once the wipe ends.
    pub(super) fn request_privacy_flag_read(&self, ctx: &egui::Context, thread_id: &str, seq: u64) {
        if self.local_wipe_pending {
            return;
        }
        let stamp = self.stamp();
        let db = crate::store::db_path_for_account(&self.user_uin);
        let tid = thread_id.to_string();
        let reply_tid = tid.clone();
        let tx = self.event_tx.clone();
        let ctx = ctx.clone();
        crate::store_jobs::shared().submit_with_reply(
            db,
            "gui::privacy_flag_read",
            move |st| crate::thread_script::privacy_allowed_checked(st, &tid),
            move |result| {
                let result = result.map_err(|e| e.to_string());
                let event = GuiEvent::PrivacyFlagLoaded { stamp, thread_id: reply_tid, seq, result };
                if tx.send(event).is_err() {
                    crate::logger::log_error("gui::privacy_flag_read", "GUI event channel closed");
                }
                ctx.request_repaint();
            },
        );
    }

    /// Store a group's privacy flag on the store writer; the result arrives as `PrivacyFlagSaved`.
    pub(super) fn request_privacy_flag_write(
        &self,
        ctx: &egui::Context,
        thread_id: &str,
        seq: u64,
        target: bool,
    ) {
        let stamp = self.stamp();
        let db = crate::store::db_path_for_account(&self.user_uin);
        let tid = thread_id.to_string();
        let reply_tid = tid.clone();
        let tx = self.event_tx.clone();
        let ctx = ctx.clone();
        crate::store_jobs::shared().submit_with_reply(
            db,
            "gui::privacy_flag_write",
            move |st| {
                let val = if target { "true" } else { "false" };
                st.thread_kv_set(&tid, crate::thread_script::PRIVACY_KEY, val)?;
                let note = format!("GUI set llm_read_attachments={target}");
                if let Err(e) = st.push_script_log(&tid, "privacy", "info", &note) {
                    crate::logger::log_error("gui::privacy_flag_write", &e.to_string());
                }
                Ok(())
            },
            move |result| {
                let result = result.map_err(|e| e.to_string());
                let event = GuiEvent::PrivacyFlagSaved { stamp, thread_id: reply_tid, seq, result };
                if tx.send(event).is_err() {
                    crate::logger::log_error("gui::privacy_flag_write", "GUI event channel closed");
                }
                ctx.request_repaint();
            },
        );
    }

    /// Clear account-scoped state for `why`, group by group (see [`crate::account_reset`]).
    ///
    /// Identity fields (uin, name, avatar, epoch, login flags), settings, process-wide watch
    /// lists, backup scope and worker commands stay with the caller so their order is unchanged.
    /// Flush pending personal and group notes first: the notes and workspace groups discard them.
    /// Open dialogs include the search box, which may hold a hidden-chat PIN of the old account.
    /// A same-account refresh is never passed here by `LoginSuccess`: it keeps drafts and composer.
    /// Send one board pin call; a call that cannot reach the worker settles as refused.
    pub(super) fn send_pin_call(
        &mut self,
        thread_id: &str,
        is_group: bool,
        msg: ChatMessage,
        send: crate::pin_pending::PinSend,
    ) {
        let msg_id = msg.id.clone();
        let cmd = WorkerCmd::PinMessage {
            origin: crate::account_manager::AccountStamp::new(self.user_uin.clone(), self.active_account_epoch),
            thread_id: thread_id.to_string(),
            is_group,
            msg,
            pin: send.pin,
            topic_id: send.topic_id,
            seq: send.seq,
        };
        if !WORKER_TX.get().is_some_and(|tx| tx.send(cmd).is_ok()) {
            let settle = self.pin_tracker.settle(thread_id, &msg_id, send.seq, Err(()));
            self.apply_pin_settle(thread_id, &msg_id, settle);
        }
    }

    /// Apply the tracker's decision for a board pin answer.
    fn apply_pin_settle(&mut self, thread_id: &str, msg_id: &str, settle: crate::pin_pending::Settle) {
        use crate::pin_pending::Settle;
        match settle {
            Settle::Ignore => {}
            Settle::Apply(state) => {
                if let Some(m) = self
                    .acct.thread_data.threads
                    .iter_mut()
                    .find(|t| t.id == thread_id)
                    .and_then(|t| t.messages.iter_mut().find(|m| m.id == msg_id))
                {
                    m.is_pinned = state.pinned;
                    m.board_topic_id = state.topic_id;
                }
                self.chat_data_version.bump();
                self.persist_threads_async();
            }
            Settle::Next(send) => {
                let target = self.acct.thread_data.threads.iter().find(|t| t.id == thread_id).and_then(|t| {
                    t.messages.iter().find(|m| m.id == msg_id).map(|m| (t.is_group, m.clone()))
                });
                match target {
                    Some((is_group, msg)) => self.send_pin_call(thread_id, is_group, msg, send),
                    None => self.pin_tracker.forget(thread_id, msg_id),
                }
            }
        }
    }

    pub(super) fn reset_account_scoped_state(&mut self, why: crate::account_reset::ResetKind) {
        use crate::account_reset::{clears, ResetGroup};
        self.persist_ledger.reset();
        if clears(why, ResetGroup::ThreadData) {
            self.acct.thread_data = account_state::ThreadDataState::default();
            self.acct.cloud_library = cloud_library::CloudLibraryState::default();
            self.acct.phone_book = phone_book::PhoneBookState::default();
            self.history_jump.cancel();
            self.pin_tracker.clear();
            self.clear_chat_view_caches();
        }
        if clears(why, ResetGroup::AccountProfile) {
            self.acct.profile = account_state::AccountProfileState::default();
            self.clear_feed_state();
        }
        if clears(why, ResetGroup::Drafts) {
            self.acct.drafts = account_state::DraftsState::default();
        }
        if clears(why, ResetGroup::Composer) {
            self.acct.composer = account_state::ComposerState::default();
        }
        if clears(why, ResetGroup::OpenDialogs) {
            self.acct.dialogs = account_state::OpenDialogsState::default();
            self.clear_toast();
        }
        if clears(why, ResetGroup::Workspace) {
            self.acct.workspace = account_state::GroupWorkspaceState::default();
            self.privacy_flags.clear();
            self.doc_previews.clear();
            self.doc_preview_blobs.clear();
            self.doc_preview_thumbs.clear();
        }
        if clears(why, ResetGroup::MediaCaches) {
            self.clear_map_cache_and_viewer();
            self.clear_pending_texture_uploads();
        }
        if clears(why, ResetGroup::SavedAndScheduled) {
            self.acct.saved = account_state::SavedScheduledState::default();
        }
        if clears(why, ResetGroup::Notes) {
            self.close_notes_for_identity_change();
        }
    }

    /// Clear active thread's unread badge and advance its read-point when focused (#146).
    fn mark_active_thread_read_if_focused(&mut self, ctx: &egui::Context) {
        if !self.effective_window_focused(ctx) {
            return;
        }
        let Some((tid, hidden)) = self
            .acct.thread_data.threads
            .get(self.acct.thread_data.selected_thread_index)
            .map(|t| (t.id.clone(), t.presentation.hidden))
        else {
            return;
        };
        if self.is_thread_hidden_locked(&tid, hidden) {
            return;
        }
        let Some(t) = self.acct.thread_data.threads.get_mut(self.acct.thread_data.selected_thread_index) else {
            return;
        };
        let had_unread = self.acct.thread_data.unread_counts.remove(&tid).is_some();
        let had_react = self.acct.thread_data.reaction_unread_counts.remove(&tid).is_some();
        if !had_unread && !had_react {
            return;
        }
        for m in &t.messages {
            if !m.id.is_empty() {
                self.acct.thread_data.notified_msg_ids.insert(m.id.clone());
            }
        }
        if let Some(mid) = advance_thread_read_point(t) {
            let db = crate::store::db_path_for_account(&self.user_uin);
            crate::store_jobs::shared()
                .submit(db, "gui::set_thread_read", move |st| st.set_thread_read(&tid, &mid));
        }
        let total_unread: usize = self.acct.thread_data.unread_counts.values().sum();
        let title = if total_unread > 0 {
            format!("({total_unread}) 1807zalo")
        } else {
            "1807zalo".to_string()
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
    }

    /// Tell the server the open conversation was read, once per newest incoming message, so the
    /// phone drops its unread badge too. Checked every frame rather than on click: a thread is
    /// also opened from shortcuts, notifications and search, and messages arrive while it is open.
    fn send_seen_for_active_thread(&mut self, ctx: &egui::Context) {
        if self.settings.block_seen || self.page != Page::Messages || !self.effective_window_focused(ctx) {
            return;
        }
        let Some(t) = self.acct.thread_data.threads.get(self.acct.thread_data.selected_thread_index) else {
            return;
        };
        if self.is_thread_hidden_locked(&t.id, t.presentation.hidden) {
            return;
        }
        let tid = t.id.clone();
        self.report_thread_seen(&tid);
    }

    /// Queue a receipt for the incoming messages of `tid` not reported yet in this session.
    pub(super) fn report_thread_seen(&mut self, tid: &str) {
        if self.settings.block_seen {
            return;
        }
        let Some(t) = self.acct.thread_data.threads.iter().find(|t| t.id == tid) else {
            return;
        };
        let sent = self.acct.thread_data.seen_sent.get(tid).map(String::as_str);
        let targets = crate::seen_receipt::targets(&t.messages, sent);
        let Some(newest) = targets.last().map(|t| t.msg_id.clone()) else {
            return;
        };
        let is_group = t.is_group;
        let queued = WORKER_TX.get().is_some_and(|tx| {
            tx.send(WorkerCmd::SendSeen {
                origin: crate::account_manager::AccountStamp::new(self.user_uin.clone(), self.active_account_epoch),
                thread_id: tid.to_owned(),
                is_group,
                targets,
            })
            .is_ok()
        });
        if queued {
            self.acct.thread_data.seen_sent.insert(tid.to_owned(), newest);
        }
    }

    /// "Đánh dấu đã đọc": move the read point to the newest message and report it to Zalo, again
    /// if this session already did, so the menu also retries a receipt that had no effect.
    pub(super) fn mark_thread_read(&mut self, tid: &str) {
        self.acct.thread_data.unread_counts.remove(tid);
        self.acct.thread_data.reaction_unread_counts.remove(tid);
        if let Some(t) = self.acct.thread_data.threads.iter_mut().find(|t| t.id == tid) {
            if let Some(mid) = advance_thread_read_point(t) {
                let (tid, db) = (tid.to_owned(), crate::store::db_path_for_account(&self.user_uin));
                crate::store_jobs::shared()
                    .submit(db, "gui::set_thread_read", move |st| st.set_thread_read(&tid, &mid));
            }
        }
        self.acct.thread_data.seen_sent.remove(tid);
        self.report_thread_seen(tid);
    }

    /// Drops any pending non-call texture uploads and unblocks their keys in `loading_stickers`.
    fn clear_pending_texture_uploads(&mut self) {
        while let Some((key, _)) = self.pending_texture_uploads.pop_front() {
            self.loading_stickers.remove(&key);
        }
    }

    /// Uploads a decoded image to GPU memory and protects it in `last_frame_textures` until rendered.
    fn upload_decoded_texture(&mut self, ctx: &egui::Context, key: String, image: egui::ColorImage) {
        let options = if is_call_texture_key(&key) {
            TextureOptions::LINEAR
        } else {
            TextureOptions {
                mipmap_mode: Some(egui::TextureFilter::Linear),
                ..TextureOptions::LINEAR
            }
        };
        let bytes = (image.resolution()[0] as u64)
            .saturating_mul(image.resolution()[1] as u64)
            .saturating_mul(4);
        let tex = ctx.load_texture(&key, image, options);
        install_uploaded_texture(
            &mut self.sticker_textures,
            &mut self.texture_lru,
            &mut self.last_frame_textures,
            &mut self.loading_stickers,
            (key, tex, bytes),
            self.active_call.is_some(),
        );
    }

    /// Uploads at most `MAX_TEXTURE_UPLOADS_PER_FRAME` pending textures and schedules another frame if more wait.
    fn drain_pending_texture_uploads(&mut self, ctx: &egui::Context) {
        if self.pending_texture_uploads.is_empty() {
            return;
        }
        let (batch, has_more) = take_pending_upload_batch(
            &mut self.pending_texture_uploads,
            MAX_TEXTURE_UPLOADS_PER_FRAME,
        );
        for (key, PendingTextureUpload { image, backup }) in batch {
            if backup.as_ref().is_some_and(|(scope, _)| !scope.is_current()) {
                self.loading_stickers.remove(&key);
                continue;
            }
            self.upload_decoded_texture(ctx, key, image);
        }
        if has_more {
            ctx.request_repaint();
        }
    }

    fn check_events(&mut self, ctx: &egui::Context) {
        self.handle_events(ctx, Some(crate::event_budget::EVENT_BUDGET));
    }

    /// Handle the events a budget-limited frame left queued, all of them, before an action that
    /// ends the shown account turn (switch, add account, logout): a live batch still waiting
    /// would otherwise fail the turn check of the next frame and never reach the list or disk.
    pub(crate) fn drain_event_backlog(&mut self, ctx: &egui::Context) {
        if self.deferred_event.is_some() {
            self.handle_events(ctx, None);
        }
    }

    /// Drain the event queue. With a `budget`, the drain stops once it has passed (after at
    /// least one event) and asks for another frame; the rest of the queue keeps its order.
    fn handle_events(&mut self, ctx: &egui::Context, budget: Option<std::time::Duration>) {
        #[cfg(windows)]
        if self.windows_quit_ready {
            return;
        }
        release_cooled_failed_stickers_with_elapsed(
            &mut self.loading_stickers,
            &self.failed_stickers,
            |last_fail| last_fail.elapsed(),
        );
        let drain_started = crate::ui_perf::start();
        let oldest_sent = crate::ui_perf::take_oldest_event_age(drain_started).map(|age| {
            self.frame_log
                .counter("event_age_us", u64::try_from(age.as_micros()).unwrap_or(u64::MAX));
            drain_started.checked_sub(age).unwrap_or(drain_started)
        });
        let budget = budget.map(|b| crate::event_budget::EventBudget::new(drain_started, b));
        let mut handled: u64 = 0;
        let mut coalesced: u64 = 0;
        let mut merge_started: Option<std::time::Instant> = None;
        loop {
            if let Some(started) = merge_started.take() {
                self.frame_log.stage("merge", started.elapsed());
            }
            if budget.is_some_and(|b| b.exhausted(crate::ui_perf::start(), handled)) {
                if self.deferred_event.is_none() {
                    self.deferred_event = self.event_rx.try_recv().ok();
                }
                if self.deferred_event.is_some() {
                    self.frame_log.counter("events_deferred", 1);
                    crate::ui_perf::keep_oldest_event(oldest_sent.unwrap_or(drain_started));
                    ctx.request_repaint();
                }
                break;
            }
            let event = if let Some(event) = self.deferred_event.take() {
                event
            } else {
                let Ok(event) = self.event_rx.try_recv() else {
                    break;
                };
                event
            };
            handled += 1;
            let Some(event) = accept_login_attempt_event(&crate::login_attempt::ATTEMPTS, event) else {
                continue;
            };
            let mut event = event;
            if matches!(&event, GuiEvent::LiveThreadsUpdated { .. }) {
                // Fold the live batches queued right behind this one into a single merge pass;
                // the first event that does not fold is handled next.
                let threads = &self.acct.thread_data.threads;
                let rx = &self.event_rx;
                let (folded, refused) = crate::event_budget::coalesce_following(
                    &mut event,
                    || rx.try_recv().ok(),
                    |into, next| fold_live_batch(into, next, |id| threads.iter().any(|t| t.id == id)),
                    crate::event_budget::MAX_COALESCED,
                );
                self.deferred_event = refused;
                handled += folded as u64;
                coalesced += folded as u64;
            }
            if changes_message_data(&event) {
                self.chat_data_version.bump();
            }
            if is_thread_merge_event(&event) {
                let received = crate::ui_perf::start();
                self.frame_log.mark_received(received);
                merge_started = Some(received);
            }
            #[cfg(windows)]
            if self.windows_quit_deadline_secs.is_some()
                && !matches!(&event, GuiEvent::SettingsSaveFailed | GuiEvent::SettingsFlushed)
            {
                continue;
            }
            let startup_summaries = matches!(&event, GuiEvent::StartupThreadsLoaded { .. });
            let live_delivery = matches!(&event, GuiEvent::LiveThreadsUpdated { .. });
            let is_history_delivery = matches!(&event, GuiEvent::HistoryThreadsLoaded { .. });
            let history_user_initiated = matches!(
                &event,
                GuiEvent::HistoryThreadsLoaded {
                    user_initiated: true,
                    ..
                }
            );
            let history_window_edge = match &event {
                GuiEvent::HistoryThreadsLoaded { window_edge_ts, .. } => *window_edge_ts,
                _ => None,
            };
            let cur_epoch = crate::account_manager::account_epoch();
            if self.account_switch_in_flight
                && held_batch_owner(&event).is_some_and(|(account, epoch)| {
                    crate::switch_hold::holds(account, epoch, &self.user_uin, self.active_account_epoch, cur_epoch)
                })
            {
                self.acct.thread_data.switch_held.push(event);
                continue;
            }
            let event_matches_active = !self.account_switch_in_flight && !self.user_uin.is_empty();
            let event = match event {
                GuiEvent::StartupThreadsLoaded {
                    account,
                    epoch,
                    threads,
                }
                | GuiEvent::SyncThreadsUpdated {
                    account,
                    epoch,
                    threads,
                } => {
                    if !event_matches_active
                        || self.user_uin != account
                        || self.active_account_epoch != epoch
                        || cur_epoch != epoch
                    {
                        continue;
                    }
                    GuiEvent::ThreadsUpdated {
                        account,
                        epoch,
                        threads: self.without_pending_deletes(threads),
                    }
                }
                GuiEvent::ThreadsUpdated {
                    account,
                    epoch,
                    threads,
                } => {
                    if !event_matches_active
                        || self.user_uin != account
                        || self.active_account_epoch != epoch
                        || cur_epoch != epoch
                    {
                        continue;
                    }
                    GuiEvent::ThreadsUpdated {
                        account,
                        epoch,
                        threads: self.without_pending_deletes(threads),
                    }
                }
                GuiEvent::LiveThreadsUpdated {
                    account,
                    epoch,
                    threads,
                } => {
                    if !event_matches_active
                        || self.user_uin != account
                        || self.active_account_epoch != epoch
                        || cur_epoch != epoch
                    {
                        continue;
                    }
                    GuiEvent::LiveThreadsUpdated {
                        account,
                        epoch,
                        threads: self.without_pending_deletes(threads),
                    }
                }
                GuiEvent::HistoryThreadsLoaded {
                    threads,
                    account_uin,
                    epoch,
                    user_initiated,
                    window_edge_ts,
                } => {
                    if !event_matches_active
                        || self.user_uin != account_uin
                        || self.active_account_epoch != epoch
                        || cur_epoch != epoch
                    {
                        continue;
                    }
                    GuiEvent::HistoryThreadsLoaded {
                        threads: self.without_pending_deletes(threads),
                        account_uin,
                        epoch,
                        user_initiated,
                        window_edge_ts,
                    }
                }
                GuiEvent::FriendsLoaded {
                    account,
                    epoch,
                    ids,
                } => {
                    if !event_matches_active
                        || self.user_uin != account
                        || self.active_account_epoch != epoch
                        || cur_epoch != epoch
                    {
                        continue;
                    }
                    GuiEvent::FriendsLoaded {
                        account,
                        epoch,
                        ids,
                    }
                }
                GuiEvent::MuteSnapshotSynced {
                    account,
                    epoch,
                    mute_map,
                } => {
                    if !event_matches_active
                        || self.user_uin != account
                        || self.active_account_epoch != epoch
                        || cur_epoch != epoch
                    {
                        continue;
                    }
                    GuiEvent::MuteSnapshotSynced {
                        account,
                        epoch,
                        mute_map,
                    }
                }
                GuiEvent::GroupNamesSynced {
                    account,
                    epoch,
                    names,
                } => {
                    if !event_matches_active
                        || self.user_uin != account
                        || self.active_account_epoch != epoch
                        || cur_epoch != epoch
                    {
                        continue;
                    }
                    GuiEvent::GroupNamesSynced {
                        account,
                        epoch,
                        names,
                    }
                }
                GuiEvent::PinnedSnapshotSynced {
                    account,
                    epoch,
                    pinned_ids,
                } => {
                    if !event_matches_active
                        || self.user_uin != account
                        || self.active_account_epoch != epoch
                        || cur_epoch != epoch
                    {
                        continue;
                    }
                    GuiEvent::PinnedSnapshotSynced {
                        account,
                        epoch,
                        pinned_ids,
                    }
                }
                GuiEvent::MuteEventsReceived {
                    account,
                    epoch,
                    events,
                } => {
                    if !event_matches_active
                        || self.user_uin != account
                        || self.active_account_epoch != epoch
                        || cur_epoch != epoch
                    {
                        continue;
                    }
                    GuiEvent::MuteEventsReceived {
                        account,
                        epoch,
                        events,
                    }
                }
                event => event,
            };
            let delivery = ThreadDelivery {
                startup_summaries,
                live_delivery,
                is_history_delivery,
                history_user_initiated,
                history_window_edge,
            };
            match self.handle_gui_event(ctx, event, delivery) {
                EventFlow::Next => {}
                #[cfg(windows)]
                EventFlow::Stop => break,
                EventFlow::Exit => return,
            }
        }
        if let Some(started) = merge_started {
            self.frame_log.stage("merge", started.elapsed());
        }
        self.frame_log.counter("events", handled);
        if coalesced > 0 {
            self.frame_log.counter("events_coalesced", coalesced);
        }
    }

    /// Handle one event that passed the drain checks of `handle_events`. `Stop` ends this frame's
    /// drain like the old `break`; `Exit` leaves `handle_events` before its frame counters, like
    /// the old early `return`.
    fn handle_gui_event(&mut self, ctx: &egui::Context, event: GuiEvent, delivery: ThreadDelivery) -> EventFlow {
        match event {
            GuiEvent::NotificationAuthorization { request_id, result } => {
                self.notification_authorization.finish(request_id, result);
            }
            GuiEvent::BackupProgress { operation, phase } => {
                if self.matches_backup_operation(&operation) && !operation.is_cancelled() {
                    self.backup_status = phase;
                }
            }
            GuiEvent::AutoBackupDue(uin) => {
                if self.is_logged_in && self.user_uin == uin && self.backup_operation.is_none() {
                    self.run_backup(true);
                }
            }
            GuiEvent::OfferRestore { uin } => self.offer_restore(&uin),
            GuiEvent::DriveFiles { uin, event } => self.on_drive_files_event(&uin, event),
            GuiEvent::LocalBackupProgress { operation, phase } => {
                if self.matches_backup_operation(&operation) && !operation.is_cancelled() {
                    self.local_backup.status = phase;
                }
            }
            GuiEvent::LocalBackupFinished { operation, result } => {
                if !self.matches_backup_operation(&operation) {
                    return EventFlow::Next;
                }
                self.backup_operation = None;
                                self.finish_local_backup(result);
            }
            GuiEvent::BackupKeyRecovered { operation, result } => {
                if !self.matches_backup_operation(&operation) {
                    return EventFlow::Next;
                }
                self.backup_operation = None;
                match result {
                    Ok(key) if !operation.is_cancelled() => {
                        self.backup_key = key;
                        self.backup_status =
                            "Đã xác minh khóa. Hãy chọn Nhập bản sao lưu.".into();
                    }
                    Ok(_) => self.backup_status = "Đã hủy tìm khóa".into(),
                    Err(error) => self.backup_status = error,
                }
            }
            GuiEvent::SettingsPathPicked {
                uin,
                epoch,
                purpose,
                pick,
            } => {
                self.settings_pick_in_flight = false;
                if crate::chat::matches_account_activation(
                    &uin,
                    epoch,
                    &self.user_uin,
                    crate::account_manager::account_epoch(),
                ) {
                    self.apply_settings_pick(purpose, pick);
                }
            }
            GuiEvent::HistoryImportFinished { uin, epoch, result } => {
                let current = crate::chat::matches_account_activation(
                    &uin,
                    epoch,
                    &self.user_uin,
                    crate::account_manager::account_epoch(),
                );
                self.finish_history_import(current, result);
            }
            GuiEvent::BackupFileSelected { operation, path } => {
                if !self.matches_backup_operation(&operation) {
                    return EventFlow::Next;
                }
                self.backup_operation = None;
                self.backup_status.clear();
                if let Some(path) = path.filter(|_| !operation.is_cancelled()) {
                    self.backup_key = zeroize::Zeroizing::new(String::new());
                    self.backup_file = Some(path);
                }
            }
            GuiEvent::BackupImportFinished { operation, result } => {
                self.tombstones.0 = None;
                if !self.matches_backup_operation(&operation) {
                    return EventFlow::Next;
                }
                self.backup_operation = None;
                self.backup_status = match result {
                    Ok((report, updates, refreshed)) => {
                        for incoming in updates {
                            if let Some(existing) =
                                self.acct.thread_data.threads.iter_mut().find(|t| t.id == incoming.id)
                            {
                                crate::chat::merge_thread_into(existing, incoming, false);
                            } else {
                                self.acct.thread_data.threads.push(incoming);
                            }
                        }
                        self.acct.thread_data.local_history_request = None;
                        self.acct.thread_data.local_history_failed = false;
                        self.acct.thread_data.hydrated_threads.clear();
                        self.acct.thread_data.history_reached_start.clear();
                        self.acct.thread_data.history_local_end.clear();
                        format!("Đã nhập {} tin nhắn · {} tệp · {} loại chưa hỗ trợ · {} tệp không có trong sao lưu{}", report.messages_added, report.media_added, report.unsupported_records, report.missing_media, if refreshed { "" } else { " · Không thể làm mới hội thoại, hãy mở lại ứng dụng" })
                    }
                    Err(error) => format!("Không thể nhập bản sao lưu: {error}"),
                };
                self.show_toast(self.backup_status.clone());
            }
            GuiEvent::QrReady { qr_login, qr_image } => {
                let blurred = blur_qr_color_image(&qr_image);
                self.qr_texture =
                    Some(ctx.load_texture("qr_code_tex", qr_image, TextureOptions::NEAREST));
                self.qr_blurred_texture =
                    Some(ctx.load_texture("qr_code_blur_tex", blurred, TextureOptions::LINEAR));
                self.qr_state = QrVisualState::Ready;
                self.qr_scanned_name.clear();
                let timeout = qr_login.qr_timeout.max(10);
                self.qr_timeout_secs = timeout;
                self.qr_expires_at_ui_time = Some(ctx.input(|i| i.time) + timeout as f64);
                self.qr_status = "Mở ứng dụng Zalo trên điện thoại và quét mã".into();
                self.login_in_progress = false;
            }
            GuiEvent::QrScanned { name } => {
                self.qr_state = QrVisualState::Scanned;
                self.qr_scanned_name = name.clone();
                self.qr_expires_at_ui_time = None;
                self.qr_status =
                    format!("Đã quét bởi {name} — Vui lòng bấm Đăng nhập trên điện thoại…");
            }
            GuiEvent::ForLoginAttempt { .. } => {}
            GuiEvent::QrFailed(err) => {
                self.login_in_progress = false;
                self.qr_state = QrVisualState::ExpiredOrFailed;
                self.qr_expires_at_ui_time = None;
                self.qr_status = err;
            }
            GuiEvent::LoginSuccess { .. } if self.account_switch_in_flight => {
            }
            GuiEvent::SessionRefreshed { origin, name, uin, avatar } => {
                if crate::account_bind::result_applies(&origin, &self.user_uin, self.active_account_epoch)
                    && uin == self.user_uin
                {
                    if !name.is_empty() {
                        self.user_name = name;
                    }
                    if avatar.is_some() {
                        self.user_avatar = avatar;
                    }
                    if !self.split_priority_state.has_in_flight() {
                        self.restore_split_priority_inbox_for_uin(Some(&uin));
                    }
                    self.status_msg = "Trực tuyến · Đồng bộ thời gian thực".into();
                }
            }
            GuiEvent::LoginSuccess { name, uin, avatar } => {
                self.saved_accounts.invalidate();
                // Đổi acc: flush note pending của acc cũ TRƯỚC khi đổi identity,
                // rồi clear cache workspace để acc mới không thấy/đè state cũ.
                if self.user_uin != uin {
                    self.flush_personal_note();
                    self.reset_backup_ui();
                    self.phone_sync_progress = 0.0;
                    self.phone_sync_status.clear();
                    self.phone_sync_last_report = None;
                    set_backup_media_scope(&uin);
                    self.flush_group_note_pending();
                    self.reset_archived_chat_state(Some(&uin));
                } else if !self.is_logged_in {
                    self.flush_group_note_pending();
                    self.reset_archived_chat_state(Some(&uin));
                } else if !self.split_priority_state.has_in_flight() {
                    self.restore_split_priority_inbox_for_uin(Some(&uin));
                }
                let prev_uin = self.user_uin.clone();
                let is_refresh = self.is_logged_in && self.user_uin == uin;
                self.is_logged_in = true;
                self.has_saved_credentials_cached = true;
                self.pending_add_account_uin = None;
                self.account_switch_in_flight = false;
                self.user_name = name;
                self.clear_feed_state();
                self.user_uin = uin;
                crate::account_manager::set_active_uin(&self.user_uin);
                self.active_account_epoch = crate::account_manager::account_epoch();
                if let Some(tx) = WORKER_TX.get() {
                    let _ = tx.send(WorkerCmd::ReconcileOutbox { origin: self.stamp() });
                }
                self.background_unread.remove(&self.user_uin);
                if !is_refresh {
                    self.settings.switch_account_preferences(
                        Some(&prev_uin),
                        &self.user_uin,
                        crate::login::unix_now(),
                    );
                    self.settings.save();
                }
                if avatar.is_some() {
                    self.user_avatar = avatar;
                }
                if !is_refresh {
                    self.reset_account_scoped_state(crate::account_reset::ResetKind::IdentityChanged);
                    self.refresh_scheduled_items();
                    self.refresh_saved_items();
                    self.publish_known_threads();
                }
                self.login_in_progress = false;
                self.composer_sticker_cache.retain(|_, v| !v.is_empty());
                self.status_msg = "Trực tuyến · Đồng bộ thời gian thực".into();
                if !self.app_locked {
                    self.app_lock_ui.last_activity_ui_time = ctx.input(|i| i.time);
                }
            }
            GuiEvent::LoginFailed(failure) => {
                self.login_in_progress = false;
                if self.status_msg == crate::login_error::AUTHENTICATING_STATUS {
                    self.status_msg.clear();
                }
                self.login_status_msg = failure.message();
                self.login_failure = Some(failure);
            }
            GuiEvent::FriendsLoaded { ids, .. } => {
                if !ids.is_empty() {
                    self.acct.profile.friend_ids = ids;
                    for t in &mut self.acct.thread_data.threads {
                        if !t.is_group
                            && !crate::chat::is_cloud_thread(t, &self.acct.profile.send2me_id)
                            && !crate::chat::is_oa_or_system_thread(t)
                        {
                            t.presentation.is_friend = Some(self.acct.profile.friend_ids.contains(&t.id));
                        }
                    }
                    self.acct.thread_data.thread_list_cache = None;
                }
            }
            #[cfg(windows)]
            GuiEvent::SettingsSaveFailed => self.show_error_toast("Không thể lưu cài đặt.", Some(RetryAction::SaveSettings)),
            #[cfg(windows)]
            GuiEvent::SettingsFlushed => {
                self.finish_windows_quit(ctx);
                return EventFlow::Stop;
            }
            GuiEvent::StartupThreadsLoaded { .. } | GuiEvent::SyncThreadsUpdated { .. } => {}
            GuiEvent::AroundMessageLoaded { request, outcome } => {
                self.on_around_message_loaded(ctx, request, outcome);
            }
            GuiEvent::LocalHistoryLoaded { request, thread } => {
                let Some(selected) = self.acct.thread_data.threads.get_mut(self.acct.thread_data.selected_thread_index) else {
                    return EventFlow::Next;
                };
                if !request.is_current(
                    self.acct.thread_data.local_history_request.as_ref(),
                    &self.user_uin,
                    &selected.id,
                    crate::account_manager::account_epoch(),
                ) {
                    return EventFlow::Next;
                }
                if let Some(page) = thread {
                    ensure_cjk_font(ctx, thread_texts(std::slice::from_ref(&page)));
                    crate::chat::merge_thread_into(selected, page, true);
                } else {
                    self.acct.thread_data.local_history_failed = true;
                    self.show_toast_kind(
                        "Không tải được tin nhắn đã lưu. Chọn lại hội thoại để thử lại.",
                        toast::ToastKind::Warning,
                    );
                }
            }
            GuiEvent::ThreadsUpdated {
                threads: updates, ..
            }
            | GuiEvent::LiveThreadsUpdated {
                threads: updates, ..
            }
            | GuiEvent::HistoryThreadsLoaded {
                threads: updates, ..
            } => {
                if delivery.live_delivery {
                    let data = &mut self.acct.thread_data;
                    for update in &updates {
                        let known = data.threads.iter().find(|t| t.id == update.id);
                        data.typing.message_arrived(update, known.map_or(&[], |t| &t.messages));
                    }
                    for update in &updates {
                        for message in &update.messages {
                            self.announce_message(&update.id, message, crate::chat_motion::Appear::Received);
                        }
                    }
                }
                self.merge_thread_batch(ctx, updates, delivery);
            }
            GuiEvent::SessionExpired { origin, .. }
                if !crate::account_bind::result_applies(&origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::SessionExpired { origin: _, reason } => {
                self.flush_personal_note();
                self.close_notes_for_identity_change();
                self.reset_backup_ui();
                self.phone_sync_progress = 0.0;
                self.phone_sync_status.clear();
                self.phone_sync_last_report = None;
                let was_logged_in = self.is_logged_in;
                self.clear_feed_state();
                self.is_logged_in = false;
                self.acct.profile.shared_labels = shared_labels::SharedLabelsUi::default();
                self.acct.profile.forward_category.clear();
                self.map_viewer = None;
                if was_logged_in || self.qr_texture.is_none() {
                    self.reset_qr_loading(format!(
                        "{reason} — Quét mã QR bên dưới để khôi phục phiên trực tuyến."
                    ));
                }
                self.status_msg = format!("{reason} (Lịch sử tin nhắn vẫn được bảo toàn)");
            }
            GuiEvent::SessionUnreachable { ref origin, .. }
                if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::SessionUnreachable { reason, .. } => {
                // Only the network failed: stay logged in, keep the thread list, and
                // let the next poll retry (#21).
                self.status_msg = format!("⚠️ {reason} — đang thử lại…");
            }
            GuiEvent::LocalDataWipeFailed(reason) => {
                self.local_wipe_pending = false;
                self.privacy_flags.drop_pending_reads();
                crate::logger::log_error("gui::wipe_local_data", &reason);
                self.show_error_toast(
                    "Chưa xoá được dữ liệu cục bộ vì còn thao tác ghi đang chạy. Vui lòng thử lại.",
                    None,
                );
            }
            GuiEvent::LocalDataWiped => {
                self.tombstones.0 = None;
                self.local_wipe_pending = false;
                self.login_in_progress = false;
                self.reset_backup_ui();
                self.phone_sync_progress = 0.0;
                self.phone_sync_status.clear();
                self.phone_sync_last_report = None;
                set_backup_media_scope(&self.user_uin);
                self.reset_account_scoped_state(crate::account_reset::ResetKind::LocalDataWiped);
                if let Ok(mut watch) = VANISH_THREADS.lock() {
                    *watch = (String::new(), 0, Vec::new());
                }
            }
            GuiEvent::BackgroundAccountActivity(activity) => {
                self.handle_background_account_activity(activity);
            }
            GuiEvent::LoggedOut => {
                self.reset_session_ui_after_logout();
                self.refresh_saved_credentials_cache();
            }
            GuiEvent::AccountSwitchFailed { message, current } => {
                self.account_switch_in_flight = false;
                self.acct.composer.loading_link_previews.clear();
                self.deferred_incoming_call = None;
                if self.login_in_progress || self.qr_texture.is_some() {
                    self.login_in_progress = false;
                    self.qr_texture = None;
                    self.qr_state = QrVisualState::ExpiredOrFailed;
                    self.qr_status = "Mã QR cũ đã hết hiệu lực, vui lòng tạo mã mới.".into();
                    self.login_status_msg = self.qr_status.clone();
                }
                self.status_msg = message.clone();
                self.show_toast(message);
                self.reconcile_after_failed_switch(current);
                if !self.account_switch_in_flight {
                    self.replay_switch_held();
                }
            }
            GuiEvent::AccountSwitched {
                uin,
                epoch,
                name,
                avatar,
                send2me_id,
                mut threads,
                seq,
            } => {
                self.saved_accounts.invalidate();
                if epoch < self.active_account_epoch
                    || crate::account_manager::account_epoch() != epoch
                {
                    crate::account_bind::finish_switch(seq);
                    self.account_switch_in_flight = false;
                    self.switch_reconcile_tried = false;
                    self.deferred_incoming_call = None;
                    self.replay_switch_held();
                    return EventFlow::Next;
                }
                self.acct.thread_data.switch_held.clear();
                self.switch_reconcile_tried = false;
                self.active_call = None;
                self.ringing_call_id = None;
                if let Some(call) = self.deferred_incoming_call.take() {
                    let _ = self.event_tx.send(call);
                }
                let prev_uin = self.user_uin.clone();
                self.flush_personal_note();
                self.flush_group_note_pending();
                self.reset_account_scoped_state(crate::account_reset::ResetKind::IdentityChanged);
                self.reset_backup_ui();
                self.phone_sync_progress = 0.0;
                self.phone_sync_status.clear();
                self.phone_sync_last_report = None;
                set_backup_media_scope(&uin);
                self.is_logged_in = true;
                self.has_saved_credentials_cached = true;
                self.pending_add_account_uin = None;
                self.account_switch_in_flight = false;
                self.clear_feed_state();
                self.user_uin = uin;
                crate::account_manager::set_active_uin(&self.user_uin);
                self.active_account_epoch = epoch;
                if let Some(tx) = WORKER_TX.get() {
                    let _ = tx.send(WorkerCmd::ReconcileOutbox { origin: self.stamp() });
                }
                crate::account_bind::finish_switch(seq);
                self.acct.profile.send2me_id = send2me_id;
                let switch_now = crate::login::unix_now();
                self.settings.switch_account_preferences(
                    Some(&prev_uin),
                    &self.user_uin,
                    switch_now,
                );
                crate::chat::apply_pinned_threads(
                    &mut threads,
                    &self.settings.pinned_threads,
                );
                for t in threads.iter_mut() {
                    crate::unread::apply_muted_settings_to_thread(
                        &self.settings.muted_threads,
                        t,
                        switch_now,
                    );
                }
                self.settings.save();
                self.acct.thread_data.thread_list_cache = None;
                self.background_unread.remove(&self.user_uin);
                self.acct.thread_data.unread_counts = unread_counts_from_read_points(&threads);
                self.user_name = name.clone();
                self.user_avatar = avatar;
                self.acct.thread_data.threads = threads;
                self.refresh_vanish_watch();
                self.status_msg = format!("Đã chuyển sang tài khoản {name}");
                let switched_uin = self.user_uin.clone();
                self.reset_archived_chat_state(Some(&switched_uin));
                self.refresh_scheduled_items();
                self.refresh_saved_items();
                self.publish_known_threads();
                if let Some(tx) = WORKER_TX.get() {
                    let _ = tx.send(WorkerCmd::RefreshThreads);
                }
                if !self.app_locked {
                    self.app_lock_ui.last_activity_ui_time = ctx.input(|i| i.time);
                }
            }
            GuiEvent::MessageSent { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::MessageSent {
                origin: _,
                client_message_id,
                thread_id,
                text,
                msg_id,
                mentions,
            } => {
                self.clear_sent_draft(&thread_id, &text);
                self.clear_held_sent_draft(&thread_id, &text);
                if let Some((t, held)) = self.send_result_owner(&thread_id, &client_message_id) {
                    let mut sent =
                        crate::outgoing::sent_message(&client_message_id, &msg_id, text, None);
                    crate::outgoing_mentions::record(&mut sent, &mentions);
                    t.preview = sent.text.clone();
                    t.time = sent.time.clone();
                    let tid = t.id.clone();
                    crate::outgoing::confirm(t, sent);
                    if !held {
                        self.persist_thread(tid);
                    }
                }
                self.status_msg = format!("Đã gửi tin nhắn lúc {}", crate::ui::clock());
            }
            GuiEvent::StickerSent { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::StickerSent {
                origin: _,
                client_message_id,
                thread_id,
                msg_id,
                sticker_id,
                cate_id,
                sticker_type,
            } => {
                let now = crate::ui::clock();
                let final_id = if msg_id.is_empty() {
                    format!("out_{client_message_id}")
                } else {
                    msg_id
                };
                let sent = ChatMessage {
                    id: final_id,
                    client_message_id,
                    sender: "Tôi".into(),
                    text: "[Nhãn dán]".into(),
                    time: now.clone(),
                    is_outgoing: true,
                    ts: (crate::login::unix_now() * 1000),
                    sticker_id: Some(sticker_id),
                    sticker_cate_id: Some(cate_id),
                    sticker_type: Some(sticker_type),
                    ..Default::default()
                };
                self.announce_message(&thread_id, &sent, crate::chat_motion::Appear::Sent);
                if let Some((t, held)) = self.send_result_owner(&thread_id, &sent.client_message_id) {
                    t.preview = "[Nhãn dán]".into();
                    t.time = now;
                    merge_sent_message(t, sent);
                    let tid = t.id.clone();
                    if !held {
                        self.persist_thread(tid);
                    }
                }
                self.status_msg = format!("Đã gửi nhãn dán lúc {}", crate::ui::clock());
            }
            GuiEvent::AttachmentSent { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::AttachmentSent { origin: _, thread_id, msg } => {
                self.announce_message(&thread_id, &msg, crate::chat_motion::Appear::Sent);
                if let Some((t, held)) = self.send_result_owner(&thread_id, &msg.client_message_id) {
                    t.preview = msg.text.clone();
                    t.time = msg.time.clone();
                    let tid = t.id.clone();
                    crate::outgoing::confirm(t, msg);
                    if !held {
                        self.persist_thread(tid);
                    }
                }
                self.status_msg = format!("Đã gửi đính kèm lúc {}", crate::ui::clock());
            }
            GuiEvent::QuoteSent { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::QuoteSent {
                origin: _,
                client_message_id,
                thread_id,
                text,
                msg_id,
                quoted,
            } => {
                if let Some((t, held)) = self.send_result_owner(&thread_id, &client_message_id) {
                    let sent = crate::outgoing::sent_message(
                        &client_message_id,
                        &msg_id,
                        text,
                        Some(&quoted),
                    );
                    t.preview = sent.text.clone();
                    t.time = sent.time.clone();
                    let tid = t.id.clone();
                    crate::outgoing::confirm(t, sent);
                    if !held {
                        self.persist_thread(tid);
                    }
                }
                self.status_msg = format!("Đã gửi trả lời lúc {}", crate::ui::clock());
            }
            GuiEvent::Reacted { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::Reacted {
                origin: _,
                thread_id,
                msg_id,
                ts,
                reaction,
            } => {
                if crate::chat::is_clear_reaction(&reaction) {
                    let now_ms = crate::login::unix_now();
                    let mut target_client_id = String::new();
                    if let Some(t) = self.acct.thread_data.threads.iter().find(|t| t.id == thread_id) {
                        if let Some(m) = t.messages.iter().find(|m| {
                            (!msg_id.is_empty() && m.id == msg_id)
                                || (ts > 0 && m.ts == ts)
                        }) {
                            target_client_id = m.client_message_id.clone();
                        }
                    }
                    let mut clear_evs = vec![crate::reactions::ReactionEvent {
                        message_id: msg_id.clone(),
                        client_message_id: target_client_id.clone(),
                        thread_id: thread_id.clone(),
                        sender_id: "0".into(),
                        r_type: -1,
                        ts: now_ms,
                        ..Default::default()
                    }];
                    if !self.user_uin.is_empty() && self.user_uin != "0" {
                        clear_evs.push(crate::reactions::ReactionEvent {
                            message_id: msg_id.clone(),
                            client_message_id: target_client_id,
                            thread_id: thread_id.clone(),
                            sender_id: self.user_uin.clone(),
                            r_type: -1,
                            ts: now_ms,
                            ..Default::default()
                        });
                    }
                    self.acct.thread_data.reaction_inbox.record_new(&clear_evs);
                    let mut changed = false;
                    if let Some(t) = self.acct.thread_data.threads.iter_mut().find(|t| t.id == thread_id) {
                        changed |= self.acct.thread_data.reaction_inbox.apply_to(&mut t.messages);
                        for m in t.messages.iter_mut() {
                            if (!msg_id.is_empty() && m.id == msg_id)
                                || (ts > 0 && m.ts == ts)
                            {
                                for ev in &clear_evs {
                                    changed |= m.apply_reaction(ev);
                                }
                            }
                        }
                    }
                    if changed {
                        self.persist_thread(thread_id.clone());
                    }
                    self.status_msg = "Đã thu hồi cảm xúc".into();
                } else {
                    // Counts come only from the `chat.reaction` echo (ReactionEventsReceived);
                    // adding here as well double-counted every click.
                    self.status_msg = "Đã thả cảm xúc".into();
                }
            }
            GuiEvent::ReactionEventsReceived(events) => {
                self.apply_reaction_events(ctx, events);
            }
            GuiEvent::MessageDeleted { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::MessageDeleted {
                origin: _,
                thread_id,
                msg_id,
                ts,
            } => {
                let removed: Vec<crate::tombstone::MessageKey> = self
                    .acct.thread_data.threads
                    .iter()
                    .filter(|t| t.id == thread_id)
                    .flat_map(|t| t.messages.iter())
                    .filter(|m| !msg_id.is_empty() && (m.id == msg_id || m.storage_message_id() == msg_id))
                    .map(crate::tombstone::message_key)
                    .chain((!msg_id.is_empty()).then(|| crate::tombstone::MessageKey::new(msg_id.clone(), "")))
                    .collect();
                self.active_tombstones();
                for key in &removed {
                    self.tombstones.1.add_key(key);
                }
                if let Some(t) = self.acct.thread_data.threads.iter_mut().find(|t| t.id == thread_id) {
                    t.messages.retain(|m| {
                        !((!msg_id.is_empty() && (m.id == msg_id || m.storage_message_id() == msg_id))
                            || (msg_id.is_empty() && m.ts == ts))
                    });
                    if let Some(last) = t.messages.last() {
                        t.preview = last.text.clone();
                    }
                    self.persist_thread(thread_id.clone());
                }
                self.status_msg = "Đã xóa tin nhắn ở phía bạn".into();
            }
            GuiEvent::MessageRecalled { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::MessageRecalled {
                origin: _,
                thread_id,
                msg_id,
                ts,
            } => {
                let mut recalled_outgoing = false;
                if let Some(t) = self.acct.thread_data.threads.iter_mut().find(|t| t.id == thread_id) {
                    if let Some(m) = t.messages.iter_mut().find(|m| {
                        (!msg_id.is_empty() && (m.id == msg_id || m.storage_message_id() == msg_id))
                            || (msg_id.is_empty() && m.ts == ts)
                    }) {
                        recalled_outgoing = m.is_outgoing;
                        crate::chat::apply_recall_merge(m, "[Tin nhắn đã thu hồi]");
                    }
                    if let Some(last) = t.messages.last() {
                        t.preview = if last.text.trim() == "[Tin nhắn đã thu hồi]" {
                            "Tin nhắn đã được thu hồi".into()
                        } else {
                            last.text.clone()
                        };
                    }
                    self.persist_thread(thread_id.clone());
                }
                if recalled_outgoing {
                    self.status_msg = "Đã thu hồi tin nhắn với mọi người".into();
                    self.show_toast("Đã thu hồi tin nhắn với mọi người");
                } else {
                    self.status_msg = "Có tin nhắn vừa bị thu hồi (đã lưu lại)".into();
                }
            }
            GuiEvent::EditFailed { origin, thread_id, old_msg_id, new_text, mentions, stage, reason } => {
                crate::logger::log_error("gui::edit", &format!("edit stopped at {stage:?}: {reason}"));
                if origin.matches(&self.user_uin, self.active_account_epoch) {
                    self.recover_failed_edit(thread_id, &old_msg_id, &new_text, &mentions, stage);
                    self.status_msg = crate::message_edit::fail_toast(stage).to_string();
                    self.show_error_toast(crate::message_edit::fail_toast(stage), None);
                }
            }
            GuiEvent::MessageEdited { origin, .. }
                if !origin.matches(&self.user_uin, self.active_account_epoch) => {}
            GuiEvent::MessageEdited {
                origin: _,
                thread_id,
                old_msg_id,
                old_text,
                new_text,
                new_msg_id,
                new_ts,
                mentions,
            } => {
                // Sửa tin xong (WaveA3): thay text ngay tại chỗ, gắn cờ edited,
                // lưu bản cũ vào SQLite. Hạn chế đã nói rõ: bên kia thấy
                // thu hồi + tin mới (không phải edit liền mạch).
                if let Some(t) = self.acct.thread_data.threads.iter_mut().find(|t| t.id == thread_id) {
                    if let Some(m) = t.messages.iter_mut().find(|m| {
                        (!old_msg_id.is_empty() && m.id == old_msg_id)
                            || (old_msg_id.is_empty() && m.ts == new_ts)
                    }) {
                        m.text = new_text.clone();
                        m.edited = true;
                        crate::outgoing_mentions::record(m, &mentions);
                        m.id = new_msg_id.clone();
                        m.ts = new_ts;
                    }
                    if let Some(last) = t.messages.last() {
                        t.preview = last.text.clone();
                    }
                    self.persist_thread(thread_id.clone());
                }
                // Lưu bản cũ vào bảng message_edits (không block UI khi lỗi).
                let db = crate::store::db_path_for_account(&self.user_uin);
                crate::store_jobs::shared().submit(db, "gui::save_message_edit", move |st| {
                    st.replace_edited_message(&old_msg_id, &new_msg_id, &thread_id, &old_text, new_ts)?;
                    Ok(())
                });
                self.status_msg = format!("Đã sửa tin nhắn lúc {}", crate::ui::clock());
            }
            GuiEvent::LocalThreadCleared { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::LocalThreadCleared { origin: _, op_id, kind: _, result, tombstone } => {
                self.absorb_tombstone(&tombstone);
                self.finish_clear(op_id, result);
            }
            GuiEvent::LocalThreadDeleted { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::LocalThreadDeleted { origin, op_id, result, tombstone } => {
                self.absorb_tombstone(&tombstone);
                if let Some(pending) = self.acct.dialogs.pending_thread_deletes.remove(&op_id) {
                    match crate::thread_delete::after_local(&result) {
                        crate::thread_delete::AfterLocal::DeleteOnServer(cancelled) => {
                            self.forget_deleted_thread_data(&pending.thread.id);
                            let sent = WORKER_TX.get().is_some_and(|tx| {
                                tx.send(WorkerCmd::DeleteThread {
                                    origin,
                                    op_id,
                                    thread_id: pending.thread.id.clone(),
                                    is_group: pending.is_group,
                                    last_cli_msg_id: pending.last_cli_msg_id.clone(),
                                })
                                .is_ok()
                            });
                            if sent {
                                self.show_toast(crate::thread_delete::success_toast(&pending.name, cancelled));
                            } else {
                                crate::logger::log_error("gui::delete_thread", "worker channel closed");
                                self.show_error_toast(crate::thread_delete::SERVER_FAIL_TEXT, None);
                            }
                        }
                        crate::thread_delete::AfterLocal::RestoreAndReport(text) => {
                            self.restore_deleted_thread(pending);
                            self.show_error_toast(text, None);
                        }
                    }
                }
            }
            GuiEvent::ThreadServerDeleteFailed { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::ThreadServerDeleteFailed { .. } => {
                self.show_error_toast(crate::thread_delete::SERVER_FAIL_TEXT, None);
            }
            GuiEvent::VanishSettingChanged { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::VanishSettingChanged {
                origin: _,
                thread_id,
                duration_sec,
                started_at_sec,
            } => {
                if duration_sec > 0 {
                    self.acct.thread_data.vanish_user_disabled.remove(&thread_id);
                } else {
                    self.acct.thread_data.vanish_user_disabled.insert(thread_id.clone());
                }
                if let Some(t) = self.acct.thread_data.threads.iter_mut().find(|t| t.id == thread_id) {
                    if duration_sec > 0 {
                        t.vanish = Some(crate::chat::VanishSetting {
                            duration_sec,
                            started_at_sec,
                        });
                    } else {
                        t.vanish = None;
                    }
                }
                if let Ok(mut watch) = VANISH_THREADS.lock() {
                    if watch.0 == self.user_uin && watch.1 == self.active_account_epoch {
                        watch.2.retain(|id| *id != thread_id);
                        if duration_sec > 0 {
                            watch.2.push(thread_id);
                        }
                    }
                }
                if duration_sec > 0 {
                    self.status_msg = "⏳ Đã bật tin nhắn tự xoá cho hội thoại này".into();
                } else {
                    self.status_msg = "Đã tắt tin nhắn tự xoá".into();
                }
            }
            GuiEvent::VanishExpired {
                thread_id,
                expired_ids,
            } => {
                if !expired_ids.is_empty() {
                    if let Some(t) = self.acct.thread_data.threads.iter_mut().find(|t| t.id == thread_id) {
                        let mut flipped = false;
                        for m in t.messages.iter_mut() {
                            if expired_ids.contains(&m.id) {
                                // `apply_vanish_expiry` clears link/sticker metadata
                                // so `StoredMessage::from` yields empty raw_json +
                                // tombstone text; `upsert_message` then overwrites
                                // the SQLite row (non-empty tombstone marker) instead
                                // of skipping it — the sweep ignores tombstones and
                                // restart never restores original content (#1908).
                                flipped |= crate::chat::apply_vanish_expiry(m);
                            }
                        }
                        if flipped {
                            if let Some(last) = t.messages.last() {
                                t.preview = last.text.clone();
                            }
                            self.persist_thread(thread_id.clone());
                        }
                    }
                }
            }
            GuiEvent::ForwardFinished { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::ForwardFinished { origin: _, target_name, error } => match error {
                None => {
                    self.show_toast(format!("Đã chuyển tiếp tới {target_name}"));
                    self.status_msg = format!("Đã chuyển tiếp tới {target_name}");
                }
                Some(err) => {
                    self.show_error_toast(format!("Chuyển tiếp tới {target_name} thất bại: {err}"), None);
                    self.status_msg = format!("Chuyển tiếp thất bại: {err}");
                }
            },
            GuiEvent::ScreenshotCaptured { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::ScreenshotCaptured {
                origin: _,
                path,
                width,
                height,
                image,
            } => {
                self.queue_decoded_image(ctx, path, width, height, image);
                self.status_msg = format!("Đã chụp ảnh màn hình ({width}×{height} px)");
            }
            GuiEvent::AttachmentsPrepared { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::AttachmentsPrepared { origin: _, batch } => {
                self.queue_attachments(ctx, batch.items, batch.truncated);
            }
            GuiEvent::NoteHistory { request, result } => {
                self.accept_note_history(ctx, request, result);
            }
            GuiEvent::PersonalTask { request, result } => {
                self.accept_personal_task(request, result);
            }
            GuiEvent::NoteFileResolved { task, permit, account, nonce, relative, result } => {
                if !permit.is_cancelled() { self.accept_resolved_note_file(task, account, nonce, relative, result); }
            }
            GuiEvent::NoteImageLoaded { task, permit, account, nonce, relative, image } => {
                if permit.is_cancelled() { return EventFlow::Next; }
                if task { self.accept_task_image(ctx, account, nonce, relative, image); }
                else { self.accept_note_image(ctx, account, nonce, relative, image); }
            }
            GuiEvent::NotePreviewsLoaded { task, permit, account, nonce, images, failed } => {
                if permit.is_cancelled() { return EventFlow::Next; }
                if task { self.accept_task_previews(ctx, account, nonce, images, failed); }
                else { self.accept_note_previews(ctx, account, nonce, images, failed); }
            }
            GuiEvent::NoteAttachmentsPicked { task, account, nonce, items, errors } => {
                if task { self.accept_task_attachments(ctx, account, nonce, items, errors); }
                else { self.accept_note_attachments(ctx, account, nonce, items, errors); }
            }
            GuiEvent::TypingEventsReceived { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::TypingEventsReceived { origin: _, events: evs } => {
                let now = std::time::Instant::now();
                for ev in evs {
                    let data = &mut self.acct.thread_data;
                    let name = match data.threads.iter().find(|t| t.id == ev.thread_id) {
                        Some(t) if !t.is_group => Some(t.name.clone()),
                        _ => data
                            .group_members_map
                            .get(&ev.thread_id)
                            .and_then(|members| members.iter().find(|m| m.id == ev.uid))
                            .map(|m| m.name.clone()),
                    };
                    data.typing.apply(ev, name, &self.user_uin, now);
                }
                ctx.request_repaint();
            }
            GuiEvent::SeenEventsReceived { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::SeenEventsReceived { origin: _, events: evs } => {
                for ev in evs {
                    if let Some(t) = self.acct.thread_data.threads.iter_mut().find(|t| t.id == ev.thread_id) {
                        for m in t
                            .messages
                            .iter_mut()
                            .filter(|m| m.is_outgoing && !crate::outgoing::is_unconfirmed(m))
                        {
                            if ev.seen_ts == 0 || m.ts <= ev.seen_ts * 1000 + 5000 {
                                m.delivery = crate::message_model::DeliveryState::Read;
                            }
                        }
                    }
                }
                ctx.request_repaint();
            }
            GuiEvent::StickerImageReady { key, image } => {
                self.failed_stickers.remove(&key);
                if is_call_texture_key(&key) {
                    self.upload_decoded_texture(ctx, key, image);
                } else {
                    if let Some(evicted) = push_pending_texture_upload(
                        &mut self.pending_texture_uploads,
                        key,
                        PendingTextureUpload { image, backup: None },
                    ) {
                        self.loading_stickers.remove(&evicted);
                    }
                }
            }
            GuiEvent::MapImageReady { key, image } => {
                self.loading_maps.remove(&key);
                self.failed_maps.remove(&key);
                if self.map_textures.len() >= 64 && !self.map_textures.contains_key(&key) {
                    self.map_textures.clear();
                }
                let tex = ctx.load_texture(&key, image, TextureOptions::LINEAR);
                self.map_textures.insert(key, tex);
            }
            GuiEvent::MapImageFailed { key, error } => {
                self.loading_maps.remove(&key);
                self.failed_maps.insert(key, error);
            }
            GuiEvent::StickerImageFailed { key, permanent } => {
                let remove_tex = handle_sticker_fetch_failure_ex(
                    &mut self.loading_stickers,
                    &mut self.failed_stickers,
                    &key,
                    std::time::Instant::now(),
                    permanent,
                );
                if remove_tex {
                    remove_cached_texture(
                        &mut self.sticker_textures,
                        &mut self.texture_lru,
                        &mut self.last_frame_textures,
                        &key,
                    );
                }
                ctx.request_repaint();
                if !permanent && !is_sticker_fetch_exhausted(&self.failed_stickers, &key) {
                    ctx.request_repaint_after(STICKER_RETRY_COOLDOWN);
                }
            }
            GuiEvent::BackupImageFetched { scope, key, result } => {
                // The generation is part of the key, so this only releases the originating request.
                if !scope.is_current() {
                    self.loading_stickers.remove(&key);
                    return EventFlow::Next;
                }
                if !self.loading_stickers.contains(&key) {
                    return EventFlow::Next;
                }
                match result {
                    Ok((image, permit)) => {
                        self.failed_stickers.remove(&key);
                        if let Some(evicted) = push_pending_texture_upload(
                            &mut self.pending_texture_uploads,
                            key,
                            PendingTextureUpload { image, backup: Some((scope, permit)) },
                        ) {
                            self.loading_stickers.remove(&evicted);
                        }
                    }
                    Err(BackupImageError::Stale) => {
                        self.loading_stickers.remove(&key);
                    }
                    Err(BackupImageError::Transient) => {
                        record_sticker_fetch_failure(
                            &mut self.failed_stickers,
                            &key,
                            std::time::Instant::now(),
                        );
                        if !is_sticker_fetch_exhausted(&self.failed_stickers, &key) {
                            ctx.request_repaint_after(STICKER_RETRY_COOLDOWN);
                        }
                    }
                    Err(BackupImageError::Permanent) => {
                        handle_sticker_fetch_failure_ex(
                            &mut self.loading_stickers,
                            &mut self.failed_stickers,
                            &key,
                            std::time::Instant::now(),
                            true,
                        );
                    }
                }
            }
            GuiEvent::ZInstantCardLoaded { msg_id, card } => {
                let key = format!("zinst_{msg_id}");
                self.loading_stickers.remove(&key);
                self.failed_stickers.remove(&key);
                let card_richness = card.richness();
                let target_zurl = card
                    .zinstant_html_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                for thread in &mut self.acct.thread_data.threads {
                    for m in &mut thread.messages {
                        let id_matches = m.id == msg_id || m.storage_message_id() == msg_id;
                        let cur_richness = m
                            .oa_card
                            .as_ref()
                            .map_or(0, crate::chat::OaRichCard::richness);
                        let same_zurl_upgradable = target_zurl.is_some_and(|z| {
                            m.oa_card
                                .as_ref()
                                .and_then(|c| c.zinstant_html_url.as_deref())
                                .map(str::trim)
                                == Some(z)
                        }) && card_richness > cur_richness;
                        if (id_matches && card_richness >= cur_richness) || same_zurl_upgradable
                        {
                            m.oa_card = Some(card.clone());
                            self.loading_stickers.remove(&format!("zinst_{}", m.id));
                            self.failed_stickers.remove(&format!("zinst_{}", m.id));
                        }
                    }
                }
                ctx.request_repaint();
            }
            GuiEvent::StickerStoreLoaded(packs) => {
                self.sticker_store_loading = false;
                self.sticker_store_attempted = true;
                let count = packs.len();
                self.sticker_store_packs = packs;
                if count > 0 {
                    self.status_msg = format!("Đã tải Kho Nhãn Dán Zalo ({count} bộ nhãn)");
                } else {
                    self.status_msg = "Chưa tải được Kho Nhãn Dán Zalo (thử bấm Tải lại kho)".into();
                }
            }
            GuiEvent::StickerPackItemsLoaded {
                cate_id,
                name,
                items,
            } => {
                self.loading_sticker_packs.remove(&cate_id);
                let count = items.len();
                if items.is_empty() {
                    self.failed_sticker_packs.insert(cate_id);
                    self.status_msg = format!("Chưa tải được bộ nhãn \"{name}\"");
                } else {
                    self.failed_sticker_packs.remove(&cate_id);
                    if !self
                        .pinned_sticker_packs
                        .iter()
                        .any(|(id, _)| *id == cate_id)
                    {
                        self.pinned_sticker_packs.insert(0, (cate_id, name.clone()));
                    }
                    self.sticker_pack_items.insert(cate_id, items);
                    self.status_msg = format!("Đã mở bộ nhãn \"{name}\" ({count} nhãn dán)");
                }
            }
            GuiEvent::StickerSearchResults { keyword, items } => {
                self.sticker_search_loading = false;
                let count = items.len();
                self.sticker_search_results = items;
                self.status_msg =
                    format!("Tìm thấy {count} nhãn dán cho từ khóa \"{keyword}\"");
            }
            GuiEvent::StickerSuggestKeywordsLoaded(kws) => {
                for k in kws {
                    self.sticker_suggest_keywords.insert(k);
                }
            }
            GuiEvent::ComposerStickerSuggestions { keyword, items } => {
                self.composer_sticker_loading.remove(&keyword);
                self.composer_sticker_cache.insert(keyword, items);
            }
            GuiEvent::LinkPreviewReady { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::LinkPreviewReady { origin: _, meta } => {
                self.acct.composer.loading_link_previews.remove(&meta.url);
                if !meta.thumb.is_empty() {
                    let key = thumb_cache_key(&meta.thumb);
                    self.request_sticker_image(key, meta.thumb.clone());
                }
                let mut changed_ids = HashSet::new();
                for t in &mut self.acct.thread_data.threads {
                    let mut updated_any = false;
                    for m in &mut t.messages {
                        let matches_url = m.link_url.as_deref() == Some(meta.url.as_str())
                            || crate::chat::extract_first_url(&m.text).as_deref()
                                == Some(meta.url.as_str());
                        if matches_url {
                            if m.link_url.is_none() {
                                m.link_url = Some(meta.url.clone());
                                updated_any = true;
                            }
                            if (m.link_title.is_none()
                                || m.link_title.as_deref() == Some(meta.url.as_str()))
                                && !meta.title.is_empty()
                            {
                                m.link_title = Some(meta.title.clone());
                                updated_any = true;
                            }
                            if m.link_desc.is_none() && !meta.desc.is_empty() {
                                m.link_desc = Some(meta.desc.clone());
                                updated_any = true;
                            }
                            let old_thumb_expired = m
                                .link_thumb
                                .as_deref()
                                .map(|th| {
                                    th.is_empty()
                                        || (th.contains("zpcloud.zdn.vn")
                                            && !self.sticker_textures.contains_key(&thumb_cache_key(th)))
                                })
                                .unwrap_or(true);
                            if old_thumb_expired && !meta.thumb.is_empty() {
                                m.link_thumb = Some(meta.thumb.clone());
                                updated_any = true;
                            }
                            if m.link_src.is_none() && !meta.src.is_empty() {
                                m.link_src = Some(meta.src.clone());
                                updated_any = true;
                            }
                        }
                    }
                    if updated_any {
                        changed_ids.insert(t.id.clone());
                    }
                }
                self.link_metadata_cache.insert(meta.url.clone(), meta);
                if !changed_ids.is_empty() {
                    self.persist_changed_threads(&changed_ids);
                }
            }
            GuiEvent::MessageTranslated {
                thread_id,
                msg_id,
                text,
                generation,
            } => {
                let key = crate::chat::translate_request_key(&thread_id, &msg_id);
                // Bỏ completion cũ (user đã bấm Dịch lại với target khác).
                if self.translate_generation.get(&key).copied().unwrap_or(0) != generation {
                    return EventFlow::Exit;
                }
                self.translate_generation.remove(&key);
                self.translate_pending.remove(&key);
                if let Some(t) = self.acct.thread_data.threads.iter_mut().find(|t| t.id == thread_id) {
                    if let Some(m) = t
                        .messages
                        .iter_mut()
                        .find(|m| crate::message_navigation::message_matches_reference(m, &msg_id))
                    {
                        // Từ chối kết quả tới sau khi tin đã vanish.
                        if crate::chat::is_vanished_message(m) {
                            return EventFlow::Exit;
                        }
                        m.translation = Some(text);
                    }
                }
            }
            GuiEvent::GroupMembersLoaded { group_id, members } => {
                self.acct.thread_data.fetching_group_members.remove(&group_id);
                for m in &members {
                    if let Some(ref ava_url) = m.avatar {
                        if ava_url.starts_with("http")
                            && !ava_url.ends_with("/default")
                            && !ava_url.contains("default_avatar")
                            && !ava_url.contains("avatar_default")
                        {
                            let file_or_base =
                                crate::chat::avatar_file_key(Some(ava_url.as_str()))
                                    .unwrap_or_else(|| {
                                        ava_url.split('?').next().unwrap_or(ava_url).to_string()
                                    });
                            let key = format!("avt_{}", crate::crypto::md5_hex(&file_or_base));
                            self.request_sticker_image(key, ava_url.clone());
                        }
                    }
                }
                if let Some(t) = self.acct.thread_data.threads.iter_mut().find(|th| th.id == group_id) {
                    t.presentation.members = members.clone();
                    t.presentation.member_count = Some(members.len() as u64);
                }
                self.acct.thread_data.group_members_map.insert(group_id, members);
            }
            GuiEvent::FriendStatusChecked { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::FriendStatusChecked {
                origin: _,
                user_id,
                status,
                online,
                is_oa,
            } => {
                self.acct.thread_data.checking_friend_status.remove(&user_id);
                if is_oa {
                    for t in &mut self.acct.thread_data.threads {
                        if t.id == user_id {
                            t.presentation.is_oa = Some(true);
                        }
                    }
                    self.acct.thread_data.friend_status_map.remove(&user_id);
                } else {
                    self.acct.thread_data.friend_status_map.insert(user_id.clone(), status);
                    if let Some(onl) = online {
                        self.acct.thread_data.user_online_map.insert(user_id.clone(), onl);
                    }
                    if let Some(ref mut prof) = self.acct.dialogs.phone_lookup_result {
                        if prof.user_id == user_id {
                            prof.friendship = status;
                        }
                    }
                }
            }
            GuiEvent::PhoneLookupSuccess(res) => {
                self.acct.dialogs.phone_lookup_loading = false;
                self.acct.dialogs.phone_lookup_error = None;
                self.acct.dialogs.phone_modal_open = true;
                self.show_toast(format!("Đã tìm thấy tài khoản: {}", res.display_name));
                self.acct.thread_data.friend_status_map
                    .insert(res.user_id.clone(), res.friendship);
                self.acct.dialogs.phone_lookup_result = Some(res);
            }
            GuiEvent::PhoneLookupFailed(err) => {
                self.acct.dialogs.phone_lookup_loading = false;
                self.acct.dialogs.phone_lookup_result = None;
                self.acct.dialogs.phone_modal_open = true;
                self.acct.dialogs.phone_lookup_error = Some(err);
            }
            GuiEvent::SendFailed { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::SendFailed {
                origin,
                client_message_id,
                delivery,
                thread_id,
                text,
                error,
            } => {
                use crate::outgoing::FailureOutcome;
                let owner = self.send_result_owner(&thread_id, &client_message_id);
                let held = owner.as_ref().is_some_and(|(_, held)| *held);
                let thread_id = owner.as_ref().map_or(thread_id, |(t, _)| t.id.clone());
                let outcome = owner.map_or(FailureOutcome::NotShown, |(t, _)| {
                    crate::outgoing::mark_unsent(t, &client_message_id, delivery)
                });
                if outcome != FailureOutcome::AlreadyConfirmed {
                    self.status_msg = format!("Không gửi được: {error}");
                }
                match outcome {
                    FailureOutcome::AlreadyConfirmed => self.ack_outbox(&origin.uin, client_message_id),
                    FailureOutcome::Marked => {}
                    FailureOutcome::NotShown if text.trim().is_empty() => {
                        self.ack_outbox(&origin.uin, client_message_id)
                    }
                    FailureOutcome::NotShown => {
                        if !self.recover_unsent_text(ctx, origin, client_message_id, &thread_id, text) {
                            self.status_msg = format!(
                                "Không gửi được: {error} Ô soạn đang có nội dung nên tin chưa được đưa lại; ứng dụng giữ tin này và đưa lại ở lần mở sau."
                            );
                        }
                    }
                }
                let is_open = self
                    .acct.thread_data.threads
                    .get(self.acct.thread_data.selected_thread_index)
                    .is_some_and(|t| t.id == thread_id);
                if outcome == FailureOutcome::Marked && !is_open && !held {
                    self.show_toast("Có tin nhắn chưa gửi được ở hội thoại khác");
                }
            }
            GuiEvent::OutboxDraftRecovered { ref origin, ref client_id, ref result, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {
                let restored = matches!(result, Ok(crate::outbox::Recovery::Restored));
                self.outbox_recovery.finish(client_id, restored);
            }
            GuiEvent::OutboxDraftRecovered { origin: _, client_id, thread_id, text, result } => {
                let restored = matches!(result, Ok(crate::outbox::Recovery::Restored));
                self.outbox_recovery.finish(&client_id, restored);
                match result {
                    Ok(crate::outbox::Recovery::Restored) => self.show_recovered_draft(&thread_id, text),
                    Ok(crate::outbox::Recovery::Occupied) => {
                        self.status_msg = "Hội thoại đã có bản nháp nên tin chưa gửi được chưa được đưa lại; ứng dụng giữ tin này và đưa lại ở lần mở sau.".into();
                    }
                    Ok(crate::outbox::Recovery::Live | crate::outbox::Recovery::Missing) => {}
                    Err(e) => {
                        crate::logger::log_error("gui::outbox_recover", &e);
                        self.status_msg = "Không lưu được tin chưa gửi thành bản nháp; ứng dụng giữ tin này và đưa lại ở lần mở sau.".into();
                    }
                }
            }
            GuiEvent::CallStateChanged(state) => {
                if state == "free" {
                    self.deferred_incoming_call = None;
                    // Keep modal open if there is a rejection reason so the user can read it
                    let has_error = self
                        .active_call
                        .as_ref()
                        .and_then(|c| c.error_reason.as_ref())
                        .is_some();
                    clear_call_video_textures(
                        &mut self.sticker_textures,
                        &mut self.texture_lru,
                        &mut self.last_frame_textures,
                        true,
                    );
                    if !has_error {
                        self.active_call = None;
                    }
                } else if let Some(ref mut call) = self.active_call {
                    let was_connected =
                        call.state_label == "Đang trong cuộc gọi (Pure-Rust VoIP)";
                    if state == "incall" || state == "connected" {
                        call.is_incoming_ringing = false;
                    }
                    if call.error_reason.is_none() {
                        call.state_label = match state.as_str() {
                            "calling" | "ringing" => "Đang đổ chuông…".into(),
                            "incoming_ringing" => "Cuộc gọi đến đang đổ chuông…".into(),
                            "connecting" => "Đang kết nối luồng âm thanh/video…".into(),
                            "incall" | "connected" => {
                                "Đang trong cuộc gọi (Pure-Rust VoIP)".into()
                            }
                            _ => format!("Đang kết nối ({state})…"),
                        };
                    }
                    if (state == "incall" || state == "connected")
                        && !was_connected
                        && call.is_video
                        && !call.cam_enabled
                    {
                        if let Some(tx) = WORKER_TX.get() {
                            let _ = tx.send(WorkerCmd::SetCallMediaState {
                                origin: crate::account_manager::AccountStamp::new(self.user_uin.clone(), self.active_account_epoch),
                                is_on_mic: !call.mic_muted,
                                is_on_cam: false,
                            });
                        }
                    }
                }
            }
            GuiEvent::CallNotice { origin, thread_id, text, msg_id } => {
                if crate::account_bind::result_applies(&origin, &self.user_uin, self.active_account_epoch) {
                    if let Some(t) = crate::outgoing::thread_of(&mut self.acct.thread_data.threads, &thread_id, "") {
                        let sent = crate::outgoing::sent_message("", &msg_id, text, None);
                        t.preview = sent.text.clone();
                        t.time = sent.time.clone();
                        let tid = t.id.clone();
                        crate::outgoing::confirm(t, sent);
                        self.persist_thread(tid);
                    }
                }
            }
            GuiEvent::IncomingCall { ref origin, .. }
                if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) =>
            {
                let for_switch_target = self.account_switch_in_flight && origin.uin != self.user_uin;
                if for_switch_target {
                    self.deferred_incoming_call = Some(event);
                }
            }
            GuiEvent::IncomingCall {
                origin: _,
                call_id,
                caller_id,
                caller_name,
                is_video,
                is_group,
            } => {
                #[cfg(windows)]
                self.restore_windows_tray(ctx);
                let resolved_name = self
                    .acct.thread_data.threads
                    .iter()
                    .find(|t| t.id == caller_id)
                    .map(|t| t.name.clone())
                    .unwrap_or(caller_name);
                self.status_msg =
                    incoming_call_status_text(self.app_locked, &resolved_name, is_video);
                let cam_enabled = if is_video && crate::media::is_ffmpeg_available() {
                    let (_, cams, scanning) =
                        crate::media::list_media_devices_nonblocking(false);
                    incoming_initial_cam_enabled(true, true, &cams, scanning)
                } else {
                    false
                };
                self.active_call = Some(ActiveCallOverlay::new(
                    caller_id,
                    resolved_name,
                    is_video,
                    is_group,
                    "Cuộc gọi đến đang đổ chuông…".into(),
                    cam_enabled,
                    true,
                ));
                self.ringing_call_id = Some(call_id);
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                    egui::UserAttentionType::Critical,
                ));
            }
            GuiEvent::CallRejected { code, reason } => {
                self.status_msg = format!("⚠️ Từ chối cuộc gọi (mã {code}): {reason}");
                if let Some(ref mut call) = self.active_call {
                    call.state_label = "Không thể thực hiện cuộc gọi".into();
                    call.error_code = Some(code);
                    call.error_reason = Some(reason);
                }
            }
            GuiEvent::SendProgress { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::SendProgress { origin: _, text } => {
                self.status_msg = text;
            }
            GuiEvent::StatusUpdate(msg) => {
                self.status_msg = msg;
            }
            GuiEvent::ScriptToast { message, .. } => {
                self.show_toast(self.mask_toast_if_locked("Thông báo mới", message));
            }
            GuiEvent::GroupLeft {
                uin,
                activation_gen,
                group_id,
                success,
                error,
            } => {
                if !crate::chat::matches_account_activation(
                    &uin,
                    activation_gen,
                    &self.user_uin,
                    crate::account_manager::account_epoch(),
                ) {
                    return EventFlow::Next;
                }
                if success {
                    if self.archived_state.on_group_left(&group_id) {
                        self.archived_ui_rev = self.archived_ui_rev.wrapping_add(1);
                        self.acct.thread_data.thread_list_cache = None;
                    }
                    self.show_toast("Đã rời nhóm thành công");
                } else if let Some(err) = error {
                    self.show_error_toast(format!("Rời nhóm thất bại: {err}"), None);
                }
            }
            GuiEvent::GroupInviteDone { uin, activation_gen, group_id, result } => {
                if crate::chat::matches_account_activation(&uin, activation_gen, &self.user_uin, crate::account_manager::account_epoch()) {
                    self.accept_group_invite(&group_id, result);
                }
            }
            GuiEvent::ScriptLogsUpdated { .. } => {
                // Drawer Scripts đọc log trực tiếp từ DB khi render nên chỉ cần repaint.
                ctx.request_repaint();
            }
            GuiEvent::HistoryReachedStart {
                thread_id,
                account_uin,
            } => {
                if !account_uin.is_empty()
                    && !self.user_uin.is_empty()
                    && account_uin != self.user_uin
                {
                    return EventFlow::Next;
                }
                self.acct.thread_data.history_reached_start.insert(thread_id);
                self.show_toast("Đã hiển thị toàn bộ lịch sử tin nhắn của cuộc trò chuyện này");
            }
            GuiEvent::HistoryLocalEnd {
                thread_id,
                account_uin,
            } => {
                if account_uin == self.user_uin {
                    self.acct.thread_data.history_local_end.insert(thread_id);
                }
            }
            GuiEvent::HistoryLoadFinished {
                thread_id,
                account_uin,
                completed,
            } => {
                if !account_uin.is_empty()
                    && !self.user_uin.is_empty()
                    && account_uin != self.user_uin
                {
                    return EventFlow::Next;
                }
                self.acct.thread_data.hydrating_threads.remove(&thread_id);
                if completed {
                    self.acct.thread_data.hydrated_threads.insert(thread_id);
                }
            }
            GuiEvent::HistoryStatusUpdate { text, account_uin } => {
                if !account_uin.is_empty()
                    && !self.user_uin.is_empty()
                    && account_uin != self.user_uin
                {
                    return EventFlow::Next;
                }
                self.status_msg = text;
            }
            GuiEvent::GroupNoteLoaded { thread_id, uin, note, watch, error } => {
                self.acct.workspace.group_note_loading.remove(&thread_id);
                // Stale (đổi acc trước khi worker trả) → bỏ, không đè cache acc mới.
                if uin != self.user_uin {
                    return EventFlow::Exit;
                }
                match note {
                    Some(n) => {
                        // Không đè draft user đang gõ: chỉ nạp khi chưa ai sửa.
                        if !self.acct.workspace.group_note_edited_at.contains_key(&thread_id)
                            && !self.acct.workspace.group_note_drafts.contains_key(&thread_id)
                        {
                            self.acct.workspace.group_note_drafts.insert(thread_id.clone(), n);
                        }
                        self.acct.workspace.group_watch_cache.insert(thread_id.clone(), watch);
                        self.acct.workspace.group_note_loaded.insert(thread_id.clone());
                        self.acct.workspace.group_note_load_error.remove(&thread_id);
                    }
                    None => {
                        self.acct.workspace.group_note_load_error.insert(
                            thread_id.clone(),
                            error.unwrap_or_else(|| "Không mở được DB".to_string()),
                        );
                    }
                }
            }
            GuiEvent::GroupNoteSaved { thread_id, saved_at_label, error } => {
                match error {
                    None => {
                        self.acct.workspace.group_note_saved_label.insert(thread_id.clone(), saved_at_label);
                        // Thành công mới clear pending; fail giữ lại để tick sau retry.
                        self.acct.workspace.group_note_edited_at.remove(&thread_id);
                        self.acct.workspace.group_note_save_retry_at.remove(&thread_id);
                    }
                    Some(e) => {
                        self.acct.workspace.group_note_saved_label.insert(
                            thread_id.clone(),
                            "Lưu thất bại, sẽ thử lại".to_string(),
                        );
                        // Giữ group_note_edited_at (pending) + đánh dấu mốc retry.
                        self.acct.workspace.group_note_save_retry_at
                            .insert(thread_id.clone(), std::time::Instant::now());
                        let _ = e;
                    }
                }
            }
            GuiEvent::PrivacyFlagLoaded { stamp, thread_id, seq, result } => {
                let active = self.stamp();
                if let Err(e) = &result {
                    crate::logger::log_error("gui::privacy_flag_read", e);
                }
                let result = result.map_err(|_| ());
                self.privacy_flags.on_loaded(&stamp, &active, &thread_id, seq, result);
            }
            GuiEvent::PrivacyFlagSaved { stamp, thread_id, seq, result } => {
                let active = self.stamp();
                let outcome = self.privacy_flags.on_saved(&stamp, &active, &thread_id, seq, result.is_ok());
                if let crate::privacy_flag::SaveOutcome::Reload(next) = outcome {
                    if let Err(e) = &result {
                        self.show_error_toast(format!("Lỗi lưu quyền riêng tư: {e}"), None);
                    }
                    self.request_privacy_flag_read(ctx, &thread_id, next);
                }
            }
            GuiEvent::GroupStatsReady { thread_id, uin, stats } => {
                self.acct.workspace.group_stats_loading.remove(&thread_id);
                if uin != self.user_uin {
                    return EventFlow::Exit;
                }
                self.acct.workspace.group_stats_cache
                    .insert(thread_id, (std::time::Instant::now(), stats));
            }
            GuiEvent::RefreshFinished { origin, .. }
                if !crate::account_bind::result_applies(&origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::RefreshFinished {
                origin: _,
                threads,
                messages,
                errors,
                manual,
            } => {
                if messages > 0 {
                    self.acct.thread_data.hydrated_threads.clear();
                    self.reload_selected_history();
                }
                let msg = if errors.is_empty() {
                    format!("✅ Đã làm mới {threads} hội thoại ({messages} tin nhắn)")
                } else {
                    format!(
                        "⚠️ Làm mới {threads} hội thoại · {} lỗi (vd. {})",
                        errors.len(),
                        errors[0]
                    )
                };
                self.status_msg = msg.clone();
                if manual {
                    self.show_toast(msg);
                }
            }
            GuiEvent::ScheduledListUpdated { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::ScheduledListUpdated { .. } => {
                // The chime and toast wait for the reply: see `apply_store_read`.
                self.request_store_read(crate::store_reads::StoreReadKind::Scheduled { announce_sent: true });
            }
            GuiEvent::NoteReminderTick { account, epoch } => {
                self.poll_note_reminders(&account, epoch);
            }
            GuiEvent::NoteReminder { request, job, result } => {
                self.accept_note_reminder(ctx, request, job, result);
            }
            GuiEvent::ReminderDue { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::ReminderDue { origin, items } => {
                let ids: Vec<i64> = items.iter().map(|r| r.id).collect();
                self.acct.saved.reminder_acks.claimed(origin, &ids);
                let items: Vec<crate::store::ReminderItem> = items
                    .into_iter()
                    .filter(|r| !self.acct.saved.reminder_due_pending.iter().any(|p| p.id == r.id))
                    .collect();
                if items.is_empty() {
                    return EventFlow::Exit;
                }
                if self.settings.enable_notifications && self.settings.play_notification_sound {
                    crate::media::play_notification_chime();
                }
                for r in &items {
                    if !self.acct.saved.reminder_due_pending.iter().any(|p| {
                        p.thread_id == r.thread_id && p.msg_id == r.msg_id && p.due_at == r.due_at
                    }) {
                        self.acct.saved.reminder_due_pending.push(r.clone());
                    }
                }
                self.refresh_draft_reminder_cache();
                let first = &items[0];
                let preview: String = first.text_preview.chars().take(80).collect();
                let extra = if items.len() > 1 {
                    format!(" (+{} nhắc khác)", items.len() - 1)
                } else {
                    String::new()
                };
                let raw_toast =
                    format!("⏰ Nhắc tin: {preview}{extra} — bấm vào đây để xem");
                self.show_toast(
                    self.mask_toast_if_locked("⏰ Bạn có nhắc hẹn đến hạn", raw_toast),
                );
            }
            GuiEvent::ReminderListUpdated => {
                self.refresh_draft_reminder_cache();
            }
            GuiEvent::SyncFinished {
                added,
                errors,
                cancelled,
            } => {
                if added > 0 {
                    self.acct.thread_data.history_reached_start.clear();
                    self.acct.thread_data.history_local_end.clear();
                    self.acct.thread_data.hydrated_threads.clear();
                    self.acct.thread_data.hydrating_threads.clear();
                }
                let mut msg = if !cancelled && added == 0 && errors.is_empty() {
                    let total_have: usize = self
                        .acct.thread_data.threads
                        .iter()
                        .filter(|t| t.is_group || t.name.contains("Cloud của tôi"))
                        .map(|t| t.messages.len())
                        .sum();
                    format!(
                        "Đồng bộ xong: đã có đầy đủ {total_have} tin nhắn Nhóm/Cloud mới nhất (0 tin cũ hơn trên máy chủ)"
                    )
                } else {
                    let head = if cancelled {
                        "Đã dừng đồng bộ"
                    } else {
                        "Đồng bộ xong"
                    };
                    format!("{head}: lưu thêm {added} tin cũ")
                };
                if let Some(first) = errors.first() {
                    msg.push_str(&format!(" · {} lỗi (vd. {first})", errors.len()));
                }
                self.status_msg = msg.clone();
                self.show_toast(msg);
            }
            GuiEvent::UpdateCheckFinished { result, silent } => {
                self.update_checking = false;
                match result {
                    Ok(info) => {
                        if info.has_update {
                            let msg = format!(
                                "Đã có phiên bản mới v{} trên GitHub (hiện tại: v{})",
                                info.latest_version, info.current_version
                            );
                            self.update_status = msg.clone();
                            if self.plan_background_update(&info, silent)
                                && self.update_notices.announce(&info.latest_version, silent, &self.settings.skipped_update_version) {
                                self.show_toast(msg);
                                self.update_modal_open = true;
                                self.update_modal_deferred = silent;
                                self.update_banner_dismissed = false;
                                if self.settings.enable_notifications {
                                    crate::updater::notify_os_new_update(&info.latest_version, &info.current_version, &info.release_notes);
                                }
                            }
                        } else {
                            self.plan_background_update(&info, silent);
                            self.update_status = format!(
                                "Bạn đang sử dụng phiên bản mới nhất (v{})",
                                info.current_version
                            );
                            if !silent {
                                self.show_toast(self.update_status.clone());
                            }
                        }
                        self.cache_release_notes(&info);
                        self.update_info = Some(info);
                    }
                    Err(e) => {
                        self.update_status = format!("Không kiểm tra được cập nhật: {e}");
                        if !silent {
                            self.show_toast(self.update_status.clone());
                        }
                    }
                }
            }
            GuiEvent::UpdateStageProgress { version, done, total } => {
                self.update_flow.on_progress(&version, done, total);
            }
            GuiEvent::UpdateStaged { version, result } => {
                self.update_flow.on_staged(&version, result);
            }
            GuiEvent::UpdateInstallEnded { result } => {
                if result.is_ok() {
                    self.show_toast("Đã mở bộ cài. Cài xong, hãy mở lại ứng dụng.");
                }
                self.update_flow.on_install_ended(result);
            }
            GuiEvent::UpdateDownloadStatus {
                downloading,
                message,
            } => {
                self.update_downloading = downloading;
                if !downloading {
                    self.update_progress = None;
                }
                self.update_status = message.clone();
                self.show_toast(message);
            }
            GuiEvent::UpdateDownloadProgress { downloaded, total } => {
                self.update_downloading = true;
                self.update_progress = Some((downloaded, total));
            }
            GuiEvent::UpdateAppliedAndRestarting { version, program } => {
                self.update_downloading = false;
                self.update_flow.on_installed(&version);
                self.show_toast(format!("✅ Đã cập nhật lên v{version} — Đang khởi động lại…"));
                self.updated_program = Some(program);
                self.relaunch_on_exit = true;
                self.allow_quit = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            GuiEvent::SocialProfileLoaded(permit, res) => {
                if !self.accept_feed_result(&permit) { return EventFlow::Next; }
                self.feed_loading_profile = false;
                match res {
                    Ok(prof) => {
                        self.feed_profile = Some(prof);
                        self.feed_profile_error = None;
                    }
                    Err(e) => {
                        self.feed_profile_error = Some(e);
                    }
                }
            }
            GuiEvent::SocialAvatarsLoaded(permit, res) => {
                if !self.accept_feed_result(&permit) { return EventFlow::Next; }
                self.feed_loading_avatars = false;
                match res {
                    Ok(photos) => {
                        self.feed_avatars = photos;
                        self.feed_avatars_error = None;
                    }
                    Err(e) => {
                        self.feed_avatars_error = Some(e);
                    }
                }
            }
            GuiEvent::SocialTimelineLoaded(permit, res) => {
                if !self.accept_feed_result(&permit) { return EventFlow::Next; }
                self.feed_loading_timeline = false;
                match res {
                    Ok((profiles, items)) => {
                        self.feed_friend_profiles = profiles;
                        self.feed_items = items;
                    }
                    Err(e) => {
                        self.feed_profile_error = Some(e);
                    }
                }
            }
            GuiEvent::MuteSnapshotSynced { mute_map, .. } => {
                let now_ts = crate::login::unix_now();
                apply_mute_snapshot_to_state(
                    &mut self.settings.muted_threads,
                    &mut self.acct.thread_data.threads,
                    mute_map,
                    now_ts,
                );
                self.settings.save();
                self.persist_threads_async();
            }
            GuiEvent::GroupNamesSynced { account, names, .. } => {
                self.apply_group_names(&account, names);
            }
            GuiEvent::PinnedSnapshotSynced { pinned_ids, .. } => {
                let sanitized = crate::chat::sanitize_pinned_thread_ids(&pinned_ids);
                self.settings.pinned_threads = sanitized;
                crate::chat::apply_pinned_threads(
                    &mut self.acct.thread_data.threads,
                    &self.settings.pinned_threads,
                );
                self.acct.thread_data.thread_list_cache = None;
                self.settings.save();
                self.persist_threads_async();
            }
            GuiEvent::MuteEventsReceived { events, .. } => {
                if apply_mute_events_to_state(
                    &mut self.settings.muted_threads,
                    &mut self.acct.thread_data.threads,
                    events,
                ) {
                    self.settings.save();
                    self.persist_threads_async();
                }
            }
            GuiEvent::ArchivedChatStatusSynced {
                uin,
                activation_gen,
                enabled,
            } => {
                if !crate::chat::matches_account_activation(
                    &uin,
                    activation_gen,
                    &self.user_uin,
                    crate::account_manager::account_epoch(),
                ) {
                    return EventFlow::Next;
                }
                let crate::chat::SplitPriorityUpdateEffect::Apply(effective) =
                    self.split_priority_state.on_synced(enabled)
                else {
                    return EventFlow::Next;
                };
                let map_changed = self
                    .settings
                    .split_priority_inbox_by_uin
                    .get(&uin)
                    .copied()
                    != Some(effective);
                if map_changed {
                    self.settings
                        .split_priority_inbox_by_uin
                        .insert(uin, effective);
                }
                if self.settings.split_priority_inbox != effective {
                    self.settings.split_priority_inbox = effective;
                    if !effective && self.thread_filter == ThreadFilter::Other {
                        self.thread_filter = ThreadFilter::All;
                    }
                    self.archived_ui_rev = self.archived_ui_rev.wrapping_add(1);
                    self.acct.thread_data.thread_list_cache = None;
                    self.settings.save();
                } else if map_changed {
                    self.settings.save();
                }
            }
            GuiEvent::ArchivedChatStatusUpdated {
                uin,
                activation_gen,
                enabled,
                previous,
                op_seq,
                error,
            } => {
                if !crate::chat::matches_account_activation(
                    &uin,
                    activation_gen,
                    &self.user_uin,
                    crate::account_manager::account_epoch(),
                ) {
                    return EventFlow::Next;
                }
                let effect = self.split_priority_state.on_update_result(
                    op_seq,
                    enabled,
                    previous,
                    error.is_none(),
                );
                if let crate::chat::SplitPriorityUpdateEffect::Apply(effective) = effect {
                    self.settings.split_priority_inbox = effective;
                    self.settings
                        .split_priority_inbox_by_uin
                        .insert(uin, effective);
                    if !effective && self.thread_filter == ThreadFilter::Other {
                        self.thread_filter = ThreadFilter::All;
                    }
                    self.archived_ui_rev = self.archived_ui_rev.wrapping_add(1);
                    self.acct.thread_data.thread_list_cache = None;
                    self.settings.save();
                }
                if let Some(err) = error {
                    self.show_error_toast(format!("Không thể đồng bộ mục Ưu tiên/Khác: {err}"), None);
                }
            }
            GuiEvent::ArchivedChatListSynced {
                uin,
                activation_gen,
                items,
                version,
            } => {
                if !crate::chat::matches_account_activation(
                    &uin,
                    activation_gen,
                    &self.user_uin,
                    crate::account_manager::account_epoch(),
                ) {
                    return EventFlow::Next;
                }
                self.drive_inbox_known(true);
                if self.archived_state.apply_synced_list(items, version) {
                    self.archived_ui_rev = self.archived_ui_rev.wrapping_add(1);
                    self.acct.thread_data.thread_list_cache = None;
                }
            }
            GuiEvent::ArchivedThreadUpdated {
                uin,
                activation_gen,
                thread_id,
                is_group,
                archived,
                previous_archived,
                op_seq,
                version,
                synced_snapshot,
                error,
            } => {
                if !crate::chat::matches_account_activation(
                    &uin,
                    activation_gen,
                    &self.user_uin,
                    crate::account_manager::account_epoch(),
                ) {
                    return EventFlow::Next;
                }
                if self.archived_state.apply_thread_updated(
                    &thread_id,
                    is_group,
                    archived,
                    previous_archived,
                    op_seq,
                    version,
                    synced_snapshot,
                    error.is_none(),
                ) {
                    self.archived_ui_rev = self.archived_ui_rev.wrapping_add(1);
                    self.acct.thread_data.thread_list_cache = None;
                }
                if let Some(err) = error {
                    self.show_error_toast(format!("Không thể chuyển mục hội thoại: {err}"), None);
                }
            }
            GuiEvent::PhoneSyncProgress {
                uin,
                progress,
                status,
            } => {
                if !uin.is_empty() && self.user_uin != uin {
                    return EventFlow::Next;
                }
                self.phone_sync_progress = progress;
                self.phone_sync_status = status.clone();
                self.status_msg = status;
            }
            GuiEvent::PhoneSyncFinished {
                uin,
                threads,
                protocol,
                added,
                phone_added,
                cloud_added,
                active_threads,
                conversations_discovered,
                cancelled,
                failure_reason,
                error,
                phone_error,
                warnings,
            } => {
                if !uin.is_empty() && self.user_uin != uin {
                    return EventFlow::Next;
                }
                self.phone_sync_progress = 0.0;
                if added > 0 || phone_added > 0 || cloud_added > 0 || !threads.is_empty() {
                    self.acct.thread_data.history_reached_start.clear();
                    self.acct.thread_data.history_local_end.clear();
                    self.acct.thread_data.hydrated_threads.clear();
                    self.acct.thread_data.hydrating_threads.clear();
                }
                let mut threads = threads;
                self.drop_tombstoned(&mut threads);
                if !threads.is_empty() {
                    for mut nt in threads {
                        let is_pinned = crate::chat::is_valid_pinned_conversation_id(&nt.id)
                            && (nt.presentation.pinned
                                || self.settings.pinned_threads.contains(&nt.id)
                                || crate::chat::is_pinned_in_list(
                                    &nt.id,
                                    nt.is_group,
                                    &self.settings.pinned_threads,
                                ));
                        nt.presentation.pinned = is_pinned;
                        if let Some(existing) = self.acct.thread_data.threads.iter_mut().find(|t| t.id == nt.id)
                        {
                            crate::chat::merge_thread_into(existing, nt, true);
                            existing.presentation.pinned =
                                crate::chat::is_pinned_in_list(
                                    &existing.id,
                                    existing.is_group,
                                    &self.settings.pinned_threads,
                                );
                        } else if !nt.id.is_empty() && nt.id != "0" {
                            self.acct.thread_data.threads.push(nt);
                        }
                    }
                    self.settings.save();
                    self.persist_threads_async();
                }
                let report = crate::history_sync::PhoneSyncReport {
                    protocol,
                    added,
                    phone_added,
                    cloud_added,
                    active_threads,
                    conversations_discovered,
                    failure_reason,
                    error,
                    warnings,
                };
                let msg = phone_sync_completion_message(
                    &report,
                    cancelled,
                    phone_error.as_deref(),
                );
                self.phone_sync_last_report = Some(report);
                self.phone_sync_status = msg.clone();
                self.status_msg = msg.clone();
                self.show_toast(msg);
            }
            GuiEvent::MessagePinResult { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::MessagePinResult {
                origin: _,
                thread_id,
                msg_id,
                pin,
                topic_id,
                error,
                seq,
            } => {
                let result = if error.is_some() {
                    Err(())
                } else {
                    let topic_id = if pin { topic_id } else { String::new() };
                    Ok(crate::pin_pending::PinState { pinned: pin, topic_id })
                };
                let settle = self.pin_tracker.settle(&thread_id, &msg_id, seq, result);
                let stale = settle == crate::pin_pending::Settle::Ignore;
                self.apply_pin_settle(&thread_id, &msg_id, settle);
                if let Some(err) = error.filter(|_| !stale) {
                    let msg = format!("⚠️ Không ghim được tin nhắn: {err}");
                    self.status_msg = msg.clone();
                    self.show_toast(msg);
                }
            }
            GuiEvent::PollDetailLoaded { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::PollDetailLoaded { origin: _, poll_id, result } => {
                let st = self.acct.thread_data.polls.entry(poll_id).or_default();
                st.loading = false;
                match result {
                    Ok(detail) => {
                        st.detail = Some(detail);
                        st.error = None;
                    }
                    // A failed refresh keeps the last good detail on screen.
                    Err(e) if st.detail.is_none() => st.error = Some(e),
                    Err(_) => {}
                }
            }
            GuiEvent::PollVoted { ref origin, .. } if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::PollVoted { origin: _, poll_id, result } => {
                let st = self.acct.thread_data.polls.entry(poll_id).or_default();
                st.voting = false;
                let toast = match result {
                    Ok(options) => {
                        st.draft = None;
                        if let Some(d) = st.detail.as_mut() {
                            d.apply_vote_reply(options);
                        }
                        // The worker re-reads the poll right after a vote.
                        st.loading = true;
                        "Đã lưu bình chọn".to_string()
                    }
                    Err(e) => format!("Có lỗi xảy ra trong quá trình bình chọn: {e}"),
                };
                self.show_toast(toast);
            }
            GuiEvent::BoardPinsUpdated {
                thread_id,
                topics,
                error,
            } => {
                if let Some(_err) = error {
                    // Board read-back is parked (the list API rejects every shape we can build),
                    // so stay completely silent: a toast on each thread switch is unacceptable.
                } else {
                    // The server is authoritative: match each topic back to its bubble and drop
                    // stale local pin flags inside this thread.
                    let pinned_ids: Vec<String> =
                        topics.iter().map(|t| t.id.clone()).collect();
                    if let Some(t) = self.acct.thread_data.threads.iter_mut().find(|t| t.id == thread_id) {
                        let mut changed = false;
                        for m in t.messages.iter_mut() {
                            let mut found: Option<&crate::chat::BoardTopic> = None;
                            for topic in &topics {
                                if topic.msg_ids.iter().any(|id| {
                                    id == &m.id
                                        || (!m.client_message_id.is_empty()
                                            && id == &m.client_message_id)
                                }) {
                                    found = Some(topic);
                                    break;
                                }
                            }
                            match found {
                                Some(topic) => {
                                    if !m.is_pinned || m.board_topic_id != topic.id {
                                        m.is_pinned = true;
                                        m.board_topic_id = topic.id.clone();
                                        changed = true;
                                    }
                                }
                                None => {
                                    if m.is_pinned && !pinned_ids.contains(&m.board_topic_id) {
                                        m.is_pinned = false;
                                        m.board_topic_id.clear();
                                        changed = true;
                                    }
                                }
                            }
                        }
                        if changed {
                            self.persist_threads_async();
                        }
                    }
                }
            }
            GuiEvent::ProxyUpdated(res) => match res {
                Ok(Some(url)) => {
                    let redacted = crate::session::redact_proxy_url(&url);
                    self.settings.proxy_url = url;
                    self.settings.save();
                    let msg = format!("🌐 Đã áp dụng Proxy: {redacted}");
                    self.status_msg = msg.clone();
                    self.show_toast(msg);
                }
                Ok(None) => {
                    self.settings.proxy_url.clear();
                    self.settings.save();
                    let msg = "🌐 Đã tắt Proxy (kết nối trực tiếp)".to_string();
                    self.status_msg = msg.clone();
                    self.show_toast(msg);
                }
                Err(e) => {
                    let msg = format!("⚠️ Lỗi cấu hình Proxy: {e}");
                    self.status_msg = msg.clone();
                    self.show_toast(msg);
                }
            },
            GuiEvent::DownloadStarted { id, origin, file_name, url } => {
                if crate::account_bind::result_applies(&origin, &self.user_uin, self.active_account_epoch) {
                    self.active_downloads.insert(
                        id,
                        ActiveDownload { origin, file_name, url, received: 0, total: None },
                    );
                }
            }
            GuiEvent::DownloadProgress { id, origin, received, total } => {
                if let Some(entry) = self.active_downloads.get_mut(&id).filter(|d| d.origin == origin) {
                    entry.received = received;
                    entry.total = total;
                }
            }
            GuiEvent::DownloadFinished { id, origin, result } => {
                let url = self.active_downloads.remove(&id).map(|d| d.url).unwrap_or_default();
                if let Some(res) = result.filter(|_| {
                    crate::account_bind::result_applies(&origin, &self.user_uin, self.active_account_epoch)
                }) {
                    self.note_saved_attachment(&url, &res);
                    self.report_file_download(res);
                } else {
                    self.downloaded_files.cancel_reveal(&url);
                }
            }
            GuiEvent::FileDownloaded { url, result } => {
                self.note_saved_attachment(&url, &result);
                self.report_file_download(result);
            }
            GuiEvent::SaveTargetPicked { origin, url, pick, replace } => {
                self.save_dialog_open = false;
                if crate::account_bind::result_applies(&origin, &self.user_uin, self.active_account_epoch) {
                    self.apply_save_target(url, pick, replace);
                }
            }
            GuiEvent::ImageCopied(res) => match res {
                Ok(()) => self.show_toast("Đã sao chép ảnh vào bộ nhớ tạm"),
                Err(e) => self.show_error_toast(format!("Không sao chép được ảnh: {e}"), None),
            },
            GuiEvent::MediaSaved { url, result } => {
                self.saving_media.remove(&url);
                self.note_saved_attachment(&url, &result);
                match result {
                    Ok((fname, path)) => self.show_toast_with_reveal(
                        format!("Đã lưu \"{fname}\" tại {path}"),
                        path,
                    ),
                    Err(e) => self.show_error_toast(format!("Lỗi tải về: {e}"), None),
                }
            }
            GuiEvent::PrintImageReady {
                request_id,
                printers,
                image_bytes,
                image_dims,
                preview,
            } => {
                if let Some(modal) = self.acct.dialogs.image_print_modal.as_mut() {
                    if modal.request_id == request_id {
                        modal.loading = false;
                        modal.error = None;
                        modal.printers = printers;
                        if let Some(matched) = modal
                            .printers
                            .iter()
                            .find(|p| p.name.eq_ignore_ascii_case(modal.options.printer_name.trim()))
                            .or_else(|| modal.printers.iter().find(|p| p.is_default))
                            .or_else(|| modal.printers.first())
                        {
                            modal.options.printer_name = matched.name.clone();
                        }
                        modal.image_bytes = Some(image_bytes);
                        modal.image_dims = Some(image_dims);
                        modal.preview_source = Some(std::sync::Arc::new(preview));
                        modal.preview_key = None;
                        modal.preview_tex = None;
                    }
                }
            }
            GuiEvent::PrintImageFailed {
                request_id,
                printers,
                error,
            } => {
                if let Some(modal) = self.acct.dialogs.image_print_modal.as_mut() {
                    if modal.request_id == request_id {
                        modal.loading = false;
                        modal.printing = false;
                        modal.exporting = false;
                        modal.printers = printers;
                        modal.error = Some(error);
                    }
                }
            }
            GuiEvent::ImagePrintFinished { request_id, result } => {
                if self
                    .acct.dialogs.image_print_modal
                    .as_ref()
                    .is_some_and(|m| m.request_id == request_id)
                {
                    match result {
                        Ok(printer) => {
                            self.acct.dialogs.image_print_modal = None;
                            self.show_toast(format!("Đã gửi lệnh in tới {printer}"));
                        }
                        Err(err) => {
                            if let Some(modal) = self.acct.dialogs.image_print_modal.as_mut() {
                                modal.printing = false;
                                modal.error = Some(err.clone());
                            }
                            self.show_error_toast(format!("Lỗi in ảnh: {err}"), None);
                        }
                    }
                }
            }
            GuiEvent::PrintPageExported { request_id, result } => {
                if let Some(modal) = self.acct.dialogs.image_print_modal.as_mut() {
                    if modal.request_id == request_id {
                        modal.exporting = false;
                        match result {
                            Ok((fname, path)) => {
                                self.show_toast_with_reveal(
                                    format!("Đã lưu trang in \"{fname}\" tại {path}"),
                                    path,
                                );
                            }
                            Err(err) => {
                                modal.error = Some(err.clone());
                                self.show_error_toast(format!("Lỗi lưu trang in: {err}"), None);
                            }
                        }
                    }
                }
            }
            GuiEvent::DocPreviewReady {
                msg_id,
                text,
                thumb,
                pages_png,
            } => {
                self.acct.workspace.doc_preview_loading.remove(&msg_id);
                self.acct.workspace.doc_preview_errors.remove(&msg_id);
                let page_count = pages_png.len();
                if !pages_png.is_empty() {
                    let total_png_bytes: usize =
                        pages_png.iter().map(|b| b.len()).sum();
                    self.doc_preview_blobs
                        .insert(msg_id.clone(), pages_png, total_png_bytes);
                }
                if let Some(img) = thumb {
                    let thumb_bytes = img.resolution()[0]
                        .saturating_mul(img.resolution()[1])
                        .saturating_mul(4);
                    let handle = ctx.load_texture(
                        format!("docthumb_{msg_id}"),
                        img,
                        TextureOptions::LINEAR,
                    );
                    self.doc_preview_thumbs.insert(
                        msg_id.clone(),
                        (handle, page_count.max(1)),
                        thumb_bytes,
                    );
                }
                self.doc_previews.insert(msg_id, &text);
            }
            GuiEvent::DocPreviewFailed { msg_id, err } => {
                self.acct.workspace.doc_preview_loading.remove(&msg_id);
                self.acct.workspace.doc_preview_errors.insert(msg_id, err);
            }
            GuiEvent::GroupSummaryReady { message } => {
                self.show_toast(message);
            }
            GuiEvent::ThreadScriptsLoaded {
                thread_id,
                scripts,
                logs,
            } => {
                self.acct.workspace.script_loading_threads.remove(&thread_id);
                self.acct.workspace.script_list_cache.insert(thread_id.clone(), scripts);
                self.acct.workspace.script_logs_cache.insert(thread_id, logs);
            }
            GuiEvent::ThreadScriptSaved {
                thread_id,
                close_editor,
                ok,
                toast,
                logs,
            } => {
                self.acct.workspace.script_loading_threads.remove(&thread_id);
                self.acct.workspace.script_list_cache.remove(&thread_id);
                if let Some(updated_logs) = logs {
                    self.acct.workspace.script_logs_cache.insert(thread_id.clone(), updated_logs);
                }
                if ok && close_editor {
                    if thread_id == self.acct.workspace.script_editor_thread {
                        self.acct.workspace.script_tab = 0;
                        self.acct.workspace.script_editing_id = None;
                    } else {
                        self.acct.workspace.script_panels.close_editor(&thread_id);
                    }
                }
                if let Some(msg) = toast {
                    self.show_toast(msg);
                }
            }
            GuiEvent::InChatDbSearchDone { request, batch } => {
                self.in_chat_db_search.accept(&request, batch);
            }
            GuiEvent::StoreReadDone { origin, kind, result } => {
                self.apply_store_read(&origin, kind, result);
            }
            GuiEvent::StoreWriteDone { origin, kind, result } => {
                self.apply_store_write(&origin, kind, result);
            }
            GuiEvent::CloudLibrary { origin, event } => self.apply_cloud_library_event(&origin, event),
            GuiEvent::PhoneBook { origin, event } => self.apply_phone_book_event(&origin, event),
            GuiEvent::NoteJobDone { origin, done } => {
                self.apply_note_job(&origin, done);
            }
            GuiEvent::SavedAccountsLoaded { ticket, list } => {
                self.saved_accounts.install_now(ticket, list);
            }
            GuiEvent::MessageSearchDone { uin, query, hits } => {
                if uin == self.user_uin {
                    let kept = match hits {
                        Ok(hits) => self.acct.thread_data.message_search.accept(query, hits),
                        Err(error) => {
                            crate::logger::log_error("gui::message_search", &error);
                            self.acct.thread_data.message_search.fail(query)
                        }
                    };
                    if kept {
                        self.acct.thread_data.thread_list_cache = None;
                    }
                }
            }
            GuiEvent::MessageScriptsDue { uin, epoch, pending } => {
                let origin = crate::account_manager::AccountStamp::new(uin.clone(), epoch);
                if crate::account_bind::result_applies(&origin, &self.user_uin, self.active_account_epoch)
                    && !self.account_switch_in_flight
                {
                    let db = crate::store::db_path_for_account(&uin);
                    let snapshot = self.acct.thread_data.threads.clone();
                    let tx = self.event_tx.clone();
                    std::thread::spawn(move || {
                        for (tid, fresh) in &pending {
                            Self::run_message_scripts(&db, &origin, tid, &snapshot, fresh, &tx);
                        }
                    });
                }
            }
            GuiEvent::ThreadScriptRunResult { origin, .. }
                if !crate::account_bind::result_applies(&origin, &self.user_uin, self.active_account_epoch) => {}
            GuiEvent::ThreadScriptRunResult {
                origin: _,
                thread_id,
                output,
                outbox,
                toasts,
                is_group,
                logs,
            } => {
                let outbox = if outbox.is_empty() || self.send_gate_closed() {
                    Vec::new()
                } else {
                    outbox
                };
                for o in &outbox {
                    if let Some(wtx) = WORKER_TX.get() {
                        let _ = wtx.send(WorkerCmd::SendMessage {
                            origin: crate::account_manager::AccountStamp::new(self.user_uin.clone(), self.active_account_epoch),
                            client_id: None,
                            to_id: o.thread_id.clone(),
                            text: o.text.clone(),
                            is_group,
                            mentions: Vec::new(),
                        });
                    }
                }
                for t in toasts {
                    self.show_toast(t);
                }
                if thread_id == self.acct.workspace.script_editor_thread {
                    self.acct.workspace.script_output = output;
                } else if self.acct.thread_data.threads.iter().any(|t| t.id == thread_id) {
                    self.acct.workspace.script_panels.set_output(&thread_id, output);
                }
                self.acct.workspace.script_logs_cache.insert(thread_id, logs);
            }
            GuiEvent::SystemWakeDetected { .. } => {
                if self.app_lock_config.lock_on_sleep {
                    self.try_trigger_lock(ctx);
                }
            }
            GuiEvent::LockWatchdogTick => {
                let now_ui = ctx.input(|i| i.time);
                if !self.app_locked
                    && self.app_lock_config.enabled
                    && crate::app_lock::is_idle_expired(
                        self.app_lock_ui.last_activity_ui_time,
                        now_ui,
                        self.app_lock_config.idle_timeout_secs,
                        is_live_active_call(self.active_call.as_ref()),
                    )
                {
                    self.try_trigger_lock(ctx);
                }
            }
            GuiEvent::ForgotLockSignedOut => {
                self.reset_session_ui_after_logout();
                self.pending_add_account_uin = None;
                self.reset_qr_loading("Đang xin mã QR mới…");
                self.login_in_progress = false;
                self.account_menu_accounts.clear();
                self.has_saved_credentials_cached = false;
                self.active_call = None;
                self.app_lock_config = crate::app_lock::AppLockConfig::default();
                self.app_locked = false;
                let now_ui = ctx.input(|i| i.time);
                self.app_lock_ui = AppLockUiState {
                    last_activity_ui_time: now_ui,
                    last_frame_ui_time: now_ui,
                    ..Default::default()
                };
                worker::set_idle_lock_timeout_secs(0);
                if let Some(tx) = WORKER_TX.get() {
                    crate::login_attempt::ATTEMPTS.invalidate_discarding_installed();
                    let _ = tx.send(WorkerCmd::RequestQr);
                }
            }
        }
        EventFlow::Next
    }

    /// Apply reaction events to the open messages, the unread counters and the reaction inbox.
    fn apply_reaction_events(&mut self, ctx: &egui::Context, events: Vec<crate::reactions::ReactionEvent>) {
        // Count/banner ONLY newly accepted events (replays ignored) and
        // only onto MY OWN messages (peer→peer reactions excluded).
        // Target lookup is ID-first, timestamp-fallback (#1745); the
        // per-thread unread loop additionally requires `is_outgoing`
        // like the banner gate (#1812), and both loops iterate the
        // accepted subset so repeats never double-count (#473, #1773).
        let total = events.len();
        let pending_before = self.acct.thread_data.reaction_inbox.pending_len();
        let accepted = self.acct.thread_data.reaction_inbox.record_new(&events);
        let mut changed_ids = HashSet::new();
        for t in self.acct.thread_data.threads.iter_mut() {
            if self.acct.thread_data.reaction_inbox.apply_to(&mut t.messages) {
                changed_ids.insert(t.id.clone());
            }
        }
        let changed = !changed_ids.is_empty();
        crate::reactions::trace_batch(
            total,
            total.saturating_sub(
                self.acct.thread_data.reaction_inbox
                    .pending_len()
                    .saturating_sub(pending_before),
            ),
            usize::from(changed),
            &[],
        );
        if changed {
            self.persist_changed_threads(&changed_ids);
        }
        // Reaction banners for peer reactions onto MY OWN messages
        // (gate: skip own/removal/historical; respect mute + master toggle).
        let mut reaction_banners: Vec<(String, String, Option<String>, bool, String)> =
            Vec::new();
        let my_uid = self.user_uin.clone();
        let reactions_notify_on = self.settings.enable_notifications;
        let reactions_sound_on =
            self.settings.enable_notifications && self.settings.play_notification_sound;
        let now_ts_react = crate::login::unix_now();
        if self.acct.thread_data.reaction_banner_mark.0 != self.user_uin {
            self.acct.thread_data.reaction_banner_mark = (
                self.user_uin.clone(),
                crate::reactions::load_banner_mark(&self.user_uin),
            );
        }
        let banner_state = self.acct.thread_data.reaction_banner_mark.1.clone();
        for ev in &accepted {
            if ev.r_type < 0 || ev.historical || banner_state.is_done(ev) {
                continue;
            }
            if ev.sender_id.is_empty() || ev.sender_id == my_uid {
                continue;
            }
            for t in &self.acct.thread_data.threads {
                let muted = crate::unread::is_thread_muted(
                    &self.settings.muted_threads,
                    t,
                    now_ts_react,
                );
                if muted || !reactions_notify_on {
                    continue;
                }
                let hit = find_reaction_target(&t.messages, ev);
                let Some(m) = hit else { continue };
                if !m.is_outgoing {
                    continue;
                }
                let reactor = resolve_reactor_name(t, &ev.sender_id);
                let body = crate::os_notify::reaction_banner_body(
                    &reactor,
                    &ev.emoji,
                    &m.text,
                );
                reaction_banners.push((
                    t.id.clone(),
                    t.name.clone(),
                    t.avatar.clone().filter(|u| !u.trim().is_empty()),
                    t.is_group,
                    body,
                ));
                break;
            }
        }
        // Per-thread reaction unread counts (in-memory only; summaries persist).
        // Gate mirrors the banner block + focus/active-thread skip.
        let active_tid_now = self
            .acct.thread_data.threads
            .get(self.acct.thread_data.selected_thread_index)
            .map(|t| t.id.clone())
            .unwrap_or_default();
        let is_focused_now =
            !self.is_parked_in_windows_tray() && self.effective_window_focused(ctx);
        let my_uid_count = self.user_uin.clone();
        for ev in &accepted {
            if ev.r_type < 0 || ev.historical || banner_state.is_done(ev) {
                continue;
            }
            if ev.sender_id.is_empty() || ev.sender_id == my_uid_count {
                continue;
            }
            let mut hit_target: Option<(String, bool, bool)> = None;
            for t in &self.acct.thread_data.threads {
                let Some(m) = find_reaction_target(&t.messages, ev) else {
                    continue;
                };
                if !m.is_outgoing {
                    continue;
                }
                let tid_val = if !ev.thread_id.is_empty() {
                    ev.thread_id.clone()
                } else {
                    t.id.clone()
                };
                let t_muted = crate::unread::is_thread_muted(
                    &self.settings.muted_threads,
                    t,
                    now_ts_react,
                );
                hit_target = Some((tid_val, t.is_group, t_muted));
                break;
            }
            let Some((tid, hit_is_group, hit_thread_muted)) = hit_target else {
                continue;
            };
            let is_muted = hit_thread_muted
                || crate::unread::active_mute_until(
                    &self.settings.muted_threads,
                    &tid,
                    hit_is_group,
                    now_ts_react,
                )
                .is_some();
            if is_muted {
                continue;
            }
            if tid == active_tid_now && is_focused_now {
                continue;
            }
            *self.acct.thread_data.reaction_unread_counts.entry(tid).or_insert(0) += 1;
        }
        // A peer reaction whose target message is not loaded yet got no banner
        // decision: keep it pending so a later replay can still banner it.
        let mut next_state = banner_state.clone();
        for ev in &accepted {
            let Some(seq) = crate::reactions::banner_seq(ev) else {
                continue;
            };
            if banner_state.is_done(ev) {
                continue;
            }
            let needs_target = !(ev.r_type < 0
                || ev.historical
                || ev.sender_id.is_empty()
                || ev.sender_id == my_uid);
            let resolved = !needs_target
                || self
                    .acct.thread_data.threads
                    .iter()
                    .any(|t| find_reaction_target(&t.messages, ev).is_some());
            next_state.record(seq, resolved);
        }
        if next_state != banner_state {
            self.acct.thread_data.reaction_banner_mark.1 = next_state.clone();
            let uin = self.user_uin.clone();
            let generation = crate::reactions::next_banner_save_generation();
            std::thread::spawn(move || {
                crate::reactions::save_banner_mark(&uin, &next_state, generation)
            });
        }
        if !reaction_banners.is_empty() && reactions_notify_on {
            #[cfg(windows)]
            if self.is_parked_in_windows_tray() {
                if reactions_sound_on {
                    crate::media::play_notification_chime();
                }
                self.notify_windows_tray_with_body("Bạn có lượt bày tỏ cảm xúc mới");
                return;
            }
            let masked_reactions: Vec<(String, String, Option<String>, bool, String)> =
                reaction_banners
                    .into_iter()
                    .map(|(tid, title, avt, is_grp, body)| {
                        let (m_title, m_body, m_avt) =
                            self.mask_notification_payload(&title, &body, avt, 1);
                        (tid, m_title, m_avt, is_grp, m_body)
                    })
                    .collect();
            match self.settings.tray_bubble_mode {
                TrayBubbleMode::Off => {}
                TrayBubbleMode::Simple => {
                    let simple_body =
                        format_simple_tray_notification(masked_reactions.len());
                    #[cfg(target_os = "windows")]
                    if let Some((tid, _, _, is_grp, _)) = masked_reactions.last() {
                        self.acct.thread_data.incoming_popup = Some(IncomingPopupState::new(
                            tid.clone(),
                            "1807zalo".to_string(),
                            simple_body.clone(),
                            None,
                            *is_grp,
                            masked_reactions.len(),
                        ));
                        ctx.request_repaint();
                    }
                    #[cfg(not(target_os = "windows"))]
                    crate::os_notify::notify("1807zalo", &simple_body);
                }
                TrayBubbleMode::Full => {
                    #[cfg(target_os = "windows")]
                    if let Some((tid, title, avt, is_grp, body)) =
                        masked_reactions.last().cloned()
                    {
                        let mut popup =
                            IncomingPopupState::new(tid, title, body, avt, is_grp, 1);
                        popup.is_message = false;
                        popup.private = self.should_mask_notifications();
                        popup_state::deliver(&mut self.acct.thread_data.incoming_popup, popup);
                        ctx.request_repaint();
                    }
                    #[cfg(not(target_os = "windows"))]
                    for (title, body) in reaction_os_notify_payloads(
                        self.should_mask_notifications(),
                        &masked_reactions,
                    ) {
                        crate::os_notify::notify(&title, &body);
                    }
                }
            }
            if reactions_sound_on {
                #[cfg(target_os = "windows")]
                crate::media::play_notification_chime();
                #[cfg(not(target_os = "windows"))]
                crate::os_notify::play_notification_sound();
            }
        }
    }

    /// Merge a live, history or full thread batch into the conversation list.
    fn merge_thread_batch(&mut self, ctx: &egui::Context, updates: Vec<Thread>, delivery: ThreadDelivery) {
        let ThreadDelivery {
            startup_summaries,
            live_delivery,
            is_history_delivery,
            history_user_initiated,
            history_window_edge,
        } = delivery;
        let parked = self.is_parked_in_windows_tray();
        let parked_live = parked && live_delivery;
        if !parked {
            ensure_cjk_font(ctx, thread_texts(&updates));
        }
        if self.is_logged_in && !updates.is_empty() {
            self.flush_group_note_pending();
            let prev_selected = self
                .acct.thread_data.threads
                .get_mut(self.acct.thread_data.selected_thread_index)
                .map(crate::chat::without_messages);
            let live_ids: HashSet<String> = self
                .acct.thread_data.threads
                .iter()
                .chain(updates.iter())
                .filter(|u| !u.id.is_empty() && u.id != "0")
                .map(|u| u.id.clone())
                .collect();
            let update_ids: HashSet<String> = updates
                .iter()
                .filter(|u| !u.id.is_empty() && u.id != "0")
                .map(|u| u.id.clone())
                .collect();

            let active_tid = prev_selected
                .as_ref()
                .map(|t| t.id.clone())
                .unwrap_or_default();
            let is_focused = !parked && self.effective_window_focused(ctx);
            let mask_notifications = self.should_mask_notifications();
            let mut new_incoming_alert = false;
            let mut unread_changed = false;
            let mut chat_banners: Vec<(String, String)> = Vec::new();
            let mut watch_toasts: Vec<String> = Vec::new();
            let mut script_msg_pending: Vec<(String, Vec<ChatMessage>)> = Vec::new();
            let mut touched: HashSet<String> = HashSet::new();
            let now_ts = crate::login::unix_now();
            for mut nt in updates {
                let settings_muted_until = crate::unread::active_mute_until(
                    &self.settings.muted_threads,
                    &nt.id,
                    nt.is_group,
                    now_ts,
                );
                let incoming_settings_fresh = nt.unread.settings_fresh;
                crate::unread::apply_muted_settings_to_thread(
                    &self.settings.muted_threads,
                    &mut nt,
                    now_ts,
                );
                if let Some(existing) = self.acct.thread_data.threads.iter_mut().find(|t| t.id == nt.id)
                {
                    let is_thread_muted = crate::unread::is_thread_muted(
                        &self.settings.muted_threads,
                        existing,
                        now_ts,
                    ) || crate::unread::is_thread_muted(
                        &self.settings.muted_threads,
                        &nt,
                        now_ts,
                    );
                    let was_empty = existing.messages.is_empty();
                    let old_len = existing.messages.len();
                    let old_max_ts = existing
                        .messages
                        .iter()
                        .map(|m| m.ts)
                        .max()
                        .unwrap_or(0);
                    let old_ids: std::collections::HashSet<String> = existing
                        .messages
                        .iter()
                        .filter(|m| !m.id.is_empty())
                        .map(|m| m.id.clone())
                        .collect();
                    let seen = existing.unread.last_seen_id.as_deref().unwrap_or("");
                    #[cfg(windows)]
                    if parked_live
                        && !is_thread_muted
                        && self.settings.enable_notifications
                    {
                        if let Some(tray) = &mut self.windows_tray {
                            new_incoming_alert |= tray.record_message_alerts(
                                &self.user_uin,
                                &nt.id,
                                &nt.messages,
                                seen,
                            );
                        }
                    }
                    let live_unread = parked_live.then(|| {
                        nt.messages
                            .iter()
                            .filter(|m| {
                                tray_unread_message(m, seen)
                                    && (seen.is_empty() || !old_ids.contains(&m.id))
                            })
                            .map(|m| (m.id.clone(), m.sender.clone(), m.text.clone()))
                            .collect::<Vec<_>>()
                    });
                    let mut nt = nt;
                    if is_history_delivery
                        && self.acct.thread_data.vanish_user_disabled.contains(&existing.id)
                    {
                        nt.vanish = None;
                    }
                    crate::chat::merge_thread_into(existing, nt, true);
                    touched.insert(existing.id.clone());
                    if let Some(edge) = history_window_edge {
                        if crate::history_sync::trim_below_window(
                            &mut existing.messages,
                            edge,
                        ) > 0
                        {
                            crate::history_coverage::note_changed(&existing.id);
                        }
                    }
                    if let Some(until) = settings_muted_until {
                        existing.presentation.muted = true;
                        existing.unread.muted = true;
                        existing.unread.muted_until = (until > 0).then_some(until);
                    } else if incoming_settings_fresh {
                        existing.presentation.muted = existing.unread.is_muted_at(now_ts);
                    } else if existing.unread.muted_until.is_some_and(|u| u <= now_ts) {
                        existing.presentation.muted = false;
                        existing.unread.muted = false;
                        existing.unread.muted_until = None;
                    }
                    if was_empty
                        && existing.unread.last_seen_id.is_none()
                        && !parked_live
                    {
                        if !parked {
                            let _ = advance_thread_read_point(existing);
                        }
                    } else {
                        let seen = existing.unread.last_seen_id.as_deref().unwrap_or("");
                        let fresh_unread_ids = live_unread.unwrap_or_else(|| {
                            collect_fresh_incoming_unread(
                                &existing.messages,
                                seen,
                                &old_ids,
                                old_max_ts,
                            )
                            .into_iter()
                            .map(|m| (m.id.clone(), m.sender.clone(), m.text.clone()))
                            .collect()
                        });
                        if !fresh_unread_ids.is_empty() {
                            if self.acct.thread_data.notified_msg_ids.len() > 8192 {
                                self.acct.thread_data.notified_msg_ids.clear();
                            }
                            if existing.id == active_tid && is_focused {
                                for (mid, _, _) in &fresh_unread_ids {
                                    self.acct.thread_data.notified_msg_ids.insert(mid.clone());
                                }
                                self.acct.thread_data.unread_counts.remove(&existing.id);
                                if let Some(mid) = advance_thread_read_point(existing) {
                                    let tid_c = existing.id.clone();
                                    let db = crate::store::db_path_for_account(&self.user_uin);
                                    crate::store_jobs::shared().submit(
                                        db,
                                        "gui::set_thread_read",
                                        move |st| st.set_thread_read(&tid_c, &mid),
                                    );
                                }
                            } else {
                                let notify_items: Vec<(String, String, String)> =
                                    fresh_unread_ids
                                        .into_iter()
                                        .filter(|(mid, _, _)| {
                                            self.acct.thread_data.notified_msg_ids.insert(mid.clone())
                                        })
                                        .collect();
                                let inc_cnt = notify_items.len();
                                if inc_cnt > 0 {
                                    unread_changed = true;
                                    *self
                                        .acct.thread_data.unread_counts
                                        .entry(existing.id.clone())
                                        .or_insert(0) += inc_cnt;
                                    if !is_thread_muted
                                        && !parked
                                        && !is_history_delivery
                                    {
                                        new_incoming_alert = true;
                                        if let Some((_, sender_raw, text_raw)) =
                                            notify_items.last()
                                        {
                                            let unread_for_thread = self
                                                .acct.thread_data.unread_counts
                                                .get(&existing.id)
                                                .copied()
                                                .unwrap_or(1);
                                            let existing_hidden_locked =
                                                crate::app_lock::hidden_chat_requires_pin(
                                                    self.settings.hidden_chat_pin_enabled,
                                                    &self.settings.hidden_chat_pin_salt,
                                                    &self.settings.hidden_chat_pin_hash,
                                                ) && (self.settings.hidden_threads.contains(&existing.id)
                                                    || existing.presentation.hidden)
                                                    && !self.acct.dialogs.unlocked_hidden_threads.contains(&existing.id);
                                            push_thread_chat_notification(
                                                existing,
                                                sender_raw,
                                                text_raw,
                                                unread_for_thread,
                                                mask_notifications
                                                    || existing_hidden_locked,
                                                self.settings.tray_bubble_mode,
                                                &self.sticker_textures,
                                                &mut self.loading_stickers,
                                                &self.failed_stickers,
                                                &mut self.acct.thread_data.incoming_popup,
                                                &mut chat_banners,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                    let added = existing.messages.len().saturating_sub(old_len);
                    if added > 0 {
                        // Group Workspace: tin mới khớp từ khóa → toast ưu tiên.
                        // Chỉ tin live (id chưa từng thấy) mới match — history
                        // load (LoadGroupHistory merge) không bắn toast trùng.
                        // Tôn trọng mute thread + toggle notifications; không cộng
                        // unread riêng cho watch (tin đã có unread thread).
                        if !is_history_delivery && existing.is_group {
                            let fresh = crate::group_watch::fresh_trigger_messages(
                                &existing.messages,
                                &old_ids,
                            );
                            if !fresh.is_empty() {
                                let hits =
                                    crate::group_watch::match_new_messages(
                                        &self.user_uin,
                                        &existing.id,
                                        &fresh,
                                    );
                                if !hits.is_empty()
                                    && !is_thread_muted
                                    && self.settings.enable_notifications
                                {
                                    for h in hits {
                                        watch_toasts.push(format!(
                                            "🔔 [{}] {}: {}",
                                            h.keyword, h.sender, h.preview
                                        ));
                                    }
                                }
                            }
                        }
                        // Script per-thread trigger on_message/on_keyword: gom vào hàng đợi
                        // (tránh borrow self.acct.thread_data.threads trong iter_mut), chạy sau merge.
                        // Exclude hydrated history so opening an older chat never fires live scripts.
                        if !is_history_delivery {
                            let fresh_msgs: Vec<ChatMessage> = crate::group_watch::fresh_trigger_messages(
                                &existing.messages,
                                &old_ids,
                            )
                            .into_iter()
                            .cloned()
                            .collect();
                            if !fresh_msgs.is_empty() {
                                script_msg_pending.push((
                                    existing.id.clone(),
                                    fresh_msgs,
                                ));
                            }
                        }
                        if existing.id == self.chat_render_window.0 {
                            self.chat_render_window.1 =
                                crate::message_navigation::render_limit_after_merge(
                                    &existing.messages,
                                    (!was_empty).then_some(old_max_ts),
                                    self.chat_render_window.1,
                                    added,
                                    history_user_initiated,
                                );
                        }
                    }
                } else if let Some(existing) = self.acct.thread_data.threads.iter_mut().find(|t| {
                    !update_ids.contains(&t.id)
                        && crate::chat::threads_represent_same_contact(t, &nt)
                }) {
                    let mut nt = nt;
                    if is_history_delivery
                        && self.acct.thread_data.vanish_user_disabled.contains(&existing.id)
                    {
                        nt.vanish = None;
                    }
                    crate::chat::merge_thread_into(existing, nt, true);
                    touched.insert(existing.id.clone());
                    if let Some(until) = settings_muted_until {
                        existing.presentation.muted = true;
                        existing.unread.muted = true;
                        existing.unread.muted_until = (until > 0).then_some(until);
                    } else if incoming_settings_fresh {
                        existing.presentation.muted = existing.unread.is_muted_at(now_ts);
                    } else if existing.unread.muted_until.is_some_and(|u| u <= now_ts) {
                        existing.presentation.muted = false;
                        existing.unread.muted = false;
                        existing.unread.muted_until = None;
                    }
                } else if !nt.id.is_empty() && nt.id != "0" {
                    // Brand-new thread chưa có read-point (#1445): đây là lần
                    // đầu thấy thread (history load hoặc poll đầu), KHÔNG
                    // đếm toàn bộ history thành unread và không banner tin cũ.
                    // Lựa chọn: seed read-point = tin mới nhất rồi đếm 0 —
                    // lần đầu mở app không báo ồ ạt, tin mới sau đó (WS
                    // event / poll batch tiếp theo) mới đếm qua nhánh
                    // merge ở trên. Đơn giản và đúng vì mọi tin trong
                    // batch đầu đều là history, không phải tin mới.
                    let is_thread_muted = crate::unread::is_thread_muted(
                        &self.settings.muted_threads,
                        &nt,
                        now_ts,
                    );
                    let seen = nt.unread.last_seen_id.as_deref().unwrap_or("");
                    #[cfg(windows)]
                    if parked_live
                        && !is_thread_muted
                        && self.settings.enable_notifications
                    {
                        if let Some(tray) = &mut self.windows_tray {
                            new_incoming_alert |= tray.record_message_alerts(
                                &self.user_uin,
                                &nt.id,
                                &nt.messages,
                                seen,
                            );
                        }
                    }
                    if seen.is_empty() && !parked_live {
                        if !parked {
                            let _ = advance_thread_read_point(&mut nt);
                        }
                        touched.insert(nt.id.clone());
                        self.acct.thread_data.threads.push(nt);
                        continue;
                    }
                    let unseen_items: Vec<(String, String, String)> = nt
                        .messages
                        .iter()
                        .filter(|m| {
                            !m.is_outgoing
                                && m.kind != crate::message_model::MessageKind::System
                                && m.unread_policy.counts_unread()
                                && (seen.is_empty()
                                    || crate::unread::compare_ids(&m.id, seen)
                                        == Some(std::cmp::Ordering::Greater))
                                && (!parked_live || !m.id.is_empty())
                                && (m.id.is_empty()
                                    || self.acct.thread_data.notified_msg_ids.insert(m.id.clone()))
                        })
                        .map(|m| (m.id.clone(), m.sender.clone(), m.text.clone()))
                        .collect();
                    let inc_cnt = unseen_items.len();
                    if inc_cnt > 0 && (nt.id != active_tid || !is_focused) {
                        unread_changed = true;
                        *self.acct.thread_data.unread_counts.entry(nt.id.clone()).or_insert(0) +=
                            inc_cnt;
                    }
                    if !parked
                        && !is_thread_muted
                        && inc_cnt > 0
                        && (nt.id != active_tid || !is_focused)
                    {
                        new_incoming_alert = true;
                        if let Some((_, sender_raw, text_raw)) =
                            unseen_items.last()
                        {
                            let nt_hidden_locked = self.is_thread_hidden_locked(
                                &nt.id,
                                nt.presentation.hidden,
                            );
                            push_thread_chat_notification(
                                &nt,
                                sender_raw,
                                text_raw,
                                inc_cnt,
                                mask_notifications || nt_hidden_locked,
                                self.settings.tray_bubble_mode,
                                &self.sticker_textures,
                                &mut self.loading_stickers,
                                &self.failed_stickers,
                                &mut self.acct.thread_data.incoming_popup,
                                &mut chat_banners,
                            );
                        }
                    }
                    touched.insert(nt.id.clone());
                    self.acct.thread_data.threads.push(nt);
                }
            }
            // Group Workspace: bắn toast khớp keyword sau merge (ưu tiên, sau cùng thắng).
            if mask_notifications {
                if let Some(first) = watch_toasts.into_iter().next() {
                    self.show_toast(
                        self.mask_toast_if_locked("🔔 Bạn có thông báo mới", first),
                    );
                }
            } else {
                for toast in watch_toasts {
                    self.show_toast(toast);
                }
            }
            let notify = new_incoming_alert && self.settings.enable_notifications;
            if notify {
                if self.settings.play_notification_sound {
                    crate::media::play_notification_chime();
                }
                #[cfg(not(target_os = "windows"))]
                crate::os_notify::notify_chat_batch(&chat_banners);
                #[cfg(target_os = "windows")]
                self.notify_windows_tray();
                ctx.request_repaint();
                if !is_focused && !parked {
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                        egui::UserAttentionType::Informational,
                    ));
                }
            }
            if notify || (parked && unread_changed) {
                let total_unread: usize = self.acct.thread_data.unread_counts.values().sum();
                let title = if total_unread > 0 {
                    format!("({total_unread}) 1807zalo")
                } else {
                    "1807zalo".to_string()
                };
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
            }
            let deduped_all = crate::chat::deduplicate_touched(
                &mut self.acct.thread_data.threads,
                &touched,
                Some(&live_ids),
            );
            // Restore selected thread by exact `id` first so contacts sharing the
            // same Zalo display name never jump to each other's chat window (#63).
            if let Some(prev) = prev_selected {
                if let Some(idx) = self.acct.thread_data.threads.iter().position(|t| t.id == prev.id) {
                    self.acct.thread_data.selected_thread_index = idx;
                } else if let Some(idx) = self
                    .acct.thread_data.threads
                    .iter()
                    .position(|t| crate::chat::threads_represent_same_contact(t, &prev))
                {
                    self.acct.thread_data.selected_thread_index = idx;
                }
            }
            if startup_summaries && active_tid.is_empty() {
                self.acct.thread_data.selected_thread_index = startup_selected_thread_index(
                    &self.acct.thread_data.threads,
                    &self.settings.hidden_threads,
                )
                .unwrap_or(0);
            } else if self.acct.thread_data.selected_thread_index >= self.acct.thread_data.threads.len() {
                self.acct.thread_data.selected_thread_index = self.acct.thread_data.threads.len().saturating_sub(1);
            }
            // A merge may bring a stale history total; the event ledger is authoritative.
            if !self.acct.thread_data.reaction_inbox.is_empty() {
                for t in self.acct.thread_data.threads.iter_mut() {
                    if self.acct.thread_data.reaction_inbox.apply_to(&mut t.messages) {
                        touched.insert(t.id.clone());
                    }
                }
            }
            self.refresh_vanish_watch();
            if !is_history_delivery && !startup_summaries {
                if deduped_all {
                    self.persist_threads_async();
                } else {
                    self.persist_changed_threads(&touched);
                }
            }
            // Script on_message/on_keyword: gate rẻ theo DB rồi chạy trên RAM snapshot.
            if !script_msg_pending.is_empty() {
                let db = crate::store::db_path_for_account(&self.user_uin);
                let uin = self.user_uin.clone();
                let epoch = self.active_account_epoch;
                let tx = self.event_tx.clone();
                let ctx = ctx.clone();
                crate::store_jobs::shared().submit(db, "gui::script_gate", move |s| {
                    let mut pending = script_msg_pending;
                    pending.retain(|(tid, _)| s.thread_has_message_scripts(tid));
                    if !pending.is_empty() {
                        let _ = tx.send(GuiEvent::MessageScriptsDue { uin, epoch, pending });
                        ctx.request_repaint();
                    }
                    Ok(())
                });
            }
            // A pin/unpin from another device arrives only as an event message, so the
            // board has to be re-read before the banner/chips can match the server.
            self.maybe_refresh_board_pins();
        }
        self.status_msg = format!("Trực tuyến · Cập nhật {}", crate::ui::clock());
    }
}

/// Hiện file trong trình quản lý file của OS (Finder/Explorer/xdg-open cha).
/// Fire-and-forget: lỗi mở bị bỏ qua, không bao giờ panic UI (#102).
fn reveal_in_file_manager(path: &str) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").args(["-R", path]).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        if let Some(raw_select) = crate::storage_manager::windows_explorer_select_arg(path) {
            let _ = std::process::Command::new("explorer")
                .raw_arg(raw_select)
                .spawn();
        } else if let Some(parent) = std::path::Path::new(path).parent() {
            crate::storage_manager::open_in_file_manager(parent);
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        // Ask the file manager to open the folder with the file selected
        // (`org.freedesktop.FileManager1`, Nautilus/Dolphin/Nemo); fall back to opening the
        // parent folder. Runs on its own thread because `gdbus` is waited on.
        let path = path.to_string();
        let _ = std::thread::Builder::new()
            .name("reveal-file".into())
            .spawn(move || {
                let uri = file_uri(&path);
                let shown = std::process::Command::new("gdbus")
                    .args([
                        "call",
                        "--session",
                        "--dest",
                        "org.freedesktop.FileManager1",
                        "--object-path",
                        "/org/freedesktop/FileManager1",
                        "--method",
                        "org.freedesktop.FileManager1.ShowItems",
                        &format!("['{uri}']"),
                        "",
                    ])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success());
                if !shown {
                    let parent = std::path::Path::new(&path)
                        .parent()
                        .map(|p| p.as_os_str().to_owned())
                        .unwrap_or_else(|| ".".into());
                    let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
                }
            });
    }
}

/// `file://` URI for an absolute path, percent-encoding everything outside the RFC 3986
/// unreserved set (and `'`, which would break the GVariant string literal).
#[cfg_attr(any(target_os = "windows", target_os = "macos"), allow(dead_code))]
fn file_uri(path: &str) -> String {
    let mut out = String::from("file://");
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

// Lightweight Background Session Worker (2-thread Tokio pool, off-UI disk I/O)

// Main eframe::App Implementation

/// Longest wait of a hidden window for its next UI pass.
const HIDDEN_HEARTBEAT: Duration = Duration::from_millis(400);

impl eframe::App for ZaloGuiApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        let time = raw_input.time.unwrap_or(self.ui_clock_secs);
        let scrolling = self
            .scroll_input
            .process(&mut raw_input.events, time, self.settings.scroll_speeds());
        if scrolling {
            ctx.request_repaint();
        }
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Messages and reminders are handled in the UI pass, which eframe skips for a hidden window.
        // The input clock only moves with a UI pass, so an unmoved clock means none follows now.
        let (hidden, time, close_requested) = ctx.input(|i| {
            let viewport = i.viewport();
            (viewport.visible() == Some(false), i.time, viewport.close_requested())
        });
        if !hidden || time > self.ui_clock_secs {
            return;
        }
        // Asking wakes the window again; answering that echo at once would never end.
        if std::mem::take(&mut self.hidden_pass_asked) && !close_requested {
            ctx.request_repaint_after(HIDDEN_HEARTBEAT);
            return;
        }
        #[cfg(windows)]
        let quitting = self.windows_quit_ready;
        #[cfg(not(windows))]
        let quitting = self.allow_quit;
        if close_requested && !quitting {
            // The close event does not outlive this call; the next UI pass decides on it.
            self.close_requested_while_hidden = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        self.hidden_pass_asked = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
    }

    fn ui(&mut self, root: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        let started = crate::ui_perf::start();
        if !self.frame_log.startup_logged() {
            self.log_frame_startup(ctx, frame);
        }
        note_input_modality(ctx);
        self.ui_clock_secs = ctx.input(|i| i.time);
        self.publish_drive_inbox();
        self.finish_drive_setup();
        self.update_frame(root, frame);
        paint_keyboard_focus_ring(ctx, &self.cached_palette);
        if !ctx.will_discard() && !self.is_parked_in_windows_tray() {
            self.color_emoji.paint(ctx);
        }
        let input = crate::ui_perf::FrameInput {
            cpu_usage: frame.info().cpu_usage,
            unstable_dt: ctx.input(|i| i.unstable_dt),
            active: ctx.input(|i| {
                i.smooth_scroll_delta != Vec2::ZERO
                    || i.events.iter().any(|e| matches!(e, egui::Event::MouseWheel { .. }))
                    || i.pointer.is_decidedly_dragging()
            }) || ctx.requested_repaint_last_pass(),
        };
        self.frame_log
            .finish_frame(started, ctx.will_discard(), input);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Write a pending coalesced settings change first: on Windows `on_exit` does not save
        // settings, and the update restart closes without `begin_windows_quit`.
        self.flush_pending_settings();
        self.reset_backup_ui();
        if !self.allow_quit {
            use std::io::Write;
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open("crash.log")
            {
                let _ = writeln!(
                    f,
                    "[{ts}] UNEXPECTED_EXIT: eframe on_exit called while allow_quit=false"
                );
            }
        }
        #[cfg(windows)]
        drop(self.windows_tray.take());
        #[cfg(not(windows))]
        self.settings.save();
        let threads_settled = crate::persist_queue::wait_settled(std::time::Duration::from_secs(3));
        let jobs_flushed = crate::store_jobs::shared().flush(std::time::Duration::from_secs(5));
        if let Some(line) = crate::store_jobs::exit_report(threads_settled, jobs_flushed) {
            crate::logger::log_error("gui::exit", line);
            warn_unsaved_on_exit(crate::store_jobs::EXIT_UNSAVED_TEXT);
        }
        if self.relaunch_on_exit {
            let program = self.updated_program.as_deref();
            if let Err(e) = crate::single_instance::relaunch(program) {
                crate::logger::log_error("gui::relaunch", &e.to_string());
                let restored = program.is_some_and(crate::updater::restore_previous_portable);
                if !(restored && crate::single_instance::relaunch(program).is_ok()) {
                    warn_on_exit("Chưa mở lại được", "Chưa tự mở lại được 1807zalo. Hãy mở lại ứng dụng.");
                }
            }
        }
        std::process::exit(0);
    }
}

/// Tell the user, once the window is gone, that some writes did not land before exit.
fn warn_unsaved_on_exit(text: &str) {
    warn_on_exit(crate::store_jobs::EXIT_UNSAVED_TITLE, text);
}

/// Show `text` after the window is gone. On Windows a modal message box (both UTF-16 buffers
/// are NUL terminated and outlive the call); elsewhere a line on stderr.
fn warn_on_exit(title: &str, text: &str) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING};
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (message, title) = (wide(text), wide(title));
        unsafe {
            MessageBoxW(std::ptr::null_mut(), message.as_ptr(), title.as_ptr(), MB_ICONWARNING);
        }
    }
    #[cfg(not(windows))]
    {
        eprintln!("{title}");
        eprintln!("{text}");
    }
}

/// Hand a thread write to the worker with its ticket (E7/W5); a batch that never reaches the
/// queue is settled at once so exit and switch do not wait for it.
fn submit_persist_batch(batch: crate::persist_queue::PersistBatch) -> bool {
    let tickets = batch.tickets;
    crate::persist_queue::note_submitted(tickets);
    let queued = WORKER_TX.get().is_some_and(|wtx| wtx.send(WorkerCmd::PersistThreads(batch)).is_ok());
    if !queued {
        crate::persist_queue::note_settled(tickets);
    }
    queued
}

impl ZaloGuiApp {
    /// Write the machine line of `ui_slow.log` (GPU, scale, window size, commit) once.
    fn log_frame_startup(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let (renderer, gl_version) = frame
            .gl()
            .map(|gl| crate::ui_perf::gl_strings(gl))
            .unwrap_or_default();
        let window = ctx.content_rect().size();
        self.frame_log.log_startup(&crate::ui_perf::StartupInfo {
            renderer: &renderer,
            gl_version: &gl_version,
            vsync: eframe::NativeOptions::default().glow_options.vsync,
            pixels_per_point: ctx.pixels_per_point(),
            window: [window.x, window.y],
            commit: crate::ui_perf::BUILD_COMMIT,
        });
    }

    fn update_frame(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        self.tick_personal_notes(ctx);
        self.tick_personal_tasks();
        #[cfg(windows)]
        self.update_windows_close(ctx);
        if !self.is_parked_in_windows_tray() {
            self.ensure_windows_frameless_subclass(ctx);
        }
        self.memory_compact_ticks = self.memory_compact_ticks.wrapping_add(1);
        if self.memory_compact_ticks == 16 || self.memory_compact_ticks.is_multiple_of(128) {
            self.compact_session_memory();
            let minimized = ctx.input(|i| i.viewport().minimized == Some(true));
            if self.is_parked_in_windows_tray() || minimized {
                self.release_idle_memory();
            } else if !ctx.input(|i| i.focused) {
                self.shrink_idle_textures(8 * 1024 * 1024);
            }
        }

        #[cfg(not(windows))]
        {
            let quit_now = ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::Q))
                || self.take_tray_quit_request();
            if quit_now {
                self.allow_quit = true;
            }
            let close_requested = ctx.input(|i| i.viewport().close_requested())
                || std::mem::take(&mut self.close_requested_while_hidden);
            if close_requested && !self.allow_quit && self.hides_to_tray() {
                self.try_trigger_lock(ctx);
                self.flush_pending_settings();
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                #[cfg(target_os = "macos")]
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                #[cfg(not(target_os = "macos"))]
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            } else if quit_now || close_requested {
                if !self.flush_all_personal_notes() {
                    self.allow_quit = false;
                    self.relaunch_on_exit = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    return;
                }
                self.allow_quit = true;
                if let Some(tx) = WORKER_TX.get() {
                    let _ = tx.send(WorkerCmd::EndCall);
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        #[cfg(target_os = "linux")]
        if let Some(tray) = self.tray.as_mut() {
            tray.set_unread(self.acct.thread_data.unread_counts.values().sum());
        }
        if !self.app_locked
            && self.app_lock_config.enabled
            && ctx.input(|i| {
                (i.modifiers.ctrl || (cfg!(target_os = "macos") && i.modifiers.command))
                    && !i.modifiers.shift
                    && !i.modifiers.alt
                    && i.key_pressed(Key::L)
            })
        {
            self.try_trigger_lock(ctx);
        }
        if !self.app_locked
            && ctx.input(|i| {
                (i.modifiers.ctrl || i.modifiers.command)
                    && i.modifiers.shift
                    && i.key_pressed(Key::P)
            })
        {
            self.settings_modal_open = true;
            self.settings_tab = SettingsTab::Privacy;
        }
        if self.settings.theme_mode == "system" {
            let os_dark = resolve_dark_mode("system", ctx);
            if os_dark != self.dark_mode {
                self.dark_mode = os_dark;
                self.theme_dirty = true;
            }
        }
        let expected_egui_theme = if self.dark_mode {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        };
        if ctx.theme() != expected_egui_theme
            || ctx.global_style().visuals.dark_mode != self.dark_mode
        {
            self.theme_dirty = true;
        }
        if self.theme_dirty {
            self.refresh_cached_palette();
            self.cached_palette.apply_to_ctx_with_anim(
                ctx,
                self.settings.animations_enabled,
                self.settings.normalized_animation_speed(),
            );
            self.theme_dirty = false;
        }

        let (now_ui, has_user_input) = ctx.input(|i| {
            let active = !i.events.is_empty()
                || i.pointer.any_pressed()
                || i.pointer.any_released()
                || i.pointer.delta() != Vec2::ZERO;
            (i.time, active)
        });
        record_activity_if_input(
            &mut self.app_lock_ui.last_activity_ui_time,
            now_ui,
            has_user_input,
        );

        let started = crate::ui_perf::start();
        self.check_events(ctx);
        self.frame_log.stage("events", started.elapsed());
        let parked = self.is_parked_in_windows_tray();
        if !parked {
            self.drain_pending_texture_uploads(ctx);
        }

        let now_wall = crate::login::unix_now();
        let wall_delta = now_wall.saturating_sub(self.app_lock_ui.last_frame_wall_unix);
        let ui_delta = (now_ui - self.app_lock_ui.last_frame_ui_time).max(0.0);
        self.app_lock_ui.last_frame_wall_unix = now_wall;
        self.app_lock_ui.last_frame_ui_time = now_ui;

        if !self.app_locked && self.app_lock_config.enabled {
            let sleep_jumped = self.app_lock_config.lock_on_sleep
                && wall_delta >= crate::app_lock::SLEEP_JUMP_THRESHOLD_SECS
                && (wall_delta as f64 - ui_delta) >= 30.0;
            let idle_expired = crate::app_lock::is_idle_expired(
                self.app_lock_ui.last_activity_ui_time,
                now_ui,
                self.app_lock_config.idle_timeout_secs,
                is_live_active_call(self.active_call.as_ref()),
            );
            if sleep_jumped || idle_expired {
                self.try_trigger_lock(ctx);
            }
        }

        #[cfg(windows)]
        if parked || self.allow_quit {
            if parked && !self.allow_quit {
                let pal = self.cached_palette;
                self.render_note_reminder_popup(ctx, &pal);
                self.render_note_stickies(ctx, &pal);
            }
            return;
        }

        let scr_check = ctx.content_rect();
        if scr_check.width() < 64.0 || scr_check.height() < 64.0 {
            let pal = self.cached_palette;
            self.render_note_reminder_popup(ctx, &pal);
            if self.acct.thread_data.incoming_popup.is_some() && self.settings.enable_notifications {
                let pal = self.cached_palette;
                self.render_toast_overlay(ctx, &pal);
            }
            return;
        }

        self.ime_just_committed = false;
        ctx.input_mut(|i| {
            let mut ime_commit_in_frame = false;
            let mut ime_space_commit = false;

            #[cfg(target_os = "macos")]
            let space_is_down = {
                #[link(name = "CoreGraphics", kind = "framework")]
                extern "C" {
                    fn CGEventSourceKeyState(state_id: i32, key: u16) -> bool;
                }
                // state_id = 0 (kCGEventSourceStateCombinedSessionState), key = 49 (kVK_Space)
                unsafe { CGEventSourceKeyState(0, 49) }
            };
            #[cfg(not(target_os = "macos"))]
            let space_is_down = false;

            let space_in_events = i.events.iter().any(|e| match e {
                egui::Event::Key {
                    key: Key::Space,
                    pressed: true,
                    ..
                } => true,
                egui::Event::Text(s) if s == " " => true,
                _ => false,
            }) || i.key_down(Key::Space);

            // Check whether Enter, non-space punctuation/navigation, or a mouse click
            // occurred in the same frame so we only auto-append a trailing space when
            // Spacebar triggered the macOS Vietnamese Telex IME commit (#71).
            let enter_pressed = i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key {
                        key: Key::Enter,
                        pressed: true,
                        ..
                    }
                )
            });
            let non_space_trigger = i.events.iter().any(|e| match e {
                egui::Event::Text(s) => s != " ",
                egui::Event::Key {
                    key, pressed: true, ..
                } => !matches!(key, Key::Space | Key::Backspace),
                _ => false,
            });
            let mouse_clicked =
                i.pointer.any_pressed() || i.pointer.any_released() || i.pointer.any_click();
            let space_pressed = space_is_down || space_in_events;
            let mut was_composing = self.ime_active;

            for event in &mut i.events {
                match event {
                    egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                        self.ime_active = !text.is_empty();
                        self.ime_is_cjk = text.chars().any(crate::gui::theme::is_cjk);
                        if !text.is_empty() {
                            was_composing = true;
                        }
                    }
                    egui::Event::Ime(egui::ImeEvent::Commit(ref mut text)) => {
                        let commit_is_cjk = text.chars().any(crate::gui::theme::is_cjk);
                        self.ime_is_cjk = commit_is_cjk;
                        let inferred_macos_space_commit = cfg!(target_os = "macos")
                            && was_composing
                            && !enter_pressed
                            && !non_space_trigger
                            && !mouse_clicked;
                        if (space_pressed || inferred_macos_space_commit)
                            && !text.is_empty()
                            && !commit_is_cjk
                        {
                            if !text.ends_with(' ') {
                                text.push(' ');
                            }
                            ime_space_commit = true;
                        }
                        self.ime_active = false;
                        self.ime_just_committed = true;
                        ime_commit_in_frame = true;
                    }
                    _ => {}
                }
            }

            if ime_space_commit {
                // Prevent duplicate space insertion if winit also forwarded a Space event in the same frame.
                i.events.retain(|e| {
                    !matches!(e, egui::Event::Text(s) if s == " ")
                        && !matches!(
                            e,
                            egui::Event::Key {
                                key: Key::Space,
                                pressed: true,
                                ..
                            }
                        )
                });
            }

            if self.ime_is_cjk && (self.ime_active || ime_commit_in_frame) {
                // Suppress Enter key events during CJK IME composition/commit so pressing Enter
                // to accept an IME candidate does not blur TextEdit or send prematurely (#71).
                i.events.retain(|e| {
                    !matches!(
                        e,
                        egui::Event::Key {
                            key: Key::Enter,
                            ..
                        }
                    )
                });
            }
        });

        // No timer repaint: the worker owns the poll timer and every GuiTx send wakes the UI.

        let pal = self.palette();

        self.handle_frameless_resize(ctx);
        self.render_custom_title_bar(root, &pal);
        if !self.app_locked && self.dev_mode && self.dev_panel_open {
            egui::Panel::bottom("dev_inspector")
                .resizable(true)
                .default_size(250.0)
                .show(root, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong("Trình kiểm tra Dev & Giao thức");
                        ui.separator();
                        ui.selectable_value(
                            &mut self.dev_tab,
                            DevTab::Logs,
                            "Lưu lượng mạng (Logs)",
                        );
                        ui.selectable_value(
                            &mut self.dev_tab,
                            DevTab::Scanner,
                            "Quét lỗi hệ thống (Scanner)",
                        );
                        ui.selectable_value(
                            &mut self.dev_tab,
                            DevTab::CryptoState,
                            "Trạng thái Crypto & Keys",
                        );
                        ui.separator();
                        if ui.button("Làm mới quét").clicked() {
                            self.scanner_findings = logger::scan_logs();
                        }
                        if ui.button("Xóa log").clicked() {
                            logger::clear_entries();
                            self.selected_log = None;
                            self.scanner_findings.clear();
                        }
                    });
                    ui.separator();

                    match self.dev_tab {
                        DevTab::Logs => self.render_dev_logs(ui),
                        DevTab::Scanner => self.render_dev_scanner(ui),
                        DevTab::CryptoState => self.render_dev_crypto(ui),
                    }
                });
        }

        if self.app_locked {
            self.render_lock_screen(root, &pal);
            if self.acct.thread_data.incoming_popup.is_some() && self.settings.enable_notifications {
                self.render_toast_overlay(ctx, &pal);
            }
        } else if !self.is_logged_in {
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(pal.bg_chat_canvas))
                .show(root, |ui| {
                    self.render_login_screen(ui, &pal);
                });
            #[cfg(windows)]
            self.render_toast_overlay(ctx, &pal);
        } else {
            self.mark_active_thread_read_if_focused(ctx);
            self.send_seen_for_active_thread(ctx);
            self.handle_overlay_escape(ctx);
            self.render_app_lock_setup_modal(ctx, &pal);
            self.handle_navigation_shortcuts(ctx);
            self.handle_task_capture_shortcut(ctx);
            self.announce_incoming_message(ctx);
            let started = crate::ui_perf::start();
            self.render_chat_workspace(root, &pal);
            self.frame_log.stage("workspace", started.elapsed());
            self.render_label_manager(ctx, &pal);
            self.render_quick_switch(ctx, &pal);
            self.render_task_capture(ctx, &pal);
            self.render_shortcut_sheet(ctx, &pal);
            self.render_restore_welcome(ctx, &pal);
            self.pending_thread_step = None;
        }
        self.flush_settings_if_due(ctx);

        // Auto-notification modal for new GitHub Releases (works on both Login & Chat screens)
        if !self.app_locked {
            self.render_update_card(ctx, &pal);
            self.render_update_notification_modal(ctx, &pal);
        }

        if !self.is_window_maximized(ctx) {
            let screen = ctx.content_rect();
            ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                Id::unique("window_border_overlay"),
            ))
            .rect_stroke(
                screen.shrink(0.5),
                CornerRadius::ZERO,
                Stroke::new(1.0_f32, pal.border),
                egui::StrokeKind::Inside,
            );
        }
        let touched = drain_frame_touched_textures();
        for k in &touched {
            self.texture_lru.touch(k);
        }
        self.last_frame_textures = touched;
    }
}


impl ZaloGuiApp {
    fn resize_cursor_for(dir: egui::ResizeDirection) -> CursorIcon {
        match dir {
            egui::ResizeDirection::NorthWest | egui::ResizeDirection::SouthEast => {
                CursorIcon::ResizeNwSe
            }
            egui::ResizeDirection::NorthEast | egui::ResizeDirection::SouthWest => {
                CursorIcon::ResizeNeSw
            }
            egui::ResizeDirection::West | egui::ResizeDirection::East => {
                CursorIcon::ResizeHorizontal
            }
            egui::ResizeDirection::North | egui::ResizeDirection::South => {
                CursorIcon::ResizeVertical
            }
        }
    }

    #[cfg(target_os = "windows")]
    fn resolve_windows_hwnd(&mut self) -> usize {
        if !win32_frameless::is_valid_window(self.win_hwnd) {
            self.win_hwnd = win32_frameless::find_window_hwnd();
        }
        self.win_hwnd
    }

    fn ensure_windows_frameless_subclass(&mut self, ctx: &egui::Context) {
        #[cfg(target_os = "windows")]
        {
            let hwnd = self.resolve_windows_hwnd();
            if hwnd != 0 {
                let (newly_subclassed, style_changed) =
                    win32_frameless::install_frameless_subclass(hwnd);
                if newly_subclassed || style_changed {
                    ctx.request_repaint();
                }
            }
        }
        #[cfg(not(target_os = "windows"))]
        let _ = ctx;
    }

    fn is_window_maximized(&self, ctx: &egui::Context) -> bool {
        #[cfg(target_os = "windows")]
        if self.win_maximized {
            return true;
        }
        ctx.input(|i| i.viewport().maximized.unwrap_or(false))
    }

    fn toggle_maximize(&mut self, ctx: &egui::Context) {
        #[cfg(target_os = "windows")]
        {
            let hwnd = self.resolve_windows_hwnd();
            if hwnd != 0 {
                if !self.win_maximized {
                    self.win_restore_rect = win32_frameless::get_window_rect(hwnd);
                    if let Some(work) = win32_frameless::get_monitor_work_area(hwnd) {
                        win32_frameless::set_window_rect(hwnd, work, true);
                        self.win_maximized = true;
                        ctx.request_repaint();
                        return;
                    }
                } else {
                    let target = self.win_restore_rect.take().unwrap_or_else(|| {
                        let ppp = ctx.pixels_per_point().max(1.0);
                        let w = (1000.0 * ppp).round() as i32;
                        let h = (640.0 * ppp).round() as i32;
                        if let Some(work) = win32_frameless::get_monitor_work_area(hwnd) {
                            let left = work.left + (work.width() - w).max(0) / 2;
                            let top = work.top + (work.height() - h).max(0) / 2;
                            WinRect {
                                left,
                                top,
                                right: left + w,
                                bottom: top + h,
                            }
                        } else {
                            WinRect {
                                left: 80,
                                top: 80,
                                right: 80 + w,
                                bottom: 80 + h,
                            }
                        }
                    });
                    win32_frameless::set_window_rect(hwnd, target, true);
                    self.win_maximized = false;
                    ctx.request_repaint();
                    return;
                }
            }
        }
        let is_max = self.is_window_maximized(ctx);
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_max));
    }

    pub(super) fn expand_window_from_narrow(&mut self, ctx: &egui::Context) {
        self.sidebar_collapsed = false;
        #[cfg(target_os = "windows")]
        {
            let hwnd = self.resolve_windows_hwnd();
            if hwnd != 0 {
                if let Some(cur) = win32_frameless::get_window_rect(hwnd) {
                    let ppp = ctx.pixels_per_point().max(1.0);
                    let target_w = (1000.0 * ppp).round() as i32;
                    let target_h = cur.height().max((640.0 * ppp).round() as i32);
                    let mut next = WinRect {
                        left: cur.left,
                        top: cur.top,
                        right: cur.left + target_w.max(cur.width()),
                        bottom: cur.top + target_h,
                    };
                    if let Some(work) = win32_frameless::get_monitor_work_area(hwnd) {
                        if next.right > work.right {
                            let shift = next.right - work.right;
                            next.left = (next.left - shift).max(work.left);
                            next.right = (next.left + target_w.max(cur.width())).min(work.right);
                        }
                        if next.bottom > work.bottom {
                            let shift = next.bottom - work.bottom;
                            next.top = (next.top - shift).max(work.top);
                            next.bottom = (next.top + target_h).min(work.bottom);
                        }
                    }
                    win32_frameless::set_window_rect(hwnd, next, false);
                    ctx.request_repaint();
                    return;
                }
            }
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(1000.0, 680.0)));
        ctx.request_repaint();
    }

    fn restore_before_drag_if_maximized(&mut self, ctx: &egui::Context) {
        #[cfg(target_os = "windows")]
        if self.win_maximized {
            let hwnd = self.resolve_windows_hwnd();
            if hwnd != 0 {
                let ppp = ctx.pixels_per_point().max(1.0);
                let fallback_w = (1000.0 * ppp).round() as i32;
                let fallback_h = (640.0 * ppp).round() as i32;
                let min_w = (480.0 * ppp).round() as i32;
                let min_h = (360.0 * ppp).round() as i32;
                let prev = self.win_restore_rect.take();
                let rw = prev.map_or(fallback_w, |r| r.width()).max(min_w);
                let rh = prev.map_or(fallback_h, |r| r.height()).max(min_h);
                if let (Some((cx, cy)), Some(work)) = (
                    win32_frameless::get_cursor_pos(),
                    win32_frameless::get_monitor_work_area(hwnd),
                ) {
                    let frac =
                        ((cx - work.left) as f32 / work.width().max(1) as f32).clamp(0.05, 0.95);
                    let left = cx - (rw as f32 * frac).round() as i32;
                    let top = (cy - (16.0 * ppp).round() as i32).max(work.top);
                    win32_frameless::set_window_rect(
                        hwnd,
                        WinRect {
                            left,
                            top,
                            right: left + rw,
                            bottom: top + rh,
                        },
                        true,
                    );
                }
                self.win_maximized = false;
            }
        }
        #[cfg(not(target_os = "windows"))]
        let _ = ctx;
    }

    fn handle_frameless_resize(&mut self, ctx: &egui::Context) {
        if self.is_window_maximized(ctx) {
            #[cfg(target_os = "windows")]
            {
                self.win_resize_drag = None;
            }
            return;
        }

        #[cfg(target_os = "windows")]
        if let Some(mut drag) = self.win_resize_drag {
            if ctx.input(|i| i.pointer.primary_down()) {
                ctx.set_cursor_icon(Self::resize_cursor_for(drag.dir));
                let hwnd = self.resolve_windows_hwnd();
                if hwnd != 0 {
                    if let Some((cx, cy)) = win32_frameless::get_cursor_pos() {
                        let ppp = ctx.pixels_per_point().max(1.0);
                        let min_w = (480.0 * ppp).round() as i32;
                        let min_h = (360.0 * ppp).round() as i32;
                        let target = compute_resized_rect(
                            drag.start_rect,
                            drag.dir,
                            cx.saturating_sub(drag.start_cursor_x),
                            cy.saturating_sub(drag.start_cursor_y),
                            min_w,
                            min_h,
                        );
                        if target != drag.last_rect {
                            win32_frameless::set_window_rect(hwnd, target, false);
                            drag.last_rect = target;
                            self.win_resize_drag = Some(drag);
                        }
                    }
                }
                ctx.request_repaint();
                return;
            }
            self.win_resize_drag = None;
        }

        let screen = ctx.content_rect();
        let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
            return;
        };
        // Keep the top-right window control buttons (Close / Max / Min / Theme / Lock)
        // clickable even right up to the top-right corner of the frameless window.
        let reserve_w = title_bar_controls_reserve_width(title_bar_shows_lock_button(
            self.app_locked,
            self.is_logged_in || self.has_saved_credentials_cached,
            self.app_lock_config.enabled,
        ));
        if pos.y < screen.top() + 34.0 && pos.x >= screen.right() - reserve_w {
            return;
        }
        let border = 5.0_f32;
        let corner = 9.0_f32;
        let left = (pos.x - screen.left()).abs() <= border;
        let right = (screen.right() - pos.x).abs() <= border;
        let top = (pos.y - screen.top()).abs() <= border;
        let bottom = (screen.bottom() - pos.y).abs() <= border;

        let left_c = (pos.x - screen.left()).abs() <= corner;
        let right_c = (screen.right() - pos.x).abs() <= corner;
        let top_c = (pos.y - screen.top()).abs() <= corner;
        let bottom_c = (screen.bottom() - pos.y).abs() <= corner;

        let dir = if top_c && left_c && (top || left) {
            Some(egui::ResizeDirection::NorthWest)
        } else if top_c && right_c && (top || right) {
            Some(egui::ResizeDirection::NorthEast)
        } else if bottom_c && left_c && (bottom || left) {
            Some(egui::ResizeDirection::SouthWest)
        } else if bottom_c && right_c && (bottom || right) {
            Some(egui::ResizeDirection::SouthEast)
        } else if left {
            Some(egui::ResizeDirection::West)
        } else if right {
            Some(egui::ResizeDirection::East)
        } else if top {
            Some(egui::ResizeDirection::North)
        } else if bottom {
            Some(egui::ResizeDirection::South)
        } else {
            None
        };

        if let Some(dir) = dir {
            ctx.set_cursor_icon(Self::resize_cursor_for(dir));
            if ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary)) {
                #[cfg(target_os = "windows")]
                {
                    let hwnd = self.resolve_windows_hwnd();
                    if let (Some((cx, cy)), Some(rect)) = (
                        win32_frameless::get_cursor_pos(),
                        win32_frameless::get_window_rect(hwnd),
                    ) {
                        self.win_resize_drag = Some(WinResizeDrag {
                            dir,
                            start_cursor_x: cx,
                            start_cursor_y: cy,
                            start_rect: rect,
                            last_rect: rect,
                        });
                        ctx.request_repaint();
                        return;
                    }
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
            }
        }
    }

    /// Close button of the custom title bar: hide to tray / minimize when configured,
    /// otherwise quit (ending any active call first).
    fn handle_title_bar_close(&mut self, ctx: &egui::Context) {
        #[cfg(windows)]
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            ctx.request_repaint();
        }
        #[cfg(not(windows))]
        if self.hides_to_tray() {
            self.try_trigger_lock(ctx);
            self.flush_pending_settings();
            #[cfg(target_os = "macos")]
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            #[cfg(not(target_os = "macos"))]
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        } else {
            self.allow_quit = true;
            if let Some(tx) = WORKER_TX.get() {
                let _ = tx.send(WorkerCmd::EndCall);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn render_custom_title_bar(&mut self, root: &mut egui::Ui, pal: &ThemePalette) {
        let ctx = &root.ctx().clone();
        let is_maximized = self.is_window_maximized(ctx);
        let mut toggle_max_requested = false;
        let mut drag_started = false;
        #[cfg(target_os = "windows")]
        let resizing_now = self.win_resize_drag.is_some();
        #[cfg(not(target_os = "windows"))]
        let resizing_now = false;
        let total_unread: usize = self.acct.thread_data.unread_counts.values().sum();
        if self.last_synced_icon_unread != Some(total_unread) {
            self.last_synced_icon_unread = Some(total_unread);
            if let Some(icon) = crate::gui::theme::load_app_icon_with_badge(total_unread) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(std::sync::Arc::new(icon))));
            }
        }

        egui::Panel::top("custom_title_bar")
            .exact_size(32.0)
            .frame(
                egui::Frame::new()
                    .fill(pal.bg_app)
                    .inner_margin(Margin {
                        left: 12,
                        right: 0,
                        top: 0,
                        bottom: 0,
                    })
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .stroke_inside(),
            )
            .show(root, |ui| {
                let bar_rect = ui.max_rect();
                let mut buttons_left_x = bar_rect.right();
                let mac_controls = window_controls_on_left();
                let mut drag_left_x = bar_rect.left();

                ui.horizontal_centered(|ui| {
                    if mac_controls {
                        let (lights_rect, [close_hit, min_hit, zoom_hit]) =
                            paint_traffic_lights(ui, self.hides_to_tray());
                        drag_left_x = lights_rect.right();
                        if close_hit {
                            self.handle_title_bar_close(ctx);
                        }
                        if min_hit {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }
                        if zoom_hit {
                            toggle_max_requested = true;
                        }
                        ui.add_space(10.0);
                    }
                    let (logo_rect, _) =
                        ui.allocate_exact_size(Vec2::new(20.0, 20.0), Sense::hover());
                    if let Some(tex) = self.app_logo_small_texture.as_ref().or(self.app_logo_texture.as_ref()) {
                        ui.painter().image(
                            tex.id(),
                            logo_rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    } else {
                        ui.painter()
                            .rect_filled(logo_rect, CornerRadius::same(5), pal.primary);
                    }

                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("1807zalo")
                            .color(pal.text_primary)
                            .role(TextRole::Body)
                            .strong(),
                    );

                    let compact_title_bar = bar_rect.width() < 560.0;
                    if !compact_title_bar {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                .color(pal.text_secondary)
                                .role(TextRole::Label),
                        );
                    }

                    if title_bar_shows_user_name(
                        compact_title_bar,
                        self.is_logged_in,
                        self.app_locked,
                        &self.user_name,
                    ) {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!("·  {}", truncate_chars(&self.user_name, 18)))
                                .color(pal.text_secondary)
                                .role(TextRole::Label),
                        );
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;

                        if !mac_controls {
                            let (close_rect, close_resp) =
                                ui.allocate_exact_size(Vec2::new(46.0, 32.0), Sense::click());
                            if close_resp.hovered() {
                                ui.painter().rect_filled(
                                    close_rect,
                                    CornerRadius::ZERO,
                                    rgb(fixed::WINDOW_CLOSE_HOVER_WIN),
                                );
                            }
                            let close_fg = if close_resp.hovered() {
                                Color32::WHITE
                            } else {
                                pal.text_secondary
                            };
                            let cc = close_rect.center();
                            let d = 4.6_f32;
                            ui.painter().line_segment(
                                [Pos2::new(cc.x - d, cc.y - d), Pos2::new(cc.x + d, cc.y + d)],
                                Stroke::new(1.4_f32, close_fg),
                            );
                            ui.painter().line_segment(
                                [Pos2::new(cc.x + d, cc.y - d), Pos2::new(cc.x - d, cc.y + d)],
                                Stroke::new(1.4_f32, close_fg),
                            );
                            let to_tray = self.hides_to_tray();
                            let close_resp = close_resp.on_hover_text_named(if to_tray {
                                "Ẩn xuống khay hệ thống (thoát: menu icon khay hoặc Ctrl+Q)"
                            } else {
                                "Đóng ứng dụng (Ctrl+Q)"
                            });
                            if close_resp.clicked() {
                                self.handle_title_bar_close(ctx);
                            }

                            let (max_rect, max_resp) =
                                ui.allocate_exact_size(Vec2::new(46.0, 32.0), Sense::click());
                            if max_resp.hovered() {
                                ui.painter()
                                    .rect_filled(max_rect, CornerRadius::ZERO, pal.bg_hover);
                            }
                            let max_fg = if max_resp.hovered() {
                                pal.text_primary
                            } else {
                                pal.text_secondary
                            };
                            let mc = max_rect.center();
                            if is_maximized {
                                let back = Rect::from_center_size(
                                    Pos2::new(mc.x + 1.2, mc.y - 1.2),
                                    Vec2::splat(7.8),
                                );
                                let front = Rect::from_center_size(
                                    Pos2::new(mc.x - 1.2, mc.y + 1.2),
                                    Vec2::splat(7.8),
                                );
                                ui.painter()
                                    .rect_stroke(back, CornerRadius::same(1), Stroke::new(1.25_f32, max_fg), egui::StrokeKind::Middle);
                                ui.painter().rect_filled(
                                    front,
                                    CornerRadius::same(1),
                                    if max_resp.hovered() {
                                        pal.bg_hover
                                    } else {
                                        pal.bg_app
                                    },
                                );
                                ui.painter()
                                    .rect_stroke(front, CornerRadius::same(1), Stroke::new(1.25_f32, max_fg), egui::StrokeKind::Middle);
                            } else {
                                let sq = Rect::from_center_size(mc, Vec2::splat(9.5));
                                ui.painter()
                                    .rect_stroke(sq, CornerRadius::same(1), Stroke::new(1.3_f32, max_fg), egui::StrokeKind::Middle);
                            }
                            if max_resp
                                .on_hover_text_named(if is_maximized {
                                    "Khôi phục kích thước"
                                } else {
                                    "Phóng to toàn màn hình"
                                })
                                .clicked()
                            {
                                toggle_max_requested = true;
                            }

                            let (min_rect, min_resp) =
                                ui.allocate_exact_size(Vec2::new(46.0, 32.0), Sense::click());
                            if min_resp.hovered() {
                                ui.painter()
                                    .rect_filled(min_rect, CornerRadius::ZERO, pal.bg_hover);
                            }
                            let min_fg = if min_resp.hovered() {
                                pal.text_primary
                            } else {
                                pal.text_secondary
                            };
                            let mnc = min_rect.center();
                            ui.painter().line_segment(
                                [Pos2::new(mnc.x - 5.0, mnc.y), Pos2::new(mnc.x + 5.0, mnc.y)],
                                Stroke::new(1.4_f32, min_fg),
                            );
                            if min_resp.on_hover_text_named("Thu nhỏ").clicked() {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                            }

                            let (title_div, _) =
                                ui.allocate_exact_size(Vec2::new(11.0, 32.0), Sense::hover());
                            ui.painter().line_segment(
                                [
                                    Pos2::new(title_div.center().x, title_div.top() + 9.0),
                                    Pos2::new(title_div.center().x, title_div.bottom() - 9.0),
                                ],
                                Stroke::new(1.0_f32, pal.border),
                            );
                        }

                        let (th_rect, th_resp) =
                            ui.allocate_exact_size(Vec2::new(36.0, 32.0), Sense::click());
                        if th_resp.hovered() {
                            ui.painter()
                                .rect_filled(th_rect, CornerRadius::ZERO, pal.bg_hover);
                        }
                        let th_icon = if self.dark_mode {
                            lucide::SUN
                        } else {
                            lucide::MOON
                        };
                        ui.painter().text(
                            th_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            th_icon,
                            icon_font(13.5),
                            if th_resp.hovered() {
                                pal.text_primary
                            } else {
                                pal.text_muted
                            },
                        );
                        if th_resp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text_named("Chuyển đổi giao diện Sáng / Tối")
                            .clicked()
                        {
                            self.dark_mode = !self.dark_mode;
                            self.settings.theme_mode = if self.dark_mode {
                                "dark".to_string()
                            } else {
                                "light".to_string()
                            };
                            self.settings.save();
                            self.theme_dirty = true;
                        }

                        buttons_left_x = th_rect.left();

                        if title_bar_shows_lock_button(
                            self.app_locked,
                            self.is_logged_in || self.has_saved_credentials_cached,
                            self.app_lock_config.enabled,
                        ) {
                            let (lock_rect, lock_resp) =
                                ui.allocate_exact_size(Vec2::new(36.0, 32.0), Sense::click());
                            if lock_resp.hovered() {
                                ui.painter()
                                    .rect_filled(lock_rect, CornerRadius::ZERO, pal.bg_hover);
                            }
                            let (lock_color, lock_tip) = if self.app_lock_config.enabled {
                                (
                                    if lock_resp.hovered() {
                                        pal.primary_hover
                                    } else {
                                        pal.primary
                                    },
                                    if cfg!(target_os = "macos") {
                                        "Khoá ứng dụng (Cmd+L)"
                                    } else {
                                        "Khoá ứng dụng (Ctrl+L)"
                                    },
                                )
                            } else {
                                (
                                    if lock_resp.hovered() {
                                        pal.text_primary
                                    } else {
                                        pal.text_muted
                                    },
                                    "Thiết lập khoá ứng dụng (App Lock)",
                                )
                            };
                            ui.painter().text(
                                lock_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                lucide::LOCK,
                                icon_font(13.5),
                                lock_color,
                            );
                            if lock_resp
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text_named(lock_tip)
                                .clicked()
                            {
                                if self.app_lock_config.enabled {
                                    self.refresh_saved_credentials_cache();
                                    if self.is_logged_in || self.has_saved_credentials_cached {
                                        self.lock_now(ctx);
                                    }
                                } else if self.is_logged_in {
                                    self.open_app_lock_setup_modal(ctx);
                                } else {
                                    self.show_toast("Đăng nhập để thiết lập Khoá ứng dụng");
                                }
                            }
                            buttons_left_x = lock_rect.left();
                        }

                        if !self.app_locked {
                            if let Some(ref upd) = self.update_info {
                                if title_bar_shows_update_pill(
                                    self.app_locked,
                                    upd.has_update,
                                    compact_title_bar,
                                ) {
                                    ui.add_space(6.0);
                                    let badge_txt = if let Some(text) = self.update_flow.pill_text() {
                                        format!("{} {text}", if self.update_flow.is_busy() { lucide::REFRESH } else { lucide::SPARKLES })
                                    } else if self.update_downloading {
                                        let (dl, tot) = self.update_progress.unwrap_or((0, 0));
                                        if tot > 0 {
                                            let pct = ((dl as f64 / tot as f64) * 100.0).clamp(0.0, 100.0);
                                            format!("{} Đang cập nhật {pct:.0}%", lucide::REFRESH)
                                        } else {
                                            format!("{} Đang tải cập nhật…", lucide::REFRESH)
                                        }
                                    } else {
                                        format!("{} Cập nhật mới v{}", lucide::SPARKLES, upd.latest_version)
                                    };
                                    let upd_pill = egui::Button::new(
                                        RichText::new(badge_txt)
                                            .role(TextRole::Label)
                                            .color(pal.primary_fg)
                                            .strong(),
                                    )
                                    .fill(pal.primary)
                                    .corner_radius(CornerRadius::same(5));
                                    let r = ui
                                        .add(upd_pill)
                                        .on_hover_cursor(CursorIcon::PointingHand)
                                        .on_hover_text_named(format!(
                                            "Đã có phiên bản v{} trên GitHub Releases — Bấm để xem chi tiết & cập nhật tự động",
                                            upd.latest_version
                                        ));
                                    buttons_left_x = r.rect.left() - 8.0;
                                    if r.clicked() {
                                        self.open_update_from_pill(ctx);
                                    }
                                }
                            }
                        }

                        if title_bar_shows_saved_history_btn(
                            self.app_locked,
                            self.is_logged_in,
                            !self.acct.thread_data.threads.is_empty(),
                        ) {
                            ui.add_space(8.0);
                            let hist_btn = egui::Button::new(
                                RichText::new("Xem lịch sử đã lưu")
                                    .role(TextRole::Label)
                                    .color(pal.primary_hover)
                                    .strong(),
                            )
                            .fill(pal.soft_tint(pal.primary))
                            .stroke(Stroke::new(1.0_f32, pal.soft_stroke(pal.primary)))
                            .corner_radius(CornerRadius::same(5));
                            let r = ui
                                .add(hist_btn)
                                .on_hover_cursor(CursorIcon::PointingHand);
                            buttons_left_x = r.rect.left() - 8.0;
                            if r.clicked() {
                                self.is_logged_in = true;
                            }
                        }
                    });
                });

                // 3. Interactive drag / double-click region covering everything left of the control buttons
                let drag_rect = Rect::from_min_max(
                    Pos2::new(drag_left_x, bar_rect.min.y),
                    Pos2::new((buttons_left_x - 2.0).max(drag_left_x + 40.0), bar_rect.max.y),
                );
                let drag_resp = ui.interact(
                    drag_rect,
                    Id::unique("custom_title_bar_drag"),
                    Sense::click_and_drag(),
                );
                if !resizing_now && drag_resp.double_clicked() {
                    toggle_max_requested = true;
                } else if !resizing_now && drag_resp.drag_started_by(egui::PointerButton::Primary) {
                    drag_started = true;
                }
            });

        if toggle_max_requested {
            self.toggle_maximize(ctx);
        } else if drag_started {
            self.restore_before_drag_if_maximized(ctx);
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
    }
}

/// Visual lifecycle state of the login QR stage.
/// A background producer (message script) may still send for `origin`.
fn background_send_allowed(origin: &crate::account_manager::AccountStamp) -> bool {
    !worker::SWITCH_IN_PROGRESS.load(std::sync::atomic::Ordering::SeqCst)
        && crate::account_manager::active_stamp() == *origin
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QrVisualState {
    Loading,
    Ready,
    Scanned,
    ExpiredOrFailed,
}

/// Produces an optically blurred, camera-unscannable copy of a QR image using a 3-pass separable box blur.
pub fn blur_qr_color_image(src: &egui::ColorImage) -> egui::ColorImage {
    let w = src.resolution()[0];
    let h = src.resolution()[1];
    if w == 0 || h == 0 || src.pixels().len() != w.saturating_mul(h) {
        return egui::ColorImage::default();
    }
    let radius = ((w.min(h) as f32 * 0.085).round() as usize).max(3).clamp(3, 18);
    let mut buf: Vec<[f32; 3]> = src
        .pixels()
        .iter()
        .map(|c| [c.r() as f32, c.g() as f32, c.b() as f32])
        .collect();
    let mut tmp = vec![[0.0_f32; 3]; buf.len()];
    let r_i = radius as isize;
    let win = (radius * 2 + 1) as f32;

    for _ in 0..3 {
        let w_max = (w - 1) as isize;
        for y in 0..h {
            let row = y * w;
            let mut acc = [0.0_f32; 3];
            for k in -r_i..=r_i {
                let sx = k.max(0).min(w_max) as usize;
                let p = buf[row + sx];
                acc[0] += p[0];
                acc[1] += p[1];
                acc[2] += p[2];
            }
            for x in 0..w {
                tmp[row + x] = [acc[0] / win, acc[1] / win, acc[2] / win];
                let x_i = x as isize;
                let sub_x = (x_i - r_i).max(0).min(w_max) as usize;
                let add_x = (x_i + r_i + 1).max(0).min(w_max) as usize;
                let p_sub = buf[row + sub_x];
                let p_add = buf[row + add_x];
                acc[0] += p_add[0] - p_sub[0];
                acc[1] += p_add[1] - p_sub[1];
                acc[2] += p_add[2] - p_sub[2];
            }
        }

        let h_max = (h - 1) as isize;
        for x in 0..w {
            let mut acc = [0.0_f32; 3];
            for k in -r_i..=r_i {
                let sy = k.max(0).min(h_max) as usize;
                let p = tmp[sy * w + x];
                acc[0] += p[0];
                acc[1] += p[1];
                acc[2] += p[2];
            }
            for y in 0..h {
                buf[y * w + x] = [acc[0] / win, acc[1] / win, acc[2] / win];
                let y_i = y as isize;
                let sub_y = (y_i - r_i).max(0).min(h_max) as usize;
                let add_y = (y_i + r_i + 1).max(0).min(h_max) as usize;
                let p_sub = tmp[sub_y * w + x];
                let p_add = tmp[add_y * w + x];
                acc[0] += p_add[0] - p_sub[0];
                acc[1] += p_add[1] - p_sub[1];
                acc[2] += p_add[2] - p_sub[2];
            }
        }
    }

    let pixels: Vec<Color32> = buf
        .into_iter()
        .map(|p| {
            let r = (p[0] * 0.72 + 248.0 * 0.28).round().max(0.0).clamp(0.0, 255.0) as u8;
            let g = (p[1] * 0.72 + 250.0 * 0.28).round().max(0.0).clamp(0.0, 255.0) as u8;
            let b = (p[2] * 0.72 + 252.0 * 0.28).round().max(0.0).clamp(0.0, 255.0) as u8;
            rgb([r, g, b])
        })
        .collect();
    egui::ColorImage::new([w, h], pixels)
}

/// Classifies a raw QR error into a calm overlay headline, subtitle, and clean detail line.
pub fn format_qr_error_summary(raw: &str) -> (&'static str, &'static str, String) {
    let stripped = raw.trim().trim_start_matches("⚠️").trim();
    let stripped = stripped
        .strip_prefix("Quét QR thất bại hoặc hết hạn:")
        .or_else(|| stripped.strip_prefix("Xác nhận đăng nhập QR thất bại:"))
        .unwrap_or(stripped)
        .trim();
    let detail = if stripped.is_empty() {
        "Mã QR không còn hiệu lực.".to_string()
    } else {
        let mut chars = stripped.chars();
        match chars.next() {
            Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
            None => "Mã QR không còn hiệu lực.".to_string(),
        }
    };
    let lower = detail.to_lowercase();
    if lower.contains("18012") || lower.contains("giới hạn") || lower.contains("quá nhiều") {
        ("Tạm giới hạn tạo mã", "Vui lòng đợi rồi thử lại", detail)
    } else if lower.contains("hết thời gian")
        || lower.contains("hết hạn")
        || lower.contains("hết hiệu lực")
        || lower.contains("timeout")
        || lower.contains("expired")
    {
        ("Mã QR đã hết hạn", "Tải mã mới để tiếp tục quét", detail)
    } else {
        ("Không thể quét mã QR", "Tải mã mới để thử lại", detail)
    }
}

/// Formats remaining QR validity seconds as `MM:SS`.
pub fn format_qr_remaining(secs: u64) -> String {
    let mins = secs / 60;
    let rem = secs % 60;
    format!("{mins:02}:{rem:02}")
}

/// Pure layout geometry for the login screen across desktop 2-column and narrow 1-column widths.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoginLayoutMetrics {
    pub two_column: bool,
    pub shell_w: f32,
    pub left_w: f32,
    pub right_w: f32,
    pub pane_pad_x: f32,
    pub pane_pad_y: f32,
    pub qr_img_side: f32,
    pub qr_box_side: f32,
    pub top_pad: f32,
}

/// Computes responsive geometry for the login split shell without unchecked dynamic clamps.
pub fn compute_login_layout(avail_w: f32, avail_h: f32) -> LoginLayoutMetrics {
    let w = if avail_w.is_finite() && avail_w > 0.0 {
        avail_w
    } else {
        480.0
    };
    let h = if avail_h.is_finite() && avail_h > 0.0 {
        avail_h
    } else {
        360.0
    };
    let two_column = w >= 740.0;
    if two_column {
        let max_shell = (w - 48.0).max(320.0);
        let shell_w = max_shell.min(820.0).max(660.0_f32.min(max_shell));
        let left_w = (shell_w * 0.45).round().max(260.0);
        let right_w = (shell_w - left_w - 1.0).max(280.0);
        let pane_pad_x = if shell_w < 740.0 { 22.0 } else { 28.0 };
        let pane_pad_y = 26.0;
        let right_inner_w = (right_w - pane_pad_x * 2.0).max(180.0);
        let qr_box_side = (right_inner_w - 16.0).min(244.0).clamp(176.0, 244.0);
        let qr_img_side = (qr_box_side - 24.0).max(152.0);
        let top_pad = ((h - 470.0) * 0.42).max(18.0);
        LoginLayoutMetrics {
            two_column: true,
            shell_w,
            left_w,
            right_w,
            pane_pad_x,
            pane_pad_y,
            qr_img_side,
            qr_box_side,
            top_pad,
        }
    } else {
        let outer_margin = if w < 420.0 { 16.0 } else { 32.0 };
        let max_shell = (w - outer_margin).max(180.0);
        let shell_w = max_shell.min(420.0);
        let pane_pad_x = if shell_w < 340.0 { 16.0 } else { 24.0 };
        let pane_pad_y = 20.0;
        let inner_w = (shell_w - pane_pad_x * 2.0).max(140.0);
        let qr_box_side = (inner_w - 8.0).min(244.0).clamp(140.0, 244.0);
        let qr_img_side = (qr_box_side - 24.0).max(116.0);
        let top_pad = ((h - 520.0) * 0.30).max(14.0);
        LoginLayoutMetrics {
            two_column: false,
            shell_w,
            left_w: shell_w,
            right_w: shell_w,
            pane_pad_x,
            pane_pad_y,
            qr_img_side,
            qr_box_side,
            top_pad,
        }
    }
}

impl ZaloGuiApp {
    fn render_login_screen(&mut self, ui: &mut egui::Ui, pal: &ThemePalette) {
        let saved = self.saved_accounts_for_frame(ui.ctx());
        let adding_account = self.pending_add_account_uin.is_some();
        egui::ScrollArea::vertical()
            .id_salt("login_screen_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let avail_w = ui.available_width();
                let avail_h = ui.available_height();
                let metrics = compute_login_layout(avail_w, avail_h);
                let side_pad = ((avail_w - metrics.shell_w) * 0.5).max(0.0);
                let base_spacing_x = ui.spacing().item_spacing.x;

                ui.add_space(metrics.top_pad);
                if metrics.two_column {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(side_pad);

                        let left_bg_idx = ui.painter().add(egui::Shape::Noop);
                        let right_bg_idx = ui.painter().add(egui::Shape::Noop);
                        let split_resp = ui
                            .allocate_ui_with_layout(
                                Vec2::new(metrics.shell_w, 0.0),
                                Layout::left_to_right(Align::Min),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 0.0;
                                    ui.allocate_ui_with_layout(
                                        Vec2::new(metrics.left_w, 0.0),
                                        Layout::top_down(Align::Min),
                                        |ui| {
                                            egui::Frame::new()
                                                .inner_margin(Margin::from(Vec2::new(metrics.pane_pad_x, metrics.pane_pad_y)))
                                                .show(ui, |ui| {
                                                    ui.spacing_mut().item_spacing.x = base_spacing_x;
                                                    let left_inner_w =
                                                        (metrics.left_w - metrics.pane_pad_x * 2.0)
                                                            .max(160.0);
                                                    ui.set_width(left_inner_w);
                                                    self.render_login_brand_pane(
                                                        ui,
                                                        pal,
                                                        &saved,
                                                        adding_account,
                                                        left_inner_w,
                                                    );
                                                });
                                        },
                                    );
                                    ui.add_space(1.0);
                                    ui.allocate_ui_with_layout(
                                        Vec2::new(metrics.right_w, 0.0),
                                        Layout::top_down(Align::Min),
                                        |ui| {
                                            egui::Frame::new()
                                                .inner_margin(Margin::from(Vec2::new(metrics.pane_pad_x, metrics.pane_pad_y)))
                                                .show(ui, |ui| {
                                                    ui.spacing_mut().item_spacing.x = base_spacing_x;
                                                    let right_inner_w = (metrics.right_w
                                                        - metrics.pane_pad_x * 2.0)
                                                        .max(180.0);
                                                    ui.set_width(right_inner_w);
                                                    self.render_login_auth_pane(
                                                        ui,
                                                        pal,
                                                        metrics,
                                                        right_inner_w,
                                                    );
                                                });
                                        },
                                    );
                                },
                            )
                            .response;

                        let outer_rect = split_resp.rect;
                        let split_x = (outer_rect.left() + metrics.left_w).round();
                        let left_rect = Rect::from_min_max(
                            outer_rect.min,
                            Pos2::new(split_x, outer_rect.bottom()),
                        );
                        let right_rect = Rect::from_min_max(
                            Pos2::new(split_x, outer_rect.top()),
                            outer_rect.max,
                        );
                        ui.painter().set(
                            left_bg_idx,
                            egui::Shape::rect_filled(
                                left_rect,
                                CornerRadius {
                                    nw: 12,
                                    sw: 12,
                                    ne: 0,
                                    se: 0,
                                },
                                pal.bg_sidebar,
                            ),
                        );
                        ui.painter().set(
                            right_bg_idx,
                            egui::Shape::rect_filled(
                                right_rect,
                                CornerRadius {
                                    nw: 0,
                                    sw: 0,
                                    ne: 12,
                                    se: 12,
                                },
                                pal.bg_elevated,
                            ),
                        );
                        ui.painter().line_segment(
                            [
                                Pos2::new(split_x, outer_rect.top() + 1.0),
                                Pos2::new(split_x, outer_rect.bottom() - 1.0),
                            ],
                            Stroke::new(1.0_f32, pal.border),
                        );
                        ui.painter().rect_stroke(
                            outer_rect,
                            CornerRadius::same(12),
                            Stroke::new(1.0_f32, pal.border),
                            egui::StrokeKind::Inside,
                        );
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(side_pad);

                        egui::Frame::new()
                            .fill(pal.bg_elevated)
                            .corner_radius(CornerRadius::same(12))
                            .stroke(Stroke::new(1.0_f32, pal.border))
                            .inner_margin(Margin::from(Vec2::new(metrics.pane_pad_x, metrics.pane_pad_y)))
                            .stroke_inside()
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = base_spacing_x;
                                let inner_w =
                                    (metrics.shell_w - metrics.pane_pad_x * 2.0).max(140.0);
                                ui.set_width(inner_w);
                                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                    ui.horizontal(|ui| {
                                        if let Some(tex) = &self.app_logo_texture {
                                            ui.image((tex.id(), Vec2::new(36.0, 36.0)));
                                            ui.add_space(10.0);
                                        }
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new(if adding_account {
                                                    "Thêm tài khoản Zalo"
                                                } else {
                                                    "1807zalo"
                                                })
                                                .font(role_font_weighted(TextRole::Heading, Weight::SemiBold))
                                                .color(pal.text_primary),
                                            );
                                            ui.label(
                                                RichText::new(if adding_account {
                                                    "Tài khoản hiện tại vẫn được giữ nguyên"
                                                } else {
                                                    "Nhẹ, bảo mật và đồng bộ thời gian thực"
                                                })
                                                .role(TextRole::Label)
                                                .color(pal.text_secondary),
                                            );
                                        });
                                    });
                                    ui.add_space(12.0);
                                    let (div_rect, _) = ui.allocate_exact_size(
                                        Vec2::new(inner_w, 1.0),
                                        Sense::hover(),
                                    );
                                    ui.painter().line_segment(
                                        [
                                            Pos2::new(div_rect.left(), div_rect.center().y),
                                            Pos2::new(div_rect.right(), div_rect.center().y),
                                        ],
                                        Stroke::new(1.0_f32, pal.border),
                                    );
                                    ui.add_space(14.0);

                                    self.render_login_auth_pane(ui, pal, metrics, inner_w);

                                    if adding_account {
                                        ui.add_space(14.0);
                                        self.render_login_add_account_exit_button(ui, pal, inner_w);
                                    }

                                    if !saved.is_empty() {
                                        ui.add_space(14.0);
                                        let (saved_div_rect, _) = ui.allocate_exact_size(
                                            Vec2::new(inner_w, 1.0),
                                            Sense::hover(),
                                        );
                                        ui.painter().line_segment(
                                            [
                                                Pos2::new(
                                                    saved_div_rect.left(),
                                                    saved_div_rect.center().y,
                                                ),
                                                Pos2::new(
                                                    saved_div_rect.right(),
                                                    saved_div_rect.center().y,
                                                ),
                                            ],
                                            Stroke::new(1.0_f32, pal.border),
                                        );
                                        ui.add_space(12.0);
                                        self.render_saved_accounts_on_login(
                                            ui, pal, &saved, inner_w, true,
                                        );
                                    }
                                });
                            });
                    });
                }

                ui.add_space(24.0);
            });
    }

    fn render_login_brand_pane(
        &mut self,
        ui: &mut egui::Ui,
        pal: &ThemePalette,
        saved: &[crate::account_manager::AccountProfile],
        adding_account: bool,
        inner_w: f32,
    ) {
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            let pane_top = ui.cursor().top();
            ui.horizontal(|ui| {
                if let Some(tex) = &self.app_logo_texture {
                    ui.image((tex.id(), Vec2::new(44.0, 44.0)));
                    ui.add_space(10.0);
                }
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("1807zalo")
                            .font(role_font_weighted(TextRole::Title, Weight::SemiBold))
                            .color(pal.text_primary),
                    );
                    ui.label(
                        RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                            .role(TextRole::Caption)
                            .color(pal.text_muted),
                    );
                });
            });

            ui.add_space(18.0);
            ui.label(
                RichText::new(if adding_account {
                    "Thêm tài khoản Zalo"
                } else {
                    "Đăng nhập"
                })
                .font(role_font_weighted(TextRole::Heading, Weight::SemiBold))
                .color(pal.text_primary),
            );
            ui.add_space(5.0);
            ui.add(
                egui::Label::new(
                    RichText::new(if adding_account {
                        "Tài khoản hiện tại vẫn được giữ nguyên phiên hoạt động."
                    } else {
                        "Nhẹ, bảo mật và đồng bộ tin nhắn thời gian thực."
                    })
                    .role(TextRole::Body)
                    .color(pal.text_secondary),
                )
                .wrap(),
            );

            ui.add_space(16.0);
            let (div_rect, _) = ui.allocate_exact_size(Vec2::new(inner_w, 1.0), Sense::hover());
            ui.painter().line_segment(
                [
                    Pos2::new(div_rect.left(), div_rect.center().y),
                    Pos2::new(div_rect.right(), div_rect.center().y),
                ],
                Stroke::new(1.0_f32, pal.border),
            );
            ui.add_space(16.0);

            if !saved.is_empty() {
                self.render_saved_accounts_on_login(ui, pal, saved, inner_w, true);
            } else {
                self.render_login_quick_guide(ui, pal, inner_w);
            }

            if adding_account {
                ui.add_space(16.0);
                self.render_login_add_account_exit_button(ui, pal, inner_w);
            }

            let used_h = (ui.cursor().top() - pane_top).max(0.0);
            ui.add_space((336.0 - used_h).max(18.0));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(lucide::LOCK)
                        .icon_size(11.5)
                        .color(pal.text_muted),
                );
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        RichText::new("Phiên đăng nhập lưu riêng trên thiết bị này")
                            .role(TextRole::Caption)
                            .color(pal.text_muted),
                    )
                    .wrap(),
                );
            });
        });
    }

    fn render_login_quick_guide(&self, ui: &mut egui::Ui, pal: &ThemePalette, inner_w: f32) {
        let heading = match self.login_tab {
            LoginTab::QrCode => "Cách đăng nhập nhanh",
            LoginTab::Password => "Bảo mật phiên cục bộ",
        };
        ui.label(
            RichText::new(heading)
                .font(role_font_weighted(TextRole::Label, Weight::SemiBold))
                .color(pal.text_primary),
        );
        ui.add_space(10.0);

        let items: [(&str, &str); 3] = match self.login_tab {
            LoginTab::QrCode => [
                ("1", "Mở ứng dụng Zalo trên điện thoại."),
                ("2", "Chọn biểu tượng quét mã QR ở thanh tìm kiếm."),
                ("3", "Hướng camera vào mã QR bên phải và xác nhận."),
            ],
            LoginTab::Password => [
                (
                    lucide::SHIELD_CHECK,
                    "Khóa phiên lưu mã hóa cục bộ trên máy này.",
                ),
                (
                    lucide::CLOUD,
                    "Đồng bộ tin nhắn, media và nhóm thời gian thực.",
                ),
                (
                    lucide::LOCK,
                    "Mật khẩu chỉ gửi xác thực, không lưu dạng văn bản.",
                ),
            ],
        };

        for (idx, (badge, text)) in items.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.set_width(inner_w);
                let (badge_rect, _) =
                    ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                ui.painter().rect_filled(
                    badge_rect,
                    CornerRadius::same(6),
                    pal.bg_elevated,
                );
                ui.painter().rect_stroke(
                    badge_rect,
                    CornerRadius::same(6),
                    Stroke::new(1.0_f32, pal.border),
                    egui::StrokeKind::Inside,
                );
                ui.painter().text(
                    badge_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    *badge,
                    FontId::new(
                        if self.login_tab == LoginTab::QrCode {
                            11.5
                        } else {
                            12.5
                        },
                        crate::gui::theme::font_family_semibold(),
                    ),
                    pal.text_secondary,
                );
                ui.add_space(8.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(*text)
                            .role(TextRole::Label)
                            .color(pal.text_secondary),
                    )
                    .wrap(),
                );
            });
            if idx + 1 < items.len() {
                ui.add_space(9.0);
            }
        }
    }

    fn render_login_add_account_exit_button(
        &mut self,
        ui: &mut egui::Ui,
        pal: &ThemePalette,
        width: f32,
    ) {
        let back = egui::Button::new(
            RichText::new(format!(
                "{}  Quay lại tài khoản hiện tại",
                lucide::CHEVRON_LEFT
            ))
            .role(TextRole::Label)
            .color(pal.text_primary),
        )
        .fill(pal.bg_elevated)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(CornerRadius::same(8))
        .min_size(Vec2::new(width.max(140.0), 34.0));
        if ui
            .add(back)
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text_named("Thoát thêm tài khoản và quay lại phiên đang dùng")
            .clicked()
        {
            self.exit_add_account();
        }
    }

    fn render_login_auth_pane(
        &mut self,
        ui: &mut egui::Ui,
        pal: &ThemePalette,
        metrics: LoginLayoutMetrics,
        inner_w: f32,
    ) {
        egui::Frame::new()
            .fill(pal.bg_input_track)
            .corner_radius(CornerRadius::same(11))
            .inner_margin(Margin::same(4))
            .show(ui, |ui| {
                let slide_t = self.anim_bool(
                    ui.ctx(),
                    Id::unique("login_tab_slide"),
                    self.login_tab == LoginTab::Password,
                    0.16,
                );
                let track_w = (inner_w - 8.0).max(120.0);
                let tab_w = ((track_w - 4.0) / 2.0).max(60.0);
                let (track_rect, _) =
                    ui.allocate_exact_size(Vec2::new(track_w, 34.0), Sense::hover());
                let left_rect =
                    Rect::from_min_size(track_rect.min, Vec2::new(tab_w, 34.0));
                let right_rect = Rect::from_min_size(
                    Pos2::new(track_rect.right() - tab_w, track_rect.top()),
                    Vec2::new(tab_w, 34.0),
                );
                let pill_x = egui::lerp(left_rect.left()..=right_rect.left(), slide_t);
                let pill_rect =
                    Rect::from_min_size(Pos2::new(pill_x, track_rect.top()), Vec2::new(tab_w, 34.0));
                ui.painter()
                    .rect_filled(pill_rect, CornerRadius::same(8), pal.primary);

                for (rect, tab, title) in [
                    (left_rect, LoginTab::QrCode, "Quét mã QR"),
                    (right_rect, LoginTab::Password, "Số điện thoại"),
                ] {
                    let resp = ui.interact(
                        rect,
                        Id::unique(("login_tab_btn", title)),
                        Sense::click(),
                    );
                    let active = self.login_tab == tab;
                    let label_col = if active {
                        pal.primary_fg
                    } else if resp.hovered() {
                        pal.text_primary
                    } else {
                        pal.text_secondary
                    };
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        title,
                        role_font_weighted(TextRole::Body, Weight::SemiBold),
                        label_col,
                    );
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        self.login_tab = tab;
                    }
                }
            });

        ui.add_space(18.0);

        match self.login_tab {
            LoginTab::QrCode => {
                let mut remaining_secs: Option<u64> = None;
                if self.qr_state == QrVisualState::Ready {
                    if let Some(expires_at) = self.qr_expires_at_ui_time {
                        let rem = expires_at - ui.input(|i| i.time);
                        if rem <= 0.0 {
                            self.qr_state = QrVisualState::ExpiredOrFailed;
                            self.qr_expires_at_ui_time = None;
                            self.qr_status = format!(
                                "hết thời gian chờ quét QR ({}s)",
                                self.qr_timeout_secs
                            );
                        } else {
                            remaining_secs = Some(rem.ceil() as u64);
                            ui.ctx().request_repaint_after(Duration::from_secs(1));
                        }
                    }
                }

                let mut request_new_qr = false;
                ui.vertical_centered(|ui| {
                    match self.qr_state {
                        QrVisualState::Ready if self.qr_texture.is_some() => {
                            if let Some(tex) = &self.qr_texture {
                                egui::Frame::new()
                                    .fill(Color32::WHITE)
                                    .corner_radius(CornerRadius::same(12))
                                    .stroke(Stroke::new(1.0_f32, pal.border))
                                    .inner_margin(Margin::same(12))
                                    .stroke_inside()
                                    .show(ui, |ui| {
                                        ui.image((tex.id(), Vec2::splat(metrics.qr_img_side)));
                                    });
                            }

                            ui.add_space(12.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&self.qr_status)
                                        .color(pal.text_secondary)
                                        .role(TextRole::Label),
                                )
                                .wrap(),
                            );
                            if let Some(rem) = remaining_secs {
                                ui.add_space(4.0);
                                let label_col = if rem <= 20 {
                                    pal.danger_text
                                } else {
                                    pal.text_muted
                                };
                                ui.label(
                                    RichText::new(format!(
                                        "{}  Hiệu lực còn {}",
                                        lucide::CLOCK,
                                        format_qr_remaining(rem)
                                    ))
                                    .role(TextRole::Label)
                                    .color(label_col),
                                );
                            }
                            ui.add_space(12.0);
                            let refresh_btn = egui::Button::new(
                                RichText::new(format!("{}  Làm mới mã QR", lucide::REFRESH))
                                    .role(TextRole::Body)
                                    .color(pal.text_primary),
                            )
                            .fill(pal.bg_input)
                            .stroke(Stroke::new(1.0_f32, pal.border))
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(inner_w.min(220.0), 36.0));
                            if ui
                                .add_enabled(!self.login_in_progress, refresh_btn)
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                request_new_qr = true;
                            }
                        }
                        QrVisualState::ExpiredOrFailed => {
                            let (qr_box_rect, _) = ui.allocate_exact_size(
                                Vec2::splat(metrics.qr_box_side),
                                Sense::hover(),
                            );
                            if let Some(blur_tex) = &self.qr_blurred_texture {
                                ui.painter().rect_filled(
                                    qr_box_rect,
                                    CornerRadius::same(12),
                                    Color32::WHITE,
                                );
                                ui.painter().image(
                                    blur_tex.id(),
                                    qr_box_rect.shrink(12.0),
                                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                                
                                ui.painter().rect_filled(
                                    qr_box_rect,
                                    CornerRadius::same(12),
                                    with_alpha(pal.bg_elevated, if pal.is_dark { 172 } else { 190 }),
                                );
                            } else {
                                ui.painter().rect_filled(
                                    qr_box_rect,
                                    CornerRadius::same(12),
                                    pal.bg_input_track,
                                );
                            }
                            ui.painter().rect_stroke(
                                qr_box_rect,
                                CornerRadius::same(12),
                                Stroke::new(1.0_f32, pal.border),
                                egui::StrokeKind::Inside,
                            );

                            let (overlay_title, overlay_sub, clean_detail) =
                                format_qr_error_summary(&self.qr_status);
                            ui.scope_builder(
                                egui::UiBuilder::new().max_rect(qr_box_rect),
                                |ui| {
                                    ui.add_space(((metrics.qr_box_side - 124.0) * 0.5).max(12.0));
                                    let card_w =
                                        (metrics.qr_box_side - 36.0).min(196.0).clamp(148.0, 196.0);
                                    let card_inner_w = (card_w - 28.0).max(120.0);
                                    let card_side_pad =
                                        ((qr_box_rect.width() - card_w) * 0.5).max(8.0);
                                    let base_spacing_x = ui.spacing().item_spacing.x;
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 0.0;
                                        ui.add_space(card_side_pad);
                                        egui::Frame::new()
                                            .fill(pal.bg_elevated)
                                            .corner_radius(CornerRadius::same(12))
                                            .stroke(Stroke::new(1.0_f32, pal.border))
                                            .inner_margin(Margin::symmetric(14, 12))
                                            .stroke_inside()
                                            .show(ui, |ui| {
                                                ui.spacing_mut().item_spacing.x = base_spacing_x;
                                                ui.set_width(card_inner_w);
                                                ui.vertical_centered(|ui| {
                                                    ui.label(
                                                        RichText::new(overlay_title)
                                                            .font(role_font_weighted(TextRole::Body, Weight::SemiBold))
                                                            .color(pal.text_primary),
                                                    );
                                                    ui.add_space(3.0);
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(overlay_sub)
                                                                .role(TextRole::Label)
                                                                .color(pal.text_secondary),
                                                        )
                                                        .wrap(),
                                                    );
                                                    ui.add_space(10.0);
                                                    let retry_btn = egui::Button::new(
                                                        RichText::new(format!(
                                                            "{}  Tải mã mới",
                                                            lucide::REFRESH
                                                        ))
                                                        .role(TextRole::Label)
                                                        .color(pal.primary_fg)
                                                        .strong(),
                                                    )
                                                    .fill(pal.primary)
                                                    .corner_radius(CornerRadius::same(8))
                                                    .min_size(Vec2::new(card_inner_w, 34.0));
                                                    if ui
                                                        .add_enabled(
                                                            !self.login_in_progress,
                                                            retry_btn,
                                                        )
                                                        .on_hover_cursor(CursorIcon::PointingHand)
                                                        .clicked()
                                                    {
                                                        request_new_qr = true;
                                                    }
                                                });
                                            });
                                    });
                                },
                            );

                            ui.add_space(12.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(clean_detail)
                                        .color(pal.danger_text)
                                        .role(TextRole::Label),
                                )
                                .wrap(),
                            );
                        }
                        QrVisualState::Scanned => {
                            let (qr_box_rect, _) = ui.allocate_exact_size(
                                Vec2::splat(metrics.qr_box_side),
                                Sense::hover(),
                            );
                            if let Some(blur_tex) = &self.qr_blurred_texture {
                                ui.painter().rect_filled(
                                    qr_box_rect,
                                    CornerRadius::same(12),
                                    Color32::WHITE,
                                );
                                ui.painter().image(
                                    blur_tex.id(),
                                    qr_box_rect.shrink(12.0),
                                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                                
                                ui.painter().rect_filled(
                                    qr_box_rect,
                                    CornerRadius::same(12),
                                    with_alpha(pal.bg_elevated, if pal.is_dark { 172 } else { 190 }),
                                );
                            } else {
                                ui.painter().rect_filled(
                                    qr_box_rect,
                                    CornerRadius::same(12),
                                    pal.bg_input_track,
                                );
                            }
                            ui.painter().rect_stroke(
                                qr_box_rect,
                                CornerRadius::same(12),
                                Stroke::new(1.0_f32, pal.border),
                                egui::StrokeKind::Inside,
                            );

                            ui.scope_builder(
                                egui::UiBuilder::new().max_rect(qr_box_rect),
                                |ui| {
                                    ui.add_space(((metrics.qr_box_side - 118.0) * 0.5).max(12.0));
                                    let card_w =
                                        (metrics.qr_box_side - 36.0).min(196.0).clamp(148.0, 196.0);
                                    let card_inner_w = (card_w - 28.0).max(120.0);
                                    let card_side_pad =
                                        ((qr_box_rect.width() - card_w) * 0.5).max(8.0);
                                    let base_spacing_x = ui.spacing().item_spacing.x;
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 0.0;
                                        ui.add_space(card_side_pad);
                                        egui::Frame::new()
                                            .fill(pal.bg_elevated)
                                            .corner_radius(CornerRadius::same(12))
                                            .stroke(Stroke::new(1.0_f32, pal.border))
                                            .inner_margin(Margin::symmetric(14, 12))
                                            .stroke_inside()
                                            .show(ui, |ui| {
                                                ui.spacing_mut().item_spacing.x = base_spacing_x;
                                                ui.set_width(card_inner_w);
                                                ui.vertical_centered(|ui| {
                                                    let (badge_rect, _) = ui.allocate_exact_size(
                                                        Vec2::splat(28.0),
                                                        Sense::hover(),
                                                    );
                                                    ui.painter().circle_filled(
                                                        badge_rect.center(),
                                                        14.0,
                                                        pal.accent_online,
                                                    );
                                                    ui.painter().text(
                                                        badge_rect.center(),
                                                        egui::Align2::CENTER_CENTER,
                                                        lucide::CHECK,
                                                        icon_font(14.0),
                                                        pal.primary_fg,
                                                    );
                                                    ui.add_space(6.0);
                                                    ui.label(
                                                        RichText::new("Đã quét mã QR")
                                                            .font(role_font_weighted(TextRole::Body, Weight::SemiBold))
                                                            .color(pal.text_primary),
                                                    );
                                                    ui.add_space(3.0);
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(format!(
                                                                "Bấm Đăng nhập trên điện thoại ({})",
                                                                self.qr_scanned_name
                                                            ))
                                                            .role(TextRole::Label)
                                                            .color(pal.text_secondary),
                                                        )
                                                        .wrap(),
                                                    );
                                                });
                                            });
                                    });
                                },
                            );

                            ui.add_space(12.0);
                            let other_btn = egui::Button::new(
                                RichText::new(format!("{}  Dùng mã QR khác", lucide::REFRESH))
                                    .role(TextRole::Body)
                                    .color(pal.text_primary),
                            )
                            .fill(pal.bg_input)
                            .stroke(Stroke::new(1.0_f32, pal.border))
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(inner_w.min(220.0), 34.0));
                            if ui
                                .add_enabled(!self.login_in_progress, other_btn)
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                request_new_qr = true;
                            }
                        }
                        QrVisualState::Loading | QrVisualState::Ready => {
                            let (rect, _) = ui.allocate_exact_size(
                                Vec2::splat(metrics.qr_box_side),
                                Sense::hover(),
                            );
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::same(12),
                                pal.bg_input_track,
                            );
                            ui.painter().rect_stroke(
                                rect,
                                CornerRadius::same(12),
                                Stroke::new(1.0_f32, pal.border),
                                egui::StrokeKind::Inside,
                            );
                            draw_icon_refresh(
                                ui.painter(),
                                rect.center() - Vec2::new(0.0, 14.0),
                                18.0,
                                pal.text_muted,
                            );
                            ui.painter().text(
                                rect.center() + Vec2::new(0.0, 12.0),
                                egui::Align2::CENTER_CENTER,
                                "Đang tạo mã QR…",
                                role_font(TextRole::Body),
                                pal.text_secondary,
                            );

                            ui.add_space(12.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&self.qr_status)
                                        .color(pal.text_secondary)
                                        .role(TextRole::Label),
                                )
                                .wrap(),
                            );
                        }
                    }

                    if request_new_qr && !self.login_in_progress {
                        self.login_in_progress = true;
                        self.reset_qr_loading("Đang xin mã QR mới…");
                        if let Some(tx) = WORKER_TX.get() {
                            crate::login_attempt::ATTEMPTS.invalidate_discarding_installed();
                            let _ = tx.send(WorkerCmd::RequestQr);
                        }
                    }
                });
            }
            LoginTab::Password => {
                let phone_id = Id::unique("login_phone_input");
                let pass_id = Id::unique("login_password_input");
                let phone_focused = ui.memory(|m| m.has_focus(phone_id));
                let pass_focused = ui.memory(|m| m.has_focus(pass_id));
                let mut submit_requested = false;

                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.label(
                        RichText::new("Số điện thoại")
                            .font(role_font_weighted(TextRole::Label, Weight::SemiBold))
                            .color(pal.text_secondary),
                    );
                    ui.add_space(4.0);
                    crate::gui::theme::styled_input_frame(pal, phone_focused).show(ui, |ui| {
                        ui.add_sized(
                            [ui.available_width(), 22.0],
                            egui::TextEdit::singleline(&mut self.phone_input)
                                .id(phone_id)
                                .frame(PLAIN_TEXT_FRAME)
                                .hint_text("Ví dụ: 0912345678"),
                        );
                    });
                    ui.add_space(12.0);

                    ui.label(
                        RichText::new("Mật khẩu")
                            .font(role_font_weighted(TextRole::Label, Weight::SemiBold))
                            .color(pal.text_secondary),
                    );
                    ui.add_space(4.0);
                    let pass_resp =
                        crate::gui::theme::styled_input_frame(pal, pass_focused)
                            .show(ui, |ui| {
                                ui.add_sized(
                                    [ui.available_width(), 22.0],
                                    egui::TextEdit::singleline(&mut self.password_input)
                                        .id(pass_id)
                                        .frame(PLAIN_TEXT_FRAME)
                                        .password(true)
                                        .hint_text("Nhập mật khẩu Zalo"),
                                )
                            })
                            .inner;
                    if pass_resp.lost_focus()
                        && ui.input(|i| i.key_pressed(Key::Enter))
                        && !self.login_in_progress
                        && !self.phone_input.trim().is_empty()
                    {
                        submit_requested = true;
                    }
                    ui.add_space(14.0);

                    if !self.login_status_msg.is_empty() {
                        let (fill, stroke, text_col) = if self.login_in_progress {
                            (pal.bg_input_track, pal.border, pal.text_secondary)
                        } else {
                            (
                                pal.soft_tint(pal.danger),
                                pal.soft_stroke(pal.danger),
                                pal.danger_text,
                            )
                        };
                        let copy_detail = self
                            .login_failure
                            .as_ref()
                            .filter(|f| {
                                !self.login_in_progress
                                    && !f.detail.is_empty()
                                    && f.message() == self.login_status_msg
                            })
                            .map(|f| f.detail.clone());
                        egui::Frame::new()
                            .fill(fill)
                            .stroke(Stroke::new(1.0_f32, stroke))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(10, 8))
                            .stroke_inside()
                            .show(ui, |ui| {
                                ui.set_width((inner_w - 20.0).max(100.0));
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&self.login_status_msg)
                                            .color(text_col)
                                            .role(TextRole::Label),
                                    )
                                    .wrap(),
                                );
                                if let Some(detail) = copy_detail {
                                    let copy = ui.small_button(
                                        RichText::new("Sao chép chi tiết kỹ thuật")
                                            .color(pal.text_secondary)
                                            .role(TextRole::Caption),
                                    );
                                    if copy.clicked() {
                                        ui.ctx().copy_text(detail);
                                    }
                                }
                            });
                        ui.add_space(12.0);
                    }

                    let btn = egui::Button::new(
                        RichText::new(if self.login_in_progress {
                            "Đang đăng nhập…"
                        } else {
                            "Đăng nhập"
                        })
                        .color(pal.primary_fg)
                        .role(TextRole::Body)
                        .strong(),
                    )
                    .fill(pal.primary)
                    .corner_radius(CornerRadius::same(8))
                    .min_size(Vec2::new(inner_w, 38.0));

                    if ui
                        .add_enabled(!self.login_in_progress, btn)
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        submit_requested = true;
                    }

                    ui.add_space(10.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new("Mẹo: Quét mã QR nhanh hơn và ổn định hơn trên máy mới.")
                                .role(TextRole::Caption)
                                .color(pal.text_muted),
                        )
                        .wrap(),
                    );
                });

                if submit_requested {
                    self.login_in_progress = true;
                    self.login_status_msg = "Đang kết nối…".into();
                    self.qr_texture = None;
                    self.qr_state = QrVisualState::ExpiredOrFailed;
                    self.qr_expires_at_ui_time = None;
                    self.qr_status = "Mã QR cũ đã hết hiệu lực, vui lòng tạo mã mới.".into();
                    if let Some(tx) = WORKER_TX.get() {
                        crate::login_attempt::ATTEMPTS.invalidate();
                        let _ = tx.send(WorkerCmd::LoginPassword {
                            phone: self.phone_input.clone(),
                            pass: self.password_input.clone(),
                        });
                    }
                }
            }
        }
    }

    fn reset_qr_loading(&mut self, status: impl Into<String>) {
        self.qr_texture = None;
        self.qr_blurred_texture = None;
        self.qr_state = QrVisualState::Loading;
        self.qr_scanned_name.clear();
        self.qr_expires_at_ui_time = None;
        self.qr_status = status.into();
    }

    /// Raise OS banners and the menu badge for messages received by an inactive account.
    fn handle_background_account_activity(
        &mut self,
        activity: crate::background_accounts::BackgroundActivity,
    ) {
        // The listener of an account that just became active may still flush one event.
        if activity.uin == self.user_uin {
            return;
        }
        // Mute state is evaluated by the listener from that account's own thread list;
        // `settings.muted_threads` describes the active account and must not apply here.
        let unread = activity.incoming.max(1);
        let banners: Vec<(String, String)> = activity
            .banners
            .iter()
            .map(|b| {
                let raw_title = format!("{} → {}", b.title, activity.account_name);
                let (title, body, _) =
                    self.mask_notification_payload(&raw_title, &b.body, None, unread);
                (title, body)
            })
            .collect();
        if banners.is_empty() {
            return;
        }
        *self
            .background_unread
            .entry(activity.uin.clone())
            .or_insert(0) += unread;
        if self.settings.enable_notifications {
            if self.settings.play_notification_sound {
                crate::media::play_notification_chime();
            }
            match self.settings.tray_bubble_mode {
                TrayBubbleMode::Off => {}
                TrayBubbleMode::Simple => {
                    let total_unread = self.acct.thread_data.unread_counts.values().sum::<usize>()
                        + self.background_unread.values().sum::<usize>();
                    let simple_body = format_simple_tray_notification(total_unread);
                    #[cfg(target_os = "windows")]
                    if self.is_parked_in_windows_tray() {
                        self.notify_windows_tray_with_count("Bạn có tin nhắn mới", total_unread);
                        return;
                    }
                    #[cfg(target_os = "windows")]
                    {
                        self.acct.thread_data.incoming_popup = Some(IncomingPopupState::new(
                            String::new(),
                            "1807zalo".to_string(),
                            simple_body,
                            None,
                            false,
                            total_unread,
                        ));
                    }
                    #[cfg(not(target_os = "windows"))]
                    crate::os_notify::notify("1807zalo", &simple_body);
                }
                TrayBubbleMode::Full => {
                    #[cfg(target_os = "windows")]
                    if self.is_parked_in_windows_tray() {
                        self.notify_windows_tray();
                        return;
                    }
                    #[cfg(target_os = "windows")]
                    if let Some((title, body)) = banners.last().cloned() {
                        let mut popup = IncomingPopupState::new(
                            String::new(),
                            title,
                            body,
                            None,
                            false,
                            activity.incoming,
                        );
                        popup.private = self.should_mask_notifications();
                        popup_state::deliver(&mut self.acct.thread_data.incoming_popup, popup);
                    }
                    #[cfg(not(target_os = "windows"))]
                    crate::os_notify::notify_chat_batch(&banners);
                }
            }
        }
    }

    /// Refresh the cached saved-credentials flag without running disk checks per frame.
    pub(crate) fn refresh_saved_credentials_cache(&mut self) {
        self.saved_accounts.invalidate();
        self.has_saved_credentials_cached =
            self.is_logged_in || crate::account_manager::has_any_saved_credentials();
    }

    /// Reload the saved accounts shown in the account menu.
    pub(crate) fn refresh_account_menu_accounts(&mut self) {
        self.saved_accounts.invalidate();
        self.account_menu_accounts = crate::account_manager::list_saved_accounts(&self.user_uin);
        self.has_saved_credentials_cached = self.is_logged_in
            || !self.account_menu_accounts.is_empty()
            || crate::account_manager::has_any_saved_credentials();
    }

    /// Switch the UI to another saved account without scanning a QR code again.
    pub(crate) fn switch_to_saved_account(&mut self, target_uin: String) {
        if self.account_switch_in_flight {
            return;
        }
        if self.call_blocks_switch() { return; }
        if !self.flush_personal_note() { return; }
        self.account_switch_in_flight = true;
        self.clear_chat_view_caches();
        self.clear_feed_state();
        self.acct.profile.shared_labels = shared_labels::SharedLabelsUi::default();
        self.acct.profile.forward_category.clear();
        self.flush_group_note_pending();
        self.status_msg = "Đang chuyển tài khoản…".into();
        self.queue_switch(target_uin);
    }

    /// Queue a switch. Background producers stop from this moment, not only once the worker
    /// picks the command up, so nothing of the old account is queued behind it.
    fn queue_switch(&mut self, target_uin: String) {
        self.flush_pending_settings();
        let seq = crate::account_bind::raise_switch();
        let queued = WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::SwitchAccount { target_uin, seq }).is_ok());
        if !queued {
            crate::account_bind::finish_switch(seq);
            self.account_switch_in_flight = false;
            self.show_error_toast("Không gửi được yêu cầu chuyển tài khoản. Vui lòng thử lại.", None);
        }
    }

    /// Show the signed-out screen with a fresh QR request, so the login pane never waits on a
    /// QR task the failed switch aborted.
    fn sign_out_ui_and_request_qr(&mut self) {
        self.reset_session_ui_after_logout();
        self.refresh_saved_credentials_cache();
        self.login_in_progress = true;
        self.reset_qr_loading("Đang xin mã QR mới…");
        if let Some(tx) = WORKER_TX.get() {
            crate::login_attempt::ATTEMPTS.invalidate_discarding_installed();
            let _ = tx.send(WorkerCmd::RequestQr);
        }
    }

    /// After a failed switch the worker still holds `current`. When the GUI shows another
    /// account (a login finished while the switch was pending), adopt the worker's account by
    /// switching to it once; when the worker holds none, show the signed-out state.
    fn reconcile_after_failed_switch(&mut self, current: crate::account_manager::AccountStamp) {
        if current.uin == self.user_uin && self.is_logged_in {
            self.active_account_epoch = current.epoch;
            return;
        }
        if current.uin.is_empty() {
            self.sign_out_ui_and_request_qr();
            return;
        }
        if self.switch_reconcile_tried {
            crate::logger::log_error("gui::account_switch", "reconcile switch failed; signing the GUI out");
            self.switch_reconcile_tried = false;
            self.sign_out_ui_and_request_qr();
            return;
        }
        self.switch_reconcile_tried = true;
        self.account_switch_in_flight = true;
        self.status_msg = "Đang đồng bộ lại tài khoản…".into();
        self.queue_switch(current.uin);
    }

    /// True (with a hint) while a call is ringing, connecting or active: the call engine runs on
    /// the current account, so switching or adding an account must wait until it ends.
    fn call_blocks_switch(&mut self) -> bool {
        let in_call = self.active_call.as_ref().is_some_and(|c| c.error_reason.is_none());
        if in_call {
            self.show_toast("Đang có cuộc gọi, kết thúc cuộc gọi trước khi chuyển tài khoản.");
        } else {
            self.active_call = None;
        }
        in_call
    }

    /// Open the login screen to sign in one more account while keeping the current one.
    pub(crate) fn begin_add_account(&mut self) {
        if self.call_blocks_switch() { return; }
        if !self.flush_personal_note() { return; }
        self.flush_group_note_pending();
        if let Err(e) = crate::account_manager::save_current_account_snapshot(&self.user_uin) {
            self.show_error_toast(format!("⚠️ Không lưu được phiên hiện tại: {e}"), None);
            self.pending_add_account_uin = None;
            return;
        }
        let prev_uin = self.user_uin.clone();
        self.settings.switch_account_preferences(
            Some(&prev_uin),
            "",
            crate::login::unix_now(),
        );
        self.has_saved_credentials_cached = true;
        if !self.user_uin.is_empty() {
            self.pending_add_account_uin = Some(self.user_uin.clone());
        }
        self.reset_backup_ui();
        set_backup_media_scope("");
        self.reset_account_scoped_state(crate::account_reset::ResetKind::SignedOut);
        self.is_logged_in = false;
        self.account_switch_in_flight = false;
        self.user_name.clear();
        self.user_uin.clear();
        crate::account_manager::set_active_uin("");
        crate::socket::revoke_active_owner();
        self.active_account_epoch = crate::account_manager::account_epoch();
        self.settings.save();
        if let Ok(mut kt) = KNOWN_THREADS.lock() {
            *kt = (String::new(), 0, Vec::new());
        }
        if let Ok(mut watch) = VANISH_THREADS.lock() {
            *watch = (String::new(), 0, Vec::new());
        }
        self.reset_archived_chat_state(None);
        self.reset_qr_loading("Đang xin mã QR mới…");
        self.login_tab = LoginTab::QrCode;
        self.login_in_progress = true;
        self.login_status_msg.clear();
        self.phone_input.clear();
        self.password_input.clear();
        self.reset_qr_loading("Đang xin mã QR mới…");
        self.status_msg = "Đang xin mã QR đăng nhập tài khoản mới…".into();
        if let Some(tx) = WORKER_TX.get() {
            crate::login_attempt::ATTEMPTS.invalidate_discarding_installed();
            let _ = tx.send(WorkerCmd::RequestQr);
        }
    }

    /// Leave the add-account login screen and return to the account used before.
    fn exit_add_account(&mut self) {
        if !self.flush_personal_note() { return; }
        let Some(prev_uin) = self.pending_add_account_uin.take() else {
            return;
        };
        self.login_in_progress = false;
        self.account_switch_in_flight = true;
        self.login_status_msg.clear();
        self.password_input.clear();
        self.status_msg = "Đã thoát thêm tài khoản".into();
        self.queue_switch(prev_uin);
    }

    fn show_toast(&mut self, msg: impl Into<String>) {
        self.push_toast(msg.into(), ToastKind::Info, None);
    }

    /// Show `page` after the leave guards: the open note (page or floating editor) is saved
    /// first, and leaving Công việc asks the task editor. Returns false, staying put, when a
    /// guard refuses.
    fn enter_page(&mut self, page: Page) -> bool {
        if !self.flush_personal_note() {
            return false;
        }
        if self.page == page {
            return true;
        }
        if self.page == Page::Tasks && !self.guard_task_editor(false) {
            return false;
        }
        self.page = page;
        true
    }

    /// Return to "Tất cả tin nhắn" if `page` is the page shown.
    fn leave_page(&mut self, page: Page) {
        if self.page == page {
            self.page = Page::Messages;
        }
    }

    /// Toast of the given severity; `Warning` uses the warning colour and lasts 8 s.
    fn show_toast_kind(&mut self, msg: impl Into<String>, kind: ToastKind) {
        self.push_toast(msg.into(), kind, None);
    }

    /// Queue a toast (at most three on screen, errors pinned; see `toast::ToastQueue`). The text
    /// and action are masked while the lock screen hides notification content.
    fn push_toast(&mut self, raw: String, kind: ToastKind, action: Option<ToastAction>) {
        self.push_toast_with(raw, kind, action, false);
    }

    /// Queue a toast; `urgent` ones (an undo button) are never dropped by pinned errors.
    fn push_toast_with(&mut self, raw: String, kind: ToastKind, action: Option<ToastAction>, urgent: bool) {
        let mask = self.should_mask_notifications();
        let (text, action) = prepare_toast_payload(
            self.app_locked,
            self.app_lock_config.hide_notifications_when_locked,
            raw.clone(),
            action,
        );
        if !mask {
            self.status_msg = raw;
        }
        if urgent {
            self.toasts.push_urgent(text, kind, action, self.ui_clock_secs);
        } else {
            self.toasts.push(text, kind, action, self.ui_clock_secs);
        }
    }

    /// Drop every toast on screen, pinned errors included.
    fn clear_toast(&mut self) {
        self.toasts.clear();
    }

    /// Info toast with a "Hoàn tác" button that runs `undo`.
    fn show_toast_with_undo(&mut self, msg: impl Into<String>, undo: UndoAction) {
        self.push_toast_with(msg.into(), ToastKind::Info, Some(ToastAction::Undo(undo)), true);
    }

    /// Run the action behind a toast's "Hoàn tác" button.
    fn run_undo_action(&mut self, action: UndoAction) {
        match action {
            UndoAction::DeleteTask { account, id, revision } => self.undo_task_create(&account, id, revision),
            UndoAction::RevertNote { before, after_revision } => self.undo_note_change(*before, after_revision),
        }
    }

    /// Expose the newest incoming message to screen readers as a polite live region for a few
    /// seconds; the text is masked exactly like the notification popup.
    fn announce_incoming_message(&mut self, ctx: &egui::Context) {
        if let Some(shown) = self.acct.thread_data.incoming_popup.as_ref() {
            let popup = match shown.waiting.as_deref() {
                Some(waiting) if waiting.arrived_at > shown.arrived_at => waiting,
                _ => shown,
            };
            let is_new = self
                .acct.dialogs.a11y_live_message
                .as_ref()
                .is_none_or(|(_, at)| *at < popup.arrived_at);
            if is_new {
                let from = if popup.sender.is_empty() {
                    popup.title.clone()
                } else {
                    format!("{} · {}", popup.sender, popup.title)
                };
                let text = a11y::new_message_announcement(
                    &from,
                    &popup_state::collapsed_preview(&popup.text).0,
                    self.should_mask_notifications(),
                );
                self.acct.dialogs.a11y_live_message = Some((text, popup.arrived_at));
            }
        }
        if let Some((text, at)) = self.acct.dialogs.a11y_live_message.as_ref() {
            if at.elapsed() < std::time::Duration::from_secs(8) {
                announce_live(ctx, Id::unique("a11y_new_message_live"), text, false);
            }
        }
    }

    /// Queue the local delete of a history clear or a left group. `messages` and `preview` are
    /// what a failed history clear puts back. A job that cannot reach the worker fails at once.
    pub(super) fn send_clear_job(
        &mut self,
        thread_id: &str,
        kind: crate::persist_queue::ClearKind,
        messages: Vec<ChatMessage>,
        preview: String,
    ) {
        self.next_clear_op = self.next_clear_op.wrapping_add(1);
        let op_id = self.next_clear_op;
        let held = crate::tombstone::HeldMessages::of(&messages);
        let is_group = kind == crate::persist_queue::ClearKind::LeftGroup
            || self.acct.thread_data.threads.iter().find(|t| t.id == thread_id).is_some_and(|t| t.is_group);
        self.acct.dialogs.pending_clears.insert(op_id, PendingClear { thread_id: thread_id.to_string(), kind, messages, preview });
        self.persist_ledger.forget_thread(thread_id);
        let job = crate::persist_queue::ClearJob {
            origin: crate::account_manager::AccountStamp::new(self.user_uin.clone(), self.active_account_epoch),
            op_id,
            thread_id: thread_id.to_string(),
            kind,
            is_group,
            held,
        };
        if !WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::ClearThreadLocal(job)).is_ok()) {
            self.finish_clear(op_id, Err("chưa sẵn sàng lưu dữ liệu".to_string()));
        }
    }

    /// Report a finished history clear or left group's local delete; a failed history clear puts
    /// the messages back.
    fn finish_clear(&mut self, op_id: u64, result: Result<(), String>) {
        use crate::persist_queue::ClearKind;
        let Some(pending) = self.acct.dialogs.pending_clears.remove(&op_id) else {
            return;
        };
        match (result, pending.kind) {
            (Ok(()), ClearKind::History) => self.show_toast("🗑️ Đã xoá lịch sử trò chuyện"),
            (Ok(()), ClearKind::LeftGroup) => {}
            (Err(e), ClearKind::History) => {
                if let Some(th) = self.acct.thread_data.threads.iter_mut().find(|t| t.id == pending.thread_id) {
                    let arrived = crate::thread_delete::restore_cleared_messages(&mut th.messages, pending.messages);
                    if !arrived {
                        th.preview = pending.preview;
                    }
                    crate::history_coverage::note_changed(&th.id);
                }
                self.chat_data_version.bump();
                self.persist_threads_async();
                self.show_error_toast(crate::thread_delete::clear_fail_text(&e), None);
            }
            (Err(e), ClearKind::LeftGroup) => {
                self.show_error_toast(crate::thread_delete::leave_local_fail_text(&e), None);
            }
        }
    }

    /// Error toast: stays until dismissed, painted in `danger`, with a "Thử lại" button when
    /// `retry` is given. A later toast never replaces it.
    fn show_error_toast(&mut self, msg: impl Into<String>, retry: Option<RetryAction>) {
        self.push_toast(msg.into(), ToastKind::Error, retry.map(ToastAction::Retry));
    }

    /// Run the action behind an error toast's "Thử lại" button.
    fn run_retry_action(&mut self, action: RetryAction) {
        match action {
            #[cfg(windows)]
            RetryAction::SaveSettings => self.settings.save(),
            RetryAction::SaveMedia { url, file_name } => self.save_media(url, file_name),
            RetryAction::NoteDraft => {
                if self.flush_personal_note() {
                    self.show_toast("Đã lưu ghi chú.");
                }
            }
        }
    }

    /// Toast with an "Mở thư mục" button that reveals `path` in the OS file manager.
    fn show_toast_with_reveal(&mut self, msg: impl Into<String>, path: String) {
        self.push_toast(msg.into(), ToastKind::Info, Some(ToastAction::Reveal(path)));
    }

    /// Append files to the composer queue, skipping duplicates and anything past the cap,
    /// then toast a summary. `truncated` counts files already dropped upstream.
    fn queue_attachments(
        &mut self,
        ctx: &egui::Context,
        items: Vec<attachments::PreparedAttachment>,
        truncated: usize,
    ) {
        let mut queued_paths: Vec<std::path::PathBuf> =
            self.acct.composer.pending_attachments.iter().map(|a| a.path.clone()).collect();
        let mut rejected = truncated;
        let mut added = 0usize;
        for item in items {
            let (n_added, n_rejected) = attachments::merge_into_queue(
                &mut queued_paths,
                vec![item.path.clone()],
                attachments::MAX_PENDING_ATTACHMENTS,
            );
            rejected += n_rejected;
            if n_added == 0 {
                continue;
            }
            added += 1;
            let (dims, thumb) = match item.preview {
                Some((w, h, col)) => {
                    let tex = ctx.load_texture(
                        format!("attach_preview_{}", item.path.display()),
                        col,
                        TextureOptions::LINEAR,
                    );
                    (Some((w, h)), Some(tex))
                }
                None => (None, None),
            };
            self.acct.composer.pending_attachments.push(attachments::PendingAttachment {
                path: item.path,
                dims,
                thumb,
            });
        }
        if added > 0 {
            self.composer_focus_pending = true;
        }
        let total = self.acct.composer.pending_attachments.len();
        let msg = match (added, rejected) {
            (0, 0) => "Không có tập tin mới để đính kèm".to_string(),
            (a, 0) => format!("Đã thêm {a} tệp ({total} đang chờ) — nhấn Enter để gửi"),
            (a, r) => format!(
                "Đã thêm {a} tệp, bỏ qua {r} tệp vì vượt giới hạn {} tệp",
                attachments::MAX_PENDING_ATTACHMENTS
            ),
        };
        self.show_toast(msg);
    }

    /// Queue whatever the clipboard holds: copied files first (decoded on the worker),
    /// otherwise a raw bitmap. Returns `false` when there is nothing attachable.
    fn paste_clipboard_attachments(&mut self, ctx: &egui::Context) -> bool {
        let files = attachments::read_clipboard_file_list();
        if !files.is_empty() {
            if let Some(tx) = WORKER_TX.get() {
                let _ = tx.send(WorkerCmd::PrepareAttachments { origin: crate::account_manager::AccountStamp::new(self.user_uin.clone(), self.active_account_epoch), paths: files });
            }
            return true;
        }
        match read_clipboard_image_to_png(&self.user_uin) {
            Some((path, w, h, image)) => {
                self.queue_decoded_image(ctx, path, w, h, image);
                true
            }
            None => false,
        }
    }

    /// Queue an image already decoded on the UI thread (raw clipboard bitmap, screenshot).
    fn queue_decoded_image(
        &mut self,
        ctx: &egui::Context,
        path: std::path::PathBuf,
        width: u32,
        height: u32,
        image: egui::ColorImage,
    ) {
        self.queue_attachments(
            ctx,
            vec![attachments::PreparedAttachment {
                path,
                preview: Some((width, height, image)),
            }],
            0,
        );
    }
}

fn settings_default_animation_speed() -> f32 {
    1.0
}

fn default_scroll_speed() -> f32 {
    crate::scroll_input::DEFAULT_WHEEL_SPEED
}

fn default_trackpad_scroll_speed() -> f32 {
    crate::scroll_input::DEFAULT_TRACKPAD_SPEED
}

pub(super) fn resolve_dark_mode(theme_mode: &str, ctx: &egui::Context) -> bool {
    match theme_mode {
        "light" => false,
        "system" => {
            if let Some(sys) = ctx.input(|i| i.raw.system_theme) {
                sys == egui::Theme::Dark
            } else {
                #[cfg(target_os = "windows")]
                {
                    detect_windows_os_dark_mode().unwrap_or(true)
                }
                #[cfg(not(target_os = "windows"))]
                {
                    true
                }
            }
        }
        _ => true,
    }
}

#[cfg(target_os = "windows")]
fn detect_windows_os_dark_mode() -> Option<bool> {
    /// Query HKCU\...\Personalize\AppsUseLightTheme without extra crate deps (0 = dark, 1 = light).
    type Hkey = isize;
    const HKEY_CURRENT_USER: Hkey = -0x7FFF_FFFF_isize; // 0x80000001
    const RRF_RT_REG_DWORD: u32 = 0x0000_0010;
    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(
            hkey: Hkey,
            lpSubKey: *const u16,
            lpValue: *const u16,
            dwFlags: u32,
            pdwType: *mut u32,
            pvData: *mut core::ffi::c_void,
            pcbData: *mut u32,
        ) -> i32;
    }
    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
    let subkey = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let val_name = to_wide("AppsUseLightTheme");
    let mut val: u32 = 1;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    // SAFETY: Stack pointers (`val`, `size`) and null-terminated UTF-16 buffers stay valid across synchronous Win32 API call.
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            val_name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut val as *mut u32).cast(),
            &mut size,
        )
    };
    if rc == 0 {
        Some(val == 0)
    } else {
        None
    }
}

/// Advance a thread's local read-point monotonically using visible numeric IDs,
/// falling back to the last non-empty message ID when no numeric ID exists.
pub(crate) fn advance_thread_read_point(thread: &mut Thread) -> Option<String> {
    let before = thread.unread.last_seen_id.clone();
    thread.unread.read_visible(&thread.messages);
    if thread.unread.last_seen_id.is_none() {
        if let Some(last_id) = thread
            .messages
            .iter()
            .rev()
            .find(|m| !m.id.is_empty() && !crate::outgoing::is_unconfirmed(m))
            .map(|m| m.id.clone())
        {
            thread.unread.last_seen_id = Some(last_id);
        }
    }
    if thread.unread.last_seen_id.is_some() {
        thread.unread.last_seen_id.clone()
    } else {
        before
    }
}

/// Filter incoming unread messages added to an existing thread after `merge_thread_into`.
///
/// Ignores outgoing/system messages, messages already present before merge, older backfilled
/// messages (`ts < old_max_ts`), non-orderable IDs when a read-point exists, and anything
/// at or behind `seen` (#146).
fn collect_fresh_incoming_unread<'a>(
    messages: &'a [ChatMessage],
    seen: &str,
    old_ids: &HashSet<String>,
    old_max_ts: i64,
) -> Vec<&'a ChatMessage> {
    messages
        .iter()
        .filter(|m| {
            if m.is_outgoing
                || m.kind == crate::message_model::MessageKind::System
                || !m.unread_policy.counts_unread()
            {
                return false;
            }
            if m.id.is_empty() || old_ids.contains(&m.id) {
                return false;
            }
            if old_max_ts > 0 && m.ts < old_max_ts {
                return false;
            }
            if seen.is_empty() {
                old_max_ts > 0 && m.ts > old_max_ts
            } else {
                crate::unread::compare_ids(&m.id, seen) == Some(std::cmp::Ordering::Greater)
            }
        })
        .collect()
}

fn tray_unread_message(message: &ChatMessage, seen: &str) -> bool {
    !message.id.is_empty()
        && !message.is_outgoing
        && message.kind != crate::message_model::MessageKind::System
        && message.unread_policy.counts_unread()
        && (seen.is_empty()
            || crate::unread::compare_ids(&message.id, seen) == Some(std::cmp::Ordering::Greater))
}

/// Message alerts already requested during the current stay in the tray.
#[cfg(windows)]
#[derive(Default)]
struct TrayMessageAlerts {
    delivered: HashSet<(String, String, String)>,
}

#[cfg(windows)]
impl TrayMessageAlerts {
    fn record(
        &mut self,
        account: &str,
        thread: &str,
        messages: &[ChatMessage],
        seen: &str,
        since_ms: i64,
    ) -> bool {
        let mut should_alert = false;
        for message in messages.iter().filter(|message| {
            tray_unread_message(message, seen)
                && crate::clock::normalize_ts_ms(message.ts) >= since_ms
        }) {
            should_alert |= self.delivered.insert((
                account.to_owned(),
                thread.to_owned(),
                message.id.clone(),
            ));
        }
        should_alert
    }
}

/// Count incoming messages newer than each thread's read-point.
///
/// Threads without a read-point, and message ids that cannot be ordered against it,
/// count as read: a freshly loaded history must not light up as unread (#1445).
fn unread_counts_from_read_points(threads: &[Thread]) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for thread in threads {
        let Some(seen) = thread.unread.last_seen_id.as_deref().filter(|s| !s.is_empty()) else {
            continue;
        };
        let unread = thread
            .messages
            .iter()
            .filter(|m| {
                !m.is_outgoing
                    && crate::unread::compare_ids(&m.id, seen)
                        == Some(std::cmp::Ordering::Greater)
            })
            .count();
        if unread > 0 {
            counts.insert(thread.id.clone(), unread);
        }
    }
    counts
}


#[cfg(windows)]
pub fn tray_notification_body(mask_notifications: bool, body: &str) -> &str {
    if mask_notifications {
        "Bạn có thông báo mới"
    } else {
        body
    }
}

impl ZaloGuiApp {
    #[cfg(windows)]
    fn notify_windows_tray(&self) {
        self.notify_windows_tray_with_body("Bạn có tin nhắn mới");
    }

    /// Show a Windows tray balloon while leaving sound preference to the application chime.
    #[cfg(windows)]
    fn notify_windows_tray_with_body(&self, body: &str) {
        self.notify_windows_tray_with_count(body, self.acct.thread_data.unread_counts.values().sum());
    }

    /// Show a Windows tray balloon with an explicit unread count for Simple mode.
    #[cfg(windows)]
    fn notify_windows_tray_with_count(&self, body: &str, unread_count: usize) {
        if self.settings.tray_bubble_mode == TrayBubbleMode::Off {
            return;
        }
        if let Some(tray) = &self.windows_tray {
            let effective = if self.settings.tray_bubble_mode == TrayBubbleMode::Simple {
                format_simple_tray_notification(unread_count)
            } else {
                tray_notification_body(self.should_mask_notifications(), body).to_string()
            };
            if !tray.notify(&effective) {
                eprintln!("Windows did not accept the tray notification");
            }
        }
    }

    fn is_parked_in_windows_tray(&self) -> bool {
        #[cfg(windows)]
        {
            self.windows_tray.is_some()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    #[cfg(windows)]
    fn restore_windows_tray(&mut self, ctx: &egui::Context) {
        if let Some(tray) = self.windows_tray.take() {
            tray.restore_window();
            if self.app_locked {
                self.app_lock_ui.focus_requested = true;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ensure_cjk_font(ctx, thread_texts(&self.acct.thread_data.threads));
        }
    }

    #[cfg(windows)]
    fn update_windows_close(&mut self, ctx: &egui::Context) {
        use windows_tray::Action;
        let action = self
            .windows_tray
            .as_ref()
            .and_then(windows_tray::Tray::take_action);
        match action {
            Some(Action::Open) if !self.allow_quit => self.restore_windows_tray(ctx),
            Some(Action::ExplorerRestarted)
                if !self.allow_quit
                    && !self.windows_tray.as_ref().is_some_and(windows_tray::Tray::register) =>
            {
                self.restore_windows_tray(ctx);
                self.show_error_toast("Không thể khôi phục biểu tượng khay hệ thống.", None);
            }
            _ => {}
        }
        if crate::single_instance::take_show_request()
            && !self.allow_quit
            && action != Some(Action::Quit)
        {
            if self.windows_tray.is_some() {
                self.restore_windows_tray(ctx);
            } else {
                if self.app_locked {
                    self.app_lock_ui.focus_requested = true;
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }

        let (close_requested, ctrl_q, now_ui) = ctx.input(|i| {
            (
                i.viewport().close_requested(),
                i.modifiers.ctrl && i.key_pressed(Key::Q),
                i.time,
            )
        });
        let close_requested =
            close_requested || std::mem::take(&mut self.close_requested_while_hidden);
        let quit = self.allow_quit || action == Some(Action::Quit) || ctrl_q;
        if close_requested && !self.windows_quit_ready {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if !self.windows_quit_ready && (quit || close_requested) {
            match windows_close_action(quit, self.settings.close_to_tray, self.active_call.is_some())
            {
                WindowsCloseAction::Quit => self.begin_windows_quit(ctx),
                WindowsCloseAction::Minimize => {
                    self.try_trigger_lock(ctx);
                    self.flush_pending_settings();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
                WindowsCloseAction::Park if self.windows_tray.is_none() => {
                    let hwnd = self.resolve_windows_hwnd();
                    match windows_tray::Tray::new(ctx, hwnd) {
                        Ok(tray) => {
                            self.windows_tray = Some(tray);
                            self.acct.thread_data.incoming_popup = None;
                            self.try_trigger_lock(ctx);
                            self.flush_pending_settings();
                        }
                        Err(err) => {
                            crate::logger::log_error("gui::windows_tray", &err.to_string());
                            eprintln!("Could not create Windows tray icon: {err}");
                            self.show_error_toast("Không thể tạo biểu tượng khay hệ thống.", None);
                        }
                    }
                }
                WindowsCloseAction::Park => {}
            }
        }
        if self
            .windows_quit_deadline_secs
            .is_some_and(|deadline| now_ui >= deadline)
        {
            self.finish_windows_quit(ctx);
        }
    }

    /// Begin Windows app shutdown with best-effort call cleanup and bounded settings flush.
    #[cfg(windows)]
    fn begin_windows_quit(&mut self, ctx: &egui::Context) {
        if !self.flush_all_personal_notes() {
            self.allow_quit = false;
            self.relaunch_on_exit = false;
            return;
        }
        if self.windows_quit_deadline_secs.is_some() {
            return;
        }
        self.allow_quit = true;
        if let Some(tx) = WORKER_TX.get() {
            let _ = tx.send(WorkerCmd::EndCall);
        }
        self.settings.save();
        if worker::flush_app_settings() {
            let timeout_secs = 2.0_f64;
            let now_ui = ctx.input(|i| i.time);
            self.windows_quit_deadline_secs = Some(now_ui + timeout_secs);
            ctx.request_repaint_after(Duration::from_secs_f64(timeout_secs));
        } else {
            self.finish_windows_quit(ctx);
        }
    }

    #[cfg(windows)]
    fn finish_windows_quit(&mut self, ctx: &egui::Context) {
        self.windows_quit_deadline_secs = None;
        self.windows_quit_ready = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        ctx.request_repaint();
    }

    /// Closing the window hides it to the tray (or macOS Dock) instead of quitting when enabled.
    fn hides_to_tray(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            // winit cannot hide a window on Wayland (set_visible is a no-op), so X must quit there.
            self.settings.close_to_tray
                && self.tray.is_some()
                && tray::host_online()
                && std::env::var_os("WAYLAND_DISPLAY").is_none()
        }
        #[cfg(windows)]
        {
            self.settings.close_to_tray && self.active_call.is_none()
        }
        #[cfg(target_os = "macos")]
        {
            self.settings.close_to_tray
        }
        #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
        {
            false
        }
    }

    /// A pending "Thoát" from the tray menu.
    #[cfg(not(windows))]
    fn take_tray_quit_request(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            tray::take_quit_request()
        }
        #[cfg(not(target_os = "linux"))]
        {
            false
        }
    }
}


#[cfg(windows)]
#[derive(Debug, PartialEq, Eq)]
pub enum WindowsCloseAction {
    Quit,
    Minimize,
    Park,
}

#[cfg(windows)]
pub fn windows_close_action(quit: bool, close_to_tray: bool, active_call: bool) -> WindowsCloseAction {
    if quit || !close_to_tray {
        WindowsCloseAction::Quit
    } else if active_call {
        WindowsCloseAction::Minimize
    } else {
        WindowsCloseAction::Park
    }
}

#[cfg(test)]
mod tray_bubble_tests {
    use super::*;

    #[test]
    fn tray_bubble_mode_serde_roundtrip() {
        for (mode, expected) in [
            (TrayBubbleMode::Full, "\"full\""),
            (TrayBubbleMode::Simple, "\"simple\""),
            (TrayBubbleMode::Off, "\"off\""),
        ] {
            let json = serde_json::to_string(&mode).unwrap();
            assert_eq!(json, expected);
            let parsed: TrayBubbleMode = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed, mode);
        }
    }

    #[test]
    fn simple_tray_notification_formats_unread_count() {
        assert_eq!(format_simple_tray_notification(0), "Có 1 tin nhắn mới");
        assert_eq!(format_simple_tray_notification(1), "Có 1 tin nhắn mới");
        assert_eq!(format_simple_tray_notification(5), "Có 5 tin nhắn mới");
    }

    #[test]
    fn app_settings_tray_defaults_and_roundtrip() {
        let legacy: AppSettings = serde_json::from_str("{}").unwrap();
        assert!(legacy.close_to_tray);
        assert_eq!(legacy.tray_bubble_mode, TrayBubbleMode::Full);

        let custom = AppSettings {
            close_to_tray: false,
            tray_bubble_mode: TrayBubbleMode::Simple,
            ..AppSettings::default()
        };
        let raw = serde_json::to_string(&custom).unwrap();
        let parsed: AppSettings = serde_json::from_str(&raw).unwrap();
        assert!(!parsed.close_to_tray);
        assert_eq!(parsed.tray_bubble_mode, TrayBubbleMode::Simple);
    }

    #[test]
    fn push_thread_chat_notification_respects_tray_bubble_mode() {
        let thread = Thread {
            id: "thread-1".into(),
            name: "Alice".into(),
            ..Default::default()
        };
        let textures = HashMap::new();
        let mut loading = HashSet::new();
        let failed = HashMap::new();

        // Off mode suppresses popup and banner.
        let mut popup = None;
        let mut banners = Vec::new();
        push_thread_chat_notification(
            &thread,
            "Alice",
            "Secret text",
            3,
            false,
            TrayBubbleMode::Off,
            &textures,
            &mut loading,
            &failed,
            &mut popup,
            &mut banners,
        );
        assert!(popup.is_none());
        assert!(banners.is_empty());

        // Simple mode hides sender/content and reports only the count.
        let mut popup = None;
        let mut banners = Vec::new();
        push_thread_chat_notification(
            &thread,
            "Alice",
            "Secret text",
            3,
            false,
            TrayBubbleMode::Simple,
            &textures,
            &mut loading,
            &failed,
            &mut popup,
            &mut banners,
        );
        let p = popup.expect("simple mode should populate popup");
        assert_eq!(p.title, "1807zalo");
        assert_eq!(p.text, "Có 3 tin nhắn mới");
        assert_eq!(
            banners,
            vec![("1807zalo".to_string(), "Có 3 tin nhắn mới".to_string())]
        );

        // Full mode preserves sender and preview text.
        let mut popup = None;
        let mut banners = Vec::new();
        push_thread_chat_notification(
            &thread,
            "Alice",
            "Xin chào",
            2,
            false,
            TrayBubbleMode::Full,
            &textures,
            &mut loading,
            &failed,
            &mut popup,
            &mut banners,
        );
        let p = popup.expect("full mode should populate popup");
        assert_eq!(p.title, "Alice");
        assert!(p.text.contains("Xin chào"));
        assert_eq!(banners.len(), 1);
    }
}
