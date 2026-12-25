//! How background work asks the running frontend to look at its new state.

use std::sync::Arc;

/// Wakes the frontend's event loop from any thread. Waking more than once is cheap and harmless.
#[derive(Clone)]
pub struct UiWaker(Arc<dyn Fn() + Send + Sync>);

impl UiWaker {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Arc::new(wake))
    }

    pub fn wake(&self) {
        (self.0)();
    }
}
