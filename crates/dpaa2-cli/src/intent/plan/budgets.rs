//! What a plan draws and where it lands: the budgets the run needs, the tenants' containers,
//! the undeclared containers, and the pool counts behind the pool changes
//! (nested-cli task 3.2).

use std::collections::{BTreeMap, BTreeSet};

use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpio::SeatDisposition;
use dpaa2_api::families::pool_lifecycle::{PoolCensus, PoolDeltas, PoolDisposition, ShrinkBelowDraw};
use dpaa2_api::intent::refuse::Warning;
use dpaa2_api::plan::admission::AdmissionRefusal;
use dpaa2_api::plan::capacity::PoolHeadroom;
use dpaa2_api::plan::dprc::{
    ConsumerConvergence, ContainerStep, ContainerVerdict, Divergence, FingerprintField, PruneBucket,
    PruneItem,
};
use dpaa2_api::plan::pool::PoolDrift;
use dpaa2_api::plan::populate::ChildPlan;
use dpaa2_tools::engine;

use crate::report::cell::{
    Action, Admission, Amount, ContainerName, Disposition, Disruption, Maybe, PruneKind, Scope,
    Verdict,
};
use crate::report::{JsonOnly, Value, table};

crate::report::report! {
    /// One budget the run draws on: how much it needs, how much is free, and the verdict.
    record Budget {
        scope: Scope,
        family: &'static str,
        needed: i64,
        free: Amount,
        verdict: Verdict,
    }
    /// One tenant's container, what the run does to it, and whether a driver holds it.
    record ContainerChange {
        container: ContainerName,
        tenant: String,
        action: Maybe<Action>,
        class: Maybe<Disruption>,
        bound: Maybe<Option<bool>>,
        driver: Maybe<String>,
        divergences: JsonOnly<Vec<&'static str>>,
    }
    /// One family whose board ceiling is unknown, so what the intent needs of it is not judged.
    record UnknownCeiling {
        family: &'static str,
        needed: i64,
        ceiling: Amount,
    }
    /// One container no tenant declares, and what the run does with it.
    record Undeclared {
        container: ContainerName,
        kind: PruneKind,
        disposition: Disposition,
        matched: JsonOnly<Vec<&'static str>>,
        unmatched: JsonOnly<Vec<&'static str>>,
        parent_gains: JsonOnly<Option<usize>>,
    }
}

/// Every budget the run draws on, under the verdict over all of them.
#[derive(serde::Serialize, Debug)]
pub struct Budgets {
    /// Admitted when every judged budget fits.
    pub verdict: Admission,
    /// One row per budget.
    pub budgets: Vec<Budget>,
}

impl Value for Budgets {
    fn cell(&self) -> String {
        self.verdict.cell()
    }

    fn show(&self, key: &str, depth: usize, color: bool, out: &mut String) {
        table::line(out, depth, key, &self.verdict.cell(), self.verdict.tone(), color);
        if !self.budgets.is_empty() {
            table::list(&self.budgets, depth + 1, color, out);
        }
    }
}

/// The admission judgment as rows: each pool the run draws on in the root container, each
/// board-wide pool and the switch address budget. A refusal stays a row; the plan is still the
/// report.
pub(super) fn budgets(admission: &engine::Admission, root: &ContainerName) -> Budgets {
    let refusals: &[AdmissionRefusal] = admission.verdict.as_ref().err().map_or(&[], Vec::as_slice);
    let judged = |refused: bool, free: Option<i64>| match (refused, free) {
        (true, _) => Verdict::Refused,
        (false, Some(_)) => Verdict::Fits,
        (false, None) => Verdict::NotJudged,
    };
    let board_row = |family: Family| {
        let needed = admission.draw.global.get(&family).copied().filter(|d| *d > 0)?;
        let global = admission.face.globals.iter().find(|g| g.family == family)?;
        let refused = refusals.iter().any(
            |r| matches!(r, AdmissionRefusal::GlobalPool { family: f, .. } if *f == family),
        );
        Some(Budget {
            scope: Scope::Board,
            family: family.as_str(),
            needed,
            free: Amount(Some(global.free)),
            verdict: judged(refused, Some(global.free)),
        })
    };
    let mut rows = Vec::new();
    for (&family, &needed) in &admission.draw.pool {
        if needed <= 0 {
            continue;
        }
        // A spent dpio seat is never free again, so its row has no free amount to judge.
        let free = admission
            .face
            .pools
            .iter()
            .find(|pool| pool.family == family)
            .and_then(|pool| match pool.headroom {
                PoolHeadroom::Free(free) => Some(free),
                PoolHeadroom::Spent(_) => None,
            });
        let refused = refusals
            .iter()
            .any(|r| matches!(r, AdmissionRefusal::Pool { family: f, .. } if *f == family));
        rows.push(Budget {
            scope: Scope::Container(root.clone()),
            family: family.as_str(),
            needed,
            free: Amount(free),
            verdict: judged(refused, free),
        });
        rows.extend(board_row(family));
    }
    for &family in admission.draw.global.keys() {
        if admission.draw.pool.get(&family).is_none_or(|d| *d <= 0) {
            rows.extend(board_row(family));
        }
    }
    if admission.draw.fdb > 0 {
        let free = admission.face.fdb.free();
        let refused = refusals
            .iter()
            .any(|r| matches!(r, AdmissionRefusal::Fdb { .. }));
        rows.push(Budget {
            scope: Scope::Board,
            family: Family::Dpsw.as_str(),
            needed: admission.draw.fdb,
            free: Amount(free),
            verdict: judged(refused, free),
        });
    }
    Budgets {
        verdict: if admission.verdict.is_ok() {
            Admission::Admitted
        } else {
            Admission::Refused
        },
        budgets: rows,
    }
}

/// Each family whose board ceiling is unknown, with all the intent needs of it.
pub(super) fn unknown_ceilings(warnings: &BTreeSet<Warning>) -> Vec<UnknownCeiling> {
    warnings
        .iter()
        .filter_map(|warning| match warning {
            Warning::UnknownCeiling { family, needed } => Some(UnknownCeiling {
                family: family.as_str(),
                needed: *needed,
                ceiling: Amount(None),
            }),
            Warning::UnmeasuredCombination { .. } => None,
        })
        .collect()
}

/// The action word of a container step.
fn step_action(step: &ContainerStep) -> Action {
    match step {
        ContainerStep::CreateContainer { .. } | ContainerStep::CreateResident { .. } => {
            Action::Create
        }
        ContainerStep::AssignResident { .. }
        | ContainerStep::MoveResidentOut { .. }
        | ContainerStep::PlugContainer => Action::Plug,
        ContainerStep::UnplugResident { .. } => Action::Unbind,
        ContainerStep::Destroy => Action::Destroy,
    }
}

/// Each tenant's container: one row per step the run takes on it, or one row with no action
/// when it stands as declared or differs in a way the run does not change. For a container the
/// board holds, the population pass reads whether a driver holds it and which; `unknown` when
/// that pass did not read it.
pub(super) fn containers(
    convergences: &[ConsumerConvergence],
    children: &BTreeMap<ConstructName, DprcId>,
    population: &[ChildPlan],
) -> Vec<ContainerChange> {
    let mut rows = Vec::new();
    for convergence in convergences {
        let label = &convergence.container.label;
        let id = children.get(label).copied();
        let container = ContainerName {
            id: id.map(|id| id.to_string()),
            label: Some(label.clone()),
        };
        let read = id.map(|id| population.iter().find(|child| child.child == id));
        let bound = Maybe(read.map(|child| child.map(|child| child.observed_driver.is_some())));
        let driver = Maybe(read.flatten().and_then(|child| {
            child
                .observed_driver
                .as_ref()
                .map(|driver| driver.as_str().to_owned())
        }));
        let divergences: Vec<&'static str> = match &convergence.verdict {
            ContainerVerdict::Converged => Vec::new(),
            ContainerVerdict::Diverged(reasons) => reasons
                .iter()
                .map(|reason| match reason {
                    Divergence::Missing => "missing",
                    Divergence::LabelDrift => "label",
                    Divergence::OptionsDrift => "options",
                    Divergence::PlacementDrift => "placement",
                })
                .collect(),
        };
        let row = |action: Option<Action>, class: Option<Disruption>| ContainerChange {
            container: container.clone(),
            tenant: convergence.container.tenant.as_str().to_owned(),
            action: Maybe(action),
            class: Maybe(class),
            bound: bound.clone(),
            driver: driver.clone(),
            divergences: JsonOnly(divergences.clone()),
        };
        if convergence.plan.steps.is_empty() {
            rows.push(row(None, None));
        }
        for step in &convergence.plan.steps {
            rows.push(row(Some(step_action(step)), Some(Disruption(step.class()))));
        }
    }
    rows
}

fn field_word(field: FingerprintField) -> &'static str {
    match field {
        FingerprintField::Label => "label",
        FingerprintField::OptionsMask => "options",
        FingerprintField::Placement => "placement",
    }
}

/// Each container no tenant declares: a candidate is destroyed only when pruning is asked
/// (and, at apply, disruption allowed); an unlabelled one is never touched.
pub(super) fn undeclared(items: &BTreeMap<DprcId, PruneItem>, prune: bool) -> Vec<Undeclared> {
    items
        .iter()
        .map(|(id, item)| {
            let classification = &item.classification;
            let kind = match classification.bucket {
                PruneBucket::PruneCandidateFull => PruneKind::Candidate,
                PruneBucket::PruneCandidatePartial => PruneKind::PartialCandidate,
                PruneBucket::ReportOnly | PruneBucket::Converged => PruneKind::ReportOnly,
            };
            let disposition = match (&item.plan, prune) {
                (Some(_), true) => Disposition::Destroy,
                (Some(_), false) => Disposition::Kept,
                (None, _) => Disposition::Untouched,
            };
            Undeclared {
                container: ContainerName {
                    id: Some(id.to_string()),
                    label: None,
                },
                kind,
                disposition,
                matched: JsonOnly(classification.matched.iter().copied().map(field_word).collect()),
                unmatched: JsonOnly(classification.unmatched.iter().copied().map(field_word).collect()),
                parent_gains: JsonOnly(
                    item.plan
                        .as_ref()
                        .and_then(|plan| plan.predicted.as_ref())
                        .map(|predicted| predicted.parent_gained.len()),
                ),
            }
        })
        .collect()
}

/// What one pool holds against what the plan requires of it; the changes carry what the run
/// does about it.
#[derive(serde::Serialize, Debug)]
pub struct Census {
    /// The container the pool belongs to.
    pub container: ContainerName,
    /// The pool's family.
    pub family: &'static str,
    /// How many objects the plan requires.
    pub required: i64,
    /// How many the tool manages.
    pub managed: i64,
    /// How many the pool holds in all.
    pub population: i64,
    /// How many undeclared free objects the run removes.
    pub prune: i64,
    /// How many are drawn, when the requirement is below them and the pool is not shrunk.
    pub below_drawn: Option<i64>,
    /// Whether a surplus stays until a reboot.
    pub reboot_required: bool,
}

fn pool_census(
    container: &ContainerName,
    family: Family,
    required: i64,
    census: PoolCensus,
    disposition: Result<PoolDeltas, ShrinkBelowDraw>,
    reboot_required: bool,
) -> Census {
    Census {
        container: container.clone(),
        family: family.as_str(),
        required,
        managed: census.managed(),
        population: census.population(),
        prune: disposition.map_or(0, |deltas| deltas.prune),
        below_drawn: disposition.err().map(|refusal| refusal.drawn),
        reboot_required,
    }
}

fn seat_census(container: &ContainerName, required: i64, observed: i64, reboot: bool) -> Census {
    Census {
        container: container.clone(),
        family: Family::Dpio.as_str(),
        required,
        managed: observed,
        population: observed,
        prune: 0,
        below_drawn: None,
        reboot_required: reboot,
    }
}

/// The pool counts of the root and of each existing child.
pub(super) fn census(
    drift: &PoolDrift,
    population: &[ChildPlan],
    root: &ContainerName,
) -> Vec<Census> {
    let mut rows: Vec<Census> = drift
        .families
        .iter()
        .map(|pool| {
            let reboot = matches!(pool.residue(), PoolDisposition::RebootRequired(_));
            pool_census(root, pool.family.family(), pool.required, pool.census, pool.disposition, reboot)
        })
        .collect();
    let reboot = matches!(drift.dpio_disposition(), SeatDisposition::RebootRequired(_));
    rows.push(seat_census(root, drift.dpio_required, drift.dpio_observed, reboot));
    for child in population {
        let container = ContainerName {
            id: Some(child.child.to_string()),
            label: Some(child.label.clone()),
        };
        for (family, (required, census, disposition)) in &child.families {
            rows.push(pool_census(&container, family.family(), *required, *census, *disposition, false));
        }
        let reboot = matches!(child.dpio_disposition(), SeatDisposition::RebootRequired(_));
        rows.push(seat_census(&container, child.seats.0, child.seats.1, reboot));
    }
    rows
}
