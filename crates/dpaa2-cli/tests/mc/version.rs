//! `mc version` on the fake board (nested-cli task 4.1).

use dpaa2_cli::error::exit::Exit;

use crate::common::{FakeBoard, run_on};

#[test]
fn mc_version_names_the_firmware_and_the_built_for_one() {
    let (code, stdout, stderr) = run_on(&["dpaa2ctl", "mc", "version"], FakeBoard);
    assert_eq!(code, Exit::Done);
    assert_eq!(stderr, "");
    insta::assert_snapshot!("table", stdout);
}

#[test]
fn mc_version_carries_the_three_numbers_in_json() {
    let (code, stdout, stderr) = run_on(
        &["dpaa2ctl", "mc", "version", "--format", "json"],
        FakeBoard,
    );
    assert_eq!(code, Exit::Done);
    assert_eq!(stderr, "");
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "firmware_version");
    let ten_thirty_nine = serde_json::json!({"major": 10, "minor": 39, "revision": 0});
    assert_eq!(document["firmware"], ten_thirty_nine);
    assert_eq!(document["built_for"], ten_thirty_nine);
    insta::assert_snapshot!("json", stdout);
}
