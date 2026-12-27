//! Per-conversation state of the Scripts panel (list or editor, drafts, last run result).
//!
//! The GUI shows one conversation's panel at a time. When another conversation is opened, the
//! shown panel is kept under its conversation and the new one's own panel comes back, so a draft,
//! an open editor or a run result never shows, saves or runs in another conversation.

use std::collections::HashMap;

/// Trigger a new script starts with.
pub const DEFAULT_TRIGGER: &str = "manual";

/// What the user wants to open in place of a script that is not stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenNext {
    New,
    Edit(i64),
}

/// One conversation's Scripts panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptPanel {
    /// 0 = list, 1 = editor.
    pub tab: usize,
    /// Script being edited; `None` for a new one.
    pub editing_id: Option<i64>,
    pub name: String,
    pub trigger: String,
    pub arg: String,
    pub code: String,
    /// Result of the last run started from this conversation's panel.
    pub output: String,
    /// Name, trigger, argument and code as they were opened or stored last.
    pub stored: [String; 4],
    /// Waits for the user to agree that the text in the editor is dropped.
    pub asking: Option<OpenNext>,
}

impl Default for ScriptPanel {
    fn default() -> Self {
        Self {
            tab: 0,
            editing_id: None,
            name: String::new(),
            trigger: DEFAULT_TRIGGER.to_string(),
            arg: String::new(),
            code: String::new(),
            output: String::new(),
            stored: [String::new(), DEFAULT_TRIGGER.to_string(), String::new(), String::new()],
            asking: None,
        }
    }
}

impl ScriptPanel {
    /// True when there is nothing worth keeping: the list view with no draft and no result.
    #[must_use]
    pub fn is_blank(&self) -> bool {
        *self == Self::default()
    }

    /// Whether the editor holds something that would be lost. A new script without a name and code
    /// has nothing to lose.
    #[must_use]
    pub fn is_unsaved(&self) -> bool {
        let empty = self.editing_id.is_none() && self.name.trim().is_empty() && self.code.trim().is_empty();
        let [name, trigger, arg, code] = &self.stored;
        !empty && (&self.name, &self.trigger, &self.arg, &self.code) != (name, trigger, arg, code)
    }

    /// Go back to the list. Text that is not stored waits in the editor.
    pub fn close(&mut self) {
        (self.tab, self.asking) = (0, None);
        if !self.is_unsaved() {
            *self = Self { output: std::mem::take(&mut self.output), ..Self::default() };
        }
    }

    /// The script in the editor was stored as `stored`, or deleted when that is `None`.
    pub fn close_stored(&mut self, stored: Option<[String; 4]>) {
        match stored {
            Some(stored) => self.stored = stored,
            None => *self = Self { output: std::mem::take(&mut self.output), ..Self::default() },
        }
        self.close();
    }
}

/// Panels of the conversations that are not shown.
#[derive(Debug, Default)]
pub struct ScriptPanels {
    kept: HashMap<String, ScriptPanel>,
}

impl ScriptPanels {
    /// Keep `shown` (the panel of `from`, when there is one) and return the panel of `to`: its
    /// kept state, or a fresh list view.
    pub fn switch(&mut self, from: &str, shown: ScriptPanel, to: &str) -> ScriptPanel {
        if !from.is_empty() && from != to && !shown.is_blank() {
            self.kept.insert(from.to_string(), shown);
        }
        self.kept.remove(to).unwrap_or_default()
    }

    /// Record a run result for `thread_id` while another conversation is shown.
    pub fn set_output(&mut self, thread_id: &str, output: String) {
        self.kept.entry(thread_id.to_string()).or_default().output = output;
    }

    /// Close the editor of a hidden conversation (its script was saved or deleted).
    /// See [`ScriptPanel::close_stored`].
    pub fn close_editor(&mut self, thread_id: &str, stored: Option<[String; 4]>) {
        if let Some(panel) = self.kept.get_mut(thread_id) {
            panel.close_stored(stored);
        }
    }

    /// The kept panel of `thread_id`, if any.
    #[must_use]
    pub fn get(&self, thread_id: &str) -> Option<&ScriptPanel> {
        self.kept.get(thread_id)
    }

    /// The panel kept for `from` belongs to `to` now, unless that has one.
    pub fn follow(&mut self, from: &str, to: &str) {
        if let Some(panel) = self.kept.remove(from) {
            self.kept.entry(to.to_owned()).or_insert(panel);
        }
    }

    /// Forget a conversation's panel (it was deleted).
    pub fn forget(&mut self, thread_id: &str) {
        self.kept.remove(thread_id);
    }

    /// Forget every panel (account switch).
    pub fn clear(&mut self) {
        self.kept.clear();
    }
}
