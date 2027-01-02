//! The gate before any pass: the completeness guard and the admission of the pending draw
//! (ADR-0023).

use std::collections::{BTreeMap, BTreeSet};

use super::pools::{POOL_TRIO, PoolDrift, plan_pools_with_inventory};
use super::population::child_tenants;
use super::switches::{SwitchVerdict, SwitchWork, plan_switches};
use super::{children_of, link_container_id, link_observe_scope, root_declared};
use crate::orchestration::run::Run;
use dpaa2_api::contract::McControl;
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::inventory::Ceiling;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::pool_lifecycle::{
    CustodyScope, PoolCensus, PoolFamily, census_of, derived_requirement, drift_disposition,
};
use dpaa2_api::intent::compiled::{Attributes, CompiledPlan, Container, PlannedObject};
use dpaa2_api::plan::admission::{AdmissionRefusal, GrossDraw, admit};
use dpaa2_api::plan::capacity::{CapacityFace, capacity_face};
use dpaa2_api::plan::dispatch::{Disposition, disposition};

/// A compiled construct this engine has no executor for (ADR-0023 "no dead family"): the plan
/// names it but no pass reifies it, so it is refused in the operator's voice rather than
/// silently dropped. Carries the offending construct's label, family, and the retirement
/// trigger its dispatch row names, for the one-line message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReifyRefusal {
    /// The construct's MC label (its construct name).
    pub label: ConstructName,
    /// The family the engine cannot reify.
    pub family: Family,
    /// The change that retires the gap (the dispatch row's trigger; ADR-0023 design D10).
    pub trigger: &'static str,
}

impl std::fmt::Display for ReifyRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "intent names a construct this engine cannot reify: `{}` ({}); retires with {}",
            self.label,
            self.family.as_str(),
            self.trigger
        )
    }
}

/// The ADR-0023 completeness obligation's Rust twin ("no dead family"), dispatched over the
/// compiled construct vocabulary: a construct whose dispatch row is [`Disposition::Unimplemented`]
/// is refused in the operator's voice rather than silently dropped. The row is read from the one
/// total dispatch in `dpaa2-api` ([`disposition`]; ADR-0023 design D10), so the single place that
/// knows which families lack an executor is that table — this guard only reacts to its verdict.
/// Run over `plan.objects` before any dispatch, so an unreifiable construct is named at planning
/// time, not as a mid-convergence errno.
///
/// # Errors
/// Returns the first construct whose dispatch row has no executor ([`ReifyRefusal`]).
pub fn reify_guard(plan: &CompiledPlan) -> Result<(), ReifyRefusal> {
    for obj in &plan.objects {
        if let Disposition::Unimplemented { trigger } = disposition(obj.attributes()) {
            return Err(ReifyRefusal {
                label: obj.label().clone(),
                family: obj.key().family,
                trigger,
            });
        }
    }
    Ok(())
}

/// The pending demux creates admission prices on the MC-global bp row (V-DPDMUX-3 rev 1): a
/// read-only estimate, never the verdict — [`plan_demuxes`] stays the one verdict authority with
/// peers. Check-without-reservation tolerates it (ADR-0023 design D9): a stale guard costs one
/// refused verb, the firmware re-validates at dispatch. A planned demux counts as pending when its
/// container is unobserved, or its container's census holds no row wearing its construct label.
pub(super) fn pending_demux_creates<M: McControl, K>(
    plan: &CompiledPlan,
    run: &Run<M, K>,
) -> Result<i64, Error> {
    let mc = run.mc();
    let demuxes: Vec<&PlannedObject> = plan
        .objects
        .iter()
        .filter(|o| matches!(o.attributes(), Attributes::Dpdmux { .. }))
        .collect();
    if demuxes.is_empty() {
        return Ok(0);
    }
    let root = run.root();
    let children = children_of(plan, &mc.observe_containers()?)?;
    let mut pending = 0;
    for obj in demuxes {
        let present = match link_container_id(root, obj.container(), &children) {
            None => false,
            Some(id) => {
                let rows = mc.observe_pool(link_observe_scope(root, id), Family::Dpdmux)?;
                census_of(&rows, &BTreeSet::from([obj.label().clone()])).managed() > 0
            }
        };
        if !present {
            pending += 1;
        }
    }
    Ok(pending)
}

/// The pool creates the child-population leg would dispatch, summed per family across children —
/// the MC-global draw a root-only fold misses (plan-rollback design D2; V-ROLLBACK-1 rev 6). A
/// read-only estimate like [`pending_demux_creates`]: an unobserved child creates its whole derived
/// requirement, an observed one the [`drift_disposition`] grow its `plan_child_population` takes.
fn pending_child_creates<M: McControl>(
    plan: &CompiledPlan,
    mc: &M,
) -> Result<BTreeMap<Family, i64>, Error> {
    let tenants = child_tenants(plan);
    let mut pending = BTreeMap::new();
    if tenants.is_empty() {
        return Ok(pending);
    }
    let children = children_of(plan, &mc.observe_containers()?)?;
    let declared = root_declared(plan);
    for tenant in tenants {
        let id = children.get(&ConstructName::from(&tenant)).copied();
        let container = Container::Child(tenant);
        for family in POOL_TRIO {
            let required = derived_requirement(plan, &container, family);
            let create = match id {
                None => required,
                Some(id) => {
                    let rows = mc.observe_pool(Some(id), family.family())?;
                    drift_disposition(
                        family,
                        census_of(&rows, &declared),
                        required,
                        &Ceiling::Unknown,
                        CustodyScope::ChildScope,
                    )
                    .map_or(0, |d| d.create)
                }
            };
            if create > 0 {
                *pending.entry(family.family()).or_insert(0) += create;
            }
        }
    }
    Ok(pending)
}

/// The pre-dispatch admission judgment `intent plan` renders and `intent apply` gates on (ADR-0023 design D5):
/// the derived [`CapacityFace`], the plan's [`GrossDraw`], and the [`admit`] verdict over them,
/// carried together so one read serves both the table and the refusal.
pub struct Admission {
    /// The census' capacity face this run observed.
    pub face: CapacityFace,
    /// The intent's gross draw against the two budgets.
    pub draw: GrossDraw,
    /// The verdict: `Ok` admitted, else the complete sorted refusal set.
    pub verdict: Result<(), Vec<AdmissionRefusal>>,
}

/// Derives the capacity face from the same root observations [`plan_pools`](super::plan_pools) folds — the trio
/// [`census_of`] rows and the dpio seat count — plus the one dpsw FDB budget the inventory
/// carries (the `Dpsw` ceiling as the V-DPSW-2 bracket, one draw unit per observed dpsw label),
/// then judges the plan's pending draw against it (ADR-0023 design D5/D8). The pending draw is
/// the creates this run's passes would dispatch, read from the convergence judgments already in
/// hand — never a second judgment: the trio grow/create count ([`PoolDeltas::create`](dpaa2_api::families::pool_lifecycle::PoolDeltas::create) from
/// [`plan_pools`](super::plan_pools)), the dpio seat deficit, and each create/recreate switch verdict
/// ([`plan_switches`]), and the demux creates `pending_demux_creates` estimates; the child-population
/// trio creates `pending_child_creates` estimates join the MC-global rows only. An already-converged object contributes nothing, so admission admits
/// the fixpoint its own convergence produced. The FDB bracket is the inventory's lone
/// dpsw-ceiling source, so admission sees the same unknown `compile`'s `Warning::UnknownCeiling`
/// names (ADR-0011 admit-and-warn). Reads only and holds no reservation: a refused verdict
/// changes nothing, the dispatch-time census stays the truth (ADR-0023 design D7).
///
/// The capacity face's second ledger — the MC-global pool rows (plan-rollback design D2) —
/// is derived from the same snapshot: a [`Ceiling::Counted`] on the `Dpbp` or `Dpcon` family
/// is a live MC-global free count the listing reports, so it maps to a `(family, n)` global
/// row; any other variant (absent/`Unknown`/`Observed`) yields no row. Bp (V-CEIL-1) and dpcon
/// join under the monotonic-growth rule: dpcon's row is the `swpch.2wq` free count at draw 1
/// per pending dpcon create for the fixed `--num-priorities=2` operand (V-DPCON-2 rev 1; bead
/// dpaa2-controlplane-qry). No number is invented from `Observed`.
///
/// One snapshot, one judgment: a single inventory read feeds the face, the pending draw, and the
/// switch work, and the returned wide carrier lets `intent plan` render those sections re-read-free.
///
/// # Errors
/// Propagates a backend read failure.
pub fn plan_admission<'a, M: McControl, K>(
    plan: &'a CompiledPlan,
    run: &Run<M, K>,
) -> Result<(Admission, PoolDrift, Vec<SwitchWork<'a>>), Error> {
    let mc = run.mc();
    let inventory = mc.read_inventory()?;
    let drift = plan_pools_with_inventory(plan, mc, &inventory)?;
    let switches = plan_switches(plan, run)?;
    let pools: Vec<(PoolFamily, PoolCensus)> = drift
        .families
        .iter()
        .map(|f| (f.family, f.census))
        .collect();
    let fdb_bracket = inventory
        .ceilings
        .get(&Family::Dpsw)
        .cloned()
        .unwrap_or(Ceiling::Unknown);
    let fdb_draw = i64::try_from(
        inventory
            .labels
            .keys()
            .filter(|(family, _)| *family == Family::Dpsw)
            .count(),
    )
    .unwrap_or(i64::MAX);
    let globals: Vec<(Family, i64)> = [Family::Dpbp, Family::Dpcon]
        .into_iter()
        .filter_map(|family| match inventory.ceilings.get(&family) {
            Some(Ceiling::Counted(n)) => Some((family, *n)),
            _ => None,
        })
        .collect();
    let face = capacity_face(
        &pools,
        drift.dpio_observed,
        &globals,
        &fdb_bracket,
        fdb_draw,
    );

    // Pending creates only (ADR-0023 design D8): a converged object is not pending, so
    // admission admits its own fixpoint.
    let mut pending: BTreeMap<Family, i64> = BTreeMap::new();
    for f in &drift.families {
        if let Ok(deltas) = f.disposition
            && deltas.create > 0
        {
            pending.insert(f.family.family(), deltas.create);
        }
    }
    let seat_deficit = drift.seat_deficit();
    if seat_deficit > 0 {
        pending.insert(Family::Dpio, seat_deficit);
    }
    let fdb_pending = switches
        .iter()
        .filter(|w| {
            matches!(
                w.verdict,
                SwitchVerdict::Create | SwitchVerdict::Recreate { .. }
            )
        })
        .count();
    if fdb_pending > 0 {
        pending.insert(Family::Dpsw, i64::try_from(fdb_pending).unwrap_or(i64::MAX));
    }
    let demux_pending = pending_demux_creates(plan, run)?;
    if demux_pending > 0 {
        pending.insert(Family::Dpdmux, demux_pending);
    }
    let draw =
        GrossDraw::from_pending(&pending).with_child_creates(&pending_child_creates(plan, mc)?);
    let verdict = admit(&face, &draw);
    Ok((
        Admission {
            face,
            draw,
            verdict,
        },
        drift,
        switches,
    ))
}
