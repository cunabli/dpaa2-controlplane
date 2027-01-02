//! The container passes: create each declared child container and prune the undeclared ones
//! (dprc-encapsulation).

use std::collections::{BTreeMap, BTreeSet};

use super::{ConvergeConfig, ambiguity_refusal};
use crate::orchestration::run::Run;
use dpaa2_api::contract::{ActError, Acting, KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpniId, DprcId, ObjectRef};
use dpaa2_api::families::dprc::Options;
use dpaa2_api::intent::compiled::{Attributes, CompiledPlan, Container, PlannedObject};
use dpaa2_api::plan::Class;
use dpaa2_api::plan::dprc::{
    Attribution, ConsumerConvergence, ContainerPlan, ContainerStep, ContainerVerdict, PruneBucket,
    PruneItem, Verb, attribute_refusal, derive_consumer_containers, plan_consumer_convergence,
    plan_prune, verdict,
};

/// The outcome of a child-DPRC (consumer container) convergence pass — the container
/// analog of [`Outcome`](super::Outcome) (design D2; ADR-0002; reconciler delta). Kept distinct because a
/// container refusal is a typed [`Attribution`] (design D4; ADR-0003), not a DPMAC-anchored port
/// deadline: the two families do not share a failure vocabulary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContainerOutcome {
    /// Every declared consumer's container matches its derived intent by re-observation.
    Converged,
    /// A container plan's headline exceeded the run's `--allow` gate (ADR-0015
    /// decision 12); nothing was actuated.
    DisruptionRefused {
        /// The headline class the container plan would have actuated.
        headline: Class,
        /// The maximum class the run allowed.
        allowed: Class,
    },
}

/// The outcome of the undeclared-consumer prune pass (reconciler spec "Undeclared
/// consumer containers are pruned under the double gate"). Every non-`Clean` variant
/// carries the [`PruneItem`] map so the shell renders each container's bucket,
/// fingerprint fields and predicted post-state before reporting the outcome. The
/// `Converged` bucket (a declared consumer) is convergence's job, so it is filtered out
/// of the carried map — only prune candidates and the report-only fence appear.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PruneOutcome {
    /// Nothing to prune or report — no undeclared child container under the root.
    Clean,
    /// Candidates and/or report-only containers exist but nothing was dispatched:
    /// either `--prune` was withheld, or the only undeclared containers are the
    /// report-only fence (ADR-0001 §4). Items are carried for rendering.
    ReportOnly {
        /// Every undeclared container, keyed by re-observation handle.
        items: BTreeMap<DprcId, PruneItem>,
    },
    /// `--prune` was given but the run's `--allow` gate sits below the teardown's
    /// disruptive headline (ADR-0015 decision 12); nothing was dispatched.
    DisruptionRefused {
        /// The headline the candidate teardowns would actuate.
        headline: Class,
        /// The maximum class the run allowed.
        allowed: Class,
        /// Every undeclared container, keyed by re-observation handle.
        items: BTreeMap<DprcId, PruneItem>,
    },
    /// Both gates held: every candidate was torn down and its absence confirmed by
    /// re-observation (DPRC-I6).
    Pruned {
        /// Every undeclared container, keyed by re-observation handle.
        items: BTreeMap<DprcId, PruneItem>,
    },
    /// Both gates held but a candidate could not be torn down: a locked container (its
    /// destroy is lock-stripped) or a still-plugged resident (`-EBUSY`, MC `0xa`). The
    /// refusal is typed, never a pass abort, and the survivor is named
    /// (review M1; `docs/baseline/dprc.md` DPRC-I11 lock face / DPRC-I2).
    Refused {
        /// The container whose teardown was refused (it survives the prune).
        id: DprcId,
        /// The discriminated cause the reconciler reports.
        attribution: Attribution,
    },
}

/// Pairs each declared child-DPRC object with its convergence by position, guarding both
/// list lengths and per-pair label identity. The two lists filter `plan.objects`
/// independently, so a count drift means an undispatched declared container the bare
/// `zip` would silently truncate — a loud [`Error::Backend`], never a container that
/// passes as Converged (synthesis row 9; dpni-typestate design D5; ADR-0015).
pub(super) fn pair_containers<'a>(
    desired: &[&'a PlannedObject],
    convergences: &'a [ConsumerConvergence],
) -> Result<Vec<(&'a PlannedObject, &'a ConsumerConvergence)>, Error> {
    if desired.len() != convergences.len() {
        return Err(Error::Backend(format!(
            "container convergence count {} does not match {} declared containers: \
             an undispatched declared container",
            convergences.len(),
            desired.len()
        )));
    }
    desired
        .iter()
        .copied()
        .zip(convergences)
        .map(|(object, c)| {
            if *object.label() != c.container.label {
                return Err(Error::Backend(format!(
                    "container pairing misaligned: object `{}` vs convergence `{}`",
                    object.label(),
                    c.container.label
                )));
            }
            Ok((object, c))
        })
        .collect()
}

/// Reconciles every declared consumer's child container toward the compiled intent
/// (design D2; ADR-0002; reconciler delta "Consumer convergence is container-only").
///
/// The container half of the product pipeline: it re-observes the board's containers
/// (DPRC-I6 — a fresh MC query, never `sync`), plans container-only via
/// [`plan_consumer_convergence`] (the child DPRC alone, so no companion/dpni step is
/// representable — bead cd3.8), gates the headline against `cfg.allow`, dispatches each
/// step to the task-3.1 verbs, and judges convergence by re-observing each dispatched
/// candidate alone (dpni-typestate design D5), never a full root rescan. A
/// second run against the post-converged state plans zero steps and returns
/// [`ContainerOutcome::Converged`] without dispatching. A typed shim refusal
/// (`Error::McStatus`/`Error::RestoolGuard`) is a mid-run verb failure: its attributed cause
/// rides the propagated error to the run's one failure seam, so the `--on-failure` policy
/// applies uniformly over every mid-run failure class (plan-rollback review M1; bead
/// dpaa2-controlplane-985; rollback spec policy uniformity).
///
/// # Errors
/// Propagates a backend read/dispatch error; a typed container refusal propagates as an
/// [`Error::Backend`] naming the attributed cause. Reports a post-dispatch divergence (a
/// container that failed to converge) as an error.
pub fn converge_containers<M: McControl, K>(
    plan: &CompiledPlan,
    run: &Run<M, K>,
    cfg: ConvergeConfig,
) -> Result<ContainerOutcome, ActError> {
    let mc = run.mc();
    // Read: re-observe the root's child containers (DPRC-I6).
    let observed = mc.observe_containers()?;
    let convergences = plan_consumer_convergence(plan, &observed).map_err(ambiguity_refusal)?;
    if convergences.iter().all(|c| c.plan.is_converged()) {
        return Ok(ContainerOutcome::Converged);
    }

    // Gate on the combined headline before touching the board (ADR-0015 decision 12):
    // creating a container is disruptive, so a hitless-only run refuses it, unchanged.
    let headline = convergences
        .iter()
        .map(|c| c.plan.headline())
        .max()
        .unwrap_or(Class::Hitless);
    if headline > cfg.allow {
        tracing::debug!(%headline, allowed = %cfg.allow, "container plan exceeds allowed disruption class");
        return Ok(ContainerOutcome::DisruptionRefused {
            headline,
            allowed: cfg.allow,
        });
    }

    // The declared child-DPRC objects, carried so each dispatched candidate keeps its `PlannedObject` for the per-candidate verdict (dpni-typestate design D5).
    let desired: Vec<&PlannedObject> = plan
        .objects
        .iter()
        .filter(|o| matches!(o.attributes(), Attributes::Dprc { .. }))
        .collect();

    let mut touched: Vec<(&PlannedObject, DprcId)> = Vec::new();
    for (object, c) in pair_containers(&desired, &convergences)? {
        for step in &c.plan.steps {
            match dispatch_container_step(step, run) {
                Ok(Some(id)) => touched.push((object, id)),
                Ok(None) => {}
                Err(e) => {
                    return Err(
                        match attribute_refusal(&e.cause, c.container.options, Verb::SpawnChild) {
                            Some(attribution) => ActError {
                                act: e.act,
                                cause: Error::ContainerDenied {
                                    label: c.container.label.clone(),
                                    attribution,
                                },
                            },
                            None => e,
                        },
                    );
                }
            }
        }
    }

    // Verdict by per-candidate re-observation (dpni-typestate design D5; DPRC-I6): re-query exactly each touched container and judge it core-side, never a full root rescan.
    for (object, id) in touched {
        let observed = mc.observe_container(id)?;
        if let ContainerVerdict::Diverged(reasons) = verdict(object, observed.as_ref()) {
            return Err(Error::Backend(format!(
                "container `{}` did not converge after dispatch: {reasons:?}",
                object.label()
            ))
            .into());
        }
    }
    Ok(ContainerOutcome::Converged)
}

/// Plans (without dispatching) container-only convergence for every declared consumer,
/// re-observing the board — the read seam `intent plan` renders (design D2/D6; ADR-0002, ADR-0004). Each
/// [`ConsumerConvergence`] carries the derived container's provenance key, which the
/// renderer resolves to the baseline anchor in the plan's DAG.
///
/// # Errors
/// Propagates the backend read failure.
pub fn plan_containers<M: McControl>(
    plan: &CompiledPlan,
    mc: &M,
) -> Result<Vec<ConsumerConvergence>, Error> {
    let observed = mc.observe_containers()?;
    plan_consumer_convergence(plan, &observed).map_err(ambiguity_refusal)
}

/// Classifies every observed root child container against the declared consumers and
/// returns the prune-relevant items — the [`plan_prune`] map minus the `Converged`
/// bucket, whose declared containers are [`converge_containers`]'s job (reconciler spec;
/// dprc-encapsulation task 4.3). The read seam `intent plan` renders read-only.
///
/// # Errors
/// Propagates the backend read failure.
pub fn plan_prune_report<M: McControl>(
    plan: &CompiledPlan,
    mc: &M,
) -> Result<BTreeMap<DprcId, PruneItem>, Error> {
    let observed = mc.observe_containers()?;
    let declared = derive_consumer_containers(plan);
    Ok(plan_prune(&observed, &declared)
        .into_iter()
        .filter(|(_, item)| item.classification.bucket != PruneBucket::Converged)
        .collect())
}

/// Prunes undeclared consumer containers under the double gate (dprc-encapsulation task 4.3).
/// Reconciler spec "Undeclared consumer containers are pruned under the double gate":
/// re-observes the root's children (DPRC-I6), classifies each against the
/// declared set via [`plan_prune_report`], and dispatches a candidate's eviction-law
/// teardown (ADR-0007 §3) only when `cfg.prune` AND `cfg.allow` reaches the disruptive
/// headline — the two gates. A report-only container is never dispatched regardless of
/// flags (ADR-0001 §4). The verdict comes from a second re-observation (DPRC-I6): a
/// pruned id that survives is an error, never assumed gone.
///
/// Before a candidate's residents are unplugged and destroyed, the container is released from
/// its consumer bindings (pool-objects design D11 teardown walk): its VFIO handoff is undone
/// ([`KernelControl::vfio_unbind`]) so restool can reach its residents, and each child dpni is
/// disconnected from its root peer (the DPNI-I9 disconnect from the common ancestor) so no
/// dangling endpoint survives the destroy — consumers before pools.
///
/// # Errors
/// Propagates a backend/kernel read/dispatch error, and reports a survivor (a pruned container
/// still observed) as an [`Error::Backend`].
pub fn prune_containers<M: McControl, K: KernelControl>(
    plan: &CompiledPlan,
    run: &Run<M, K>,
    cfg: ConvergeConfig,
) -> Result<PruneOutcome, ActError> {
    let mc = run.mc();
    let items = plan_prune_report(plan, mc)?;
    if items.is_empty() {
        return Ok(PruneOutcome::Clean);
    }

    // Report-only fence, or `--prune` withheld: nothing is dispatched (ADR-0001 §4).
    let has_candidates = items.values().any(|i| i.plan.is_some());
    if !has_candidates || !cfg.prune {
        return Ok(PruneOutcome::ReportOnly { items });
    }

    // Second gate (ADR-0015 decision 12): a teardown is disruptive, so a run allowing
    // less refuses it, dispatching nothing.
    let headline = items
        .values()
        .filter_map(|i| i.plan.as_ref())
        .map(ContainerPlan::headline)
        .max()
        .unwrap_or(Class::Hitless);
    if headline > cfg.allow {
        tracing::debug!(%headline, allowed = %cfg.allow, "prune plan exceeds allowed disruption class");
        return Ok(PruneOutcome::DisruptionRefused {
            headline,
            allowed: cfg.allow,
            items,
        });
    }

    // A per-candidate refusal is a typed outcome, never a pass abort: record the first survivor, dispatch the rest, re-observe below (review M1; PASS3-F4/F5; DPRC-I6).
    let mut refused: Option<(DprcId, Attribution)> = None;
    let mut dispatched: BTreeSet<DprcId> = BTreeSet::new();
    for (id, item) in &items {
        let Some(candidate) = &item.plan else {
            continue;
        };
        // A locked candidate emitted only a LockGate gap and no step (`docs/baseline/dprc.md` DPRC-I11 lock face).
        if let Some(gap) = candidate.gaps.first() {
            refused.get_or_insert((*id, gap.clone()));
            continue;
        }
        // Release the consumer bindings BEFORE the residents are torn down (pool-objects design D11).
        release_child_bindings(run, *id)?;
        match dispatch_candidate_teardown(candidate, *id, run)? {
            Some(attribution) => {
                refused.get_or_insert((*id, attribution));
            }
            None => {
                dispatched.insert(*id);
            }
        }
    }

    // Verdict by per-candidate re-observation (dpni-typestate design D5; DPRC-I6): each dispatched id must read back absent (`None`) — a survivor is an error, a refused one expected.
    for id in &dispatched {
        if mc.observe_container(*id)?.is_some() {
            return Err(Error::Backend(format!("container {id} survived prune dispatch")).into());
        }
    }
    if let Some((id, attribution)) = refused {
        return Ok(PruneOutcome::Refused { id, attribution });
    }
    Ok(PruneOutcome::Pruned { items })
}

/// Dispatches every step of one candidate's teardown, returning the typed [`Attribution`]
/// when a step is refused (MC `0xa` -EBUSY plugged resident, or a `0x4` lock strip)
/// rather than aborting the whole prune pass (review M1; PASS3-F5). A non-attributable
/// backend error still propagates.
fn dispatch_candidate_teardown<M: McControl, K>(
    candidate: &ContainerPlan,
    id: DprcId,
    run: &Run<M, K>,
) -> Result<Option<Attribution>, ActError> {
    for step in &candidate.steps {
        if let Err(e) = dispatch_teardown_step(step, id, run) {
            return match attribute_refusal(&e.cause, Options::DEFAULT, Verb::DestroyContainer) {
                Some(attribution) => Ok(Some(attribution)),
                None => Err(e),
            };
        }
    }
    Ok(None)
}

/// Releases one candidate container's consumer bindings before its residents are torn down
/// (pool-objects design D11 teardown walk): undoes the kernel handoff so restool can reach the
/// residents, then disconnects each child dpni from its root peer (the DPNI-I9 disconnect from
/// the common ancestor). Consumers before pools — the residents' unplug/destroy follows.
///
/// Read-first on BOTH seams. The unbind goes through the driver-agnostic
/// [`KernelControl::unbind_current`]: the bound driver is read first and the unbind issues only
/// while one holds the container, so a container the kernel left unbound (or a kernel-bound one,
/// never VFIO-bound) is skipped instead of forced. The old unconditional
/// [`KernelControl::vfio_unbind`] errored `ENODEV` on any non-VFIO-bound container — on the trap
/// re-run, and it would hit the MAIN path once the member container is kernel-bound (bead dbf.19;
/// V-DPSW-5 rev 1 7.2 pre-check).
///
/// The disconnect read-first follows the [`McControl::dprc_get_connection`] contract law: a child
/// dpni left UNCONNECTED (its edge severed earlier by the interposition pass) makes the MC refuse
/// `DPRC_DISCONNECT` with `NO_RESOURCE` (0x8) — a fatal errno that aborted the whole apply run
/// before the dpsw [`prune_family`] pass and leaked the dpsw (bead dbf.19; board sitting V-DPSW-5 rev 1). So
/// the connection is read first and the disconnect issues only for an edge that still stands.
///
/// # Errors
/// Propagates the first backend/kernel error a bound-driver read, the unbind, child-dpni
/// observation, a connection read, or a disconnect raises.
fn release_child_bindings<M: McControl, K: KernelControl>(
    run: &Run<M, K>,
    id: DprcId,
) -> Result<(), ActError> {
    let mc = &Acting::new(run.mc());
    let kernel = &Acting::new(run.kernel());
    if kernel.bound_driver(id)?.is_some() {
        kernel.unbind_current(&ObjectRef::new(Family::Dprc, id.into_inner()))?;
    }
    for row in mc.observe_pool(Some(id), Family::Dpni)? {
        let dpni = DpniId::new(row.object.ordinal());
        if mc.dprc_get_connection(dpni)?.is_none() {
            continue;
        }
        mc.dprc_disconnect(run.root(), dpni)?;
        tracing::info!(%id, %dpni, "disconnected child dpni before container teardown");
    }
    Ok(())
}

/// Dispatches one prune-teardown step against the target container `id`. A [`Destroy`]
/// maps to `dprc_destroy(id)`; an [`UnplugResident`] maps to `assign --plugged=0` on its
/// family-qualified [`ObjectRef`] — the operand the observation now carries, so the F-ebusy
/// unplug is dispatchable rather than a deferred read-back (review M1; PASS3-F3/F14).
///
/// [`Destroy`]: ContainerStep::Destroy
/// [`UnplugResident`]: ContainerStep::UnplugResident
fn dispatch_teardown_step<M: McControl, K>(
    step: &ContainerStep,
    id: DprcId,
    run: &Run<M, K>,
) -> Result<(), ActError> {
    match step {
        ContainerStep::Destroy => {
            Acting::new(run.mc()).dprc_destroy(id)?;
            tracing::info!(%id, "destroyed undeclared child dprc container");
            Ok(())
        }
        ContainerStep::UnplugResident { object } => {
            run.dprc_assign(id, *object, None, Some(false))?;
            tracing::info!(%id, %object, "unplugged resident before teardown");
            Ok(())
        }
        other => Err(Error::Backend(format!(
            "prune teardown emits only Destroy/UnplugResident, not {other:?}"
        ))
        .into()),
    }
}

/// Dispatches one container-only step to its task-3.1 verb, returning the created child's
/// re-observation handle for [`ContainerStep::CreateContainer`] so the caller re-observes
/// exactly it (dpni-typestate design D5). The container-only convergence path emits only
/// that step (existence, options, label, placement); any other step is out of this
/// change's scope (companion sets converge in the pool passes, `converge_pools`; child
/// dpnis in the population pass, `converge_population`) and is an error, not a silent no-op.
fn dispatch_container_step<M: McControl, K>(
    step: &ContainerStep,
    run: &Run<M, K>,
) -> Result<Option<DprcId>, ActError> {
    match step {
        ContainerStep::CreateContainer {
            label,
            options,
            placement,
        } => {
            let parent = match placement {
                Container::Root => run.root(),
                Container::Child(tenant) => {
                    return Err(Error::Backend(format!(
                        "consumer container places in root, not child:{tenant}"
                    )).into());
                }
            };
            let id = run.dprc_create(parent, *options, label)?;
            tracing::info!(%id, %label, "created child dprc container");
            Ok(Some(id))
        }
        other => Err(Error::Backend(format!(
            "container-only convergence emits no {other:?} (companion sets ride converge_pools, child dpnis ride converge_population)"
        )).into()),
    }
}
