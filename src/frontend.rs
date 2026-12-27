//! Which of the two desktop windows opens.

/// Asks for the window that is the default anyway; kept for shortcuts made while it was not.
pub const NEW: &str = "--gpui";
/// Asks for the former window.
pub const FORMER: &str = "--egui";

/// Whether `arg` picks one of the windows.
pub fn is_choice(arg: &str) -> bool {
    [NEW, FORMER].contains(&arg)
}

/// Whether the GPUI window opens. A build may no longer have the former one.
pub fn opens_gpui(args: &[String]) -> bool {
    let former = cfg!(feature = "ui-egui") && args.iter().any(|arg| arg == FORMER);
    cfg!(feature = "ui-gpui") && !former
}
