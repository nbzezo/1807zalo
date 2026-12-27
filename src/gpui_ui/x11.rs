//! Hides, shows and moves a window and sets its icon on X11, which GPUI cannot do.

use crate::app_core::app_icon::WindowIcon;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConfigureWindowAux, ConnectionExt as _, EventMask, PropMode, UnmapNotifyEvent,
    UNMAP_NOTIFY_EVENT,
};
use x11rb::wrapper::ConnectionExt as _;

/// `area`: left, top, width and height in pixels.
pub(super) fn place(window: usize, area: [i32; 4]) -> anyhow::Result<()> {
    let [x, y, width, height] = area;
    let (width, height) = (u32::try_from(width)?.max(1), u32::try_from(height)?.max(1));
    let (connection, _) = x11rb::connect(None)?;
    let change = ConfigureWindowAux::new().x(x).y(y).width(width).height(height);
    connection.configure_window(u32::try_from(window)?, &change)?.check()?;
    Ok(())
}

/// Keep a window above the others, or no longer. The window manager does it, asked as EWMH says: 1
/// adds the state, 0 takes it away, and the last 1 tells that an application asks.
pub(super) fn set_on_top(window: usize, on_top: bool) -> anyhow::Result<()> {
    let (connection, screen) = x11rb::connect(None)?;
    let atom = |name: &[u8]| anyhow::Ok(connection.intern_atom(false, name)?.reply()?.atom);
    let (state, above) = (atom(b"_NET_WM_STATE")?, atom(b"_NET_WM_STATE_ABOVE")?);
    let ask = ClientMessageEvent::new(32, u32::try_from(window)?, state, [u32::from(on_top), above, 0, 1, 0]);
    let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
    connection.send_event(false, connection.setup().roots[screen].root, mask, ask)?.check()?;
    Ok(())
}

/// Icon of the window in lists of windows, on the taskbar for one.
pub(super) fn set_icon(window: usize, icon: &WindowIcon) -> anyhow::Result<()> {
    let argb = icon.rgba.as_chunks::<4>().0.iter().map(|&[r, g, b, a]| u32::from_be_bytes([a, r, g, b]));
    let data: Vec<u32> = [icon.width, icon.height].into_iter().chain(argb).collect();
    let (connection, _) = x11rb::connect(None)?;
    let name = connection.intern_atom(false, b"_NET_WM_ICON")?.reply()?.atom;
    let window = u32::try_from(window)?;
    connection.change_property32(PropMode::REPLACE, window, name, AtomEnum::CARDINAL, &data)?.check()?;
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
