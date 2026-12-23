//! Row and divider layout of the message context menu, shared by its size estimate and its painter.

/// Menu groups below the reaction bar, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuGroup {
    /// Reply, forward, copy, edit, translate.
    Quick,
    /// Actions that only fit this kind of message (map, photo, file).
    Content,
    /// Pin, save, personal reminder.
    Keep,
    /// Note, task, appointment, scheduled reminder message.
    Create,
    /// Multi-select, edit history, recall, delete.
    Manage,
}

const ROW_HEIGHT: f32 = 31.0;
const DIVIDER_HEIGHT: f32 = 7.0;
/// Frame margins plus the reaction bar.
const CHROME_HEIGHT: f32 = 43.0;

/// Number of rows each group draws for one message.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MenuRows {
    pub quick: usize,
    pub content: usize,
    pub keep: usize,
    pub create: usize,
    pub manage: usize,
}

impl MenuRows {
    fn in_order(self) -> [(MenuGroup, usize); 5] {
        [
            (MenuGroup::Quick, self.quick),
            (MenuGroup::Content, self.content),
            (MenuGroup::Keep, self.keep),
            (MenuGroup::Create, self.create),
            (MenuGroup::Manage, self.manage),
        ]
    }

    /// Whether a divider goes above `group`. An empty group gets none, so two never touch.
    pub fn divider_before(self, group: MenuGroup) -> bool {
        self.in_order().iter().any(|&(g, rows)| g == group && rows > 0)
    }

    pub fn total(self) -> usize {
        self.in_order().iter().map(|&(_, rows)| rows).sum()
    }

    pub fn dividers(self) -> usize {
        self.in_order().iter().filter(|&&(_, rows)| rows > 0).count()
    }

    /// Outer menu height, used to keep the whole menu on screen.
    pub fn outer_height(self) -> f32 {
        CHROME_HEIGHT + self.dividers() as f32 * DIVIDER_HEIGHT + self.total() as f32 * ROW_HEIGHT
    }
}
