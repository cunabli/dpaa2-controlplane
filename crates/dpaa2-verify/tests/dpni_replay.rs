//! The dpni create-surface ITF-replay CI rung (dpni-typestate task 5.1, design D8): every
//! committed dpni trace replays green through the task-2.1/2.2 typestate core, board-free.
//! The model is the oracle — a regenerated trace whose world the Rust core no longer
//! reproduces fails here loudly; regenerate with `pnpm model:freeze-dpni` and reconcile
//! the transcription.
//!
//! Each trace is a directed run of `models/families/dpni_scenario.qnt` `dpni_scenario`; the ITF
//! carries the `world` states but not the action taken between them, so the replayer
//! infers the transition from the state delta (mirroring the model's action set) and
//! drives the real [`dpaa2_api::families::dpni`] core through it. The conformance is the
//! **observation** projection (dpni-typestate design D4): a created dpni is compared as its
//! read-back [`DpniObservation`], which drops write-only `dist_key_size`, so the write-only
//! trace's `dist_key_size = 56` is created (accept parity, checked at decode) yet never
//! rides the comparison. A refusal step records its class in `lastOutcome` and its input in
//! `lastAttempt`; the replayer re-derives the class from that input through the core
//! (dpni-typestate design D2; bead dpaa2-controlplane-t799.8.7):
//!
//!   - an out-of-envelope cfg is refused by the range constructors `RawCfg::refine` drives,
//!     the same ones a created block is decoded through;
//!   - an unpriced dataplane and construct derive no profile under [`derive_profile`];
//!   - a dead option is named by its own refusal.
//!
//! Every state pairs its outcome with an attempt that can produce it: a range refusal beside
//! a raw cfg, an unpriced refusal beside a derived request, a dead-option refusal beside the
//! same item, an acceptance beside `NoAttempt`. A trace holds a refused step exactly when its
//! run name says `Refused`.
//!
//! A create block whose frozen field falls outside the board-verified envelope has no Rust
//! constructor, so the decode fails and the replay panics — a model↔core divergence made
//! loud, exactly what this rung exists to catch.

use std::collections::BTreeSet;

use dpaa2_api::core::model::MacAddr;
use dpaa2_api::families::dpni::{
    DistKeySize, Dpni, DpniDisposition, DpniObservation, DpniOpt, NumQueues, ProfileOutcome,
    RawEscape, derive_profile, drift_disposition,
};
use dpaa2_verify::intent::dpni_itf::{
    Attempt, DpniOutcome, DpniPhase, DpniRefusal, DpniWorld, parse_dpni_trace,
};

/// Every committed trace under `models/traces/families/dpni/`, with the model face it pins
/// (the acceptance-criterion coverage list).
const TRACES: &[(&str, &str)] = &[
    (
        "scenarioPmdCreateReadbackTest",
        "PMD-profile create + read-back (16q/16tc, raw escape)",
    ),
    (
        "scenarioKernelCreateReadbackTest",
        "kernel-profile create + read-back (1q/1tc)",
    ),
    (
        "scenarioEnvelopeRefusedTest",
        "envelope refusal: num_queues 33 → RangeViolation, nothing created",
    ),
    (
        "scenarioDeadOptionRefusedTest",
        "dead-option refusal: --max-senders named, nothing created",
    ),
    (
        "scenarioNumRxTcsRefusedTest",
        "num_rx_tcs refusal: never-settable, shares the parity class",
    ),
    (
        "scenarioWriteOnlyDistKeySizeTest",
        "write-only dist_key_size 56 created, excluded from the read-back",
    ),
    (
        "scenarioPrimaryMacMutationTest",
        "primary-MAC mutation: runtime slot moves, create block untouched",
    ),
    (
        "scenarioMcClearedCreateReadbackTest",
        "MC-cleared create: HAS_REPLICATION + SHARED_CONGESTION requested, read-back strips both",
    ),
    (
        "scenarioUnpricedRefusedTest",
        "Unpriced refusal: UserspaceEvent derives no profile, nothing created",
    ),
];

fn load(file: &str) -> String {
    let path = format!(
        "{}/../../models/traces/families/dpni/{file}.itf.json",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// A trace/core disagreement — a FINDING, surfaced loudly, never papered over.
fn finding(file: &str, step: usize, msg: &str) -> ! {
    panic!("{file}: trace/core disagreement at step {step}: {msg}");
}

/// The comparable projection of a dpni world: a created dpni reduced to its read-back
/// [`DpniObservation`] (write-only `dist_key_size` dropped, dpni-typestate design D4), the
/// runtime MAC, and the recorded outcome. Both the frozen world and the Rust-driven core
/// project to this, and the replay's `==` is the whole conformance check.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Observed {
    dpni: Option<DpniObservation>,
    primary_mac: MacAddr,
    last_outcome: DpniOutcome,
}

/// The frozen world projected to its observable surface.
fn from_frozen(w: &DpniWorld) -> Observed {
    Observed {
        dpni: match &w.dpni {
            DpniPhase::Absent => None,
            DpniPhase::Created(cfg) => Some(DpniObservation::project(cfg)),
        },
        primary_mac: w.primary_mac,
        last_outcome: w.last_outcome,
    }
}

/// The running Rust core projected to the same observable surface.
fn from_core(handle: Option<&Dpni>, mac: MacAddr, last: DpniOutcome) -> Observed {
    Observed {
        dpni: handle.map(|d| DpniObservation::project(d.cfg())),
        primary_mac: mac,
        last_outcome: last,
    }
}

/// An outcome sits beside an attempt that can produce it (bead dpaa2-controlplane-t799.8.7).
fn check_pairing(file: &str, step: usize, w: &DpniWorld) {
    match (w.last_outcome, &w.last_attempt) {
        (DpniOutcome::Accepted, Attempt::NoAttempt)
        | (DpniOutcome::Refused(DpniRefusal::RangeViolation), Attempt::CreateRawAttempt(_))
        | (
            DpniOutcome::Refused(DpniRefusal::UnpricedDataplane),
            Attempt::CreateDerivedAttempt { .. },
        ) => {}
        (
            DpniOutcome::Refused(DpniRefusal::DeadOption(u)),
            Attempt::CreateUnrepresentableAttempt(recorded),
        ) if u == *recorded => {}
        (outcome, attempt) => finding(
            file,
            step,
            &format!("lastOutcome {outcome:?} beside lastAttempt {attempt:?}"),
        ),
    }
}

/// Re-derives the frozen refusal class from the input the model recorded beside it
/// (dpni-typestate design D2; bead dpaa2-controlplane-t799.8.7). The class is matched to the
/// attempt variant by `check_pairing`, which reports a refusal beside `NoAttempt`.
fn check_refused(file: &str, step: usize, class: DpniRefusal, attempt: &Attempt) {
    match attempt {
        // The range constructors a created block is decoded through refuse the recorded cfg
        // (dpni_lifecycle.qnt `inEnvelope`).
        Attempt::CreateRawAttempt(raw) => {
            if let Ok(cfg) = raw.refine() {
                finding(
                    file,
                    step,
                    &format!(
                        "the range constructors accept the recorded cfg the model refused as \
                         {class:?}: {cfg:?}"
                    ),
                );
            }
        }
        // The recorded request derives no profile (dpni.qnt `deriveProfile`).
        Attempt::CreateDerivedAttempt {
            dataplane,
            interface,
        } => {
            let profile = derive_profile(*dataplane, *interface);
            if profile != ProfileOutcome::Unpriced {
                finding(
                    file,
                    step,
                    &format!(
                        "derive_profile({dataplane:?}, {interface:?}) gives {profile:?}, the \
                         model refused it as {class:?}"
                    ),
                );
            }
        }
        // The recorded dead option / num_rx_tcs is named and refused, and folds into the
        // crate's error idiom (dpni_lifecycle.qnt `DeadOptionRefusal`).
        Attempt::CreateUnrepresentableAttempt(u) => {
            let refusal = u.refuse();
            assert_eq!(
                refusal.option(),
                *u,
                "{file}: dead-option refusal names {u:?}"
            );
            assert!(
                refusal.to_string().contains(u.name()),
                "{file}: rendered refusal names the item"
            );
        }
        Attempt::NoAttempt => {}
    }
}

/// Applies the transition inferred from `prev`→`next` to the running core, driving the real
/// typestate; returns the new handle, MAC, and recorded outcome.
fn apply(
    file: &str,
    step: usize,
    handle: Option<Dpni>,
    mac: MacAddr,
    prev: &DpniWorld,
    next: &DpniWorld,
) -> (Option<Dpni>, MacAddr, DpniOutcome) {
    // A refusal: the world is unchanged but for `lastOutcome`. Every refusing create of
    // `dpni_scenario.qnt` is guarded on an absent dpni.
    if let DpniOutcome::Refused(r) = next.last_outcome {
        if prev.dpni != DpniPhase::Absent {
            finding(file, step, "a refusal not recorded over an absent dpni");
        }
        check_refused(file, step, r, &next.last_attempt);
        return (handle, mac, DpniOutcome::Refused(r));
    }

    match (&prev.dpni, &next.dpni) {
        // create: Absent → Created(cfg). The decoded block is in-envelope (checked at
        // decode), so `Dpni::create` is infallible and carries it verbatim.
        (DpniPhase::Absent, DpniPhase::Created(cfg)) => {
            let dpni = Dpni::create(cfg.clone());
            assert_eq!(
                dpni.cfg(),
                cfg,
                "{file}: create must carry the block verbatim"
            );
            assert_eq!(
                dpni.primary_mac(),
                MacAddr::ZERO,
                "{file}: create starts the primary MAC at zero"
            );
            // The write-only law made load-bearing: the read-back is invariant under any
            // in-range dist_key_size (dpni-typestate design D4).
            let mut zeroed = cfg.clone();
            zeroed.dist_key_size = DistKeySize::DEFAULT;
            assert_eq!(
                DpniObservation::project(cfg),
                DpniObservation::project(&zeroed),
                "{file}: dist_key_size must not ride the observation"
            );
            (Some(dpni), MacAddr::ZERO, DpniOutcome::Accepted)
        }
        // primary-MAC mutation: Created(cfg) → Created(cfg), MAC moves. The one runtime
        // mutation; the immutable create block is untouched (dpni-typestate design D1).
        (DpniPhase::Created(cfg), DpniPhase::Created(next_cfg))
            if cfg == next_cfg && next.primary_mac != mac =>
        {
            let mut dpni =
                handle.unwrap_or_else(|| finding(file, step, "mac mutation without a live dpni"));
            let new_mac = next.primary_mac;
            dpni.set_primary_mac(new_mac);
            assert_eq!(
                dpni.cfg(),
                cfg,
                "{file}: the create block stays immutable under a MAC set"
            );
            assert_eq!(
                drift_disposition(cfg, new_mac, &DpniObservation::project(cfg), mac),
                DpniDisposition::PrimaryMacMutation,
                "{file}: a MAC-only difference plans the mutation"
            );
            (Some(dpni), new_mac, DpniOutcome::Accepted)
        }
        _ => finding(
            file,
            step,
            &format!(
                "no transition mirrors delta {:?} → {:?}",
                prev.dpni, next.dpni
            ),
        ),
    }
}

/// Replays one frozen trace through the core, step by step.
fn replay(file: &str, face: &str, json: &str) {
    let states = parse_dpni_trace(json).unwrap_or_else(|e| panic!("{file}: {e}"));
    assert!(
        states.len() >= 2,
        "{file}: a directed run has at least two states"
    );

    // The Rust world starts at `init`: no dpni, a zero primary MAC.
    let mut handle: Option<Dpni> = None;
    let mut mac = MacAddr::ZERO;
    let mut last = DpniOutcome::Accepted;
    check_pairing(file, 0, &states[0]);
    assert_eq!(
        from_core(handle.as_ref(), mac, last),
        from_frozen(&states[0]),
        "{file} ({face}): initial world diverges"
    );

    for (i, next) in states.iter().enumerate().skip(1) {
        let prev = &states[i - 1];
        let (new_handle, new_mac, outcome) = apply(file, i, handle, mac, prev, next);
        check_pairing(file, i, next);
        handle = new_handle;
        mac = new_mac;
        last = outcome;
        assert_eq!(
            from_core(handle.as_ref(), mac, last),
            from_frozen(next),
            "{file} ({face}): world diverges after step {i}"
        );
    }
}

#[test]
fn dpni_traces_replay_green() {
    for (file, face) in TRACES {
        replay(file, face, &load(file));
    }
}

/// A refusal recorded over a created dpni is no model step, even with the world unchanged
/// (bead dpaa2-controlplane-dla.3).
#[test]
#[should_panic(expected = "a refusal not recorded over an absent dpni")]
fn refusal_over_a_created_dpni_fails_replay() {
    let file = "scenarioPrimaryMacMutationTest";
    let mut root: serde_json::Value = serde_json::from_str(&load(file)).unwrap();
    root["states"][2]["world"]["primaryMac"] = root["states"][1]["world"]["primaryMac"].clone();
    root["states"][2]["world"]["lastOutcome"] = serde_json::json!({
        "tag": "Refused",
        "value": { "tag": "RangeViolation", "value": { "#tup": [] } },
    });
    replay(file, "perturbed", &root.to_string());
}

/// Requires a refused step in a trace exactly when its run name says `Refused`.
fn check_refusal_named(file: &str, json: &str) {
    let refused = parse_dpni_trace(json)
        .unwrap_or_else(|e| panic!("{file}: {e}"))
        .iter()
        .any(|w| {
            matches!(w.last_outcome, DpniOutcome::Refused(_))
                && w.last_attempt != Attempt::NoAttempt
        });
    assert_eq!(
        refused,
        file.contains("Refused"),
        "{file}: holding a refused step disagrees with the run name"
    );
}

/// A trace holds a refused step exactly when its run name says `Refused` (bead dpaa2-controlplane-t799.8.7).
#[test]
fn refused_steps_appear_exactly_in_traces_named_refused() {
    for (file, _) in TRACES {
        check_refusal_named(file, &load(file));
    }
}

/// A trace named `Refused` whose refusals turn accepted fails the check (bead dpaa2-controlplane-t799.8.7).
#[test]
#[should_panic(
    expected = "scenarioEnvelopeRefusedTest: holding a refused step disagrees with the run name"
)]
fn refusal_named_trace_without_a_refused_step_fails() {
    let file = "scenarioEnvelopeRefusedTest";
    let json = perturbed(&load(file), |s| {
        let w = world_where(s, "CreateRawAttempt");
        w["lastOutcome"] = serde_json::json!({ "tag": "Accepted", "value": { "#tup": [] } });
        w["lastAttempt"] = serde_json::json!({ "tag": "NoAttempt", "value": { "#tup": [] } });
    });
    check_refusal_named(file, &json);
}

/// The trace JSON with `edit` applied to its states.
fn perturbed(json: &str, edit: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut root: serde_json::Value = serde_json::from_str(json).unwrap();
    edit(&mut root["states"]);
    root.to_string()
}

/// The first frozen `world` whose `lastAttempt` carries this tag.
fn world_where<'a>(states: &'a mut serde_json::Value, attempt: &str) -> &'a mut serde_json::Value {
    states
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .map(|s| &mut s["world"])
        .find(|w| w["lastAttempt"]["tag"] == attempt)
        .unwrap_or_else(|| panic!("no state records {attempt}"))
}

/// A range refusal whose recorded cfg sits inside the envelope fails the replay (bead
/// dpaa2-controlplane-t799.8.7).
#[test]
#[should_panic(
    expected = "the range constructors accept the recorded cfg the model refused as RangeViolation"
)]
fn range_refusal_of_an_in_envelope_cfg_fails_replay() {
    let file = "scenarioEnvelopeRefusedTest";
    let json = perturbed(&load(file), |s| {
        world_where(s, "CreateRawAttempt")["lastAttempt"]["value"]["numQueues"] =
            serde_json::json!({ "#bigint": "32" });
    });
    replay(file, "perturbed", &json);
}

/// An unpriced refusal whose recorded request is priced fails the replay (bead
/// dpaa2-controlplane-t799.8.7).
#[test]
#[should_panic(
    expected = "derive_profile(UserspacePoll, Loopback) gives Derived(Pmd), the model refused it as UnpricedDataplane"
)]
fn unpriced_refusal_of_a_priced_request_fails_replay() {
    let file = "scenarioUnpricedRefusedTest";
    let json = perturbed(&load(file), |s| {
        world_where(s, "CreateDerivedAttempt")["lastAttempt"]["value"]["dataplane"] =
            serde_json::json!({ "tag": "UserspacePoll", "value": { "#tup": [] } });
    });
    replay(file, "perturbed", &json);
}

/// A dead-option refusal beside another recorded item fails the pairing (bead
/// dpaa2-controlplane-t799.8.7).
#[test]
#[should_panic(
    expected = "lastOutcome Refused(DeadOption(MaxSenders)) beside lastAttempt CreateUnrepresentableAttempt(NumRxTcs)"
)]
fn dead_option_refusal_beside_another_item_fails_replay() {
    let file = "scenarioDeadOptionRefusedTest";
    let json = perturbed(&load(file), |s| {
        world_where(s, "CreateUnrepresentableAttempt")["lastAttempt"]["value"] =
            serde_json::json!({ "tag": "NumRxTcs", "value": { "#tup": [] } });
    });
    replay(file, "perturbed", &json);
}

/// A refusal beside no attempt fails the pairing (bead dpaa2-controlplane-t799.8.7).
#[test]
#[should_panic(expected = "lastOutcome Refused(RangeViolation) beside lastAttempt NoAttempt")]
fn refusal_without_an_attempt_fails_replay() {
    let file = "scenarioEnvelopeRefusedTest";
    let json = perturbed(&load(file), |s| {
        world_where(s, "CreateRawAttempt")["lastAttempt"] =
            serde_json::json!({ "tag": "NoAttempt", "value": { "#tup": [] } });
    });
    replay(file, "perturbed", &json);
}

/// A raw attempt beside an accepted create fails the pairing (bead dpaa2-controlplane-t799.8.7).
#[test]
#[should_panic(expected = "lastOutcome Accepted beside lastAttempt CreateRawAttempt")]
fn attempt_beside_an_accepted_create_fails_replay() {
    let file = "scenarioPmdCreateReadbackTest";
    let json = perturbed(&load(file), |s| {
        let w = s
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .map(|s| &mut s["world"])
            .find(|w| w["dpni"]["tag"] == "Created")
            .unwrap();
        w["lastAttempt"] =
            serde_json::json!({ "tag": "CreateRawAttempt", "value": w["dpni"]["value"] });
    });
    replay(file, "perturbed", &json);
}

/// A refusal beside the attempt of another create face fails the pairing (bead
/// dpaa2-controlplane-t799.8.7).
#[test]
#[should_panic(
    expected = "lastOutcome Refused(UnpricedDataplane) beside lastAttempt CreateUnrepresentableAttempt(MaxSenders)"
)]
fn refusal_beside_another_attempt_variant_fails_replay() {
    let file = "scenarioUnpricedRefusedTest";
    let json = perturbed(&load(file), |s| {
        world_where(s, "CreateDerivedAttempt")["lastAttempt"] = serde_json::json!({
            "tag": "CreateUnrepresentableAttempt",
            "value": { "tag": "MaxSenders", "value": { "#tup": [] } },
        });
    });
    replay(file, "perturbed", &json);
}

/// A missing `lastAttempt`, an unknown attempt tag, and a malformed recorded payload fail the
/// decode by name (bead dpaa2-controlplane-t799.8.7).
#[test]
fn malformed_attempt_fails_decode() {
    let json = load("scenarioEnvelopeRefusedTest");
    let missing = perturbed(&json, |s| {
        s[0]["world"].as_object_mut().unwrap().remove("lastAttempt");
    });
    let err = parse_dpni_trace(&missing).expect_err("a missing attempt must fail");
    assert!(err.contains("missing field `lastAttempt`"), "{err}");
    let unknown = perturbed(&json, |s| {
        s[0]["world"]["lastAttempt"] =
            serde_json::json!({ "tag": "GuessedAttempt", "value": { "#tup": [] } });
    });
    let err = parse_dpni_trace(&unknown).expect_err("an unknown attempt must fail");
    assert!(
        err.contains("unknown Attempt tag `GuessedAttempt`"),
        "{err}"
    );
    let malformed = perturbed(&json, |s| {
        world_where(s, "CreateRawAttempt")["lastAttempt"]["value"]
            .as_object_mut()
            .unwrap()
            .remove("numQueues");
    });
    let err = parse_dpni_trace(&malformed).expect_err("a malformed payload must fail");
    assert!(
        err.contains("CreateRawAttempt payload: missing field `numQueues`"),
        "{err}"
    );
    let unpriced = load("scenarioUnpricedRefusedTest");
    let malformed = perturbed(&unpriced, |s| {
        world_where(s, "CreateDerivedAttempt")["lastAttempt"]["value"]["interface"] =
            serde_json::json!({ "tag": "GuessedConstruct", "value": { "#tup": [] } });
    });
    let err = parse_dpni_trace(&malformed).expect_err("a malformed request must fail");
    assert!(
        err.contains(
            "CreateDerivedAttempt payload: unknown InterfaceConstruct tag `GuessedConstruct`"
        ),
        "{err}"
    );
}

/// A tampered expectation must break the diff — the replay is load-bearing, not a rubber
/// stamp (mirrors `dprc_replay.rs`'s divergence guard).
#[test]
fn replay_detects_a_diverging_world() {
    let states = parse_dpni_trace(&load("scenarioPmdCreateReadbackTest")).unwrap();
    // Drive the real create, then compare against a tampered expectation whose num_queues
    // was flipped: the projection must differ.
    let (handle, mac, last) = apply(
        "scenarioPmdCreateReadbackTest",
        1,
        None,
        MacAddr::ZERO,
        &states[0],
        &states[1],
    );
    let DpniPhase::Created(cfg) = &states[1].dpni else {
        panic!("state 1 is a created dpni");
    };
    let mut tampered_cfg = cfg.clone();
    tampered_cfg.num_queues = NumQueues::new(1).unwrap();
    let tampered = Observed {
        dpni: Some(DpniObservation::project(&tampered_cfg)),
        primary_mac: MacAddr::ZERO,
        last_outcome: DpniOutcome::Accepted,
    };
    assert_ne!(
        from_core(handle.as_ref(), mac, last),
        tampered,
        "a flipped num_queues must diverge from the driven world"
    );
}

/// The MC-cleared trace decodes its `HasReplication` escape (dpni-hardening bead B, D2) and
/// the read-back strips both cleared bits: the create block keeps them verbatim, the
/// observation drops `SHARED_CONGESTION` and raw 0x4000 (V-DPNI-7/9 rev 2).
#[test]
fn mc_cleared_trace_decodes_and_readback_strips_both() {
    let states =
        parse_dpni_trace(&load("scenarioMcClearedCreateReadbackTest")).expect("decode with escape");
    let DpniPhase::Created(cfg) = &states[1].dpni else {
        panic!("state 1 is a created dpni");
    };
    assert!(
        cfg.options.contains(DpniOpt::SharedCongestion)
            && cfg.options.contains_escape(RawEscape::HasReplication),
        "the create block keeps both cleared bits verbatim"
    );
    let readback = DpniObservation::project(cfg).options;
    assert!(
        !readback.contains(DpniOpt::SharedCongestion)
            && !readback.contains_escape(RawEscape::HasReplication),
        "the read-back strips both MC-cleared bits"
    );
}

/// The frozen trace set covers every model face the freeze contract names, so a dropped
/// trace file fails CI rather than silently shrinking coverage.
#[test]
fn every_committed_trace_is_listed() {
    let dir = format!(
        "{}/../../models/traces/families/dpni",
        env!("CARGO_MANIFEST_DIR")
    );
    let on_disk: BTreeSet<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("read {dir}: {e}"))
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".itf.json").map(str::to_owned))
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

/// The decoder rejects a create block whose frozen field falls outside the board-verified
/// envelope — the loud model↔core divergence the rung exists to catch (a hand-built trace
/// stands in for a regenerated one the core no longer reproduces).
#[test]
fn decode_rejects_an_out_of_envelope_create() {
    // A minimal ITF world whose Created block carries num_queues 33 (> 32).
    let json = r##"{"states":[{"world":{
        "dpni":{"tag":"Created","value":{
            "options":{"flags":{"#set":[]},"escapes":{"#set":[]}},
            "numQueues":{"#bigint":"33"},"numTcs":{"#bigint":"0"},
            "macFilterEntries":{"#bigint":"0"},"vlanFilterEntries":{"#bigint":"0"},
            "qosEntries":{"#bigint":"0"},"fsEntries":{"#bigint":"0"},
            "numCgs":{"#bigint":"0"},"distKeySize":{"#bigint":"0"},
            "numCeetmCh":{"#bigint":"0"},"numOpr":{"#bigint":"0"},
            "rootContainer":false}},
        "primaryMac":[{"#bigint":"0"},{"#bigint":"0"},{"#bigint":"0"},{"#bigint":"0"},{"#bigint":"0"},{"#bigint":"0"}],
        "lastOutcome":{"tag":"Accepted","value":{"#tup":[]}}}}]}"##;
    let err = parse_dpni_trace(json).expect_err("num_queues 33 must have no constructor");
    assert!(err.contains("numQueues"), "{err}");
}
