//! Hides, shows and moves a window on X11, which GPUI cannot do.

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConfigureWindowAux, ConnectionExt, EventMask, UnmapNotifyEvent, UNMAP_NOTIFY_EVENT};

/// `area`: left, top, width and height in pixels.
pub(super) fn place(window: usize, area: [i32; 4]) -> anyhow::Result<()> {
    let [x, y, width, height] = area;
    let (width, height) = (u32::try_from(width)?.max(1), u32::try_from(height)?.max(1));
    let (connection, _) = x11rb::connect(None)?;
    let change = ConfigureWindowAux::new().x(x).y(y).width(width).height(height);
    connection.configure_window(u32::try_from(window)?, &change)?.check()?;
    Ok(())
}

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
