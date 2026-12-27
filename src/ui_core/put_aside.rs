//! Unsaved work that waits for its owner to come back.

/// Items in the order they were put aside, each with whether it was hidden when last asked for.
#[derive(Debug)]
pub struct PutAside<T>(Vec<(T, bool)>);

impl<T> Default for PutAside<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T> PutAside<T> {
    pub fn push(&mut self, item: T) {
        self.0.push((item, false));
    }

    pub fn drop_if(&mut self, gone: impl Fn(&T) -> bool) {
        self.0.retain(|(item, _)| !gone(item));
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.0.iter().map(|(item, _)| item)
    }

    /// Take the first item that is `own` and not `hidden`. One that was hidden comes back only `on_page`,
    /// so that entering the PIN leaves the user in the conversation.
    pub fn take(&mut self, on_page: bool, own: impl Fn(&T) -> bool, hidden: impl Fn(&T) -> bool) -> Option<T> {
        let mut found = None;
        for (at, (item, was_hidden)) in self.0.iter_mut().enumerate().filter(|(_, (item, _))| own(item)) {
            if hidden(item) {
                *was_hidden = true;
            } else if found.is_none() && (on_page || !*was_hidden) {
                found = Some(at);
            }
        }
        found.map(|at| self.0.remove(at).0)
    }
}
