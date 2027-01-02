//! The prune passes of the root dpnis, the demuxes and the switches the intent no longer
//! declares (pool-objects design D10/D11).

use std::collections::BTreeSet;

use super::{ConvergeConfig, root_declared};
use crate::orchestration::run::Run;
use dpaa2_api::contract::{ActError, Acting, KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpniId, ObjectRef, ObservedTopology};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::pool_lifecycle::{PoolMembership, RawLabel, label_membership};
use dpaa2_api::intent::compiled::CompiledPlan;
use dpaa2_api::plan::Class;

/// The outcome of the undeclared root-dpni prune pass (pool-objects design D10/D11): the root
/// analog of [`PruneOutcome`](super::PruneOutcome) for kernel-interface dpnis. A root dpni is a consumer (it draws
/// the pool), so it is torn down BEFORE the shrink pass reclaims the pool it drew.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RootDpniPruneOutcome {
    /// No undeclared managed-labelled root dpni — nothing to prune or report.
    Clean,
    /// Candidates exist but nothing was dispatched: `--prune` was withheld, or the run's gate
    /// sits below the disruptive teardown headline. Carried so the shell reports them.
    ReportOnly {
        /// The candidate root dpnis, by id.
        candidates: Vec<DpniId>,
    },
    /// `--prune` was given but `cfg.allow` sits below the disruptive teardown headline
    /// (ADR-0015 decision 12); nothing was dispatched.
    DisruptionRefused {
        /// The disruptive headline the teardowns would actuate.
        headline: Class,
        /// The maximum class the run allowed.
        allowed: Class,
        /// The candidate root dpnis, by id.
        candidates: Vec<DpniId>,
    },
    /// Both gates held: every candidate was disconnected and destroyed, its absence confirmed
    /// by re-observation.
    Pruned {
        /// The pruned root dpnis, by id.
        pruned: Vec<DpniId>,
    },
}

/// The undeclared managed-labelled root dpnis the prune targets (the one-label law of
/// pool-objects task 3.10; design D10/D11): a root dpni whose MC label is non-empty (managed-labelled —
/// the tool stamps its dpnis with construct names, ADR-0015) yet names no declared construct is
/// a candidate; an empty label is the DPL/foreign sentinel, structurally exempt (ADR-0001 §4),
/// so the DPL baseline and the management-plane dpnis are never touched. Root dpnis only: a
/// child dpni is a pool row under its own container, not a root topology dpni.
fn root_dpni_candidates(
    observed: &ObservedTopology,
    declared: &BTreeSet<ConstructName>,
) -> Vec<DpniId> {
    observed
        .dpnis
        .iter()
        .filter(|d| match &d.label {
            Some(label) => {
                label_membership(&RawLabel::from(label.as_str()), declared)
                    == PoolMembership::Foreign
            }
            None => false,
        })
        .map(|d| d.id)
        .collect()
}

/// Prunes undeclared managed-labelled root dpnis under the double gate (pool-objects design D10/D11).
/// The requirement: undeclared managed-labelled root dpnis become prune candidates.
/// Re-observes the root topology, classifies each dpni against the declared set by the
/// one-label law (empty-label/DPL exempt), and, only when
/// `cfg.prune` AND `cfg.allow` reaches the disruptive headline, tears each candidate down in the
/// ADR-0008 §8 order: disconnect while bound, then `kernel.unbind`, then `mc.destroy`. The
/// disconnect lets dpaa2-eth re-attach the standalone MAC driver; the unbind must precede the
/// destroy because restool refuses a destroy of a driver-bound dpni client-side. A consumer
/// released before the shrink pass reclaims the pool it drew. The verdict comes from a second
/// re-observation: a pruned dpni that survives is an error.
///
/// # Errors
/// Propagates a backend read/dispatch error, and reports a survivor as an [`Error::Backend`].
pub fn prune_root_dpnis<M: McControl, K: KernelControl>(
    plan: &CompiledPlan,
    run: &Run<M, K>,
    cfg: ConvergeConfig,
) -> Result<RootDpniPruneOutcome, ActError> {
    let mc = &Acting::new(run.mc());
    let kernel = &Acting::new(run.kernel());
    let declared = root_declared(plan);
    let observed = mc.observe()?;
    let candidates = root_dpni_candidates(&observed, &declared);
    if candidates.is_empty() {
        return Ok(RootDpniPruneOutcome::Clean);
    }

    // First gate: `--prune` withheld ⇒ report only (the tool's most destructive act is opt-in).
    if !cfg.prune {
        return Ok(RootDpniPruneOutcome::ReportOnly { candidates });
    }
    // Second gate (ADR-0015 decision 12): a dpni teardown is disruptive.
    if Class::Disruptive > cfg.allow {
        tracing::debug!(allowed = %cfg.allow, "root dpni prune exceeds allowed disruption class");
        return Ok(RootDpniPruneOutcome::DisruptionRefused {
            headline: Class::Disruptive,
            allowed: cfg.allow,
            candidates,
        });
    }

    // ADR-0008 §8 teardown order for each candidate: disconnect while bound, unbind, destroy.
    for dpni in &candidates {
        if observed
            .dpnis
            .iter()
            .any(|d| d.id == *dpni && d.connected_to.is_some())
        {
            mc.dprc_disconnect(run.root(), *dpni)?;
        }
        kernel.unbind(*dpni)?;
        mc.destroy(*dpni)?;
        tracing::info!(%dpni, "pruned undeclared managed-labelled root dpni");
    }

    let after = mc.observe()?;
    if let Some(survivor) = candidates
        .iter()
        .find(|id| after.dpnis.iter().any(|d| d.id == **id))
    {
        return Err(Error::Backend(format!("root dpni {survivor} survived prune dispatch")).into());
    }
    Ok(RootDpniPruneOutcome::Pruned { pruned: candidates })
}

/// The outcome of one undeclared root-family prune pass (dpsw-typestate task 6.4; bead
/// dpaa2-controlplane-17y.28), the [`RootDpniPruneOutcome`] analog for a family torn down by
/// [`prune_family`] under the `--prune` + allow-disruptive double gate. Every variant names the
/// pruned family so the shell's report speaks its token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FamilyPruneOutcome {
    /// No undeclared managed-labelled root object of `family` — nothing to prune or report.
    Clean {
        /// The pruned family.
        family: Family,
    },
    /// Candidates exist but nothing was dispatched: `--prune` was withheld.
    ReportOnly {
        /// The pruned family.
        family: Family,
        /// The candidate objects, by ref.
        candidates: Vec<ObjectRef>,
    },
    /// `--prune` was given but `cfg.allow` sits below the disruptive teardown headline.
    DisruptionRefused {
        /// The pruned family.
        family: Family,
        /// The disruptive headline the teardowns would actuate.
        headline: Class,
        /// The maximum class the run allowed.
        allowed: Class,
        /// The candidate objects, by ref.
        candidates: Vec<ObjectRef>,
    },
    /// Both gates held: every candidate was unbound and destroyed, its absence re-observed.
    Pruned {
        /// The pruned family.
        family: Family,
        /// The pruned objects, by ref.
        pruned: Vec<ObjectRef>,
    },
}

/// Prunes undeclared managed-labelled root objects of `family` under the double gate
/// (dpsw-typestate task 6.4; bead dpaa2-controlplane-17y.28), mirroring [`prune_root_dpnis`]'
/// one-label discipline: a root row whose MC label is non-empty (managed-labelled) yet names no
/// planned object of `family` is a candidate; an empty label is the DPL/foreign sentinel, exempt
/// ([`label_membership`]). Only when `cfg.prune` AND `cfg.allow` reaches the disruptive headline,
/// each candidate is torn down `unbind_current` → `destroy` — the kernel face before the destroy
/// (ADR-0008 §8). The caller owns the family's teardown rationale. The verdict comes from a
/// re-observation — a pruned object that survives is an error.
///
/// # Errors
/// Propagates a backend/kernel read/dispatch error, and reports a survivor as an [`Error::Backend`].
pub fn prune_family<M: McControl, K: KernelControl>(
    plan: &CompiledPlan,
    mc: &M,
    kernel: &K,
    cfg: ConvergeConfig,
    family: Family,
    destroy: impl Fn(&Acting<'_, M>, &ObjectRef) -> Result<(), ActError>,
) -> Result<FamilyPruneOutcome, ActError> {
    let mc = &Acting::new(mc);
    let kernel = &Acting::new(kernel);
    let declared: BTreeSet<ConstructName> = plan
        .objects
        .iter()
        .filter(|o| o.key().family == family)
        .map(|o| o.label().clone())
        .collect();
    let candidates: Vec<ObjectRef> = mc
        .observe_pool(None, family)?
        .into_iter()
        .filter(|r| label_membership(&r.label, &declared) == PoolMembership::Foreign)
        .map(|r| r.object)
        .collect();
    if candidates.is_empty() {
        return Ok(FamilyPruneOutcome::Clean { family });
    }
    if !cfg.prune {
        return Ok(FamilyPruneOutcome::ReportOnly { family, candidates });
    }
    if Class::Disruptive > cfg.allow {
        tracing::debug!(allowed = %cfg.allow, "root {family} prune exceeds allowed disruption class");
        return Ok(FamilyPruneOutcome::DisruptionRefused {
            family,
            headline: Class::Disruptive,
            allowed: cfg.allow,
            candidates,
        });
    }

    for object in &candidates {
        kernel.unbind_current(object)?;
        destroy(mc, object)?;
        tracing::info!(%object, "pruned undeclared managed-labelled root {family}");
    }
    let after = mc.observe_pool(None, family)?;
    if let Some(survivor) = candidates
        .iter()
        .find(|o| after.iter().any(|r| r.object == **o))
    {
        return Err(
            Error::Backend(format!("root {family} {survivor} survived prune dispatch")).into(),
        );
    }
    Ok(FamilyPruneOutcome::Pruned {
        family,
        pruned: candidates,
    })
}
