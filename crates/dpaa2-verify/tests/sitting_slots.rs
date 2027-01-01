//! The sitting drivers' slot tables: the nested-CLI sitting (nested-cli task 5.10, bead
//! dpaa2-controlplane-zkxr.51) and the object-commands sitting (object-mutations task 4.1.1,
//! bead dpaa2-controlplane-zkxr.78). Each driver names only suites that exist and runs every
//! suite of its sitting. A suite re-run in a later slot after a failed slot keeps its earlier,
//! lower revision in the earlier slot. A suite's last slot revision either has not sat yet, so
//! it is the revision the suite's script declares and past every banked revision, or has sat,
//! so the verdict index holds a run of it at that revision archived under the driver's campaign.
//! A generated suite declares no revision, so its last slot names it. The object-commands driver
//! refuses a dpaa2ctl without the witness build before any slot runs.

use std::path::PathBuf;

use dpaa2_verify::board::verdict::parse_index;

/// One sitting: its driver script, its slot count and the suites it runs, sorted.
struct Sitting {
    script: &'static str,
    slots: usize,
    suites: &'static [&'static str],
}

const SITTINGS: [Sitting; 2] = [
    // The nine suites rewritten to the nested commands, the regenerated fit check and the show
    // probes.
    Sitting {
        script: include_str!("../../../models/board/V-CLI-S1-1/V-CLI-S1-1.sh"),
        slots: 8,
        suites: &[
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
        ],
    },
    // The object commands' suite, the rollback witness on the witness build and the switched
    // domain with both binaries captured.
    Sitting {
        script: include_str!("../../../models/board/V-CLI-S2-1/V-CLI-S2-1.sh"),
        slots: 3,
        suites: &["V-DPSW-5", "V-OBJECT-1", "V-ROLLBACK-1"],
    },
];

fn repo(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// One slot row: its `(suite, rev)` entries in run order, and its staging intent if any.
type SlotRow = (Vec<(String, u32)>, Option<String>);

/// Each slot row of the driver `script`'s table.
fn slot_rows(script: &str) -> Vec<SlotRow> {
    script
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

/// The campaign name the driver `script` hands `scripts/archive-board-evidence.sh`.
fn campaign(script: &str) -> &str {
    script
        .split_once("archive-board-evidence.sh ")
        .and_then(|(_, rest)| rest.split(['$', ' ', '"']).next())
        .expect("the sitting names its archive campaign")
}

#[test]
fn each_sitting_runs_its_suites_last_at_a_new_or_banked_revision() {
    let index = parse_index(&std::fs::read_to_string(repo("models/board/VERDICTS.json")).unwrap())
        .expect("parse VERDICTS.json");
    for sitting in &SITTINGS {
        let rows = slot_rows(sitting.script);
        assert_eq!(
            rows.len(),
            sitting.slots,
            "{:?}: slot count",
            sitting.suites
        );
        let archive = format!("/{}-", campaign(sitting.script));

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
            let runs = index.get(*suite);
            let sat = runs.is_some_and(|runs| {
                runs.values().any(|run| {
                    run.revision == *rev
                        && run.archive.as_deref().is_some_and(|a| a.contains(&archive))
                })
            });
            let banked = runs
                .and_then(|runs| runs.values().map(|run| run.revision).max())
                .unwrap_or(0);
            // Only a generated suite declares no revision; a hand-authored one must.
            let declared = match declared_rev(&script) {
                Some(declared) => declared,
                None if script.contains("HAND-AUTHORED") => {
                    panic!("{suite}: a hand-authored suite declares its revision")
                }
                None => *rev,
            };
            assert!(
                sat || (*rev == declared && *rev > banked),
                "{suite}: rev {rev} is neither banked under {archive} nor the declared rev \
                 {declared} past the banked rev {banked}"
            );
        }
        let mut suites: Vec<&str> = named.iter().map(|(suite, _)| *suite).collect();
        suites.sort_unstable();
        suites.dedup();
        assert_eq!(suites, sitting.suites, "every sitting suite, none other");
    }
}

/// The rollback witness needs the witness build's hold in slot 2, so the object-commands driver
/// probes for that build before it checks any slot's done marker, where a wrong build found
/// later would cost a boot.
#[test]
fn the_object_commands_driver_asks_for_the_witness_build_before_any_slot() {
    let script = SITTINGS[1].script;
    let probe = script
        .find(
            "DPAA2CTL_TEST_HOLD_BEFORE_CHILD_POPULATION=malformed \"$DPAA2CTL\" --config \
             models/board/V-ROLLBACK-1/intent-overcommit.toml intent check 2>&1 | grep -q E0006 || ",
        )
        .expect("the driver probes for the witness build");
    let first_slot = script
        .find("PREV=\"results/$SITTING/slot")
        .expect("the driver checks the previous slot's marker");
    assert!(probe < first_slot, "the probe runs before any slot");
}
