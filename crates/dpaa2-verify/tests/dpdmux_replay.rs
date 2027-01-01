//! The dpdmux-lifecycle ITF-replay CI rung (dpdmux-typestate task 8.1): every committed dpdmux
//! trace replays green through the matrix, drift, census, and plan judgments, board-free. The
//! model is the oracle — a regenerated trace whose world the Rust judgments no longer reproduce
//! fails here loudly; regenerate with `pnpm model:freeze-dpdmux` and reconcile the transcription.
//!
//! Each trace is a directed run of `models/families/dpdmux.qnt` `dpdmux_lifecycle`. The ITF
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
//! Verdicts are re-derived, never trusted: each trace's create requests and drift intents are
//! transcribed from the `dpdmux.qnt` sample constants into [`SCRIPTS`], and at the state each
//! one produced the Rust judgments recompute the verdict the model froze.
//!
//! The two edge refusals ride the core machine (`models/main.qnt`, traces under `edges/`): each
//! run ends in a refused connect, and [`plan_shared_uplink`] re-derives the refusal from the
//! frozen pre-state and the offered edge transcribed from the run body.

use std::collections::{BTreeMap, BTreeSet};

use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::ObjectRef;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpdmux::{
    DpdmuxCfg, DriftVerdict, IllegalEdge, KERNEL_CFG, KernelMethod, Method, REFUSAL_VARIANTS,
    Refusal, Steering, SteeringOwner, census_converged, classify_drift, observable_sig_of,
    operable,
};
use dpaa2_api::plan::connect::legal_ports;
use dpaa2_api::plan::dpdmux::{MuxPlan, MuxRefusal, MuxStep, ObservedDemux, plan_shared_uplink};
use dpaa2_verify::board::adapter::ROOT_CONTAINER;
use dpaa2_verify::intent::dpdmux_itf::{
    Belief, DemuxPhase, DemuxState, DemuxView, DpdmuxWorld, Executor, ModelRefusal, RuleState,
    Scope, StepKind, parse_core_trace, parse_dpdmux_trace,
};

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

/// Every committed edge trace under `models/traces/families/dpdmux/edges/` (`models/main.qnt`
/// `main`): the edge its refused final connect offered to `dpdmux.0`, transcribed from the run
/// body, and the plan refusal that edge earns.
const EDGE_TRACES: &[(&str, (u32, ObjectRef), MuxRefusal)] = &[
    (
        "DPDMUX_I8NonZeroUplinkTest",
        (1, ObjectRef::new(Family::Dpmac, 8)),
        MuxRefusal::IllegalEdge(IllegalEdge {
            interface: 1,
            peer: ObjectRef::new(Family::Dpmac, 8),
        }),
    ),
    (
        "DPDMUX_I8DpniUplinkRefusedTest",
        (0, ObjectRef::new(Family::Dpni, 0)),
        MuxRefusal::IllegalEdge(IllegalEdge {
            interface: 0,
            peer: ObjectRef::new(Family::Dpni, 0),
        }),
    ),
    (
        "DPDMUX_UplinkHeldRefusedTest",
        (0, ObjectRef::new(Family::Dpmac, 9)),
        MuxRefusal::UplinkHeld {
            observed: ObjectRef::new(Family::Dpmac, 8),
        },
    ),
];

/// A create request (`dpdmux.qnt` `CreateRequest`); `owner: None` is the model's `Restool`,
/// which has no Rust owner.
#[derive(Clone, Copy)]
struct Req {
    owner: Option<SteeringOwner>,
    scope: Scope,
    companion: Scope,
    cfg: DpdmuxCfg,
}

/// The transcribed `dpdmux.qnt` sample requests and configs.
const KERNEL_REQ: Req = Req {
    owner: Some(SteeringOwner::KernelEvb),
    scope: Scope::Child,
    companion: Scope::Child,
    cfg: KERNEL_CFG,
};
const SHARED2_CFG: DpdmuxCfg = DpdmuxCfg {
    num_ifs: 2,
    ..KERNEL_CFG
};
const DPDK_REQ: Req = Req {
    owner: Some(SteeringOwner::DpdkFlow),
    scope: Scope::Root,
    companion: Scope::Root,
    cfg: DpdmuxCfg {
        method: Method::Custom,
        ..KERNEL_CFG
    },
};
const EVB_CUSTOM_REQ: Req = Req {
    owner: Some(SteeringOwner::KernelEvb),
    ..DPDK_REQ
};
const DPDK_MAC_REQ: Req = Req {
    owner: Some(SteeringOwner::DpdkFlow),
    ..KERNEL_REQ
};
const RESTOOL_REQ: Req = Req {
    owner: None,
    ..KERNEL_REQ
};
const VENDOR_RECIPE_REQ: Req = Req {
    companion: Scope::Root,
    cfg: DpdmuxCfg {
        sends_custom_key_size: true,
        ..KERNEL_CFG
    },
    ..KERNEL_REQ
};
const VENDOR_NO_CKS_REQ: Req = Req {
    companion: Scope::Root,
    ..KERNEL_REQ
};

/// The verdict-producing input a directed step applied.
#[derive(Clone, Copy)]
enum Input {
    /// `createAt(req)`.
    Create(Req),
    /// `judgeDriftAt(intent)`.
    Drift(DpdmuxCfg),
}

/// One trace's script: its name, its state count, and each `(state index, input)` pair.
type Script = (&'static str, usize, &'static [(usize, Input)]);

/// Per trace: the state count and, at each state index a verdict-producing step landed on, the
/// input transcribed from the `dpdmux.qnt` run body.
const SCRIPTS: &[Script] = &[
    (
        "createKernelAcceptedTest",
        2,
        &[(1, Input::Create(KERNEL_REQ))],
    ),
    ("createDpdkAcceptedTest", 2, &[(1, Input::Create(DPDK_REQ))]),
    (
        "inoperableMethodRefusedTest",
        6,
        &[
            (1, Input::Create(EVB_CUSTOM_REQ)),
            (3, Input::Create(DPDK_MAC_REQ)),
            (5, Input::Create(RESTOOL_REQ)),
        ],
    ),
    (
        "vendorRecipeRefusedTest",
        4,
        &[
            (1, Input::Create(VENDOR_RECIPE_REQ)),
            (3, Input::Create(VENDOR_NO_CKS_REQ)),
        ],
    ),
    (
        "immutableDriftRefusedTest",
        6,
        &[
            (1, Input::Create(KERNEL_REQ)),
            (3, Input::Drift(KERNEL_CFG)),
            (5, Input::Drift(SHARED2_CFG)),
        ],
    ),
    (
        "childDestroyExitLiesTest",
        5,
        &[(1, Input::Create(KERNEL_REQ))],
    ),
    (
        "destroyReadBackAbsentTest",
        5,
        &[(1, Input::Create(KERNEL_REQ))],
    ),
    (
        "bindNeverKnownCleanTest",
        9,
        &[
            (1, Input::Create(KERNEL_REQ)),
            (6, Input::Create(KERNEL_REQ)),
        ],
    ),
    ("bindIsOwnerStepTest", 3, &[(1, Input::Create(KERNEL_REQ))]),
];

fn load(file: &str) -> String {
    let path = format!(
        "{}/../../models/traces/families/dpdmux/{file}.itf.json",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// The refusal [`plan_shared_uplink`] re-derives for an edge trace: the frozen run must end in
/// the refused connect, and the demux read-back is the pre-state's `dpdmux.0` interfaces.
fn edge_refusal(file: &str, offered: (u32, ObjectRef)) -> MuxRefusal {
    let path = format!(
        "{}/../../models/traces/families/dpdmux/edges/{file}.itf.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let json = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    let steps = parse_core_trace(&json).unwrap_or_else(|e| panic!("{file}: {e}"));
    let (Some(None), Some(Some(prior))) = (steps.last(), steps.iter().rev().nth(1)) else {
        panic!("{file}: the run must end in a refused connect after a world");
    };
    assert!(
        prior.objs.contains(&(Family::Dpdmux, 0)),
        "{file}: dpdmux.0 stands"
    );
    let mut interfaces = BTreeMap::new();
    for &(x, y) in &prior.conns {
        for (end, peer) in [(x, y), (y, x)] {
            if (end.0, end.1) == (Family::Dpdmux, 0) {
                interfaces.insert(end.2, ObjectRef::new(peer.0, peer.1));
            }
        }
    }
    let read_back = ObservedDemux {
        sig: observable_sig_of(&KERNEL_CFG).into(),
        interfaces,
        plugged: None,
    };
    let label = ConstructName::from("shared");
    match plan_shared_uplink(
        &label,
        ROOT_CONTAINER,
        &KERNEL_CFG,
        &[offered],
        true,
        Some(&read_back),
    ) {
        MuxPlan::Refused(r) => r,
        MuxPlan::Steps(steps) => panic!("{file}: the model refused, the plan issues {steps:?}"),
    }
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
fn classify(req: &Req) -> Option<ModelRefusal> {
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

/// The cfg a read-back of this demux reports (`dpdmux.qnt` `liveCfg`).
fn live(d: &DemuxView) -> DpdmuxCfg {
    DpdmuxCfg {
        default_if: d.default_if,
        ..d.cfg
    }
}

/// Plans the shared uplink for `intent` from a read-back alone — no exit status enters.
fn plan_from(intent: &DpdmuxCfg, observed: Option<&ObservedDemux>) -> MuxPlan {
    let label = ConstructName::from("shared");
    plan_shared_uplink(&label, ROOT_CONTAINER, intent, &[], true, observed)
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

/// Every verdict a trace froze is re-derived by the Rust judgments from the transcribed input,
/// and a state no input landed on carries the prior verdict unchanged.
#[test]
fn verdicts_re_derive_through_the_rust_judgments() {
    assert_eq!(SCRIPTS.len(), TRACES.len(), "every trace has a script");
    for (file, len, script) in SCRIPTS {
        let states = trace(file);
        assert_eq!(
            states.len(),
            *len,
            "{file}: the run shape changed; re-transcribe"
        );
        let mut verdict = None;
        for (i, w) in states.iter().enumerate() {
            if let Some((_, input)) = script.iter().find(|(at, _)| *at == i) {
                verdict = match input {
                    Input::Create(req) => {
                        assert_eq!(w.kind, StepKind::Create, "{file} step {i}");
                        let v = classify(req);
                        match (&w.demux, v) {
                            (DemuxState::Demux(d), None) => assert!(
                                Some(d.owner) == req.owner
                                    && (d.scope, d.companion, d.cfg)
                                        == (req.scope, req.companion, req.cfg),
                                "{file} step {i}: the created demux is not the request"
                            ),
                            (DemuxState::Absent, Some(_)) => {
                                assert!(
                                    !w.last_exit_ok,
                                    "{file} step {i}: a refusal exits non-zero"
                                );
                            }
                            _ => finding(file, i, "create verdict and demux state disagree"),
                        }
                        v
                    }
                    Input::Drift(intent) => {
                        assert_eq!(w.kind, StepKind::Observe, "{file} step {i}");
                        let DemuxState::Demux(d) = &w.demux else {
                            finding(file, i, "a drift judgment over an absent demux");
                        };
                        let v = classify_drift(intent, &live(d)).refusal();
                        assert_eq!(
                            census_converged(intent, &observable_sig_of(&live(d)).into()),
                            v.is_none(),
                            "{file} step {i}: the census and the drift verdict disagree"
                        );
                        v.map(ModelRefusal::Family)
                    }
                };
            }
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
        .map(|&(file, offered, _)| edge_refusal(file, offered))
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

/// Each edge trace's refusal is re-derived by the plan from the frozen pre-state, and the
/// illegal ones are exactly those the port law refuses (`core/connect.qnt` `legalPorts`).
#[test]
fn edge_refusals_re_derive_through_the_plan() {
    for &(file, offered, face) in EDGE_TRACES {
        assert_eq!(edge_refusal(file, offered), face, "{file}");
        let (ifx, peer) = offered;
        let illegal = !legal_ports(Family::Dpdmux, ifx, peer.family(), 0);
        assert_eq!(
            illegal,
            matches!(face, MuxRefusal::IllegalEdge { .. }),
            "{file}"
        );
    }
}

/// The plan reads belief, never exit (DPDMUX-I7): a believed-present demux of the intent plans
/// nothing, even right after an exit-0 destroy; a believed-absent one plans its re-create.
#[test]
fn the_plan_judges_from_the_read_back_only() {
    let mut judged = BTreeSet::new();
    for (file, _) in TRACES {
        for (i, w) in trace(file).iter().enumerate() {
            match (w.belief, &w.demux) {
                (Belief::Present(sig), DemuxState::Demux(d)) => {
                    let read_back = ObservedDemux {
                        sig: sig.into(),
                        interfaces: BTreeMap::new(),
                        // The census belief carries no plugged line: no evidence, no plug step.
                        plugged: None,
                    };
                    assert!(
                        plan_from(&d.cfg, Some(&read_back)).is_converged(),
                        "{file} step {i}"
                    );
                    judged.insert("present");
                }
                (Belief::Absent, _) => {
                    let MuxPlan::Steps(steps) = plan_from(&KERNEL_CFG, None) else {
                        finding(file, i, "an absent read-back refused the plan");
                    };
                    assert!(
                        steps.contains(&MuxStep::CreateDemux {
                            container: ROOT_CONTAINER,
                            label: ConstructName::from("shared"),
                            cfg: KERNEL_CFG,
                        }),
                        "{file} step {i}: an absent read-back plans the create"
                    );
                    judged.insert("absent");
                }
                _ => {}
            }
        }
    }
    assert_eq!(judged.len(), 2, "both read-back faces are exercised");
}

/// The matrix as a type law: a pairing is constructible exactly when `operable` holds, and the
/// constructed pairing reads back its owner and method (`dpdmux.qnt` `MatrixLaw`; DPDMUX-I1).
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
    let listed: BTreeSet<String> = EDGE_TRACES.iter().map(|t| t.0.to_owned()).collect();
    assert_eq!(
        on_disk, listed,
        "the edge traces on disk are exactly EDGE_TRACES"
    );
}
