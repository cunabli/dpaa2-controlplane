//! `intent status` on a fake board that outlives a run (nested-cli task 3.4).
//!
//! Every table run here is checked for a Rust debug form and a process reference.

use dpaa2_api::contract::McControl;
use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::families::pool_lifecycle::RawDriver;
use dpaa2_api::intent::compiled::dprc_default_options;
use dpaa2_api::plan::dprc::options_from_permissions;
use dpaa2_api::testkit::ref_inventory;
use dpaa2_cli::error::exit::Exit;
use dpaa2_tools::orchestration::passes;
use dpaa2_tools::orchestration::run::Run;

use super::apply::board::Kept;
use super::apply::{ONE_PORT, ROUTER, apply, fresh, json};
use super::plan::changes::{DECLARED, READ_BACK, asserted, other_mac};
use super::plan::{assert_plain_words, compiled, container_with, disruptive, intent_file};
use crate::common::board::{seed_on, with_ports};
use crate::common::run_on;

/// Two ports the kernel terminates.
const TWO_PORTS: &str = "[port.lan0]\ndpmac = \"dpmac.4\"\nrate = 25000\ntenant = \"kernel\"\n\
    [port.lan1]\ndpmac = \"dpmac.5\"\nrate = 25000\ntenant = \"kernel\"\n";

/// Runs `intent status` on `board` with `text` as the intent.
fn status(board: &Kept, format: &str, text: &str) -> (Exit, String, String) {
    let file = intent_file(text);
    let arguments = [
        "dpaa2ctl", "--format", format, "intent", "status", "--config", &file,
    ];
    let (code, stdout, stderr) = run_on(&arguments, board.clone());
    if format == "table" {
        assert_plain_words(&stdout);
    }
    (code, stdout, stderr)
}

/// A board on which `intent apply` converged `text`.
fn converged(text: &str) -> Kept {
    let board = Kept::new(fresh());
    let (code, _, stderr) = apply(&board, "json", text, &["--allow", "disruptive"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{stderr}");
    board
}

/// Each row's cells as one line, for a row the test names.
fn row(table: &str, start: &str) -> String {
    table
        .lines()
        .find(|line| line.trim_start().starts_with(start))
        .unwrap_or_else(|| panic!("no row starting {start} in {table}"))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn a_converged_port_under_a_default_name_is_converged() {
    let board = converged(ONE_PORT);
    let (code, stdout, stderr) = status(&board, "table", ONE_PORT);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{stderr}");
    assert!(
        stdout.starts_with("status: converged\nbackend: auto\n"),
        "{stdout}"
    );
    assert_eq!(
        row(&stdout, "lan0"),
        "lan0 dpni.1 dpmac.4 bound eth1 dpaa2ctl systemd service apply"
    );
    assert!(stdout.contains("\nchanges: none\n"), "{stdout}");
    assert!(stdout.ends_with("\npending_rebind: none\n"), "{stdout}");
    insta::assert_snapshot!("table", stdout);
}

#[test]
fn a_converged_board_is_one_json_document() {
    let board = converged(ONE_PORT);
    let (code, stdout, stderr) = status(&board, "json", ONE_PORT);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{stderr}");
    let document = json(&stdout);
    assert_eq!(document["kind"], "intent_status");
    assert_eq!(document["schema_version"], 1);
    assert_eq!(document["status"], "converged");
    assert_eq!(document["ports"][0]["state"], "bound");
    assert_eq!(document["ports"][0]["interface"], "eth1");
    assert_eq!(document["changes"], serde_json::json!([]));
    insta::assert_snapshot!("json", stdout);
}

#[test]
fn a_board_apply_converged_is_converged_with_no_changes() {
    for text in [ONE_PORT, TWO_PORTS] {
        let board = converged(text);
        let (code, stdout, _) = status(&board, "json", text);
        assert_eq!(code, Exit::Done, "{stdout}");
        let document = json(&stdout);
        assert_eq!(document["status"], "converged");
        assert_eq!(document["changes"], serde_json::json!([]));
        assert_eq!(document["assertions"], serde_json::json!([]));
    }
}

#[test]
fn a_diverged_board_answers_no_without_an_error() {
    let board = converged(ONE_PORT);
    let (code, stdout, stderr) = status(&board, "table", TWO_PORTS);
    assert_eq!((code, stderr.as_str()), (Exit::No, ""), "{stderr}");
    assert!(
        stdout.starts_with("status: diverged\nbackend: auto\n"),
        "{stdout}"
    );
    assert!(!stdout.contains("error"), "{stdout}");
    assert_eq!(row(&stdout, "lan1"), "lan1 - dpmac.5 absent - -");
    insta::assert_snapshot!("diverged_table", stdout);
    let (code, stdout, stderr) = status(&board, "json", TWO_PORTS);
    assert_eq!((code, stderr.as_str()), (Exit::No, ""), "{stderr}");
    let document = json(&stdout);
    assert_eq!(document["kind"], "intent_status");
    assert_eq!(document["status"], "diverged");
    assert!(document.get("errors").is_none(), "{document}");
    insta::assert_snapshot!("diverged_json", stdout);
}

#[test]
fn the_changes_are_the_rows_the_plan_shows_for_the_ports() {
    let board = converged(ONE_PORT);
    let (_, stdout, _) = status(&board, "json", TWO_PORTS);
    let changes = json(&stdout)["changes"].clone();
    assert_ne!(changes, serde_json::json!([]));
    let file = intent_file(TWO_PORTS);
    let arguments = [
        "dpaa2ctl", "--format", "json", "intent", "plan", "--config", &file,
    ];
    let (code, stdout, _) = run_on(&arguments, board.clone());
    assert_eq!(code, Exit::Done);
    // The plan also shows the passes status does not answer for: the ports' rows are the
    // ones that come from a port.
    let planned: Vec<serde_json::Value> = json(&stdout)["changes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|change| change["from"]["kind"] == "port")
        .cloned()
        .collect();
    assert_eq!(changes, serde_json::Value::Array(planned));
}

#[test]
fn a_pending_rebind_is_a_row_that_leaves_the_answer() {
    let board = Kept::new(fresh().with_bound_dprc(DprcId::new(2), RawDriver::from("vfio-fsl-mc")));
    let plan = compiled(&board.0, ROUTER).plan;
    passes::converge_containers(
        &plan,
        &Run::new(&*board.0, &*board.0, FakeBackend::DEFAULT_ROOT),
        disruptive(),
    )
    .unwrap();
    let (code, stdout, stderr) = status(&board, "table", ROUTER);
    assert_eq!(stderr, "");
    assert_eq!(code, Exit::Done, "{stdout}");
    assert_eq!(
        row(&stdout, "dprc.2"),
        "dprc.2 router dpaa2ctl intent apply --allow=disruptive"
    );
    insta::assert_snapshot!("pending_rebind_table", stdout);
    let (_, stdout, _) = status(&board, "json", ROUTER);
    let document = json(&stdout);
    assert_eq!(
        document["pending_rebind"][0]["rebind_with"],
        serde_json::json!(["dpaa2ctl", "intent", "apply", "--allow=disruptive"])
    );
}

#[test]
fn a_refused_intent_is_refused_with_its_code() {
    let board = Kept::new(fresh());
    let refused = "[port.lan0]\ndpmac = \"dpmac.2\"\nrate = 10000\ntenant = \"kernel\"\n";
    let (code, stdout, stderr) = status(&board, "table", refused);
    assert_eq!(code, Exit::Refused);
    assert_eq!(stdout, "");
    assert!(stderr.starts_with("error[E01"), "{stderr}");
    let (code, stdout, _) = status(&board, "json", refused);
    assert_eq!(code, Exit::Refused);
    assert_eq!(json(&stdout)["kind"], "error");
}

#[test]
fn an_unreadable_rebind_check_fails_with_the_library_code() {
    // Two containers carry the router's label, so the rebind check cannot tell which one is
    // the router's and refuses; compiling and observing the board still succeed.
    let options = || options_from_permissions(&dprc_default_options());
    let board = Kept::new(
        fresh()
            .with_container(DprcId::new(2), container_with("router", options()))
            .with_container(DprcId::new(3), container_with("router", options())),
    );
    let text = format!("{ROUTER}{ONE_PORT}");
    let (code, stdout, stderr) = status(&board, "table", &text);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""), "{stderr}");
    assert!(
        stderr.starts_with("error[E0100]: invalid-intent: "),
        "{stderr}"
    );
    assert!(!stderr.contains("WARN"), "{stderr}");
    let (code, stdout, _) = status(&board, "json", &text);
    assert_eq!(code, Exit::Refused);
    assert_eq!(json(&stdout)["errors"][0]["code"], "E0100");
}

#[test]
fn an_asserted_mac_the_board_does_not_hold_is_diverged() {
    let board = Kept::new(other_mac());
    let (code, stdout, stderr) = status(&board, "table", &asserted());
    assert_eq!((code, stderr.as_str()), (Exit::No, ""), "{stderr}");
    assert!(stdout.starts_with("status: diverged\n"), "{stdout}");
    assert_eq!(
        row(&stdout, "lan0  mac"),
        format!("lan0 mac {DECLARED} {READ_BACK}")
    );
    assert!(stdout.contains("\nassertions: 1\n"), "{stdout}");
    let (code, stdout, stderr) = status(&board, "json", &asserted());
    assert_eq!((code, stderr.as_str()), (Exit::No, ""), "{stderr}");
    let document = json(&stdout);
    assert_eq!(document["kind"], "intent_status");
    assert!(document.get("errors").is_none(), "{document}");
    assert_eq!(document["assertions"][0]["field"], "mac");
}

/// Every container id `value` names, anywhere in the document.
fn containers_named(value: &serde_json::Value, named: &mut Vec<String>) {
    match value {
        serde_json::Value::String(text) if text.starts_with("dprc.") => named.push(text.clone()),
        serde_json::Value::Array(items) => {
            for item in items {
                containers_named(item, named);
            }
        }
        serde_json::Value::Object(fields) => {
            for field in fields.values() {
                containers_named(field, named);
            }
        }
        _ => {}
    }
}

// A run opened at dprc.5 converges there, and plan and status then find nothing to do
// (object-mutations task 3.9.3). The fake refuses any act sent to a container it does not hold.
#[test]
fn on_another_root_apply_then_plan_and_status_find_nothing_to_do() {
    let root = DprcId::new(5);
    let board = with_ports(
        FakeBackend::new()
            .with_root(root)
            .with_inventory(ref_inventory(16)),
    );
    let board = seed_on(board, root, Family::Dpbp, 0, 16, false);
    let board = seed_on(board, root, Family::Dpmcp, 16, 64, false);
    let board = Kept::on(seed_on(board, root, Family::Dpcon, 80, 64, false), root);
    let text = format!(
        "{ROUTER}{ONE_PORT}[link.l0]\ninterface_a = \"kernel\"\ninterface_b = \"router\"\n"
    );
    let on_root = ["--root", "dprc.5"];
    let run = |verb: &str| {
        let file = intent_file(&text);
        let mut arguments = vec!["dpaa2ctl", "--format", "json"];
        arguments.extend_from_slice(&on_root);
        arguments.extend_from_slice(&["intent", verb, "--config", &file]);
        let (code, stdout, stderr) = run_on(&arguments, board.clone());
        assert_eq!(
            (code, stderr.as_str()),
            (Exit::Done, ""),
            "{verb}: {stdout}"
        );
        json(&stdout)
    };

    let (code, stdout, stderr) = apply(
        &board,
        "json",
        &text,
        &["--allow", "disruptive", "--root", "dprc.5"],
    );
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{stdout}");
    let applied = json(&stdout);

    let planned = run("plan");
    assert_eq!(planned["changes"], serde_json::json!([]), "{planned}");
    for document in [&applied, &planned] {
        let mut named = Vec::new();
        containers_named(document, &mut named);
        assert!(named.iter().any(|id| id == "dprc.5"), "{document}");
    }
    let status = run("status");
    assert_eq!(status["status"], "converged", "{status}");
    assert_eq!(status["changes"], serde_json::json!([]), "{status}");

    let children = board.0.observe_containers().unwrap();
    for document in [&applied, &planned, &status] {
        let mut named = Vec::new();
        containers_named(document, &mut named);
        for id in named {
            let child = children.keys().any(|child| child.to_string() == id);
            assert!(
                id == "dprc.5" || child,
                "{id} is neither the root nor a child: {document}"
            );
        }
    }
}
