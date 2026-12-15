//! The run function `dpaa2ctl` delegates to, driven on the fake board (nested-cli task 1.4).

use std::io::Write;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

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

/// A stderr the test reads back after `run` has its clone.
#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Vec<u8>>>);

impl Shared {
    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

impl Write for Shared {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(buffer)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

// The typed exit codes come with nested-cli task 2.4; until then the Debug form is compared.
fn same_code(code: ExitCode, expected: ExitCode) -> bool {
    format!("{code:?}") == format!("{expected:?}")
}

#[test]
fn scan_runs_on_the_fake_board() {
    let (mut stdout, stderr) = (Vec::new(), Shared::default());
    let code = dpaa2_cli::run(["dpaa2ctl", "scan"], FakeBoard, &mut stdout, stderr.clone());
    assert!(same_code(code, ExitCode::SUCCESS));
}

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

fn run_on(arguments: &[&str], provider: impl BoardProvider) -> (ExitCode, String, String) {
    let (mut stdout, stderr) = (Vec::new(), Shared::default());
    let code = dpaa2_cli::run(arguments, provider, &mut stdout, stderr.clone());
    (code, String::from_utf8(stdout).unwrap(), stderr.text())
}

#[test]
fn mc_wait_ready_reports_a_table() {
    let (code, stdout, stderr) = run_on(&["dpaa2ctl", "mc", "wait-ready"], FakeBoard);
    assert!(same_code(code, ExitCode::SUCCESS));
    assert_eq!(stderr, "");
    insta::assert_snapshot!(stdout);
}

#[test]
fn mc_wait_ready_reports_one_json_document() {
    let before = run_on(
        &["dpaa2ctl", "--format", "json", "mc", "wait-ready"],
        FakeBoard,
    );
    let after = run_on(
        &["dpaa2ctl", "mc", "wait-ready", "--format", "json"],
        FakeBoard,
    );
    assert_eq!(before.1, after.1);
    let (code, stdout, stderr) = after;
    assert!(same_code(code, ExitCode::SUCCESS));
    assert_eq!(stderr, "");
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "readiness");
    assert_eq!(document["schema_version"], 1);
    assert_eq!(document["ready"], true);
    insta::assert_snapshot!(stdout);
}

#[test]
fn a_flat_command_refuses_json_without_a_board() {
    let (code, stdout, stderr) = run_on(&["dpaa2ctl", "--format", "json", "scan"], NoBoard);
    assert!(same_code(code, ExitCode::from(2)));
    assert_eq!(stdout, "");
    assert_ne!(stderr, "");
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
