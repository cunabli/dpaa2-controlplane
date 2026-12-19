//! The board witness build's hold before child population: its warnings reach the invocation's
//! stderr, and a malformed value refuses before any command (R23; ADR-0024).

use dpaa2_cli::board::BoardProvider;
use dpaa2_cli::error::exit::Exit;
use dpaa2_cli::report::color::TerminalFacts;

use super::board::Kept;
use super::{ONE_PORT, fresh};
use crate::common::{NoBoard, intent_file, run_with};

/// Runs `intent apply` of one port in `format` on `board` with the hold variable set to `value`.
fn held(board: impl BoardProvider, format: &str, value: &str) -> (Exit, String, String) {
    let file = intent_file(ONE_PORT);
    let arguments = [
        "dpaa2ctl",
        "--format",
        format,
        "intent",
        "apply",
        "--config",
        &file,
        "--allow",
        "disruptive",
    ];
    let terminal = TerminalFacts {
        test_hold: Some(value.to_owned()),
        ..TerminalFacts::default()
    };
    run_with(&arguments, &terminal, board)
}

#[test]
fn the_hold_warns_on_the_injected_stderr() {
    let (code, _, stderr) = held(Kept::new(fresh()), "table", "1");
    assert_eq!(code, Exit::Done, "{stderr}");
    let pausing = stderr.find("TEST HOLD: pausing 1s before child population");
    let resumed = stderr.find("TEST HOLD: resumed after 1s");
    assert!(pausing.is_some() && pausing < resumed, "{stderr}");
}

#[test]
fn a_malformed_hold_is_refused_before_any_command() {
    for format in ["table", "json"] {
        // The board panics if asked for, so the refusal reads nothing from it.
        let (code, stdout, stderr) = held(NoBoard, format, "junk");
        assert_eq!(code, Exit::Refused, "{stderr}");
        let report = if format == "json" { stdout } else { stderr };
        assert!(report.contains("E0006"), "{report}");
        assert!(report.contains("test-hold-invalid"), "{report}");
    }
}
