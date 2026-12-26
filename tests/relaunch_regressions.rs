//! Restart after an update: the new process waits for the old one instead of taking it for a
//! second launch.

use std::path::Path;
use std::time::{Duration, Instant};

use zalo_rust::single_instance::{acquire, acquire_for_gui, relaunch_command, Acquired};
use zalo_rust::updater::{previous_portable_path, restore_previous_portable};

const CHILD_DIR: &str = "RELAUNCH_TEST_DIR";

fn args_for(current: &[&str]) -> Vec<String> {
    let current: Vec<String> = current.iter().map(|a| a.to_string()).collect();
    relaunch_command(Path::new("app"), &current, Path::new("data"))
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn relaunch_keeps_proxy_dev_and_frontend_flags_only() {
    let base = ["--gui", "--data-dir", "data"];
    assert_eq!(args_for(&[]), base);
    assert_eq!(
        args_for(&["--logout", "--qr", "--data-dir", "rel", "--profile", "acc2"]),
        base
    );
    assert_eq!(
        args_for(&["--proxy", "socks5://h:1", "--dev", "--gui"]),
        ["--gui", "--data-dir", "data", "--proxy", "socks5://h:1", "--dev"]
    );
    assert_eq!(args_for(&["--gpui"]), ["--gui", "--data-dir", "data", "--gpui"], "the same frontend opens again");
    assert_eq!(
        args_for(&["--proxy=http://h:1", "--proxy"]),
        ["--gui", "--data-dir", "data", "--proxy=http://h:1"]
    );
}

/// Body of the process started by the next test; does nothing in a normal run.
#[test]
fn relaunched_child_takes_the_lock() {
    let Some(dir) = std::env::var_os(CHILD_DIR) else {
        return;
    };
    let result = acquire_for_gui(Path::new(&dir));
    assert!(matches!(result, Ok(Acquired::Primary(_))));
}

#[test]
fn relaunched_process_waits_for_the_old_one_to_release_the_lock() {
    let dir = tempfile::tempdir().unwrap();
    let exe = std::env::current_exe().unwrap();
    let start = |marker: bool| {
        let relaunch = relaunch_command(&exe, &[], dir.path());
        let mut child = std::process::Command::new(&exe);
        child
            .args(["--exact", "relaunched_child_takes_the_lock"])
            .env(CHILD_DIR, dir.path())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if marker {
            child.envs(relaunch.get_envs().filter_map(|(k, v)| Some((k, v?))));
        }
        child.spawn().unwrap()
    };

    let held = acquire(dir.path()).unwrap();
    assert!(matches!(held, Acquired::Primary(_)));
    assert!(
        !start(false).wait().unwrap().success(),
        "a plain launch must not wait"
    );

    let mut child = start(true);
    std::thread::sleep(Duration::from_millis(700));
    assert!(child.try_wait().unwrap().is_none(), "a relaunch must wait");
    drop(held);
    let released = Instant::now();
    assert!(child.wait().unwrap().success());
    assert!(released.elapsed() < Duration::from_secs(10));
}

#[test]
fn failed_restart_puts_the_previous_executable_back() {
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("1807zalo.exe");
    std::fs::write(&program, b"new").unwrap();
    assert!(!restore_previous_portable(&program));
    assert_eq!(std::fs::read(&program).unwrap(), b"new");

    std::fs::write(previous_portable_path(&program), b"old").unwrap();
    assert!(restore_previous_portable(&program));
    assert_eq!(std::fs::read(&program).unwrap(), b"old");
    assert!(!previous_portable_path(&program).exists());
}

#[test]
fn update_starts_the_new_version_only_from_on_exit() {
    let worker = include_str!("../src/app_core/worker.rs").replace("\r\n", "\n");
    let apply = worker
        .split("async fn apply_github_release_update(")
        .nth(1)
        .and_then(|rest| rest.split("// Fallback / Installer mode").next())
        .unwrap();
    assert!(!apply.contains(".spawn()"));

    let gui = include_str!("../src/gui.rs").replace("\r\n", "\n");
    let applied = gui
        .split("GuiEvent::UpdateAppliedAndRestarting { version, program } => {")
        .nth(1)
        .and_then(|rest| rest.split("ViewportCommand::Close").next())
        .unwrap();
    assert!(applied.contains("self.updated_program = Some(program);"));
    assert!(applied.contains("self.relaunch_on_exit = true;"));
}
