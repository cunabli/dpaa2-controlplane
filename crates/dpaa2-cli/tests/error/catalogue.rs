//! The catalogue against the committed list of shipped codes, which only grows
//! (nested-cli task 2.4; nested-cli design D7).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::{fs, process};

use dpaa2_cli::error::catalogue;

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The `(code, name)` lines of `api/error/published.txt`, comments skipped.
fn published() -> Vec<(String, String)> {
    let text = fs::read_to_string(repository().join("api/error/published.txt")).unwrap();
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            let (code, name) = line.split_once(' ').unwrap();
            (code.to_owned(), name.to_owned())
        })
        .collect()
}

/// The `(code, name)` of every catalogue entry, in code order.
fn catalogued() -> Vec<(String, String)> {
    catalogue::entries()
        .map(|entry| (entry.code.clone(), entry.title.clone()))
        .collect()
}

/// The lines of `expected` that `actual` lacks or holds under another number or name, as
/// `CODE name`.
fn missing(expected: &[(String, String)], actual: &[(String, String)]) -> Vec<String> {
    expected
        .iter()
        .filter(|line| !actual.contains(line))
        .map(|(code, name)| format!("{code} {name}"))
        .collect()
}

fn pair(code: &str, name: &str) -> (String, String) {
    (code.to_owned(), name.to_owned())
}

#[test]
fn every_published_code_stays_in_the_catalogue() {
    let gone = missing(&published(), &catalogued());
    assert!(
        gone.is_empty(),
        "shipped codes removed, renamed or renumbered: {gone:?}"
    );
}

#[test]
fn every_catalogue_code_is_published() {
    let unpublished = missing(&catalogued(), &published());
    assert!(
        unpublished.is_empty(),
        "append these lines to api/error/published.txt: {unpublished:?}"
    );
}

#[test]
fn the_comparison_names_a_removed_renamed_or_renumbered_code() {
    let published = [
        pair("E0001", "unclassified"),
        pair("E0002", "host-io"),
        pair("E0003", "backend-failure"),
    ];
    let catalogued = [
        pair("E0001", "unknown"),
        pair("E0003", "backend-failure"),
        pair("E0004", "host-io"),
    ];
    assert_eq!(
        missing(&published, &catalogued),
        ["E0001 unclassified", "E0002 host-io"]
    );
}

#[test]
fn names_are_unique() {
    for (list, lines) in [("catalogue", catalogued()), ("published", published())] {
        let mut seen = BTreeSet::new();
        for (_, name) in &lines {
            assert!(seen.insert(name.clone()), "{list}: name {name} twice");
        }
    }
}

#[test]
fn codes_are_well_formed_and_sorted() {
    for (list, lines) in [("catalogue", catalogued()), ("published", published())] {
        for (code, _) in &lines {
            let digits = code.strip_prefix('E').unwrap_or_default();
            assert!(
                digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_digit()),
                "{list}: malformed code {code}"
            );
        }
        for window in lines.windows(2) {
            assert!(
                window[0].0 < window[1].0,
                "{list}: {} is not before {}",
                window[0].0,
                window[1].0
            );
        }
    }
}

#[test]
fn entries_carry_no_process_references() {
    let text: Vec<&str> = catalogue::entries()
        .flat_map(|entry| {
            [
                &entry.code,
                &entry.title,
                &entry.summary,
                &entry.explanation,
            ]
        })
        .map(String::as_str)
        .collect();
    let file = std::env::temp_dir().join(format!("dpaa2ctl-catalogue-{}.txt", process::id()));
    fs::write(&file, text.join("\n")).unwrap();
    let output = process::Command::new("sh")
        .arg("scripts/checks/process-refs.sh")
        .arg("text")
        .arg(&file)
        .current_dir(repository())
        .output()
        .unwrap();
    fs::remove_file(&file).unwrap();
    assert!(
        output.status.success(),
        "the catalogue cites process references:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
