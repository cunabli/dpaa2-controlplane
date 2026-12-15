//! The flat commands through the run function (nested-cli task 1.4).

use dpaa2_cli::error::exit::Exit;
use dpaa2_cli::report::color::TerminalFacts;

use dpaa2_api::core::error::Error;

use crate::common::{FailingBoard, FakeBoard, NoBoard, Shared, UnseatedBoard, run_on};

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
    assert_eq!(code, Exit::Done);
}

#[test]
fn a_flat_command_refuses_json_without_a_board() {
    let (code, stdout, stderr) = run_on(&["dpaa2ctl", "--format", "json", "scan"], NoBoard);
    assert_eq!(code, Exit::Usage);
    assert_eq!(stdout, "");
    assert_ne!(stderr, "");
}

#[test]
fn an_unseated_board_keeps_the_flat_refusal_line_and_exit() {
    let (code, stdout, stderr) = run_on(
        &["dpaa2ctl", "scan"],
        UnseatedBoard("opening /dev/dprc.1 failed"),
    );
    assert_eq!(code, Exit::No);
    assert_eq!(
        stdout,
        "refused: the ledger routes families to the portal, but opening /dev/dprc.1 failed; \
         nothing ran.\nre-run with `--southbound restool` to bypass the portal.\n"
    );
    assert_eq!(stderr, "");
}

#[test]
fn a_flat_command_error_keeps_its_fatal_diagnostic_and_exit() {
    let (code, stdout, stderr) = run_on(
        &["dpaa2ctl", "scan"],
        FailingBoard(|| Error::McStatus { status: 0x4 }),
    );
    assert_eq!(code, Exit::No);
    assert_eq!(stdout, "");
    assert!(
        stderr.contains(" ERROR dpaa2_cli: fatal error=MC command refused with status 0x04\n"),
        "{stderr}"
    );
}
