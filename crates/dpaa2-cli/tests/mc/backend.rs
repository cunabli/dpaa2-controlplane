//! `mc backend`, which answers without a board (nested-cli task 4.1).

use dpaa2_cli::error::exit::Exit;

use crate::common::{NoBoard, run_on};

#[test]
fn mc_backend_lists_each_family_route() {
    let (code, stdout, stderr) = run_on(&["dpaa2ctl", "mc", "backend"], NoBoard);
    assert_eq!(code, Exit::Done);
    assert_eq!(stderr, "");
    assert!(
        stdout.starts_with("backend: auto\n  FAMILY  BACKEND\n"),
        "{stdout}"
    );
    insta::assert_snapshot!("table", stdout);
}

#[test]
fn mc_backend_json_reuses_the_route_shape() {
    let (code, stdout, _) = run_on(&["dpaa2ctl", "--format", "json", "mc", "backend"], NoBoard);
    assert_eq!(code, Exit::Done);
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "backend");
    assert_eq!(document["backend"], "auto");
    insta::assert_snapshot!("json", stdout);
}

#[test]
fn a_forced_restool_backend_routes_every_family_to_restool() {
    let (code, stdout, _) = run_on(
        &[
            "dpaa2ctl",
            "mc",
            "backend",
            "--backend",
            "restool",
            "--format",
            "json",
        ],
        NoBoard,
    );
    assert_eq!(code, Exit::Done);
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["backend"], "restool");
    let routes = document["routes"].as_array().unwrap();
    assert!(routes.iter().any(|route| route["family"] == "dpni"));
    assert!(routes.iter().all(|route| route["backend"] == "restool"));
    let (_, table, _) = run_on(
        &["dpaa2ctl", "mc", "backend", "--backend", "restool"],
        NoBoard,
    );
    insta::assert_snapshot!("restool_table", table);
}
