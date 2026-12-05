//! The intent ITF-replay CI rung (task 3.2, design D9; ADR-0006): every committed intent
//! trace replays green against the Rust `compile`, board-free. The model is the
//! oracle — a regenerated trace whose model outcome no longer equals what
//! `compile` derives fails here loudly; regenerate with `pnpm model:freeze-intent`
//! and reconcile the transcription.
//!
//! Coverage: one Ok per scenario family and every refused twin, so both arms of
//! `compile` replay (models/intent/replay.qnt), plus a non-empty shared uplink on
//! both arms (bead dpaa2-controlplane-dla.4).

use std::collections::BTreeSet;

use dpaa2_verify::intent::intent_itf::parse_case;

/// Every committed trace under `models/traces/intent/`, with the arm it exercises.
const TRACES: &[(&str, Arm)] = &[
    ("fabricAcceptedTrace", Arm::Ok),
    ("fabricRefusedTrace", Arm::Refused),
    ("vfabricAcceptedTrace", Arm::Ok),
    ("vfabricRefusedTrace", Arm::Refused),
    ("routerAcceptedTrace", Arm::Ok),
    ("routerRefusedTrace", Arm::Refused),
    ("vwireAcceptedTrace", Arm::Ok),
    ("vwireRefusedTrace", Arm::Refused),
    ("referenceAcceptedTrace", Arm::Ok),
    ("queueEnvelopeRefusedTrace", Arm::Refused),
    ("sharedUplinkAcceptedTrace", Arm::Ok),
    ("sharedUplinkRefusedTrace", Arm::Refused),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Arm {
    Ok,
    Refused,
}

fn load(file: &str) -> String {
    let path = format!(
        "{}/../../models/traces/intent/{file}.itf.json",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

#[test]
fn intent_traces_replay_green() {
    for (file, arm) in TRACES {
        let case = parse_case(&load(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let observed = if case.outcome.is_ok() {
            Arm::Ok
        } else {
            Arm::Refused
        };
        assert_eq!(observed, *arm, "{file}: unexpected compile arm");
        assert_eq!(
            case.rust_outcome(),
            case.outcome,
            "{file}: Rust compile diverges from the model's frozen outcome"
        );
    }
}

#[test]
fn replay_detects_a_diverging_outcome() {
    // Mutating the intent under a frozen outcome must break the diff: the
    // fabric accepted intent with its budget starved is refused, not the Ok
    // the trace froze — the comparator must catch the mismatch.
    let mut case = parse_case(&load("fabricAcceptedTrace")).expect("parse");
    for t in &mut case.intent.tenants {
        if t.name.as_str() == "router" {
            t.max_cores = 1;
        }
    }
    assert_ne!(
        case.rust_outcome(),
        case.outcome,
        "a starved budget must diverge from the frozen Ok"
    );
}

#[test]
fn replay_detects_a_diverging_shared_uplink() {
    // Dropping a consumer leaves one downlink, so the frozen Ok no longer matches.
    let mut case = parse_case(&load("sharedUplinkAcceptedTrace")).expect("parse");
    case.intent.shared_uplinks[0].consumers.pop();
    assert_ne!(
        case.rust_outcome(),
        case.outcome,
        "sharedUplinkAcceptedTrace: a dropped consumer must diverge from the frozen Ok"
    );
}

#[test]
fn replay_refuses_a_trace_missing_shared_uplinks() {
    // A stale trace that lacks a model field must fail to decode, never read a default.
    let mut trace: serde_json::Value =
        serde_json::from_str(&load("fabricAcceptedTrace")).expect("json");
    trace["states"][0]["intent"]
        .as_object_mut()
        .expect("intent record")
        .remove("sharedUplinks");
    let error = parse_case(&trace.to_string())
        .err()
        .expect("a missing key must not decode");
    assert!(error.contains("sharedUplinks"), "{error}");
}

#[test]
fn replay_refuses_a_trace_missing_a_derived_family_ceiling() {
    // A trace whose ceilings lack a derived family must fail to decode (bead dpaa2-controlplane-dla.5).
    let mut trace: serde_json::Value =
        serde_json::from_str(&load("fabricAcceptedTrace")).expect("json");
    trace["states"][0]["inv"]["ceilings"]["#map"]
        .as_array_mut()
        .expect("ceilings map")
        .retain(|pair| pair[0]["tag"] != "Dpdmux");
    let error = parse_case(&trace.to_string())
        .err()
        .expect("a missing ceiling must not decode");
    assert!(
        error.contains("ceilings") && error.contains("Dpdmux"),
        "{error}"
    );
}

#[test]
fn a_trace_with_two_states_fails_decode() {
    // Only one state is replayed, so a second one must not pass unread (bead dpaa2-controlplane-dla.3).
    let mut trace: serde_json::Value =
        serde_json::from_str(&load("fabricAcceptedTrace")).expect("json");
    let states = trace["states"].as_array_mut().expect("states");
    states.push(states[0].clone());
    let error = parse_case(&trace.to_string())
        .err()
        .expect("two states must not decode");
    assert!(error.contains("2 states"), "{error}");
}

/// Every trace under `models/traces/intent/` that is neither a raw nor an edits trace is listed, so a newly frozen
/// trace cannot go unreplayed (bead dpaa2-controlplane-dla.3).
#[test]
fn every_committed_trace_is_listed() {
    let dir = format!("{}/../../models/traces/intent", env!("CARGO_MANIFEST_DIR"));
    let on_disk: BTreeSet<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("read {dir}: {e}"))
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".itf.json").map(str::to_owned))
        .filter(|n| !n.starts_with("raw") && !n.starts_with("edits"))
        .collect();
    for (file, _) in TRACES {
        assert!(
            on_disk.contains(*file),
            "listed trace {file} is missing on disk"
        );
    }
    assert_eq!(
        on_disk.len(),
        TRACES.len(),
        "an unlisted trace file is present"
    );
}
