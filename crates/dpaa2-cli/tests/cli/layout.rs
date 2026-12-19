//! The module tree mirrors the command tree, and commands do not reach into each other
//! (nested-cli task 1.4; nested-cli design D17).

use std::fs;
use std::path::{Path, PathBuf};

const PARENTS: [&str; 4] = ["intent", "object", "mc", "systemd"];

fn source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// Every command below `command` whose module is missing under `source`, as its command path.
fn missing_modules(command: &clap::Command, path: &[String], source: &Path) -> Vec<String> {
    let mut missing = Vec::new();
    for child in command.get_subcommands() {
        let name = child.get_name();
        // A family's verbs live in its one module under `object/families/` (nested-cli design D17).
        if path == ["object"] {
            if !source
                .join("object/families")
                .join(name)
                .with_extension("rs")
                .is_file()
            {
                missing.push(format!("object {name}"));
            }
            continue;
        }
        let mut child_path = path.to_vec();
        child_path.push(name.replace('-', "_"));
        let module = source.join(child_path.join("/"));
        if !module.with_extension("rs").is_file() && !module.join("mod.rs").is_file() {
            missing.push(child_path.join(" ").replace('_', "-"));
        }
        missing.extend(missing_modules(child, &child_path, source));
    }
    missing
}

/// `text` with each grouped path `a::{b, c::{d}}` written out as `a::b a::c::d`.
fn ungrouped(text: &str) -> String {
    let is_path = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == ':';
    let Some(open) = text.find("::{") else {
        return text.to_owned();
    };
    let start = text[..open].rfind(|c| !is_path(c)).map_or(0, |i| i + 1);
    let (mut depth, mut items, mut item_start) = (0, Vec::new(), open + 3);
    for (index, c) in text
        .char_indices()
        .skip_while(|(index, _)| *index < open + 2)
    {
        match c {
            '{' => depth += 1,
            '}' | ',' if depth == 1 => {
                items.push(text[item_start..index].trim());
                item_start = index + 1;
                if c == '}' {
                    let prefix = &text[start..open];
                    let written: Vec<String> = items
                        .iter()
                        .filter(|item| !item.is_empty())
                        .map(|item| format!("{prefix}::{item}"))
                        .collect();
                    let after = &text[index + 1..];
                    return ungrouped(&format!("{}{} {after}", &text[..start], written.join(" ")));
                }
            }
            '}' => depth -= 1,
            _ => {}
        }
    }
    text.to_owned()
}

/// Every command below `command` as the module path its words name.
fn command_paths(command: &clap::Command, path: &[String], paths: &mut Vec<Vec<String>>) {
    for child in command.get_subcommands() {
        let mut child_path = path.to_vec();
        child_path.push(child.get_name().replace('-', "_"));
        command_paths(child, &child_path, paths);
        paths.push(child_path);
    }
}

/// The command `path` falls in: its longest prefix that is a command. A module under
/// `object/families/` is its family's command (nested-cli design D17).
fn command_of<'a>(path: &[&'a str], commands: &[Vec<String>]) -> Vec<&'a str> {
    let path = match path {
        ["object", "families", rest @ ..] => [&["object"][..], rest].concat(),
        _ => path.to_vec(),
    };
    let is_command = |prefix: &[&str]| {
        commands.iter().any(|command| {
            command
                .iter()
                .map(String::as_str)
                .eq(prefix.iter().copied())
        })
    };
    (0..=path.len())
        .rev()
        .map(|length| path[..length].to_vec())
        .find(|prefix| is_command(prefix))
        .unwrap_or_default()
}

/// The module paths `text` names through `crate::` or `super::` that fall in a command which
/// is neither the module's own command nor a parent of it.
/// Blind spots of this text scan: glob imports and re-exports.
fn reaches(module: &[&str], text: &str) -> Vec<String> {
    let mut commands = Vec::new();
    command_paths(&dpaa2_cli::command(), &[], &mut commands);
    let own = command_of(module, &commands);
    let mut found = Vec::new();
    let text = ungrouped(text);
    let mut rest = text.as_str();
    while let Some(start) = rest.find(|c: char| c.is_ascii_lowercase()) {
        rest = &rest[start..];
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == ':'))
            .unwrap_or(rest.len());
        let (chain, after) = rest.split_at(end);
        rest = after;
        let mut words = chain.split("::").filter(|w| !w.is_empty());
        let mut target: Vec<&str> = match words.next() {
            Some("crate") => Vec::new(),
            Some("super") => module[..module.len().saturating_sub(1)].to_vec(),
            _ => continue,
        };
        for word in words {
            if word == "super" {
                target.pop();
            } else if word.starts_with(|c: char| c.is_ascii_lowercase()) {
                target.push(word);
            } else {
                break;
            }
        }
        let Some(top) = target.first() else { continue };
        let allowed = module.starts_with(&["systemd", "service"]) && *top == "intent";
        if PARENTS.contains(top) && !own.starts_with(&command_of(&target, &commands)) && !allowed {
            found.push(target.join("::"));
        }
    }
    found
}

/// Every `.rs` file under the parent directories, with its module path.
fn command_files(directory: &Path, module: &[String], files: &mut Vec<(PathBuf, Vec<String>)>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
        let mut child = module.to_vec();
        if path.is_dir() {
            child.push(stem);
            command_files(&path, &child, files);
        } else if path.extension().is_some_and(|e| e == "rs") {
            if stem != "mod" {
                child.push(stem);
            }
            files.push((path, child));
        }
    }
}

/// The names in `listing` that are not directories; each entry pairs a name with whether it is
/// a directory.
fn loose_files(listing: &[(String, bool)]) -> Vec<String> {
    listing
        .iter()
        .filter(|(_, directory)| !directory)
        .map(|(name, _)| name.clone())
        .collect()
}

// The test programs live in folders that mirror the source tree (nested-cli task 2.1.1).
#[test]
fn the_tests_folder_holds_only_folders() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let listing: Vec<(String, bool)> = fs::read_dir(tests)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            (name, entry.path().is_dir())
        })
        .collect();
    let loose = loose_files(&listing);
    assert!(loose.is_empty(), "loose files under tests/: {loose:?}");
    let probe = [("cli".to_owned(), true), ("run.rs".to_owned(), false)];
    assert_eq!(loose_files(&probe), ["run.rs"]);
}

#[test]
fn every_command_has_a_module_at_its_path() {
    let missing = missing_modules(&dpaa2_cli::command(), &[], &source());
    assert!(missing.is_empty(), "commands without a module: {missing:?}");
}

#[test]
fn commands_do_not_reach_into_each_other() {
    let mut files = Vec::new();
    for parent in PARENTS {
        command_files(&source().join(parent), &[parent.to_owned()], &mut files);
    }
    for (path, module) in files {
        let module: Vec<&str> = module.iter().map(String::as_str).collect();
        let text = fs::read_to_string(&path).unwrap();
        let found = reaches(&module, &text);
        assert!(
            found.is_empty(),
            "{} names another command's module: {found:?}",
            module.join("::")
        );
    }
}

#[test]
fn the_module_walk_names_a_command_without_a_module() {
    let tree = clap::Command::new("dpaa2ctl")
        .subcommand(clap::Command::new("mc").subcommand(clap::Command::new("no-such-command")))
        .subcommand(
            clap::Command::new("object")
                .subcommand(clap::Command::new("dprc").subcommand(clap::Command::new("list")))
                .subcommand(clap::Command::new("no-such-family")),
        );
    let missing = missing_modules(&tree, &[], &source());
    assert_eq!(missing, ["mc no-such-command", "object no-such-family"]);
}

#[test]
fn the_reach_scan_names_another_command() {
    let module = ["mc", "version"];
    assert_eq!(
        reaches(&module, "use crate::intent::check::Arguments;"),
        ["intent::check"]
    );
    assert_eq!(
        reaches(&module, "use crate::{intent::check};"),
        ["intent::check"]
    );
    assert_eq!(
        reaches(&module, "super::objects::Arguments"),
        ["mc::objects"]
    );
    assert_eq!(
        reaches(&module, "use crate::board::BoardProvider; super::super::mc"),
        [] as [String; 0]
    );
    let service = ["systemd", "service", "plan"];
    assert_eq!(
        reaches(&service, "crate::intent::plan::run"),
        [] as [String; 0]
    );
    assert_eq!(reaches(&service, "crate::mc::version"), ["mc::version"]);
    let family = ["object", "families", "dprc"];
    assert_eq!(
        reaches(
            &family,
            "use super::super::verbs::List; crate::object::identity"
        ),
        [] as [String; 0]
    );
    assert_eq!(
        reaches(&family, "super::dpni::FAMILY"),
        ["object::families::dpni"]
    );
    assert_eq!(reaches(&family, "crate::mc::objects"), ["mc::objects"]);
    // A helper module of the same command and an item of the parent are the command's own.
    let helper = ["intent", "plan", "wiring"];
    assert_eq!(
        reaches(&helper, "use super::{changes::source_of, objects::name};"),
        [] as [String; 0]
    );
    assert_eq!(
        reaches(&helper, "use super::super::load_on_board;"),
        [] as [String; 0]
    );
    assert_eq!(
        reaches(&helper, "use crate::intent::{check::Arguments, refused};"),
        ["intent::check"]
    );
}

// The one configuration file has one default, on the global `--config`, so no command carries
// a file option of its own (nested-cli task 4.1.2).
#[test]
fn the_configuration_default_is_written_once() {
    let mut files = Vec::new();
    command_files(&source(), &[], &mut files);
    let places: Vec<String> = files
        .iter()
        .flat_map(|(path, _)| {
            let text = fs::read_to_string(path).unwrap();
            let count = text.matches("/etc/dpaa2/topology.toml").count();
            std::iter::repeat_n(path.display().to_string(), count)
        })
        .collect();
    assert_eq!(places, [source().join("cli.rs").display().to_string()]);
}

/// The lines a command may keep that look like a swallowed read, each with its reason.
const SWALLOW_ALLOWLIST: [(&str, &str, &str); 2] = [
    (
        "intent/plan/changes.rs",
        "pool.disposition.ok()",
        "the library's judgment of a pool, not a read of the board",
    ),
    (
        "object/identity.rs",
        "digits.parse::<u32>().ok()",
        "a number typed by the operator, not a read of the board",
    ),
];

/// Each line of `text` that drops an error or turns it into a warning, as `file:number: line`,
/// unless the allowlist names it.
fn swallowed(file: &str, text: &str) -> Vec<String> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| line.contains(".ok()") || line.contains("warn!("))
        .filter(|(_, line)| {
            !SWALLOW_ALLOWLIST
                .iter()
                .any(|(path, fragment, _)| file.ends_with(path) && line.contains(fragment))
        })
        .map(|(index, line)| format!("{file}:{}: {}", index + 1, line.trim()))
        .collect()
}

// A command fails on a failed board read; it never turns one into a warning or a value it
// drops (nested-cli task 5.5.1).
#[test]
fn no_command_swallows_a_read() {
    let mut files = Vec::new();
    for parent in PARENTS {
        command_files(&source().join(parent), &[parent.to_owned()], &mut files);
    }
    let found: Vec<String> = files
        .iter()
        .flat_map(|(path, _)| {
            let file = path.display().to_string();
            swallowed(&file, &fs::read_to_string(path).unwrap())
        })
        .collect();
    assert!(found.is_empty(), "swallowed reads: {found:#?}");
}

#[test]
fn the_swallow_scan_names_a_dropped_read_and_a_warning() {
    let text = "let a = read().ok();\ntracing::warn!(\"x\");\nlet b = digits.parse::<u32>().ok();";
    assert_eq!(
        swallowed("src/mc/version.rs", text),
        [
            "src/mc/version.rs:1: let a = read().ok();",
            "src/mc/version.rs:2: tracing::warn!(\"x\");",
            "src/mc/version.rs:3: let b = digits.parse::<u32>().ok();"
        ]
    );
    assert_eq!(swallowed("src/object/identity.rs", text).len(), 2);
}
