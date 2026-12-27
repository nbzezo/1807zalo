use std::time::{Duration, Instant};

use zalo_rust::app_core::hd_cache_key;
use zalo_rust::media::run_bounded_pipe_command;

fn python_executable() -> Option<&'static str> {
    ["python", "python3"].into_iter().find(|bin| {
        std::process::Command::new(bin)
            .arg("--version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    })
}

#[test]
fn issue217_formats_of_one_photo_share_a_cache_key() {
    assert_eq!(
        hd_cache_key("https://b-f12.zdn.vn/jxl/photo123.jxl?jxlstatus=1"),
        hd_cache_key("https://b-f12.zdn.vn/jpg/photo123.jpg")
    );
}

#[test]
fn issue217_and_245_bounded_pipe_command_avoids_deadlock_and_kills_stalled_children() {
    let Some(py) = python_executable() else {
        return;
    };

    let payload = vec![b'X'; 262_144];
    let mut echo_cmd = std::process::Command::new(py);
    echo_cmd.args([
        "-c",
        "import sys; data = sys.stdin.buffer.read(); sys.stdout.buffer.write(data); sys.stdout.buffer.flush()",
    ]);
    let out = run_bounded_pipe_command(
        &mut echo_cmd,
        Some(&payload),
        Duration::from_secs(5),
        512 * 1024,
    )
    .expect("large duplex pipe must complete without 4KB Windows pipe deadlock");
    assert_eq!(out.len(), payload.len());
    assert_eq!(out, payload);

    let mut stall_cmd = std::process::Command::new(py);
    stall_cmd.args(["-c", "import time; time.sleep(10)"]);
    let started = Instant::now();
    let timed_out = run_bounded_pipe_command(
        &mut stall_cmd,
        None,
        Duration::from_millis(250),
        64 * 1024,
    );
    assert!(timed_out.is_none(), "stalled child must return None");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "timeout kill must reap stalled child promptly (elapsed={:?})",
        started.elapsed()
    );
}
