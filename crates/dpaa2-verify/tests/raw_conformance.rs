//! The raw-surface MBT-conformance CI rung (task 3.3e, bead gqf.48): every frozen
//! raw trace serializes to a TOML document on the real `dpaa2-config` surface, feeds
//! through `parse_str`, and the Rust verdict is asserted to agree with the model's
//! own frozen `parse` — the mechanism that catches a clause the model has and
//! `parse.rs` forgot, or vice versa (the gqf.39/gqf.40 bug class). The model is the
//! oracle; a regenerated trace whose model verdict no longer matches what `parse_str`
//! derives fails here loudly. Regenerate with `pnpm model:freeze-raw`.
//!
//! Coverage is asserted over the corpus, not by hand: the union of near-miss kinds
//! the frozen model verdicts carry must cover every dimension the dirty alphabet
//! reaches. A missing kind — an unpaired near-miss — is the gqf.39 hole shape and
//! fails the harness. Three traces carry a non-empty shared uplink: accepted and
//! its three unresolved refusals (bead dpaa2-controlplane-dla.4).

use std::collections::BTreeSet;

use dpaa2_config::parse_str;
use dpaa2_verify::intent::raw_itf::{
    Kind, ModelVerdict, kinds, normalize, parse_raw_case, to_toml,
};

/// Every committed raw trace under `models/traces/intent/` (freeze names, sans suffix).
const TRACES: &[&str] = &[
    "rawAcceptedTrace",
    "rawReservedKernelTrace",
    "rawDuplicateNameTrace",
    "rawSelfLoopTrace",
    "rawUnresolvedMemberTrace",
    "rawUnknownFamilyTrace",
    "rawDanglingTenantTrace",
    "rawPoolContradictionTrace",
    "rawDirtyMixTrace",
    "rawRenamedFromDeclaredTrace",
    "rawRenameSwapTrace",
    "rawSharedUplinkAcceptedTrace",
    "rawSteeringTenantUnresolvedTrace",
    "rawUplinkAndConsumerUnresolvedTrace",
];

/// Every near-miss dimension the corpus must exercise (the task 3.3e list): reserved
/// kernel, duplicate name, self-loop link, unresolved member, unknown family, dangling
/// tenant reference (`TenantAbsent`), both isolation/pool contradictions, and a
/// `renamed = { from }` naming a declared-and-not-itself-renamed construct (task 6.3).
/// The three unresolved shared-uplink references join them (bead dpaa2-controlplane-dla.4).
const REQUIRED_KINDS: &[Kind] = &[
    Kind::ReservedKernel,
    Kind::DuplicateName,
    Kind::RawLinkSelfLoop,
    Kind::RawMemberUnresolved,
    Kind::UnknownExtraFamily,
    Kind::TenantAbsent,
    Kind::PoolWithoutRestricted,
    Kind::RestrictedWithoutPool,
    Kind::RenamedFromDeclared,
    Kind::SteeringTenantUnresolved,
    Kind::UplinkUnresolved,
    Kind::ConsumerUnresolved,
];

fn load(file: &str) -> String {
    let path = format!(
        "{}/../../models/traces/intent/{file}.itf.json",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

#[test]
fn raw_traces_conform_to_the_config_parser() {
    let mut seen_accepted = false;
    let mut seen_kinds: BTreeSet<Kind> = BTreeSet::new();

    for file in TRACES {
        let case = parse_raw_case(&load(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let toml = to_toml(&case.raw);
        let rust = parse_str(&toml);

        match &case.verdict {
            ModelVerdict::Ok(model_intent) => {
                seen_accepted = true;
                let mut rust_intent = rust.unwrap_or_else(|e| {
                    panic!("{file}: model accepts but parse.rs refuses: {e}\n--- TOML ---\n{toml}")
                });
                let mut model_intent = (**model_intent).clone();
                normalize(&mut rust_intent);
                normalize(&mut model_intent);
                assert_eq!(
                    rust_intent, model_intent,
                    "{file}: the parsed Intent diverges from the model's\n--- TOML ---\n{toml}"
                );
            }
            ModelVerdict::Refused(set) => {
                seen_kinds.extend(kinds(&case.verdict));
                let err = rust
                    .err()
                    .unwrap_or_else(|| {
                        panic!("{file}: model refuses but parse.rs accepts\n--- TOML ---\n{toml}")
                    })
                    .to_string();
                // parse.rs short-circuits with ONE error; the model carries the whole
                // set (the intent_raw.qnt DEVIATION). The Rust error must correspond to
                // at least one refusal in the model set.
                assert!(
                    set.iter().any(|r| r.matches_error(&err)),
                    "{file}: parse.rs error `{err}` matches no model refusal in {set:?}\n\
                     --- TOML ---\n{toml}"
                );
            }
        }
    }

    assert!(seen_accepted, "the corpus visited no accepted state");
    for kind in REQUIRED_KINDS {
        assert!(
            seen_kinds.contains(kind),
            "near-miss kind {kind:?} is absent from the trace corpus — an unpaired \
             near-miss is the gqf.39 hole shape; add a trace that reaches it"
        );
    }
}

#[test]
fn conformance_detects_a_diverging_intent() {
    // Mutating the raw under a frozen ParseOk must break the diff: bumping the
    // accepted crypto's flows (a leaf with no cross-references, so it still parses)
    // yields an Intent the model's frozen one no longer equals — the comparator must
    // catch it, so the accepted arm is not vacuous.
    let mut case = parse_raw_case(&load("rawAcceptedTrace")).expect("parse");
    let ModelVerdict::Ok(model_intent) = &case.verdict else {
        panic!("rawAcceptedTrace is not accepted");
    };
    case.raw.crypto[0].flows += 1;
    let mut rust_intent = parse_str(&to_toml(&case.raw)).expect("still parses");
    let mut model_intent = (**model_intent).clone();
    normalize(&mut rust_intent);
    normalize(&mut model_intent);
    assert_ne!(
        rust_intent, model_intent,
        "a bumped crypto flows must diverge from the frozen accepted Intent"
    );
}

#[test]
fn conformance_detects_a_diverging_shared_uplink() {
    // Dropping a consumer still parses, but the Intent no longer equals the frozen one.
    let mut case = parse_raw_case(&load("rawSharedUplinkAcceptedTrace")).expect("parse");
    let ModelVerdict::Ok(model_intent) = &case.verdict else {
        panic!("rawSharedUplinkAcceptedTrace is not accepted");
    };
    for u in case.raw.shared_uplinks.values_mut() {
        u.consumers.pop();
    }
    let mut rust_intent = parse_str(&to_toml(&case.raw)).expect("still parses");
    let mut model_intent = (**model_intent).clone();
    normalize(&mut rust_intent);
    normalize(&mut model_intent);
    assert_ne!(
        rust_intent, model_intent,
        "rawSharedUplinkAcceptedTrace: a dropped consumer must diverge from the frozen Intent"
    );
}

#[test]
fn conformance_refuses_a_raw_missing_shared_uplinks_or_a_malformed_one() {
    // A stale trace that lacks a model field must fail to decode, and so must a shared
    // uplink entry missing one of its fields.
    let trace: serde_json::Value = serde_json::from_str(&load("rawAcceptedTrace")).expect("json");
    let mut missing = trace.clone();
    missing["states"][0]["raw"]
        .as_object_mut()
        .expect("raw record")
        .remove("sharedUplinks");
    let error = parse_raw_case(&missing.to_string())
        .err()
        .expect("a missing key must not decode");
    assert!(error.contains("sharedUplinks"), "{error}");
    let mut malformed = trace;
    malformed["states"][0]["raw"]["sharedUplinks"] = serde_json::json!({ "#map": [["up0", {}]] });
    let error = parse_raw_case(&malformed.to_string())
        .err()
        .expect("a malformed shared uplink must not decode");
    assert!(error.contains("steeredBy"), "{error}");
}

#[test]
fn a_trace_with_two_states_fails_decode() {
    // Only one state is replayed, so a second one must not pass unread (bead dpaa2-controlplane-dla.3).
    let mut trace: serde_json::Value =
        serde_json::from_str(&load("rawAcceptedTrace")).expect("json");
    let states = trace["states"].as_array_mut().expect("states");
    states.push(states[0].clone());
    let error = parse_raw_case(&trace.to_string())
        .err()
        .expect("two states must not decode");
    assert!(error.contains("2 states"), "{error}");
}

/// Every trace under `models/traces/intent/` that starts with `raw` is listed, so a newly frozen
/// trace cannot go unreplayed (bead dpaa2-controlplane-dla.3).
#[test]
fn every_committed_trace_is_listed() {
    let dir = format!("{}/../../models/traces/intent", env!("CARGO_MANIFEST_DIR"));
    let on_disk: BTreeSet<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("read {dir}: {e}"))
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".itf.json").map(str::to_owned))
        .filter(|n| n.starts_with("raw"))
        .collect();
    for file in TRACES {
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
