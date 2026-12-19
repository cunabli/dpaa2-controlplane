//! `mc wait-ready` on the fake board (nested-cli task 1.4).

use dpaa2_api::core::error::Error;
use dpaa2_cli::error::exit::Exit;

use dpaa2_api::contract::fake::FakeBackend;

use crate::common::{BoardOf, FailingBoard, FakeBoard, UnseatedBoard, only_basic_styles, run_on};

#[test]
fn mc_wait_ready_reports_a_table() {
    let (code, stdout, stderr) = run_on(&["dpaa2ctl", "mc", "wait-ready"], FakeBoard);
    assert_eq!(code, Exit::Done);
    assert_eq!(stderr, "");
    insta::assert_snapshot!("table", stdout);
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
    assert_eq!(code, Exit::Done);
    assert_eq!(stderr, "");
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "readiness");
    assert_eq!(document["schema_version"], 1);
    assert_eq!(document["ready"], true);
    insta::assert_snapshot!("json", stdout);
}

/// A board whose every observation fails, so the MC never answers.
fn silent() -> FakeBackend {
    FakeBackend::new().with_observe_refusal(|| Error::Backend("the MC is not answering".to_owned()))
}

/// A board that never answers is a no, exit 1, with the readiness report and no error report
/// (nested-cli task 4.1).
#[test]
fn a_board_that_never_answers_reports_not_ready() {
    let (code, stdout, stderr) = run_on(
        &["dpaa2ctl", "mc", "wait-ready", "--timeout", "0"],
        BoardOf(silent),
    );
    assert_eq!(code, Exit::No);
    assert_eq!(code as u8, 1);
    assert!(!stderr.contains("error["), "{stderr}");
    insta::assert_snapshot!("not_ready_table", stdout);

    let (code, stdout, stderr) = run_on(
        &[
            "dpaa2ctl",
            "--format",
            "json",
            "mc",
            "wait-ready",
            "--timeout",
            "0",
        ],
        BoardOf(silent),
    );
    assert_eq!(code, Exit::No);
    assert!(!stderr.contains("error["), "{stderr}");
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "readiness");
    assert_eq!(document["ready"], false);
    insta::assert_snapshot!("not_ready_json", stdout);
}

fn refused() -> Error {
    Error::McStatus { status: 0x4 }
}

fn busy() -> Error {
    Error::PortalBusy {
        attempts: 3,
        detail: "the portal is held".to_owned(),
    }
}

#[test]
fn a_firmware_refusal_is_a_coded_block_on_stderr() {
    let (code, stdout, stderr) = run_on(&["dpaa2ctl", "mc", "wait-ready"], FailingBoard(refused));
    assert_eq!(code, Exit::Refused);
    assert_eq!(stdout, "");
    assert!(
        stderr.starts_with("error[E0400]: firmware-refused: "),
        "{stderr}"
    );
    insta::assert_snapshot!("error_table", stderr);
}

#[test]
fn a_firmware_refusal_is_one_error_document_with_its_status() {
    let (code, stdout, stderr) = run_on(
        &["dpaa2ctl", "--format", "json", "mc", "wait-ready"],
        FailingBoard(refused),
    );
    assert_eq!(code, Exit::Refused);
    assert_eq!(stderr, "");
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "error");
    assert_eq!(document["schema_version"], 1);
    assert_eq!(document["errors"][0]["code"], "E0400");
    assert_eq!(document["errors"][0]["firmware_status"], 4);
    insta::assert_snapshot!("error_json", stdout);
}

#[test]
fn an_error_without_a_firmware_status_has_a_null_one() {
    let (code, stdout, _) = run_on(
        &["dpaa2ctl", "--format", "json", "mc", "wait-ready"],
        FailingBoard(busy),
    );
    assert_eq!(code, Exit::Refused);
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["errors"][0]["code"], "E0402");
    assert_eq!(
        document["errors"][0]["firmware_status"],
        serde_json::Value::Null
    );
}

#[test]
fn an_unseated_board_is_a_coded_failure_with_a_clean_stdout() {
    let board = || UnseatedBoard("No such file or directory");
    let (code, stdout, stderr) = run_on(&["dpaa2ctl", "mc", "wait-ready"], board());
    assert_eq!(code, Exit::Refused);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "error[E0416]: board-not-accessible: /dev/dprc.1 could not be read: \
         No such file or directory\n  object: /dev/dprc.1\n"
    );
    let (code, stdout, stderr) = run_on(
        &["dpaa2ctl", "--format", "json", "mc", "wait-ready"],
        board(),
    );
    assert_eq!(code, Exit::Refused);
    assert_eq!(stderr, "");
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "error");
    assert_eq!(document["errors"][0]["code"], "E0416");
}

#[test]
fn forced_color_paints_the_error_prefix_from_stderr() {
    let (_, _, stderr) = run_on(
        &["dpaa2ctl", "--color", "always", "mc", "wait-ready"],
        FailingBoard(refused),
    );
    assert!(
        stderr.starts_with("\x1b[1m\x1b[31merror[E0400]\x1b[0m: "),
        "{stderr:?}"
    );
    assert!(only_basic_styles(&stderr), "{stderr:?}");
}
