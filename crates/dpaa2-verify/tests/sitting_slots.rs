//! The nested-CLI sitting's slot table (nested-cli task 5.10, bead dpaa2-controlplane-zkxr.51):
//! `models/board/V-CLI-S1-1/V-CLI-S1-1.sh` names only suites that exist and runs every suite of
//! the sitting, each last at the revision its script declares. A suite re-run in a later slot
//! after a failed slot keeps its earlier, lower revision in the earlier slot. A generated suite
//! declares no revision, so its last slot names it. Each last slot revision is past the suite's
//! highest banked revision before the sitting, or equal to it once this sitting banked it.

use std::path::PathBuf;

use dpaa2_verify::board::verdict::parse_index;

const SITTING: &str = include_str!("../../../models/board/V-CLI-S1-1/V-CLI-S1-1.sh");

/// The suites the sitting runs: the nine rewritten to the nested commands, the regenerated fit
/// check and the show probes.
const SITTING_SUITES: [&str; 11] = [
    "V-ADMIT-1",
    "V-DPDMUX-4",
    "V-DPMAC-3",
    "V-DPRC-9",
    "V-DPSW-5",
    "V-FIT-1",
    "V-HAL-1",
    "V-MVP-1",
    "V-POOL-6",
    "V-ROLLBACK-1",
    "V-SHOW-1",
];

fn repo(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// One slot row: its `(suite, rev)` entries in run order, and its staging intent if any.
type SlotRow = (Vec<(String, u32)>, Option<String>);

/// Each slot row of the sitting's table.
fn slot_rows() -> Vec<SlotRow> {
    SITTING
        .lines()
        .filter_map(|line| line.trim_start().split_once(") SUITES=\""))
        .map(|(_, rest)| {
            let (suites, stage) = rest.split_once("\"; STAGE=\"").expect("a STAGE cell");
            let suites = suites
                .split_whitespace()
                .map(|entry| {
                    let (suite, rev) = entry.split_once(':').expect("<suite>:<rev>");
                    (suite.to_owned(), rev.parse().expect("a numeric rev"))
                })
                .collect();
            let stage = stage.split('"').next().expect("a closed STAGE cell");
            (suites, stage.split_whitespace().next().map(str::to_owned))
        })
        .collect()
}

/// The revision a suite script declares on its first `# rev: N` line.
fn declared_rev(script: &str) -> Option<u32> {
    script
        .lines()
        .find_map(|line| line.strip_prefix("# rev: "))
        .and_then(|rest| rest.split_whitespace().next())
        .map(|n| n.parse().expect("a numeric declared rev"))
}

/// The campaign name the sitting hands `scripts/archive-board-evidence.sh`.
fn campaign() -> &'static str {
    SITTING
        .split_once("archive-board-evidence.sh ")
        .and_then(|(_, rest)| rest.split(['$', ' ', '"']).next())
        .expect("the sitting names its archive campaign")
}

#[test]
fn the_slot_table_runs_each_sitting_suite_last_at_its_declared_revision() {
    let rows = slot_rows();
    assert_eq!(rows.len(), 8, "eight slots");
    let index = parse_index(&std::fs::read_to_string(repo("models/board/VERDICTS.json")).unwrap())
        .expect("parse VERDICTS.json");
    let archive = format!("/{}-", campaign());

    // (suite, slot rev) in run order.
    let mut named: Vec<(&str, u32)> = Vec::new();
    for (suites, intent) in &rows {
        if let Some(intent) = intent {
            assert!(repo(intent).is_file(), "staging intent {intent} exists");
        }
        for (suite, rev) in suites {
            if let Some((_, prev)) = named.iter().rev().find(|(s, _)| s == suite) {
                assert!(rev > prev, "{suite}: a re-run takes a new revision");
            }
            named.push((suite, *rev));
        }
    }
    for (suite, _) in &named {
        let (_, rev) = named.iter().rev().find(|(s, _)| s == suite).unwrap();
        let path = repo(&format!("models/board/{suite}/{suite}.sh"));
        let script = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{suite}: {}: {e}", path.display()));
        let want = declared_rev(&script).unwrap_or(*rev);
        assert_eq!(
            *rev, want,
            "{suite}: its last slot revision is its script's"
        );
        // Before the sitting the revision is new; after it, this sitting banked it.
        let top = index
            .get(*suite)
            .and_then(|runs| runs.values().max_by_key(|run| run.revision));
        let banked = top.map_or(0, |run| run.revision);
        let ours =
            top.is_some_and(|run| run.archive.as_deref().is_some_and(|a| a.contains(&archive)));
        assert!(
            *rev > banked || (*rev == banked && ours),
            "{suite}: rev {rev} is neither past the banked rev {banked} nor banked by this sitting"
        );
    }
    let mut suites: Vec<&str> = named.iter().map(|(suite, _)| *suite).collect();
    suites.sort_unstable();
    suites.dedup();
    assert_eq!(suites, SITTING_SUITES, "every sitting suite, none other");
}
