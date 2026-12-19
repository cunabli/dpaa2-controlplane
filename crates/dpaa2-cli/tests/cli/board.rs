//! The board's device: every command that needs the board is refused before any act when the
//! root container's device does not open (nested-cli task 5.5.1).

use dpaa2_cli::board::SystemBoard;
use dpaa2_cli::error::exit::Exit;

use crate::common::board::ONE_PORT;
use crate::common::{intent_file, run_on};
use crate::help::all_pages;
use crate::layout::FLAT;

/// The commands that never seat the board.
const BOARD_FREE: [&str; 2] = ["intent check", "mc backend"];

/// A root whose device no board carries, so nothing past the failed open can happen.
const ROOT: &str = "dprc.4094";

/// Every command in the tree that has no command below it, flat commands aside, as its words.
fn leaves() -> Vec<String> {
    let paths: Vec<String> = all_pages().into_iter().map(|(path, _)| path).collect();
    paths
        .iter()
        .filter(|path| *path != "root" && !FLAT.contains(&path.as_str()))
        .filter(|path| {
            let parent = format!("{path}__");
            !paths.iter().any(|other| other.starts_with(&parent))
        })
        .map(|path| path.replace("__", " "))
        .collect()
}

#[test]
fn a_board_command_is_refused_when_the_device_does_not_open() {
    let leaves = leaves();
    for free in BOARD_FREE {
        assert!(
            leaves.iter().any(|leaf| leaf == free),
            "{free} is not a command"
        );
    }
    let config = intent_file(ONE_PORT);
    let links = std::env::temp_dir().join(format!("dpaa2ctl-board-{}", std::process::id()));
    let links = links.display().to_string();
    for leaf in leaves
        .iter()
        .filter(|leaf| !BOARD_FREE.contains(&leaf.as_str()))
    {
        for backend in ["auto", "restool"] {
            let mut arguments = vec!["dpaa2ctl", "--format", "json", "--backend", backend];
            arguments.extend(["--root", ROOT, "--config", &config]);
            arguments.extend(leaf.split(' '));
            let object;
            if let ["object", family, "show"] = leaf.split(' ').collect::<Vec<_>>()[..] {
                object = format!("{family}.1");
                arguments.push(&object);
            }
            if leaf.starts_with("systemd ") {
                arguments.extend(["--link-dir", &links]);
            }
            let (code, stdout, stderr) = run_on(&arguments, SystemBoard);
            assert_eq!(code, Exit::Refused, "{leaf} {backend}: {stdout}{stderr}");
            let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
            assert_eq!(document["kind"], "error", "{leaf} {backend}");
            assert_eq!(document["errors"].as_array().unwrap().len(), 1, "{leaf}");
            assert_eq!(document["errors"][0]["code"], "E0416", "{leaf} {backend}");
            assert_eq!(document["errors"][0]["object"], "/dev/dprc.4094", "{leaf}");
        }
    }
    assert!(!std::path::Path::new(&links).exists());
}
