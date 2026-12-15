//! `mc wait-ready` on the fake board (nested-cli task 1.4).

use std::process::ExitCode;

use crate::common::{FakeBoard, run_on, same_code};

#[test]
fn mc_wait_ready_reports_a_table() {
    let (code, stdout, stderr) = run_on(&["dpaa2ctl", "mc", "wait-ready"], FakeBoard);
    assert!(same_code(code, ExitCode::SUCCESS));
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
    assert!(same_code(code, ExitCode::SUCCESS));
    assert_eq!(stderr, "");
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "readiness");
    assert_eq!(document["schema_version"], 1);
    assert_eq!(document["ready"], true);
    insta::assert_snapshot!("json", stdout);
}
