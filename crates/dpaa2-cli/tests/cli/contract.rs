//! Every command has a JSON snapshot, so the floor's schema vet covers every document kind
//! (nested-cli task 2.3; nested-cli design D6). Every option of an `object` command that names an
//! attribute is also a key of that command's JSON snapshot (object-mutations task 1.1).
//!
//! A command's JSON snapshot is named after its command path: the path words joined by `__`,
//! dashes as underscores, then `__json.snap`, under `tests/<parent>/snapshots/`. For
//! `mc wait-ready` that is `tests/mc/snapshots/mc__wait_ready__json.snap`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const PARENTS: [&str; 4] = ["intent", "object", "mc", "systemd"];

/// The options that name no attribute: where an object goes or comes from, the driver, and
/// whether to plug.
const NOT_ATTRIBUTES: [&str; 5] = ["container", "to", "from", "driver", "plug"];

/// The options that set several report keys, by command path: each key must be in that
/// command's JSON snapshot.
const SETS_SEVERAL: [(&str, &str, &[&str]); 1] = [(
    "object dpseci create",
    "num-queues",
    &["num_tx_queues", "num_rx_queues"],
)];

fn tests() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

/// The JSON snapshot of the command at `path`.
fn snapshot(tests: &Path, path: &[&str]) -> PathBuf {
    let file = format!("{}__json.snap", path.join("__").replace('-', "_"));
    tests.join(path[0]).join("snapshots").join(file)
}

/// Every leaf command below `command` whose JSON snapshot is missing under `tests`, as its
/// command path.
fn missing_snapshots(command: &clap::Command, path: &[&str], tests: &Path) -> Vec<String> {
    let mut missing = Vec::new();
    for child in command.get_subcommands() {
        let name = child.get_name();
        let mut child_path = path.to_vec();
        child_path.push(name);
        if child.has_subcommands() || (path.is_empty() && PARENTS.contains(&name)) {
            missing.extend(missing_snapshots(child, &child_path, tests));
            continue;
        }
        if !snapshot(tests, &child_path).is_file() {
            missing.push(child_path.join(" "));
        }
    }
    missing
}

/// Every option of a leaf command below `command` that names an attribute but no key at any
/// depth of its JSON snapshot, as its command path and option. Positionals, the global options,
/// help and `NOT_ATTRIBUTES` are left out; a command without a snapshot is skipped.
fn options_without_keys(command: &clap::Command, path: &[&str], tests: &Path) -> Vec<String> {
    let mut missing = Vec::new();
    for child in command.get_subcommands() {
        let mut child_path = path.to_vec();
        child_path.push(child.get_name());
        if child.has_subcommands() {
            missing.extend(options_without_keys(child, &child_path, tests));
            continue;
        }
        let Ok(text) = std::fs::read_to_string(snapshot(tests, &child_path)) else {
            continue;
        };
        // The insta header ends at the second `---` line.
        let json = text.splitn(3, "---\n").nth(2).unwrap_or_default();
        let document: serde_json::Value = serde_json::from_str(json)
            .unwrap_or_else(|error| panic!("{}: {error}", child_path.join(" ")));
        let mut keys = BTreeSet::new();
        collect_keys(&document, &mut keys);
        missing.extend(
            child
                .get_arguments()
                .filter(|argument| {
                    !argument.is_global_set()
                        && !matches!(
                            argument.get_action(),
                            clap::ArgAction::Help
                                | clap::ArgAction::HelpShort
                                | clap::ArgAction::HelpLong
                                | clap::ArgAction::Version
                        )
                })
                .filter_map(clap::Arg::get_long)
                .filter(|long| !NOT_ATTRIBUTES.contains(long))
                .filter(|long| !sets_keys(&child_path.join(" "), long, &keys))
                .map(|long| format!("{} --{long}", child_path.join(" "))),
        );
    }
    missing
}

/// Whether the keys `option` of the command at `path` sets are all among `keys`: the keys
/// `SETS_SEVERAL` lists for it, else the option's own name.
fn sets_keys(path: &str, option: &str, keys: &BTreeSet<&str>) -> bool {
    match SETS_SEVERAL
        .iter()
        .find(|(command, name, _)| *command == path && *name == option)
    {
        Some((_, _, several)) => several.iter().all(|key| keys.contains(key)),
        None => keys.contains(option.replace('-', "_").as_str()),
    }
}

/// Every object key in `value`, at any depth.
fn collect_keys<'a>(value: &'a serde_json::Value, keys: &mut BTreeSet<&'a str>) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, inner) in map {
                keys.insert(key);
                collect_keys(inner, keys);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                collect_keys(item, keys);
            }
        }
        _ => {}
    }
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
    let tree = clap::Command::new("dpaa2ctl").subcommand(
        clap::Command::new("mc")
            .subcommand(clap::Command::new("wait-ready"))
            .subcommand(clap::Command::new("no-such-command")),
    );
    let missing = missing_snapshots(&tree, &[], &tests());
    assert_eq!(missing, ["mc no-such-command"]);
}

#[test]
fn every_object_option_is_a_key_of_its_snapshot() {
    let mut tree = dpaa2_cli::command();
    tree.build();
    let object = tree
        .find_subcommand("object")
        .expect("the tree has `object`");
    let missing = options_without_keys(object, &["object"], &tests());
    assert!(
        missing.is_empty(),
        "options with no key in their command's JSON snapshot: {missing:?}"
    );
}

#[test]
fn the_option_walk_names_an_option_without_a_key() {
    let option = |name: &'static str| clap::Arg::new(name).long(name);
    let mut tree = clap::Command::new("object")
        .arg(option("format").global(true))
        .subcommand(
            clap::Command::new("dprc")
                .subcommand(
                    clap::Command::new("show")
                        .arg(clap::Arg::new("object"))
                        .arg(option("label"))
                        .arg(option("container"))
                        .arg(option("mtu")),
                )
                .subcommand(clap::Command::new("no-such-command").arg(option("mtu"))),
        );
    tree.build();
    let missing = options_without_keys(&tree, &["object"], &tests());
    assert_eq!(missing, ["object dprc show --mtu"]);
}
