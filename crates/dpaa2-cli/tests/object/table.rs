//! The family table against the library's families, its mutating verbs and the command tree
//! (nested-cli task 5.1; nested-cli design D4; object-mutations task 1.1).

use std::collections::BTreeSet;

use dpaa2_api::core::family::{ALL_FAMILIES, Family};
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
