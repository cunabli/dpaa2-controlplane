//! Offline preflight of board suite V-TIERC-S1-1, the tier-c-families S1 sitting
//! (tier-c-families task 6.1, tier-c-families design D5): the step-0 census-clean
//! precondition and the step-5 closing census replayed over fixtures, the four livediff
//! invocations' operands pinned, and the create-only dpdbg trace the recreate probe needs.
//! The board-wide vacuity lint (`tests/suite_vacuity.rs`) re-reads this file's consts.

mod vacuity;

use std::path::PathBuf;

/// The suite under preflight.
const SUITE: &str = include_str!("../../../models/board/V-TIERC-S1-1/V-TIERC-S1-1.sh");

/// The tier-C families the sitting drives, each with a recorded vacuity ruling.
const FAMILIES: [&str; 4] = ["dpci", "dpdcei", "dpdmai", "dpdbg"];

/// The census row greps of steps 0 and 5, one per family.
const DPCI: &str = "^dpci[.]";
const DPDCEI: &str = "^dpdcei[.]";
const DPDMAI: &str = "^dpdmai[.]";
const DPDBG: &str = "^dpdbg[.]";

/// A livediff pass's PASS line (`run_livediff` in crates/dpaa2-verify/src/main.rs).
const VERDICT: &str = "^verdict: (Equal|SettleWindow); referee: clean;";

/// The suite's census greps, replayed over the census fixtures below.
const PREFLIGHT_GREPS: [(u32, &str); 8] = [
    (0, DPCI),
    (0, DPDCEI),
    (0, DPDMAI),
    (0, DPDBG),
    (5, DPCI),
    (5, DPDCEI),
    (5, DPDMAI),
    (5, DPDBG),
];

/// The suite's PASS greps no offline fixture can witness, each with its reason.
const LIVE_ONLY: [(u32, &str, &str); 4] = [
    (
        1,
        VERDICT,
        "the dpci differential verdict needs both legs on the board",
    ),
    (
        2,
        VERDICT,
        "the dpdcei differential verdict needs both legs on the board",
    ),
    (
        3,
        VERDICT,
        "the dpdmai differential verdict needs both legs on the board",
    ),
    (
        4,
        VERDICT,
        "the dpdbg differential and its recreate probe need both legs on the board",
    ),
];

/// A reference-board `restool dprc show dprc.1` capture: no tier-C object but the
/// boot-born dprtc.0.
const CLEAN_CENSUS: &str =
    include_str!("../../../models/board/V-ROLLBACK-1/record/step-0-show-dprc1.txt");

/// A census holding a stray ls-debug-era dpdbg.0.
const STRAY_DPDBG_CENSUS: &str = include_str!("fixtures/census-stray-dpdbg.txt");

/// Whether a census row grep of the `^<family>[.]` shape matches a line of `census`. Any
/// other shape panics, so a suite edit that outgrows it fails loudly.
fn census_hit(pattern: &str, census: &str) -> bool {
    let family = pattern
        .strip_prefix('^')
        .and_then(|p| p.strip_suffix("[.]"))
        .unwrap_or_else(|| panic!("unsupported census grep {pattern:?}"));
    census.lines().any(|l| l.starts_with(&format!("{family}.")))
}

/// The census greps of `step` that match `census`.
fn hits(step: u32, census: &str) -> Vec<&'static str> {
    PREFLIGHT_GREPS
        .iter()
        .filter(|(s, p)| *s == step && census_hit(p, census))
        .map(|(_, p)| *p)
        .collect()
}

/// The repository root.
fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Step 0 refuses on a stray dpdbg: the precondition grep matches the stray census, so the
/// suite exits 2 before any differential runs.
#[test]
fn preflight_refuses_on_a_stray_dpdbg() {
    assert_eq!(hits(0, STRAY_DPDBG_CENSUS), [DPDBG]);
}

/// The reference board census passes step 0, and the same greps read as a clean close at
/// step 5: no tier-C family matches.
#[test]
fn a_clean_reference_census_passes_the_opening_and_closing_census() {
    assert!(CLEAN_CENSUS.lines().any(|l| l.starts_with("dprtc.0")));
    assert_eq!(hits(0, CLEAN_CENSUS), Vec::<&str>::new());
    assert_eq!(hits(5, CLEAN_CENSUS), Vec::<&str>::new());
}

/// Each step's census greps cover the four sitting families, one each.
#[test]
fn the_census_greps_cover_the_sitting_families() {
    for step in [0, 5] {
        let covered: Vec<String> = PREFLIGHT_GREPS
            .iter()
            .filter(|(s, _)| *s == step)
            .map(|(_, p)| p.trim_start_matches('^').trim_end_matches("[.]").to_owned())
            .collect();
        assert_eq!(covered, FAMILIES, "step {step}");
    }
}

/// The suite's greps and the Rust side close the loop (models/board/README.md "Sitting
/// vacuity").
#[test]
fn every_suite_grep_is_preflighted_or_named_live_only() {
    let live_only: Vec<(u32, &str)> = LIVE_ONLY.iter().map(|(s, p, _)| (*s, *p)).collect();
    let refusals = vacuity::refusals(SUITE, &PREFLIGHT_GREPS, &live_only);
    assert!(refusals.is_empty(), "{}", refusals.join("\n"));
}

/// The four livediff passes keep their load-bearing operands, each cited trace exists, and
/// only the dpdbg pass runs the recreate probe.
#[test]
fn the_livediff_operands_are_pinned() {
    let passes = [
        (
            1,
            "models/board/V-DPCI-1/vdpci1.itf.json",
            "--route dpci=portal --shaped-create dpci",
        ),
        (
            2,
            "models/board/V-LIFE-DPDCEI-1/vlife_dpdcei1.itf.json",
            "--route dpdcei=portal --shaped-create dpdcei",
        ),
        (
            3,
            "models/board/V-LIFE-DPDMAI-1/vlife_dpdmai1.itf.json",
            "--route dpdmai=portal --shaped-create dpdmai",
        ),
        (
            4,
            "models/board/V-TIERC-S1-1/vtiercs1_dpdbg.itf.json",
            "--route dpdbg=portal --shaped-create dpdbg --recreate-probe dpdbg",
        ),
    ];
    for (step, trace, flags) in passes {
        let line = format!("livediff {step} --trace {trace} {flags}");
        assert!(
            SUITE.lines().any(|l| l == line),
            "step {step} invocation drifted from {line:?}"
        );
        assert!(repo().join(trace).is_file(), "{trace} is committed");
    }
    assert_eq!(SUITE.matches("--recreate-probe").count(), 1);
    assert!(SUITE.contains("livediff --class lifecycle --transcript"));
}

/// The recreate probe's trace contract, offline: the dpdbg trace takes one step, a dpdbg
/// create, so the singleton is alive at walk end. The ITF is read as text: the test crate
/// carries no JSON dependency, and quint writes it as one line with these exact keys.
#[test]
fn the_dpdbg_trace_is_one_dpdbg_create() {
    let itf =
        std::fs::read_to_string(repo().join("models/board/V-TIERC-S1-1/vtiercs1_dpdbg.itf.json"))
            .expect("the dpdbg trace is committed");
    let actions: Vec<&str> = itf
        .split("\"mbt::actionTaken\":\"")
        .skip(1)
        .filter_map(|tail| tail.split('"').next())
        .collect();
    assert_eq!(actions, ["init", "createObject"]);
    let picks: Vec<&str> = itf.split("\"mbt::nondetPicks\":").skip(1).collect();
    assert_eq!(picks.len(), 2);
    assert!(
        picks[1].contains("\"fam\":{\"tag\":\"Some\",\"value\":{\"tag\":\"Dpdbg\""),
        "the one create is a dpdbg"
    );
}
