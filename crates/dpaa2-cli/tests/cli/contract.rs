//! Every command has a JSON snapshot, so the floor's schema vet covers every document kind
//! (nested-cli task 2.3; nested-cli design D6).
//!
//! A command's JSON snapshot is named after its command path: the path words joined by `__`,
//! dashes as underscores, then `__json.snap`, under `tests/<parent>/snapshots/`. For
//! `mc wait-ready` that is `tests/mc/snapshots/mc__wait_ready__json.snap`.

use std::path::{Path, PathBuf};

// The flat commands have no JSON snapshot at their path; this list goes at nested-cli task 5.9.
const FLAT: [&str; 5] = ["scan", "ensure", "wait-ready", "status", "dry-run"];

const PARENTS: [&str; 4] = ["intent", "object", "mc", "systemd"];

fn tests() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

/// Every leaf command below `command` whose JSON snapshot is missing under `tests`, as its
/// command path.
fn missing_snapshots(command: &clap::Command, path: &[&str], tests: &Path) -> Vec<String> {
    let mut missing = Vec::new();
    for child in command.get_subcommands() {
        let name = child.get_name();
        if path.is_empty() && FLAT.contains(&name) {
            continue;
        }
        let mut child_path = path.to_vec();
        child_path.push(name);
        if child.has_subcommands() || (path.is_empty() && PARENTS.contains(&name)) {
            missing.extend(missing_snapshots(child, &child_path, tests));
            continue;
        }
        let file = format!("{}__json.snap", child_path.join("__").replace('-', "_"));
        if !tests
            .join(child_path[0])
            .join("snapshots")
            .join(file)
            .is_file()
        {
            missing.push(child_path.join(" "));
        }
    }
    missing
}

#[test]
fn every_command_has_a_json_snapshot() {
    let missing = missing_snapshots(&dpaa2_cli::command(), &[], &tests());
    assert!(
        missing.is_empty(),
        "commands without a JSON snapshot: {missing:?}"
    );
}

#[test]
fn the_snapshot_walk_names_a_command_without_one() {
    let tree = clap::Command::new("dpaa2ctl")
        .subcommand(clap::Command::new("scan"))
        .subcommand(
            clap::Command::new("mc")
                .subcommand(clap::Command::new("wait-ready"))
                .subcommand(clap::Command::new("no-such-command")),
        );
    let missing = missing_snapshots(&tree, &[], &tests());
    assert_eq!(missing, ["mc no-such-command"]);
}
