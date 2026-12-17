//! Start the GUI when the user signs in to Windows (`HKCU\...\CurrentVersion\Run`).
//!
//! The registry is the only source of truth: nothing is cached in `app_settings.json`, so the
//! switch always shows what Windows will really do.
//!
//! Safety of the `unsafe` calls: every string comes from [`wide`], so it is NUL terminated; every
//! buffer is a local that outlives the synchronous call and is passed with its own byte size.

use std::io;
use std::path::Path;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY,
    RRF_RT_REG_SZ,
};

/// Value name under both keys; the uninstaller removes the same name.
pub const VALUE_NAME: &str = "1807zalo";
/// Windows ignores `Run` commands longer than this.
pub const MAX_COMMAND_CHARS: usize = 260;

/// Registry subkeys of `HKEY_CURRENT_USER`; tests pass their own.
#[derive(Debug, Clone, Copy)]
pub struct Keys<'a> {
    /// Commands started at sign-in.
    pub run: &'a str,
    /// Per-entry on/off switch written by Task Manager and Windows Settings.
    pub approved: &'a str,
}

/// The keys Windows reads at sign-in.
pub const SYSTEM_KEYS: Keys<'static> = Keys {
    run: r"Software\Microsoft\Windows\CurrentVersion\Run",
    approved: r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
};

/// Command that reopens this profile. Windows starts it outside the install folder, so the
/// data folder has to be explicit. A trailing backslash (`D:\`) is doubled, otherwise it would
/// escape the closing quote.
///
/// # Errors
/// Returns an error for a path that is not Unicode or a command Windows would ignore.
pub fn launch_command(executable: &Path, data_dir: &Path) -> io::Result<String> {
    let text = |path: &Path| {
        path.to_str().map(str::to_owned).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "đường dẫn có ký tự không hợp lệ")
        })
    };
    let executable = text(executable)?;
    let mut data_dir = text(data_dir)?;
    if data_dir.ends_with('\\') {
        data_dir.push('\\');
    }
    let command = format!("\"{executable}\" --gui --data-dir \"{data_dir}\"");
    if command.encode_utf16().count() > MAX_COMMAND_CHARS {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "đường dẫn chương trình hoặc thư mục dữ liệu quá dài",
        ));
    }
    Ok(command)
}

/// True when Windows will run exactly `command` at sign-in. An odd first byte in the approved key
/// means the user switched the entry off in Task Manager.
///
/// # Errors
/// Returns an error when the registry cannot be read.
pub fn is_enabled(keys: Keys<'_>, command: &str) -> io::Result<bool> {
    if read_string(keys.run)?.as_deref() != Some(command) {
        return Ok(false);
    }
    Ok(read_approved(keys.approved)?.is_none_or(|state| state & 1 == 0))
}

/// Register or remove the sign-in entry, dropping any Task Manager override for it.
///
/// # Errors
/// Returns an error when the registry cannot be written.
pub fn set_enabled(keys: Keys<'_>, command: &str, enabled: bool) -> io::Result<()> {
    if !enabled {
        delete_value(keys.run)?;
        return delete_value(keys.approved);
    }
    delete_value(keys.approved)?;
    let (key, name, data) = (wide(keys.run), wide(VALUE_NAME), wide(command));
    let bytes = u32::try_from(std::mem::size_of_val(data.as_slice()))
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    check(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            REG_SZ,
            data.as_ptr().cast(),
            bytes,
        )
    })
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn check(code: u32) -> io::Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}

/// Read up to 4 KiB, far more than any command this module writes; a longer value is an error.
fn read_value(key: &str, flags: u32) -> io::Result<Option<Vec<u16>>> {
    let (key, name) = (wide(key), wide(VALUE_NAME));
    let mut data = vec![0_u16; 2048];
    let mut bytes = std::mem::size_of_val(data.as_slice()) as u32;
    // SAFETY: `data` and `bytes` describe the same writable buffer; the names are NUL terminated.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            flags,
            std::ptr::null_mut(),
            data.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if code == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    check(code)?;
    data.truncate((bytes as usize).div_ceil(2));
    Ok(Some(data))
}

fn read_string(key: &str) -> io::Result<Option<String>> {
    Ok(read_value(key, RRF_RT_REG_SZ)?.map(|data| {
        let end = data.iter().position(|unit| *unit == 0).unwrap_or(data.len());
        String::from_utf16_lossy(&data[..end])
    }))
}

fn read_approved(key: &str) -> io::Result<Option<u8>> {
    Ok(read_value(key, RRF_RT_REG_BINARY)?
        .and_then(|data| data.first().map(|unit| unit.to_le_bytes()[0])))
}

fn delete_value(key: &str) -> io::Result<()> {
    let (key, name) = (wide(key), wide(VALUE_NAME));
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        code => check(code),
    }
}
