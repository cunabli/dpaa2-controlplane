//! A run that converges: what it changed, each port's kernel name, what the prune passes found
//! and the capacity left for a reboot, and a second run that finds nothing to do
//! (nested-cli task 3.3).

use std::path::Path;

use dpaa2_api::contract::McControl;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::intent::compiled::dprc_default_options;
use dpaa2_api::plan::dprc::options_from_permissions;
use dpaa2_cli::error::exit::Exit;
use dpaa2_tools::link;

use super::super::plan::container_with;
use super::board::Kept;
use super::{ONE_PORT, aged, apply, fresh, json};
use crate::common::run_on;

const DISRUPTIVE: &[&str] = &["--allow", "disruptive"];

fn converged(board: &Kept, text: &str, options: &[&str]) -> serde_json::Value {
    let (code, stdout, stderr) = apply(board, "json", text, options);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{stderr}");
    json(&stdout)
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
fn a_second_run_on_the_converged_board_changes_nothing() {
    let board = Kept::new(fresh());
    let first = converged(&board, ONE_PORT, DISRUPTIVE);
    assert_ne!(first["changes"].as_array().unwrap().len(), 0);
    // A converged board needs no disruption: the default allowance converges it again.
    for options in [DISRUPTIVE, &[][..]] {
        let (code, stdout, _) = apply(&board, "table", ONE_PORT, options);
        assert_eq!(code, Exit::Done);
        assert!(
            stdout.starts_with("apply: converged\nbackend: auto\n"),
            "{stdout}"
        );
        assert!(stdout.contains("\nchanges: none\n"), "{stdout}");
    }
}

#[test]
fn the_changes_are_the_journal_by_board_id() {
    let board = Kept::new(fresh());
    let (_, stdout, _) = apply(&board, "table", ONE_PORT, DISRUPTIVE);
    assert_eq!(row(&stdout, "create   dpni.1"), "create dpni.1 - dprc.1");
    assert_eq!(row(&stdout, "connect"), "connect dpni.1 dpmac.4 dprc.1");
    assert_eq!(row(&stdout, "bind"), "bind dpni.1 - -");
    let connect = stdout.find("connect  dpni.1").unwrap();
    assert!(
        stdout.find("create   dpni.1").unwrap() < connect,
        "{stdout}"
    );
}

#[test]
fn a_kernel_name_that_differs_names_the_rename_command() {
    let board = Kept::new(fresh());
    let (code, stdout, _) = apply(&board, "table", ONE_PORT, DISRUPTIVE);
    assert_eq!(code, Exit::Done);
    assert_eq!(
        row(&stdout, "lan0"),
        "lan0 dpni.1 eth1 dpaa2ctl systemd service apply"
    );
}

#[test]
fn a_kernel_name_that_matches_names_no_command() {
    let board = Kept::new(fresh());
    let text = ONE_PORT.replace("port.lan0", "port.eth1");
    let (code, stdout, _) = apply(&board, "table", &text, DISRUPTIVE);
    assert_eq!(code, Exit::Done);
    assert_eq!(row(&stdout, "eth1"), "eth1 dpni.1 eth1 -");
    let document = converged(&board, &text, &[]);
    assert_eq!(document["ports"][0]["interface"], "eth1");
    assert_eq!(document["ports"][0]["rename_with"], serde_json::Value::Null);
}

#[test]
fn apply_writes_no_link_file_and_takes_no_link_option() {
    let directory =
        std::env::temp_dir().join(format!("dpaa2ctl-apply-links-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let directory_text = directory.display().to_string();
    for option in [&["--no-link"][..], &["--link-dir", &directory_text][..]] {
        let mut arguments = vec!["dpaa2ctl", "intent", "apply"];
        arguments.extend_from_slice(option);
        let (code, _, stderr) = run_on(&arguments, Kept::new(fresh()));
        assert_eq!(code, Exit::Usage, "{stderr}");
    }
    // The port needs renaming, and the run still names the command rather than acting.
    let board = Kept::new(fresh());
    let (code, stdout, _) = apply(&board, "table", ONE_PORT, DISRUPTIVE);
    assert_eq!(code, Exit::Done);
    assert!(
        stdout.contains("dpaa2ctl systemd service apply"),
        "{stdout}"
    );
    assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 0);
    assert!(
        !Path::new(link::RUNTIME_NETWORK_DIR)
            .join("lan0.link")
            .exists()
    );
    std::fs::remove_dir(&directory).unwrap();
    // Nothing reached the kernel's driver seams beyond the dpni bind the passes make.
    assert!(
        board
            .0
            .observe()
            .unwrap()
            .dpnis
            .iter()
            .all(|dpni| dpni.netdev.is_some())
    );
}

#[test]
fn an_aged_board_converges_on_its_free_counts() {
    let board = Kept::new(aged());
    let (code, stdout, stderr) = apply(&board, "table", ONE_PORT, DISRUPTIVE);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{stderr}");
    snapshot!("aged_table", stdout);
    let (code, stdout, _) = apply(&board, "table", ONE_PORT, &[]);
    assert_eq!(code, Exit::Done);
    assert!(stdout.contains("\nchanges: none\n"), "{stdout}");
}

#[test]
fn capacity_above_the_need_is_left_for_a_reboot() {
    let board = Kept::new(fresh());
    let _ = converged(&board, ONE_PORT, DISRUPTIVE);
    // The port leaves the intent: its dpni goes under prune, its pool companions stay.
    let (code, stdout, stderr) = apply(&board, "table", "", &["--prune", "--allow", "disruptive"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{stderr}");
    snapshot!("clean_on_reboot_table", stdout);
}

#[test]
fn an_undeclared_container_is_kept_without_prune() {
    let options = options_from_permissions(&dprc_default_options());
    let board = Kept::new(fresh().with_container(DprcId::new(3), container_with("old", options)));
    let (code, stdout, _) = apply(&board, "table", ONE_PORT, DISRUPTIVE);
    assert_eq!(code, Exit::Done);
    assert_eq!(row(&stdout, "dprc.3"), "dprc.3 candidate kept");
    assert!(board.0.observe_container(DprcId::new(3)).unwrap().is_some());
}

#[test]
fn the_backend_line_names_a_forced_backend() {
    let board = Kept::new(fresh());
    let (_, stdout, _) = apply(&board, "table", ONE_PORT, DISRUPTIVE);
    assert!(stdout.contains("\nbackend: auto\n"), "{stdout}");
    let options = ["--backend", "restool", "--allow", "disruptive"];
    let document = converged(&Kept::new(fresh()), ONE_PORT, &options);
    assert_eq!(document["backend"], "restool");
    let routes = document["routes"].as_array().unwrap();
    assert!(routes.iter().all(|route| route["backend"] == "restool"));
}

#[test]
fn an_undeclared_container_is_destroyed_under_prune_and_the_disruptive_allowance() {
    let options = options_from_permissions(&dprc_default_options());
    let prune = ["--prune", "--allow", "disruptive"];
    for format in ["table", "json"] {
        let board =
            Kept::new(fresh().with_container(DprcId::new(3), container_with("old", options)));
        let (code, stdout, stderr) = apply(&board, format, "", &prune);
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{stderr}");
        assert!(board.0.observe_container(DprcId::new(3)).unwrap().is_none());
        if format == "table" {
            assert_eq!(row(&stdout, "dprc.3"), "dprc.3 candidate destroy");
        }
        snapshot!(format!("pruned_{format}"), stdout);
    }
}
