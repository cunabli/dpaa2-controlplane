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

fn all_pages() -> Vec<(String, String)> {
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
