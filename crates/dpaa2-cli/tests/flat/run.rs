//! The flat commands through the run function (nested-cli task 1.4).

use std::process::ExitCode;

use dpaa2_cli::report::color::TerminalFacts;

use crate::common::{FakeBoard, NoBoard, Shared, run_on, same_code};

#[test]
fn scan_runs_on_the_fake_board() {
    let (mut stdout, stderr) = (Vec::new(), Shared::default());
    let code = dpaa2_cli::run(
        ["dpaa2ctl", "scan"],
        &TerminalFacts::default(),
        FakeBoard,
        &mut stdout,
        stderr.clone(),
    );
    assert!(same_code(code, ExitCode::SUCCESS));
}

#[test]
fn a_flat_command_refuses_json_without_a_board() {
    let (code, stdout, stderr) = run_on(&["dpaa2ctl", "--format", "json", "scan"], NoBoard);
    assert!(same_code(code, ExitCode::from(2)));
    assert_eq!(stdout, "");
    assert_ne!(stderr, "");
}
