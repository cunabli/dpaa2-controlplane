//! Offline preflight of board suite V-TIERC-S2-1, the tier-c-families S2 sitting
//! (tier-c-families task 7.1, tier-c-families design D5): the S1 bank gate run over banked
//! and partial fixtures, the step-0 and step-8 census greps replayed, the destructive-last
//! order, the declared refusal probes the suite expects against the CUE export, and the
//! two model-born traces. The board-wide vacuity lint (`tests/suite_vacuity.rs`) re-reads
//! this file's consts.

mod vacuity;

use std::path::{Path, PathBuf};
use std::process::Command;

/// The suite under preflight.
const SUITE: &str = include_str!("../../../models/board/V-TIERC-S2-1/V-TIERC-S2-1.sh");

/// The tier-C families the sitting drives, each with a recorded vacuity ruling.
const FAMILIES: [&str; 2] = ["dpaiop", "dprtc"];

/// The census row greps: no dpaiop at step 0, and the DPL-born dprtc.0 present at step 0
/// and absent at step 8.
const DPAIOP: &str = "^dpaiop[.]";
const DPRTC0: &str = "^dprtc[.]0";

/// A livediff pass's PASS line (`run_livediff` in crates/dpaa2-verify/src/main.rs).
const VERDICT: &str = "^verdict: (Equal|SettleWindow); referee: clean;";

/// The suite's census greps, replayed over the census fixtures below.
const PREFLIGHT_GREPS: [(u32, &str); 3] = [(0, DPAIOP), (0, DPRTC0), (8, DPRTC0)];

/// The suite's PASS greps no offline fixture can witness, each with its reason.
const LIVE_ONLY: [(u32, &str, &str); 4] = [
    (
        1,
        "fsl_dpaa2_ptp$",
        "the driver link of dprtc.0 exists only on the board",
    ),
    (
        2,
        VERDICT,
        "the dpaiop refusal probes need both legs on the board",
    ),
    (
        3,
        VERDICT,
        "the dprtc second-create probe needs both legs on the board",
    ),
    (
        7,
        "^outcome: Completed;",
        "the portal destroy of dprtc.0 runs only on the board",
    ),
];

/// A reference-board `restool dprc show dprc.1` capture: no tier-C object but the
/// boot-born dprtc.0.
const CLEAN_CENSUS: &str =
    include_str!("../../../models/board/V-ROLLBACK-1/record/step-0-show-dprc1.txt");

/// A census holding a dpaiop.
const STRAY_DPAIOP_CENSUS: &str = include_str!("fixtures/census-stray-dpaiop.txt");

/// Whether a census grep of the `^<prefix>` shape, `[.]` standing for a dot, matches a
/// line of `census`.
fn census_hit(pattern: &str, census: &str) -> bool {
    let prefix = pattern
        .strip_prefix('^')
        .unwrap_or_else(|| panic!("unsupported census grep {pattern:?}"))
        .replace("[.]", ".");
    assert!(
        !prefix.contains(['[', '$', '*']),
        "unsupported census grep {pattern:?}"
    );
    census.lines().any(|l| l.starts_with(&prefix))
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

/// Runs the suite's own `s1_bank_missing` function with `root` as the working directory;
/// returns the missing pieces it names.
fn bank_missing(root: &Path) -> Vec<String> {
    let start = SUITE
        .find("s1_bank_missing() {")
        .expect("the suite defines s1_bank_missing");
    let end = start + SUITE[start..].find("\n}\n").expect("the function closes") + 3;
    let out = Command::new("sh")
        .arg("-c")
        .arg(format!("{}s1_bank_missing", &SUITE[start..end]))
        .current_dir(root)
        .output()
        .expect("sh runs");
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout)
        .expect("utf-8")
        .lines()
        .map(str::to_owned)
        .collect()
}

/// The repository's own bank holds the S1 rev4 evidence, so the gate passes.
#[test]
fn the_banked_s1_evidence_passes_the_gate() {
    assert_eq!(bank_missing(&repo()), Vec::<String>::new());
}

/// Spec "S2 is gated on banked S1 evidence": with nothing banked the gate names every
/// verdict, transcript and capture, and the suite exits 1 on any name.
#[test]
fn an_absent_bank_refuses_the_sitting() {
    let empty = std::env::temp_dir().join(format!("vtiercs2-absent-{}", std::process::id()));
    std::fs::create_dir_all(&empty).expect("temp dir");
    let missing = bank_missing(&empty);
    std::fs::remove_dir_all(&empty).expect("temp dir removed");
    assert_eq!(missing.len(), 10, "{missing:#?}");
    assert!(SUITE.contains("| tee \"$RESULTS/s1-bank-refusal.txt\" >&2\n  exit 1\n"));
}

/// An aged board: the verdicts and transcripts are banked but the restool recreate-probe
/// capture is not, and the gate names exactly that capture. The partial bank is cut from
/// the repository's own bank at runtime.
#[test]
fn a_partial_bank_refuses_naming_the_missing_capture() {
    let partial = std::env::temp_dir().join(format!("vtiercs2-partial-{}", std::process::id()));
    let copy = |rel: &Path| {
        let dst = partial.join(rel);
        std::fs::create_dir_all(dst.parent().expect("parent")).expect("parent dir");
        std::fs::copy(repo().join(rel), dst).expect("copy");
    };
    copy(Path::new("models/board/VERDICTS.json"));
    copy(Path::new(
        "models/board/V-TIERC-S1-1/corpus/capture-recreate-probe-portal.mc",
    ));
    for entry in
        std::fs::read_dir(repo().join("models/board/V-TIERC-S1-1/verdicts")).expect("verdicts dir")
    {
        let name = entry.expect("verdicts entry").file_name();
        copy(&Path::new("models/board/V-TIERC-S1-1/verdicts").join(name));
    }
    let missing = bank_missing(&partial);
    std::fs::remove_dir_all(&partial).expect("temp dir removed");
    assert_eq!(
        missing,
        ["models/board/V-TIERC-S1-1/corpus/capture-recreate-probe-restool.mc"]
    );
}

/// The reference census passes step 0 (no dpaiop, dprtc.0 present); a dpaiop skips it;
/// the same census without dprtc.0 reads as the step-8 absence.
#[test]
fn the_census_greps_judge_the_reference_and_stray_censuses() {
    assert_eq!(hits(0, CLEAN_CENSUS), [DPRTC0]);
    assert_eq!(hits(0, STRAY_DPAIOP_CENSUS), [DPAIOP, DPRTC0]);
    assert_eq!(hits(8, CLEAN_CENSUS), [DPRTC0]);
    let destroyed: String = CLEAN_CENSUS
        .lines()
        .filter(|l| !l.starts_with("dprtc.0"))
        .flat_map(|l| [l, "\n"])
        .collect();
    assert_eq!(hits(8, &destroyed), Vec::<&str>::new());
}

/// The suite's greps and the Rust side close the loop (models/board/README.md "Sitting
/// vacuity").
#[test]
fn every_suite_grep_is_preflighted_or_named_live_only() {
    let live_only: Vec<(u32, &str)> = LIVE_ONLY.iter().map(|(s, p, _)| (*s, *p)).collect();
    let refusals = vacuity::refusals(SUITE, &PREFLIGHT_GREPS, &live_only);
    assert!(refusals.is_empty(), "{}", refusals.join("\n"));
}

/// Destructive-last (tier-c-families design D5): after the drive that destroys dprtc.0
/// the suite runs only the step-8 read-back and prints the closing reboot.
#[test]
fn nothing_follows_the_dprtc_destroy_but_the_read_back_and_reboot() {
    let lines: Vec<&str> = SUITE.lines().collect();
    let destroy = lines
        .iter()
        .position(|l| l.contains("vtiercs2_dprtc_destroy.itf.json --southbound-route dprtc=portal"))
        .expect("the destroy drive");
    let after: Vec<&str> = lines[destroy + 1..]
        .iter()
        .map(|l| l.trim())
        .filter(|l| {
            l.starts_with("step ") || l.starts_with("livediff ") || l.contains("restool dp")
        })
        .collect();
    assert_eq!(after, ["step 8 restool dprc show dprc.1"]);
    assert!(lines[destroy..].iter().any(|l| l.contains("REBOOT NOW")));
    assert!(
        lines[..destroy]
            .iter()
            .any(|l| l.contains("echo dprtc.0 > /sys/bus/fsl-mc/drivers/fsl_dpaa2_ptp/unbind")),
        "the unbind precedes the destroy"
    );
}

/// The `banked` expectations of each probe pass, as `(step, leg, probe id)`.
fn suite_banked() -> Vec<(u32, String, String)> {
    SUITE
        .lines()
        .filter_map(|l| l.strip_prefix("banked "))
        .flat_map(|rest| {
            let mut words = rest.split_whitespace();
            let step: u32 = words.next().and_then(|n| n.parse().ok()).expect("a step");
            words
                .map(|b| {
                    let (leg, id) = b.split_once(':').expect("leg:probe-id");
                    (step, leg.to_owned(), id.to_owned())
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The declared probes of the lx2160a export as `(family, leg, probe id)`: the portal leg
/// always, the restool leg for a both-leg probe. The export is read as text (the test
/// crate carries no JSON dependency): `cue export` indents a probe key by 8 spaces and its
/// fields by 12.
fn declared() -> Vec<(String, String, String)> {
    let export = std::fs::read_to_string(repo().join("data/dpaa2/lx2160a/gen/lx2160a.json"))
        .expect("the export is committed");
    let block = &export[export
        .find("\n    \"refusal_probes\": {")
        .expect("the export declares refusal_probes")..];
    let block = &block[..=block[1..].find("\n    }").expect("the block closes")];
    let field = |line: &str, key: &str| {
        line.strip_prefix(&format!("            \"{key}\": \""))
            .and_then(|v| v.split('"').next())
            .map(str::to_owned)
    };
    let mut out = Vec::new();
    let (mut id, mut family) = (String::new(), String::new());
    for line in block.lines() {
        if let Some(key) = line
            .strip_prefix("        \"")
            .and_then(|k| k.strip_suffix("\": {"))
        {
            key.clone_into(&mut id);
        } else if let Some(f) = field(line, "family") {
            family = f;
        } else if let Some(legs) = field(line, "legs") {
            out.push((family.clone(), "portal".to_owned(), id.clone()));
            if legs == "both" {
                out.push((family.clone(), "restool".to_owned(), id.clone()));
            }
        }
    }
    out
}

/// The probe legs the suite expects banked are exactly the CUE declarations, step 2
/// dpaiop and step 3 dprtc, each pass carrying `--refusal-probes` for its family.
#[test]
fn the_banked_probe_legs_match_the_cue_declarations() {
    let mut expected: Vec<(u32, String, String)> = declared()
        .into_iter()
        .map(|(family, leg, id)| {
            let step = match family.as_str() {
                "dpaiop" => 2,
                "dprtc" => 3,
                other => panic!("no S2 pass for declared family {other}"),
            };
            (step, leg, id)
        })
        .collect();
    let mut banked = suite_banked();
    expected.sort();
    banked.sort();
    assert_eq!(banked.len(), 7);
    assert_eq!(banked, expected);
    for (step, family) in [(2, "dpaiop"), (3, "dprtc")] {
        let line = format!(
            "livediff {step} --trace models/board/V-TIERC-S2-1/vtiercs2_probes.itf.json --route {family}=portal --refusal-probes {family}"
        );
        assert!(SUITE.lines().any(|l| l == line), "{line}");
    }
    assert_eq!(FAMILIES, ["dpaiop", "dprtc"]);
}

/// The banking contract 7.2 consumes: each probe leg's bracket lands as
/// `capture-refusal-probes-<leg>-<probe-id>.mc` beside its pass's transcript, the name the
/// livediff tag `refusal-probes-<leg>-<probe-id>` and the recorder's `capture-<tag>.mc`
/// rule give.
#[test]
fn the_expected_capture_names_follow_the_bracket_convention() {
    assert!(SUITE.contains(r#"f="$RESULTS/step-$n/capture-refusal-probes-${b%%:*}-${b#*:}.mc""#));
    assert!(SUITE.contains(r#"--transcript "$RESULTS/step-$n/transcript.jsonl""#));
    for (_, leg, id) in suite_banked() {
        assert!(leg == "portal" || leg == "restool", "{leg}");
        let tag = format!("refusal-probes-{leg}-{id}");
        assert!(
            tag.len() <= 60
                && tag
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')),
            "{tag} survives the recorder's filename sanitizing unchanged"
        );
    }
}

/// The `mbt::actionTaken` names of a committed trace, read as text.
fn actions(trace: &str) -> Vec<String> {
    std::fs::read_to_string(repo().join(trace))
        .expect("the trace is committed")
        .split("\"mbt::actionTaken\":\"")
        .skip(1)
        .filter_map(|tail| tail.split('"').next())
        .map(str::to_owned)
        .collect()
}

/// The probe passes walk an init-only trace; the destroy walks one dprtc.0 destroy.
#[test]
fn the_traces_are_init_only_and_one_dprtc_destroy() {
    assert_eq!(
        actions("models/board/V-TIERC-S2-1/vtiercs2_probes.itf.json"),
        ["init"]
    );
    let destroy = "models/board/V-TIERC-S2-1/vtiercs2_dprtc_destroy.itf.json";
    assert_eq!(actions(destroy), ["init", "destroy"]);
    let itf = std::fs::read_to_string(repo().join(destroy)).expect("committed");
    assert!(itf.contains(
        "\"o\":{\"tag\":\"Some\",\"value\":{\"fam\":{\"tag\":\"Dprtc\",\"value\":{\"#tup\":[]}},\"num\":{\"#bigint\":\"0\"}"
    ));
}

/// The postboot half indexes under the `<id>-<suffix>` rule and reads dprtc.0 back.
#[test]
fn the_postboot_half_checks_the_restore() {
    let postboot =
        std::fs::read_to_string(repo().join("models/board/V-TIERC-S2-1/postboot.probes.json"))
            .expect("committed");
    assert!(postboot.contains("\"suite\": \"V-TIERC-S2-1-postboot\""));
    assert!(postboot.contains("\"object\": \"dprtc.0\", \"presence\": \"present\""));
    assert!(postboot.contains("fsl_dpaa2_ptp"));
    assert!(SUITE.contains("drive --probes models/board/V-TIERC-S2-1/postboot.probes.json"));
}
