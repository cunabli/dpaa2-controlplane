//! V-TIERC-S1-1 rev-4 offline replay: each family's banked live-differential
//! verdict re-derives from its raw transcript, board-free (tier-c-families task
//! 6.3; CLAUDE.md rule 6).
//!
//! The transcripts under `models/board/V-TIERC-S1-1/verdicts/` are byte-identical
//! copies of the sitting's `results/V-TIERC-S1-1-rev4/step-<n>/transcript.jsonl`,
//! which is gitignored and archived in the tier-C S1 evidence tarball.

use dpaa2_verify::board::verdict::{fnv1a64, from_transcript, parse_index};

fn read_repo(rel: &str) -> String {
    let p = format!("{}/../../{rel}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {p}: {e}"))
}

#[test]
fn the_rev4_transcripts_rederive_the_banked_verdicts() {
    let index = parse_index(&read_repo("models/board/VERDICTS.json")).expect("parse VERDICTS.json");
    for (family, steps) in [("dpci", 14), ("dpdcei", 10), ("dpdmai", 10), ("dpdbg", 2)] {
        let name = format!("rev4-{family}-transcript.jsonl");
        let text = read_repo(&format!("models/board/V-TIERC-S1-1/verdicts/{name}"));
        let label = format!("V-TIERC-S1-1/{family}");
        assert_eq!(
            fnv1a64(&text),
            index["V-TIERC-S1-1"][&label].source_hash,
            "{family}"
        );
        let verdict = from_transcript(Some(&label), &name, &text, 4, String::new())
            .unwrap_or_else(|e| panic!("{family}: {e}"));
        assert!(verdict.pass, "{family}");
        assert_eq!((verdict.judged, verdict.passed), (steps, steps), "{family}");
    }
}

/// V-TIERC-S2-1 rev 1: the probe passes, the attended dprtc destroy, and the postboot
/// probes re-derive their banked verdicts from the byte-identical record copies
/// (tier-c-families task 7.2).
#[test]
fn the_s2_records_rederive_the_banked_verdicts() {
    let index = parse_index(&read_repo("models/board/VERDICTS.json")).expect("parse VERDICTS.json");
    for (suite, label, name, steps) in [
        ("V-TIERC-S2-1", "dpaiop", "dpaiop-transcript.jsonl", 0),
        ("V-TIERC-S2-1", "dprtc", "dprtc-transcript.jsonl", 0),
        (
            "V-TIERC-S2-1",
            "dprtc-destroy",
            "dprtc-destroy-transcript.jsonl",
            1,
        ),
        ("V-TIERC-S2-1-postboot", "postboot", "postboot.jsonl", 2),
    ] {
        let text = read_repo(&format!("models/board/V-TIERC-S2-1/record/{name}"));
        let label = format!("V-TIERC-S2-1/{label}");
        assert_eq!(fnv1a64(&text), index[suite][&label].source_hash, "{label}");
        let verdict = from_transcript(Some(&label), name, &text, 1, String::new())
            .unwrap_or_else(|e| panic!("{label}: {e}"));
        assert!(verdict.pass, "{label}");
        assert_eq!((verdict.judged, verdict.passed), (steps, steps), "{label}");
    }
}
