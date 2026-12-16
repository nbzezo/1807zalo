//! Rename Windows shortcuts left over from the pre-rename `ctdozlite` installs.
//!
//! The in-app updater replaces the running executable in place, so an install that began as
//! `ctdozlite.exe` keeps its old Start menu / desktop shortcuts (`ctdozlite.lnk`) and the icon
//! Windows cached for them, even though the program inside is 1807zalo. On startup the GUI
//! looks for those shortcuts and, only when it finds one, rewrites it as `1807zalo.lnk`
//! pointing at the current executable with its embedded icon.

use std::path::{Path, PathBuf};

/// File name of the shortcuts created by the pre-rename installer.
pub const LEGACY_SHORTCUT_NAME: &str = "ctdozlite.lnk";
/// File name of the shortcuts the current installer creates.
pub const SHORTCUT_NAME: &str = "1807zalo.lnk";
/// Start menu group folder created by the pre-rename installer.
const LEGACY_GROUP_DIR: &str = "ctdozlite";

/// One shortcut to rewrite: `from` is read, the rewritten shortcut is saved at `to`.
/// `from == to` rewrites in place (used for taskbar pins, whose file name must not change).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutMove {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// Folders that can hold the legacy shortcuts for the current user.
#[derive(Debug, Clone, Default)]
pub struct ShortcutRoots {
    /// `%APPDATA%\Microsoft\Windows\Start Menu\Programs`.
    pub start_menu_programs: Option<PathBuf>,
    /// Desktop folders (local and OneDrive-redirected).
    pub desktops: Vec<PathBuf>,
    /// `...\Quick Launch\User Pinned\TaskBar`: pins are rewritten in place.
    pub taskbar_pins: Option<PathBuf>,
}

/// Decide which shortcuts to rewrite. Pure: only checks which candidate files exist.
pub fn plan_legacy_shortcut_moves(roots: &ShortcutRoots) -> Vec<ShortcutMove> {
    let mut moves = Vec::new();
    if let Some(programs) = roots.start_menu_programs.as_deref() {
        // `Programs\ctdozlite.lnk` stays beside its replacement; `Programs\ctdozlite\ctdozlite.lnk`
        // moves up to `Programs\1807zalo.lnk` so the old group folder can go away.
        let root_link = programs.join(LEGACY_SHORTCUT_NAME);
        if root_link.is_file() {
            moves.push(ShortcutMove { from: root_link, to: programs.join(SHORTCUT_NAME) });
        }
        let group_link = programs.join(LEGACY_GROUP_DIR).join(LEGACY_SHORTCUT_NAME);
        if group_link.is_file() {
            moves.push(ShortcutMove { from: group_link, to: programs.join(SHORTCUT_NAME) });
        }
    }
    for desktop in &roots.desktops {
        let link = desktop.join(LEGACY_SHORTCUT_NAME);
        if link.is_file() {
            moves.push(ShortcutMove { from: link, to: desktop.join(SHORTCUT_NAME) });
        }
    }
    if let Some(pins) = roots.taskbar_pins.as_deref() {
        let link = pins.join(LEGACY_SHORTCUT_NAME);
        if link.is_file() {
            moves.push(ShortcutMove { from: link.clone(), to: link });
        }
    }
    moves
}

/// The legacy Start menu group folder, when it is now empty and can be removed.
pub fn empty_legacy_group_dir(programs: &Path) -> Option<PathBuf> {
    let dir = programs.join(LEGACY_GROUP_DIR);
    let mut entries = std::fs::read_dir(&dir).ok()?;
    entries.next().is_none().then_some(dir)
}

/// Encode moves for the PowerShell helper: one `from<TAB>to` pair per line.
pub fn encode_moves(moves: &[ShortcutMove]) -> String {
    moves
        .iter()
        .map(|m| format!("{}\t{}", m.from.display(), m.to.display()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// PowerShell that rewrites the shortcuts. It contains no interpolated data: the executable
/// path and the move list arrive through environment variables.
pub const REWRITE_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
$ws = New-Object -ComObject WScript.Shell
$exe = $env:ZL1807_EXE
foreach ($line in ($env:ZL1807_LINKS -split "`n")) {
  if (-not $line) { continue }
  $pair = $line -split "`t", 2
  if ($pair.Count -ne 2) { continue }
  $from = $pair[0]; $to = $pair[1]
  try {
    $old = $ws.CreateShortcut($from)
    $leaf = [IO.Path]::GetFileName([string]$old.TargetPath)
    if (($leaf -ine 'ctdozlite.exe') -and ($old.TargetPath -ine $exe)) { continue }
    if (($to -ine $from) -and (Test-Path -LiteralPath $to)) {
      Remove-Item -LiteralPath $from -Force
      continue
    }
    $new = $ws.CreateShortcut($to)
    $new.TargetPath = $exe
    $new.Arguments = $old.Arguments
    $new.WorkingDirectory = $old.WorkingDirectory
    $new.IconLocation = "$exe,0"
    $new.Description = '1807zalo'
    $new.Save()
    if ($to -ine $from) { Remove-Item -LiteralPath $from -Force }
  } catch { }
}
"#;

/// Find legacy shortcuts and rewrite them in the background. Windows only; a no-op when
/// nothing is found, so normal launches never start PowerShell.
#[cfg(target_os = "windows")]
pub fn spawn_legacy_shortcut_migration() {
    std::thread::spawn(|| {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let env_dir = |key: &str| std::env::var_os(key).map(PathBuf::from);
        let appdata = env_dir("APPDATA");
        let profile = env_dir("USERPROFILE");
        let mut desktops: Vec<PathBuf> = profile.iter().map(|p| p.join("Desktop")).collect();
        if let Some(onedrive) = env_dir("OneDrive") {
            desktops.push(onedrive.join("Desktop"));
        }
        let roots = ShortcutRoots {
            start_menu_programs: appdata
                .as_ref()
                .map(|a| a.join(r"Microsoft\Windows\Start Menu\Programs")),
            desktops,
            taskbar_pins: appdata
                .as_ref()
                .map(|a| a.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar")),
        };
        let moves = plan_legacy_shortcut_moves(&roots);
        if moves.is_empty() {
            return;
        }
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let status = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", REWRITE_SCRIPT])
            .env("ZL1807_EXE", &exe)
            .env("ZL1807_LINKS", encode_moves(&moves))
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        if let Err(e) = status {
            crate::logger::log_error("legacy_shortcuts", &format!("PowerShell did not start: {e}"));
            return;
        }
        if let Some(dir) = roots.start_menu_programs.as_deref().and_then(empty_legacy_group_dir) {
            let _ = std::fs::remove_dir(dir);
        }
    });
}

/// Non-Windows builds have no `.lnk` shortcuts to migrate.
#[cfg(not(target_os = "windows"))]
pub fn spawn_legacy_shortcut_migration() {}
