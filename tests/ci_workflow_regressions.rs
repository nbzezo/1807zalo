//! E9 (W6): pull requests are checked on Windows too, with Clippy failing on any new warning.

/// The text of the top-level job `name` in ci.yml: from its header to the next job header.
fn job<'a>(ci: &'a str, name: &str) -> &'a str {
    let header = format!("\n  {name}:\n");
    let start = ci.find(&header).unwrap_or_else(|| panic!("job {name} missing")) + header.len();
    let rest = &ci[start..];
    let end = rest
        .match_indices('\n')
        .map(|(i, _)| i + 1)
        .find(|&i| {
            let line = &rest[i..];
            let first = line.lines().next().unwrap_or_default();
            first.starts_with("  ") && !first.starts_with("   ") && first.trim_end().ends_with(':')
        })
        .unwrap_or(rest.len());
    &rest[..end]
}

#[test]
fn pull_requests_run_a_linux_and_a_windows_job_that_both_block() {
    let ci = std::fs::read_to_string(".github/workflows/ci.yml").expect("ci.yml").replace("\r\n", "\n");
    assert!(ci.contains("  pull_request:\n    branches: [main]"));

    let linux = job(&ci, "test");
    assert!(linux.contains("runs-on: ubuntu-22.04") && linux.contains("cargo test --locked"));
    assert!(!linux.contains("windows-latest"), "the job slice stops at the next job");

    let windows = job(&ci, "windows");
    assert!(windows.contains("runs-on: windows-latest"));
    assert!(windows.contains("components: clippy"));
    assert!(windows.contains("cargo clippy --locked --all-targets -- -D warnings"));
    assert!(windows.contains("cargo test --locked"));
    assert!(windows.contains("scripts/check_invariants.py"));
    for disabled in ["needs:", "if:", "continue-on-error"] {
        assert!(!windows.contains(disabled), "the Windows job must run unconditionally and block: {disabled}");
        assert!(!linux.contains(disabled), "the Linux job must stay unconditional and blocking: {disabled}");
    }
}

#[test]
fn the_job_slice_stops_at_a_following_job() {
    let ci = "jobs:\n  test:\n    runs-on: x\n  windows:\n    runs-on: windows-latest\n  later:\n    needs: test\n";
    assert!(!job(ci, "windows").contains("needs:"), "an unrelated later job is not part of the Windows job");
}
