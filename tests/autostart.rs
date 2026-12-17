#![cfg(windows)]
//! Uses throwaway keys under `HKCU\Software`; the real sign-in keys are never touched.

use std::path::Path;
use windows_sys::Win32::System::Registry::{
    RegDeleteTreeW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_BINARY,
};
use zalo_rust::autostart::{
    is_enabled, launch_command, set_enabled, Keys, MAX_COMMAND_CHARS, SYSTEM_KEYS, VALUE_NAME,
};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

struct TestKeys {
    root: String,
    run: String,
    approved: String,
}

impl TestKeys {
    fn new(name: &str) -> Self {
        let root = format!(r"Software\1807zalo-test-{}-{name}", std::process::id());
        Self { run: format!(r"{root}\Run"), approved: format!(r"{root}\Approved"), root }
    }
    fn keys(&self) -> Keys<'_> {
        Keys { run: &self.run, approved: &self.approved }
    }
    /// What Task Manager writes when the user flips the entry.
    fn task_manager(&self, state: u8) {
        let mut data = [0_u8; 12];
        data[0] = state;
        // SAFETY: NUL-terminated names and a 12-byte buffer that outlive the call.
        let code = unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, wide(&self.approved).as_ptr(), wide(VALUE_NAME).as_ptr(), REG_BINARY, data.as_ptr().cast(), 12)
        };
        assert_eq!(code, 0);
    }
}

impl Drop for TestKeys {
    fn drop(&mut self) {
        // SAFETY: NUL-terminated name of a key this test created.
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(&self.root).as_ptr()) };
    }
}

fn windows_arguments(command: &str) -> Vec<String> {
    let line = wide(command);
    let mut count = 0;
    // SAFETY: Windows returns `count` NUL-terminated strings in one block freed below.
    unsafe {
        let list = windows_sys::Win32::UI::Shell::CommandLineToArgvW(line.as_ptr(), &mut count);
        assert!(!list.is_null());
        let out = (0..count as usize)
            .map(|i| {
                let text = *list.add(i);
                let len = (0..).take_while(|n| *text.add(*n) != 0).count();
                String::from_utf16(std::slice::from_raw_parts(text, len)).unwrap()
            })
            .collect();
        windows_sys::Win32::Foundation::LocalFree(list.cast());
        out
    }
}

#[test]
fn command_reopens_the_same_profile_with_spaces_unicode_and_drive_roots() {
    let exe = r"C:\Program Files\1807zalo\1807zalo.exe";
    for data in [r"C:\Dữ liệu của tôi\zalo", r"D:\"] {
        let command = launch_command(Path::new(exe), Path::new(data)).unwrap();
        let args = windows_arguments(&command);
        assert_eq!(&args[..3], [exe, "--gui", "--data-dir"]);
        assert_eq!(args.len(), 4);
        assert_eq!(Path::new(&args[3]), Path::new(data));
    }
}

#[test]
fn command_windows_would_ignore_is_rejected() {
    let long = format!(r"C:\{}", "a".repeat(MAX_COMMAND_CHARS));
    assert!(launch_command(Path::new(r"C:\a.exe"), Path::new(&long)).is_err());
}

#[test]
fn turning_on_and_off_changes_what_windows_will_run() {
    let test = TestKeys::new("toggle");
    let keys = test.keys();
    assert!(!is_enabled(keys, "one").unwrap());
    set_enabled(keys, "one", false).unwrap();
    set_enabled(keys, "one", true).unwrap();
    assert!(is_enabled(keys, "one").unwrap());
    // Another install or data folder does not count as this one being on.
    assert!(!is_enabled(keys, "two").unwrap());
    set_enabled(keys, "two", true).unwrap();
    assert!(is_enabled(keys, "two").unwrap());
    assert!(!is_enabled(keys, "one").unwrap());
    set_enabled(keys, "two", false).unwrap();
    assert!(!is_enabled(keys, "two").unwrap());
}

#[test]
fn task_manager_override_is_shown_and_cleared_by_turning_on_again() {
    let test = TestKeys::new("approved");
    let keys = test.keys();
    set_enabled(keys, "app", true).unwrap();
    test.task_manager(3);
    assert!(!is_enabled(keys, "app").unwrap());
    test.task_manager(2);
    assert!(is_enabled(keys, "app").unwrap());
    test.task_manager(3);
    set_enabled(keys, "app", true).unwrap();
    assert!(is_enabled(keys, "app").unwrap());
}

#[test]
fn uninstaller_removes_the_same_value() {
    let installer = include_str!("../packaging/windows/installer.iss");
    let line = installer
        .lines()
        .find(|line| line.starts_with("Root: HKCU;"))
        .expect("registry cleanup entry");
    assert!(line.contains(&format!("Subkey: \"{}\"", SYSTEM_KEYS.run)));
    // The installer derives the name from MyAppName.
    assert!(line.contains("ValueName: \"{#MyAppName}\""));
    assert!(installer.contains(&format!("#define MyAppName \"{VALUE_NAME}\"")));
    assert!(line.contains("ValueType: none") && line.contains("uninsdeletevalue"));
}
