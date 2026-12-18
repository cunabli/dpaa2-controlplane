//! The family table against the library's families and the command tree
//! (nested-cli task 5.1; nested-cli design D4).

use dpaa2_api::core::family::{ALL_FAMILIES, Family};

/// The closed vocabulary of the verbs this change exposes.
const VERBS: [&str; 2] = ["list", "show"];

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
