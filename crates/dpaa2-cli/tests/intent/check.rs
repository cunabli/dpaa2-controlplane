//! `intent check` with no board (nested-cli task 3.1).

use dpaa2_cli::error::exit::Exit;

use crate::common::{NoBoard, run_on};

const VALID: &str = "tests/intent/fixtures/one-port.toml";
const INVALID: &str = "tests/intent/fixtures/unknown-tenant.toml";

#[test]
fn a_valid_file_reports_a_table() {
    let (code, stdout, stderr) =
        run_on(&["dpaa2ctl", "intent", "check", "--intent", VALID], NoBoard);
    assert_eq!(code, Exit::Done);
    assert_eq!(stderr, "");
    insta::assert_snapshot!("table", stdout);
}

#[test]
fn a_valid_file_reports_one_json_document() {
    let (code, stdout, stderr) = run_on(
        &[
            "dpaa2ctl", "--format", "json", "intent", "check", "--intent", VALID,
        ],
        NoBoard,
    );
    assert_eq!(code, Exit::Done);
    assert_eq!(stderr, "");
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "intent_validity");
    assert_eq!(document["file"], VALID);
    assert_eq!(document["valid"], true);
    insta::assert_snapshot!("json", stdout);
}

#[test]
fn an_invalid_file_is_refused_with_its_code_on_stderr() {
    let (code, stdout, stderr) = run_on(
        &["dpaa2ctl", "intent", "check", "--intent", INVALID],
        NoBoard,
    );
    assert_eq!(code, Exit::Refused);
    assert_eq!(stdout, "");
    assert!(stderr.starts_with("error[E0100]: "), "{stderr}");
    insta::assert_snapshot!("error_table", stderr);
}

#[test]
fn an_invalid_file_is_refused_as_one_error_document() {
    let (code, stdout, stderr) = run_on(
        &[
            "dpaa2ctl", "--format", "json", "intent", "check", "--intent", INVALID,
        ],
        NoBoard,
    );
    assert_eq!(code, Exit::Refused);
    assert_eq!(stderr, "");
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["errors"][0]["code"], "E0100");
    insta::assert_snapshot!("error_json", stdout);
}

#[test]
fn a_missing_file_is_refused_as_a_host_failure() {
    let (code, stdout, stderr) = run_on(
        &[
            "dpaa2ctl",
            "intent",
            "check",
            "--intent",
            "tests/intent/fixtures/no-such-file.toml",
        ],
        NoBoard,
    );
    assert_eq!(code, Exit::Refused);
    assert_eq!(stdout, "");
    assert!(stderr.starts_with("error[E0002]: "), "{stderr}");
}

#[test]
fn the_intent_option_is_not_global() {
    let (code, stdout, _) = run_on(&["dpaa2ctl", "mc", "wait-ready", "--intent", "x"], NoBoard);
    assert_eq!(code, Exit::Usage);
    assert_eq!(stdout, "");
}
