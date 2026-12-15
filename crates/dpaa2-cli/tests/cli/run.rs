//! The run function `dpaa2ctl` delegates to, driven on the fake board (nested-cli task 1.4).

use std::process::ExitCode;

use crate::common::{FakeBoard, NoBoard, Shared, run_on, same_code};

#[test]
fn help_goes_to_stdout_without_a_board() {
    let (mut stdout, stderr) = (Vec::new(), Shared::default());
    let code = dpaa2_cli::run(["dpaa2ctl", "--help"], NoBoard, &mut stdout, stderr.clone());
    assert!(same_code(code, ExitCode::SUCCESS));
    assert_ne!(stdout, b"");
    assert_eq!(stderr.text(), "");
}

#[test]
fn a_usage_error_goes_to_stderr_without_a_board() {
    let (mut stdout, stderr) = (Vec::new(), Shared::default());
    let code = dpaa2_cli::run(
        ["dpaa2ctl", "no-such-command"],
        NoBoard,
        &mut stdout,
        stderr.clone(),
    );
    assert!(same_code(code, ExitCode::from(2)));
    assert_eq!(stdout, b"");
    assert_ne!(stderr.text(), "");
}

#[test]
fn a_parent_without_a_command_prints_its_help_without_a_board() {
    for parent in ["intent", "object", "mc", "systemd"] {
        let (mut stdout, stderr) = (Vec::new(), Shared::default());
        let code = dpaa2_cli::run(["dpaa2ctl", parent], NoBoard, &mut stdout, stderr.clone());
        assert!(same_code(code, ExitCode::from(2)), "{parent}");
        let help = stderr.text();
        assert!(
            help.contains(&format!("Usage: dpaa2ctl {parent} ")),
            "{help}"
        );
    }
}

#[test]
fn a_global_option_after_a_parent_still_ends_in_its_help() {
    let (mut stdout, stderr) = (Vec::new(), Shared::default());
    let bare = dpaa2_cli::run(["dpaa2ctl", "intent"], NoBoard, &mut stdout, stderr.clone());
    let (mut stdout, with_option) = (Vec::new(), Shared::default());
    let code = dpaa2_cli::run(
        ["dpaa2ctl", "intent", "--container", "dprc.1"],
        NoBoard,
        &mut stdout,
        with_option.clone(),
    );
    assert!(same_code(bare, ExitCode::from(2)));
    assert!(same_code(code, ExitCode::from(2)));
    assert_eq!(with_option.text(), stderr.text());
}

#[test]
fn acceptance_wire_level_diagnostics_leave_stdout_one_json_document() {
    let (code, stdout, stderr) = run_on(
        &["dpaa2ctl", "-vvv", "--format", "json", "mc", "wait-ready"],
        FakeBoard,
    );
    assert!(same_code(code, ExitCode::SUCCESS));
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "readiness");
    assert_ne!(stderr, "");
    for line in stderr.lines() {
        assert!(!stdout.contains(line.trim()), "{line}");
    }
}

#[test]
fn default_verbosity_leaves_stderr_empty() {
    let (code, _, stderr) = run_on(&["dpaa2ctl", "mc", "wait-ready"], FakeBoard);
    assert!(same_code(code, ExitCode::SUCCESS));
    assert_eq!(stderr, "");
}

#[test]
fn quiet_and_verbose_together_are_a_usage_error_without_a_board() {
    let (code, stdout, stderr) = run_on(&["dpaa2ctl", "-q", "-v", "mc", "wait-ready"], NoBoard);
    assert!(same_code(code, ExitCode::from(2)));
    assert_eq!(stdout, "");
    assert_ne!(stderr, "");
}
