//! The help catalogue, embedded from its export `api/gen/help.json` and filled into the command
//! tree, so every help text comes from `api/help/` (ADR-0029).

use std::collections::BTreeMap;
use std::sync::LazyLock;

use clap::Command;

use crate::error::refusal;

/// The catalogue key of the root command.
pub(crate) const ROOT: &str = "dpaa2ctl";

/// The text of one option or positional: the `-h` line and what `--help` adds.
#[derive(serde::Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct Text {
    short: String,
    long: Option<String>,
    #[serde(default)]
    invalid: BTreeMap<String, String>,
}

/// The text of one command and of its options, keyed by long name or positional id.
#[derive(serde::Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct Entry {
    short: String,
    long: Option<String>,
    #[serde(default)]
    invalid: BTreeMap<String, String>,
    #[serde(default)]
    options: BTreeMap<String, Text>,
}

/// The catalogue keyed by command path, parsed once. The file is the export the contract check
/// drift-checks; a unit test proves it parses, so the parse never fails at run time.
static CATALOGUE: LazyLock<BTreeMap<String, Entry>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../api/gen/help.json"))
        .expect("the embedded help catalogue parses")
});

/// The unbuilt `root` tree with every command, option and positional given its catalogue text.
/// A missing entry leaves its item without help; a test holds the tree and the catalogue equal.
pub(crate) fn fill(root: Command) -> Command {
    fill_at(root, ROOT)
}

fn fill_at(mut command: Command, path: &str) -> Command {
    if let Some(entry) = CATALOGUE.get(path) {
        command = command.about(entry.short.as_str());
        if let Some(long) = &entry.long {
            command = command.long_about(after(&entry.short, long));
        }
        let arguments: Vec<_> = command
            .get_arguments()
            .map(|argument| {
                let name = argument.get_long().unwrap_or(argument.get_id().as_str());
                (argument.get_id().clone(), entry.options.get(name))
            })
            .collect();
        for (id, text) in arguments {
            if let Some(text) = text {
                command = command.mut_arg(id, |argument| {
                    let argument = argument.help(text.short.as_str());
                    match &text.long {
                        Some(long) => argument.long_help(after(&text.short, long)),
                        None => argument,
                    }
                });
            }
        }
    }
    let names: Vec<String> = command
        .get_subcommands()
        .map(|child| child.get_name().to_owned())
        .collect();
    for name in names {
        let child_path = if path == ROOT {
            name.clone()
        } else {
            format!("{path} {name}")
        };
        command = command.mut_subcommand(name, |child| fill_at(child, &child_path));
    }
    command
}

/// Why a value is refused: the sentence `reason` of the command at `path`, or of its option
/// `option`, with each `{name}` filled from `slots`. The reason's own name stands in when the
/// catalogue lacks it; a test holds every refusal to a catalogue sentence.
pub(crate) fn invalid(
    path: &str,
    option: Option<&str>,
    reason: &str,
    slots: &[(&str, String)],
) -> String {
    let entry = CATALOGUE.get(path);
    let sentences = match option {
        None => entry.map(|entry| &entry.invalid),
        Some(name) => entry
            .and_then(|entry| entry.options.get(name))
            .map(|text| &text.invalid),
    };
    sentences
        .and_then(|sentences| sentences.get(reason))
        .map_or_else(
            || reason.to_owned(),
            |sentence| refusal::fill(sentence, slots),
        )
}

/// Parses a count of seconds; a non-number is refused with the catalogue's `number` sentence.
pub(crate) fn seconds(text: &str) -> Result<u64, String> {
    text.parse()
        .map_err(|_| invalid(ROOT, None, "number", &[("value", text.to_owned())]))
}

/// What `--help` prints: the `-h` line, then the paragraphs the catalogue adds.
fn after(short: &str, long: &str) -> String {
    format!("{short}\n\n{long}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_embedded_catalogue_parses() {
        assert!(super::CATALOGUE.contains_key(super::ROOT));
    }
}
