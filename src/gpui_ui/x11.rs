//! Hides and shows a window on X11, which GPUI cannot do.

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, EventMask, UnmapNotifyEvent, UNMAP_NOTIFY_EVENT};

pub(super) fn set_visible(window: u32, visible: bool) -> anyhow::Result<()> {
    let (connection, screen) = x11rb::connect(None)?;
    if visible {
        connection.map_window(window)?.check()?;
        return Ok(());
    }
    connection.unmap_window(window)?.check()?;
    // ICCCM 4.1.4: this tells the window manager that the window is withdrawn, not just iconic.
    let root = connection.setup().roots[screen].root;
    let notice =
        UnmapNotifyEvent { response_type: UNMAP_NOTIFY_EVENT, sequence: 0, event: root, window, from_configure: false };
    let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
    connection.send_event(false, root, mask, notice)?.check()?;
    Ok(())
}
