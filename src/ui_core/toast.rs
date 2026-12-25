//! Toast lifetime and privacy rules (UI/UX plan, wave 3, PR-8). Pure logic, no UI framework
//! dependency, so `tests/toast_regressions.rs` can check it directly.

/// What a toast reports; errors stay on screen until the user dismisses them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToastKind {
    #[default]
    Info,
    Success,
    /// Something went wrong but needs no action: warning colour, auto-dismissed after 8 s.
    Warning,
    Error,
}

/// Badge of a toast: which icon and accent it gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastTone {
    Good,
    Working,
    Caution,
    Failed,
}

/// How a toast's text is laid out on its card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToastLook<'a> {
    pub tone: ToastTone,
    pub headline: &'a str,
    /// Second, quieter line of a long notice.
    pub detail: Option<&'a str>,
}

/// Longest text kept on one line of thought; longer ones split after their first sentence.
const TOAST_HEADLINE_CHARS: usize = 54;

impl<'a> ToastLook<'a> {
    pub fn of(text: &'a str, kind: ToastKind) -> Self {
        let clean = text
            .trim()
            .trim_start_matches(['✅', '⚠', '⏳', '📲', '🔔', '⏰', '🙈', '\u{fe0f}'])
            .trim_start();
        let shown = if clean.is_empty() { text } else { clean };
        let split = (shown.chars().count() > TOAST_HEADLINE_CHARS)
            .then(|| shown.split_once(". "))
            .flatten()
            .map(|(head, tail)| (head.trim(), tail.trim()))
            .filter(|(head, tail)| !head.is_empty() && !tail.is_empty());
        let (headline, detail) = split.map_or((shown, None), |(head, tail)| (head, Some(tail)));
        Self { tone: toast_tone(text, kind), headline, detail }
    }
}

fn toast_tone(text: &str, kind: ToastKind) -> ToastTone {
    match kind {
        ToastKind::Warning => return ToastTone::Caution,
        ToastKind::Success => return ToastTone::Good,
        ToastKind::Error => return ToastTone::Failed,
        ToastKind::Info => {}
    }
    let lower = text.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    if says(&["⚠", "thất bại", "không thể", "lỗi"]) {
        ToastTone::Failed
    } else if says(&["chưa đầy đủ", "chưa được"]) {
        ToastTone::Caution
    } else if says(&["⏳", "📲"]) || lower.starts_with("đang ") {
        ToastTone::Working
    } else {
        ToastTone::Good
    }
}

/// Label of the retry button on an error toast.
pub const TOAST_RETRY_LABEL: &str = "Thử lại";
/// Tooltip of the dismiss button.
pub const TOAST_DISMISS_TOOLTIP: &str = "Đóng thông báo";
/// Text shown instead of the message while the app is locked with notification hiding on.
pub const TOAST_MASKED_TEXT: &str = "Thông báo mới";

/// Auto-dismiss delay in milliseconds, or `None` when the toast must stay until dismissed.
/// Errors never time out; warnings last 8 s; other toasts keep the previous timings: 6 s with
/// an action button, 4.8 s for long text (> 70 characters), 4 s otherwise.
pub fn toast_lifetime_ms(kind: ToastKind, text_chars: usize, has_action: bool) -> Option<u64> {
    match kind {
        ToastKind::Error => None,
        ToastKind::Warning => Some(8000),
        ToastKind::Info | ToastKind::Success => Some(if has_action {
            6000
        } else if text_chars > 70 {
            4800
        } else {
            4000
        }),
    }
}

/// Whether the lock screen currently hides toast content (and every action attached to it).
pub fn toast_content_hidden(app_locked: bool, hide_notifications_when_locked: bool) -> bool {
    app_locked && hide_notifications_when_locked
}

/// Mask toast text and drop its action payload (file reveal path, retry) while lock-screen
/// notification hiding is active.
pub fn prepare_toast_payload<A>(
    app_locked: bool,
    hide_notifications_when_locked: bool,
    raw: String,
    action: Option<A>,
) -> (String, Option<A>) {
    if toast_content_hidden(app_locked, hide_notifications_when_locked) {
        (TOAST_MASKED_TEXT.to_string(), None)
    } else {
        (raw, action)
    }
}

/// Most toasts on screen at once.
pub const TOAST_MAX_VISIBLE: usize = 3;

/// How far back a hovered toast's clock is held, in seconds (keeps its countdown paused).
const HOLD_ELAPSED_SECS: f64 = 0.8;

/// One toast in the queue. Times are seconds on the input clock of the frontend.
#[derive(Debug, Clone, PartialEq)]
pub struct ToastEntry<A> {
    pub id: u64,
    pub text: String,
    pub kind: ToastKind,
    pub action: Option<A>,
    pub shown_at: f64,
    /// Pushed with [`ToastQueue::push_urgent`] ("Hoàn tác"): a newer toast pushes out other
    /// non-error toasts before this one.
    pub urgent: bool,
}

impl<A> ToastEntry<A> {
    /// Milliseconds the toast has been shown at `now` (0 if the clock went backwards).
    pub fn elapsed_ms(&self, now: f64) -> u64 {
        ((now - self.shown_at).max(0.0) * 1000.0).round() as u64
    }

    /// Auto-dismiss delay of this toast; `has_action` says whether its action shows a button
    /// that lengthens the lifetime.
    pub fn lifetime_ms(&self, has_action: impl Fn(&A) -> bool) -> Option<u64> {
        let action = self.action.as_ref().is_some_and(has_action);
        toast_lifetime_ms(self.kind, self.text.chars().count(), action)
    }
}

/// Toasts on screen, oldest first. At most [`TOAST_MAX_VISIBLE`]; a full queue drops its oldest
/// non-error toast (or the oldest error when all are errors), so a pinned error with "Thử lại"
/// is never pushed out by an ordinary notice.
#[derive(Debug, Clone, PartialEq)]
pub struct ToastQueue<A> {
    entries: Vec<ToastEntry<A>>,
    next_id: u64,
}

impl<A> Default for ToastQueue<A> {
    fn default() -> Self {
        Self { entries: Vec::new(), next_id: 1 }
    }
}

impl<A> ToastQueue<A> {
    /// Show `text` and return its id. A toast with the same text and kind already on screen is
    /// refreshed instead of stacking a duplicate: it moves to the newest slot, its clock restarts
    /// and its action is replaced. When the queue is full the oldest non-error toast makes room;
    /// a pinned error only ever makes room for a newer error, so a non-error toast arriving
    /// while every slot holds an error is not shown (`None`).
    pub fn push(
        &mut self,
        text: impl Into<String>,
        kind: ToastKind,
        action: Option<A>,
        now: f64,
    ) -> Option<u64> {
        self.push_inner(text.into(), kind, action, now, false)
    }

    /// Like [`Self::push`] for a toast whose button only makes sense now ("Hoàn tác"): it is
    /// never dropped, so when every slot holds a pinned error it replaces the oldest error.
    pub fn push_urgent(
        &mut self,
        text: impl Into<String>,
        kind: ToastKind,
        action: Option<A>,
        now: f64,
    ) -> Option<u64> {
        self.push_inner(text.into(), kind, action, now, true)
    }

    fn push_inner(&mut self, text: String, kind: ToastKind, action: Option<A>, now: f64, urgent: bool) -> Option<u64> {
        if let Some(pos) = self.entries.iter().position(|e| e.kind == kind && e.text == text) {
            let mut same = self.entries.remove(pos);
            same.shown_at = now;
            same.action = action;
            same.urgent = urgent;
            let id = same.id;
            self.entries.push(same);
            return Some(id);
        }
        while self.entries.len() >= TOAST_MAX_VISIBLE {
            let victim = match self
                .entries
                .iter()
                .position(|e| e.kind != ToastKind::Error && !e.urgent)
                .or_else(|| self.entries.iter().position(|e| e.kind != ToastKind::Error))
            {
                Some(pos) => pos,
                None if kind == ToastKind::Error || urgent => 0,
                None => return None,
            };
            self.entries.remove(victim);
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.entries.push(ToastEntry { id, text, kind, action, shown_at: now, urgent });
        Some(id)
    }

    /// Remove the toast `id` and hand it back (for its action).
    pub fn dismiss(&mut self, id: u64) -> Option<ToastEntry<A>> {
        let pos = self.entries.iter().position(|e| e.id == id)?;
        Some(self.entries.remove(pos))
    }

    /// Drop every toast whose lifetime has passed at `now`; errors never expire.
    pub fn expire(&mut self, now: f64, has_action: impl Fn(&A) -> bool) {
        self.entries.retain(|e| {
            e.lifetime_ms(&has_action).is_none_or(|life| e.elapsed_ms(now) <= life)
        });
    }

    /// Pause the countdown of toast `id` while the pointer rests on it.
    pub fn hold(&mut self, id: u64, now: f64) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
            e.shown_at = now - HOLD_ELAPSED_SECS;
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Toasts on screen, oldest first.
    pub fn entries(&self) -> &[ToastEntry<A>] {
        &self.entries
    }
}
