//! The population pass: each child container's dpnis, pools, dpio seats and dpseci, and its
//! kernel or VFIO hand-off (dprc-encapsulation).

use std::collections::BTreeSet;

use super::{ConvergeConfig, children_of, root_declared};
use crate::orchestration::population::{
    dispatch_child_population, plan_child_population, vfio_handoff,
};
use crate::orchestration::run::Run;
use dpaa2_api::contract::{ActError, Acting, KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::types::{ConstructName, TenantName};
use dpaa2_api::families::pool_lifecycle::ShrinkBelowDraw;
use dpaa2_api::intent::compiled::{BindingRegime, CompiledPlan, Container};
use dpaa2_api::plan::Class;
use dpaa2_api::plan::connect::{ChildDeferredVisibility, discharge_child};
use dpaa2_api::plan::populate::ChildPlan;

/// The outcome of the child-population pass (pool-objects design D11) — the population analog
/// of [`ContainerOutcome`](super::ContainerOutcome). Kept distinct because a population refusal is either the disruption
/// gate or the bound-child drift refusal (ADR-0017), neither a container [`Attribution`](dpaa2_api::plan::dprc::Attribution) nor a
/// DPMAC deadline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PopulationOutcome {
    /// Every declared child is populated to its derived census and its dpnis connected; a
    /// VFIO-consumer child is bound to VFIO, a kernel-driven child bound to the kernel's own
    /// `fsl_mc_dprc` driver explicitly (no auto-bind; ADR-0013 §283-293). The idempotence witness reproduces it.
    Converged,
    /// A child population's headline exceeded the run's `--allow` gate (ADR-0015 decision
    /// 12); nothing was actuated. Creating a resident is [`Class::Disruptive`].
    DisruptionRefused {
        /// The headline the population would have actuated.
        headline: Class,
        /// The maximum class the run allowed.
        allowed: Class,
    },
    /// A child is already VFIO-bound yet its plan still needs residents AND the rebind consent was
    /// declined (`cfg.allow` below [`Class::Disruptive`]): the post-bind residents stay
    /// kernel-invisible until a consented rebind cycle (ADR-0017 decision 3), so nothing is
    /// actuated and the typed standing residue is surfaced. Under a Disruptive allow the drift is
    /// healed in place (one rebind cycle), not refused.
    DriftRefused {
        /// The bound child whose plan still carries pending residents.
        label: ConstructName,
        /// Which of the two drifts was found (nested-cli task 2.4; nested-cli design D7).
        cause: DriftCause,
        /// The typed standing residue — rendered via its Display (the honest-residue idiom).
        residue: ChildDeferredVisibility,
    },
    /// A child pool family's derived requirement fell below its drawn count, at either
    /// discovery path — the pre-dispatch census read or the probe-discovered draw — so a
    /// free-only shrink cannot reach the live consumer and nothing is torn down. Mirrors the
    /// root [`PoolOutcome::ShrinkRefused`](super::PoolOutcome::ShrinkRefused) (ADR-0020 decision 3; pool-objects design D10).
    ShrinkRefused {
        /// The child whose family requirement fell below its draw.
        label: ConstructName,
        /// The typed below-draw refusal, naming the family and the two counts.
        refusal: ShrinkBelowDraw,
    },
}

/// Why a bound child stands as a [`PopulationOutcome::DriftRefused`]; the two causes carry
/// different public codes (nested-cli task 2.4; nested-cli design D7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriftCause {
    /// A VFIO-consumer child gained residents after its handoff and the rebind consent was
    /// declined (ADR-0017 decision 3).
    RebindDeclined,
    /// A kernel-driven child was found bound to the userspace driver `vfio-fsl-mc`, which hides
    /// its dpni from the kernel scan (ADR-0013).
    KernelChildBoundToVfio,
}

/// The distinct child (non-root) containers the compiled plan places objects in, by tenant
/// name (pool-objects design D11). A child that owns a container appears here; the root and a
/// restricted drawer pooling the kernel do not.
pub(super) fn child_tenants(plan: &CompiledPlan) -> BTreeSet<TenantName> {
    plan.objects
        .iter()
        .filter_map(|o| match o.container() {
            Container::Child(tenant) => Some(tenant.clone()),
            Container::Root => None,
        })
        .collect()
}

/// Reads every declared child's population plan (pool-objects design D11), resolving each
/// child's re-observation handle by its container label — the seam `intent plan`
/// renders and [`converge_population`] dispatches. A declared child whose container is
/// not yet observed (not created this pass) is skipped: it cannot be populated until it
/// exists, and the level-triggered re-run populates it once [`converge_containers`](super::converge_containers) has.
///
/// # Errors
/// Propagates a backend/kernel read failure.
pub fn plan_population<M: McControl, K: KernelControl>(
    plan: &CompiledPlan,
    mc: &M,
    kernel: &K,
) -> Result<Vec<ChildPlan>, Error> {
    let observed = mc.observe_containers()?;
    let declared = root_declared(plan);
    // The observed children by label, so a child dpni's link peer resolves against the peer's
    // own container's id (cross-dprc-links design D2).
    let children = children_of(plan, &observed)?;
    let mut plans = Vec::new();
    for tenant in child_tenants(plan) {
        let label = ConstructName::from(&tenant);
        let Some(&id) = children.get(&label) else {
            continue;
        };
        let container = Container::Child(tenant);
        plans.push(plan_child_population(
            mc, kernel, id, plan, &container, &label, &declared, &children,
        )?);
    }
    Ok(plans)
}

/// Converges every declared child container's population toward the compiled plan
/// (pool-objects D11; system-integration req 1), run after [`converge_containers`](super::converge_containers) so each
/// child exists before it is populated. Mirrors [`converge_pools`](super::converge_pools) at child scope: plan → gate →
/// dispatch → read-back verdict, composing the `orchestration::population` edge (no new policy).
///
/// The pass, in order:
/// - Reads every child's plan ([`plan_population`]). A child that is already VFIO-bound yet
///   still needs residents is [`PopulationOutcome::DriftRefused`] before any dispatch: a
///   resident added to a bound child stays invisible until a rebind (ADR-0017), so the drift
///   surfaces and nothing is healed here.
/// - Gates the combined headline against `cfg.allow` (ADR-0015 decision 12): creating a
///   resident (a dpni, a trio delta, a dpio seat) is [`Class::Disruptive`].
/// - Populates each unconverged child ([`dispatch_child_population`]) — per-port dpnis with
///   arity from the plan, their dpmac connect from the common ancestor, the trio deltas and
///   dpio seats — and judges convergence by the post-dispatch read-back census.
/// - Binds by the plan's regime ([`ChildPlan::regime`], ADR-0013 §283-293): a VFIO-consumer child
///   is handed to VFIO ([`vfio_handoff`]), guarded by the `bound_driver` read so a re-run over a
///   bound child issues nothing; a kernel-driven child is NEVER VFIO-grabbed — the control plane binds it
///   to the kernel's own `fsl_mc_dprc` driver explicitly (no auto-bind), so the engine judges by read-back only (bound to the
///   kernel driver is converged, not yet bound is converging on the next pass).
///
/// Idempotent and level-triggered: a converged, bound child yields an empty plan and is
/// neither grown nor re-bound, and a second pass over it does too.
///
/// # Errors
/// Propagates a backend/kernel read/dispatch error, and reports a child that failed to reach
/// its derived census after dispatch as an [`Error::Backend`].
#[allow(clippy::too_many_lines)] // one linear convergence pass: gate, dispatch, then bind by regime
pub fn converge_population<M: McControl, K: KernelControl>(
    plan: &CompiledPlan,
    run: &Run<M, K>,
    cfg: ConvergeConfig,
) -> Result<PopulationOutcome, ActError> {
    let mc = &Acting::new(run.mc());
    let kernel = &Acting::new(run.kernel());
    let plans = plan_population(plan, mc, kernel)?;

    // The pre-dispatch below-draw refusal, surfaced before any dispatch (mirroring root
    // `converge_pools`; pool-objects design D10).
    if let Some((label, refusal)) = plans
        .iter()
        .find_map(|cp| cp.shrink_refusal().map(|r| (cp.label.clone(), r)))
    {
        tracing::debug!(
            %label,
            family = refusal.family.name(),
            requirement = refusal.requirement,
            drawn = refusal.drawn,
            "child pool requirement below drawn count"
        );
        return Ok(PopulationOutcome::ShrinkRefused { label, refusal });
    }

    // ADR-0013 §283-293: a kernel-driven dprc the VFIO bus grabbed hides its dpni from the kernel
    // scan; the engine never re-binds a kernel child, so it stands as typed drift, nothing healed.
    if let Some(cp) = plans
        .iter()
        .find(|c| c.regime == BindingRegime::KernelDriven && c.vfio_bound())
    {
        tracing::debug!(label = %cp.label, "a kernel-driven child is bound to vfio-fsl-mc; its dpni is hidden from the kernel scan");
        return Ok(PopulationOutcome::DriftRefused {
            label: cp.label.clone(),
            cause: DriftCause::KernelChildBoundToVfio,
            residue: ChildDeferredVisibility::new(cp.label.clone(), cp.child),
        });
    }

    // ADR-0017 decision 3: a VFIO-bound child's pending residents are MC-accepted but kernel-invisible
    // until a rebind; consent is the run's Disruptive allow, judged through the pure
    // `discharge_child` (never an inline class check). Declined consent surfaces the typed standing
    // residue and actuates nothing; a granted one is healed in the dispatch loop below.
    for cp in plans
        .iter()
        .filter(|c| c.regime == BindingRegime::VfioConsumer && c.vfio_bound() && !c.is_converged())
    {
        let obligation = ChildDeferredVisibility::new(cp.label.clone(), cp.child);
        if let Err(residue) = discharge_child(obligation, cfg.allow) {
            tracing::debug!(label = %cp.label, "a bound child holds objects added after the bind; the run does not allow the rebind that shows them");
            return Ok(PopulationOutcome::DriftRefused {
                label: cp.label.clone(),
                cause: DriftCause::RebindDeclined,
                residue,
            });
        }
    }

    // Gate on the combined headline before touching the board (ADR-0015 decision 12).
    let headline = plans
        .iter()
        .map(ChildPlan::headline)
        .max()
        .unwrap_or(Class::Hitless);
    if headline > cfg.allow {
        tracing::debug!(%headline, allowed = %cfg.allow, "child population exceeds allowed disruption class");
        return Ok(PopulationOutcome::DisruptionRefused {
            headline,
            allowed: cfg.allow,
        });
    }

    let declared = root_declared(plan);
    // The observed children by label, so a post-rebind re-plan resolves each child's id and any
    // cross-container link peer (cross-dprc-links design D2).
    let children = children_of(plan, &mc.observe_containers()?)?;
    for cp in &plans {
        if !cp.is_converged() {
            let pop = dispatch_child_population(run, cp, &declared)?;
            if let Some(refusal) = pop.refusal {
                tracing::debug!(
                    label = %cp.label,
                    family = refusal.family.name(),
                    requirement = refusal.requirement,
                    drawn = refusal.drawn,
                    "child pool requirement below drawn count discovered during dispatch"
                );
                return Ok(PopulationOutcome::ShrinkRefused {
                    label: cp.label.clone(),
                    refusal,
                });
            }
            // A not-yet-VFIO-bound or kernel-driven child's post-dispatch read-back is its verdict;
            // a VFIO-bound one is judged only AFTER its rebind cycle below (ADR-0017 decision 2).
            let judge_now = cp.regime == BindingRegime::KernelDriven || !cp.vfio_bound();
            if judge_now && !pop.converged(cp.dpnis.len()) {
                return Err(Error::Backend(format!(
                    "child `{}` did not converge after population dispatch: {pop:?}",
                    cp.label
                ))
                .into());
            }
        }
        // V-DPSW-5 rev 3 (bead dpaa2-controlplane-dbf.19): the bus never auto-binds a runtime-created
        // child dprc, so an unbound kernel child gets one explicit bind; probe is async — converging-on-next-pass stands.
        if cp.regime == BindingRegime::KernelDriven {
            if !cp.kernel_bound() {
                kernel.dprc_kernel_bind(cp.child)?;
            }
            continue;
        }
        if cp.vfio_bound() {
            // ADR-0017 decision 2: a consent-cleared bound child heals with ONE rebind cycle
            // (unbind → bind), then the post-rebind re-observation is the sole convergence verdict.
            if !cp.is_converged() {
                kernel.vfio_unbind(cp.child)?;
                kernel.vfio_bind(cp.child)?;
                let container = Container::Child(TenantName::from(cp.label.as_str()));
                let healed = plan_child_population(
                    mc, kernel, cp.child, plan, &container, &cp.label, &declared, &children,
                )?;
                if !healed.is_converged() {
                    return Err(Error::Backend(format!(
                        "child `{}` stayed kernel-invisible after the post-bind rebind cycle: {healed:?}",
                        cp.label
                    )).into());
                }
                tracing::info!(label = %cp.label, child = %cp.child, "child rebound; the objects added after the bind are now visible");
            }
        } else {
            // Populate, then bind (ADR-0017): the handoff fires only on a not-yet-bound child.
            vfio_handoff(kernel, cp.child)?;
        }
    }
    Ok(PopulationOutcome::Converged)
}
