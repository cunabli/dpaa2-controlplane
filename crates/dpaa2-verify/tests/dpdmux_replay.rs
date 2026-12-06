//! The dpdmux-lifecycle ITF-replay CI rung (dpdmux-typestate task 8.1): every committed dpdmux
//! trace replays green through the matrix, drift, census, and plan judgments, board-free. The
//! model is the oracle — a regenerated trace whose world the Rust judgments no longer reproduce
//! fails here loudly; regenerate with `pnpm model:freeze-dpdmux` and reconcile the transcription.
//!
//! Each trace is a directed run of `models/families/dpdmux_lifecycle.qnt` `dpdmux_lifecycle`. The ITF
//! carries the `world` state but not the action between two states, so the replayer reduces each
//! state to its [`DpdmuxWorld`] vocabulary and asserts, at every state, that the Rust judgments
//! agree with the frozen fields:
//!
//!   - a created demux's owner/method pairing is a constructible [`Steering`] (DPDMUX-I1), its
//!     block sends no `custom_key_size` and its companion is colocated (DPDMUX-I6), and its own
//!     read-back judges neither drift nor census mismatch — the self-application fixpoint
//!     (DPDMUX-I4/I7; house rule 6);
//!   - a belief is the read-back of the demux that stands, and the plan judged from it never
//!     re-creates a present demux nor trusts an exit (DPDMUX-I7);
//!   - a bind is a kernel-evb owner step that leaves the rule table honest-unknown (DPDMUX-I2/I3).
//!
//! Verdicts are re-derived, never trusted, on every state where the model judges: an accepted
//! create reads its request from the demux it created, a refused create and a drift judgment
//! read the request or intent the model records in `lastAttempt`, a destroy records `Accepted`,
//! and any other observe is a read-back whose belief is the standing demux's. Each outcome must
//! sit beside an attempt that can produce it. A state equal to the one before is a kept state (a
//! `check` or a stutter) and keeps its verdict (bead dpaa2-controlplane-t799.8.4).
//!
//! The edge refusals ride the core machine (`models/families/dpdmux_scenario.qnt`
//! `dpdmux_scenario`, traces under `edges/`): each run announces the connect it tries and the
//! blockers it claims, then the refused connect. The offered edge is read from the announce, and
//! [`plan_shared_uplink`] re-derives the refusal from the frozen pre-state (the demux's
//! container, plugged flag, and interfaces) and that edge. Every claimed blocker must mean the
//! refusal Rust returns (bead dpaa2-controlplane-t799.8.8).
//!
//! The core machine models no demux cfg and no label, so the replay picks them. The refusal is
//! checked to be the same under several cfgs and labels (bead dpaa2-controlplane-t799.9).

use std::collections::{BTreeMap, BTreeSet};

use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpdmux::{
    DpdmuxCfg, DriftVerdict, KERNEL_CFG, KernelMethod, Method, REFUSAL_VARIANTS, Refusal, Steering,
    SteeringOwner, census_converged, classify_drift, observable_sig_of, operable,
};
use dpaa2_api::plan::connect::legal_ports;
use dpaa2_api::plan::dpdmux::{MuxPlan, MuxRefusal, MuxStep, ObservedDemux, plan_shared_uplink};
use dpaa2_verify::intent::dpdmux_itf::{
    Attempt, Belief, CoreAttempt, CreateRequest, DemuxPhase, DemuxState, DemuxView, DpdmuxWorld,
    Executor, ModelRefusal, RuleState, StepKind, parse_core_trace, parse_dpdmux_trace,
};
use dpaa2_verify::intent::link_itf::ConnectBlocker;

/// Every committed trace under `models/traces/families/dpdmux/`, with the model law it pins.
const TRACES: &[(&str, &str)] = &[
    (
        "createKernelAcceptedTest",
        "DPDMUX-I1: the kernel-evb MAC demux is created, unbound, rules at create",
    ),
    (
        "createDpdkAcceptedTest",
        "DPDMUX-I1: the DPDK-flow CUSTOM demux is representable (typed, unwitnessed)",
    ),
    (
        "inoperableMethodRefusedTest",
        "DPDMUX-I1: evb+CUSTOM, DPDK+MAC, and a restool owner each refuse InoperableMethod",
    ),
    (
        "vendorRecipeRefusedTest",
        "DPDMUX-I6: the ls-addmux recipe refuses CustomKeySizeGate, then CompanionMisplaced",
    ),
    (
        "immutableDriftRefusedTest",
        "DPDMUX-I4: a moved default_if is tolerated, an immutable drift refuses with no repair",
    ),
    (
        "childDestroyExitLiesTest",
        "DPDMUX-I7: a child destroy exits 0 while the demux survives; the read-back reveals it",
    ),
    (
        "destroyReadBackAbsentTest",
        "DPDMUX-I7: a truthful destroy is believed only after the read-back",
    ),
    (
        "bindNeverKnownCleanTest",
        "DPDMUX-I3: whatever mask a prior owner stored, a bound demux's rules are honest-unknown",
    ),
    (
        "bindIsOwnerStepTest",
        "DPDMUX-I2: the bind is a kernel-evb owner step, never a restool one",
    ),
];

/// Every committed edge trace under `models/traces/families/dpdmux/edges/`
/// (`models/families/dpdmux_scenario.qnt` `dpdmux_scenario`).
const EDGE_TRACES: &[&str] = &[
    "DPDMUX_I8NonZeroUplinkTest",
    "DPDMUX_I8DpniUplinkRefusedTest",
    "DPDMUX_UplinkHeldRefusedTest",
];

fn load(file: &str) -> String {
    let path = format!(
        "{}/../../models/traces/families/dpdmux/{file}.itf.json",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

fn load_edge(file: &str) -> String {
    load(&format!("edges/{file}"))
}

/// Requires a claimed blocker to mean the refusal Rust returns: `PortsIllegal` the illegal
/// pairing of the offered interface and peer, `LeftEndConnected`/`RightEndConnected` the held
/// uplink with the demux on the claimed side. No other blocker has a dpdmux plan face.
fn check_blocker(
    file: &str,
    blocker: ConnectBlocker,
    demux_is_left: bool,
    offered: (u32, ObjectRef),
    refusal: MuxRefusal,
) {
    let agrees = match blocker {
        ConnectBlocker::PortsIllegal => {
            refusal
                == MuxRefusal::IllegalEdge {
                    ifx: offered.0,
                    peer: offered.1,
                }
        }
        ConnectBlocker::LeftEndConnected | ConnectBlocker::RightEndConnected => {
            let claimed_left = blocker == ConnectBlocker::LeftEndConnected;
            claimed_left == demux_is_left && matches!(refusal, MuxRefusal::UplinkHeld { .. })
        }
        other => {
            panic!("{file}: the announce claims {other:?}, which no dpdmux plan refusal means")
        }
    };
    assert!(
        agrees,
        "{file}: the announce claims {blocker:?}, Rust refuses {refusal:?}"
    );
}

/// The labels and cfgs an edge refusal is judged under: the kernel block, a two-downlink block,
/// and the DPDK-flow CUSTOM block.
const EDGE_SETTINGS: [(&str, DpdmuxCfg); 3] = [
    ("shared", KERNEL_CFG),
    (
        "downlinks",
        DpdmuxCfg {
            num_ifs: 2,
            ..KERNEL_CFG
        },
    ),
    (
        "flow",
        DpdmuxCfg {
            method: Method::Custom,
            ..KERNEL_CFG
        },
    ),
];

/// The offered edge, the demux side, the claimed blockers, and the plan of an edge trace: the
/// frozen run must end in a world, an announce of the same world, and the refused connect. The
/// announce names the demux end and the peer; the demux read-back is the pre-state's container,
/// plugged flag, and interfaces of that demux, with the signature of `board`.
/// [`plan_shared_uplink`] plans the offered edge for `intent` under `label`.
fn edge_plan(
    file: &str,
    json: &str,
    label: &str,
    intent: &DpdmuxCfg,
    board: &DpdmuxCfg,
) -> ((u32, ObjectRef), bool, BTreeSet<ConnectBlocker>, MuxPlan) {
    let steps = parse_core_trace(json).unwrap_or_else(|e| panic!("{file}: {e}"));
    let [.., Some((before, _)), Some((prior, announced)), None] = steps.as_slice() else {
        panic!("{file}: the run must end in a world, an announce, and a refused connect");
    };
    let CoreAttempt::ConnectAttempt {
        left,
        right,
        because,
    } = announced
    else {
        panic!("{file}: no connect is announced before the refused connect");
    };
    assert_eq!(before, prior, "{file}: the announce changes the world");
    let (demux, peer, demux_is_left) = match (left.0, right.0) {
        (Family::Dpdmux, other) if other != Family::Dpdmux => (left, right, true),
        (other, Family::Dpdmux) if other != Family::Dpdmux => (right, left, false),
        _ => finding(
            file,
            steps.len() - 2,
            "the announced connect has no single dpdmux end",
        ),
    };
    let offered = (demux.2, ObjectRef::new(peer.0, peer.1));
    let Some(&(parent, plugged)) = prior.objs.get(&(Family::Dpdmux, demux.1)) else {
        panic!("{file}: dpdmux.{} stands", demux.1);
    };
    let Some((Family::Dprc, container)) = parent else {
        panic!("{file}: dpdmux.{} lives in no container", demux.1);
    };
    assert!(
        prior.objs.contains_key(&(peer.0, peer.1)),
        "{file}: the offered peer {} stands before the refused connect",
        offered.1
    );
    let mut interfaces = BTreeMap::new();
    for &(x, y) in &prior.conns {
        for (end, other) in [(x, y), (y, x)] {
            if (end.0, end.1) == (Family::Dpdmux, demux.1) {
                interfaces.insert(end.2, ObjectRef::new(other.0, other.1));
            }
        }
    }
    let read_back = ObservedDemux {
        sig: observable_sig_of(board).into(),
        interfaces,
        plugged: Some(plugged),
    };
    let plan = plan_shared_uplink(
        &ConstructName::from(label),
        DprcId::new(container),
        intent,
        &[offered],
        true,
        Some(&read_back),
    );
    (offered, demux_is_left, because.clone(), plan)
}

/// The offered edge and the refusal [`plan_shared_uplink`] re-derives for an edge trace. Every
/// claimed blocker is judged against the refusal.
fn edge_refusal(file: &str, json: &str) -> ((u32, ObjectRef), MuxRefusal) {
    // The core machine holds no demux cfg and no label, so the replay picks them. The refusal
    // must be the same under every setting whose board agrees with its intent (bead dpaa2-controlplane-t799.9).
    let mut first: Option<(&str, MuxRefusal)> = None;
    let mut judged = None;
    for (label, cfg) in EDGE_SETTINGS {
        let (offered, demux_is_left, because, plan) = edge_plan(file, json, label, &cfg, &cfg);
        let refusal = match plan {
            MuxPlan::Refused(r) => r,
            MuxPlan::Steps(steps) => panic!("{file}: the model refused, the plan issues {steps:?}"),
        };
        let (first_label, first_refusal) = *first.get_or_insert((label, refusal));
        assert_eq!(
            refusal, first_refusal,
            "{file}: the setting {label} refuses {refusal:?}, the setting {first_label} refuses {first_refusal:?}"
        );
        judged = Some((offered, demux_is_left, because, refusal));
    }
    let (offered, demux_is_left, because, refusal) = judged.expect("at least one edge setting");
    assert!(
        !because.is_empty(),
        "{file}: the announce claims no blocker"
    );
    for blocker in because {
        check_blocker(file, blocker, demux_is_left, offered, refusal);
    }
    (offered, refusal)
}

fn trace(file: &str) -> Vec<DpdmuxWorld> {
    parse_dpdmux_trace(&load(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
}

/// A trace/core disagreement — a FINDING, surfaced loudly (mirrors `dpsw_replay.rs`).
fn finding(file: &str, step: usize, msg: &str) -> ! {
    panic!("{file}: trace/core disagreement at step {step}: {msg}");
}

/// The Rust type-law pairing for an owner and a raw method: `None` when the pairing cannot be
/// spelled (DPDMUX-I1 by construction).
fn steering_of(owner: SteeringOwner, method: Method) -> Option<Steering> {
    let kernel = |m| Some(Steering::KernelEvb(m));
    match (owner, method) {
        (SteeringOwner::KernelEvb, Method::None) => kernel(KernelMethod::None),
        (SteeringOwner::KernelEvb, Method::Mac) => kernel(KernelMethod::Mac),
        (SteeringOwner::KernelEvb, Method::CVlan) => kernel(KernelMethod::CVlan),
        (SteeringOwner::KernelEvb, Method::CVlanMac) => kernel(KernelMethod::CVlanMac),
        (SteeringOwner::DpdkFlow, Method::Custom) => Some(Steering::DpdkFlow),
        (SteeringOwner::KernelEvb, Method::Custom)
        | (
            SteeringOwner::DpdkFlow,
            Method::None | Method::Mac | Method::CVlan | Method::CVlanMac,
        ) => None,
    }
}

/// The create verdict over the Rust surfaces, in the model's `classify` order: the V5 gate, the
/// companion placement, then the matrix (`operable`, cross-checked against the type law).
fn classify(req: &CreateRequest) -> Option<ModelRefusal> {
    let operable_here = req.owner.is_some_and(|o| {
        let typed = steering_of(o, req.cfg.method).is_some();
        assert_eq!(typed, operable(o, req.cfg.method), "type law vs operable");
        typed
    });
    if req.cfg.sends_custom_key_size {
        Some(ModelRefusal::CustomKeySizeGate)
    } else if req.companion != req.scope {
        Some(ModelRefusal::CompanionMisplaced)
    } else if !operable_here {
        Some(ModelRefusal::InoperableMethod)
    } else {
        None
    }
}

/// The cfg a read-back of this demux reports (`dpdmux_lifecycle.qnt` `liveCfg`).
fn live(d: &DemuxView) -> DpdmuxCfg {
    DpdmuxCfg {
        default_if: d.default_if,
        ..d.cfg
    }
}

/// Plans the shared uplink for `intent` from a read-back alone — no exit status enters.
fn plan_from(intent: &DpdmuxCfg, observed: Option<&ObservedDemux>) -> MuxPlan {
    let label = ConstructName::from("shared");
    plan_shared_uplink(&label, DprcId::ROOT, intent, &[], true, observed)
}

/// The per-state conformance of a created demux, the belief, and the step vocabulary.
fn check_state(file: &str, i: usize, w: &DpdmuxWorld) {
    if let DemuxState::Demux(d) = &w.demux {
        if steering_of(d.owner, d.cfg.method).is_none() {
            finding(
                file,
                i,
                "a created demux pairs an inoperable owner and method",
            );
        }
        if d.cfg.sends_custom_key_size || d.companion != d.scope {
            finding(file, i, "a created demux carries the vendor-recipe shape");
        }
        if classify_drift(&d.cfg, &live(d)) == DriftVerdict::ImmutableDriftSeen {
            finding(file, i, "a demux's own read-back judges immutable drift");
        }
        if !census_converged(&d.cfg, &observable_sig_of(&live(d)).into()) {
            finding(file, i, "a demux's own read-back fails the census");
        }
        if d.default_if > d.cfg.num_ifs {
            finding(file, i, "default_if beyond num_ifs");
        }
        let want_rules = match d.phase {
            DemuxPhase::Created => RuleState::AtCreate,
            DemuxPhase::Bound => RuleState::HonestUnknown,
        };
        if d.rules != want_rules
            || (d.phase == DemuxPhase::Bound && d.owner != SteeringOwner::KernelEvb)
        {
            finding(file, i, "the bind facet disagrees (DPDMUX-I3)");
        }
    }
    match (w.belief, &w.demux) {
        (Belief::Unknown, _) | (Belief::Absent, DemuxState::Absent) => {}
        (Belief::Present(sig), DemuxState::Demux(d)) if sig == observable_sig_of(&d.cfg) => {}
        _ => finding(
            file,
            i,
            "a belief is not the read-back of the standing demux",
        ),
    }
    let law = match w.executor {
        Executor::None => w.kind == StepKind::Init,
        Executor::Restool => matches!(
            w.kind,
            StepKind::Create | StepKind::Destroy | StepKind::Observe
        ),
        Executor::Steering(o) => match w.kind {
            StepKind::Bind => o == SteeringOwner::KernelEvb,
            StepKind::SetDefaultIf | StepKind::WriteSkipMask => true,
            _ => false,
        },
    };
    if !law {
        finding(
            file,
            i,
            "a step's executor and kind break create ≠ manage (DPDMUX-I2)",
        );
    }
}

#[test]
fn dpdmux_traces_replay_green() {
    for (file, face) in TRACES {
        let states = trace(file);
        assert!(
            states.len() >= 2,
            "{file} ({face}): a directed run has at least two states"
        );
        assert_eq!(
            states[0].demux,
            DemuxState::Absent,
            "{file}: a run starts at init"
        );
        assert_eq!(states[0].last_outcome, None, "{file}: init is Accepted");
        for (i, w) in states.iter().enumerate() {
            check_state(file, i, w);
        }
    }
}

/// Requires each recorded outcome beside an attempt that can produce it: an immutable drift
/// beside a drift judgment, any other refusal beside a create attempt, and an acceptance
/// beside no attempt or a drift judgment.
fn check_attempt_pairing(file: &str, i: usize, w: &DpdmuxWorld) {
    match (w.last_outcome, w.last_attempt) {
        (Some(ModelRefusal::Family(Refusal::ImmutableDrift)), Attempt::DriftJudgment(_))
        | (
            Some(
                ModelRefusal::CustomKeySizeGate
                | ModelRefusal::CompanionMisplaced
                | ModelRefusal::InoperableMethod,
            ),
            Attempt::CreateAttempt(_),
        )
        | (None, Attempt::NoAttempt | Attempt::DriftJudgment(_)) => {}
        (outcome, attempt) => finding(
            file,
            i,
            &format!("lastOutcome {outcome:?} beside lastAttempt {attempt:?}"),
        ),
    }
}

/// Re-derives every verdict one trace froze. A state equal to its predecessor is a kept state;
/// a bind, a skip-mask write, a default-if move, and a read-back leave the verdict as it was
/// (`dpdmux_lifecycle.qnt` leaves `lastOutcome` on those steps).
fn replay_verdicts(file: &str, json: &str) {
    let states = parse_dpdmux_trace(json).unwrap_or_else(|e| panic!("{file}: {e}"));
    let mut verdict = None;
    for (i, w) in states.iter().enumerate() {
        check_attempt_pairing(file, i, w);
        let prev = i.checked_sub(1).map(|p| &states[p]);
        verdict = match (w.kind, w.last_attempt) {
            _ if prev == Some(w) => verdict,
            // Init is `Accepted`; `destroyAt` records `Accepted` whatever the object does.
            (StepKind::Init | StepKind::Destroy, Attempt::NoAttempt) => None,
            (StepKind::Init | StepKind::Destroy, _) => {
                finding(file, i, "an init or a destroy records an attempt")
            }
            (StepKind::Create, Attempt::CreateAttempt(req)) => {
                let v = classify(&req);
                match (&w.demux, v) {
                    (DemuxState::Absent, Some(_)) => {
                        assert!(!w.last_exit_ok, "{file} step {i}: a refusal exits non-zero");
                    }
                    (DemuxState::Absent, None) => finding(
                        file,
                        i,
                        &format!("Rust accepts the recorded request {req:?} of a refused create"),
                    ),
                    _ => finding(file, i, "create verdict and demux state disagree"),
                }
                if prev.is_none_or(|p| (&p.demux, p.belief) != (&w.demux, w.belief)) {
                    finding(file, i, "a refused create changes the world");
                }
                v
            }
            (StepKind::Create, Attempt::DriftJudgment(_)) => {
                finding(file, i, "a create records a drift judgment")
            }
            // An accepted create: the demux it froze is its request.
            (StepKind::Create, Attempt::NoAttempt) => {
                let DemuxState::Demux(d) = &w.demux else {
                    finding(file, i, "a refused create records no request");
                };
                classify(&CreateRequest {
                    owner: Some(d.owner),
                    scope: d.scope,
                    companion: d.companion,
                    cfg: d.cfg,
                })
            }
            // A read-back sets the belief; a drift judgment keeps it.
            (StepKind::Observe, Attempt::DriftJudgment(intent))
                if prev.is_some_and(|p| p.belief == w.belief) =>
            {
                let DemuxState::Demux(d) = &w.demux else {
                    finding(file, i, "a drift judgment over an absent demux");
                };
                let v = classify_drift(&intent, &live(d)).refusal();
                assert_eq!(
                    census_converged(&intent, &observable_sig_of(&live(d)).into()),
                    v.is_none(),
                    "{file} step {i}: the census and the drift verdict disagree"
                );
                v.map(ModelRefusal::Family)
            }
            (StepKind::Observe, _) => {
                let read_back = match &w.demux {
                    DemuxState::Absent => Belief::Absent,
                    DemuxState::Demux(d) => Belief::Present(observable_sig_of(&d.cfg)),
                };
                if w.belief != read_back {
                    finding(
                        file,
                        i,
                        "an observe that judges no drift is not a read-back of the standing demux",
                    );
                }
                verdict
            }
            (StepKind::Bind | StepKind::SetDefaultIf | StepKind::WriteSkipMask, _) => verdict,
        };
        if w.last_outcome != verdict {
            finding(
                file,
                i,
                &format!(
                    "Rust re-derives {verdict:?}, the model froze {:?}",
                    w.last_outcome
                ),
            );
        }
    }
}

/// Every verdict a trace froze is re-derived by the Rust judgments from the frozen state and the
/// attempt it records.
#[test]
fn verdicts_re_derive_through_the_rust_judgments() {
    for (file, _) in TRACES {
        replay_verdicts(file, &load(file));
    }
}

/// Every refusal face — the four model faces and every Rust [`Refusal`] variant — is frozen by
/// at least one registered trace.
#[test]
fn every_refusal_face_is_reached() {
    let seen: BTreeSet<ModelRefusal> = TRACES
        .iter()
        .flat_map(|(file, _)| trace(file))
        .filter_map(|w| w.last_outcome)
        .collect();
    for face in [
        ModelRefusal::CustomKeySizeGate,
        ModelRefusal::CompanionMisplaced,
        ModelRefusal::InoperableMethod,
    ] {
        assert!(seen.contains(&face), "no trace reaches {face:?}");
    }
    for name in REFUSAL_VARIANTS {
        assert!(
            seen.iter()
                .any(|r| matches!(r, ModelRefusal::Family(f) if f.name() == name)),
            "no trace reaches the Rust refusal {name}"
        );
    }
    let edges: Vec<MuxRefusal> = EDGE_TRACES
        .iter()
        .map(|file| edge_refusal(file, &load_edge(file)).1)
        .collect();
    assert!(
        edges
            .iter()
            .any(|r| matches!(r, MuxRefusal::IllegalEdge { .. }))
    );
    assert!(
        edges
            .iter()
            .any(|r| matches!(r, MuxRefusal::UplinkHeld { .. }))
    );
}

/// Each edge trace's refusal is re-derived by the plan from the frozen pre-state and the
/// announced edge, every claimed blocker means it, and the illegal ones are exactly those the
/// port law refuses (`core/connect.qnt` `legalPorts`).
#[test]
fn edge_refusals_re_derive_through_the_plan() {
    for file in EDGE_TRACES {
        let (offered, face) = edge_refusal(file, &load_edge(file));
        let (ifx, peer) = offered;
        let illegal = !legal_ports(Family::Dpdmux, ifx, peer.family(), 0);
        assert_eq!(
            illegal,
            matches!(face, MuxRefusal::IllegalEdge { .. }),
            "{file}"
        );
    }
}

/// A demux that reads back another cfg than the intent refuses the held uplink as drift, while
/// an illegal edge still refuses first: the agreement the edge replay fixes matters
/// (bead dpaa2-controlplane-t799.9).
#[test]
fn drifted_demux_refuses_the_held_uplink_as_drift() {
    let drifted = DpdmuxCfg {
        num_ifs: 2,
        ..KERNEL_CFG
    };
    for file in EDGE_TRACES {
        let (offered, _, _, plan) =
            edge_plan(file, &load_edge(file), "shared", &KERNEL_CFG, &drifted);
        let want = if *file == "DPDMUX_UplinkHeldRefusedTest" {
            MuxRefusal::Drift(Refusal::ImmutableDrift)
        } else {
            MuxRefusal::IllegalEdge {
                ifx: offered.0,
                peer: offered.1,
            }
        };
        assert_eq!(plan, MuxPlan::Refused(want), "{file}");
    }
}

/// Judges the plan at every belief one trace froze, the intent being the trace's own demux cfg.
fn replay_plans(file: &str, json: &str, judged: &mut BTreeSet<&'static str>) {
    let states = parse_dpdmux_trace(json).unwrap_or_else(|e| panic!("{file}: {e}"));
    // The cfg of the demux standing last, the intent a believed-absent read-back re-creates.
    let mut intent = None;
    for (i, w) in states.iter().enumerate() {
        if let DemuxState::Demux(d) = &w.demux {
            intent = Some(d.cfg);
        }
        match (w.belief, &w.demux) {
            (Belief::Present(sig), DemuxState::Demux(d)) => {
                let read_back = ObservedDemux {
                    sig: sig.into(),
                    // `dpdmux_lifecycle` models no edge and no plug: no interface stands, and
                    // no plugged line is no evidence, so no plug step.
                    interfaces: BTreeMap::new(),
                    plugged: None,
                };
                assert!(
                    plan_from(&d.cfg, Some(&read_back)).is_converged(),
                    "{file} step {i}: a believed-present demux of its own cfg plans nothing"
                );
                judged.insert("present");
            }
            (Belief::Absent, DemuxState::Absent) => {
                let Some(cfg) = intent else {
                    finding(file, i, "an absent read-back with no demux before it");
                };
                let MuxPlan::Steps(steps) = plan_from(&cfg, None) else {
                    finding(file, i, "an absent read-back refused the plan");
                };
                assert!(
                    steps.contains(&MuxStep::CreateDemux {
                        container: DprcId::ROOT,
                        label: ConstructName::from("shared"),
                        cfg,
                    }),
                    "{file} step {i}: an absent read-back plans the create"
                );
                judged.insert("absent");
            }
            // No read-back since the last mutation: the plan has nothing to judge (DPDMUX-I7).
            (Belief::Unknown, _) => {}
            (Belief::Present(_), DemuxState::Absent) | (Belief::Absent, DemuxState::Demux(_)) => {
                finding(
                    file,
                    i,
                    "a belief is not the read-back of the standing demux",
                );
            }
        }
    }
}

/// The plan reads belief, never exit (DPDMUX-I7): a believed-present demux of the intent plans
/// nothing, even right after an exit-0 destroy; a believed-absent one plans its re-create.
#[test]
fn the_plan_judges_from_the_read_back_only() {
    let mut judged = BTreeSet::new();
    for (file, _) in TRACES {
        replay_plans(file, &load(file), &mut judged);
    }
    assert_eq!(judged.len(), 2, "both read-back faces are exercised");
}

/// The matrix as a type law: a pairing is constructible exactly when `operable` holds, and the
/// constructed pairing reads back its owner and method (`dpdmux_lifecycle.qnt` `MatrixLaw`; DPDMUX-I1).
#[test]
fn the_type_law_is_the_operable_matrix() {
    let methods = [
        Method::None,
        Method::Mac,
        Method::CVlan,
        Method::CVlanMac,
        Method::Custom,
    ];
    for owner in [SteeringOwner::KernelEvb, SteeringOwner::DpdkFlow] {
        for m in methods {
            let typed = steering_of(owner, m);
            assert_eq!(typed.is_some(), operable(owner, m), "{owner:?} {m:?}");
            if let Some(s) = typed {
                assert_eq!((s.owner(), s.method()), (owner, m));
            }
        }
    }
    assert_eq!(Refusal::ImmutableDrift.name(), REFUSAL_VARIANTS[0]);
}

/// The committed trace set is exactly the `TRACES` table — a dropped or unlisted trace file
/// fails CI rather than silently shrinking coverage (mirrors `dpsw_replay.rs`).
#[test]
fn every_committed_trace_is_listed() {
    let dir = format!(
        "{}/../../models/traces/families/dpdmux",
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
    let edges_dir = format!("{dir}/edges");
    let on_disk: BTreeSet<String> = std::fs::read_dir(&edges_dir)
        .unwrap_or_else(|e| panic!("read {edges_dir}: {e}"))
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".itf.json").map(str::to_owned))
        .collect();
    let listed: BTreeSet<String> = EDGE_TRACES.iter().map(|&t| t.to_owned()).collect();
    assert_eq!(
        on_disk, listed,
        "the edge traces on disk are exactly EDGE_TRACES"
    );
}

/// The key of the core state variable of one frozen state, found by the end of its name.
fn core_key(state: &serde_json::Value) -> String {
    state
        .as_object()
        .unwrap()
        .keys()
        .find(|k| k.ends_with("::s"))
        .expect("a valued state holds the core state")
        .clone()
}

/// A renamed state variable fails the decode by name, never reads as a refused step; the
/// value-less `.fail()` state still reads as refused (bead dpaa2-controlplane-dla.3).
#[test]
fn renamed_core_state_fails_decode() {
    let json = load_edge("DPDMUX_I8NonZeroUplinkTest");
    let renamed = perturbed(&json, |s| {
        let state = s[0].as_object_mut().unwrap();
        let key = state.keys().find(|k| k.ends_with("::s")).unwrap().clone();
        let v = state.remove(&key).unwrap();
        state.insert(format!("{key}Renamed"), v);
    });
    let err = parse_core_trace(&renamed).expect_err("a renamed variable must fail");
    assert!(err.contains("`s`"), "{err}");
    let root: serde_json::Value = serde_json::from_str(&json).unwrap();
    let refused = root["states"]
        .as_array()
        .unwrap()
        .iter()
        .position(|state| state.as_object().unwrap().keys().all(|k| k == "#meta"))
        .expect("the run holds the `.fail()` step");
    assert!(parse_core_trace(&json).unwrap()[refused].is_none());
}

/// A frozen trace with one edit applied in memory to its `states`.
fn perturbed(json: &str, edit: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut root: serde_json::Value = serde_json::from_str(json).unwrap();
    edit(&mut root["states"]);
    root.to_string()
}

/// The `objs` entry map of one frozen core state.
fn core_objs(state: &mut serde_json::Value) -> &mut Vec<serde_json::Value> {
    let key = core_key(state);
    state[key]["objs"]["#map"].as_array_mut().unwrap()
}

/// The index of the state that announces a connect.
fn announce_index(states: &serde_json::Value) -> usize {
    states
        .as_array()
        .unwrap()
        .iter()
        .position(|state| state["lastAttempt"]["tag"] == "ConnectAttempt")
        .expect("the run announces a connect")
}

/// Applies `edit` to the world before the announce and to the announce, so both stay equal.
fn edit_pre_state(states: &mut serde_json::Value, edit: impl Fn(&mut serde_json::Value)) {
    let announce = announce_index(states);
    edit(&mut states[announce - 1]);
    edit(&mut states[announce]);
}

#[test]
#[should_panic(expected = "dpdmux.0 lives in no container")]
fn demux_without_container_fails_edge_replay() {
    let file = "DPDMUX_UplinkHeldRefusedTest";
    let json = perturbed(&load_edge(file), |s| {
        edit_pre_state(s, |state| {
            let demux = core_objs(state)
                .iter_mut()
                .find(|e| e[0]["fam"]["tag"] == "Dpdmux")
                .unwrap();
            demux[1]["parent"] = unit("None");
        });
    });
    edge_refusal(file, &json);
}

#[test]
#[should_panic(expected = "stands before the refused connect")]
fn absent_offered_peer_fails_edge_replay() {
    let file = "DPDMUX_I8NonZeroUplinkTest";
    let json = perturbed(&load_edge(file), |s| {
        let attempt = &s[announce_index(s)]["lastAttempt"]["value"];
        let peer = if attempt["left"]["obj"]["fam"]["tag"] == "Dpdmux" {
            attempt["right"]["obj"].clone()
        } else {
            attempt["left"]["obj"].clone()
        };
        edit_pre_state(s, |state| core_objs(state).retain(|e| e[0] != peer));
    });
    edge_refusal(file, &json);
}

/// The announced connect of an edge trace, as mutable JSON.
fn announced(states: &mut serde_json::Value) -> &mut serde_json::Value {
    let announce = announce_index(states);
    &mut states[announce]["lastAttempt"]["value"]
}

/// An announce moved to the free uplink offers an edge Rust accepts
/// (bead dpaa2-controlplane-t799.8.8).
#[test]
#[should_panic(expected = "the model refused, the plan issues")]
fn announce_on_another_interface_fails_edge_replay() {
    let file = "DPDMUX_I8NonZeroUplinkTest";
    let json = perturbed(&load_edge(file), |s| {
        announced(s)["left"]["port"] = serde_json::json!({ "#bigint": "0" });
    });
    edge_refusal(file, &json);
}

/// A claimed held end where Rust refuses an illegal pairing fails
/// (bead dpaa2-controlplane-t799.8.8).
#[test]
#[should_panic(expected = "the announce claims LeftEndConnected, Rust refuses IllegalEdge")]
fn illegal_pairing_claimed_as_held_fails_edge_replay() {
    let file = "DPDMUX_I8NonZeroUplinkTest";
    let json = perturbed(&load_edge(file), |s| {
        announced(s)["because"] = serde_json::json!({ "#set": [unit("LeftEndConnected")] });
    });
    edge_refusal(file, &json);
}

/// A claimed illegal pairing where Rust refuses a held uplink fails
/// (bead dpaa2-controlplane-t799.8.8).
#[test]
#[should_panic(expected = "the announce claims PortsIllegal, Rust refuses UplinkHeld")]
fn held_uplink_claimed_as_illegal_fails_edge_replay() {
    let file = "DPDMUX_UplinkHeldRefusedTest";
    let json = perturbed(&load_edge(file), |s| {
        announced(s)["because"] = serde_json::json!({ "#set": [unit("PortsIllegal")] });
    });
    edge_refusal(file, &json);
}

/// An announce that claims no blocker fails (bead dpaa2-controlplane-t799.8.8).
#[test]
#[should_panic(expected = "the announce claims no blocker")]
fn empty_claim_fails_edge_replay() {
    let file = "DPDMUX_I8DpniUplinkRefusedTest";
    let json = perturbed(&load_edge(file), |s| {
        announced(s)["because"] = serde_json::json!({ "#set": [] });
    });
    edge_refusal(file, &json);
}

/// A refused connect with no announce before it fails (bead dpaa2-controlplane-t799.8.8).
#[test]
#[should_panic(expected = "no connect is announced before the refused connect")]
fn refused_connect_without_announce_fails_edge_replay() {
    let file = "DPDMUX_I8DpniUplinkRefusedTest";
    let json = perturbed(&load_edge(file), |s| {
        let announce = announce_index(s);
        s[announce]["lastAttempt"] = unit("NoAttempt");
    });
    edge_refusal(file, &json);
}

/// An announce the refused connect does not follow fails (bead dpaa2-controlplane-t799.8.8).
#[test]
#[should_panic(expected = "the run must end in a world, an announce, and a refused connect")]
fn announce_without_refused_step_fails_edge_replay() {
    let file = "DPDMUX_UplinkHeldRefusedTest";
    let json = perturbed(&load_edge(file), |s| {
        let announce = announce_index(s);
        s.as_array_mut().unwrap().truncate(announce + 1);
    });
    edge_refusal(file, &json);
}

/// An announce whose world differs from the state before fails (bead dpaa2-controlplane-t799.8.8).
#[test]
#[should_panic(expected = "the announce changes the world")]
fn announce_that_changes_the_world_fails_edge_replay() {
    let file = "DPDMUX_UplinkHeldRefusedTest";
    let json = perturbed(&load_edge(file), |s| {
        let announce = announce_index(s);
        core_objs(&mut s[announce]).retain(|e| e[0]["fam"]["tag"] != "Dpdmux");
    });
    edge_refusal(file, &json);
}

/// A missing `lastAttempt`, an unknown blocker tag, and a malformed announced end fail the
/// decode by name (bead dpaa2-controlplane-t799.8.8).
#[test]
fn malformed_edge_attempt_fails_decode() {
    let json = load_edge("DPDMUX_UplinkHeldRefusedTest");
    let missing = perturbed(&json, |s| {
        s[0].as_object_mut().unwrap().remove("lastAttempt");
    });
    let err = parse_core_trace(&missing).expect_err("a missing attempt must fail");
    assert!(err.contains("state has no `lastAttempt` variable"), "{err}");
    let unknown = perturbed(&json, |s| {
        announced(s)["because"] = serde_json::json!({ "#set": [unit("GuessedBlocker")] });
    });
    let err = parse_core_trace(&unknown).expect_err("an unknown blocker must fail");
    assert!(
        err.contains("unknown ConnectBlocker tag `GuessedBlocker`"),
        "{err}"
    );
    let malformed = perturbed(&json, |s| {
        announced(s)["right"]
            .as_object_mut()
            .unwrap()
            .remove("port");
    });
    let err = parse_core_trace(&malformed).expect_err("a malformed end must fail");
    assert!(err.contains("missing field `port`"), "{err}");
}

#[test]
#[should_panic(expected = "Rust re-derives Some(InoperableMethod), the model froze None")]
fn changed_created_owner_fails_verdict_replay() {
    let file = "createKernelAcceptedTest";
    let json = perturbed(&load(file), |s| {
        s[1]["world"]["demux"]["value"]["owner"]["tag"] = "DpdkFlow".into();
    });
    replay_verdicts(file, &json);
}

#[test]
#[should_panic(
    expected = "an observe that judges no drift is not a read-back of the standing demux"
)]
fn unread_back_observe_fails_verdict_replay() {
    let file = "destroyReadBackAbsentTest";
    let json = perturbed(&load(file), |s| {
        s[4]["world"]["belief"] =
            serde_json::json!({ "tag": "BeliefUnknown", "value": { "#tup": [] } });
    });
    replay_verdicts(file, &json);
}

#[test]
#[should_panic(expected = "a believed-present demux of its own cfg plans nothing")]
fn changed_demux_cfg_fails_plan_replay() {
    let file = "childDestroyExitLiesTest";
    let json = perturbed(&load(file), |s| {
        s[4]["world"]["demux"]["value"]["cfg"]["numIfs"] = serde_json::json!({ "#bigint": "2" });
    });
    replay_plans(file, &json, &mut BTreeSet::new());
}

#[test]
#[should_panic(expected = "a belief is not the read-back of the standing demux")]
fn absent_belief_over_a_standing_demux_fails_plan_replay() {
    let file = "childDestroyExitLiesTest";
    let json = perturbed(&load(file), |s| {
        s[4]["world"]["belief"] =
            serde_json::json!({ "tag": "BelievedAbsent", "value": { "#tup": [] } });
    });
    replay_plans(file, &json, &mut BTreeSet::new());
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

/// A unit sum value as ITF JSON.
fn unit(tag: &str) -> serde_json::Value {
    serde_json::json!({ "tag": tag, "value": { "#tup": [] } })
}

/// A refused create whose recorded request Rust accepts fails the replay (bead
/// dpaa2-controlplane-t799.8.4).
#[test]
#[should_panic(expected = "Rust accepts the recorded request")]
fn refused_create_of_an_accepted_request_fails_verdict_replay() {
    let file = "inoperableMethodRefusedTest";
    let json = perturbed(&load(file), |s| {
        let request = &mut world_where(s, "CreateAttempt", "Refused")["lastAttempt"]["value"];
        request["owner"] = unit("KernelEvb");
        request["cfg"]["method"] = unit("MethodMac");
    });
    replay_verdicts(file, &json);
}

/// A refused create whose recorded request Rust refuses for another reason fails the replay
/// (bead dpaa2-controlplane-t799.8.4).
#[test]
#[should_panic(
    expected = "Rust re-derives Some(CompanionMisplaced), the model froze Some(InoperableMethod)"
)]
fn refused_create_of_another_refusal_fails_verdict_replay() {
    let file = "inoperableMethodRefusedTest";
    let json = perturbed(&load(file), |s| {
        world_where(s, "CreateAttempt", "Refused")["lastAttempt"]["value"]["companion"] =
            unit("ChildScope");
    });
    replay_verdicts(file, &json);
}

/// An accepted drift judgment whose recorded intent moves an immutable field fails the replay
/// (bead dpaa2-controlplane-t799.8.4).
#[test]
#[should_panic(expected = "Rust re-derives Some(Family(ImmutableDrift)), the model froze None")]
fn accepted_drift_judgment_of_a_drifted_intent_fails_verdict_replay() {
    let file = "immutableDriftRefusedTest";
    let json = perturbed(&load(file), |s| {
        world_where(s, "DriftJudgment", "Accepted")["lastAttempt"]["value"]["numIfs"] =
            serde_json::json!({ "#bigint": "2" });
    });
    replay_verdicts(file, &json);
}

/// A refused drift judgment whose recorded intent matches the standing demux fails the replay
/// (bead dpaa2-controlplane-t799.8.4).
#[test]
#[should_panic(expected = "Rust re-derives None, the model froze Some(Family(ImmutableDrift))")]
fn refused_drift_judgment_of_a_matching_intent_fails_verdict_replay() {
    let file = "immutableDriftRefusedTest";
    let json = perturbed(&load(file), |s| {
        world_where(s, "DriftJudgment", "Refused")["lastAttempt"]["value"]["numIfs"] =
            serde_json::json!({ "#bigint": "1" });
    });
    replay_verdicts(file, &json);
}

/// A refusal beside no attempt fails the pairing (bead dpaa2-controlplane-t799.8.4).
#[test]
#[should_panic(expected = "lastOutcome Some(CustomKeySizeGate) beside lastAttempt NoAttempt")]
fn refusal_without_an_attempt_fails_verdict_replay() {
    let file = "vendorRecipeRefusedTest";
    let json = perturbed(&load(file), |s| {
        world_where(s, "CreateAttempt", "Refused")["lastAttempt"] = unit("NoAttempt");
    });
    replay_verdicts(file, &json);
}

/// A create attempt beside an acceptance fails the pairing (bead dpaa2-controlplane-t799.8.4).
#[test]
#[should_panic(expected = "lastOutcome None beside lastAttempt CreateAttempt")]
fn create_attempt_beside_an_acceptance_fails_verdict_replay() {
    let file = "createKernelAcceptedTest";
    let json = perturbed(&load(file), |s| {
        let w = &mut s[1]["world"];
        let request = serde_json::json!({
            "owner": w["demux"]["value"]["owner"],
            "scope": w["demux"]["value"]["scope"],
            "companion": w["demux"]["value"]["companion"],
            "cfg": w["demux"]["value"]["cfg"],
        });
        w["lastAttempt"] = serde_json::json!({ "tag": "CreateAttempt", "value": request });
    });
    replay_verdicts(file, &json);
}

/// Requires a refused step in a trace exactly when its run name says `Refused`.
fn check_refusal_named(file: &str, json: &str) {
    let refused = parse_dpdmux_trace(json)
        .unwrap_or_else(|e| panic!("{file}: {e}"))
        .iter()
        .any(|w| {
            w.last_outcome.is_some()
                && matches!(
                    w.last_attempt,
                    Attempt::CreateAttempt(_) | Attempt::DriftJudgment(_)
                )
        });
    assert_eq!(
        refused,
        file.contains("Refused"),
        "{file}: holding a refused step disagrees with the run name"
    );
}

/// A trace holds a refused step exactly when its run name says `Refused` (bead dpaa2-controlplane-t799.8.4).
#[test]
fn refused_steps_appear_exactly_in_traces_named_refused() {
    for (file, _) in TRACES {
        check_refusal_named(file, &load(file));
    }
}

/// A trace named `Refused` whose refusals turn accepted fails the check (bead dpaa2-controlplane-t799.8.4).
#[test]
#[should_panic(
    expected = "immutableDriftRefusedTest: holding a refused step disagrees with the run name"
)]
fn refusal_named_trace_without_a_refused_step_fails() {
    let file = "immutableDriftRefusedTest";
    let json = perturbed(&load(file), |s| {
        let w = world_where(s, "DriftJudgment", "Refused");
        w["lastOutcome"] = unit("Accepted");
        w["lastAttempt"] = unit("NoAttempt");
    });
    check_refusal_named(file, &json);
}

/// A missing `lastAttempt` and an unknown attempt tag fail the decode by name (bead
/// dpaa2-controlplane-t799.8.4).
#[test]
fn malformed_attempt_fails_decode() {
    let json = load("immutableDriftRefusedTest");
    let missing = perturbed(&json, |s| {
        s[0]["world"].as_object_mut().unwrap().remove("lastAttempt");
    });
    let err = parse_dpdmux_trace(&missing).expect_err("a missing attempt must fail");
    assert!(err.contains("missing field `lastAttempt`"), "{err}");
    let unknown = perturbed(&json, |s| {
        s[0]["world"]["lastAttempt"] = unit("GuessedAttempt");
    });
    let err = parse_dpdmux_trace(&unknown).expect_err("an unknown attempt must fail");
    assert!(
        err.contains("unknown Attempt tag `GuessedAttempt`"),
        "{err}"
    );
    let malformed = perturbed(&json, |s| {
        world_where(s, "DriftJudgment", "Refused")["lastAttempt"]["value"]
            .as_object_mut()
            .unwrap()
            .remove("numIfs");
    });
    let err = parse_dpdmux_trace(&malformed).expect_err("a malformed payload must fail");
    assert!(
        err.contains("DriftJudgment payload: missing field `numIfs`"),
        "{err}"
    );
}
