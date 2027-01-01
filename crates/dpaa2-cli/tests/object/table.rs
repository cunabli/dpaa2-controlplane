//! The family table against the library's families, its mutating verbs and the command tree
//! (nested-cli task 5.1; nested-cli design D4; object-mutations task 1.1).

use std::collections::BTreeSet;

use dpaa2_api::core::family::{ALL_FAMILIES, EndpointRole, Family};
use dpaa2_cli::error::exit::Exit;
use dpaa2_tools::orchestration::mutation::TABLE;

use crate::common::{NoBoard, run_on};

/// The closed vocabulary of the object verbs.
const VERBS: [&str; 11] = [
    "list",
    "show",
    "create",
    "destroy",
    "connect",
    "disconnect",
    "assign",
    "unassign",
    "config",
    "bind",
    "unbind",
];

/// The verbs each family offers beyond `list` once the library's acts are all reachable
/// (object-mutations design D3).
const EXPECTED: [(Family, &[&str]); 16] = [
    (
        Family::Dprc,
        &[
            "show", "create", "destroy", "assign", "unassign", "config", "bind", "unbind",
        ],
    ),
    (
        Family::Dpni,
        &[
            "show",
            "create",
            "destroy",
            "connect",
            "disconnect",
            "config",
            "bind",
            "unbind",
        ],
    ),
    (Family::Dpmac, &["show", "config"]),
    (Family::Dpbp, &["show", "create", "destroy", "config"]),
    (Family::Dpio, &["show", "create", "destroy", "config"]),
    (Family::Dpcon, &["show", "create", "destroy", "config"]),
    (Family::Dpmcp, &["show", "create", "destroy", "config"]),
    (Family::Dpseci, &["show", "create", "destroy", "config"]),
    (
        Family::Dpsw,
        &[
            "show",
            "create",
            "destroy",
            "connect",
            "disconnect",
            "config",
            "unbind",
        ],
    ),
    (
        Family::Dpdmux,
        &[
            "show",
            "create",
            "destroy",
            "connect",
            "disconnect",
            "config",
            "unbind",
        ],
    ),
    (Family::Dpaiop, &[]),
    (
        Family::Dpci,
        &[
            "show",
            "create",
            "destroy",
            "connect",
            "disconnect",
            "config",
        ],
    ),
    (Family::Dpdcei, &["show", "create", "destroy", "config"]),
    (Family::Dpdmai, &["show", "create", "destroy", "config"]),
    (
        Family::Dprtc,
        &["show", "create", "destroy", "config", "unbind"],
    ),
    (Family::Dpdbg, &["show", "create", "destroy", "config"]),
];

/// Each family's verbs as the table lists them, and as they are expected, `list` included.
fn rows_and_expected() -> Vec<(Family, BTreeSet<&'static str>, BTreeSet<&'static str>)> {
    dpaa2_cli::object_families()
        .iter()
        .map(|(family, verbs)| {
            let (_, expected) = EXPECTED
                .iter()
                .find(|(known, _)| known == family)
                .unwrap_or_else(|| panic!("{family} has no expected row"));
            let mut expected: BTreeSet<&str> = expected.iter().copied().collect();
            expected.insert("list");
            (*family, verbs.iter().copied().collect(), expected)
        })
        .collect()
}

#[test]
fn every_row_offers_only_its_expected_verbs() {
    for (family, verbs, expected) in rows_and_expected() {
        let unexpected: Vec<&&str> = verbs.difference(&expected).collect();
        assert!(unexpected.is_empty(), "{family} offers {unexpected:?}");
    }
}

#[test]
fn every_row_offers_exactly_its_expected_verbs() {
    for (family, verbs, expected) in rows_and_expected() {
        assert_eq!(verbs, expected, "{family}");
    }
}

#[test]
fn the_rows_are_library_families_in_library_order() {
    let families: Vec<Family> = dpaa2_cli::object_families()
        .iter()
        .map(|(family, _)| *family)
        .collect();
    let places: Vec<usize> = families
        .iter()
        .map(|family| {
            ALL_FAMILIES
                .iter()
                .position(|known| known == family)
                .unwrap()
        })
        .collect();
    assert!(
        places.windows(2).all(|pair| pair[0] < pair[1]),
        "rows out of order or repeated: {families:?}"
    );
    let expected = &ALL_FAMILIES[..];
    assert_eq!(families, expected);
}

#[test]
fn the_rows_offer_exactly_the_mutating_verbs_the_library_carries() {
    let rows = dpaa2_cli::object_families();
    assert_eq!(rows.len(), TABLE.len());
    for ((family, verbs), (carried_family, carried)) in rows.iter().zip(TABLE) {
        assert_eq!(family, carried_family);
        let offered: Vec<&str> = verbs
            .iter()
            .copied()
            .filter(|verb| !["list", "show"].contains(verb))
            .collect();
        let carried: Vec<&str> = carried.iter().map(|verb| verb.as_str()).collect();
        assert_eq!(offered, carried, "{family}");
    }
}

#[test]
fn every_verb_comes_from_the_closed_vocabulary() {
    for (family, verbs) in dpaa2_cli::object_families() {
        assert!(verbs.contains(&"list"), "{family} has no list");
        for verb in *verbs {
            assert!(VERBS.contains(verb), "{family} offers {verb}");
        }
    }
}

/// Words other tools use for the closed vocabulary's acts.
const SYNONYMS: [&str; 6] = ["ls", "rm", "delete", "info", "get", "set"];

#[test]
fn no_family_takes_a_synonym_of_a_verb() {
    for (family, _) in dpaa2_cli::object_families() {
        for synonym in SYNONYMS {
            // The board panics if asked for, so a usage error reads nothing from it.
            let (code, stdout, stderr) =
                run_on(&["dpaa2ctl", "object", family.as_str(), synonym], NoBoard);
            assert_eq!(code, Exit::Usage, "{family} {synonym}");
            assert_eq!(stdout, "", "{family} {synonym}");
            assert!(
                stderr.contains(&format!("unrecognized subcommand '{synonym}'")),
                "{family} {synonym}: {stderr}"
            );
        }
    }
    let (code, stdout, stderr) =
        run_on(&["dpaa2ctl", "object", "dpni", "delete", "dpni.3"], NoBoard);
    assert_eq!(code, Exit::Usage, "dpni delete");
    assert_eq!(stdout, "", "dpni delete");
    assert!(
        stderr.contains("unrecognized subcommand 'delete'"),
        "dpni delete: {stderr}"
    );
}

#[test]
fn the_tree_is_the_table() {
    let mut root = dpaa2_cli::command();
    root.build();
    let object = root.find_subcommand("object").unwrap();
    let tree: Vec<(String, Vec<String>)> = object
        .get_subcommands()
        .filter(|family| family.get_name() != "help")
        .map(|family| {
            let verbs = family
                .get_subcommands()
                .map(|verb| verb.get_name().to_owned())
                .filter(|verb| verb != "help")
                .collect();
            (family.get_name().to_owned(), verbs)
        })
        .collect();
    let table: Vec<(String, Vec<String>)> = dpaa2_cli::object_families()
        .iter()
        .map(|(family, verbs)| {
            let verbs = verbs.iter().map(|verb| (*verb).to_owned()).collect();
            (family.as_str().to_owned(), verbs)
        })
        .collect();
    assert_eq!(tree, table);
}

// The board cannot create an AIOP container, so the family lists only, and its help says why
// (object-mutations design D7).
#[test]
fn the_aiop_help_names_list_only_and_says_why() {
    let (code, stdout, _) = run_on(&["dpaa2ctl", "object", "dpaiop", "--help"], NoBoard);
    assert_eq!(code, Exit::Done);
    let verbs: Vec<&str> = stdout
        .split_once("Commands:\n")
        .unwrap()
        .1
        .lines()
        .map_while(|line| line.strip_prefix("  "))
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert_eq!(verbs, ["list", "help"], "{stdout}");
    let words = stdout.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        words.contains("The firmware of this board refuses to create an AIOP container"),
        "{stdout}"
    );
}

/// The ADR that prints the family-by-verb matrix (ADR-0030).
const MATRIX_ADR: &str = "docs/adr/0030-plugging-is-the-hand-over-and-follows-the-endpoint-role.md";

/// Each row of the family-by-verb matrix in `adr` that disagrees with the library's role or with
/// the command tree `tree`; the rows follow the library's family order (ADR-0030).
fn matrix_findings(adr: &str, tree: &clap::Command) -> Vec<String> {
    let rows: Vec<Vec<String>> = adr
        .lines()
        .skip_while(|line| *line != "## The family-by-verb matrix")
        .skip(1)
        .take_while(|line| !line.starts_with("## "))
        .filter(|line| line.starts_with('|'))
        .skip(2)
        .map(|line| {
            let cells = line.trim().trim_matches('|').split('|');
            cells.map(|cell| cell.trim().replace('`', "")).collect()
        })
        .collect();
    let mut findings = Vec::new();
    if rows.len() != ALL_FAMILIES.len() {
        findings.push(format!(
            "the matrix has {} rows, not one per family",
            rows.len()
        ));
    }
    let object = tree.find_subcommand("object").expect("the object command");
    let verb = |family: &str, verb: &str| object.find_subcommand(family)?.find_subcommand(verb);
    let takes = |command: &clap::Command, long: &str| {
        command
            .get_arguments()
            .any(|argument| argument.get_long() == Some(long))
    };
    let plugs = |command: &clap::Command| {
        command.get_arguments().any(|argument| {
            argument.get_long() == Some("plug") && argument.get_default_values() == ["true"]
        })
    };
    for (family, row) in ALL_FAMILIES.into_iter().zip(&rows) {
        let [name, role, leaves, plugged_by, opt_out] = &row[..] else {
            findings.push(format!(
                "{family}: the row has {} cells, not five",
                row.len()
            ));
            continue;
        };
        if name != family.as_str() {
            findings.push(format!("{family}: the row names {name}"));
            continue;
        }
        let create = verb(name, "create");
        let unplugged_create = create.is_some_and(|create| !takes(create, "plug"));
        let (creator, connector) = (
            format!("object {name} create"),
            format!("object {name} connect"),
        );
        let (stated, holds, expected) = match role.as_str() {
            "leaf" => (
                Some(EndpointRole::Leaf),
                create.is_some_and(plugs),
                ["plugged", creator.as_str(), "--plug false on the create"],
            ),
            "edge" => (
                Some(EndpointRole::Edge),
                unplugged_create && verb(name, "connect").is_some_and(plugs),
                [
                    "unplugged",
                    connector.as_str(),
                    "--plug false on the connect",
                ],
            ),
            "hub" => (
                Some(EndpointRole::Hub),
                unplugged_create
                    && verb("dprc", "assign").is_some_and(|assign| takes(assign, "plugged")),
                ["unplugged", "object dprc assign", "none"],
            ),
            "outside the rule" => (
                None,
                create.is_none_or(|create| !takes(create, "plug")),
                [leaves.as_str(), "none", "none"],
            ),
            other => {
                findings.push(format!("{family}: no role {other}"));
                continue;
            }
        };
        if stated.is_some_and(|stated| stated != family.endpoint_role()) {
            findings.push(format!(
                "{family}: the library's role is {:?}",
                family.endpoint_role()
            ));
        }
        if !holds {
            findings.push(format!(
                "{family}: the command tree is not that of a {role} row"
            ));
        }
        if [leaves.as_str(), plugged_by.as_str(), opt_out.as_str()] != expected {
            findings.push(format!("{family}: a {role} row reads {expected:?}"));
        }
    }
    findings
}

/// The matrix ADR-0030 prints, and the command tree it is held to.
fn matrix_and_tree() -> (String, clap::Command) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(MATRIX_ADR);
    let adr = std::fs::read_to_string(&path).expect("the matrix ADR");
    let mut tree = dpaa2_cli::command();
    tree.build();
    (adr, tree)
}

// The family-by-verb matrix is the library's roles and the command tree (object-mutations task
// 3.6).
#[test]
fn the_matrix_is_the_roles_and_the_tree() {
    let (adr, tree) = matrix_and_tree();
    let findings = matrix_findings(&adr, &tree);
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn the_matrix_walk_names_a_wrong_row() {
    let (adr, tree) = matrix_and_tree();
    let leaf = "| `dpbp` | leaf | plugged | `object dpbp create` | `--plug false` on the create |";
    let edge =
        "| `dpbp` | edge | unplugged | `object dpbp connect` | `--plug false` on the connect |";
    assert!(adr.contains(leaf));
    let findings = matrix_findings(&adr.replace(leaf, edge), &tree);
    assert_ne!(findings, Vec::<String>::new());
    assert!(
        findings.iter().all(|finding| finding.starts_with("dpbp:")),
        "{findings:#?}"
    );
}
