//! Operator help: clap's self-check, a snapshot per command, and no process references
//! (nested-cli task 1.4; nested-cli design D12).

use std::path::Path;
use std::process;

use clap::ColorChoice;

/// The root command, built and rendered at a fixed width without color.
fn root() -> clap::Command {
    let mut root = dpaa2_cli::command()
        .color(ColorChoice::Never)
        .term_width(100);
    root.build();
    root
}

/// Every command in the tree with its path and long help, parents before their children.
fn pages(command: &mut clap::Command, path: &str, out: &mut Vec<(String, String)>) {
    out.push((path.to_owned(), command.render_long_help().to_string()));
    for child in command.get_subcommands_mut() {
        if child.get_name() == "help" {
            continue;
        }
        let child_path = if path == "root" {
            child.get_name().to_owned()
        } else {
            format!("{path}__{}", child.get_name())
        };
        pages(child, &child_path, out);
    }
}

pub(crate) fn all_pages() -> Vec<(String, String)> {
    let mut out = Vec::new();
    pages(&mut root(), "root", &mut out);
    out
}

#[test]
fn the_command_tree_passes_clap_self_check() {
    dpaa2_cli::command().debug_assert();
}

#[test]
fn every_command_has_a_help_snapshot() {
    for (name, text) in all_pages() {
        insta::assert_snapshot!(name, text);
    }
}

#[test]
fn help_carries_no_process_references() {
    let text: String = all_pages().into_iter().map(|(_, page)| page).collect();
    let file = std::env::temp_dir().join(format!("dpaa2ctl-help-{}.txt", process::id()));
    std::fs::write(&file, text).unwrap();
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = process::Command::new("sh")
        .arg("scripts/checks/process-refs.sh")
        .arg("text")
        .arg(&file)
        .current_dir(repository)
        .output()
        .unwrap();
    std::fs::remove_file(&file).unwrap();
    assert!(
        output.status.success(),
        "help cites process references:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Every option in the built tree below `command`, as its command path, long name, whether it
/// is global, and what it takes: value names, arity, value type, possible values and default.
fn options(command: &clap::Command, path: &str, out: &mut Vec<(String, String, bool, String)>) {
    for argument in command.get_arguments() {
        let Some(long) = argument.get_long() else {
            continue;
        };
        let values: Vec<String> = argument
            .get_possible_values()
            .iter()
            .map(|value| value.get_name().to_owned())
            .collect();
        // What the operator types: a value list when there is one, else the value type.
        let accepts = if values.is_empty() {
            format!("{:?}", argument.get_value_parser().type_id())
        } else {
            format!("{values:?}")
        };
        let kind = format!(
            "{:?} {:?} {accepts} {:?}",
            argument.get_value_names(),
            argument.get_num_args(),
            argument.get_default_values(),
        );
        out.push((
            path.to_owned(),
            long.to_owned(),
            argument.is_global_set(),
            kind,
        ));
    }
    for child in command.get_subcommands() {
        options(child, &format!("{path} {}", child.get_name()), out);
    }
}

/// Each option name used for two kinds of value, and each command option carrying a global
/// option's name.
fn disagreements(mut command: clap::Command) -> Vec<String> {
    command.build();
    let mut all = Vec::new();
    options(&command, command.get_name(), &mut all);
    let mut findings = Vec::new();
    for (path, long, global, kind) in &all {
        if let Some((first, ..)) = all
            .iter()
            .find(|(_, other, _, other_kind)| other == long && other_kind != kind)
        {
            findings.push(format!("--{long} on `{path}` differs from `{first}`"));
        }
        let shadows = all
            .iter()
            .any(|(_, other, other_global, _)| other == long && *other_global);
        if !global && shadows {
            findings.push(format!(
                "--{long} on `{path}` carries a global option's name"
            ));
        }
    }
    findings
}

// An option name means one thing and takes one kind of value on every command, and no command
// carries a global option's name (nested-cli task 4.1.2).
#[test]
fn every_option_name_has_one_meaning() {
    let findings = disagreements(dpaa2_cli::command());
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn the_option_walk_names_a_reused_name() {
    use clap::{Arg, Command};
    let tree = Command::new("tool")
        .arg(Arg::new("config").long("config").global(true))
        .subcommand(Command::new("copy").arg(Arg::new("to").long("to").value_name("FILE")))
        .subcommand(Command::new("move").arg(Arg::new("to").long("to").value_name("OBJECT")));
    assert_eq!(
        disagreements(tree),
        [
            "--to on `tool copy` differs from `tool move`",
            "--to on `tool move` differs from `tool copy`"
        ]
    );
}
