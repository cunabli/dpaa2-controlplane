//! The run function `dpaa2ctl` delegates to, driven on the fake board (nested-cli task 1.4).

use std::process::ExitCode;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::error::Error;
use dpaa2_cli::board::{BoardProvider, BoardVisitor};
use dpaa2_cli::cli::SouthboundArg;

/// Hands out the library's fake board.
struct FakeBoard;

impl BoardProvider for FakeBoard {
    fn seat<V: BoardVisitor>(
        &self,
        _container: &str,
        _southbound: SouthboundArg,
        visitor: V,
    ) -> Result<ExitCode, Error> {
        visitor.visit(FakeBackend::new(), FakeBackend::new())
    }
}

/// Fails the test if a command asks for a board.
struct NoBoard;

impl BoardProvider for NoBoard {
    fn seat<V: BoardVisitor>(
        &self,
        _container: &str,
        _southbound: SouthboundArg,
        _visitor: V,
    ) -> Result<ExitCode, Error> {
        panic!("the board was asked for");
    }
}

// The typed exit codes come with nested-cli task 2.4; until then the Debug form is compared.
fn same_code(code: ExitCode, expected: ExitCode) -> bool {
    format!("{code:?}") == format!("{expected:?}")
}

#[test]
fn scan_runs_on_the_fake_board() {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = dpaa2_cli::run(["dpaa2ctl", "scan"], FakeBoard, &mut stdout, &mut stderr);
    assert!(same_code(code, ExitCode::SUCCESS));
}

#[test]
fn help_goes_to_stdout_without_a_board() {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = dpaa2_cli::run(["dpaa2ctl", "--help"], NoBoard, &mut stdout, &mut stderr);
    assert!(same_code(code, ExitCode::SUCCESS));
    assert_ne!(stdout, b"");
    assert_eq!(stderr, b"");
}

#[test]
fn a_usage_error_goes_to_stderr_without_a_board() {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = dpaa2_cli::run(
        ["dpaa2ctl", "no-such-command"],
        NoBoard,
        &mut stdout,
        &mut stderr,
    );
    assert!(same_code(code, ExitCode::from(2)));
    assert_eq!(stdout, b"");
    assert_ne!(stderr, b"");
}

#[test]
fn a_parent_without_a_command_prints_its_help_without_a_board() {
    for parent in ["intent", "object", "mc", "systemd"] {
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let code = dpaa2_cli::run(["dpaa2ctl", parent], NoBoard, &mut stdout, &mut stderr);
        assert!(same_code(code, ExitCode::from(2)), "{parent}");
        let help = String::from_utf8(stderr).unwrap();
        assert!(
            help.contains(&format!("Usage: dpaa2ctl {parent} ")),
            "{help}"
        );
    }
}

#[test]
fn a_global_option_after_a_parent_still_ends_in_its_help() {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let bare = dpaa2_cli::run(["dpaa2ctl", "intent"], NoBoard, &mut stdout, &mut stderr);
    let (mut stdout, mut with_option) = (Vec::new(), Vec::new());
    let code = dpaa2_cli::run(
        ["dpaa2ctl", "intent", "--container", "dprc.1"],
        NoBoard,
        &mut stdout,
        &mut with_option,
    );
    assert!(same_code(bare, ExitCode::from(2)));
    assert!(same_code(code, ExitCode::from(2)));
    assert_eq!(String::from_utf8(with_option), String::from_utf8(stderr));
}
