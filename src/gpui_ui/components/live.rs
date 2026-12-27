//! Words for screen readers only.

use gpui::{ElementId, SharedString, Styled};
use gpui_component::live_region::LiveRegion;

/// Say `text` once it appears or changes, without drawing anything. `urgent` interrupts what is
/// being read; keep it for errors. Empty text says nothing.
pub fn announce(id: impl Into<ElementId>, text: impl Into<SharedString>, urgent: bool) -> LiveRegion {
    let region = LiveRegion::new(id, text).absolute().size_0().overflow_hidden();
    if urgent {
        region.assertive()
    } else {
        region
    }
}
