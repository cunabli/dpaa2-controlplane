//! The dprc-lifecycle ITF-replay CI rung (dprc-encapsulation task 2.3, design D2): every
//! committed dprc trace replays green through the task-2.1 typestate core, board-free.
//! The model is the oracle — a regenerated trace whose world the Rust core no longer
//! reproduces fails here loudly; regenerate with `pnpm model:freeze-dprc` and reconcile
//! the transcription.
//!
//! Each trace is a directed run of `models/families/dprc_lifecycle.qnt` `dprc_lifecycle`; the ITF
//! carries the `world` states but not the action taken between them, so the replayer
//! infers the transition from the state delta (mirroring the model's action set) and
//! drives the real [`dpaa2_api::families::dprc`] typestate through it, asserting the Rust world
//! equals the frozen next world at every step. A dynamic [`AnyContainer`] wrapper lets
//! the statically-typed container thread through the trace; every transition is a real
//! typestate call, so the wrapper weakens no compile-time guarantee — it lives here in
//! the replay, not in the core.
//!
//! Refusal steps (world unchanged but for `lastOutcome = Refused(r)` and `lastAttempt`) are
//! re-derived from the recorded verb: the replay drives that verb, with its recorded resident
//! id, on the container of the state before and requires the frozen refusal back, then
//! attributes it through [`dpaa2_api::plan::dprc::attribute_mc`] or, for a move-out,
//! [`plan_move_out`] (bead dpaa2-controlplane-t799.8.3).
//!
//! An accepted step that changes nothing observable (a bus event, an accepted
//! `connect`, an accepted `spawn` whose grandchild is elided) is observationally one
//! shape — world unchanged, `Accepted` — so the replay consumes it uniformly by driving
//! [`Container::bus_remove_event`] (the no-op the model's DPRC-I7 `busRemoveEvent`
//! witnesses, F-i7) and asserting the world is unchanged.

use std::collections::BTreeSet;

use dpaa2_api::families::dprc::{
    Container, ContainerState, Created, Declared, Destroyed, Emptied, Locked, Options, Outcome,
    Parent, Phase, Plugged, Populated, Refusal, ResidentId, ResidentKind, ResidentOp, ResidentStep,
    Teardown, Unlocked, VfioBind,
};
use dpaa2_api::plan::dprc::{
    Attribution, OptionBit, PlanOutcome, Verb, attribute_mc, plan_move_out,
};
use dpaa2_verify::intent::dprc_itf::{Attempt, AttemptedVerb, WorldView, parse_dprc_trace};

/// Every committed trace under `models/traces/families/`, with the model face it pins
/// (the acceptance-criterion coverage list).
const TRACES: &[(&str, &str)] = &[
    (
        "lifecycleTest",
        "full lifecycle ordering: create→resident→plug→bind→unbind",
    ),
    (
        "spawnRefused0x6Test",
        "refusal 0x6 (SPAWN absent), distinct",
    ),
    (
        "allocRefused0x8Test",
        "refusal 0x8 (ALLOC absent), distinct",
    ),
    (
        "connectNoTopologyRefused0x4Test",
        "refusal 0x4 (TOPOLOGY absent), distinct",
    ),
    (
        "connectWithTopologyTest",
        "accepted connect (topology present)",
    ),
    (
        "pluggedMoveRefused0x4Test",
        "refusal 0x4 (plugged-move, DPRC-I3)",
    ),
    (
        "evictionBothKindsTest",
        "eviction of both resident kinds (non-empty destroy)",
    ),
    (
        "DPRC_I1Test",
        "eviction boundary: created stays, assigned evicts (DPRC-I1)",
    ),
    (
        "teardownReachableTest",
        "teardown liveness: empty→destroy (DPRC-I9)",
    ),
    (
        "labelUnderLockTest",
        "set-label accepted under lock (V-DPRC-3)",
    ),
    (
        "lockStripsCreateTest",
        "lock strips create → 0x4 (DPRC-I11 remainder)",
    ),
    ("lockRefusesPlugTest", "lock refuses plug → 0x4 (V-DPRC-3)"),
    ("unlockRestoresTest", "unlock restores the create class"),
    (
        "DPRC_I7Test",
        "visibility/no-op bus event: MC survives (DPRC-I6/I7)",
    ),
    (
        "acceptedUnplugAndMoveOutTest",
        "accepted resident unplug + accepted move-out (dprc-hardening PASS2-F7)",
    ),
    (
        "lockStripSweepTest",
        "the five Container<Locked> refusals: spawn/assign/move-out/unplug/destroy (dprc-hardening PASS2-F7)",
    ),
    (
        "DPRC_I12Test",
        "prune-traceability: managed create then foreign relabel demotes, never strands (dprc-hardening PASS2-F9)",
    ),
    (
        "labelVoidEscapeTest",
        "the one stranding verb: set-label to empty voids a managed container (dprc-hardening PASS2-F9)",
    ),
    (
        "labelVoidUnderLockEscapeTest",
        "the void escape holds under lock (dprc-hardening PASS2-F9)",
    ),
];

fn load(file: &str) -> String {
    let path = format!(
        "{}/../../models/traces/families/dprc/{file}.itf.json",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// A dprc container held dynamically across a trace: one variant per lifecycle phase,
/// each wrapping the real typestate [`Container<S>`]. The dispatch that a static
/// `Container<S>` cannot do inside a loop.
enum AnyContainer {
    Declared(Container<Declared>),
    Created(Container<Created>),
    Populated(Container<Populated>),
    Plugged(Container<Plugged>),
    Locked(Container<Locked>),
    Emptied(Container<Emptied>),
    Destroyed(Container<Destroyed>),
}

/// Reads an observable accessor off whichever phase the container is in.
macro_rules! with_any {
    ($any:expr, $c:ident => $body:expr) => {
        match $any {
            AnyContainer::Declared($c) => $body,
            AnyContainer::Created($c) => $body,
            AnyContainer::Populated($c) => $body,
            AnyContainer::Plugged($c) => $body,
            AnyContainer::Locked($c) => $body,
            AnyContainer::Emptied($c) => $body,
            AnyContainer::Destroyed($c) => $body,
        }
    };
}

/// A trace/core disagreement — a FINDING, surfaced loudly, never papered over.
fn finding(file: &str, step: usize, msg: &str) -> ! {
    panic!("{file}: trace/core disagreement at step {step}: {msg}");
}

/// The running Rust world projected into the same [`WorldView`] the trace decodes to.
fn view(any: &AnyContainer, parent: &Parent, last: Outcome, attempt: Attempt) -> WorldView {
    WorldView {
        phase: with_any!(any, c => c.phase()),
        identity: with_any!(any, c => c.identity()),
        options: with_any!(any, c => c.options()),
        label: with_any!(any, c => c.label().clone()),
        residents: with_any!(any, c => c.residents().clone()),
        parent_residents: parent.residents().clone(),
        last_outcome: last,
        last_attempt: attempt,
    }
}

fn op_outcome(file: &str, step: usize, op: ResidentOp) -> Outcome {
    match op {
        ResidentOp::Done => Outcome::Accepted,
        ResidentOp::Refused(r) => Outcome::Refused(r),
        ResidentOp::Inapplicable(id) => {
            finding(file, step, &format!("resident op inapplicable to {id:?}"))
        }
    }
}

/// Places a resident, advancing an unplugged face to [`Populated`] (the accepted arm of
/// create/assign).
fn place(
    file: &str,
    step: usize,
    any: AnyContainer,
    id: ResidentId,
    kind: ResidentKind,
) -> AnyContainer {
    macro_rules! placed {
        ($c:expr) => {
            match kind {
                ResidentKind::CreatedIn => match $c.create_resident(id) {
                    ResidentStep::Placed(p) => AnyContainer::Populated(p),
                    ResidentStep::Refused(_, r) => {
                        finding(file, step, &format!("create refused {r:?}"))
                    }
                    ResidentStep::Duplicate(_, i) => {
                        finding(file, step, &format!("duplicate {i:?}"))
                    }
                },
                ResidentKind::AssignedIn => match $c.assign_in(id) {
                    ResidentStep::Placed(p) => AnyContainer::Populated(p),
                    ResidentStep::Refused(_, r) => {
                        finding(file, step, &format!("assign refused {r:?}"))
                    }
                    ResidentStep::Duplicate(_, i) => {
                        finding(file, step, &format!("duplicate {i:?}"))
                    }
                },
            }
        };
    }
    match any {
        AnyContainer::Created(c) => placed!(c),
        AnyContainer::Populated(c) => placed!(c),
        _ => finding(file, step, "resident placed on a non-unplugged face"),
    }
}

/// A resident id present in `next` but not `prev` (an add), if exactly one.
fn single_added(prev: &WorldView, next: &WorldView) -> Option<ResidentId> {
    let added: Vec<_> = next
        .residents
        .keys()
        .filter(|id| !prev.residents.contains_key(id))
        .copied()
        .collect();
    (added.len() == 1).then(|| added[0])
}

/// A resident id present in `prev` but not `next` (a removal), if exactly one.
fn single_removed(prev: &WorldView, next: &WorldView) -> Option<ResidentId> {
    let removed: Vec<_> = prev
        .residents
        .keys()
        .filter(|id| !next.residents.contains_key(id))
        .copied()
        .collect();
    (removed.len() == 1).then(|| removed[0])
}

/// A resident whose `plugged` flag flipped between `prev` and `next`, if exactly one.
fn single_plug_flip(prev: &WorldView, next: &WorldView) -> Option<(ResidentId, bool)> {
    let flips: Vec<_> = next
        .residents
        .iter()
        .filter_map(|(id, r)| {
            prev.residents
                .get(id)
                .filter(|p| p.plugged != r.plugged)
                .map(|_| (*id, r.plugged))
        })
        .collect();
    (flips.len() == 1).then(|| flips[0])
}

/// The fixed MC status each [`Attribution`] arm predicts (review M6 / PASS2-F1;
/// `ResidentPlugged` is `0xa`, outside the 0x4/0x6/0x8 matrix). The two non-MC arms are
/// unreachable from `attribute_mc` over a matrix refusal, so meeting one is a finding.
fn attribution_status(file: &str, step: usize, attr: &Attribution) -> u8 {
    match attr {
        Attribution::PermissionGap {
            bit: OptionBit::Spawn,
        } => 6,
        Attribution::PermissionGap {
            bit: OptionBit::Alloc,
        }
        | Attribution::PoolExhaustion => 8,
        Attribution::PermissionGap {
            bit: OptionBit::TopologyChanges,
        }
        | Attribution::LockGate
        | Attribution::PluggedMove => 4,
        Attribution::ResidentPlugged => 0xa,
        Attribution::FaceNotAssignable | Attribution::RestoolClientGuard { .. } => {
            finding(file, step, &format!("{attr:?} is not an MC-status refusal"))
        }
    }
}

/// The outcome of a create/assign drive; a duplicate id is the model's disabled guard.
fn step_outcome<S: Phase>(file: &str, step: usize, placed: &ResidentStep<S>) -> Outcome {
    match placed {
        ResidentStep::Placed(_) => Outcome::Accepted,
        ResidentStep::Refused(_, r) => Outcome::Refused(*r),
        ResidentStep::Duplicate(_, id) => finding(file, step, &format!("duplicate {id:?}")),
    }
}

/// The outcome of a destroy drive; a plugged resident is the model's disabled guard.
fn teardown_outcome<S: Phase>(file: &str, step: usize, torn: &Teardown<Destroyed, S>) -> Outcome {
    match torn {
        Teardown::Done(_) => Outcome::Accepted,
        Teardown::ResidentPlugged(_) => {
            finding(file, step, "destroy blocked by a plugged resident")
        }
    }
}

/// Drives the recorded `verb` on a copy of the container and returns the outcome the real
/// core gives; a verb the face has no method for is a finding naming both.
fn drive_recorded(file: &str, step: usize, any: &AnyContainer, verb: AttemptedVerb) -> Outcome {
    use AnyContainer as A;
    use AttemptedVerb as V;
    match (verb, any) {
        (V::SpawnChild, A::Created(c)) => c.spawn_grandchild(),
        (V::SpawnChild, A::Populated(c)) => c.spawn_grandchild(),
        (V::SpawnChild, A::Locked(c)) => c.spawn_grandchild(),
        (V::CreateResident(id), A::Created(c)) => {
            step_outcome(file, step, &c.clone().create_resident(id))
        }
        (V::CreateResident(id), A::Populated(c)) => {
            step_outcome(file, step, &c.clone().create_resident(id))
        }
        (V::CreateResident(id), A::Locked(c)) => c.create_resident(id),
        (V::AssignResident(id), A::Created(c)) => {
            step_outcome(file, step, &c.clone().assign_in(id))
        }
        (V::AssignResident(id), A::Populated(c)) => {
            step_outcome(file, step, &c.clone().assign_in(id))
        }
        (V::AssignResident(id), A::Locked(c)) => c.assign_in(id),
        (V::MoveResidentOut(id), A::Populated(c)) => {
            op_outcome(file, step, c.clone().move_out(id, &mut Parent::new()))
        }
        (V::MoveResidentOut(id), A::Plugged(c)) => {
            op_outcome(file, step, c.clone().move_out(id, &mut Parent::new()))
        }
        (V::MoveResidentOut(id), A::Locked(c)) => c.move_out(id),
        (V::PlugResident(id), A::Populated(c)) => {
            op_outcome(file, step, c.clone().plug_resident(id))
        }
        (V::PlugResident(id), A::Plugged(c)) => op_outcome(file, step, c.clone().plug_resident(id)),
        (V::PlugResident(id), A::Locked(c)) => c.plug_resident(id),
        (V::UnplugResident(id), A::Populated(c)) => {
            op_outcome(file, step, c.clone().unplug_resident(id))
        }
        (V::UnplugResident(id), A::Plugged(c)) => {
            op_outcome(file, step, c.clone().unplug_resident(id))
        }
        (V::UnplugResident(id), A::Locked(c)) => c.unplug_resident(id),
        (V::Connect, A::Created(c)) => c.connect_endpoints(),
        (V::Connect, A::Populated(c)) => c.connect_endpoints(),
        (V::Connect, A::Plugged(c)) => c.connect_endpoints(),
        (V::Connect, A::Locked(c)) => c.connect_endpoints(),
        (V::DestroyContainer, A::Created(c)) => {
            teardown_outcome(file, step, &c.clone().destroy(&mut Parent::new()))
        }
        (V::DestroyContainer, A::Populated(c)) => {
            teardown_outcome(file, step, &c.clone().destroy(&mut Parent::new()))
        }
        (V::DestroyContainer, A::Plugged(c)) => {
            teardown_outcome(file, step, &c.clone().destroy(&mut Parent::new()))
        }
        (V::DestroyContainer, A::Locked(c)) => c.destroy(),
        (V::DestroyContainer, A::Emptied(c)) => {
            let _ = c.clone().destroy();
            Outcome::Accepted
        }
        _ => finding(
            file,
            step,
            &format!(
                "{verb:?} has no drive on the {:?} face",
                with_any!(any, c => c.phase())
            ),
        ),
    }
}

/// Consumes a refusal step: world unchanged, `lastOutcome = Refused(r)`. Drives the
/// recorded `verb` on the real core and requires `r` back, then attributes it through
/// `attribute_mc` (or `plan_move_out` for a move-out) to the same MC status. The container
/// is unchanged.
fn check_refusal(
    file: &str,
    step: usize,
    any: &AnyContainer,
    prev: &WorldView,
    verb: AttemptedVerb,
    r: Refusal,
) {
    let derived = drive_recorded(file, step, any, verb);
    if derived != Outcome::Refused(r) {
        finding(
            file,
            step,
            &format!("{verb:?} re-derives {derived:?}, the trace records Refused({r:?})"),
        );
    }
    assert!(
        matches!(r.mc_status(), 4 | 6 | 8),
        "{file}: refusal status out of band"
    );

    let plan_verb = match verb {
        AttemptedVerb::SpawnChild => Some(Verb::SpawnChild),
        AttemptedVerb::CreateResident(_) => Some(Verb::CreateResident),
        AttemptedVerb::Connect => Some(Verb::Connect),
        AttemptedVerb::DestroyContainer => Some(Verb::DestroyContainer),
        _ => None,
    };
    let attr = if let Some(plan_verb) = plan_verb {
        Some(attribute_mc(r, prev.options, plan_verb))
    } else if let AttemptedVerb::MoveResidentOut(id) = verb {
        let Some(res) = prev.residents.get(&id) else {
            finding(
                file,
                step,
                &format!("{verb:?} names no resident of the state before"),
            );
        };
        match plan_move_out(prev.phase, res, id) {
            PlanOutcome::Refused(attr) => Some(attr),
            planned @ PlanOutcome::Step(_) => finding(
                file,
                step,
                &format!("plan_move_out gives {planned:?} for {verb:?}"),
            ),
        }
    } else {
        None
    };
    if let Some(attr) = attr {
        let attr_status = attribution_status(file, step, &attr);
        assert_eq!(
            attr_status,
            r.mc_status(),
            "{file}: attribution {attr:?} of {verb:?} maps to {attr_status:#x}, refusal {r:?} is {:#x}",
            r.mc_status()
        );
    }
}

/// Requires `lastOutcome` to be refused exactly when `lastAttempt` names a verb.
fn check_attempt_pairing(file: &str, step: usize, state: &WorldView) {
    match (state.last_outcome, state.last_attempt) {
        (Outcome::Accepted, Attempt::NoAttempt)
        | (Outcome::Refused(_), Attempt::VerbAttempt(_)) => {}
        (outcome, attempt) => finding(
            file,
            step,
            &format!("lastOutcome {outcome:?} beside lastAttempt {attempt:?}"),
        ),
    }
}

/// Applies the transition inferred from `prev`→`next` to the running container, driving
/// the real typestate core; returns the new container and the recorded outcome.
// One dispatch mirroring `dprc_lifecycle.qnt`'s whole action set — kept in a single match so the
// inference reads against the model in one place rather than scattered across helpers.
#[allow(clippy::too_many_lines)]
fn apply(
    file: &str,
    step: usize,
    any: AnyContainer,
    parent: &mut Parent,
    prev: &WorldView,
    next: &WorldView,
) -> (AnyContainer, Outcome) {
    // Identity and options only pick the transition here; the caller's `view == next`
    // assert checks them on every step.
    let child_same =
        prev.phase == next.phase && prev.residents == next.residents && prev.label == next.label;
    let parent_same = prev.parent_residents == next.parent_residents;

    // A step with no observable child/parent change: an accepted no-op (bus event /
    // accepted connect / accepted spawn) or a refusal.
    if child_same && parent_same {
        match next.last_outcome {
            Outcome::Accepted => {
                let o = match &any {
                    AnyContainer::Created(c) => c.bus_remove_event(),
                    AnyContainer::Populated(c) => c.bus_remove_event(),
                    AnyContainer::Plugged(c) => c.bus_remove_event(),
                    AnyContainer::Locked(c) => c.bus_remove_event(),
                    AnyContainer::Emptied(c) => c.bus_remove_event(),
                    _ => finding(file, step, "accepted no-op on an inactive face"),
                };
                assert_eq!(o, Outcome::Accepted);
                return (any, Outcome::Accepted);
            }
            Outcome::Refused(r) => {
                let Attempt::VerbAttempt(verb) = next.last_attempt else {
                    finding(file, step, "a refused step records no attempt");
                };
                check_refusal(file, step, &any, prev, verb, r);
                return (any, Outcome::Refused(r));
            }
        }
    }

    // set-label: only the label moved.
    if prev.phase == next.phase && prev.residents == next.residents && parent_same {
        let lbl = next.label.clone();
        macro_rules! relabel {
            ($variant:ident, $c:ident) => {{
                let mut c = $c;
                let r = c.set_label(lbl.clone());
                (AnyContainer::$variant(c), r)
            }};
        }
        return match any {
            AnyContainer::Created(c) => relabel!(Created, c),
            AnyContainer::Populated(c) => relabel!(Populated, c),
            AnyContainer::Plugged(c) => relabel!(Plugged, c),
            AnyContainer::Locked(c) => relabel!(Locked, c),
            AnyContainer::Emptied(c) => relabel!(Emptied, c),
            _ => finding(file, step, "set-label on an inactive face"),
        };
    }

    // create: Declared → Created. The managed-create face also lands a label in the same
    // step (PASS2-F9), so carry it on; the bare face freezes an empty label, a no-op.
    if prev.phase == ContainerState::Declared && next.phase == ContainerState::Created {
        return match any {
            AnyContainer::Declared(c) => {
                let mut created = c.create(next.options);
                let _ = created.set_label(next.label.clone());
                (AnyContainer::Created(created), Outcome::Accepted)
            }
            _ => finding(file, step, "create on a non-Declared face"),
        };
    }

    // plug container: Populated → Plugged(Unbound).
    if prev.phase == ContainerState::Populated
        && next.phase == ContainerState::Plugged(VfioBind::Unbound)
    {
        return match any {
            AnyContainer::Populated(c) => (AnyContainer::Plugged(c.plug()), Outcome::Accepted),
            _ => finding(file, step, "plug on a non-Populated face"),
        };
    }
    // bind / unbind vfio: Plugged(_) → Plugged(_).
    if prev.phase == ContainerState::Plugged(VfioBind::Unbound)
        && next.phase == ContainerState::Plugged(VfioBind::BoundVfioFslMc)
    {
        return match any {
            AnyContainer::Plugged(mut c) => {
                let r = c.bind_vfio();
                (AnyContainer::Plugged(c), r)
            }
            _ => finding(file, step, "bind on a non-Plugged face"),
        };
    }
    if prev.phase == ContainerState::Plugged(VfioBind::BoundVfioFslMc)
        && next.phase == ContainerState::Plugged(VfioBind::Unbound)
    {
        return match any {
            AnyContainer::Plugged(mut c) => {
                let r = c.unbind_vfio();
                (AnyContainer::Plugged(c), r)
            }
            _ => finding(file, step, "unbind on a non-Plugged face"),
        };
    }

    // lock / unlock.
    if next.phase == ContainerState::Locked && prev.phase != ContainerState::Locked {
        return match any {
            AnyContainer::Created(c) => (AnyContainer::Locked(c.lock()), Outcome::Accepted),
            AnyContainer::Populated(c) => (AnyContainer::Locked(c.lock()), Outcome::Accepted),
            _ => finding(file, step, "lock on a non-unplugged face"),
        };
    }
    if prev.phase == ContainerState::Locked && next.phase != ContainerState::Locked {
        return match any {
            AnyContainer::Locked(c) => {
                let restored = match c.unlock() {
                    Unlocked::Empty(cc) => AnyContainer::Created(cc),
                    Unlocked::Occupied(cc) => AnyContainer::Populated(cc),
                };
                (restored, Outcome::Accepted)
            }
            _ => finding(file, step, "unlock on a non-Locked face"),
        };
    }

    // teardown: → Emptied / → Destroyed.
    if next.phase == ContainerState::Emptied {
        macro_rules! do_empty {
            ($c:expr) => {
                match $c.empty(parent) {
                    Teardown::Done(e) => AnyContainer::Emptied(e),
                    Teardown::ResidentPlugged(_) => {
                        finding(file, step, "empty blocked by a plugged resident")
                    }
                }
            };
        }
        return match any {
            AnyContainer::Created(c) => (do_empty!(c), Outcome::Accepted),
            AnyContainer::Populated(c) => (do_empty!(c), Outcome::Accepted),
            AnyContainer::Plugged(c) => (do_empty!(c), Outcome::Accepted),
            _ => finding(file, step, "empty on a non-live face"),
        };
    }
    if next.phase == ContainerState::Destroyed {
        if prev.phase == ContainerState::Emptied {
            return match any {
                AnyContainer::Emptied(c) => {
                    (AnyContainer::Destroyed(c.destroy()), Outcome::Accepted)
                }
                _ => finding(file, step, "empty-destroy on a non-Emptied face"),
            };
        }
        macro_rules! do_destroy {
            ($c:expr) => {
                match $c.destroy(parent) {
                    Teardown::Done(d) => AnyContainer::Destroyed(d),
                    Teardown::ResidentPlugged(_) => {
                        finding(file, step, "destroy blocked by a plugged resident")
                    }
                }
            };
        }
        return match any {
            AnyContainer::Created(c) => (do_destroy!(c), Outcome::Accepted),
            AnyContainer::Populated(c) => (do_destroy!(c), Outcome::Accepted),
            AnyContainer::Plugged(c) => (do_destroy!(c), Outcome::Accepted),
            _ => finding(file, step, "destroy on a non-live face"),
        };
    }

    // resident-scoped: move-out, plug/unplug a resident, or create/assign a resident.
    if let Some(id) = single_removed(prev, next) {
        return match any {
            AnyContainer::Populated(mut c) => {
                let o = c.move_out(id, parent);
                (AnyContainer::Populated(c), op_outcome(file, step, o))
            }
            AnyContainer::Plugged(mut c) => {
                let o = c.move_out(id, parent);
                (AnyContainer::Plugged(c), op_outcome(file, step, o))
            }
            _ => finding(file, step, "move-out on a non-holder face"),
        };
    }
    if let Some((id, now_plugged)) = single_plug_flip(prev, next) {
        macro_rules! flip {
            ($c:expr) => {{
                let o = if now_plugged {
                    $c.plug_resident(id)
                } else {
                    $c.unplug_resident(id)
                };
                op_outcome(file, step, o)
            }};
        }
        return match any {
            AnyContainer::Populated(mut c) => {
                let r = flip!(c);
                (AnyContainer::Populated(c), r)
            }
            AnyContainer::Plugged(mut c) => {
                let r = flip!(c);
                (AnyContainer::Plugged(c), r)
            }
            _ => finding(file, step, "plug/unplug resident on a non-holder face"),
        };
    }
    if let Some(id) = single_added(prev, next) {
        let kind = next.residents[&id].kind;
        return (place(file, step, any, id, kind), Outcome::Accepted);
    }

    finding(
        file,
        step,
        &format!(
            "no transition mirrors delta {:?} → {:?}",
            prev.phase, next.phase
        ),
    );
}

/// Replays one trace through the typestate core, asserting the Rust world equals every
/// frozen state.
fn replay(file: &str, face: &str, json: &str) {
    let states = parse_dprc_trace(json).unwrap_or_else(|e| panic!("{file}: {e}"));
    assert!(
        states.len() >= 2,
        "{file}: a directed run has at least two states"
    );

    // The Rust world starts at `init`: a declared container and an empty parent.
    let mut any = AnyContainer::Declared(Container::declare());
    let mut parent = Parent::new();
    let mut last = Outcome::Accepted;
    check_attempt_pairing(file, 0, &states[0]);
    assert_eq!(
        view(&any, &parent, last, Attempt::NoAttempt),
        states[0],
        "{file} ({face}): initial world diverges"
    );

    for (i, next) in states.iter().enumerate().skip(1) {
        check_attempt_pairing(file, i, next);
        let prev = &states[i - 1];
        let (new_any, outcome) = apply(file, i, any, &mut parent, prev, next);
        any = new_any;
        last = outcome;
        // The refusal branch drove the recorded verb; a refusal from any other branch
        // changed the world and diverges below on that.
        let attempt = match outcome {
            Outcome::Accepted => Attempt::NoAttempt,
            Outcome::Refused(_) => next.last_attempt,
        };
        assert_eq!(
            view(&any, &parent, last, attempt),
            *next,
            "{file} ({face}): world diverges after step {i}"
        );
    }
}

#[test]
fn dprc_traces_replay_green() {
    for (file, face) in TRACES {
        replay(file, face, &load(file));
    }
}

/// A tampered expectation must break the diff — the replay is load-bearing, not a
/// rubber stamp (mirrors `intent_replay.rs`'s divergence guard).
#[test]
fn replay_detects_a_diverging_world() {
    let states = parse_dprc_trace(&load("lifecycleTest")).unwrap();
    // Drive the real first transition (create) but compare against a tampered next
    // world whose options were flipped: the projection must differ.
    let any = AnyContainer::Declared(Container::declare());
    let mut parent = Parent::new();
    let tampered = WorldView {
        options: Options {
            spawn: false,
            ..states[1].options
        },
        ..states[1].clone()
    };
    let (created, _) = apply("lifecycleTest", 1, any, &mut parent, &states[0], &states[1]);
    assert_ne!(
        view(&created, &parent, Outcome::Accepted, Attempt::NoAttempt),
        tampered,
        "a flipped option mask must diverge from the driven world"
    );
}

/// A refusal the decoded phase calls Created, met on a container of another face, fails rather
/// than skips (bead dpaa2-controlplane-dla.3).
#[test]
#[should_panic(expected = "SpawnChild re-derives Refused(TopologyLockGate)")]
fn refusal_on_another_face_fails_replay() {
    let file = "spawnRefused0x6Test";
    let states = parse_dprc_trace(&load(file)).unwrap();
    assert_eq!(states[1].phase, ContainerState::Created);
    let locked = AnyContainer::Locked(Container::declare().create(states[1].options).lock());
    check_refusal(
        file,
        2,
        &locked,
        &states[1],
        AttemptedVerb::SpawnChild,
        Refusal::SpawnViolation,
    );
}

/// A recorded verb the face has no method for fails by name, never skips (bead
/// dpaa2-controlplane-t799.8.3).
#[test]
#[should_panic(expected = "SpawnChild has no drive on the Emptied face")]
fn verb_without_a_drive_on_the_face_fails_replay() {
    let file = "spawnRefused0x6Test";
    let states = parse_dprc_trace(&load(file)).unwrap();
    let Teardown::Done(emptied) = Container::declare()
        .create(states[1].options)
        .empty(&mut Parent::new())
    else {
        panic!("an empty container empties");
    };
    check_refusal(
        file,
        2,
        &AnyContainer::Emptied(emptied),
        &states[1],
        AttemptedVerb::SpawnChild,
        Refusal::SpawnViolation,
    );
}

/// A frozen trace with its states changed in memory.
fn perturbed(file: &str, change: impl FnOnce(&mut Vec<serde_json::Value>)) -> String {
    let mut root: serde_json::Value = serde_json::from_str(&load(file)).unwrap();
    change(root["states"].as_array_mut().unwrap());
    root.to_string()
}

/// The `lastAttempt` of the first state whose recorded verb carries `tag`.
fn attempt_tagged<'a>(states: &'a mut [serde_json::Value], tag: &str) -> &'a mut serde_json::Value {
    states
        .iter_mut()
        .map(|s| &mut s["world"]["lastAttempt"])
        .find(|a| a["value"]["tag"] == tag)
        .unwrap_or_else(|| panic!("no state records {tag}"))
}

/// A recorded verb as ITF JSON: `payload` is a resident id, or `None` for a unit verb.
fn verb_json(tag: &str, payload: Option<u32>) -> serde_json::Value {
    let value = payload.map_or_else(
        || serde_json::json!({ "#tup": [] }),
        |id| serde_json::json!({ "#bigint": id.to_string() }),
    );
    serde_json::json!({ "tag": tag, "value": value })
}

/// The spawn refusal re-recorded as a create the Created face accepts fails the replay
/// (bead dpaa2-controlplane-t799.8.3).
#[test]
#[should_panic(expected = "CreateResident(resident.1) re-derives Accepted")]
fn verb_swapped_to_an_accepted_one_fails_replay() {
    let file = "spawnRefused0x6Test";
    let json = perturbed(file, |states| {
        attempt_tagged(states, "SpawnChild")["value"] = verb_json("CreateResident", Some(1));
    });
    replay(file, "perturbed", &json);
}

/// Under lock, a create re-recorded as a move-out of a resident the state before does not
/// hold fails the replay (bead dpaa2-controlplane-t799.8.3).
#[test]
#[should_panic(expected = "MoveResidentOut(resident.9) names no resident of the state before")]
fn locked_verb_swapped_to_an_absent_resident_fails_replay() {
    let file = "lockStripsCreateTest";
    let json = perturbed(file, |states| {
        attempt_tagged(states, "CreateResident")["value"] = verb_json("MoveResidentOut", Some(9));
    });
    replay(file, "perturbed", &json);
}

/// Under lock, a move-out re-recorded with a resident id the state before does not hold
/// fails the replay (bead dpaa2-controlplane-t799.8.3).
#[test]
#[should_panic(expected = "MoveResidentOut(resident.9) names no resident of the state before")]
fn locked_move_out_of_an_absent_resident_fails_replay() {
    let file = "lockStripSweepTest";
    let json = perturbed(file, |states| {
        attempt_tagged(states, "MoveResidentOut")["value"]["value"] =
            serde_json::json!({ "#bigint": "9" });
    });
    replay(file, "perturbed", &json);
}

/// The lock-strip sweep records each of six verbs under lock exactly once, so each
/// refusing `Container<Locked>` method it drives keeps a caller (bead
/// dpaa2-controlplane-t799.8.3).
#[test]
fn sweep_records_each_locked_verb_once() {
    let root: serde_json::Value = serde_json::from_str(&load("lockStripSweepTest")).unwrap();
    let mut verbs: Vec<&str> = root["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| &s["world"])
        .filter(|w| w["child"]["phase"]["tag"] == "Locked")
        .filter_map(|w| w["lastAttempt"]["value"]["tag"].as_str())
        .collect();
    verbs.sort_unstable();
    let expected = [
        "AssignResident",
        "Connect",
        "DestroyContainer",
        "MoveResidentOut",
        "SpawnChild",
        "UnplugResident",
    ];
    assert_eq!(verbs, expected);
}

/// A refused step whose attempt is removed fails the replay (bead
/// dpaa2-controlplane-t799.8.3).
#[test]
#[should_panic(expected = "lastOutcome Refused(TopologyLockGate) beside lastAttempt NoAttempt")]
fn refused_step_without_an_attempt_fails_replay() {
    let file = "connectNoTopologyRefused0x4Test";
    let json = perturbed(file, |states| {
        *attempt_tagged(states, "Connect") =
            serde_json::json!({ "tag": "NoAttempt", "value": { "#tup": [] } });
    });
    replay(file, "perturbed", &json);
}

/// An accepted step that records a verb fails the replay (bead dpaa2-controlplane-t799.8.3).
#[test]
#[should_panic(expected = "lastOutcome Accepted beside lastAttempt VerbAttempt(Connect)")]
fn accepted_step_with_an_attempt_fails_replay() {
    let file = "connectWithTopologyTest";
    let json = perturbed(file, |states| {
        let last = states.last_mut().expect("a run has states");
        assert_eq!(last["world"]["lastOutcome"]["tag"], "Accepted");
        last["world"]["lastAttempt"] =
            serde_json::json!({ "tag": "VerbAttempt", "value": verb_json("Connect", None) });
    });
    replay(file, "perturbed", &json);
}

/// A missing `lastAttempt`, an unknown verb tag or a wrong payload fails the decode by name
/// (bead dpaa2-controlplane-t799.8.3).
#[test]
fn attempt_decodes_strictly() {
    let file = "lockStripSweepTest";
    let missing = perturbed(file, |states| {
        states[0]["world"]
            .as_object_mut()
            .unwrap()
            .remove("lastAttempt");
    });
    let err = parse_dprc_trace(&missing).expect_err("a missing lastAttempt must fail");
    assert!(err.contains("`lastAttempt`"), "{err}");

    let unknown = perturbed(file, |states| {
        attempt_tagged(states, "DestroyContainer")["value"]["tag"] = "Unknown".into();
    });
    let err = parse_dprc_trace(&unknown).expect_err("an unknown verb tag must fail");
    assert!(err.contains("unknown Verb tag `Unknown`"), "{err}");

    let payload = perturbed(file, |states| {
        attempt_tagged(states, "AssignResident")["value"] = verb_json("AssignResident", None);
    });
    let err = parse_dprc_trace(&payload).expect_err("a wrong payload must fail");
    assert!(err.contains("verb `AssignResident` payload"), "{err}");
}

/// The frozen trace set covers every model face the freeze contract names, so a dropped
/// trace file fails CI rather than silently shrinking coverage.
#[test]
fn every_committed_trace_is_listed() {
    let dir = format!(
        "{}/../../models/traces/families/dprc",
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
