//! Stand-in for the one egui type `src/gui/windows_tray.rs` uses, so the spike can compile the
//! shipping tray code unchanged. This is the shape the planned `UiWaker` would take.
pub mod egui {
    use std::sync::Arc;

    #[derive(Clone)]
    pub struct Context(Arc<dyn Fn()>);

    impl Context {
        pub fn new(wake: impl Fn() + 'static) -> Self {
            Self(Arc::new(wake))
        }

        pub fn request_repaint(&self) {
            (self.0)();
        }
    }
}
