//! The dpseci create-surface ITF-replay CI rung (dpseci-typestate task 2.3): every committed
//! dpseci trace replays green through the task-2.1 create-surface judgments, board-free. The
//! model is the oracle — a regenerated trace whose world the Rust judgments no longer reproduce
//! fails here loudly; regenerate with `pnpm model:freeze-dpseci` and reconcile the transcription.
//!
//! Each trace is a directed run of `models/families/dpseci_lifecycle.qnt` `dpseci_lifecycle`. The ITF
//! carries the `world` state but not the action between two states, so the replayer reduces each
//! state to its [`DpseciWorld`] vocabulary and asserts, at every state, that the Rust judgments
//! agree with the frozen fields (dpseci-typestate design D1):
//!
//!   - a model-created block is one `DpseciCfg::new` accepts, reading back the same queue count,
//!     priorities and options (the accept direction of class-for-class agreement);
//!   - DPSECI-I4: `DpseciCfg::congestion_backstop` equals whether `HAS_CG` is set — the backstop
//!     with-CG, no backstop without-CG;
//!   - a raw escape rides the mask attributed, never merged into the named flags;
//!   - a refusal left nothing created (`DpseciPhase::Absent`), and `DpseciCfg::new` refuses the
//!     cfg the model records in `lastAttempt` with the same class; a state equal to the one
//!     before is a kept state and is not re-judged (bead dpaa2-controlplane-t799.8.5);
//!   - a refusal sits beside a `CreateAttempt` and an acceptance beside `NoAttempt`.
//!
//! The property twin transcribes the model's `classify` order (queue envelope → count match →
//! per-entry range, the restool parse order, V-DPSECI-1 rev 1) and asserts it agrees with
//! `DpseciCfg::new` over the whole cfg surface — the same accept/refuse verdict AND the same
//! refusal variant — which pins length-coupling and both range judgments with no one-sided
//! refusal in either direction.

use std::collections::BTreeSet;

use dpaa2_api::families::dpseci::{DpseciCfg, DpseciOpt, OptionMask, RawEscape, Refusal};
use dpaa2_verify::intent::dpseci_itf::{
    Attempt, DpseciPhase, DpseciWorld, RawCfg, parse_dpseci_trace,
};
use proptest::prelude::*;

/// Every committed trace under `models/traces/families/dpseci/`, with the model face it pins.
const TRACES: &[(&str, &str)] = &[
    (
        "createAcceptedReadbackTest",
        "production child create + read-back (8q/prio2/HAS_CG+HAS_OPR+OPR_SHARED)",
    ),
    (
        "createRawEscapeReadbackTest",
        "raw escape 0x100 rides the mask attributed, not merged into flags",
    ),
    (
        "priorityZeroRefusedTest",
        "priority 0 refused → PriorityOutOfRange, nothing created",
    ),
    (
        "priorityAboveEightRefusedTest",
        "priority above 8 refused → PriorityOutOfRange, nothing created",
    ),
    (
        "priorityCountMismatchRefusedTest",
        "priorities count ≠ num-queues → PriorityCountMismatch, nothing created",
    ),
    (
        "queueCountOutOfRangeRefusedTest",
        "num-queues 17 > 16 → QueueCountOutOfRange, nothing created",
    ),
    (
        "congestionBirthWithCgTest",
        "DPSECI-I4 with HAS_CG: the kernel block carries the backstop",
    ),
    (
        "congestionBirthWithoutCgTest",
        "DPSECI-I4 without HAS_CG: the production shape carries no backstop",
    ),
    (
        "destroySoleResizePathTest",
        "destroy is the sole resize path (D5): Absent → Created → Absent",
    ),
];

fn load(file: &str) -> String {
    let path = format!(
        "{}/../../models/traces/families/dpseci/{file}.itf.json",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// A trace/core disagreement — a FINDING, surfaced loudly (mirrors `dpni_replay.rs`).
fn finding(file: &str, step: usize, msg: &str) -> ! {
    panic!("{file}: trace/core disagreement at step {step}: {msg}");
}

/// The per-state conformance: a created block is accepted-and-read-back by `DpseciCfg::new`
/// (DPSECI-I4 backstop and escape attribution with it), a refusal left nothing created and
/// re-derives from the recorded cfg, an absent state is one of the model's transitions out of
/// the state before it, and the outcome sits beside an attempt that can produce it.
fn check_state(file: &str, i: usize, prev: Option<&DpseciWorld>, w: &DpseciWorld) {
    match (&w.dpseci, w.last_outcome) {
        (DpseciPhase::Created(raw), None) => check_created(file, i, raw),
        // `createAt` refuses only over an absent dpseci and keeps it.
        (DpseciPhase::Absent, Some(class)) => {
            if prev.is_none_or(|p| p.dpseci != DpseciPhase::Absent) {
                finding(file, i, "a refusal not recorded over an absent dpseci");
            }
            if prev != Some(w)
                && let Attempt::CreateAttempt(raw) = &w.last_attempt
            {
                check_refused(file, i, raw, class);
            }
        }
        // Init, a destroy of a created dpseci, or a stutter.
        (DpseciPhase::Absent, None) => {
            if prev.is_some_and(|p| p.dpseci == DpseciPhase::Absent && p != w) {
                finding(file, i, "an accepted absent state no model step produces");
            }
        }
        (DpseciPhase::Created(_), Some(r)) => finding(
            file,
            i,
            &format!("a created object carries a refusal {r:?} — model↔core contradiction"),
        ),
    }
    match (w.last_outcome, &w.last_attempt) {
        (Some(_), Attempt::CreateAttempt(_)) | (None, Attempt::NoAttempt) => {}
        (outcome, attempt) => finding(
            file,
            i,
            &format!("lastOutcome {outcome:?} beside lastAttempt {attempt:?}"),
        ),
    }
}

/// A refused create: `DpseciCfg::new` refuses the recorded cfg with the frozen class (bead
/// dpaa2-controlplane-t799.8.5).
fn check_refused(file: &str, i: usize, raw: &RawCfg, class: Refusal) {
    match DpseciCfg::new(raw.options.clone(), raw.num_queues, raw.priorities.clone()) {
        Err(r) if r == class => {}
        Err(r) => finding(
            file,
            i,
            &format!("DpseciCfg::new refuses the recorded cfg as {r:?}, the model froze {class:?}"),
        ),
        Ok(_) => finding(
            file,
            i,
            &format!("DpseciCfg::new accepts the recorded cfg the model refused as {class:?}"),
        ),
    }
}

/// A model-created block: `DpseciCfg::new` accepts exactly it, reads it back verbatim, and the
/// congestion backstop (DPSECI-I4) tracks `HAS_CG`.
fn check_created(file: &str, i: usize, raw: &RawCfg) {
    let cfg = DpseciCfg::new(raw.options.clone(), raw.num_queues, raw.priorities.clone())
        .unwrap_or_else(|r| {
            finding(
                file,
                i,
                &format!("model created a cfg DpseciCfg::new refuses as {r:?}"),
            )
        });
    if cfg.num_queues() != raw.num_queues {
        finding(file, i, "num_queues reads back changed");
    }
    if cfg.priorities() != raw.priorities.as_slice() {
        finding(file, i, "priorities read back changed");
    }
    if cfg.options() != &raw.options {
        finding(file, i, "options read back changed (flag or escape drift)");
    }
    if cfg.congestion_backstop() != raw.options.contains(DpseciOpt::HasCg) {
        finding(
            file,
            i,
            "congestion_backstop disagrees with the HAS_CG bit (DPSECI-I4)",
        );
    }
}

/// Replays one frozen trace state by state.
fn replay(file: &str, face: &str, json: &str) {
    let states = parse_dpseci_trace(json).unwrap_or_else(|e| panic!("{file}: {e}"));
    assert!(
        states.len() >= 2,
        "{file} ({face}): a directed run has at least two states"
    );
    assert_eq!(
        states[0],
        DpseciWorld {
            dpseci: DpseciPhase::Absent,
            last_outcome: None,
            last_attempt: Attempt::NoAttempt,
        },
        "{file} ({face}): a directed run starts at init (Absent, Accepted, NoAttempt)"
    );
    for (i, w) in states.iter().enumerate() {
        check_state(file, i, i.checked_sub(1).map(|p| &states[p]), w);
    }
}

#[test]
fn dpseci_traces_replay_green() {
    for (file, face) in TRACES {
        replay(file, face, &load(file));
    }
}

/// A refusal recorded right after a destroy is no model step: `createAt` refuses only over an
/// absent dpseci, and `destroy` records `Accepted` (bead dpaa2-controlplane-dla.3).
#[test]
#[should_panic(expected = "a refusal not recorded over an absent dpseci")]
fn refusal_after_a_destroy_fails_replay() {
    let file = "destroySoleResizePathTest";
    let mut root: serde_json::Value = serde_json::from_str(&load(file)).unwrap();
    root["states"][2]["world"]["lastOutcome"] = serde_json::json!({
        "tag": "Refused",
        "value": { "tag": "PriorityOutOfRange", "value": { "#tup": [] } },
    });
    replay(file, "perturbed", &root.to_string());
}

/// Requires a refused step in a trace exactly when its run name says `Refused`.
fn check_refusal_named(file: &str, json: &str) {
    let refused = parse_dpseci_trace(json)
        .unwrap_or_else(|e| panic!("{file}: {e}"))
        .iter()
        .any(|w| w.last_outcome.is_some() && matches!(w.last_attempt, Attempt::CreateAttempt(_)));
    assert_eq!(
        refused,
        file.contains("Refused"),
        "{file}: holding a refused step disagrees with the run name"
    );
}

/// A trace holds a refused step exactly when its run name says `Refused` (bead dpaa2-controlplane-t799.8.5).
#[test]
fn refused_steps_appear_exactly_in_traces_named_refused() {
    for (file, _) in TRACES {
        check_refusal_named(file, &load(file));
    }
}

/// A trace named `Refused` whose refusals turn accepted fails the check (bead dpaa2-controlplane-t799.8.5).
#[test]
#[should_panic(
    expected = "priorityZeroRefusedTest: holding a refused step disagrees with the run name"
)]
fn refusal_named_trace_without_a_refused_step_fails() {
    let file = "priorityZeroRefusedTest";
    let json = perturbed(&load(file), |s| {
        let w = world_where(s, "CreateAttempt", "Refused");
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

/// The first frozen `world` whose `lastAttempt` and `lastOutcome` carry these tags.
fn world_where<'a>(
    states: &'a mut serde_json::Value,
    attempt: &str,
    outcome: &str,
) -> &'a mut serde_json::Value {
    states
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .map(|s| &mut s["world"])
        .find(|w| w["lastAttempt"]["tag"] == attempt && w["lastOutcome"]["tag"] == outcome)
        .unwrap_or_else(|| panic!("no state records {attempt} beside {outcome}"))
}

/// ITF priorities from plain numbers.
fn priorities(values: &[u32]) -> serde_json::Value {
    values
        .iter()
        .map(|p| serde_json::json!({ "#bigint": p.to_string() }))
        .collect()
}

/// A refused create whose recorded cfg `DpseciCfg::new` accepts fails the replay (bead
/// dpaa2-controlplane-t799.8.5).
#[test]
#[should_panic(
    expected = "DpseciCfg::new accepts the recorded cfg the model refused as PriorityOutOfRange"
)]
fn refused_create_of_an_accepted_cfg_fails_replay() {
    let file = "priorityZeroRefusedTest";
    let json = perturbed(&load(file), |s| {
        world_where(s, "CreateAttempt", "Refused")["lastAttempt"]["value"]["priorities"] =
            priorities(&[1, 1]);
    });
    replay(file, "perturbed", &json);
}

/// A refused create whose recorded cfg `DpseciCfg::new` refuses with another class fails the
/// replay (bead dpaa2-controlplane-t799.8.5).
#[test]
#[should_panic(
    expected = "DpseciCfg::new refuses the recorded cfg as PriorityCountMismatch, the model froze PriorityOutOfRange"
)]
fn refused_create_of_another_class_fails_replay() {
    let file = "priorityZeroRefusedTest";
    let json = perturbed(&load(file), |s| {
        world_where(s, "CreateAttempt", "Refused")["lastAttempt"]["value"]["priorities"] =
            priorities(&[1]);
    });
    replay(file, "perturbed", &json);
}

/// A refusal beside no attempt fails the pairing (bead dpaa2-controlplane-t799.8.5).
#[test]
#[should_panic(expected = "lastOutcome Some(QueueCountOutOfRange) beside lastAttempt NoAttempt")]
fn refusal_without_an_attempt_fails_replay() {
    let file = "queueCountOutOfRangeRefusedTest";
    let json = perturbed(&load(file), |s| {
        world_where(s, "CreateAttempt", "Refused")["lastAttempt"] =
            serde_json::json!({ "tag": "NoAttempt", "value": { "#tup": [] } });
    });
    replay(file, "perturbed", &json);
}

/// A create attempt beside an accepted create fails the pairing (bead
/// dpaa2-controlplane-t799.8.5).
#[test]
#[should_panic(expected = "lastOutcome None beside lastAttempt CreateAttempt")]
fn create_attempt_beside_an_acceptance_fails_replay() {
    let file = "createAcceptedReadbackTest";
    let json = perturbed(&load(file), |s| {
        let w = s
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .map(|s| &mut s["world"])
            .find(|w| w["dpseci"]["tag"] == "Created")
            .unwrap();
        w["lastAttempt"] =
            serde_json::json!({ "tag": "CreateAttempt", "value": w["dpseci"]["value"] });
    });
    replay(file, "perturbed", &json);
}

/// A missing `lastAttempt`, an unknown attempt tag, and a malformed recorded cfg fail the decode
/// by name (bead dpaa2-controlplane-t799.8.5).
#[test]
fn malformed_attempt_fails_decode() {
    let json = load("priorityZeroRefusedTest");
    let missing = perturbed(&json, |s| {
        s[0]["world"].as_object_mut().unwrap().remove("lastAttempt");
    });
    let err = parse_dpseci_trace(&missing).expect_err("a missing attempt must fail");
    assert!(err.contains("missing field `lastAttempt`"), "{err}");
    let unknown = perturbed(&json, |s| {
        s[0]["world"]["lastAttempt"] =
            serde_json::json!({ "tag": "GuessedAttempt", "value": { "#tup": [] } });
    });
    let err = parse_dpseci_trace(&unknown).expect_err("an unknown attempt must fail");
    assert!(
        err.contains("unknown Attempt tag `GuessedAttempt`"),
        "{err}"
    );
    let malformed = perturbed(&json, |s| {
        world_where(s, "CreateAttempt", "Refused")["lastAttempt"]["value"]
            .as_object_mut()
            .unwrap()
            .remove("numQueues");
    });
    let err = parse_dpseci_trace(&malformed).expect_err("a malformed payload must fail");
    assert!(
        err.contains("CreateAttempt payload: missing field `numQueues`"),
        "{err}"
    );
}

/// The raw-escape trace keeps the escape attributed: it rides the escapes set with its raw
/// value, and the named flags carry only `HAS_CG` — never a merged escape (`dpseci_lifecycle.qnt`
/// `RAW_ESCAPE_CFG` / `createRawEscapeReadbackTest`).
#[test]
fn raw_escape_rides_attributed_not_merged() {
    let states = parse_dpseci_trace(&load("createRawEscapeReadbackTest")).unwrap();
    let DpseciPhase::Created(raw) = &states[1].dpseci else {
        panic!("state 1 is a created dpseci");
    };
    assert!(
        raw.options.contains_escape(RawEscape::new(0x100)),
        "the escape rides the escapes set"
    );
    assert_eq!(raw.options.escapes().len(), 1);
    assert_eq!(
        raw.options.flags().iter().copied().collect::<Vec<_>>(),
        vec![DpseciOpt::HasCg],
        "the named flags carry only HAS_CG — the escape is not merged in"
    );
}

/// The committed trace set is exactly the `TRACES` table — a dropped or unlisted trace file
/// fails CI rather than silently shrinking coverage (mirrors `dpni_replay.rs`).
#[test]
fn every_committed_trace_is_listed() {
    let dir = format!(
        "{}/../../models/traces/families/dpseci",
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

/// A transcription of the model's `classify` (`dpseci_lifecycle.qnt` `dpseci_lifecycle`): the queue
/// envelope first, then the priority count match, then the per-entry range — the restool parse
/// order (V-DPSECI-1 rev 1). `None` is `Accepted`; `Some(r)` is `Refused(r)`.
fn classify_twin(num_queues: usize, priorities: &[u8]) -> Option<Refusal> {
    if !(1..=DpseciCfg::MAX_QUEUE_NUM).contains(&num_queues) {
        Some(Refusal::QueueCountOutOfRange)
    } else if priorities.len() != num_queues {
        Some(Refusal::PriorityCountMismatch)
    } else if !priorities
        .iter()
        .all(|&p| (DpseciCfg::MIN_PRIORITY..=DpseciCfg::MAX_PRIORITY).contains(&p))
    {
        Some(Refusal::PriorityOutOfRange)
    } else {
        None
    }
}

proptest! {
    /// The `classify` twin agrees with `DpseciCfg::new` over the whole cfg surface: the same
    /// accept/refuse verdict AND, on a refusal, the same variant. The queue count straddles the
    /// 1..=16 envelope, the priority vector's length straddles the count match, and the entries
    /// straddle the 1..=8 range, so each judgment and the length-coupling are exercised both
    /// ways — no one-sided refusal in either direction (V-DPSECI-1 rev 1).
    #[test]
    fn classify_twin_agrees_with_the_constructor(
        num_queues in 0usize..=20,
        priorities in prop::collection::vec(0u8..=12, 0..20),
    ) {
        let verdict = classify_twin(num_queues, &priorities);
        let built = DpseciCfg::new(OptionMask::empty(), num_queues, priorities.clone());
        match (verdict, built) {
            (None, Ok(cfg)) => {
                prop_assert_eq!(cfg.num_queues(), num_queues);
                prop_assert_eq!(cfg.priorities(), priorities.as_slice());
            }
            (Some(r), Err(e)) => prop_assert_eq!(r, e, "refusal class disagrees"),
            (None, Err(e)) => {
                prop_assert!(false, "model accepts but DpseciCfg::new refuses {:?}", e);
            }
            (Some(r), Ok(_)) => {
                prop_assert!(false, "model refuses {:?} but DpseciCfg::new accepts", r);
            }
        }
    }
}
