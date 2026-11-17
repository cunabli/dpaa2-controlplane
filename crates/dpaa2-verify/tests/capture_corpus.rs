//! Every banked capture under `models/board/` parses under rule R3 (bead
//! dpaa2-controlplane-lah.21), the corpus totals stay pinned, and the offline
//! byte-differential runs over all of it (mc-portal-backend design D15).

use std::path::PathBuf;

use std::collections::BTreeMap;

use dpaa2_verify::board::capture::Corpus;
use dpaa2_verify::board::differential::{Outcome, Report, diff};

/// Every `*.mc` under `models/board/`, the per-suite `corpus/` files and the
/// loose hand-banked fixtures alike.
fn capture_files() -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../models/board"
    ))];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("board dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "mc") {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

#[test]
fn every_banked_capture_parses_and_the_totals_hold() {
    let files = capture_files();
    let commands: usize = files
        .iter()
        .map(|path| {
            let text = std::fs::read_to_string(path).expect("read banked capture");
            Corpus::parse(&text)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
                .steps
                .len()
        })
        .sum();
    // These totals are the conservation baseline for rounds R2/R3: a later
    // round must decode the same files to the same command count
    // (mc-portal-backend 6.1 D7).
    assert_eq!(files.len(), 34, "banked capture files");
    assert_eq!(commands, 99_114, "banked MC commands");
}

/// The capture under `models/board/` at `rel`, parsed.
fn parsed(rel: &str) -> Corpus {
    let path = format!("{}/../../models/board/{rel}", env!("CARGO_MANIFEST_DIR"));
    Corpus::parse(&std::fs::read_to_string(path).expect("read banked capture")).expect("parses")
}

/// The proving four carry zero divergence over the whole banked corpus;
/// the other families run and are counted but not judged until the R3
/// partition pins them (mc-portal-backend design D15; bead
/// dpaa2-controlplane-lah.21).
#[test]
fn the_differential_runs_clean_over_the_proving_families() {
    let mut tally: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let mut diverged = Vec::new();
    for path in capture_files() {
        let text = std::fs::read_to_string(&path).expect("read banked capture");
        let rows = diff(&Corpus::parse(&text).expect("parses"))
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        for (
            at,
            Report {
                family,
                verb,
                outcome,
            },
        ) in rows.into_iter().enumerate()
        {
            let kind = match outcome {
                Outcome::Diverged { byte } => format!("diverged@{byte}"),
                other => format!("{other:?}"),
            };
            let entry = tally
                .entry(format!("{:8} {verb:?} {kind}", family.unwrap_or("-")))
                .or_insert_with(|| (0, format!("{}#{at}", path.display())));
            entry.0 += 1;
            if matches!(outcome, Outcome::Diverged { .. })
                && matches!(family, Some("dpmac" | "dprc" | "dpni" | "dpio"))
            {
                diverged.push(format!(
                    "{}#{at} {family:?} {verb:?} {outcome:?}",
                    path.display()
                ));
            }
        }
    }
    for (key, (count, example)) in &tally {
        eprintln!("{key} {count} e.g. {example}");
    }
    assert!(
        diverged.is_empty(),
        "proving-family divergence: {diverged:#?}"
    );
}

/// A byte the typed layout does not place, seeded into a real dpmac
/// `get_counter` frame, is named by family, verb, and index. A flipped
/// declared operand byte would decode to another value and re-render
/// equal, so the seed goes into an undeclared params byte.
#[test]
fn a_seeded_drift_names_family_verb_and_byte() {
    let mut corpus = parsed("V-DPSW-5/corpus/capture-02-step-1-flat-converge.mc");
    let rows = diff(&corpus).expect("clean corpus");
    let at = rows
        .iter()
        .position(|r| r.verb == Some(("dpmac", "get_counter")))
        .expect("a dpmac get_counter frame");
    assert_eq!(rows[at].outcome, Outcome::Clean);
    corpus.steps[at].cmd[9] ^= 0x01;
    let row = diff(&corpus).expect("still coherent")[at];
    assert_eq!(row.family, Some("dpmac"));
    assert_eq!(row.verb, Some(("dpmac", "get_counter")));
    assert_eq!(row.outcome, Outcome::Diverged { byte: 9 });
}

/// Per-command matching has no sequence to align: in a bracketed `dprc
/// list` slice the `GET_CONTAINER_ID`, `OPEN`, and `CLOSE` chatter is ordinary
/// out-of-gate frames and only the verbs are diffed, all clean.
#[test]
fn bracketing_chatter_causes_no_failure() {
    let rows = diff(&parsed("V-DPSW-2/capture-dprc-list.mc")).expect("coherent");
    let outcomes: Vec<Outcome> = rows.iter().map(|r| r.outcome).collect();
    assert_eq!(
        outcomes,
        [
            Outcome::OutOfGate,
            Outcome::OutOfGate,
            Outcome::Clean,
            Outcome::Clean,
            Outcome::OutOfGate,
        ]
    );
    assert_eq!(rows[2].verb, Some(("dprc", "get_obj_count")));
    assert_eq!(rows[3].verb, Some(("dprc", "get_obj")));
}
