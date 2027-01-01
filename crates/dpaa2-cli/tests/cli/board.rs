//! The board's device: every command that needs the board is refused before any act when the
//! root container's device does not open (nested-cli task 5.5.1), the verbs that change it
//! included (object-mutations task 1.2).

use clap::error::{ContextKind, ContextValue, ErrorKind};
use dpaa2_cli::board::SystemBoard;
use dpaa2_cli::error::exit::Exit;

use crate::common::board::ONE_PORT;
use crate::common::{NoBoard, intent_file, run_on};
use crate::help::all_pages;

/// The commands that never seat the board.
const BOARD_FREE: [&str; 2] = ["intent check", "mc backend"];

/// A root whose device no board carries, so nothing past the failed open can happen.
const ROOT: &str = "dprc.4094";

/// Every command in the tree that has no command below it, as its words.
fn leaves() -> Vec<String> {
    let paths: Vec<String> = all_pages().into_iter().map(|(path, _)| path).collect();
    paths
        .iter()
        .filter(|path| *path != "root")
        .filter(|path| {
            let parent = format!("{path}__");
            !paths.iter().any(|other| other.starts_with(&parent))
        })
        .map(|path| path.replace("__", " "))
        .collect()
}

/// One sample value per argument name, given when a command line needs that argument.
const SAMPLES: [(&str, &str); 14] = [
    ("label", "spare"),
    ("method", "mac"),
    ("num_queues", "1"),
    ("num_priorities", "1"),
    ("engine", "compression"),
    ("priority", "1"),
    ("priorities", "1,2"),
    ("num_ifs", "2"),
    ("tx_priorities", "1"),
    ("to", "dprc.2"),
    ("from", "dprc.2"),
    ("driver", "kernel"),
    ("peer", "dpmac.1"),
    ("other", "dpci.2"),
];

/// The words `leaf` takes after its path so the command line parses: each argument clap names
/// missing, one at a time, takes its sample, the object positional takes `<family>.1` and the
/// interface positional `<family>.1.0`.
fn operands(root: &clap::Command, leaf: &str) -> Vec<String> {
    let path: Vec<&str> = leaf.split(' ').collect();
    let command = path
        .iter()
        .try_fold(root, |command, name| command.find_subcommand(name))
        .unwrap();
    let mut words: Vec<String> = Vec::new();
    loop {
        let line = std::iter::once(leaf.to_owned()).chain(words.iter().cloned());
        let Err(error) = command.clone().try_get_matches_from(line) else {
            return words;
        };
        assert_eq!(
            error.kind(),
            ErrorKind::MissingRequiredArgument,
            "{leaf}: {error}"
        );
        let Some(ContextValue::Strings(missing)) = error.get(ContextKind::InvalidArg) else {
            panic!("{leaf}: {error}");
        };
        let argument = command
            .get_arguments()
            .find(|argument| argument.to_string() == missing[0])
            .unwrap();
        let name = argument.get_id().as_str();
        let sample = match name {
            "object" => format!("{}.1", path[1]),
            "interface" => format!("{}.1.0", path[1]),
            _ => SAMPLES
                .iter()
                .find(|(sampled, _)| *sampled == name)
                .map_or_else(
                    || panic!("{leaf}: no sample for {name}"),
                    |(_, sample)| (*sample).to_owned(),
                ),
        };
        if let Some(long) = argument.get_long() {
            words.push(format!("--{long}"));
        }
        words.push(sample);
    }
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
    let mut root = dpaa2_cli::command();
    root.build();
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
            let operands = operands(&root, leaf);
            arguments.extend(operands.iter().map(String::as_str));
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

// A root that is not a dprc.N name is a usage error before any board is asked for
// (object-mutations task 3.9.1).
#[test]
fn a_root_that_is_not_a_container_is_a_usage_error() {
    for root in ["null", "foo.3", "dpni.1"] {
        let (code, stdout, stderr) =
            run_on(&["dpaa2ctl", "--root", root, "mc", "version"], NoBoard);
        assert_eq!(code, Exit::Usage, "{root}: {stdout}{stderr}");
        assert!(
            stderr.starts_with(&format!(
                "error: invalid value '{root}' for '--root <ROOT>': "
            )),
            "{root}: {stderr}"
        );
    }
}
