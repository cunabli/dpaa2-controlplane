//! The orchestration step relation over a lifted journal (trace-consolidation task 3.2, design
//! D5/D6; ADR-0025 §2): the second machine, `models/orchestration/pipeline.qnt`, beside the
//! lifecycle machine of [`crate::intent::conformance`]. Each step's admission verdict is
//! re-derived from `createGuardsOn`/`wireEnabledOn` against the journal fold, never read from
//! the trace (process rule 6).
//!
//! The lift is the model's own journal projection (`pipeline.qnt:83` `JEntry`): only
//! `applyCreate` and `applyWire` append, so every create record lifts to `doCreate(f)` and a
//! switch-port edge to `doWire`. Plain edges and binds are projected out by the model; they are
//! carried as typed skips, never dropped silently (trace-consolidation design D7). The census projection emits no
//! verbs, so a step carries none (the verb leg is lifecycle-only).
//!
//! The journal witnesses only the disposition table and the run's own wires. Admission leaves
//! no journaled artifact, and status, pending, refusals, budgets, and occupancy are never
//! journaled, so their conjuncts are honest-unknown (trace-consolidation design, Risks:
//! under-determined fields compare as honest-unknown, never defaulted). The fold covers one run
//! with no rollback inside it: a rollback ends the run (`pipeline.qnt:464` `undoOne`). A step
//! refuses iff some conjunct is false; it admits with its unknown conjuncts named.

use std::collections::BTreeSet;
use std::fmt;

use dpaa2_api::plan::dispatch::{self, Disposition, DrawKind};
use dpaa2_api::plan::rollback::{ActuationRecord, RunJournal};

use crate::board::adapter::Family;

/// `CHILD_HOMED` (`pipeline.qnt:111`): the families whose create waits on the container dprc.
/// The one Rust copy, checked against the model text (bead dpaa2-controlplane-dla.3).
pub const CHILD_HOMED: [Family; 5] = [
    Family::Dpni,
    Family::Dpbp,
    Family::Dpio,
    Family::Dpcon,
    Family::Dpmcp,
];

/// `GLOBAL_ROWS` (`pipeline.qnt:174`): the families whose create draws the MC-global bp row.
/// Checked against the model text (bead dpaa2-controlplane-dla.3).
const GLOBAL_ROWS: [Family; 2] = [Family::Dpbp, Family::Dpdmux];

/// An orchestration action the journal projection reaches (`pipeline.qnt:521` `doCreate`,
/// `pipeline.qnt:525` `doWire`). It carries no verbs: the census projection emits none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrchestrationAction {
    /// `doCreate(f)`, the step that appends `JCreate(f)` (`pipeline.qnt:408` `applyCreate`).
    DoCreate(Family),
    /// `doWire`, the step that appends `JWire` (`pipeline.qnt:446` `applyWire`).
    DoWire,
}

/// One lifted step: its journal position and the action it projects to (`pipeline.qnt:83`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectedStep {
    /// The record's position in the journal.
    pub index: usize,
    /// The projected action.
    pub action: OrchestrationAction,
}

/// A journal record the model's projection leaves out (`pipeline.qnt:80-83`): a plain edge or
/// a bind, which `JEntry` does not journal. Faithful, not lossy (trace-consolidation design D7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectedOut {
    /// The record's position in the journal.
    pub index: usize,
    /// The skipped record.
    pub record: ActuationRecord,
}

/// The journal under the orchestration projection: the lifted steps and the skipped records,
/// each in journal order (ADR-0025 §1; trace-consolidation design D7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Projection {
    /// The records that lift to an orchestration action.
    pub steps: Vec<ProjectedStep>,
    /// The records the model projects out.
    pub skipped: Vec<ProjectedOut>,
}

/// Lifts `journal` through the model's journal projection (`pipeline.qnt:83` `JEntry`; ADR-0025
/// §1). Every record lands in one of the two lists, so the lift is total.
#[must_use]
pub fn lift(journal: &RunJournal) -> Projection {
    let mut out = Projection {
        steps: Vec::new(),
        skipped: Vec::new(),
    };
    for (index, record) in journal.iter().enumerate() {
        let action = match *record {
            ActuationRecord::DpniCreated { .. } => OrchestrationAction::DoCreate(Family::Dpni),
            ActuationRecord::DprcCreated { .. } => OrchestrationAction::DoCreate(Family::Dprc),
            ActuationRecord::PoolObjectCreated { object, .. }
            | ActuationRecord::DpseciCreated { object, .. }
            | ActuationRecord::DpswCreated { object, .. }
            | ActuationRecord::DpdmuxCreated { object, .. } => {
                OrchestrationAction::DoCreate(object.family())
            }
            ActuationRecord::SwitchPortConnected { .. } => OrchestrationAction::DoWire,
            ActuationRecord::Connected { .. }
            | ActuationRecord::DpniBound { .. }
            | ActuationRecord::DprcBound { .. } => {
                out.skipped.push(ProjectedOut {
                    index,
                    record: *record,
                });
                continue;
            }
        };
        out.steps.push(ProjectedStep { index, action });
    }
    out
}

/// A guard conjunct the journal never witnesses, admitted as honest-unknown
/// (trace-consolidation design, Risks; ADR-0025 §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum UnknownConjunct {
    /// `verdict == Admitted` (`pipeline.qnt:241`, `pipeline.qnt:295`): admission is pure.
    Verdict,
    /// `status.get(f) == Missing` on a create, `status.get(Dpsw) == Converged` on the wire.
    Status(Family),
    /// `pending.get(f) > 0` (`createGuardsOn`).
    Pending(Family),
    /// `not(refused.get(f))` (`createGuardsOn`).
    Refused(Family),
    /// `companionsReady` (`pipeline.qnt:197`): the dpni waits on its dpbp converging.
    Companion,
    /// `containmentReady` (`pipeline.qnt:203`): a child-homed family waits on its dprc.
    Containment,
    /// `poolFree > 0` (`pipeline.qnt:179` `budgetOkOn`, `PoolDraw`).
    PoolBudget,
    /// `fdbFree > 0` (`budgetOkOn`, `FdbDraw`).
    FdbBudget,
    /// `drawsGlobal(f) implies globalPoolFree > 0` (`budgetOkOn`).
    GlobalBudget,
    /// `noUnimplementedPendingOn` (`pipeline.qnt:238`).
    UnimplementedPending,
    /// `not(portWired)` (`wireEnabledOn`) before the run journals a wire: a prior run may have
    /// wired the port.
    PortWired,
    /// `occ == Free` (`wireEnabledOn`): the live dpmac occupancy is never journaled.
    Occupancy,
}

impl fmt::Display for UnknownConjunct {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Verdict => write!(f, "admission verdict"),
            Self::Status(fam) => write!(f, "{} status", fam.as_str()),
            Self::Pending(fam) => write!(f, "{} pending plan entries", fam.as_str()),
            Self::Refused(fam) => write!(f, "{} refusal record", fam.as_str()),
            Self::Companion => write!(f, "dpbp companion converged"),
            Self::Containment => write!(f, "container dprc converged"),
            Self::PoolBudget => write!(f, "container pool budget"),
            Self::FdbBudget => write!(f, "dpsw FDB budget"),
            Self::GlobalBudget => write!(f, "MC-global bp budget"),
            Self::UnimplementedPending => write!(f, "no Unimplemented family pending"),
            Self::PortWired => write!(f, "switch port unwired"),
            Self::Occupancy => write!(f, "dpmac occupancy free"),
        }
    }
}

/// Why the step relation refuses a step: the false guard conjunct (trace-consolidation design
/// D6; ADR-0025 §2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefusalReason {
    /// The family has no `TABLE` row (`pipeline.qnt:94`), so `doCreate(f)` is never enabled.
    NoTableRow(Family),
    /// `isCreate(f)` (`pipeline.qnt:162`) is false: the row is `Unimplemented(trigger)`.
    Unimplemented {
        /// The created family.
        fam: Family,
        /// The row's retirement trigger.
        trigger: &'static str,
    },
    /// `isCreate(f)` is false: the row is `Execute(NoCreate)`.
    NoCreate(Family),
    /// `not(portWired)` (`wireEnabledOn`): the run already journaled a wire.
    PortWired,
}

impl fmt::Display for RefusalReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoTableRow(fam) => write!(f, "{} has no TABLE row", fam.as_str()),
            Self::Unimplemented { fam, trigger } => {
                write!(f, "{} is Unimplemented ({trigger})", fam.as_str())
            }
            Self::NoCreate(fam) => write!(f, "{} has no runtime create", fam.as_str()),
            Self::PortWired => write!(f, "the switch port is already wired this run"),
        }
    }
}

/// One admitted step: enabled against the journal fold, with the conjuncts the journal left
/// unknown (ADR-0025 §2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepVerdict {
    /// The step's position in the journal.
    pub index: usize,
    /// The admitted action.
    pub action: OrchestrationAction,
    /// The honest-unknown conjuncts, in guard order.
    pub unknowns: Vec<UnknownConjunct>,
}

/// The admitted whole-trace verdict: every step admitted (trace-consolidation design D6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admission {
    /// One verdict per step, in order.
    pub steps: Vec<StepVerdict>,
}

impl Admission {
    /// The union of every step's honest-unknown conjuncts.
    #[must_use]
    pub fn unknowns(&self) -> BTreeSet<UnknownConjunct> {
        self.steps
            .iter()
            .flat_map(|s| s.unknowns.iter().copied())
            .collect()
    }
}

/// The refused verdict: the refusing step, its action, the false conjunct, and the steps
/// admitted before it (trace-consolidation design D6; ADR-0025 §3 disposes of it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The admitted prefix.
    pub admitted: Vec<StepVerdict>,
    /// The refusing step's position in the journal.
    pub index: usize,
    /// The refused action.
    pub action: OrchestrationAction,
    /// The false conjunct.
    pub reason: RefusalReason,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "step {} ({:?}) refused: {}",
            self.index, self.action, self.reason
        )
    }
}

/// Re-runs the orchestration step relation over `steps`, folding the run's wires
/// (`pipeline.qnt:241` `createGuardsOn`, `pipeline.qnt:295` `wireEnabledOn`; ADR-0025 §2; rule 6).
///
/// # Errors
///
/// Returns the first step whose re-derived verdict is refused as a [`Refusal`].
pub fn check(steps: &[ProjectedStep]) -> Result<Admission, Refusal> {
    let mut wired = false;
    let mut admitted = Vec::with_capacity(steps.len());
    for step in steps {
        let verdict = match step.action {
            OrchestrationAction::DoCreate(fam) => create(fam),
            OrchestrationAction::DoWire => wire(&mut wired),
        };
        match verdict {
            Ok(unknowns) => admitted.push(StepVerdict {
                index: step.index,
                action: step.action,
                unknowns,
            }),
            Err(reason) => {
                return Err(Refusal {
                    admitted,
                    index: step.index,
                    action: step.action,
                    reason,
                });
            }
        }
    }
    Ok(Admission { steps: admitted })
}

/// `isCreate(f)` through the Rust dispatch twin of `TABLE` ([`dispatch::TABLE`]). Dpmac is the
/// twin's sanctioned model-only `Execute(NoCreate)` row (`crate::intent::orchestration_itf`).
fn draw_of(fam: Family) -> Result<DrawKind, RefusalReason> {
    match dispatch::TABLE
        .iter()
        .find(|(f, _)| *f == fam)
        .map(|(_, d)| *d)
    {
        Some(Disposition::Execute {
            draw: DrawKind::NoCreate,
            ..
        }) => Err(RefusalReason::NoCreate(fam)),
        None if fam == Family::Dpmac => Err(RefusalReason::NoCreate(fam)),
        Some(Disposition::Execute { draw, .. }) => Ok(draw),
        Some(Disposition::Unimplemented { trigger }) => {
            Err(RefusalReason::Unimplemented { fam, trigger })
        }
        None => Err(RefusalReason::NoTableRow(fam)),
    }
}

/// `createGuardsOn` (`pipeline.qnt:241`): only `isCreate` is journal-determined.
fn create(fam: Family) -> Result<Vec<UnknownConjunct>, RefusalReason> {
    let draw = draw_of(fam)?;
    let mut unknowns = vec![
        UnknownConjunct::Verdict,
        UnknownConjunct::Status(fam),
        UnknownConjunct::Pending(fam),
        UnknownConjunct::Refused(fam),
    ];
    if fam == Family::Dpni {
        unknowns.push(UnknownConjunct::Companion);
    }
    if CHILD_HOMED.contains(&fam) {
        unknowns.push(UnknownConjunct::Containment);
    }
    match draw {
        DrawKind::PoolDraw => unknowns.push(UnknownConjunct::PoolBudget),
        DrawKind::FdbDraw => unknowns.push(UnknownConjunct::FdbBudget),
        DrawKind::PlainCreate | DrawKind::NoCreate => {}
    }
    if GLOBAL_ROWS.contains(&fam) {
        unknowns.push(UnknownConjunct::GlobalBudget);
    }
    unknowns.push(UnknownConjunct::UnimplementedPending);
    Ok(unknowns)
}

/// `wireEnabledOn` (`pipeline.qnt:295`), then `applyWire`: `WANT_PORT` is statically true
/// (`pipeline.qnt:115`) and `not(portWired)` is determined once the run journals a wire.
fn wire(wired: &mut bool) -> Result<Vec<UnknownConjunct>, RefusalReason> {
    if *wired {
        return Err(RefusalReason::PortWired);
    }
    *wired = true;
    Ok(vec![
        UnknownConjunct::Verdict,
        UnknownConjunct::PortWired,
        UnknownConjunct::Status(Family::Dpsw),
        UnknownConjunct::Occupancy,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use dpaa2_api::core::model::{DprcId, ObjectRef};

    fn created(fam: Family) -> ActuationRecord {
        let object = ObjectRef::new(fam, 4);
        let container = Some(DprcId::ROOT);
        match fam {
            Family::Dpseci => ActuationRecord::DpseciCreated { object, container },
            Family::Dpsw => ActuationRecord::DpswCreated { object, container },
            _ => ActuationRecord::PoolObjectCreated { object, container },
        }
    }

    fn wired() -> ActuationRecord {
        ActuationRecord::SwitchPortConnected {
            ancestor: DprcId::ROOT,
            dpsw: ObjectRef::new(Family::Dpsw, 4),
            ifx: 0,
            peer: ObjectRef::new(Family::Dpmac, 3),
        }
    }

    fn run(records: &[ActuationRecord]) -> Result<Admission, Refusal> {
        let mut j = RunJournal::new();
        for r in records {
            j.append(*r, Vec::new());
        }
        check(&lift(&j).steps)
    }

    #[test]
    fn a_dpseci_create_refuses_as_unimplemented() {
        let refusal = run(&[created(Family::Dpseci)]).unwrap_err();
        assert_eq!(
            refusal.reason,
            RefusalReason::Unimplemented {
                fam: Family::Dpseci,
                trigger: "crypto-provisioning change (ADR-0023 D10)",
            }
        );
    }

    #[test]
    fn a_dpmac_create_refuses_as_no_create() {
        let refusal = run(&[created(Family::Dpmac)]).unwrap_err();
        assert_eq!(refusal.reason, RefusalReason::NoCreate(Family::Dpmac));
    }

    #[test]
    fn a_family_outside_the_table_refuses() {
        let refusal = run(&[created(Family::Dprtc)]).unwrap_err();
        assert_eq!(refusal.reason, RefusalReason::NoTableRow(Family::Dprtc));
    }

    #[test]
    fn a_create_names_its_draw_unknowns() {
        let adm = run(&[created(Family::Dpbp), created(Family::Dpsw)]).unwrap();
        assert_eq!(
            adm.steps[0].unknowns,
            vec![
                UnknownConjunct::Verdict,
                UnknownConjunct::Status(Family::Dpbp),
                UnknownConjunct::Pending(Family::Dpbp),
                UnknownConjunct::Refused(Family::Dpbp),
                UnknownConjunct::Containment,
                UnknownConjunct::PoolBudget,
                UnknownConjunct::GlobalBudget,
                UnknownConjunct::UnimplementedPending,
            ]
        );
        assert!(adm.steps[1].unknowns.contains(&UnknownConjunct::FdbBudget));
        assert!(
            !adm.steps[1]
                .unknowns
                .contains(&UnknownConjunct::Containment)
        );
    }

    #[test]
    fn a_double_wire_refutes_on_port_wired() {
        let refusal = run(&[wired(), wired()]).unwrap_err();
        assert_eq!(refusal.index, 1);
        assert_eq!(refusal.reason, RefusalReason::PortWired);
        assert_eq!(
            refusal.admitted[0].unknowns,
            vec![
                UnknownConjunct::Verdict,
                UnknownConjunct::PortWired,
                UnknownConjunct::Status(Family::Dpsw),
                UnknownConjunct::Occupancy,
            ]
        );
    }

    /// Rule 6: a well-formed run admits; seeding a second wire after its first flips the
    /// determined `not(portWired)` conjunct, and the step refuses with its prefix intact.
    #[test]
    fn a_seeded_verdict_flip_refuses_at_its_step() {
        let admitted = [created(Family::Dpsw), wired()];
        assert_eq!(run(&admitted).unwrap().steps.len(), 2);
        let refusal = run(&[admitted[0], admitted[1], wired()]).unwrap_err();
        assert_eq!(refusal.index, 2);
        assert_eq!(refusal.action, OrchestrationAction::DoWire);
        assert_eq!(refusal.admitted.len(), 2);
        assert!(refusal.to_string().starts_with("step 2 "));
    }

    #[test]
    fn child_homed_is_the_model_set() {
        let names: Vec<&str> = CHILD_HOMED.iter().map(|f| f.variant_name()).collect();
        assert_eq!(
            crate::itf::model_def("orchestration/pipeline.qnt", "CHILD_HOMED").unwrap(),
            format!("Set({})", names.join(", "))
        );
    }

    #[test]
    fn global_draw_families_are_the_model_set() {
        let names: Vec<&str> = GLOBAL_ROWS.iter().map(|f| f.variant_name()).collect();
        assert_eq!(
            crate::itf::model_def("orchestration/pipeline.qnt", "GLOBAL_ROWS").unwrap(),
            format!("Set({})", names.join(", "))
        );
    }
}
