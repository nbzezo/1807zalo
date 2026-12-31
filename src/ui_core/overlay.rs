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
    FolderManager,
    ProfileMenu,
    SyncPopover,
    PhoneLookup,
    Settings,
    HiddenPin,
    LockSetup,
    Schedule,
    ReminderPicker,
    ReminderList,
    DocViewer,
    LogoutConfirm,
    WipeConfirm,
    CloudFolder,
    Forward,
    Reactions,
    EditHistory,
    SavedMessages,
    MentionProfile,
    ImageViewer,
    MapViewer,
    DeleteThreadConfirm,
    ClearHistoryConfirm,
    LeaveGroupConfirm,
    GroupConfirm,
    GroupInvite,
    /// A window that sends something of its own to the open conversation, or asks before it does.
    ChatTool,
    /// What the account tells about itself.
    OwnProfile,
    /// The code others scan to add the account.
    OwnCode,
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

    /// Put `overlay` on top, unless it is open already.
    pub fn open(&mut self, overlay: Overlay) {
        if !self.contains(overlay) {
            self.order.push(overlay);
        }
    }

    pub fn close(&mut self, overlay: Overlay) {
        self.order.retain(|o| *o != overlay);
    }

    pub fn contains(&self, overlay: Overlay) -> bool {
        self.order.contains(&overlay)
    }

    /// Whether the keys that change the page work: only small windows beside the page are open.
    pub fn allow_pages(&self) -> bool {
        self.order.iter().all(|open| {
            matches!(
                open,
                Overlay::Reactions
                    | Overlay::EditHistory
                    | Overlay::SavedMessages
                    | Overlay::ReminderPicker
                    | Overlay::ReminderList
            )
        })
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
