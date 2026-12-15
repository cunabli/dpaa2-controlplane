//! `--explain`: a catalogue entry as a report, without a command or a board
//! (nested-cli task 2.4; nested-cli design D7).

use dpaa2_cli::error::exit::Exit;

use crate::common::{NoBoard, only_basic_styles, run_on};

#[test]
fn explain_writes_the_entry_as_a_table() {
    let (code, stdout, stderr) = run_on(&["dpaa2ctl", "--explain", "E0001"], NoBoard);
    assert_eq!(code, Exit::Done);
    assert_eq!(stderr, "");
    assert!(
        stdout
            .bytes()
            .all(|b| b == b'\n' || (b' '..=b'~').contains(&b)),
        "{stdout:?}"
    );
    insta::assert_snapshot!("table", stdout);
}

#[test]
fn explain_writes_one_json_document() {
    let (code, stdout, stderr) = run_on(
        &["dpaa2ctl", "--format", "json", "--explain", "E0001"],
        NoBoard,
    );
    assert_eq!(code, Exit::Done);
    assert_eq!(stderr, "");
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "error_code");
    assert_eq!(document["schema_version"], 1);
    assert_eq!(document["code"], "E0001");
    assert_eq!(document["name"], "unclassified");
    insta::assert_snapshot!("json", stdout);
}

#[test]
fn an_unknown_code_is_a_usage_error() {
    let (code, stdout, stderr) = run_on(&["dpaa2ctl", "--explain", "E9999"], NoBoard);
    assert_eq!(code, Exit::Usage);
    assert_eq!(stdout, "");
    assert!(
        stderr.contains("the error catalogue has no code E9999"),
        "{stderr}"
    );
}

#[test]
fn explain_with_a_command_is_a_usage_error() {
    for arguments in [
        ["dpaa2ctl", "--explain", "E0001", "mc", "wait-ready"],
        ["dpaa2ctl", "mc", "wait-ready", "--explain", "E0001"],
    ] {
        let (code, stdout, stderr) = run_on(&arguments, NoBoard);
        assert_eq!(code, Exit::Usage, "{arguments:?}");
        assert_eq!(stdout, "");
        assert!(stderr.contains("--explain takes no command"), "{stderr}");
    }
}

#[test]
fn forced_color_keeps_explain_to_basic_styles() {
    let (code, stdout, _) = run_on(
        &["dpaa2ctl", "--color", "always", "--explain", "E0001"],
        NoBoard,
    );
    assert_eq!(code, Exit::Done);
    assert!(only_basic_styles(&stdout), "{stdout:?}");
    let (code, _, error) = run_on(
        &["dpaa2ctl", "--color", "always", "--explain", "E9999"],
        NoBoard,
    );
    assert_eq!(code, Exit::Usage);
    assert!(only_basic_styles(&error), "{error:?}");
}
