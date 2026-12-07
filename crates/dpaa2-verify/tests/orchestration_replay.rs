//! The orchestration ITF-replay CI rung (resource-aware-orchestration task 3.2): the frozen
//! orchestration traces replay green against the plan-entry family dispatch, and the dispatch's
//! row set reconciles with the model's `TABLE` — board-free. The model is the oracle; a
//! regenerated trace or a drifted dispatch fails here loudly (regenerate with
//! `pnpm model:freeze-orch`).
//!
//! The orchestration model is an interface projection (ADR-0023 design D11), so the replayable
//! Rust truth is the dispatch table plus the judgments its dispositions derive, NOT the engine's
//! IO passes. The ITF carries each census-schema state but not the action between two states, so
//! the replayer reduces each state to its [`OrchestrationState`] and asserts, per consecutive pair, that
//! the dispatch agrees with what the trace shows for the seams Rust owns:
//!
//!   - every family reaching `Converged` (a create or a reconcile) has an `Execute` dispatch row;
//!   - every family refused with its plan drained (the typed Unimplemented refusal) has an
//!     `Unimplemented` row — dpseci, the first such row (ADR-0023 design D10);
//!   - an admission refusal (the verdict turning `AdmissionRefused`) marks exactly the drawing
//!     `Execute` families with pending, never an `Unimplemented` family, and drains no plan
//!     (ADR-0023 design D5/D8 gross draw vs re-observation);
//!   - any trace family with no dispatch row is exactly dpmac, the twin's one sanctioned
//!     asymmetry (ADR-0023 design D10/D11);
//!   - the run state (journal, policy, residue, revert flag) moves only as the model's actions
//!     move it, a rollback re-derived from the state before it and its journal through the
//!     engine's reversal table, and each refused step re-derived from the state before it (bead
//!     dpaa2-controlplane-dla.3; bead dpaa2-controlplane-t799.7);
//!   - a refused step, a rollback and an abort follow an announce of the attempted pass, and the
//!     replay re-derives each claimed blocker with a Rust-side judgment (bead
//!     dpaa2-controlplane-t799.8.2);
//!   - the plan's placement (`parent`) changes only as `setParent` changes it (a missing
//!     `PLAN_PLACED` family at the loop boundary), and each journaled
//!     create carries the placement it was created at.
//!
//! The registry twin ([`row_set_findings`]) is checked against the real `pipeline.qnt` and the
//! real dispatch table here; its negative (mutated-input) cases live beside the comparator in
//! `src/intent/orchestration_itf.rs`.
//!
//! The FDB bracket's zero observed draw is not a model fact: `fdbFree` is already a free count,
//! and the dpsw demand reaches the admission through the pending draw (bead
//! dpaa2-controlplane-dla.3).

use std::collections::{BTreeMap, BTreeSet};

use dpaa2_api::core::family::Family;
use dpaa2_api::core::inventory::Ceiling;
use dpaa2_api::core::model::{DpniId, DprcId, ObjectRef};
use dpaa2_api::plan::admission::{GrossDraw, admit};
use dpaa2_api::plan::capacity::{CapacityFace, FdbBudget, GlobalBudget, PoolBudget, PoolHeadroom};
use dpaa2_api::plan::dispatch::{self, Disposition};
use dpaa2_api::plan::rollback::{
    ActuationRecord, FailurePolicy, Reversal, RunJournal, UndoVerb, reverse,
};
use dpaa2_api::plan::rollback_exec::switch_port_cleared_by_teardown;
use dpaa2_verify::intent::orchestration::{OrchestrationAction, ProjectedStep, check};
use dpaa2_verify::intent::orchestration_itf::{
    Attempt, Blocker, Container, Occupancy, OrchestrationEntry, OrchestrationState, PLAN_PLACED,
    Pass, Status, Verdict, parse_model_table, parse_orchestration_trace, row_set_findings,
};

/// Every committed trace under `models/traces/orchestration/`, with the behavior it pins.
const TRACES: &[(&str, &str)] = &[
    (
        "convergeTest",
        "ORCH-I4: admit, create every drawing family in dependency order, refuse dpseci, wire the port",
    ),
    (
        "handoverSafeTest",
        "ORCH-I2: the mac driver holds the dpmac, the wire defers, then fires once it reads back free",
    ),
    (
        "admissionRefusesTest",
        "ORCH-I3/D8: the eaten pool headroom refuses the gross draw whole and typed, no verb dispatches",
    ),
    (
        "stableRefusalTest",
        "ORCH-I3/D5: a refused intent re-observed and re-judged refuses identically — no oscillation",
    ),
    (
        "unimplementedRefusesTest",
        "ORCH-I1/D10: dpseci, the Unimplemented row, refuses typed and drains its plan",
    ),
    (
        "envInterferenceTest",
        "D7: a converged dpni drifts under the environment and the next pass re-converges it",
    ),
    (
        "fdbRefusesTest",
        "ORCH-I3 (orchestration-hardening design D1): the eaten FDB bracket admits the lone-dpsw draw at one free (the wire draws none), then refuses it at zero",
    ),
    (
        "teardownPruneTest",
        "ORCH-I7 (orchestration-hardening design D3): the environment orphans a converged construct and the prune lane tears it down, dprc draining only once its resident is gone",
    ),
    (
        "overcommitRollbackTest",
        "ORCH-I3 (plan-rollback design D8): admission passes, the environment drains the MC-global bp row while the census shows headroom — the overcommit — the run rolls back to Unjudged, and the next admission re-judges the still-drained budget and refuses, no apply/rollback oscillation (both verdicts re-derived by check_pair)",
    ),
    (
        "overcommitAbortTest",
        "ORCH-I3 (plan-rollback design D6): under the abort policy the overcommitted run stops, the executed prefix stands, and the next admission refuses",
    ),
    (
        "rootPoolResidueRollbackTest",
        "ORCH-I3 (ADR-0020 decisions 1-2): the plan places dpbp in the root, and the rollback destroys the child dpio and the dprc but keeps the root dpbp as residue",
    ),
    (
        "earlierSwitchWireRollbackTest",
        "ORCH-I3 (plan-rollback design D5): the wire on a dpsw created in an earlier loop stays wired through the rollback",
    ),
    (
        "rootPoolOrphanStandsTest",
        "ADR-0020 decision 4: a root dpbp the intent withdraws stands as an orphan, the prune does not reach it and no draw returns",
    ),
    (
        "rootDpniWithoutContainerTest",
        "ORCH-I7 (ADR-0020 decisions 1-3): the plan places dpbp and dpni at root, and both converge while the dprc is still Missing",
    ),
    (
        "refusedUndoStrandsContainerTest",
        "bead dpaa2-controlplane-t799.8.2: the environment refuses the dpbp undo, so the rollback leaves the dpbp and its dprc standing and destroys the dpdmux",
    ),
    (
        "prunedCreateNotRefundedTest",
        "bead dpaa2-controlplane-t799.8.2: a dpbp pruned inside its run is gone at the rollback, which restores no plan entry and returns no draw a second time",
    ),
];

fn load(file: &str) -> String {
    let path = format!(
        "{}/../../models/traces/orchestration/{file}.itf.json",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

fn pipeline_qnt() -> String {
    let path = format!(
        "{}/../../models/orchestration/pipeline.qnt",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// The dispatch row for family `f`, if any (dpmac has none — the sanctioned asymmetry).
fn row_for(f: Family) -> Option<&'static Disposition> {
    dispatch::TABLE
        .iter()
        .find(|(x, _)| *x == f)
        .map(|(_, d)| d)
}

/// Re-derives the admission verdict from a prior census through the shipped Rust admission
/// ([`GrossDraw::from_pending`] + [`admit`]) — the twin-side re-derivation of orchestration-hardening design D2.
/// Structural row agreement is necessary but not sufficient, so the verdict itself is rebuilt
/// from the prior state and re-judged. The model carries two scalar budgets (`poolFree`/`fdbFree`),
/// so the reclaimable pool draws fold onto one `Free(poolFree)` row while dpio keeps its `Spent`
/// row — its draw never refuses (ADR-0003 §7), the exemption this group proves — and the FDB
/// bracket is `Observed(fdbFree)` against a zero observed draw. The `poolFree` fold rides the
/// dpmcp key, which has no global row, while the MC-global bp row (`globalPoolFree`) is judged
/// on the shipped per-row global draw — dpbp plus dpdmux pending (`GLOBAL_ROWS = Set(Dpbp, Dpdmux)`,
/// V-DPDMUX-3 rev 1), so a global-drained verdict is derivable without over-counting (plan-rollback design D9; plan-rollback review M5; bead
/// dpaa2-controlplane-97v). Returns true iff the plan admits.
fn rust_admits(prev: &OrchestrationState) -> bool {
    let base = GrossDraw::from_pending(&prev.pending);
    let reclaimable: i64 = base
        .pool
        .iter()
        .filter(|(f, _)| **f != Family::Dpio)
        .map(|(_, n)| *n)
        .sum();
    // `from_pending` leaves a zero draw out; the census itself is total (checked in `replay`).
    let dpbp = base.pool.get(&Family::Dpbp).copied().unwrap_or(0);
    let dpio = base.pool.get(&Family::Dpio).copied().unwrap_or(0);
    // dpmcp stays out of the globals ledger for good (ADR-0011 listing lag), so the fold key
    // never collides with a joined global row; dpcon joined under bead dpaa2-controlplane-qry.
    let draw = GrossDraw {
        pool: BTreeMap::from([
            (Family::Dpmcp, reclaimable),
            (Family::Dpbp, dpbp),
            (Family::Dpio, dpio),
        ]),
        fdb: base.fdb,
        global: base.global,
    };
    let face = CapacityFace {
        pools: vec![
            PoolBudget {
                family: Family::Dpmcp,
                headroom: PoolHeadroom::Free(prev.pool_free),
            },
            PoolBudget {
                family: Family::Dpio,
                headroom: PoolHeadroom::Spent(dpio),
            },
        ],
        globals: vec![GlobalBudget {
            family: Family::Dpbp,
            free: prev.global_free,
        }],
        fdb: FdbBudget {
            bracket: Ceiling::Observed {
                n: prev.fdb_free,
                provenance: "V-DPSW-2".to_owned(),
            },
            draw: 0,
        },
    };
    admit(&face, &draw).is_ok()
}

/// The per-pair obligations: the dispatch agrees step by step with what the trace shows.
fn check_pair(file: &str, i: usize, prev: &OrchestrationState, cur: &OrchestrationState) {
    for (f, disp) in dispatch::TABLE {
        let name = f.variant_name();

        // A create or reconcile — a family reaching Converged — needs an Execute row.
        if matches!(prev.status[f], Status::Missing | Status::Drifted)
            && cur.status[f] == Status::Converged
        {
            assert!(
                matches!(disp, Disposition::Execute { .. }),
                "{file} step {i}: {name} reaches Converged but its dispatch row is {disp:?}, not Execute"
            );
        }

        // The typed Unimplemented refusal: newly refused with its plan drained to zero.
        if !prev.refused[f] && cur.refused[f] && prev.pending[f] > 0 && cur.pending[f] == 0 {
            assert!(
                matches!(disp, Disposition::Unimplemented { .. }),
                "{file} step {i}: {name} is refused with its plan drained but its dispatch row is {disp:?}, not Unimplemented"
            );
        }
    }

    // Re-derivation (orchestration-hardening design D2): on every verdict transition into a judged
    // verdict, rebuild the capacity face and gross draw from the prior census and assert the Rust
    // admission returns the frozen verdict — a re-frozen trace that smuggles a budget-law change
    // fails here, not only the structural obligations below.
    if cur.verdict != prev.verdict && cur.verdict != Verdict::Unjudged {
        let admitted = rust_admits(prev);
        assert_eq!(
            admitted,
            cur.verdict == Verdict::Admitted,
            "{file} step {i}: the Rust admission re-derived {} from the prior census \
             (pending={:?} poolFree={} fdbFree={} globalFree={}) but the frozen verdict is {:?}",
            if admitted {
                "Admitted"
            } else {
                "AdmissionRefused"
            },
            prev.pending,
            prev.pool_free,
            prev.fdb_free,
            prev.global_free,
            cur.verdict
        );
    }

    // The model judges the verdict only at `admit`, from Unjudged, and resets it only where a run
    // ends (`observe`, `applyRollback`, `applyAbort`), each emptying the journal. A held verdict can
    // stop re-deriving once the environment drains a budget mid-run, so it is re-judged on the
    // judging step only, and no other kind of step may change it (bead dpaa2-controlplane-dla.3).
    if cur.verdict != prev.verdict {
        if cur.verdict == Verdict::Unjudged {
            assert!(
                cur.journal.is_empty(),
                "{file} step {i}: the verdict resets but the journal is not emptied"
            );
        } else {
            assert_eq!(
                prev.verdict,
                Verdict::Unjudged,
                "{file} step {i}: the verdict changes between two judged values"
            );
            assert!(
                cur.journal == prev.journal
                    && cur.policy == prev.policy
                    && cur.residue == prev.residue
                    && !cur.reverted,
                "{file} step {i}: the judging step (`admit`) changes the run state"
            );
        }
    }
    check_run(file, i, prev, cur);

    // An admission refusal (the verdict turning AdmissionRefused): the refusal set is exactly the
    // drawing Execute families with pending, no Unimplemented family, and no plan is drained.
    if prev.verdict != Verdict::AdmissionRefused && cur.verdict == Verdict::AdmissionRefused {
        for (f, disp) in dispatch::TABLE {
            let name = f.variant_name();
            assert_eq!(
                cur.pending[f], prev.pending[f],
                "{file} step {i}: admission drained {name}'s plan (ADR-0023 design D8 is draw-not-dispatch)"
            );
            match disp {
                Disposition::Execute { .. } => {
                    if prev.pending[f] > 0 && !prev.refused[f] {
                        assert!(
                            cur.refused[f],
                            "{file} step {i}: admission refused but left drawing family {name} unrefused"
                        );
                    }
                }
                Disposition::Unimplemented { .. } => assert_eq!(
                    cur.refused[f], prev.refused[f],
                    "{file} step {i}: admission refused the Unimplemented family {name}"
                ),
            }
        }
    }
}

/// The engine record a journal entry stands for (bead dpaa2-controlplane-t799.7): synthetic ids,
/// one construct per family; the root placement is no container, the child placement dprc.2.
fn record_of(entry: OrchestrationEntry) -> ActuationRecord {
    let OrchestrationAction::DoCreate(f) = entry.action else {
        return ActuationRecord::SwitchPortConnected {
            ancestor: DprcId::ROOT,
            dpsw: ObjectRef::new(Family::Dpsw, 1),
            ifx: 0,
            peer: ObjectRef::new(Family::Dpmac, 1),
        };
    };
    let container = (entry.parent == Some(Container::Child)).then(|| DprcId::new(2));
    let object = ObjectRef::new(f, 1);
    match f {
        Family::Dprc => ActuationRecord::DprcCreated {
            dprc: DprcId::new(2),
        },
        Family::Dpni => ActuationRecord::DpniCreated {
            dpni: DpniId::new(1),
            container,
        },
        Family::Dpbp | Family::Dpio | Family::Dpcon | Family::Dpmcp => {
            ActuationRecord::PoolObjectCreated { object, container }
        }
        Family::Dpseci => ActuationRecord::DpseciCreated { object, container },
        Family::Dpsw => ActuationRecord::DpswCreated { object, container },
        Family::Dpdmux => ActuationRecord::DpdmuxCreated { object, container },
        other => panic!("the model journals no create of {}", other.variant_name()),
    }
}

/// Re-derives `applyRollback` from the state before it through the engine's reversal table
/// (ADR-0020 decisions 1-3; bead dpaa2-controlplane-t799.7): the reverse journal asks
/// [`reverse`] per entry. A reversible create is undone, returning the draw the Rust
/// [`GrossDraw`] prices for it (a dpio returns no pool unit, as the model's `poolFree` never
/// counts it); an irreversible one is residue and its object stands. The wire asks
/// [`switch_port_cleared_by_teardown`]. A create already gone refunds nothing, a refused undo
/// leaves its object standing, and a standing child resident keeps the dprc, in the model's
/// `undoOne` order (bead dpaa2-controlplane-t799.8.2).
fn rolled_back(prev: &OrchestrationState) -> OrchestrationState {
    let records: Vec<ActuationRecord> = prev.journal.iter().copied().map(record_of).collect();
    let mut journal = RunJournal::new();
    for record in &records {
        journal.append(*record, Vec::new());
    }
    let mut s = prev.clone();
    for (entry, record) in prev.journal.iter().zip(&records).rev() {
        match reverse(record) {
            Reversal::Irreversible { .. } => s.residue += 1,
            Reversal::Reversible {
                undo: UndoVerb::DisconnectSwitchPort { dpsw, .. },
                ..
            } => {
                if switch_port_cleared_by_teardown(&journal, &dpsw) {
                    s.port_wired = false;
                }
            }
            Reversal::Reversible { undo, .. } => {
                let OrchestrationAction::DoCreate(f) = entry.action else {
                    unreachable!("only a create reverses to a destroy")
                };
                let resident_stands = s.status.iter().any(|(c, st)| {
                    s.parent[c] == Container::Child
                        && matches!(st, Status::Converged | Status::Drifted)
                });
                if s.status[&f] == Status::Missing
                    || s.undo_refused.contains(&f)
                    || (matches!(undo, UndoVerb::DestroyDprc(_)) && resident_stands)
                {
                    continue;
                }
                let (pool, fdb, global) = priced(f);
                s.status.insert(f, Status::Missing);
                *s.pending.get_mut(&f).expect("every family pends") += 1;
                s.pool_free += pool;
                s.fdb_free += fdb;
                s.global_free += global;
            }
        }
    }
    s.journal.clear();
    s.verdict = Verdict::Unjudged;
    s.reverted = true;
    s.undo_refused.clear();
    s.last_attempt = Attempt::NoAttempt;
    s
}

/// The engine's pricing of one create of `f` ([`GrossDraw`]) on the rows the model carries: the
/// census pool (a dpio draws none, as the model's `poolFree` never counts it), the FDB bracket,
/// and the MC-global bp row.
fn priced(f: Family) -> (i64, i64, i64) {
    let draw = GrossDraw::from_pending(&BTreeMap::from([(f, 1)]));
    let pool = if f == Family::Dpio {
        0
    } else {
        draw.pool.values().sum()
    };
    let global = draw.global.get(&Family::Dpbp).copied().unwrap_or(0);
    (pool, draw.fdb, global)
}

/// Re-derives one claimed blocker of an announced pass with a Rust-side judgment on the state
/// that announces it (bead dpaa2-controlplane-t799.8.2). Only the claims the frozen runs make
/// have a judgment; any other claim fails by name.
fn judge(file: &str, i: usize, s: &OrchestrationState, pass: Pass, blocker: Blocker) {
    match (pass, blocker) {
        (Pass::Create(_), Blocker::NotAdmitted) => assert!(
            !rust_admits(s),
            "{file} state {i}: the announced create stands on a refusal the Rust admission does not re-derive"
        ),
        // The refusal set `check_pair` derives: the drawing Execute families with pending.
        (Pass::Create(f), Blocker::FamilyRefused) => assert!(
            !rust_admits(s)
                && matches!(row_for(f), Some(Disposition::Execute { .. }))
                && s.pending[&f] > 0
                && s.refused[&f],
            "{file} state {i}: the Rust admission refusal does not name the announced {}",
            f.variant_name()
        ),
        (Pass::Create(f), Blocker::BudgetShort) => {
            let (pool, fdb, global) = priced(f);
            assert!(
                pool > s.pool_free || fdb > s.fdb_free || global > s.global_free,
                "{file} state {i}: the engine prices one {} create at pool={pool} fdb={fdb} \
                 global={global}, which the free rows cover (poolFree={} fdbFree={} globalFree={})",
                f.variant_name(),
                s.pool_free,
                s.fdb_free,
                s.global_free
            );
        }
        // A spent Unimplemented row: its refusal is recorded and nothing pends.
        (Pass::Refuse(f), Blocker::NothingPending | Blocker::FamilyRefused) => assert!(
            matches!(row_for(f), Some(Disposition::Unimplemented { .. }))
                && s.refused[&f]
                && s.pending[&f] == 0,
            "{file} state {i}: the announced refusal of {} is not a spent Unimplemented row",
            f.variant_name()
        ),
        (pass, blocker) => panic!(
            "{file} state {i}: the replay has no Rust judgment for the claimed blocker {blocker:?} of {pass:?}"
        ),
    }
}

/// A rollback or an abort answers a mid-run overcommit (plan-rollback design D1): the state before
/// it announces a create blocked by its budget alone, and the engine's pricing re-derives the
/// shortfall (bead dpaa2-controlplane-t799.8.2).
fn check_overcommit_announced(file: &str, i: usize, prev: &OrchestrationState) {
    let Attempt::PassAttempt {
        pass: pass @ Pass::Create(_),
        because,
    } = &prev.last_attempt
    else {
        panic!("{file} step {i}: a rollback or abort with no announced create before it");
    };
    assert_eq!(
        because,
        &BTreeSet::from([Blocker::BudgetShort]),
        "{file} step {i}: the create announced before a rollback or abort is not blocked by its budget alone"
    );
    judge(file, i - 1, prev, *pass, Blocker::BudgetShort);
}

/// The rollback and abort dispositions (plan-rollback design D6/D8; bead
/// dpaa2-controlplane-t799.8.2), each re-derived from the state before it; true iff the step is one.
fn ends_by_disposition(
    file: &str,
    i: usize,
    prev: &OrchestrationState,
    cur: &OrchestrationState,
) -> bool {
    // `doRollback` fires only under the rollback policy, on an admitted run (`anyOvercommit`).
    if !prev.reverted && cur.reverted {
        assert_eq!(
            prev.policy,
            FailurePolicy::Rollback,
            "{file} step {i}: a rollback under {:?}",
            prev.policy
        );
        assert_eq!(
            prev.verdict,
            Verdict::Admitted,
            "{file} step {i}: a rollback of an unadmitted run"
        );
        check_overcommit_announced(file, i, prev);
        assert_eq!(
            cur,
            &rolled_back(prev),
            "{file} step {i}: the rollback re-derived from the state before it and its journal disagrees"
        );
        return true;
    }

    // Any other step after an announce is `applyAbort`: the executed prefix stands.
    if matches!(prev.last_attempt, Attempt::PassAttempt { .. }) {
        assert_eq!(
            prev.policy,
            FailurePolicy::Abort,
            "{file} step {i}: the step after an announce is neither a rollback nor an abort"
        );
        check_overcommit_announced(file, i, prev);
        let aborted = OrchestrationState {
            journal: Vec::new(),
            verdict: Verdict::Unjudged,
            reverted: false,
            undo_refused: BTreeSet::new(),
            last_attempt: Attempt::NoAttempt,
            ..prev.clone()
        };
        assert_eq!(
            cur, &aborted,
            "{file} step {i}: the abort re-derived from the state before it disagrees"
        );
        return true;
    }
    false
}

/// The run state per pair (plan-rollback design D5/D6/D8; bead dpaa2-controlplane-dla.3): the
/// journal, policy, residue and revert flag move only as the model's actions move them.
fn check_run(file: &str, i: usize, prev: &OrchestrationState, cur: &OrchestrationState) {
    let steps: Vec<ProjectedStep> = cur
        .journal
        .iter()
        .enumerate()
        .map(|(index, entry)| ProjectedStep {
            index,
            action: entry.action,
        })
        .collect();
    if let Err(r) = check(&steps) {
        panic!("{file} step {i}: the Rust step relation refuses the journal: {r}");
    }

    if ends_by_disposition(file, i, prev, cur) {
        return;
    }

    // `envRefuseUndo` grows `undoRefused` by one family the journal created and changes nothing else.
    if cur.undo_refused != prev.undo_refused {
        let grown: Vec<&Family> = cur.undo_refused.difference(&prev.undo_refused).collect();
        assert!(
            prev.undo_refused.is_subset(&cur.undo_refused)
                && grown.len() == 1
                && prev
                    .journal
                    .iter()
                    .any(|e| e.action == OrchestrationAction::DoCreate(*grown[0]))
                && cur
                    == &OrchestrationState {
                        undo_refused: cur.undo_refused.clone(),
                        ..prev.clone()
                    },
            "{file} step {i}: `undoRefused` changes outside `envRefuseUndo`, a rollback or an abort"
        );
    }

    check_parent(file, i, prev, cur);

    // `applyCreate` and `applyWire` append exactly their entry, a create with the placement it
    // was created at; a run end empties the journal.
    let mut executed: Vec<OrchestrationEntry> = prev
        .status
        .iter()
        .filter(|(f, s)| **s == Status::Missing && cur.status[*f] == Status::Converged)
        .map(|(f, _)| OrchestrationEntry {
            action: OrchestrationAction::DoCreate(*f),
            parent: Some(prev.parent[f]),
        })
        .collect();
    if !prev.port_wired && cur.port_wired {
        executed.push(OrchestrationEntry {
            action: OrchestrationAction::DoWire,
            parent: None,
        });
    }
    if cur.journal.is_empty() && executed.is_empty() {
        if !prev.journal.is_empty() {
            // A run end without a revert or an announce is `observe`: the census stands.
            let stands = OrchestrationState {
                journal: Vec::new(),
                verdict: Verdict::Unjudged,
                census_occ: cur.census_occ,
                ..prev.clone()
            };
            assert_eq!(
                cur, &stands,
                "{file} step {i}: a run end without `reverted` changes the census"
            );
        }
    } else {
        let mut appended = prev.journal.clone();
        appended.extend(executed);
        assert_eq!(
            cur.journal, appended,
            "{file} step {i}: the journal does not append exactly the executed create or wire"
        );
    }

    assert_eq!(
        cur.residue, prev.residue,
        "{file} step {i}: residue changes only on a rollback step (`undoOne`)"
    );
    // `observe` and `admit` clear the flag and keep the journal and policy.
    if prev.reverted && !cur.reverted {
        assert!(
            cur.journal == prev.journal && cur.policy == prev.policy,
            "{file} step {i}: `reverted` clears outside observe or admit"
        );
    }
    // `setPolicy` is the only policy change, at the loop boundary before admission.
    if cur.policy != prev.policy {
        assert!(
            prev.verdict == Verdict::Unjudged
                && cur.verdict == Verdict::Unjudged
                && cur.journal == prev.journal,
            "{file} step {i}: the policy changes outside `setPolicy`"
        );
    }
}

/// `setParent` moves a missing `PLAN_PLACED` family's parent at the loop boundary and nothing else
/// (bead dpaa2-controlplane-t799.7).
fn check_parent(file: &str, i: usize, prev: &OrchestrationState, cur: &OrchestrationState) {
    if cur.parent != prev.parent {
        for (f, parent) in &cur.parent {
            if *parent != prev.parent[f] {
                assert!(
                    prev.status[f] == Status::Missing && PLAN_PLACED.contains(f),
                    "{file} step {i}: the parent of {} changes outside `setParent`",
                    f.variant_name()
                );
            }
        }
        let moved = OrchestrationState {
            parent: cur.parent.clone(),
            ..prev.clone()
        };
        assert!(
            prev.verdict == Verdict::Unjudged && cur == &moved,
            "{file} step {i}: the parent changes outside `setParent`"
        );
    }
}

/// A refused step (beads dpaa2-controlplane-dla.3, dpaa2-controlplane-t799.8.2): the state before
/// it announces the pass the model attempted, and each claimed blocker is re-derived on it.
fn check_refused(file: &str, i: usize, before: &OrchestrationState) {
    let Attempt::PassAttempt { pass, because } = &before.last_attempt else {
        panic!("{file}: the refused step after state {i} has no announced attempt before it");
    };
    for blocker in because {
        judge(file, i, before, *pass, *blocker);
    }
}

/// An announce (bead dpaa2-controlplane-t799.8.2) claims at least one blocker, changes nothing but
/// `lastAttempt`, and is followed by the terminal refused step or by a rollback or an abort, which
/// `check_run` checks.
fn check_announce(file: &str, i: usize, states: &[OrchestrationState], refused: &[usize]) {
    let s = &states[i];
    let Attempt::PassAttempt { because, .. } = &s.last_attempt else {
        return;
    };
    assert!(
        !because.is_empty(),
        "{file} state {i}: an announce claims no blocker"
    );
    assert!(
        i > 0
            && s == &OrchestrationState {
                last_attempt: s.last_attempt.clone(),
                ..states[i - 1].clone()
            },
        "{file} state {i}: an announce changes more than `lastAttempt`"
    );
    if refused.contains(&i) {
        assert_eq!(
            i,
            states.len() - 1,
            "{file} state {i}: a refused step is not terminal"
        );
    } else {
        assert!(
            i + 1 < states.len(),
            "{file} state {i}: an announce is followed by no refused step, rollback or abort"
        );
    }
}

/// Replays one frozen trace: init, the dpmac exemption, every pair, every refused step.
fn replay(file: &str, face: &str, json: &str) {
    let (states, refused) =
        parse_orchestration_trace(json).unwrap_or_else(|e| panic!("{file}: {e}"));
    assert!(
        states.len() >= 2,
        "{file} ({face}): a directed run has at least two populated states"
    );

    // The run starts at init: unjudged, nothing wired, no family refused.
    let init = &states[0];
    assert_eq!(
        init.verdict,
        Verdict::Unjudged,
        "{file} ({face}): init is Unjudged"
    );
    assert!(
        !init.port_wired,
        "{file} ({face}): init leaves the port unwired"
    );
    // `init` (`pipeline.qnt`): an empty journal under the default policy, no residue, no revert.
    assert!(
        init.journal.is_empty() && init.residue == 0 && !init.reverted,
        "{file} ({face}): init carries run state"
    );
    assert_eq!(
        init.policy,
        FailurePolicy::default(),
        "{file} ({face}): init policy is not the Rust default"
    );
    // The model's family maps are total over its `TABLE`: an absent family is an error, never
    // a zero (bead dpaa2-controlplane-dla.3).
    let fams: BTreeSet<Family> = parse_model_table(&pipeline_qnt())
        .unwrap_or_else(|e| panic!("pipeline.qnt: {e}"))
        .into_iter()
        .map(|(f, _)| f)
        .collect();
    for (i, s) in states.iter().enumerate() {
        for (var, keys) in [
            ("status", s.status.keys().copied().collect::<BTreeSet<_>>()),
            ("pending", s.pending.keys().copied().collect()),
            ("refused", s.refused.keys().copied().collect()),
            ("parent", s.parent.keys().copied().collect()),
        ] {
            assert_eq!(
                keys, fams,
                "{file} ({face}) state {i}: `{var}` is not keyed by exactly the model TABLE families"
            );
        }
    }
    for (f, _) in dispatch::TABLE {
        assert!(
            !init.refused[f],
            "{file} ({face}): init refuses {}",
            f.variant_name()
        );
    }

    // Any trace family with no dispatch row is exactly dpmac (ADR-0023 design D10/D11).
    let seen: BTreeSet<Family> = states
        .iter()
        .flat_map(|s| s.status.keys().copied())
        .collect();
    for f in seen {
        if row_for(f).is_none() {
            assert_eq!(
                f,
                Family::Dpmac,
                "{file} ({face}): trace family {} has no dispatch row and is not the dpmac exemption",
                f.variant_name()
            );
        }
    }

    for (i, pair) in states.windows(2).enumerate() {
        check_pair(file, i + 1, &pair[0], &pair[1]);
    }
    for i in 0..states.len() {
        check_announce(file, i, &states, &refused);
    }
    for i in refused {
        check_refused(file, i, &states[i]);
    }
}

#[test]
fn orchestration_traces_replay_green() {
    for (file, face) in TRACES {
        replay(file, face, &load(file));
    }
}

/// The registry twin is green on the real model and the real dispatch table — the dispatch's row
/// set reconciles with `pipeline.qnt`'s `TABLE`, dpmac the one sanctioned asymmetry
/// (resource-aware-orchestration task 3.2; ADR-0023 design D10/D11).
#[test]
fn row_set_twin_agrees_with_the_model() {
    let out = row_set_findings(&pipeline_qnt(), dpaa2_api::plan::dispatch::TABLE);
    assert!(out.is_empty(), "the row-set twin found drift: {out:?}");
}

/// The committed trace set is exactly `TRACES` — a dropped or unlisted trace fails CI rather than
/// silently shrinking coverage (the `dpsw_replay.rs` discipline).
#[test]
fn every_committed_trace_is_listed() {
    let dir = format!(
        "{}/../../models/traces/orchestration",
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

/// A minimal prior census for the [`rust_admits`] cases: only the budget fields are read.
fn census(pending: &[(Family, i64)], pool_free: i64, global_free: i64) -> OrchestrationState {
    OrchestrationState {
        status: BTreeMap::new(),
        pending: pending.iter().copied().collect(),
        refused: BTreeMap::new(),
        verdict: Verdict::Unjudged,
        occ: Occupancy::Free,
        census_occ: Occupancy::Free,
        port_wired: false,
        pool_free,
        fdb_free: 0,
        global_free,
        journal: Vec::new(),
        policy: FailurePolicy::Rollback,
        residue: 0,
        reverted: false,
        parent: BTreeMap::new(),
        undo_refused: BTreeSet::new(),
        last_attempt: Attempt::NoAttempt,
    }
}

/// Plan-rollback review M5 (bead dpaa2-controlplane-97v): the global bp row prices bp's own
/// pending only, so partial global headroom admits a census-fitting draw.
#[test]
fn global_row_prices_only_bp_pending() {
    let prev = census(
        &[(Family::Dpbp, 1), (Family::Dpcon, 1), (Family::Dpmcp, 1)],
        4,
        2,
    );
    assert!(rust_admits(&prev));
}

/// The negative twin: bp's own pending still refuses on a drained global row.
#[test]
fn drained_global_row_refuses_bp_pending() {
    let prev = census(&[(Family::Dpbp, 1)], 4, 0);
    assert!(!rust_admits(&prev));
}

/// A state holding variables but no `status` fails the decode by name; the value-less
/// `.fail()` state is still dropped (bead dpaa2-controlplane-dla.3).
#[test]
fn renamed_status_fails_decode() {
    let json = load("unimplementedRefusesTest");
    let mut root: serde_json::Value = serde_json::from_str(&json).unwrap();
    let frozen = root["states"].as_array().unwrap().len();
    let state = root["states"][0].as_object_mut().unwrap();
    let v = state.remove("status").unwrap();
    state.insert("statusRenamed".to_owned(), v);
    let err =
        parse_orchestration_trace(&root.to_string()).expect_err("a renamed variable must fail");
    assert!(err.contains("`status`"), "{err}");
    let (states, refused) = parse_orchestration_trace(&json).unwrap();
    assert_eq!(
        states.len(),
        frozen - 1,
        "only the `.fail()` state is dropped"
    );
    assert_eq!(
        refused,
        [states.len() - 1],
        "the `.fail()` step stays named"
    );
}

/// A frozen trace with one value changed in memory (bead dpaa2-controlplane-dla.3).
fn perturbed(file: &str, edit: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut root: serde_json::Value = serde_json::from_str(&load(file)).unwrap();
    edit(&mut root["states"]);
    root.to_string()
}

/// The index of the frozen state that announces a pass (bead dpaa2-controlplane-t799.8.2).
fn announce_at(states: &serde_json::Value) -> usize {
    states
        .as_array()
        .unwrap()
        .iter()
        .position(|s| s["lastAttempt"]["tag"] == "PassAttempt")
        .expect("the run announces a pass")
}

/// The index of the frozen rollback step, the first state with `reverted` raised.
fn rollback_at(states: &serde_json::Value) -> usize {
    states
        .as_array()
        .unwrap()
        .iter()
        .position(|s| s["reverted"] == true)
        .expect("the run rolls back")
}

#[test]
#[should_panic(expected = "the journal does not append exactly the executed create or wire")]
fn removed_journal_entry_fails_replay() {
    let json = perturbed("overcommitRollbackTest", |s| {
        s[10]["journal"].as_array_mut().unwrap().remove(1);
    });
    replay("overcommitRollbackTest", "perturbed", &json);
}

/// A rollback step without its revert flag reads as an abort, which the rollback policy forbids.
#[test]
#[should_panic(expected = "the step after an announce is neither a rollback nor an abort")]
fn flipped_reverted_fails_replay() {
    let json = perturbed("overcommitRollbackTest", |s| {
        let at = rollback_at(s);
        s[at]["reverted"] = false.into();
    });
    replay("overcommitRollbackTest", "perturbed", &json);
}

#[test]
#[should_panic(expected = "residue changes only on a rollback step")]
fn changed_residue_fails_replay() {
    let json = perturbed("overcommitRollbackTest", |s| {
        let at = rollback_at(s) + 1;
        s[at]["residue"] = serde_json::json!({ "#bigint": "2" });
    });
    replay("overcommitRollbackTest", "perturbed", &json);
}

#[test]
#[should_panic(
    expected = "the rollback re-derived from the state before it and its journal disagrees"
)]
fn changed_rollback_census_fails_replay() {
    let json = perturbed("overcommitRollbackTest", |s| {
        let at = rollback_at(s);
        s[at]["fdbFree"] = serde_json::json!({ "#bigint": "1" });
    });
    replay("overcommitRollbackTest", "perturbed", &json);
}

#[test]
fn unknown_policy_tag_fails_decode() {
    let json = perturbed("overcommitRollbackTest", |s| {
        s[0]["policy"]["tag"] = "Continue".into();
    });
    let err = parse_orchestration_trace(&json).expect_err("an unknown policy must fail");
    assert!(
        err.contains("unknown FailurePolicy tag `Continue`"),
        "{err}"
    );
}

#[test]
#[should_panic(expected = "the verdict resets but the journal is not emptied")]
fn verdict_change_on_a_create_step_fails_replay() {
    let json = perturbed("overcommitRollbackTest", |s| {
        s[4]["verdict"]["tag"] = "Unjudged".into();
    });
    replay("overcommitRollbackTest", "perturbed", &json);
}

#[test]
#[should_panic(expected = "`pending` is not keyed by exactly the model TABLE families")]
fn absent_pending_family_fails_replay() {
    let json = perturbed("convergeTest", |s| {
        let map = s[2]["pending"]["#map"].as_array_mut().unwrap();
        map.retain(|e| e[0]["tag"] != "Dpbp");
    });
    replay("convergeTest", "perturbed", &json);
}

/// The judged census and its announce gain the eaten pool headroom back, so the Rust admission
/// admits the plan the announce claims is refused.
#[test]
#[should_panic(expected = "stands on a refusal the Rust admission does not re-derive")]
fn refused_step_on_an_admitting_census_fails_replay() {
    let json = perturbed("admissionRefusesTest", |s| {
        let at = announce_at(s);
        for state in [at - 1, at] {
            s[state]["poolFree"] = serde_json::json!({ "#bigint": "4" });
        }
    });
    replay("admissionRefusesTest", "perturbed", &json);
}

/// Bead dpaa2-controlplane-t799.7: the run places dpbp in the child instead (every `parent` from
/// the `setParent` step on, and the journaled create), so the engine's table destroys it and the
/// frozen root residue no longer re-derives.
#[test]
#[should_panic(
    expected = "the rollback re-derived from the state before it and its journal disagrees"
)]
fn flipped_journal_placement_fails_replay() {
    let json = perturbed("rootPoolResidueRollbackTest", |s| {
        for (i, state) in s.as_array_mut().unwrap().iter_mut().enumerate() {
            if i >= 1 {
                for pair in state["parent"]["#map"].as_array_mut().unwrap() {
                    if pair[0]["tag"] == "Dpbp" {
                        pair[1]["tag"] = "Child".into();
                    }
                }
            }
            if state["journal"].as_array().is_some_and(|j| j.len() > 2) {
                state["journal"][2]["value"]["parent"]["tag"] = "Child".into();
            }
        }
    });
    replay("rootPoolResidueRollbackTest", "perturbed", &json);
}

/// Bead dpaa2-controlplane-t799.7: the edge on an earlier dpsw has no undo verb, so a rollback
/// that clears it does not re-derive.
#[test]
#[should_panic(
    expected = "the rollback re-derived from the state before it and its journal disagrees"
)]
fn cleared_earlier_switch_wire_fails_replay() {
    let json = perturbed("earlierSwitchWireRollbackTest", |s| {
        let at = rollback_at(s);
        s[at]["portWired"] = false.into();
    });
    replay("earlierSwitchWireRollbackTest", "perturbed", &json);
}

/// The announced create of the refused step names dpseci, whose Unimplemented row the Rust
/// admission refusal never names (bead dpaa2-controlplane-t799.8.2).
#[test]
#[should_panic(expected = "the Rust admission refusal does not name the announced Dpseci")]
fn announced_family_outside_the_refusal_fails_replay() {
    let json = perturbed("admissionRefusesTest", |s| {
        let at = announce_at(s);
        s[at]["lastAttempt"]["value"]["pass"]["value"]["tag"] = "Dpseci".into();
    });
    replay("admissionRefusesTest", "perturbed", &json);
}

/// The overcommit announce names dpcon, whose create the free pool row covers, so the engine's
/// pricing does not re-derive the claimed shortfall (bead dpaa2-controlplane-t799.8.2).
#[test]
#[should_panic(expected = "which the free rows cover")]
fn budget_short_claimed_on_a_covered_create_fails_replay() {
    let json = perturbed("overcommitRollbackTest", |s| {
        let at = announce_at(s);
        s[at]["lastAttempt"]["value"]["pass"]["value"]["tag"] = "Dpcon".into();
    });
    replay("overcommitRollbackTest", "perturbed", &json);
}

/// A rollback with no announce before it fails (bead dpaa2-controlplane-t799.8.2).
#[test]
#[should_panic(expected = "a rollback or abort with no announced create before it")]
fn rollback_without_an_announce_fails_replay() {
    let json = perturbed("overcommitRollbackTest", |s| {
        let at = announce_at(s);
        s[at]["lastAttempt"] = serde_json::json!({ "tag": "NoAttempt", "value": { "#tup": [] } });
    });
    replay("overcommitRollbackTest", "perturbed", &json);
}

/// No undo is refused anywhere before the rollback, so the re-derived rollback destroys the dpbp
/// and its dprc, which the frozen state keeps (bead dpaa2-controlplane-t799.8.2).
#[test]
#[should_panic(
    expected = "the rollback re-derived from the state before it and its journal disagrees"
)]
fn emptied_undo_refused_fails_replay() {
    let json = perturbed("refusedUndoStrandsContainerTest", |s| {
        let at = rollback_at(s);
        for state in &mut s.as_array_mut().unwrap()[..at] {
            state["undoRefused"] = serde_json::json!({ "#set": [] });
        }
    });
    replay("refusedUndoStrandsContainerTest", "perturbed", &json);
}

/// The pruned dpbp reads Converged up to the rollback, so the re-derived rollback destroys and
/// refunds it, which the frozen state does not (bead dpaa2-controlplane-t799.8.2).
#[test]
#[should_panic(
    expected = "the rollback re-derived from the state before it and its journal disagrees"
)]
fn pruned_create_read_as_standing_fails_replay() {
    let json = perturbed("prunedCreateNotRefundedTest", |s| {
        let at = rollback_at(s);
        for state in &mut s.as_array_mut().unwrap()[..at] {
            let created = state["journal"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["value"]["family"]["tag"] == "Dpbp");
            for pair in state["status"]["#map"].as_array_mut().unwrap() {
                if created && pair[0]["tag"] == "Dpbp" && pair[1]["tag"] == "Missing" {
                    pair[1]["tag"] = "Converged".into();
                }
            }
        }
    });
    replay("prunedCreateNotRefundedTest", "perturbed", &json);
}

/// A claimed blocker the replay has no Rust judgment for fails by name (bead
/// dpaa2-controlplane-t799.8.2).
#[test]
#[should_panic(expected = "no Rust judgment for the claimed blocker ContainerNotReady")]
fn unjudged_blocker_fails_replay() {
    let json = perturbed("admissionRefusesTest", |s| {
        let at = announce_at(s);
        s[at]["lastAttempt"]["value"]["because"]["#set"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({ "tag": "ContainerNotReady", "value": { "#tup": [] } }));
    });
    replay("admissionRefusesTest", "perturbed", &json);
}

/// A state lacking `lastAttempt` or `undoRefused`, or claiming an unknown blocker, fails the
/// decode by name (bead dpaa2-controlplane-t799.8.2).
#[test]
fn announce_variables_decode_strictly() {
    for var in ["lastAttempt", "undoRefused"] {
        let json = perturbed("overcommitRollbackTest", |s| {
            let state = s[0].as_object_mut().unwrap();
            let v = state.remove(var).unwrap();
            state.insert(format!("{var}Renamed"), v);
        });
        let err = parse_orchestration_trace(&json).expect_err("a renamed variable must fail");
        assert!(err.contains(&format!("`{var}`")), "{err}");
    }
    let json = perturbed("overcommitRollbackTest", |s| {
        let at = announce_at(s);
        s[at]["lastAttempt"]["value"]["because"]["#set"][0]["tag"] = "Bogus".into();
    });
    let err = parse_orchestration_trace(&json).expect_err("an unknown blocker must fail");
    assert!(err.contains("unknown Blocker tag `Bogus`"), "{err}");
}
