//! Operator help: clap's self-check, a snapshot per command, and no process references
//! (nested-cli task 1.4; nested-cli design D12); every help text from the catalogue under
//! api/help/, in the one voice (ADR-0029).

use std::collections::BTreeSet;
use std::path::Path;
use std::process;

use clap::ColorChoice;
use dpaa2_api::families::dpio::Priorities;
use dpaa2_api::families::dpni::{DpniOpt, RAW_ESCAPE_VARIANTS, RawEscape};
use dpaa2_api::families::dpseci::DpseciOpt;
use dpaa2_api::families::dpsw::DpswOpt;
use dpaa2_mc::restool::{dpni_opt_bit, dpseci_opt_bit, dpsw_opt_bit};
use dpaa2_tools::orchestration::mutation::families::dpdmux::{
    DownlinkCount, MaxDmatEntries, MaxMcGroups,
};
use dpaa2_tools::orchestration::mutation::families::dpsw::InterfaceCount;
use serde_json::Value;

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

// The object commands warn that they act outside the declared intent
// (object-mutations task 1.2).
#[test]
fn the_object_help_warns_that_it_acts_outside_the_intent() {
    let (_, page) = all_pages()
        .into_iter()
        .find(|(path, _)| path == "object")
        .unwrap();
    let words = page.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        words.contains(
            "These commands act on the board directly, outside the declared intent; a later \
             intent apply may undo them or meet state it cannot converge from."
        ),
        "{page}"
    );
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
        // What the operator types, a value list when there is one, else the value type, and
        // the default; a listed name holds neither.
        let own = OWN_VALUES_PER_FAMILY.iter().any(|(name, _)| *name == long);
        let (accepts, default) = if own {
            (String::new(), String::new())
        } else if values.is_empty() {
            (
                format!("{:?}", argument.get_value_parser().type_id()),
                format!("{:?}", argument.get_default_values()),
            )
        } else {
            (
                format!("{values:?}"),
                format!("{:?}", argument.get_default_values()),
            )
        };
        let kind = format!(
            "{:?} {:?} {accepts} {default}",
            argument.get_value_names(),
            argument.get_num_args(),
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

/// A name on this list may differ between commands only in its accepted words or its number
/// range, and in its default, each with the reason (ruling R147 on bead dpaa2-controlplane-zkxr.70).
const OWN_VALUES_PER_FAMILY: [(&str, &str); 4] = [
    ("options", "each family's own option words"),
    ("num-queues", "each family's own range"),
    (
        "num-ifs",
        "a demux counts downlinks 1 to 65535, a switch interfaces 1 to 255",
    ),
    (
        "num-priorities",
        "a communication interface counts 1 to 2, an I/O portal or a concentrator 1 to 8, with \
         each family's own default",
    ),
];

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

#[test]
fn a_listed_name_may_differ_only_in_what_it_accepts_and_its_default() {
    use clap::{Arg, Command};
    let words = |values: [&'static str; 2]| {
        Arg::new("options")
            .long("options")
            .value_name("LIST")
            .value_parser(values)
    };
    let tree = Command::new("tool")
        .subcommand(Command::new("dpni").arg(words(["has_opr", "custom_cg"])))
        .subcommand(
            Command::new("dpseci").arg(words(["has_cg", "has_opr"]).default_value("has_cg")),
        );
    assert_eq!(disagreements(tree), Vec::<String>::new());
    let tree = Command::new("tool")
        .subcommand(Command::new("dpni").arg(words(["has_opr", "custom_cg"])))
        .subcommand(Command::new("dpseci").arg(words(["has_cg", "has_opr"]).value_name("WORDS")));
    assert_eq!(
        disagreements(tree),
        [
            "--options on `tool dpni` differs from `tool dpseci`",
            "--options on `tool dpseci` differs from `tool dpni`"
        ]
    );
}

/// The help catalogue's export, as the binary embeds it.
fn catalogue() -> Value {
    serde_json::from_str(include_str!("../../../../api/gen/help.json")).unwrap()
}

/// The arguments clap adds on its own, which the catalogue does not hold.
const GENERATED: [&str; 2] = ["help", "version"];

/// What the tree under `root` and the entries of `catalogue` disagree on: an item without an
/// entry or whose help is not its entry's short line, and an entry naming no item. The root's
/// key is `dpaa2ctl`.
fn tree_findings(root: &clap::Command, catalogue: &Value) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut findings = Vec::new();
    walk(root, "dpaa2ctl", true, catalogue, &mut seen, &mut findings);
    for (path, entry) in catalogue.as_object().unwrap() {
        if !seen.contains(&(path.clone(), None)) {
            findings.push(format!("entry `{path}` names no command"));
        }
        for name in entry["options"]
            .as_object()
            .into_iter()
            .flat_map(|o| o.keys())
        {
            if !seen.contains(&(path.clone(), Some(name.clone()))) {
                findings.push(format!("entry `{path}` option `{name}` names no argument"));
            }
        }
    }
    findings
}

fn walk(
    command: &clap::Command,
    path: &str,
    root: bool,
    catalogue: &Value,
    seen: &mut BTreeSet<(String, Option<String>)>,
    findings: &mut Vec<String>,
) {
    seen.insert((path.to_owned(), None));
    let entry = &catalogue[path];
    let shown = command.get_about().map(ToString::to_string);
    if entry["short"].as_str().is_none() || shown.as_deref() != entry["short"].as_str() {
        findings.push(format!("command `{path}` shows {shown:?}, not its entry"));
    }
    for argument in command.get_arguments() {
        let id = argument.get_id().as_str();
        // A global option is held once, at the root; clap copies it into every command.
        if GENERATED.contains(&id) || (!root && argument.is_global_set()) {
            continue;
        }
        let name = argument.get_long().unwrap_or(id);
        seen.insert((path.to_owned(), Some(name.to_owned())));
        let text = &entry["options"][name]["short"];
        let shown = argument.get_help().map(ToString::to_string);
        if text.as_str().is_none() || shown.as_deref() != text.as_str() {
            findings.push(format!(
                "`{path}` argument `{name}` shows {shown:?}, not its entry"
            ));
        }
    }
    for child in command.get_subcommands() {
        if child.get_name() == "help" {
            continue;
        }
        let child_path = if root {
            child.get_name().to_owned()
        } else {
            format!("{path} {}", child.get_name())
        };
        walk(child, &child_path, false, catalogue, seen, findings);
    }
}

// Every command, option and positional has a catalogue entry, shows its short line, and every
// entry names one that exists (ADR-0029).
#[test]
fn the_tree_and_the_help_catalogue_match() {
    let mut root = dpaa2_cli::command();
    root.build();
    let findings = tree_findings(&root, &catalogue());
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn the_tree_walk_names_a_missing_and_a_stray_entry() {
    use clap::{Arg, Command};
    let mut tree = Command::new("dpaa2ctl")
        .about("Root")
        .arg(Arg::new("config").long("config").help("Wrong"))
        .subcommand(Command::new("mc").about("Board facts"));
    tree.build();
    let catalogue = serde_json::json!({
        "dpaa2ctl": {"short": "Root", "options": {
            "config": {"short": "Read the intent"},
            "gone": {"short": "Gone"}
        }},
        "ghost": {"short": "Ghost"}
    });
    assert_eq!(
        tree_findings(&tree, &catalogue),
        [
            "`dpaa2ctl` argument `config` shows Some(\"Wrong\"), not its entry",
            "command `mc` shows Some(\"Board facts\"), not its entry",
            "entry `dpaa2ctl` option `gone` names no argument",
            "entry `ghost` names no command",
        ]
    );
}

/// How the help of an option says what its absence does, when that is not a value.
const IF_OMITTED: &str = " if omitted";

/// Each optional argument below `command` that takes a value and states its default in neither
/// or in both ways: a parser default, or a short line ending in " if omitted". A global option
/// is held at the root only.
fn default_findings(command: &clap::Command, path: &str, root: bool, out: &mut Vec<String>) {
    for argument in command.get_arguments() {
        if argument.is_required_set()
            || !argument.get_action().takes_values()
            || (!root && argument.is_global_set())
        {
            continue;
        }
        let name = argument.get_long().unwrap_or(argument.get_id().as_str());
        let default = !argument.get_default_values().is_empty();
        let omitted = argument
            .get_help()
            .is_some_and(|help| help.to_string().ends_with(IF_OMITTED));
        if default == omitted {
            out.push(format!(
                "`{path}` --{name} states its default {}",
                if default { "twice" } else { "nowhere" }
            ));
        }
    }
    for child in command.get_subcommands() {
        default_findings(child, &format!("{path} {}", child.get_name()), false, out);
    }
}

// Every optional option that takes a value states its default one way: the parser prints a
// fixed value, or the short line says what its absence does (object-mutations task 3.8).
#[test]
fn every_option_states_its_default_one_way() {
    let mut findings = Vec::new();
    default_findings(&root(), "dpaa2ctl", true, &mut findings);
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn the_default_walk_names_a_silent_and_a_doubled_option() {
    use clap::{Arg, Command};
    let mut tree = Command::new("tool")
        .arg(
            Arg::new("root")
                .long("root")
                .help("The root; the first if omitted"),
        )
        .subcommand(
            Command::new("make")
                .arg(Arg::new("size").long("size").help("The size"))
                .arg(
                    Arg::new("mode")
                        .long("mode")
                        .help("The mode; fast if omitted")
                        .default_value("fast"),
                )
                .arg(
                    Arg::new("name")
                        .long("name")
                        .required(true)
                        .help("The name"),
                ),
        );
    tree.build();
    let mut findings = Vec::new();
    default_findings(&tree, "tool", true, &mut findings);
    assert_eq!(
        findings,
        [
            "`tool make` --size states its default nowhere",
            "`tool make` --mode states its default twice",
        ]
    );
}

/// What clap prints itself, or terminal markup; help text never carries it.
const MARKUP: [&str; 4] = ["`", "**", "[default", "[possible values"];

/// Each text of `catalogue` whose short line is longer than 65 characters or not one line, or
/// whose short or long text carries markup.
fn text_findings(catalogue: &Value) -> Vec<String> {
    let mut texts = Vec::new();
    for (path, entry) in catalogue.as_object().unwrap() {
        texts.push((path.clone(), entry));
        for (name, text) in entry["options"].as_object().into_iter().flatten() {
            texts.push((format!("{path} {name}"), text));
        }
    }
    let mut findings = Vec::new();
    for (place, text) in texts {
        let short = text["short"].as_str().unwrap_or_default();
        if short.is_empty() || short.chars().count() > 65 || short.contains('\n') {
            findings.push(format!(
                "`{place}`: the short line is not one line of 1 to 65"
            ));
        }
        for body in [Some(short), text["long"].as_str()].into_iter().flatten() {
            for mark in MARKUP {
                if body.contains(mark) {
                    findings.push(format!("`{place}` carries {mark}"));
                }
            }
        }
    }
    findings
}

// The -h line is at most 65 characters and no help carries markup (ADR-0029).
#[test]
fn every_help_text_keeps_the_voice_form() {
    let findings = text_findings(&catalogue());
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn the_form_check_names_a_long_line_and_markup() {
    let catalogue = serde_json::json!({
        "dpaa2ctl": {"short": "Read the intent", "options": {
            "backend": {"short": "x".repeat(66), "long": "Use `auto`. [default: auto]"}
        }}
    });
    assert_eq!(
        text_findings(&catalogue),
        [
            "`dpaa2ctl backend`: the short line is not one line of 1 to 65",
            "`dpaa2ctl backend` carries `",
            "`dpaa2ctl backend` carries [default",
        ]
    );
}

/// The clap derives whose items turn a doc comment into help.
const CLAP_DERIVES: [&str; 4] = ["Parser", "Args", "Subcommand", "ValueEnum"];

/// The words a clap attribute or builder call sets help with.
const HELP_WORDS: [&str; 4] = ["help", "about", "long_help", "long_about"];

/// Each place in the source `text` of `file` that writes help: a help attribute other than
/// `None`, a help call on a string literal, or a doc comment on a clap item. A `ValueEnum`'s own
/// doc is not help; a variant's doc is allowed when the variant hides it with `help = None`.
fn source_findings(file: &str, text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut findings = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        for word in HELP_WORDS {
            for (start, _) in line.match_indices(word) {
                let before = line[..start].chars().next_back();
                if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let rest = &line[start + word.len()..];
                let attribute = rest
                    .strip_prefix(" = ")
                    .is_some_and(|value| !value.starts_with("None"));
                let literal_call = before == Some('.') && rest.starts_with("(\"");
                if attribute || literal_call {
                    findings.push(format!("{file}:{}: {word}", index + 1));
                }
            }
        }
    }
    for (index, line) in lines.iter().enumerate() {
        if !line.contains("derive(") || !CLAP_DERIVES.iter().any(|d| line.contains(d)) {
            continue;
        }
        let doc = |at: usize| lines[at].trim_start().starts_with("///");
        let value_enum = line.contains("ValueEnum");
        let mut above = index;
        while above > 0 && is_attribute_or_doc(lines[above - 1]) {
            above -= 1;
            if doc(above) && !value_enum {
                findings.push(format!("{file}:{}: doc", above + 1));
            }
        }
        let indent = &line[..line.len() - line.trim_start().len()];
        let closing = format!("{indent}}}");
        for at in index + 1..lines.len() {
            let trimmed = lines[at].trim();
            if doc(at) && !hidden(&lines[at..]) {
                findings.push(format!("{file}:{}: doc", at + 1));
            }
            let header = trimmed.contains("struct ") || trimmed.contains("enum ");
            if lines[at] == closing
                || (header && (trimmed.ends_with("{}") || trimmed.ends_with(';')))
            {
                break;
            }
        }
    }
    findings
}

fn is_attribute_or_doc(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("///") || trimmed.starts_with("#[")
}

/// Whether the doc comment opening `lines` sits on an item that hides it from clap.
fn hidden(lines: &[&str]) -> bool {
    lines
        .iter()
        .take_while(|line| is_attribute_or_doc(line))
        .any(|line| line.contains("help = None"))
}

/// Every `.rs` file below `directory`, with its path relative to `base`.
fn sources(directory: &Path, base: &Path, out: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, base, out);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let name = path.strip_prefix(base).unwrap().display().to_string();
            out.push((name, std::fs::read_to_string(&path).unwrap()));
        }
    }
}

// No help text is written in Rust: the catalogue is its only source (ADR-0029).
#[test]
fn no_help_text_is_written_in_the_source() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&source, &source, &mut files);
    let findings: Vec<String> = files
        .iter()
        .flat_map(|(file, text)| source_findings(file, text))
        .collect();
    assert!(files.iter().any(|(file, _)| file == "cli.rs"));
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn the_source_scan_names_each_kind_of_help() {
    let planted = r#"
/// The options.
#[derive(clap::Args, Debug)]
pub(crate) struct Options {
    /// The file to read.
    #[arg(long, help = "The file")]
    file: PathBuf,
    #[arg(long_help = None)]
    quiet: bool,
}

#[derive(clap::Subcommand, Debug)]
#[command(mut_arg("file", |argument| argument.help("A file")))]
enum Command {}

/// The value.
#[derive(clap::ValueEnum, Clone, Copy, Debug)]
pub enum Choice {
    /// Kept for the code.
    #[value(help = None)]
    Kept,
    /// Shown by clap.
    Shown,
}

/// Not a clap item.
struct Plain;
"#;
    assert_eq!(
        source_findings("planted.rs", planted),
        [
            "planted.rs:6: help",
            "planted.rs:13: help",
            "planted.rs:2: doc",
            "planted.rs:5: doc",
            "planted.rs:22: doc",
        ]
    );
}

// The table in the help of each `create --options` lists each word the parser takes, in its
// order, with the bit the word sets (object-mutations task 2.1; object-mutations task 3.2;
// object-mutations task 3.3).
#[test]
fn each_option_table_names_each_accepted_word_and_its_bit() {
    let escapes = [RawEscape::PfdrInPeb, RawEscape::HasReplication];
    assert_eq!(escapes.len(), RAW_ESCAPE_VARIANTS.len());
    let tables: [(&str, Vec<u32>); 3] = [
        (
            "object dpni create",
            DpniOpt::MC_VOCABULARY
                .into_iter()
                .map(dpni_opt_bit)
                .chain(escapes.map(RawEscape::raw_value))
                .collect(),
        ),
        (
            "object dpseci create",
            DpseciOpt::MC_VOCABULARY
                .into_iter()
                .map(dpseci_opt_bit)
                .collect(),
        ),
        (
            "object dpsw create",
            DpswOpt::MC_VOCABULARY
                .into_iter()
                .filter(|flag| *flag != DpswOpt::CtrlIfDis)
                .map(dpsw_opt_bit)
                .collect(),
        ),
    ];
    let root = root();
    let catalogue = catalogue();
    for (path, bits) in tables {
        let create = path
            .split(' ')
            .try_fold(&root, |command, name| command.find_subcommand(name))
            .unwrap();
        let options = create
            .get_arguments()
            .find(|argument| argument.get_long() == Some("options"))
            .unwrap();
        let words = options
            .get_possible_values()
            .into_iter()
            .map(|value| value.get_name().to_owned());
        let count = bits.len();
        let bits = bits.into_iter().map(|bit| format!("{bit:#x}"));
        let expected: Vec<(String, String)> = words.zip(bits).collect();
        let long = catalogue[path]["options"]["options"]["long"]
            .as_str()
            .unwrap()
            .to_owned();
        let rows: Vec<(String, String)> = long
            .lines()
            .filter(|line| line.starts_with("  "))
            .map(|line| {
                let mut columns = line.split_whitespace().map(str::to_owned);
                (columns.next().unwrap(), columns.next().unwrap())
            })
            .collect();
        assert_eq!(expected.len(), count, "{path}");
        assert_eq!(rows, expected, "{path}");
    }
}

// The help of a pool create, a switch create and a demux create names the library's own range
// (object-mutations task 3.1; object-mutations task 3.3; object-mutations task 3.4); the parser
// prints each default, read from the library (object-mutations task 3.8).
#[test]
fn the_pool_switch_and_demux_create_help_names_the_library_ranges() {
    let catalogue = catalogue();
    let short = |family: &str, name: &str| {
        catalogue[format!("object {family} create")]["options"][name]["short"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let range = format!("1 to {}", Priorities::MAX);
    for family in ["dpio", "dpcon"] {
        let short = short(family, "num-priorities");
        assert!(short.ends_with(&range), "{short}");
    }
    let switch = short("dpsw", "num-ifs");
    assert!(
        switch.ends_with(&format!("1 to {}", InterfaceCount::HI)),
        "{switch}"
    );
    for (name, high) in [
        ("num-ifs", DownlinkCount::HI),
        ("max-dmat-entries", MaxDmatEntries::HI),
        ("max-mc-groups", MaxMcGroups::HI),
    ] {
        let short = short("dpdmux", name);
        assert!(short.ends_with(&format!("1 to {high}")), "{short}");
    }
}

/// Every `invalid` sentence of the catalogue, of commands and of options.
fn invalid_sentences(catalogue: &Value) -> Vec<String> {
    let mut sentences = Vec::new();
    for entry in catalogue.as_object().unwrap().values() {
        let options = entry["options"]
            .as_object()
            .into_iter()
            .flat_map(|map| map.values());
        for text in std::iter::once(entry).chain(options) {
            for sentence in text["invalid"]
                .as_object()
                .into_iter()
                .flat_map(|map| map.values())
            {
                sentences.push(sentence.as_str().unwrap().to_owned());
            }
        }
    }
    sentences
}

/// Whether `text` is `template` with each `{name}` filled by some words.
fn fills(template: &str, text: &str) -> bool {
    let mut pieces = Vec::new();
    let mut rest = template;
    while let (Some(open), Some(close)) = (rest.find('{'), rest.find('}')) {
        pieces.push(&rest[..open]);
        rest = &rest[close + 1..];
    }
    pieces.push(rest);
    let [first, ref middle @ .., last] = pieces[..] else {
        return template == text;
    };
    let Some(mut text) = text.strip_prefix(first) else {
        return false;
    };
    for piece in middle {
        let Some(place) = text.find(piece) else {
            return false;
        };
        text = &text[place + piece.len()..];
    }
    text.ends_with(last)
}

/// The arguments whose refusal is clap's own: its number parsers.
const REASONS_OUTSIDE_THE_CATALOGUE: [&str; 2] = ["deadline", "timeout"];

/// Each refusal of a probe value by a parser below `command` that is not a catalogue sentence.
fn foreign_reasons(command: &clap::Command, sentences: &[String], out: &mut Vec<String>) {
    let probes = [
        "x", "99999", "dpni", "bogus.1", "dpmac.1", "dpni.1.2", "dprc.1.2",
    ];
    for argument in command.get_arguments() {
        let name = argument.get_id().as_str();
        if !argument.get_action().takes_values() || REASONS_OUTSIDE_THE_CATALOGUE.contains(&name) {
            continue;
        }
        // A one-option command with the argument's own parser parses each probe alone.
        let probe_command = clap::Command::new("probe").arg(
            clap::Arg::new("probe")
                .long("probe")
                .value_parser(argument.get_value_parser().clone()),
        );
        for probe in probes {
            let parsed = probe_command
                .clone()
                .try_get_matches_from(["probe", "--probe", probe]);
            let Err(error) = parsed else { continue };
            if error.kind() != clap::error::ErrorKind::ValueValidation {
                continue;
            }
            let reason = std::error::Error::source(&error).map(ToString::to_string);
            let reason = reason.unwrap_or_default();
            if !sentences.iter().any(|sentence| fills(sentence, &reason)) {
                out.push(format!("`{}` {name} {probe}: {reason}", command.get_name()));
            }
        }
    }
    for child in command.get_subcommands() {
        foreign_reasons(child, sentences, out);
    }
}

// Why a value parser refuses a value is a sentence of the help catalogue, never text written in
// the code (object-mutations task 2.1).
#[test]
fn every_value_refusal_is_a_catalogue_sentence() {
    let sentences = invalid_sentences(&catalogue());
    let mut foreign = Vec::new();
    foreign_reasons(&root(), &sentences, &mut foreign);
    assert!(foreign.is_empty(), "{foreign:#?}");
}

#[test]
fn a_filled_sentence_matches_its_template_and_nothing_else_does() {
    let template = "{value} is outside 1 to {high}; 0 leaves it to the firmware";
    assert!(fills(
        template,
        "99 is outside 1 to 16; 0 leaves it to the firmware"
    ));
    assert!(!fills(
        template,
        "num_tcs 99 outside the verified create envelope 1..=16"
    ));
    assert!(fills("a plain reason", "a plain reason"));
    assert!(!fills("a plain reason", "a plain reason, and more"));
}
