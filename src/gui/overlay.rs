//! Which main-window overlay owns the Esc key (P9c, U8). Overlays are kept in the order they were
//! opened, so Esc always closes the one opened last, whatever order the frame draws them in.
//! The stack is pure logic, so `tests/p9c_page_overlay_regressions.rs` can check it.

/// A main-window dialog, popover or panel that Esc closes. Windows with their own viewport
/// (call window, note reminder, print preview) read their own keys and are not listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlay {
    QuickSwitch,
    ShortcutSheet,
    TaskCapture,
    LabelManager,
    ProfileMenu,
    SyncPopover,
    PhoneLookup,
    Settings,
    HiddenPin,
    Schedule,
    DocViewer,
    LogoutConfirm,
    CloudFolder,
    Forward,
    MentionProfile,
    ImageViewer,
    MapViewer,
    VideoPlayer,
    DeleteThreadConfirm,
    LeaveGroupConfirm,
    GroupInvite,
    InfoDrawer,
    StickerPicker,
}

/// Open overlays, oldest first; the last one gets Esc.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OverlayStack {
    order: Vec<Overlay>,
}

impl OverlayStack {
    /// Bring the stack in line with the overlays open this frame: closed ones leave, ones still
    /// open keep their place, newly opened ones go on top in the order given.
    pub fn sync(&mut self, open: &[Overlay]) {
        self.order.retain(|o| open.contains(o));
        for o in open {
            if !self.order.contains(o) {
                self.order.push(*o);
            }
        }
    }

    /// Overlay that Esc closes now.
    pub fn top(&self) -> Option<Overlay> {
        self.order.last().copied()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// Open overlays, oldest first.
    pub fn order(&self) -> &[Overlay] {
        &self.order
    }
}

/// Keep a dialog card directly above its own scrim. Call every frame, after showing both.
///
/// egui raises an area when it is pressed and remembers that order after the area closes, so
/// dismissing a dialog by clicking its scrim left the scrim covering the card the next time it
/// opened. Both layers must have the same `Order`.
pub fn keep_card_above_scrim(
    ctx: &eframe::egui::Context,
    scrim: &eframe::egui::Response,
    card: &eframe::egui::Response,
) {
    debug_assert_eq!(scrim.layer_id.order, card.layer_id.order);
    ctx.set_sublayer(scrim.layer_id, card.layer_id);
}
