//! Every banked capture under `models/board/` parses under rule R3 (bead
//! dpaa2-controlplane-lah.21), the corpus totals stay pinned, and the offline
//! byte-differential runs over all of it (mc-portal-backend design D15).

use std::path::PathBuf;

use std::collections::{BTreeMap, BTreeSet};

use dpaa2_verify::board::capture::{Corpus, PortalStep};
use dpaa2_verify::board::differential::{Summary, Verdict, check_ledger, check_uncovered, diff};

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
    let corpora = banked();
    let commands: usize = corpora.iter().map(|c| c.steps.len()).sum();
    let refused: Vec<i32> = corpora
        .iter()
        .flat_map(|c| c.steps.iter().filter_map(PortalStep::refusal))
        .collect();
    // These totals are the conservation baseline for rounds R2/R3: a later
    // round must decode the same files to the same command count
    // (mc-portal-backend 6.1 D7).
    assert_eq!(files.len(), 48, "banked capture files");
    assert_eq!(commands, 101_133, "banked MC commands");
    // The refused pairs ride inside the total, every one ENXIO but the
    // ENODEV of the V-FLIP-DPMAC-1 probe rev1 dpmac create for mac id 11 and
    // the ENAVAIL of the V-FLIP-DPSW-1 rev1 dpsw open of the destroyed id 0,
    // both echoed without copy-back, and the two ENAVAIL of the V-TIERC-S1-1
    // dpdbg second create, one per leg, each with its 0x8 copied back. The
    // V-TIERC-S2-1 probes add four ENAVAIL with 0x8 copied back (the dpaiop
    // token-0 API version read, the absent dpaiop destroy, the dprtc second
    // create on both legs) and three ENXIO with 0x6 copied back (the dpaiop
    // create on both legs, the absent dpaiop open).
    let mut expected = [6; 89];
    expected[76] = 19;
    expected[77] = 119;
    expected[80] = 119;
    expected[81] = 119;
    expected[82] = 119;
    expected[84] = 119;
    expected[86] = 119;
    expected[88] = 119;
    assert_eq!(refused, expected, "banked refused pairs");
}

/// The capture under `models/board/` at `rel`, parsed.
fn parsed(rel: &str) -> Corpus {
    let path = format!("{}/../../models/board/{rel}", env!("CARGO_MANIFEST_DIR"));
    Corpus::parse(&std::fs::read_to_string(path).expect("read banked capture")).expect("parses")
}

/// The lx2160a IR export carrying the migration ledger (ADR-0026).
const LEDGER: &str = include_str!("../../../data/dpaa2/lx2160a/gen/lx2160a.json");

/// Compiled verbs with no banked instance, named so a new gap fails until
/// listed and a filled one fails as stale (mc-portal-backend design D15).
/// The dprc `get_res_ids` encoder landed capture-less by ruling (bead
/// dpaa2-controlplane-lah.28.6), layout-backed from the header; its row
/// retires when a sitting banks a 0x15c frame, a `restool dprc list` under
/// the tap (the 8.2 sitting is the candidate). The dprc `set_locked` entry
/// went stale when the V-FLIP-DPRC-1 rev2 lock probe banked the first `dprc
/// set-locked` frames under the tap (bead dpaa2-controlplane-lah.28.4). The
/// vum gaps (dpio, dpcon, dpmcp `GET_API_VERSION`) are closed: V-FLIP-DPIO-1
/// banked all three, dpio compiled first, and dpcon and dpmcp followed. The
/// dpmac `create` and `destroy` entries went stale when the V-FLIP-DPMAC-1
/// probe rev1 banked the first dpmac destroy and recreate (bead
/// dpaa2-controlplane-lah.26.7). The tier-C child creates and destroys
/// compiled with no banked capture yet; their rows retire when a future
/// sitting banks an .mc bracket for those verbs (tier-c-families design D5).
/// The dpdbg `create` entry went stale when the V-TIERC-S1-1 recreate probe banked the first dpdbg create frames under the
/// tap (tier-c-families task 6.3). The dpaiop `create` and `destroy` and the
/// dprtc `create` entries went stale when the V-TIERC-S2-1 refusal probes banked
/// their first frames under the tap (tier-c-families task 7.2). The tier-C token reads retire the same way,
/// when a future sitting banks an .mc bracket for them
/// (tier-c-families design D5).
const UNCOVERED: &[(&str, &str)] = &[
    ("dprc", "get_res_ids"),
    ("dpci", "create"),
    ("dpci", "destroy"),
    ("dpdcei", "create"),
    ("dpdcei", "destroy"),
    ("dpdmai", "create"),
    ("dpdmai", "destroy"),
    ("dprtc", "destroy"),
    ("dpdbg", "destroy"),
    ("dpaiop", "get_attr"),
    ("dpaiop", "get_sl_version"),
    ("dpaiop", "get_state"),
    ("dpci", "get_attr"),
    ("dpci", "get_link_state"),
    ("dpci", "get_peer_attr"),
    ("dpdcei", "get_attr"),
    ("dpdmai", "get_attr"),
    ("dprtc", "get_attr"),
];

/// Every banked capture, parsed.
fn banked() -> Vec<Corpus> {
    capture_files()
        .iter()
        .map(|path| {
            Corpus::parse(&std::fs::read_to_string(path).expect("read banked capture"))
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        })
        .collect()
}

/// One differential run: the partition, the verb-matched frame count, the
/// covered verbs, and the undecodable verbs with their counts.
struct Run {
    summary: Summary,
    verb_frames: usize,
    covered: BTreeSet<(&'static str, &'static str)>,
    undecodable: BTreeMap<(&'static str, &'static str), usize>,
}

fn run(corpora: &[Corpus]) -> Run {
    let mut out = Run {
        summary: Summary::default(),
        verb_frames: 0,
        covered: BTreeSet::new(),
        undecodable: BTreeMap::new(),
    };
    for corpus in corpora {
        let reports = diff(corpus).expect("token-coherent corpus");
        out.summary.add(&reports);
        for report in &reports {
            if let Some(verb) = report.verb {
                out.verb_frames += 1;
                out.covered.insert(verb);
                if report.verdict == Verdict::Undecodable {
                    *out.undecodable.entry(verb).or_default() += 1;
                }
            }
        }
    }
    out
}

/// The conservation law over the whole banked corpus: every frame lands in
/// one bucket, the buckets foot to the R1 pinned total, nothing diverges,
/// no residue remains, the uncovered set is the allowlist, and no verb is
/// undecodable, whatever its ledger backend (mc-portal-backend design D15;
/// bead dpaa2-controlplane-lah.21).
#[test]
fn the_banked_corpus_conserves_every_frame() {
    let run = run(&banked());
    assert_eq!(
        run.summary,
        Summary {
            clean: 92_503,
            diverged: 0,
            undecodable: 0,
            chatter: 8_630,
            out_of_gate: 0,
            unattributed: 0,
        }
    );
    run.summary.check(101_133).expect("conservation laws");
    assert_eq!(run.verb_frames, 92_503);
    assert_eq!(run.summary.clean + run.summary.undecodable, run.verb_frames);
    assert_eq!(run.undecodable, BTreeMap::new());
    check_uncovered(&run.covered, UNCOVERED).expect("uncovered law");
    check_ledger(run.undecodable.keys().copied(), LEDGER).expect("ledger cross-foot");
}

/// The dprc list bracket, a small real slice for the negative tests.
fn bracket() -> Corpus {
    parsed("V-DPSW-2/capture-dprc-list.mc")
}

/// Leak class: a frame no verb or chatter word carries is out-of-gate
/// residue, and the law trips even though every matched frame is clean.
#[test]
fn an_unknown_command_word_trips_the_residue_law() {
    let mut corpus = bracket();
    let pinned = corpus.steps.len();
    corpus.steps[2].cmd[6..8].copy_from_slice(&0x0ff1u16.to_le_bytes());
    corpus.steps[2].cmd_id = 0x0ff1;
    let run = run(&[corpus]);
    assert_eq!(run.summary.out_of_gate, 1);
    assert!(run.summary.check(pinned).unwrap_err().contains("residue"));
}

/// Leak class: a slice that lost a frame no longer foots to its pinned
/// total. Shown on a copy; the real pins are untouched.
#[test]
fn a_missing_frame_trips_the_pinned_total() {
    let mut corpus = bracket();
    let pinned = corpus.steps.len();
    corpus.steps.remove(3);
    let run = run(&[corpus]);
    assert!(run.summary.check(pinned).unwrap_err().contains("pinned"));
}

/// Leak class: a corpus that loses every instance of a covered verb makes
/// it newly uncovered, which fails until allowlisted; an allowlist entry
/// for a covered verb fails as stale.
#[test]
fn losing_a_covered_verb_trips_the_uncovered_law() {
    let mut corpora = banked();
    for corpus in &mut corpora {
        corpus.steps.retain(|step| step.cmd_id >> 4 != 0x224);
    }
    let run = run(&corpora);
    let err = check_uncovered(&run.covered, UNCOVERED).unwrap_err();
    assert!(err.contains("set_prim_mac"), "{err}");
    let named: Vec<_> = UNCOVERED
        .iter()
        .copied()
        .chain([("dpni", "set_prim_mac"), ("dprc", "get_obj")])
        .collect();
    let stale = check_uncovered(&run.covered, &named).unwrap_err();
    assert!(
        stale.contains("get_obj") && stale.contains("stale"),
        "{stale}"
    );
}

/// Leak class: an undecodable frame on a verb the ledger backs by the
/// portal or restool, or does not list at all, fails the cross-foot. The rows
/// are synthetic so the check holds whatever backend the real ledger gives a verb.
#[test]
fn an_undecodable_portal_verb_trips_the_ledger_cross_foot() {
    let portal = r#"{"ledger":{"dprc.create_cont":{"backend":"portal"}}}"#;
    let err = check_ledger([("dprc", "create_cont")], portal).unwrap_err();
    assert!(err.contains("portal"), "{err}");
    let restool = r#"{"ledger":{"dprc.create_cont":{"backend":"restool"}}}"#;
    assert!(check_ledger([("dprc", "create_cont")], restool).is_err());
    assert!(check_ledger([("dprc", "no_such_verb")], LEDGER).is_err());
}

// Leak class seeded drift: `a_seeded_drift_names_family_verb_and_byte`.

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
    assert_eq!(rows[at].verdict, Verdict::Clean);
    corpus.steps[at].cmd[9] ^= 0x01;
    let row = diff(&corpus).expect("still coherent")[at];
    assert_eq!(row.family, Some("dpmac"));
    assert_eq!(row.verb, Some(("dpmac", "get_counter")));
    assert_eq!(row.verdict, Verdict::Diverged { byte: 9 });
}

/// Per-command matching has no sequence to align: in a bracketed `dprc
/// list` slice the firmware `GET_VERSION`, `OPEN`, and `CLOSE` frames are
/// chatter and only the verbs are diffed, all clean.
#[test]
fn bracketing_chatter_causes_no_failure() {
    let rows = diff(&parsed("V-DPSW-2/capture-dprc-list.mc")).expect("coherent");
    let outcomes: Vec<Verdict> = rows.iter().map(|r| r.verdict).collect();
    assert_eq!(
        outcomes,
        [
            Verdict::Chatter,
            Verdict::Chatter,
            Verdict::Clean,
            Verdict::Clean,
            Verdict::Chatter,
        ]
    );
    assert_eq!(rows[2].verb, Some(("dprc", "get_obj_count")));
    assert_eq!(rows[3].verb, Some(("dprc", "get_obj")));
}
