//! Put a picture on the OS clipboard ("Sao chép ảnh").
//!
//! Windows gets both a `CF_DIB` bitmap (Paint, Word, Zalo, most apps) and a registered `"PNG"`
//! stream (browsers, Office keep transparency). Other systems are not supported yet.

use anyhow::{ensure, Result};

/// Largest picture side accepted, matching the clipboard reader's pixel cap.
pub const MAX_SIDE: u32 = 8192;

/// Encode `rgba` as a packed `CF_DIB`: a 40-byte `BITMAPINFOHEADER` (32 bpp, `BI_RGB`,
/// bottom-up) followed by BGRA rows.
///
/// # Errors
/// Fails for an empty picture or one with a side above [`MAX_SIDE`].
pub fn encode_dib(rgba: &image::RgbaImage) -> Result<Vec<u8>> {
    let (w, h) = rgba.dimensions();
    ensure!(w > 0 && h > 0, "Ảnh rỗng, không thể sao chép");
    ensure!(w <= MAX_SIDE && h <= MAX_SIDE, "Ảnh quá lớn để sao chép vào bộ nhớ tạm");
    let row_bytes = w as usize * 4;
    let pixel_bytes = row_bytes * h as usize;
    let mut out = Vec::with_capacity(40 + pixel_bytes);
    out.extend_from_slice(&40_u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(h as i32).to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&32_u16.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(&(pixel_bytes as u32).to_le_bytes());
    out.extend_from_slice(&2835_i32.to_le_bytes());
    out.extend_from_slice(&2835_i32.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    for y in (0..h).rev() {
        for x in 0..w {
            let [r, g, b, a] = rgba.get_pixel(x, y).0;
            out.extend_from_slice(&[b, g, r, a]);
        }
    }
    Ok(out)
}

/// Decode `bytes` (any supported image format) and encode the clipboard payloads:
/// `(dib, png)`.
///
/// # Errors
/// Fails when the bytes are not a decodable picture or the picture is too large.
pub fn prepare_clipboard_payloads(bytes: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
    let decoded = image::load_from_memory(bytes)
        .map_err(|e| anyhow::anyhow!("Không đọc được ảnh: {e}"))?;
    let rgba = decoded.to_rgba8();
    let dib = encode_dib(&rgba)?;
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(rgba)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|e| anyhow::anyhow!("Không mã hóa được ảnh PNG: {e}"))?;
    Ok((dib, png))
}

/// Replace the clipboard contents with the picture in `bytes`.
///
/// # Errors
/// Fails when the picture cannot be decoded, the clipboard stays locked by another program,
/// or on systems other than Windows.
pub fn copy_image_bytes(bytes: &[u8]) -> Result<()> {
    let (dib, png) = prepare_clipboard_payloads(bytes)?;
    set_clipboard(&dib, &png)
}

/// Fill the clipboard with both formats. The clipboard is opened, filled and closed on this
/// thread; each global block is owned by the clipboard once `SetClipboardData` succeeds and is
/// freed here otherwise.
#[cfg(windows)]
fn set_clipboard(dib: &[u8], png: &[u8]) -> Result<()> {
    use std::ffi::c_void;
    const CF_DIB: u32 = 8;
    const GMEM_MOVEABLE: u32 = 0x0002;
    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(h_wnd_new_owner: *mut c_void) -> i32;
        fn EmptyClipboard() -> i32;
        fn CloseClipboard() -> i32;
        fn SetClipboardData(u_format: u32, h_mem: *mut c_void) -> *mut c_void;
        fn RegisterClipboardFormatA(lpsz_format: *const u8) -> u32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> *mut c_void;
        fn GlobalLock(h_mem: *mut c_void) -> *const u8;
        fn GlobalUnlock(h_mem: *mut c_void) -> i32;
        fn GlobalFree(h_mem: *mut c_void) -> *mut c_void;
    }

    /// Copy `data` into a movable global block and hand it to the clipboard as `format`.
    ///
    /// # Safety
    /// The clipboard must be open on this thread.
    unsafe fn put(format: u32, data: &[u8]) -> bool {
        let handle = GlobalAlloc(GMEM_MOVEABLE, data.len());
        if handle.is_null() {
            return false;
        }
        let dst = GlobalLock(handle).cast_mut();
        if dst.is_null() {
            GlobalFree(handle);
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), dst, data.len());
        GlobalUnlock(handle);
        if SetClipboardData(format, handle).is_null() {
            GlobalFree(handle);
            return false;
        }
        true
    }

    unsafe {
        let mut opened = false;
        for _ in 0..20 {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        ensure!(opened, "Bộ nhớ tạm đang bị chương trình khác giữ, thử lại sau");
        if EmptyClipboard() == 0 {
            CloseClipboard();
            anyhow::bail!("Không xóa được bộ nhớ tạm");
        }
        let dib_ok = put(CF_DIB, dib);
        let cf_png = RegisterClipboardFormatA(c"PNG".as_ptr().cast());
        let png_ok = cf_png != 0 && put(cf_png, png);
        CloseClipboard();
        ensure!(dib_ok || png_ok, "Không ghi được ảnh vào bộ nhớ tạm");
    }
    Ok(())
}

#[cfg(not(windows))]
fn set_clipboard(_dib: &[u8], _png: &[u8]) -> Result<()> {
    anyhow::bail!("Sao chép ảnh hiện chỉ hỗ trợ trên Windows")
}
