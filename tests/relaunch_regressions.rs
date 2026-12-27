//! Restart after an update: the new process waits for the old one instead of taking it for a
//! second launch.

use std::path::Path;
use std::time::{Duration, Instant};

use zalo_rust::frontend::opens_gpui;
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
    for frontend in ["--gpui", "--egui"] {
        assert_eq!(args_for(&[frontend]), ["--gui", "--data-dir", "data", frontend], "the same frontend opens again");
    }
    assert_eq!(
        args_for(&["--proxy=http://h:1", "--proxy"]),
        ["--gui", "--data-dir", "data", "--proxy=http://h:1"]
    );
}

#[test]
fn the_new_window_is_the_default_and_egui_brings_the_former_one() {
    let opens = |args: &[&str]| opens_gpui(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
    let (new, former) = (cfg!(feature = "ui-gpui"), cfg!(feature = "ui-egui"));
    for args in [&[][..], &["--gui"], &["--gpui"], &["--gui", "--data-dir", "data"]] {
        assert_eq!(opens(args), new, "{args:?}");
    }
    assert_eq!(opens(&["--gui", "--egui"]), new && !former);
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
        .and_then(|rest| rest.split("GuiEvent::").next())
        .unwrap();
    assert!(applied.contains("self.updated_program = Some(program);"));
    assert!(applied.contains("if !in_call {\n                    self.relaunch(ctx);"));
    let relaunch = part_of(include_str!("../src/gui/release_updates.rs"), "fn relaunch(");
    assert!(relaunch.contains("self.relaunch_on_exit = true;") && relaunch.contains("ViewportCommand::Close"));
}

/// The function that starts with `name`, up to the end of its body.
fn part_of(source: &str, name: &str) -> String {
    let source = source.replace("\r\n", "\n");
    source.split(name).nth(1).and_then(|rest| rest.split("\n    }\n").next()).unwrap().to_owned()
}

#[test]
fn a_call_puts_off_every_start_of_the_egui_app() {
    let install = part_of(include_str!("../src/gui/release_updates.rs"), "fn install_update(");
    let restore = part_of(include_str!("../src/gui/backup_page.rs"), "fn relaunch_to_restore(");
    for start in [install, restore] {
        let call = start.find("if self.is_in_call() {").expect("the call is looked for");
        assert!(call < start.find("self.relaunch(ctx)").unwrap());
    }
}

#[test]
fn egui_writes_no_note_into_data_that_is_being_deleted() {
    let notes = include_str!("../src/gui/personal_notes.rs");
    for name in ["fn flush_personal_note(", "fn flush_all_personal_notes("] {
        let body = part_of(notes, name);
        let check = body.find("|| self.wipe_holds_notes() { return false; }").expect(name);
        assert!(check < body.find("flush_note_stickies()").unwrap());
    }
    let gui = include_str!("../src/gui.rs");
    let reset = gui.find("self.reset_account_scoped_state(crate::account_reset::ResetKind::LocalDataWiped);").unwrap();
    assert!(reset < gui.find("self.keep_typed_notes_of_wipe();").unwrap(), "the reset clears the toast of a failure");
    let stickies = include_str!("../src/gui/note_stickies.rs");
    assert!(part_of(stickies, "fn settle_sticky_of(").contains("if self.local_wipe_pending ||"));
    assert!(part_of(stickies, "fn render_note_stickies(").contains("if !self.local_wipe_pending && stickies.is_due("));
}
