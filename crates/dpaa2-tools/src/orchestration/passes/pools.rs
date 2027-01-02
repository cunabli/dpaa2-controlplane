//! The root pool passes: grow before the consumers, shrink after the prunes
//! (pool-objects design D8).

use super::{ConvergeConfig, root_declared};
use crate::orchestration::pool::dispatch_pool_deltas;
use crate::orchestration::run::Run;
use dpaa2_api::contract::{ActError, Acting, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::inventory::{Ceiling, Inventory};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpio::default_dpio_cfg;
use dpaa2_api::families::dpio::derived_seats;
use dpaa2_api::families::pool_lifecycle::{
    CustodyScope, PoolDeltas, PoolFamily, ShrinkBelowDraw, census_of, derived_requirement,
    drift_disposition,
};
use dpaa2_api::intent::KERNEL;
use dpaa2_api::intent::compiled::{CompiledPlan, Container};
use dpaa2_api::plan::Class;

/// The root pool drift value types now live in [`dpaa2_api::plan::pool`]; re-exported so the
/// `dpaa2ctl` frontend keeps addressing them through `passes::` (bead H part 1).
pub use dpaa2_api::plan::pool::{PoolDrift, PoolFamilyDrift, PoolPass};

/// The pool families a root convergence pass visits, in dependency order
/// (dpmcp→dpbp→dpcon; everything draws a dpmcp — pool-objects design D8). dpio is a seat,
/// converged after the trio (pool-objects design D4), so it is not in this array.
pub(super) const POOL_TRIO: [PoolFamily; 3] =
    [PoolFamily::Dpmcp, PoolFamily::Dpbp, PoolFamily::Dpcon];

/// The outcome of the root-scope pool convergence pass (pool-objects task 3.4) — the pool
/// analog of [`ContainerOutcome`](super::ContainerOutcome). Kept distinct because a pool refusal is a typed
/// [`ShrinkBelowDraw`] (pool-objects design D3), not a container [`Attribution`](dpaa2_api::plan::dprc::Attribution) nor a DPMAC deadline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PoolOutcome {
    /// Every root pool family meets its derived requirement by post-dispatch read-back, and
    /// the dpio seats equal their derived count (the idempotence witness reproduces it).
    Converged,
    /// The pool deltas' headline exceeded the run's `--allow` gate (ADR-0015 decision 12);
    /// nothing was actuated. A pool create/destroy/prune is [`Class::Disruptive`].
    DisruptionRefused {
        /// The headline the pool convergence would have actuated.
        headline: Class,
        /// The maximum class the run allowed.
        allowed: Class,
    },
    /// A family's derived requirement fell below its drawn count: a free-only shrink cannot
    /// reach a live consumer, so it surfaces to the operator and nothing is torn down
    /// (pool-objects design D3). Never a forced teardown.
    ShrinkRefused {
        /// The typed below-draw refusal, naming the family and the two counts.
        refusal: ShrinkBelowDraw,
    },
}

/// The label a root grow of `family` stamps — the label of a planned root object of that
/// family (companions wear their consumer's name, ADR-0015; at root that is the kernel or a
/// restricted drawer pooling it). Anonymity is the pattern's truth (pool-objects design D2), so the pick
/// is not a policy surface as long as it is a declared name — the census recognizes any
/// declared name as managed. A grow only fires when the requirement is positive, so a
/// planned object always exists then; the [`KERNEL`] fallback covers the grow-free case
/// (destroy/prune ignore the label), root being the kernel's own container.
pub(super) fn root_family_label(plan: &CompiledPlan, family: Family) -> ConstructName {
    plan.objects
        .iter()
        .find(|o| o.container() == &Container::Root && o.key().family == family)
        .map_or_else(|| ConstructName::from(KERNEL), |o| o.label().clone())
}

/// The runtime ceiling for `family`, threaded the way the fit-check reads it — the
/// inventory's listed ceiling, or [`Ceiling::Unknown`] (admit-and-warn) where the family's
/// ceiling is unlistable (ADR-0011; consistent with the `plan_child_population` gap, bead
/// dpaa2-controlplane-amt).
fn ceiling_of(inventory: &Inventory, family: PoolFamily) -> Ceiling {
    inventory
        .ceilings
        .get(&family.family())
        .cloned()
        .unwrap_or(Ceiling::Unknown)
}

/// Reads the root's pool drift without dispatching — the seam `intent plan` renders
/// (pool-objects task 3.4). For each trio family it censuses the root
/// ([`McControl::observe_pool`] with `None` for the shim root), folds with [`census_of`]
/// against the plan's declared set, and takes the count-level [`drift_disposition`] against
/// [`derived_requirement`] and the inventory ceiling; it also reads the dpio seat count
/// versus [`derived_seats`]. Pure of any mutation: the adapter reads, the core judges.
///
/// # Errors
/// Propagates a backend read failure.
pub fn plan_pools<M: McControl>(plan: &CompiledPlan, mc: &M) -> Result<PoolDrift, Error> {
    let inventory = mc.read_inventory()?;
    plan_pools_with_inventory(plan, mc, &inventory)
}

/// The [`plan_pools`] fold over an inventory the caller already read, split out so [`plan_admission`] judges one snapshot (ADR-0023 design D5).
pub(super) fn plan_pools_with_inventory<M: McControl>(
    plan: &CompiledPlan,
    mc: &M,
    inventory: &Inventory,
) -> Result<PoolDrift, Error> {
    let declared = root_declared(plan);
    let mut families = Vec::with_capacity(POOL_TRIO.len());
    for family in POOL_TRIO {
        let rows = mc.observe_pool(None, family.family())?;
        let census = census_of(&rows, &declared);
        let required = derived_requirement(plan, &Container::Root, family);
        // Root is grow-only: no managed-surplus destroy, prune only never-plugged, no refusal (ADR-0020).
        let disposition = drift_disposition(
            family,
            census,
            required,
            &ceiling_of(inventory, family),
            CustodyScope::RootScope,
        );
        families.push(PoolFamilyDrift {
            family,
            census,
            required,
            disposition,
        });
    }
    let dpio_required = derived_seats(plan, &Container::Root);
    let dpio_observed =
        i64::try_from(mc.observe_pool(None, Family::Dpio)?.len()).unwrap_or(i64::MAX);
    Ok(PoolDrift {
        families,
        dpio_required,
        dpio_observed,
    })
}

/// Converges the root's pool families toward the compiled plan's derived counts (pool-objects
/// task 3.4; pool-objects design D3), mirroring [`dispatch_child_population`](crate::orchestration::population::dispatch_child_population) at root scope:
/// census → disposition → dispatch → read-back verdict, composing only the phase-2/3 pure
/// functions and the [`dispatch_pool_deltas`] edge (no new policy).
///
/// The pass runs one half of the grow-first/shrink-last walk (`pass`; design D10 pool-objects),
/// in order:
/// - Reads the whole drift ([`plan_pools`]). On the [`PoolPass::Shrink`] half, a family whose
///   requirement fell below its drawn count surfaces as [`PoolOutcome::ShrinkRefused`] before
///   anything is dispatched — a free-only shrink never tears down a live consumer the teardown
///   could not release (pool-objects design D3). The [`PoolPass::Grow`] half defers it (the
///   consumer is torn down between the two passes — the teardown walk).
/// - Gates the pass-specific headline ([`PoolDrift::headline_for`]) against `cfg.allow`
///   (ADR-0015 decision 12): a pool create/destroy/prune is [`Class::Disruptive`], so a
///   hitless run refuses it, matching the container steps' class-gating.
/// - Dispatches each trio family in traversal order (dpmcp→dpbp→dpcon; pool-objects design D8)
///   through [`dispatch_pool_deltas`] with the deltas MASKED to the pass — the grow half only
///   creates, the shrink half only destroys and prunes — and judges by the post-dispatch
///   census read-back (grow: the deficit closed; shrink: the full
///   [`PoolCensus::converged`](dpaa2_api::families::pool_lifecycle::PoolCensus::converged)).
/// - On the grow half only, grows the dpio seat deficit plain (`dpio_create`, NOT
///   `create_dpio_seat`): the dpio→dpmcp probe pairing is the kernel driver's own draw, and the
///   dpmcp pool the trio just grew supplies it (pool-objects design D4). Seats are grown, never
///   shrunk — a surplus is the reboot-required residue, reported not reclaimed.
///
/// Idempotent and level-triggered: a converged root yields an empty pass headline and returns
/// [`PoolOutcome::Converged`] without dispatching, and a second pass over it does too.
///
/// # Errors
/// Propagates a backend read/dispatch error, and reports a family that failed to reach its
/// requirement after dispatch as an [`Error::Backend`] (the container-convergence precedent;
/// the operator re-runs, level-triggered — e.g. after a ceiling-capped grow).
pub fn converge_pools<M: McControl, K>(
    plan: &CompiledPlan,
    run: &Run<M, K>,
    cfg: ConvergeConfig,
    pass: PoolPass,
) -> Result<PoolOutcome, ActError> {
    let mc = &Acting::new(run.mc());
    let drift = plan_pools(plan, mc)?;

    // A below-draw requirement is the one refusal, surfaced by the shrink half before any
    // dispatch; the grow half defers it to the post-teardown shrink (pool-objects design D10).
    if pass == PoolPass::Shrink
        && let Some(refusal) = drift.shrink_refusal()
    {
        tracing::debug!(
            family = refusal.family.name(),
            requirement = refusal.requirement,
            drawn = refusal.drawn,
            "root pool requirement below drawn count"
        );
        return Ok(PoolOutcome::ShrinkRefused { refusal });
    }

    // Gate on the pass headline before touching the board (ADR-0015 decision 12).
    let headline = drift.headline_for(pass);
    if headline > cfg.allow {
        tracing::debug!(%headline, allowed = %cfg.allow, "root pool convergence exceeds allowed disruption class");
        return Ok(PoolOutcome::DisruptionRefused {
            headline,
            allowed: cfg.allow,
        });
    }
    if headline == Class::Hitless {
        // Nothing this half does: a converged root, or the other half's work.
        return Ok(PoolOutcome::Converged);
    }

    let declared = root_declared(plan);

    for f in &drift.families {
        // A below-draw Err family carries no grow and is ruled out of shrink, so skip it (pool-objects design D10).
        let Ok(deltas) = f.disposition else {
            continue;
        };
        let masked = match pass {
            PoolPass::Grow => PoolDeltas {
                create: deltas.create,
                destroy: 0,
                prune: 0,
            },
            PoolPass::Shrink => PoolDeltas {
                create: 0,
                destroy: deltas.destroy,
                prune: deltas.prune,
            },
        };
        if masked.is_empty() {
            continue;
        }
        let label = root_family_label(plan, f.family.family());
        let dispatch = dispatch_pool_deltas(
            run,
            None,
            f.family,
            masked,
            f.required,
            &label,
            &declared,
            CustodyScope::RootScope,
        )?;
        if let Some(refusal) = dispatch.refusal {
            return Ok(PoolOutcome::ShrinkRefused { refusal });
        }
        let after = census_of(&dispatch.after, &declared);
        // Root shrink is grow-only: the verdict is the never-plugged prune cleared; surplus is residue (ADR-0020).
        let converged = match pass {
            PoolPass::Grow => after.managed() == f.required,
            PoolPass::Shrink => after.foreign_free_unplugged() == 0,
        };
        if !converged {
            return Err(Error::Backend(format!(
                "root {} pool did not converge after dispatch: managed {} of required {}",
                f.family.name(),
                after.managed(),
                f.required
            ))
            .into());
        }
    }

    // dpio seats grow the deficit on the grow half only, grown never shrunk (pool-objects design D4).
    // `required = derived_seats` is the KernelSeat `seat_ceiling` (ADR-0012), so the deficit loop cannot pass it and the `admit_seat` gate stays count-level; a short board surfaces raw MC status.
    if pass == PoolPass::Grow {
        let deficit = drift.seat_deficit();
        if deficit > 0 {
            let label = root_family_label(plan, Family::Dpio);
            for _ in 0..deficit {
                run.dpio_create(None, default_dpio_cfg(), &label)?;
            }
            let observed_after =
                i64::try_from(mc.observe_pool(None, Family::Dpio)?.len()).unwrap_or(i64::MAX);
            if observed_after != drift.dpio_required {
                return Err(Error::Backend(format!(
                    "root dpio seats did not converge after dispatch: {observed_after} of required {}",
                    drift.dpio_required
                )).into());
            }
        }
    }

    Ok(PoolOutcome::Converged)
}
